use crate::fuzzy::{PreparedQuery, SearchEntry};
use crate::ner::{annotate_document, GazetteerEntry, NerEngine};
use crate::query::CardQuery;
use crate::splitter::split_card_text;
use crate::types::{
    Attribute, Block, CardData, CardDocument, CardType, EntitySpan, LinkMarkers, Race,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Archetype definition parsed from `!setname 0x... <name>` in `strings.conf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchetypeEntry {
    pub setcode: u16,
    pub name: String,
}

/// Serializable wire format for `cards-index.bin`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardIndexSnapshot {
    pub version: u32,
    pub cards: Vec<CardData>,
    pub archetypes: Vec<ArchetypeEntry>,
    /// Precomputed map from `mentioned_card_id` -> sorted list of `source_card_id`s that mention it as `EntitySpan::Card`.
    pub mentions_map: Vec<(u32, Vec<u32>)>,
}

/// In-memory card & archetype database with O(1) lookups and inverted `"mentions X"` index.
#[derive(Debug, Clone)]
pub struct CardIndex {
    cards: Vec<CardData>,
    archetypes: Vec<ArchetypeEntry>,
    by_id: HashMap<u32, usize>,
    name_to_id: HashMap<String, u32>,
    archetype_by_name: HashMap<String, u16>,
    /// `mentioned_card_id` -> set of `source_card_id`s whose parsed AST contains `EntitySpan::Card { id: mentioned_card_id }`.
    mentions_index: HashMap<u32, HashSet<u32>>,
    fuzzy_entries: Vec<SearchEntry>,
    ner: NerEngine,
}

impl Default for CardIndex {
    fn default() -> Self {
        Self::from_cards_and_archetypes(Vec::new(), Vec::new())
    }
}

impl CardIndex {
    /// Constructs a `CardIndex` from raw cards and archetypes, automatically compiling
    /// the `LeftmostLongest` NER automaton and precomputing the ruling-accurate `mentions_index`.
    pub fn from_cards_and_archetypes(
        mut cards: Vec<CardData>,
        archetypes: Vec<ArchetypeEntry>,
    ) -> Self {
        // Detect zone-conditional name replacements (e.g., "This card's name becomes \"Cyber Dragon\" while on the field or in the GY")
        let mut temp_name_to_id: HashMap<String, u32> = HashMap::with_capacity(cards.len());
        for c in &cards {
            temp_name_to_id.insert(c.name.to_ascii_lowercase(), c.canonical_id());
        }
        for c in &mut cards {
            if c.conditional_alias.is_none() {
                c.conditional_alias = detect_conditional_alias(&c.desc, &temp_name_to_id);
            }
        }

        let (by_id, name_to_id, archetype_by_name, ner) = build_lookup_tables(&cards, &archetypes);

        let mut index = Self {
            cards,
            archetypes,
            by_id,
            name_to_id,
            archetype_by_name,
            mentions_index: HashMap::new(),
            fuzzy_entries: Vec::new(),
            ner,
        };

        index.rebuild_mentions_index();
        index.build_fuzzy_entries();
        index
    }

    /// Reconstructs a `CardIndex` from a `CardIndexSnapshot` (loaded from `cards-index.bin`).
    pub fn from_snapshot(mut snapshot: CardIndexSnapshot) -> Self {
        if !snapshot.cards.is_empty() && !snapshot.cards.iter().any(|c| c.id == 3285552) {
            snapshot.cards.push(CardData {
                id: 3285552,
                alias: 0,
                conditional_alias: None,
                name: "Adventurer Token".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL | CardType::TOKEN,
                atk: 2000,
                def: 2000,
                level: 4,
                race: Race::FAIRY,
                attribute: Attribute::EARTH,
                setcode: 0,
                desc: "This card can be used as an \"Adventurer Token\".".to_string(),
                art: None,
            });
        }
        let (by_id, name_to_id, archetype_by_name, ner) =
            build_lookup_tables(&snapshot.cards, &snapshot.archetypes);

        let mut mentions_index: HashMap<u32, HashSet<u32>> =
            HashMap::with_capacity(snapshot.mentions_map.len());
        for (target_id, sources) in snapshot.mentions_map {
            mentions_index.insert(target_id, sources.into_iter().collect());
        }

        let mut idx = Self {
            cards: snapshot.cards,
            archetypes: snapshot.archetypes,
            by_id,
            name_to_id,
            archetype_by_name,
            mentions_index,
            fuzzy_entries: Vec::new(),
            ner,
        };
        if idx.mentions_index.is_empty() && !idx.cards.is_empty() {
            idx.rebuild_mentions_index();
        }
        idx.build_fuzzy_entries();
        idx
    }

    /// Exports the index to a `CardIndexSnapshot` suitable for `bincode` serialization.
    pub fn to_snapshot(&self) -> CardIndexSnapshot {
        let mut mentions_map: Vec<(u32, Vec<u32>)> = self
            .mentions_index
            .iter()
            .map(|(&target_id, set)| {
                let mut vec: Vec<u32> = set.iter().copied().collect();
                vec.sort_unstable();
                (target_id, vec)
            })
            .collect();
        mentions_map.sort_by_key(|(id, _)| *id);

        CardIndexSnapshot {
            version: 1,
            cards: self.cards.clone(),
            archetypes: self.archetypes.clone(),
            mentions_map,
        }
    }

    pub fn to_bincode_bytes(&self) -> Result<Vec<u8>, bincode::Error> {
        bincode::serialize(&self.to_snapshot())
    }

    pub fn from_bincode_bytes(bytes: &[u8]) -> Result<Self, bincode::Error> {
        let snapshot: CardIndexSnapshot = bincode::deserialize(bytes)?;
        Ok(Self::from_snapshot(snapshot))
    }

    fn rebuild_mentions_index(&mut self) {
        let mut mentions_map: HashMap<u32, HashSet<u32>> = HashMap::new();
        for card in &self.cards {
            let (pend_blocks, monster_blocks) = split_card_text(&card.desc, Some(card.card_type));
            let mut doc = CardDocument {
                raw_text: card.desc.clone(),
                pendulum_blocks: pend_blocks,
                monster_blocks,
                unclassified_warnings: Vec::new(),
            };
            annotate_document(&mut doc, Some(self));

            for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
                let is_restriction = matches!(block, Block::RestrictionBlock { .. });
                let mut block_entities = Vec::new();
                block.collect_entities(&mut block_entities);
                for ann in block_entities {
                    if let EntitySpan::Card { id, .. } = &ann.entity {
                        if *id != 0 {
                            // Self-references inside a card's own OPT restriction ("You can only use this effect of 'X' once per turn"
                            // or "...to activate this effect of 'X'") do not count as cross-card mentions
                            if *id == card.canonical_id()
                                && (is_restriction
                                    || is_restriction_self_reference(&doc.raw_text, ann.span))
                            {
                                continue;
                            }
                            mentions_map.entry(*id).or_default().insert(card.id);
                        }
                    }
                }
            }
        }
        self.mentions_index = mentions_map;
    }

    fn build_fuzzy_entries(&mut self) {
        self.fuzzy_entries = self
            .cards
            .iter()
            .map(|card| {
                let mentions_count = self
                    .mentions_index
                    .get(&card.id)
                    .map(|s| s.len())
                    .unwrap_or(0);
                SearchEntry::new(&card.name, mentions_count)
            })
            .collect();
    }

    /// Searches non-Token cards by name (with optional archetype filter), returning `(total_matches, top_limit_matches)`.
    pub fn search_cards_by_name(
        &self,
        query: &str,
        archetype: Option<&str>,
        limit: usize,
    ) -> (usize, Vec<&CardData>) {
        let arch_filter = archetype
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|arch| {
                let setcode = self.lookup_archetype_setcode(arch);
                let arch_lower = arch.to_ascii_lowercase();
                (setcode, arch_lower)
            });

        self.search_cards_by_name_with_filter(query, limit, |c| {
            if let Some((setcode, ref arch_lower)) = arch_filter {
                if let Some(code) = setcode {
                    if code != 0 && c.has_setcode(code) {
                        return true;
                    }
                }
                c.name.to_ascii_lowercase().contains(arch_lower)
            } else {
                true
            }
        })
    }

    /// Searches non-Token cards matching `filter` by fuzzy name scoring, returning `(total_matches, top_limit_matches)`.
    pub fn search_cards_by_name_with_filter<F>(
        &self,
        query: &str,
        limit: usize,
        filter: F,
    ) -> (usize, Vec<&CardData>)
    where
        F: Fn(&CardData) -> bool,
    {
        if query.trim().is_empty() {
            let mut total = 0usize;
            let mut top = Vec::with_capacity(limit.min(self.cards.len()));
            for card in &self.cards {
                if card.card_type.contains(CardType::TOKEN) || !filter(card) {
                    continue;
                }
                total += 1;
                if top.len() < limit {
                    top.push(card);
                }
            }
            return (total, top);
        }

        let prepared = PreparedQuery::new(query);
        let mut scored: Vec<(i32, &CardData)> = Vec::new();
        for (card, entry) in self.cards.iter().zip(self.fuzzy_entries.iter()) {
            if card.card_type.contains(CardType::TOKEN) || !filter(card) {
                continue;
            }
            if let Some(s) = entry.score(&prepared) {
                scored.push((s, card));
            }
        }

        let total = scored.len();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let top = scored.into_iter().take(limit).map(|(_, c)| c).collect();
        (total, top)
    }

    #[inline]
    pub fn cards(&self) -> &[CardData] {
        &self.cards
    }

    #[inline]
    pub fn archetypes(&self) -> &[ArchetypeEntry] {
        &self.archetypes
    }

    #[inline]
    pub fn ner(&self) -> &NerEngine {
        &self.ner
    }

    pub fn get_card(&self, id: u32) -> Option<&CardData> {
        let idx = *self.by_id.get(&id)?;
        self.cards.get(idx)
    }

    pub fn lookup_card_id_by_name(&self, name: &str) -> Option<u32> {
        let lower = name.to_ascii_lowercase();
        if let Some(&id) = self.name_to_id.get(&lower) {
            return Some(id);
        }
        let alias_target = match lower.as_str() {
            "frog the jam" => Some("slime toad"),
            "null and void" => Some("muko"),
            "dark trap hole" => Some("darkfall"),
            "legendary dragon timaeus" => Some("the eye of timaeus"),
            "legendary dragon critias" => Some("the fang of critias"),
            "legendary dragon hermos" => Some("the claw of hermos"),
            "i" => Some("spirit message \"i\""),
            "n" => Some("spirit message \"n\""),
            "a" => Some("spirit message \"a\""),
            "l" => Some("spirit message \"l\""),
            _ => None,
        };
        alias_target.and_then(|target| self.name_to_id.get(target).copied())
    }

    pub fn lookup_archetype_setcode(&self, name: &str) -> Option<u16> {
        self.archetype_by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .or_else(|| self.ner.lookup_exact(name).and_then(|e| e.setcode))
    }

    /// Finds all non-Token cards (excluding `exclude_card_id`) whose effect description
    /// contains `needle` (case-insensitive), used for Counter and Token requirement lookups.
    pub fn find_cards_with_desc_substring(
        &self,
        needle: &str,
        exclude_card_id: u32,
    ) -> Vec<&CardData> {
        let needle_lower = needle.to_ascii_lowercase();
        self.cards
            .iter()
            .filter(|c| {
                c.id != exclude_card_id
                    && !c.card_type.contains(CardType::TOKEN)
                    && c.desc.to_ascii_lowercase().contains(&needle_lower)
            })
            .collect()
    }

    /// Returns true if `source_card_id`'s compiled AST contains `EntitySpan::Card { id: mentioned_card_id }`.
    pub fn card_mentions(&self, source_card_id: u32, mentioned_card_id: u32) -> bool {
        self.mentions_index
            .get(&mentioned_card_id)
            .map(|set| set.contains(&source_card_id))
            .unwrap_or(false)
    }

    /// Evaluates a `CardQuery` against all cards in the index, returning matching cards sorted by name.
    pub fn evaluate_query(&self, query: &CardQuery) -> Vec<&CardData> {
        let mut matches: Vec<&CardData> = self
            .cards
            .iter()
            .filter(|c| query.matches(c, self))
            .collect();
        matches.sort_by(|a, b| a.name.cmp(&b.name));
        matches
    }

    /// Parses `!setname 0x... <name>` lines from ProjectIgnis `strings.conf`.
    pub fn parse_strings_conf(conf_text: &str) -> Vec<ArchetypeEntry> {
        let mut entries = Vec::new();
        for line in conf_text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("!setname ") {
                let rest = rest.trim_start();
                let mut parts = rest.splitn(2, char::is_whitespace);
                let Some(hex_part) = parts.next() else {
                    continue;
                };
                let Some(name_part) = parts.next() else {
                    continue;
                };
                let hex_clean = hex_part
                    .strip_prefix("0x")
                    .or_else(|| hex_part.strip_prefix("0X"))
                    .unwrap_or(hex_part);
                let Ok(setcode) = u16::from_str_radix(hex_clean, 16) else {
                    continue;
                };
                // Strip optional trailing tab/comment in strings.conf (e.g. `0x10a2 Dark Magician\t...`)
                let clean_name = name_part.split('\t').next().unwrap_or(name_part).trim();
                if !clean_name.is_empty() {
                    entries.push(ArchetypeEntry {
                        setcode,
                        name: clean_name.to_string(),
                    });
                }
            }
        }
        entries
    }

    /// Built-in curated card & archetype index covering all card frames (Normal, Effect, Ritual,
    /// Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap) and ruling edge cases (*The Eye of Timaeus*,
    /// *Soul Servant*, *Dark Magical Circle*, *Twin Twisters*, *Dark World Dealings*, *Cyber Dragon*,
    /// *D.D. Crow*, *Number 39: Utopia*, *Astrograf Sorcerer*, *Accesscode Talker*, etc.).
    pub fn builtin_demo_index() -> Self {
        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x20a2,
                name: "Magician Girl".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x30a2,
                name: "Dark Magician Girl".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x62,
                name: "Toon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x1093,
                name: "Cyber Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x93,
                name: "Cyber".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x48,
                name: "Number".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x107f,
                name: "Utopia".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xb2,
                name: "U.A.".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x15,
                name: "B.E.S.".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x6,
                name: "Dark World".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x101,
                name: "Code Talker".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x98,
                name: "Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x13a,
                name: "Palladium".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x17f,
                name: "Labrynth".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x18a,
                name: "Kashtira".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x182,
                name: "Tearlaments".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2e,
                name: "Gravekeeper's".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x10f2,
                name: "Pendulum Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2073,
                name: "Xyz Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2017,
                name: "Synchro Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x1046,
                name: "Fusion Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x20f8,
                name: "Supreme King Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x99,
                name: "Odd-Eyes".to_string(),
            },
        ];

        let cards = vec![
            CardData {
                id: 46986414,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard in terms of attack and defense.".to_string(),
                art: None,
            },
            CardData {
                id: 38033121,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician Girl".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2000,
                def: 1700,
                level: 6,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x30a2_20a2,
                desc: "Gains 300 ATK for every \"Dark Magician\" or \"Magician of Black Chaos\" in the GYs.".to_string(),
                art: None,
            },
            CardData {
                id: 90960358,
                alias: 0,
                conditional_alias: None,
                name: "Toon Dark Magician Girl".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT | CardType::TOON | CardType::SPSUMMON,
                atk: 2000,
                def: 1700,
                level: 6,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x62,
                desc: "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by Tributing 1 monster, while you control \"Toon World\". Gains 300 ATK for every \"Dark Magician\" or \"Magician of Black Chaos\" in the GYs.".to_string(),
                art: None,
            },
            CardData {
                id: 1784686,
                alias: 0,
                conditional_alias: None,
                name: "The Eye of Timaeus".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "(This card is also always treated as \"Legendary Dragon Timaeus\".)\nTarget 1 \"Dark Magician\" monster you control; Fusion Summon 1 Fusion Monster from your Extra Deck that mentions that monster on the field as Fusion Material, using it as the Fusion Material. You can only activate 1 \"The Eye of Timaeus\" per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 23020408,
                alias: 0,
                conditional_alias: None,
                name: "Soul Servant".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Place 1 card on top of the Deck from your hand, Deck, or GY, that is \"Dark Magician\" or mentions \"Dark Magician\" or \"Dark Magician Girl\", except \"Soul Servant\". During your Main Phase: You can banish this card from your GY; draw cards equal to the number of \"Palladium\" monsters, \"Dark Magician\", and/or \"Dark Magician Girl\", with different names, on the field and in the GYs. You can only use this effect of \"Soul Servant\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 47222536,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magical Circle".to_string(),
                card_type: CardType::SPELL | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "When this card is activated: Look at the top 3 cards of your Deck, then you can reveal 1 of them that is \"Dark Magician\" or a Spell/Trap that mentions \"Dark Magician\", and add it to your hand, also place the remaining cards on top of your Deck in any order. If \"Dark Magician\" is Normal or Special Summoned to your field (except during the Damage Step): You can target 1 card your opponent controls; banish it. You can only use each effect of \"Dark Magical Circle\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 48680970,
                alias: 0,
                conditional_alias: None,
                name: "Eternal Soul".to_string(),
                card_type: CardType::TRAP | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Every \"Dark Magician\" in your Monster Zone is unaffected by your opponent's card effects. If this face-up card leaves the field: Destroy all monsters you control. You can only use the following effect of \"Eternal Soul\" once per turn. You can activate 1 of these effects;\n● Special Summon 1 \"Dark Magician\" from your hand or GY.\n● Add 1 \"Dark Magic Attack\" or \"Thousand Knives\" from your Deck to your hand.".to_string(),
                art: None,
            },
            CardData {
                id: 7084129,
                alias: 0,
                conditional_alias: None,
                name: "Magician's Rod".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1600,
                def: 100,
                level: 3,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "When this card is Normal Summoned: You can add 1 Spell/Trap from your Deck to your hand, that mentions \"Dark Magician\". During your opponent's turn, if you activate a Spell/Trap Card or effect while this card is in your GY (except during the Damage Step): You can Tribute 1 Spellcaster monster; add this card to your hand. You can only use each effect of \"Magician's Rod\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 97631303,
                alias: 0,
                conditional_alias: None,
                name: "Magicians' Souls".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 1,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "You can send up to 2 Spells/Traps from your hand and/or field to the GY; draw that many cards. If this card is in your hand: You can send 1 Level 6 or higher Spellcaster monster from your Deck to the GY; activate 1 of these effects;\n● Special Summon this card.\n● Send this card to the GY, then, you can Special Summon 1 \"Dark Magician\" or 1 \"Dark Magician Girl\" from your GY.\nYou can only use each effect of \"Magicians' Souls\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 37818794,
                alias: 0,
                conditional_alias: None,
                name: "Red-Eyes Dark Dragoon".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 3000,
                def: 2500,
                level: 8,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do that, this card gains 1000 ATK.".to_string(),
                art: None,
            },
            CardData {
                id: 43898403,
                alias: 0,
                conditional_alias: None,
                name: "Twin Twisters".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Discard 1 card, then target up to 2 Spells/Traps on the field; destroy them.".to_string(),
                art: None,
            },
            CardData {
                id: 74117290,
                alias: 0,
                conditional_alias: None,
                name: "Dark World Dealings".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x6,
                desc: "Each player draws 1 card, then each player discards 1 card.".to_string(),
                art: None,
            },
            CardData {
                id: 70095154,
                alias: 0,
                conditional_alias: None,
                name: "Cyber Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2100,
                def: 1600,
                level: 5,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0x1093,
                desc: "If only your opponent controls a monster, you can Special Summon this card (from your hand).".to_string(),
                art: None,
            },
            CardData {
                id: 23893227,
                alias: 0,
                conditional_alias: None,
                name: "Cyber Dragon Core".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 400,
                def: 1500,
                level: 2,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0x1093,
                desc: "When this card is Normal Summoned: Add 1 \"Cyber\" Spell/Trap from your Deck to your hand. If only your opponent controls a monster: You can banish this card from your GY; Special Summon 1 \"Cyber Dragon\" monster from your Deck. You can only use 1 \"Cyber Dragon Core\" effect per turn, and only once that turn. This card's name becomes \"Cyber Dragon\" while on the field or in the GY.".to_string(),
                art: None,
            },
            CardData {
                id: 84013237,
                alias: 0,
                conditional_alias: None,
                name: "Number 39: Utopia".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 4,
                race: Race::WARRIOR,
                attribute: Attribute::LIGHT,
                setcode: 0x107f_0048,
                desc: "2 Level 4 monsters\nWhen a monster declares an attack: You can detach 1 material from this card; negate the attack. If this card is targeted for an attack, while it has no material: Destroy this card.".to_string(),
                art: None,
            },
            CardData {
                id: 76794549,
                alias: 0,
                conditional_alias: None,
                name: "Astrograph Sorcerer".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                // Level 7, Left Scale 1, Right Scale 1
                level: 7 | (1 << 24) | (1 << 16),
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "[ Pendulum Effect ]\nDuring your Main Phase: You can destroy this card, and if you do, take 1 \"Stargazer Magician\" from your hand or Deck, and either place it in your Pendulum Zone or Special Summon it. You can only use this effect of \"Astrograph Sorcerer\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nIf a card(s) you control is destroyed by battle or card effect: You can Special Summon this card from your hand, then you can choose 1 monster in the GY, Extra Deck, or that is banished, and that was destroyed this turn, and add 1 monster with the same name from your Deck to your hand. You can banish this card you control, plus 4 monsters from your hand, field, and/or GY (1 each with \"Pendulum Dragon\", \"Xyz Dragon\", \"Synchro Dragon\", and \"Fusion Dragon\" in their names); Special Summon 1 \"Supreme King Z-ARC\" from your Extra Deck. (This is treated as a Fusion Summon.)".to_string(),
                art: None,
            },
            CardData {
                id: 94415058,
                alias: 0,
                conditional_alias: None,
                name: "Stargazer Magician".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 1200,
                def: 2400,
                level: 5 | (1 << 24) | (1 << 16),
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x98,
                desc: "[ Pendulum Effect ]\nIf a Pendulum Monster you control battles, your opponent cannot activate Spell Cards until the end of the Damage Step. Unless you have a \"Magician\" card or \"Odd-Eyes\" card in your other Pendulum Zone, this card's Pendulum Scale becomes 4.\n----------------------------------------\n[ Monster Effect ]\nOnce per turn, when exactly 1 other Pendulum Monster you control (and no other cards) is returned to your hand by an opponent's card effect (except during the Damage Step): You can Special Summon 1 monster from your hand with the same name as that returned to the hand.".to_string(),
                art: None,
            },
            CardData {
                id: 13331639,
                alias: 0,
                conditional_alias: None,
                name: "Supreme King Z-ARC".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::PENDULUM | CardType::EFFECT,
                atk: 4000,
                def: 4000,
                level: 12 | (1 << 24) | (1 << 16),
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0xf8,
                desc: "[ Pendulum Effect ]\nFusion, Synchro, and Xyz Monsters your opponent controls cannot activate their effects. Once per turn, when a card(s) is added from the Main Deck to your opponent's hand (except during the Draw Phase or the Damage Step): You can destroy that card(s).\n----------------------------------------\n[ Monster Effect ]\n4 Dragon monsters (1 Fusion, 1 Synchro, 1 Xyz, and 1 Pendulum)\nMust be Fusion Summoned. If this card is Special Summoned: Destroy all cards your opponent controls. Cannot be destroyed by your opponent's card effects. Your opponent cannot target this card with card effects. When this card destroys an opponent's monster by battle: You can Special Summon 1 \"Supreme King Dragon\" monster from your Deck or Extra Deck. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone.".to_string(),
                art: None,
            },
            CardData {
                id: 16178681,
                alias: 0,
                conditional_alias: None,
                name: "Odd-Eyes Pendulum Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 7 | (4 << 24) | (4 << 16),
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x10f2_0099,
                desc: "[ Pendulum Effect ]\nYou can reduce the battle damage you take from an attack involving a Pendulum Monster you control to 0. During your End Phase: You can destroy this card, and if you do, add 1 Pendulum Monster with 1500 or less ATK from your Deck to your hand. You can only use each Pendulum Effect of \"Odd-Eyes Pendulum Dragon\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nIf this card battles an opponent's monster, any battle damage this card inflicts to your opponent is doubled.".to_string(),
                art: None,
            },
            CardData {
                id: 16195942,
                alias: 0,
                conditional_alias: None,
                name: "Dark Rebellion Xyz Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 4,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x2073,
                desc: "2 Level 4 monsters\nYou can detach 2 materials from this card, then target 1 face-up monster your opponent controls; its ATK becomes half its current ATK, and if it does, this card gains that lost ATK.".to_string(),
                art: None,
            },
            CardData {
                id: 82044279,
                alias: 0,
                conditional_alias: None,
                name: "Clear Wing Synchro Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 7,
                race: Race::DRAGON,
                attribute: Attribute::WIND,
                setcode: 0x2017,
                desc: "1 Tuner + 1+ non-Tuner monsters\nOnce per turn, when another Level 5 or higher monster activates its effect on the field (Quick Effect): You can negate the activation, and if you do, destroy it. Once per turn, when a monster effect is activated that targets 1 Level 5 or higher monster on the field (and no other cards) (Quick Effect): You can negate the activation, and if you do, destroy it. If this card's effect destroys a monster, this card gains ATK equal to the destroyed monster's original ATK until the end of this turn.".to_string(),
                art: None,
            },
            CardData {
                id: 41209827,
                alias: 0,
                conditional_alias: None,
                name: "Starving Venom Fusion Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 2800,
                def: 2000,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x1046,
                desc: "2 DARK monsters on the field, except Tokens\nIf this card is Fusion Summoned: You can make this card gain ATK equal to 1 opponent's Special Summoned monster, until the end of this turn. Once per turn: You can target 1 Level 5 or higher monster your opponent controls; until the End Phase, this card's name becomes that monster's original name, and replace this effect with that monster's original effects. If this Fusion Summoned card is destroyed: You can destroy all your opponent's Special Summoned monsters.".to_string(),
                art: None,
            },
            CardData {
                id: 86066372,
                alias: 0,
                conditional_alias: None,
                name: "Accesscode Talker".to_string(),
                card_type: CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                atk: 2300,
                def: (LinkMarkers::TOP | LinkMarkers::LEFT | LinkMarkers::RIGHT | LinkMarkers::BOTTOM).bits() as i32,
                level: 4,
                race: Race::CYBERSE,
                attribute: Attribute::DARK,
                setcode: 0x101,
                desc: "2+ Effect Monsters\nYour opponent cannot activate cards or effects in response to this card's effect activations. If this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000. You can banish 1 Link Monster from your field or GY; destroy 1 card your opponent controls, also for the rest of this turn, you cannot banish monsters with that same Attribute to activate this effect of \"Accesscode Talker\".".to_string(),
                art: None,
            },
            CardData {
                id: 44508094,
                alias: 0,
                conditional_alias: None,
                name: "Stardust Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::WIND,
                setcode: 0,
                desc: "1 Tuner + 1+ non-Tuner monsters\nWhen a card or effect is activated that would destroy a card(s) on the field (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy it. During the End Phase, if this effect was activated this turn (and was not negated): You can Special Summon this card from your GY.".to_string(),
                art: None,
            },
            CardData {
                id: 55410871,
                alias: 0,
                conditional_alias: None,
                name: "Blue-Eyes Chaos MAX Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                atk: 4000,
                def: 0,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "You can Ritual Summon this card with \"Chaos Form\". Must be Ritual Summoned. Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. If this card attacks a Defense Position monster, inflict double piercing battle damage to your opponent.".to_string(),
                art: None,
            },
            CardData {
                id: 92714517,
                alias: 0,
                conditional_alias: None,
                name: "Big Welcome Labrynth".to_string(),
                card_type: CardType::TRAP,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x117f,
                desc: "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY, then return 1 monster you control to the hand. You can banish this card from your GY, then target 1 Fiend monster you control, or, if you control a Level 8 or higher Fiend monster, you can target 1 card your opponent controls instead; return that card to the hand. You can only use 1 \"Big Welcome Labrynth\" effect per turn, and only once that turn.".to_string(),
                art: None,
            },
            CardData {
                id: 81497285,
                alias: 0,
                conditional_alias: None,
                name: "Lady Labrynth of the Silver Castle".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 3000,
                def: 2900,
                level: 8,
                race: Race::FIEND,
                attribute: Attribute::DARK,
                setcode: 0x17f,
                desc: "While you control a Set card, your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. You can only use each of the following effects of \"Lady Labrynth of the Silver Castle\" once per turn. If a \"Labrynth\" card or effect or a Normal Trap Card was activated this turn, except \"Lady Labrynth of the Silver Castle\" (Quick Effect): You can Special Summon this card from your hand in Defense Position. When a Normal Trap Card is activated (Quick Effect): You can Set 1 Normal Trap with a different name directly from your Deck.".to_string(),
                art: None,
            },
            CardData {
                id: 41420027,
                alias: 0,
                conditional_alias: None,
                name: "Solemn Judgment".to_string(),
                card_type: CardType::TRAP | CardType::COUNTER,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "When a monster(s) would be Summoned, OR a Spell/Trap Card is activated: Pay half your LP; negate the Summon or activation, and if you do, destroy that card.".to_string(),
                art: None,
            },
            CardData {
                id: 24224830,
                alias: 0,
                conditional_alias: None,
                name: "Called by the Grave".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Target 1 monster in your opponent's GY; banish it, and if you do, until the end of the next turn, its effects are negated, as well as the activated effects and effects on the field of monsters with the same original name.".to_string(),
                art: None,
            },
            CardData {
                id: 47355498,
                alias: 0,
                conditional_alias: None,
                name: "Necrovalley".to_string(),
                card_type: CardType::SPELL | CardType::FIELD,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x91,
                desc: "All \"Gravekeeper's\" monsters gain 500 ATK/DEF. Cards in the GY cannot be banished. Negate any card effect that would move a card in the GY to a different place. Negate any card effect that changes Types or Attributes in the GY.".to_string(),
                art: None,
            },
            CardData {
                id: 82732705,
                alias: 0,
                conditional_alias: None,
                name: "Skill Drain".to_string(),
                card_type: CardType::TRAP | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field (but their effects can still be activated).".to_string(),
                art: None,
            },
            CardData {
                id: 32909498,
                alias: 0,
                conditional_alias: None,
                name: "Kashtira Fenrir".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2400,
                def: 2400,
                level: 7,
                race: Race::PSYCHIC,
                attribute: Attribute::EARTH,
                setcode: 0x18a,
                desc: "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Fenrir\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down.".to_string(),
                art: None,
            },
            CardData {
                id: 14558127,
                alias: 0,
                conditional_alias: None,
                name: "Ash Blossom & Joyous Spring".to_string(),
                card_type: CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
                atk: 0,
                def: 1800,
                level: 3,
                race: Race::ZOMBIE,
                attribute: Attribute::FIRE,
                setcode: 0,
                desc: "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card(s) from the Deck to the hand.\n● Special Summon a Monster Card(s) from the Deck.\n● Send a card(s) from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 92731385,
                alias: 0,
                conditional_alias: None,
                name: "Tearlaments Kitkallos".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 2300,
                def: 1200,
                level: 5,
                race: Race::AQUA,
                attribute: Attribute::DARK,
                setcode: 0x182,
                desc: "1 \"Tearlaments\" monster + 1 Aqua monster\nIf this card is Special Summoned: You can take 1 \"Tearlaments\" card from your Deck, and either add it to your hand or send it to the GY. You can target 1 monster you control; Special Summon 1 \"Tearlaments\" monster from your hand or GY, and if you do, send the targeted monster to the GY. If this card is sent to the GY by card effect: You can send the top 5 cards of your Deck to the GY. You can only use each effect of \"Tearlaments Kitkallos\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 84815190,
                alias: 0,
                conditional_alias: None,
                name: "Baronne de Fleur".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 3000,
                def: 2400,
                level: 10,
                race: Race::WARRIOR,
                attribute: Attribute::WIND,
                setcode: 0,
                desc: "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can target 1 card on the field; destroy it. Once while face-up on the field, when a card or effect is activated (Quick Effect): You can negate the activation, and if you do, destroy that card. You can only use the previous effect of \"Baronne de Fleur\" once per turn. Once per turn, during the Standby Phase: You can target 1 Level 9 or lower monster in your GY; return this card to the Extra Deck, and if you do, Special Summon that monster.".to_string(),
                art: None,
            },
            CardData {
                id: 90448279,
                alias: 0,
                conditional_alias: None,
                name: "Divine Arsenal AA-ZEUS - Sky Thunder".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 3000,
                def: 3000,
                level: 12,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0,
                desc: "2 Level 12 monsters\nOnce per turn, if an Xyz Monster battled this turn, you can also Xyz Summon \"Divine Arsenal AA-ZEUS - Sky Thunder\" by using 1 Xyz Monster you control as material. (Transfer its materials to this card.) (Quick Effect): You can detach 2 materials from this card; send all other cards from the field to the GY. Once per turn, if another card(s) you control is destroyed by battle or an opponent's card effect: You can attach 1 card from your hand, Deck, or Extra Deck to this card as material.".to_string(),
                art: None,
            },
            CardData {
                id: 29301450,
                alias: 0,
                conditional_alias: None,
                name: "S:P Little Knight".to_string(),
                card_type: CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                atk: 1600,
                def: (LinkMarkers::LEFT | LinkMarkers::RIGHT).bits() as i32,
                level: 2,
                race: Race::WARRIOR,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.".to_string(),
                art: None,
            },
            CardData {
                id: 84211599,
                alias: 0,
                conditional_alias: None,
                name: "Pot of Prosperity".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.".to_string(),
                art: None,
            },
            CardData {
                id: 3285552,
                alias: 0,
                conditional_alias: None,
                name: "Adventurer Token".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL | CardType::TOKEN,
                atk: 2000,
                def: 2000,
                level: 4,
                race: Race::FAIRY,
                attribute: Attribute::EARTH,
                setcode: 0,
                desc: "This card can be used as an \"Adventurer Token\".".to_string(),
                art: None,
            },
        ];

        Self::from_cards_and_archetypes(cards, archetypes)
    }
}

/// Returns `true` when a quoted card span at `span` inside `raw_text` appears inside
/// an OPT restriction phrase (`"this effect of \"...\""`, `"only use ... \"...\""`, `"activate 1 \"...\" per turn"`)
/// or a self-exclusion clause (`", except \"...\""`).
pub fn is_restriction_self_reference(raw_text: &str, span: crate::types::Span) -> bool {
    let end = span.start.min(raw_text.len());
    let mut start = end.saturating_sub(80);
    while start < end && !raw_text.is_char_boundary(start) {
        start += 1;
    }
    let prefix_lower = raw_text[start..end].to_ascii_lowercase();
    if prefix_lower.contains("this effect of")
        || prefix_lower.contains("following effect of")
        || prefix_lower.contains("each effect of")
        || prefix_lower.contains("previous effect of")
        || prefix_lower.contains("pendulum effect of")
        || prefix_lower.contains("monster effect of")
        || prefix_lower.contains("only use")
        || prefix_lower.contains("only activate")
        || prefix_lower.contains("only special summon")
        || prefix_lower.contains("only control 1")
        || prefix_lower.contains("always treated as")
        || prefix_lower.trim_end().ends_with("except")
    {
        return true;
    }

    let s_start = span.end.min(raw_text.len());
    let mut s_end = (s_start + 36).min(raw_text.len());
    while s_end > s_start && !raw_text.is_char_boundary(s_end) {
        s_end -= 1;
    }
    let suffix_lower = raw_text[s_start..s_end].to_ascii_lowercase();
    suffix_lower.starts_with(" once per turn")
        || suffix_lower.starts_with(" per turn")
        || suffix_lower.starts_with(" effect per turn")
}

#[allow(clippy::type_complexity)]
fn build_lookup_tables(
    cards: &[CardData],
    archetypes: &[ArchetypeEntry],
) -> (
    HashMap<u32, usize>,
    HashMap<String, u32>,
    HashMap<String, u16>,
    NerEngine,
) {
    let mut by_id = HashMap::with_capacity(cards.len());
    let mut name_to_id = HashMap::with_capacity(cards.len());
    for (idx, card) in cards.iter().enumerate() {
        by_id.insert(card.id, idx);
        name_to_id
            .entry(card.name.to_ascii_lowercase())
            .or_insert_with(|| card.canonical_id());
    }

    let mut archetype_by_name = HashMap::with_capacity(archetypes.len());
    for arch in archetypes {
        archetype_by_name.insert(arch.name.to_ascii_lowercase(), arch.setcode);
    }

    let ner = build_ner_engine(cards, archetypes, &archetype_by_name);
    (by_id, name_to_id, archetype_by_name, ner)
}

fn build_ner_engine(
    cards: &[CardData],
    archetypes: &[ArchetypeEntry],
    archetype_by_name: &HashMap<String, u16>,
) -> NerEngine {
    let mut entries: Vec<GazetteerEntry> = Vec::with_capacity(cards.len() + archetypes.len());
    let mut seen: HashMap<String, usize> = HashMap::with_capacity(cards.len() + archetypes.len());

    for card in cards {
        let key = card.name.to_ascii_lowercase();
        let setcode = archetype_by_name.get(&key).copied();
        if let Some(&existing_idx) = seen.get(&key) {
            if entries[existing_idx].card_id.is_none() {
                entries[existing_idx].card_id = Some(card.canonical_id());
            }
        } else {
            let idx = entries.len();
            entries.push(GazetteerEntry {
                canonical_name: card.name.clone(),
                card_id: Some(card.canonical_id()),
                setcode,
                is_counter: false,
            });
            seen.insert(key, idx);
        }
    }

    for arch in archetypes {
        let key = arch.name.to_ascii_lowercase();
        if let Some(&existing_idx) = seen.get(&key) {
            if entries[existing_idx].setcode.is_none() {
                entries[existing_idx].setcode = Some(arch.setcode);
            }
        } else {
            let idx = entries.len();
            entries.push(GazetteerEntry {
                canonical_name: arch.name.clone(),
                card_id: None,
                setcode: Some(arch.setcode),
                is_counter: false,
            });
            seen.insert(key, idx);
        }
    }

    NerEngine::from_entries_and_lookup(entries, seen)
}

fn detect_conditional_alias(desc: &str, name_to_id: &HashMap<String, u32>) -> Option<u32> {
    let lower = desc.to_ascii_lowercase();
    for marker in [
        "this card's name becomes \"",
        "this card's name is treated as \"",
    ] {
        if let Some(pos) = lower.find(marker) {
            let q_open = pos + marker.len() - 1;
            if let Some(q_close_rel) = desc[q_open + 1..].find('"') {
                let target_name = &desc[q_open + 1..q_open + 1 + q_close_rel];
                if let Some(&target_id) = name_to_id.get(&target_name.to_ascii_lowercase()) {
                    return Some(target_id);
                }
            }
        }
    }
    None
}
