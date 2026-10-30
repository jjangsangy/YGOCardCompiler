pub mod app;
pub mod bridge;
pub mod components;
pub mod requirements;

pub use crate::app::{
    CorpusCategoryFilter, RequirementPresetKey, Route, SandboxPresetKey, WorkspaceTab,
};
pub use crate::components::psct_inspector::active_query_for_entity;
pub use crate::components::requirement_drawer::{
    expand_requirements_for_drawer, format_friendly_group_title,
};
pub use crate::requirements::{build_resolved_requirements, CardSummary, ResolvedRequirementSet};

use serde::Serialize;
use wasm_bindgen::prelude::*;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::rate_limiter::MAX_PAGE_DOWNLOAD_CARDS;
use ygo_psct_core::svg_card::{compute_card_svg_layout, CardSvgLayout};
use ygo_psct_core::types::{Attribute, Block, CardData, CardDocument, CardType, Race};
use ygo_psct_core::visualizer::VisualStep;
use ygo_psct_core::{compile_card, compile_card_text};

/// Mounts the declarative Dioxus web application onto `#app` in the browser DOM.
#[wasm_bindgen]
pub fn mount_dioxus_app() {
    dioxus_web::launch::launch_cfg(app::App, dioxus_web::Config::new().rootname("app"));
}

#[derive(Serialize)]
pub struct CompiledCardBundle<'a> {
    pub card: &'a CardData,
    pub card_type_bits: u32,
    pub attribute_name: &'static str,
    pub race_name: &'static str,
    pub document: CardDocument,
    pub lossless_verified: bool,
    pub reconstructed_len: usize,
    pub leaf_span_count: usize,
    pub effect_count: usize,
    pub entity_count: usize,
    pub svg_layout: CardSvgLayout,
    pub visual_steps: Vec<VisualStep>,
    pub resolved_requirements: Vec<ResolvedRequirementSet>,
}

#[wasm_bindgen]
pub struct WasmPsctEngine {
    index: CardIndex,
}

impl Default for WasmPsctEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmPsctEngine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            index: CardIndex::builtin_demo_index(),
        }
    }

    /// Loads a binary `cards-index.bin` snapshot into WASM memory, replacing the built-in starter index.
    pub fn load_index_bytes(&mut self, bytes: &[u8]) -> Result<usize, JsValue> {
        let loaded = CardIndex::from_bincode_bytes(bytes)
            .map_err(|e| JsValue::from_str(&format!("Failed to decode cards-index.bin: {e}")))?;
        let count = loaded.cards().len();
        self.index = loaded;
        Ok(count)
    }

    pub fn card_count(&self) -> usize {
        self.index.cards().len()
    }

    /// Searches cards by fuzzy card-name matching and returns a ranked JSON array of `CardSummary`
    /// capped to `MAX_PAGE_DOWNLOAD_CARDS` (256) per page.
    pub fn search_cards_json(&self, query: &str, limit: usize) -> String {
        let max = if limit == 0 {
            MAX_PAGE_DOWNLOAD_CARDS
        } else {
            limit.min(MAX_PAGE_DOWNLOAD_CARDS)
        };
        let (_, matched) = self.index.search_cards_by_name(query, None, max);
        let results: Vec<CardSummary> = matched.into_iter().map(CardSummary::from).collect();
        serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string())
    }

    /// Returns the O(1) `ArtPointer` (`{ chunk_id, offset, length }`) for a card as JSON.
    pub fn get_art_pointer_json(&self, card_id: u32) -> String {
        let ptr = self.index.get_card(card_id).and_then(|c| c.art);
        serde_json::to_string(&ptr).unwrap_or_else(|_| "null".to_string())
    }

    /// Compiles a card by its 8-digit Passcode and returns the full `CompiledCardBundle` JSON.
    pub fn compile_card_by_id_json(
        &self,
        card_id: u32,
        art_url: Option<String>,
    ) -> Result<String, JsValue> {
        let card = self
            .index
            .get_card(card_id)
            .ok_or_else(|| JsValue::from_str(&format!("Card ID {card_id} not found")))?;
        let doc = compile_card(card, Some(&self.index));
        let bundle = build_compiled_bundle(card, doc, art_url.as_deref(), &self.index);
        serde_json::to_string(&bundle).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Compiles arbitrary custom PSCT text live and returns a `CompiledCardBundle` JSON.
    pub fn compile_custom_text_json(
        &self,
        name: &str,
        raw_text: &str,
        card_type_bits: u32,
        level: u32,
        atk: i32,
        def: i32,
    ) -> String {
        let card_type = CardType::from_bits_truncate(card_type_bits);
        let synthetic_card = CardData {
            id: 99999999,
            alias: 0,
            conditional_alias: None,
            name: if name.trim().is_empty() {
                "Custom PSCT Card".to_string()
            } else {
                name.to_string()
            },
            card_type,
            atk,
            def,
            level,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0,
            desc: raw_text.to_string(),
            art: None,
        };
        let doc = compile_card_text(raw_text, Some(card_type), Some(&self.index));
        let bundle = build_compiled_bundle(&synthetic_card, doc, None, &self.index);
        serde_json::to_string(&bundle).unwrap_or_else(|_| "{}".to_string())
    }

    /// Evaluates a serialized `CardQuery` JSON against the in-memory `CardIndex`.
    pub fn evaluate_query_json(&self, query_json: &str) -> Result<String, JsValue> {
        let query: CardQuery = serde_json::from_str(query_json)
            .map_err(|e| JsValue::from_str(&format!("Invalid CardQuery JSON: {e}")))?;
        let cards = self.evaluate_query_summaries(&query);
        serde_json::to_string(&cards).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Returns all cards in the index that mention `card_id` (`EntitySpan::Card`), enforcing *The Eye of Timaeus* rule.
    pub fn query_mentions_card_json(&self, card_id: u32) -> String {
        let cards = self.evaluate_query_summaries(&CardQuery::MentionsCard(card_id));
        serde_json::to_string(&cards).unwrap_or_else(|_| "[]".to_string())
    }

    /// Returns all cards in the index belonging to the given archetype.
    pub fn query_archetype_json(&self, name: &str, setcode: Option<u16>) -> String {
        let cards = self.evaluate_query_summaries(&CardQuery::Archetype {
            name: name.to_string(),
            setcode,
        });
        serde_json::to_string(&cards).unwrap_or_else(|_| "[]".to_string())
    }
}

impl WasmPsctEngine {
    fn evaluate_query_summaries(&self, query: &CardQuery) -> Vec<CardSummary> {
        self.index
            .evaluate_query(query)
            .into_iter()
            .map(CardSummary::from)
            .collect()
    }
}

pub fn build_compiled_bundle<'a>(
    card: &'a CardData,
    doc: CardDocument,
    _art_url: Option<&str>,
    index: &CardIndex,
) -> CompiledCardBundle<'a> {
    let reconstructed = doc.reconstruct();
    let lossless_verified = reconstructed == doc.raw_text;
    let reconstructed_len = reconstructed.len();
    let leaf_span_count = doc.leaf_spans().len();
    let effect_count = doc
        .pendulum_blocks
        .iter()
        .chain(doc.monster_blocks.iter())
        .filter(|b| matches!(b, Block::NumberedEffect { .. }))
        .count();
    let entity_count = doc.all_entities().len();

    let svg_layout = compute_card_svg_layout(card);
    let visual_steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
    let resolved_requirements = build_resolved_requirements(card, &doc, index);

    CompiledCardBundle {
        card,
        card_type_bits: card.card_type.bits(),
        attribute_name: card.attribute.display_name(),
        race_name: card.race.display_name(),
        document: doc,
        lossless_verified,
        reconstructed_len,
        leaf_span_count,
        effect_count,
        entity_count,
        svg_layout,
        visual_steps,
        resolved_requirements,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_engine_compiles_card_and_resolves_requirements() {
        let engine = WasmPsctEngine::new();
        assert!(engine.card_count() >= 18);

        let bundle_json = engine
            .compile_card_by_id_json(23020408, None)
            .expect("Soul Servant compiles");
        assert!(bundle_json.contains("Soul Servant"));
        assert!(bundle_json.contains("Cards mentioning \\\"Dark Magician\\\""));
        assert!(bundle_json.contains("\\\"Palladium\\\" monsters"));
        assert!(bundle_json.contains("svg_layout"));
        assert!(!bundle_json.contains("monsterss"));
        assert!(!bundle_json.contains("DARK monster"));
        assert!(!bundle_json.contains("Cards mentioning \\\"Soul Servant\\\""));

        let timaeus_json = engine
            .compile_card_by_id_json(1784686, None)
            .expect("The Eye of Timaeus compiles");
        assert!(timaeus_json.contains("Cost/Target Filter: \\\"Dark Magician\\\" monster"));
        assert!(!timaeus_json.contains("DARK monster"));
        assert!(!timaeus_json.contains("Cards mentioning \\\"The Eye of Timaeus\\\""));

        let cyber_core_json = engine
            .compile_card_by_id_json(23893227, None)
            .expect("Cyber Dragon Core compiles");
        assert!(cyber_core_json.contains("Resolution Filter: \\\"Cyber\\\" Spell/Trap"));
        assert!(cyber_core_json.contains("Resolution Filter: \\\"Cyber Dragon\\\" monster"));
        assert!(!cyber_core_json.contains("Dragon monster"));
        assert!(!cyber_core_json.contains("Cards mentioning \\\"Cyber Dragon Core\\\""));

        let accesscode_json = engine
            .compile_card_by_id_json(86066372, None)
            .expect("Accesscode Talker compiles");
        assert!(!accesscode_json.contains("Cards mentioning \\\"Accesscode Talker\\\""));
        assert_eq!(engine.query_mentions_card_json(86066372), "[]");

        let mentions_dm = engine.query_mentions_card_json(46986414);
        assert!(mentions_dm.contains("Soul Servant"));
        assert!(!mentions_dm.contains("The Eye of Timaeus"));
    }

    #[test]
    fn dioxus_ast_indexer_and_conjunction_frames_align_with_visual_steps() {
        let index = CardIndex::builtin_demo_index();
        for card in index.cards() {
            let doc = compile_card(card, Some(&index));
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let mut cursor = 0usize;
            let _pend = components::psct_inspector::index_blocks_with_offset(
                &doc.pendulum_blocks,
                &mut cursor,
            );
            let _mon = components::psct_inspector::index_blocks_with_offset(
                &doc.monster_blocks,
                &mut cursor,
            );
            assert_eq!(
                cursor,
                steps.len(),
                "Dioxus IndexedBlock step cursor must match total VisualStep count for {}",
                card.name
            );
            let frames = ygo_psct_core::visualizer::build_conjunction_playback_frames(&steps);
            let frame_step_count: usize = frames.iter().map(|f| f.steps.len()).sum();
            assert_eq!(frame_step_count, steps.len());
        }
    }

    #[test]
    fn deduplicates_requirements_and_populates_material_line_query() {
        let index = CardIndex::builtin_demo_index();

        // 1. MaterialLine query populated on Number 39: Utopia ("2 Level 4 monsters")
        let utopia = index.get_card(84013237).expect("Utopia exists");
        let utopia_doc = compile_card(utopia, Some(&index));
        assert!(matches!(
            utopia_doc.monster_blocks.first(),
            Some(Block::MaterialLine { query: Some(_), .. })
        ));

        // 2. Tearlaments Kitkallos deduplicates identical Archetype queries between clause and entity pass
        let kit_card = CardData {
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
            setcode: 0,
            desc: "1 \"Tearlaments\" monster + 1 Aqua monster\nIf this card is Special Summoned: You can take 1 \"Tearlaments\" card from your Deck, and either add it to your hand or send it to the GY. You can target 1 monster you control; Special Summon 1 \"Tearlaments\" monster from your hand or GY, and if you do, send the targeted monster to the GY. If this card is sent to the GY by card effect: You can send the top 5 cards of your Deck to the GY. You can only use each effect of \"Tearlaments Kitkallos\" once per turn.".to_string(),
            art: None,
        };
        let kit_doc = compile_card(&kit_card, Some(&index));
        let kit_reqs = build_resolved_requirements(&kit_card, &kit_doc, &index);
        assert_eq!(kit_reqs.len(), 3);
        assert_eq!(kit_reqs[0].label, "Resolution Filter: \"Tearlaments\" card");
        assert_eq!(
            kit_reqs[1].label,
            "Resolution Filter: \"Tearlaments\" monster"
        );
        assert_eq!(kit_reqs[2].label, "Material Filter: Aqua monster");

        // 3. Category-scoped MentionsCard query includes category in label and suppresses redundant un-scoped MentionsCard
        let circle = index.get_card(47222536).expect("Dark Magical Circle");
        let circle_doc = compile_card(circle, Some(&index));
        let circle_reqs = build_resolved_requirements(circle, &circle_doc, &index);
        assert!(circle_reqs
            .iter()
            .any(|r| r.label == "Resolution Filter: Spell/Trap that mentions \"Dark Magician\""));

        // 4. Cropped artwork URLs resolve synchronously in O(1) to images.ygoprodeck.com
        let lab = index.get_card(92714517).expect("Big Welcome Labrynth");
        assert_eq!(
            components::resolve_card_art_url_from_ptr(lab.id, lab.art).as_deref(),
            Some("https://images.ygoprodeck.com/images/cards_cropped/92714517.jpg")
        );
        assert_eq!(
            components::resolve_card_art_url_from_ptr(99999999, None),
            None
        );

        // 5. Local search filtering and <= 256 pagination cap on resolved requirement sets
        let dm_req = circle_reqs
            .iter()
            .find(|r| r.label == "Resolution Filter: Spell/Trap that mentions \"Dark Magician\"")
            .expect("Dark Magical Circle has Spell/Trap that mentions Dark Magician requirement");
        let filtered =
            components::requirement_drawer::filter_similar_cards(&dm_req.cards, "Soul Servant");
        assert!(!filtered.is_empty());
        assert!(filtered.iter().all(|c| c.name.contains("Soul Servant")));

        let page_slice = ygo_psct_core::rate_limiter::paginate_items(&dm_req.cards, 0, 500);
        assert!(page_slice.items.len() <= MAX_PAGE_DOWNLOAD_CARDS);

        // 6. Fuzzy name-only search in WasmPsctEngine::search_cards_json
        let engine = WasmPsctEngine::new();
        let sp_json = engine.search_cards_json("sp little knight", 5);
        assert!(sp_json.contains("S:P Little Knight"));
        let baronne_json = engine.search_cards_json("barone de fluer", 5);
        assert!(baronne_json.contains("Baronne de Fleur"));
        let desc_only_json = engine.search_cards_json("excavate", 10);
        assert!(!desc_only_json.contains("Pot of Prosperity"));
    }

    #[test]
    fn astrograph_sorcerer_and_corpus_selectable_entities_open_related_cards_entries() {
        let index = CardIndex::builtin_demo_index();
        let astro = index.get_card(76794549).expect("Astrograph Sorcerer");
        let astro_doc = compile_card(astro, Some(&index));
        let astro_reqs = build_resolved_requirements(astro, &astro_doc, &index);

        // 1. Default Related Cards drawer for Astrograph Sorcerer includes all 4 Dragon groups + named cards
        let default_drawer = expand_requirements_for_drawer(astro.id, &astro_reqs, None, &index);
        let default_titles: Vec<String> = default_drawer
            .iter()
            .map(|r| format_friendly_group_title(&r.label))
            .collect();
        for expected_title in [
            "Specifically Named Cards",
            "\"Pendulum Dragon\" Monsters",
            "\"Xyz Dragon\" Monsters",
            "\"Synchro Dragon\" Monsters",
            "\"Fusion Dragon\" Monsters",
        ] {
            let group = default_drawer
                .iter()
                .find(|r| format_friendly_group_title(&r.label) == expected_title)
                .unwrap_or_else(|| {
                    panic!(
                        "Astrograph Sorcerer Related Cards missing '{expected_title}' in {default_titles:?}"
                    )
                });
            assert!(
                !group.cards.is_empty(),
                "Related Cards group '{expected_title}' on Astrograph Sorcerer must not be empty"
            );
        }

        // 2. Selecting each selectable entity in Astrograph Sorcerer resolves an ActiveRequirementQuery
        //    and places its corresponding non-empty Related Cards entry at index 0
        let selectable_entities: Vec<_> = astro_doc
            .all_entities()
            .into_iter()
            .filter(|ann| active_query_for_entity(&ann.entity).is_some())
            .collect();
        assert_eq!(
            selectable_entities.len(),
            7,
            "Astrograph Sorcerer must have 7 selectable entities (Stargazer Magician, Astrograph Sorcerer, Pendulum Dragon, Xyz Dragon, Synchro Dragon, Fusion Dragon, Supreme King Z-ARC)"
        );

        for ann in selectable_entities {
            let active_req = active_query_for_entity(&ann.entity)
                .expect("Selectable entity must produce ActiveRequirementQuery");
            let expanded =
                expand_requirements_for_drawer(astro.id, &astro_reqs, Some(&active_req), &index);
            assert!(
                !expanded.is_empty(),
                "Selecting {:?} on Astrograph Sorcerer must produce Related Cards groups",
                ann.entity
            );
            assert!(
                !expanded[0].cards.is_empty(),
                "Top Related Cards group '{}' for {:?} on Astrograph Sorcerer must have matching cards",
                expanded[0].label,
                ann.entity
            );
        }

        // 3. Full 14,139-card corpus invariant: every non-Normal-Monster card in cards-index.bin
        //    has zero unresolved EntitySpan::Card { id: 0 } entities, and selecting any entity
        //    on multi-reference cards opens a non-empty Related Cards entry at index 0.
        let bin_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .join("web/public/data/cards-index.bin");
        if let Ok(bytes) = std::fs::read(&bin_path) {
            let full_index = CardIndex::from_bincode_bytes(&bytes).expect("decode cards-index.bin");
            assert!(full_index.cards().len() > 14000);

            let mut unresolved_effect_cards = Vec::new();
            for card in full_index.cards() {
                if card.card_type.contains(CardType::NORMAL) && !card.card_type.is_pendulum() {
                    continue;
                }
                let doc = compile_card(card, Some(&full_index));
                for ann in doc.all_entities() {
                    if let ygo_psct_core::types::EntitySpan::Card { id: 0, name } = &ann.entity {
                        unresolved_effect_cards.push((card.id, card.name.clone(), name.clone()));
                    }
                }
            }
            assert!(
                unresolved_effect_cards.is_empty(),
                "Found unresolved EntitySpan::Card {{ id: 0 }} in effect cards: {:?}",
                &unresolved_effect_cards[..unresolved_effect_cards.len().min(20)]
            );

            // Check representative complex cards in the full 14k corpus
            for &cid in &[
                76794549u32, // Astrograph Sorcerer
                23020408,    // Soul Servant
                47222536,    // Dark Magical Circle
                1784686,     // The Eye of Timaeus
                92714517,    // Big Welcome Labrynth
                23893227,    // Cyber Dragon Core
                92731385,    // Tearlaments Kitkallos
            ] {
                let c = full_index.get_card(cid).expect("card in full index");
                let doc = compile_card(c, Some(&full_index));
                let reqs = build_resolved_requirements(c, &doc, &full_index);
                for ann in doc.all_entities() {
                    if let Some(active_q) = active_query_for_entity(&ann.entity) {
                        let expanded = expand_requirements_for_drawer(
                            c.id,
                            &reqs,
                            Some(&active_q),
                            &full_index,
                        );
                        assert!(
                            !expanded.is_empty() && !expanded[0].cards.is_empty(),
                            "Card {} ({}) entity {:?} failed to open non-empty Related Cards entry",
                            c.name,
                            c.id,
                            ann.entity
                        );
                    }
                }
            }
        }
    }

    fn query_has_mentions_card(q: &CardQuery) -> bool {
        match q {
            CardQuery::MentionsCard(_) => true,
            CardQuery::And(items) | CardQuery::Or(items) => {
                items.iter().any(query_has_mentions_card)
            }
            CardQuery::Except(base, _) => query_has_mentions_card(base),
            _ => false,
        }
    }

    #[test]
    fn dark_magician_girl_and_mentions_cards_related_groups_invariants() {
        let demo_index = CardIndex::builtin_demo_index();
        let bin_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .join("web/public/data/cards-index.bin");
        let full_index_opt = std::fs::read(&bin_path)
            .ok()
            .and_then(|bytes| CardIndex::from_bincode_bytes(&bytes).ok());

        for index in std::iter::once(&demo_index).chain(full_index_opt.iter()) {
            // 1. Dark Magician Girl (`38033121`):
            //    Must have ONLY `"Specifically Named Cards"` containing Dark Magician (`46986414`)
            //    and Magician of Black Chaos (`30208479`), and NO `"Cards that mention ..."` groups.
            let dmg = index.get_card(38033121).expect("Dark Magician Girl");
            let dmg_doc = compile_card(dmg, Some(index));
            let dmg_reqs = build_resolved_requirements(dmg, &dmg_doc, index);
            let dmg_drawer = expand_requirements_for_drawer(dmg.id, &dmg_reqs, None, index);
            let dmg_titles: Vec<String> = dmg_drawer
                .iter()
                .map(|r| format_friendly_group_title(&r.label))
                .collect();
            assert_eq!(
                dmg_titles,
                vec!["Specifically Named Cards"],
                "Dark Magician Girl must only display 'Specifically Named Cards', got {dmg_titles:?}"
            );
            let dmg_named_ids: Vec<u32> = dmg_drawer[0].cards.iter().map(|c| c.id).collect();
            assert_eq!(
                dmg_named_ids,
                vec![46986414, 30208479],
                "Dark Magician Girl 'Specifically Named Cards' must contain Dark Magician (46986414) and Magician of Black Chaos (30208479)"
            );
            assert!(
                !dmg_drawer.iter().any(|r| query_has_mentions_card(&r.query)
                    || format_friendly_group_title(&r.label).contains("mention")),
                "Dark Magician Girl must have zero 'Cards that mention ...' groups"
            );

            // 2. Cards that genuinely search for cards mentioning "X":
            //    - Magician's Rod (`7084129`): Specifically Named Cards (Dark Magician `46986414`) + Spell/Trap that mentions "Dark Magician"
            let rod = index.get_card(7084129).expect("Magician's Rod");
            let rod_doc = compile_card(rod, Some(index));
            let rod_reqs = build_resolved_requirements(rod, &rod_doc, index);
            let rod_drawer = expand_requirements_for_drawer(rod.id, &rod_reqs, None, index);
            assert_eq!(rod_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                rod_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![46986414]
            );
            assert!(
                rod_drawer.iter().any(|r| {
                    r.label
                        .contains("Spell/Trap that mentions \"Dark Magician\"")
                        && query_has_mentions_card(&r.query)
                        && !r.cards.is_empty()
                }),
                "Magician's Rod must include 'Spell/Trap that mentions \"Dark Magician\"' group"
            );

            //    - Dark Magic Inheritance (`41735184`): Specifically Named Cards (Dark Magician & Dark Magician Girl)
            //      + Spell/Trap that mentions "Dark Magician" + Spell/Trap that mentions "Dark Magician Girl"
            let dmi = index.get_card(41735184).expect("Dark Magic Inheritance");
            let dmi_doc = compile_card(dmi, Some(index));
            let dmi_reqs = build_resolved_requirements(dmi, &dmi_doc, index);
            let dmi_drawer = expand_requirements_for_drawer(dmi.id, &dmi_reqs, None, index);
            assert_eq!(dmi_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                dmi_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![46986414, 38033121]
            );
            assert!(dmi_drawer.iter().any(|r| r
                .label
                .contains("Spell/Trap that mentions \"Dark Magician\"")
                && !r.cards.is_empty()));
            assert!(dmi_drawer.iter().any(|r| {
                r.label
                    .contains("Spell/Trap that mentions \"Dark Magician Girl\"")
                    && !r.cards.is_empty()
            }));

            //    - Elemental HERO Brave Neos (`64655485`): Specifically Named Cards (Elemental HERO Neos `89943723`)
            //      + Spell/Trap that mentions "Elemental HERO Neos" + archetype & material queries
            let brave_neos = index.get_card(64655485).expect("Elemental HERO Brave Neos");
            let bn_doc = compile_card(brave_neos, Some(index));
            let bn_reqs = build_resolved_requirements(brave_neos, &bn_doc, index);
            let bn_drawer = expand_requirements_for_drawer(brave_neos.id, &bn_reqs, None, index);
            assert_eq!(bn_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                bn_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![89943723]
            );
            assert!(bn_drawer.iter().any(|r| {
                r.label
                    .contains("Spell/Trap that mentions \"Elemental HERO Neos\"")
                    && query_has_mentions_card(&r.query)
                    && !r.cards.is_empty()
            }));
            assert!(bn_drawer
                .iter()
                .any(|r| format_friendly_group_title(&r.label) == "\"Neo-Spacian\" Monsters"));
            assert!(bn_drawer
                .iter()
                .any(|r| format_friendly_group_title(&r.label) == "\"HERO\" Monsters"));
            assert!(bn_drawer.iter().any(|r| {
                format_friendly_group_title(&r.label) == "Level 4 or lower Effect Monsters"
            }));

            //    - Red-Eyes Dark Dragoon (`37818794`): Specifically Named Cards (Dark Magician `46986414` & Red-Eyes Black Dragon `74677422`)
            //      + Dragon Effect Monsters (`1 Dragon Effect Monster` from `"Red-Eyes Black Dragon" or 1 Dragon Effect Monster`)
            let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
            let dragoon_doc = compile_card(dragoon, Some(index));
            let dragoon_reqs = build_resolved_requirements(dragoon, &dragoon_doc, index);
            let dragoon_drawer =
                expand_requirements_for_drawer(dragoon.id, &dragoon_reqs, None, index);
            assert_eq!(dragoon_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                dragoon_drawer[0]
                    .cards
                    .iter()
                    .map(|c| c.id)
                    .collect::<Vec<_>>(),
                vec![46986414, 74677422]
            );
            assert!(
                dragoon_drawer.iter().any(|r| {
                    format_friendly_group_title(&r.label) == "Dragon Effect Monsters"
                        && !r.cards.is_empty()
                }),
                "Red-Eyes Dark Dragoon must include non-empty 'Dragon Effect Monsters' group"
            );
        }

        // Subtype-qualified mention headings pluralize cleanly in format_friendly_group_title
        assert_eq!(
            format_friendly_group_title(
                "Cost/Target Filter: Fusion Monster that mentions \"Fallen of Albaz\""
            ),
            "Fusion Monsters that mention \"Fallen of Albaz\""
        );
        assert_eq!(
            format_friendly_group_title(
                "Resolution Filter: Equip Spell that mentions \"Adventurer Token\""
            ),
            "Equip Spells that mention \"Adventurer Token\""
        );
        assert_eq!(
            format_friendly_group_title(
                "Resolution Filter: Continuous Trap that mentions \"Dark Magician\""
            ),
            "Continuous Traps that mention \"Dark Magician\""
        );

        // 3. Corpus-wide invariants across demo_index and a broad slice of full_index:
        //    - Never fabricates transitive `MentionsCard` groups when text has no mentions-marker (`mention` / `list` / `in its text`)
        //    - Never omits `"Specifically Named Cards"` when a card has non-self `EntitySpan::Card` references
        //    - Never emits bare unfiltered `CardQuery::Category(_)` groups or duplicate friendly group titles
        let check_card_invariants = |card: &CardData, index: &CardIndex| {
            let doc = compile_card(card, Some(index));
            let reqs = build_resolved_requirements(card, &doc, index);
            let drawer = expand_requirements_for_drawer(card.id, &reqs, None, index);

            let lower_desc = card.desc.to_ascii_lowercase();
            let has_mentions_marker = lower_desc.contains("mention")
                || lower_desc.contains("list")
                || lower_desc.contains("in its text");

            let mut seen_titles = std::collections::HashSet::new();
            for group in &drawer {
                let title = format_friendly_group_title(&group.label);
                assert!(
                    seen_titles.insert(title.clone()),
                    "Duplicate Related Cards group title '{title}' on card {} ({})",
                    card.id,
                    card.name
                );
                assert!(
                    !matches!(group.query, CardQuery::Category(_)),
                    "Unfiltered generic category query {:?} emitted on card {} ({})",
                    group.query,
                    card.id,
                    card.name
                );
                assert!(
                    !title.starts_with("Cards that summon ")
                        && !title.starts_with("Cards that use "),
                    "Card {} ({}) fabricated transitive Token/Counter group '{}' in default drawer",
                    card.id,
                    card.name,
                    title
                );
                if !has_mentions_marker {
                    assert!(
                        !query_has_mentions_card(&group.query)
                            && !title.starts_with("Cards that mention "),
                        "Card {} ({}) has no mentions-marker in text but fabricated MentionsCard group '{}': {:?}",
                        card.id,
                        card.name,
                        title,
                        group.query
                    );
                }
            }

            // Verify all positive non-self EntitySpan::Card references are present in "Specifically Named Cards"
            let mut expected_named_ids = Vec::new();
            for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
                let mut ents = Vec::new();
                block.collect_entities(&mut ents);
                for ann in ents {
                    match &ann.entity {
                        ygo_psct_core::types::EntitySpan::Card { id, name } => {
                            if *id != 0
                                && *id != card.id
                                && !name.eq_ignore_ascii_case(&card.name)
                                && !ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                    &doc.raw_text,
                                    ann.span,
                                )
                                && !(card.id == 0
                                    && ygo_psct_core::db::is_restriction_self_reference(
                                        &doc.raw_text,
                                        ann.span,
                                    ))
                                && index.get_card(*id).is_some()
                                && !expected_named_ids.contains(id)
                            {
                                expected_named_ids.push(*id);
                            }
                        }
                        ygo_psct_core::types::EntitySpan::Archetype {
                            name,
                            setcode: None,
                            ..
                        } if !name.eq_ignore_ascii_case(&card.name)
                            && !ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                &doc.raw_text,
                                ann.span,
                            )
                            && !ygo_psct_core::db::is_restriction_self_reference(
                                &doc.raw_text,
                                ann.span,
                            ) =>
                        {
                            if let Some(cid) = index.lookup_card_id_by_name(name) {
                                if cid != card.id && !expected_named_ids.contains(&cid) {
                                    let arch_matches =
                                        index.evaluate_query(&CardQuery::Archetype {
                                            name: name.clone(),
                                            setcode: None,
                                        });
                                    if arch_matches.len() == 1 && arch_matches[0].id == cid {
                                        expected_named_ids.push(cid);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            if !expected_named_ids.is_empty() {
                let named_group = drawer
                    .iter()
                    .find(|g| g.label == "Specifically Named Cards")
                    .unwrap_or_else(|| {
                        panic!(
                            "Card {} ({}) references cards {:?} but omitted 'Specifically Named Cards'",
                            card.id, card.name, expected_named_ids
                        )
                    });
                let actual_ids: Vec<u32> = named_group.cards.iter().map(|c| c.id).collect();
                assert_eq!(
                    actual_ids, expected_named_ids,
                    "Card {} ({}) 'Specifically Named Cards' mismatch",
                    card.id, card.name
                );
            }
        };

        for card in demo_index.cards() {
            check_card_invariants(card, &demo_index);
        }

        if let Some(full_index) = &full_index_opt {
            // Defect 1: `name becomes "X"` classified as EntitySpan::Card and indexed in mentions_index
            for (card_id, target_id) in [
                (26439287, 70095154), // Proto-Cyber Dragon -> Cyber Dragon
                (69884162, 89943723), // Elemental HERO Neos Alius -> Elemental HERO Neos
                (6172122, 74677422),  // Red-Eyes Fusion -> Red-Eyes Black Dragon
            ] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == target_id),
                        "Card {} ({}) must include {} in Specifically Named Cards",
                        c.id,
                        c.name,
                        target_id
                    );
                }
            }

            // Defect 2: Disjoined Specifically Named Card + counted archetype (`1 "X" or 1 "Y" <Cat>`)
            // and intervening Level/Race modifiers (`"Power Tool Dragon" or Level 4 or higher Machine-Type "Morphtronic" monster`)
            if let Some(albion) = full_index.get_card(25451383) {
                let doc = compile_card(albion, Some(full_index));
                let reqs = build_resolved_requirements(albion, &doc, full_index);
                let drawer = expand_requirements_for_drawer(albion.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|r| format_friendly_group_title(&r.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 68468459); // Fallen of Albaz
                assert!(
                    !titles.iter().any(|t| t.contains("Fallen of Albaz")),
                    "Albion must not fabricate a 'Fallen of Albaz' archetype group, got {titles:?}"
                );
                assert!(titles.contains(&"\"Branded\" Spells/Traps".to_string()));
            }
            if let Some(rockey) = full_index.get_card(20424878) {
                let doc = compile_card(rockey, Some(full_index));
                let reqs = build_resolved_requirements(rockey, &doc, full_index);
                let drawer = expand_requirements_for_drawer(rockey.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|r| format_friendly_group_title(&r.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 60884672); // Great Sand Sea - Gold Golgonda
                assert!(
                    !titles
                        .iter()
                        .any(|t| t.contains("Great Sand Sea - Gold Golgonda")),
                    "Springans Rockey must not fabricate a 'Great Sand Sea - Gold Golgonda' archetype group, got {titles:?}"
                );
            }
            if let Some(double_tool) = full_index.get_card(63730624) {
                let doc = compile_card(double_tool, Some(full_index));
                let reqs = build_resolved_requirements(double_tool, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(double_tool.id, &reqs, None, full_index);
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 2403771); // Power Tool Dragon
                let morph_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Level 4 or higher Machine \"Morphtronic\" Monsters"
                    })
                    .expect("Double Tool C&D Morphtronic group");
                assert!(
                    morph_group.cards.iter().all(|c| c.level >= 4),
                    "Double Tool C&D Morphtronic group must only include Level 4 or higher Machine monsters"
                );
            }

            // Defect 3: Category-scoped `MentionsCard` for `"Adventurer Token"` (`3285552`)
            for card_id in [39568067, 30680659] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    for g in &drawer {
                        if query_has_mentions_card(&g.query) {
                            assert!(
                                !g.cards.is_empty(),
                                "Card {} ({}) MentionsCard group '{}' must not be empty",
                                c.id,
                                c.name,
                                g.label
                            );
                        }
                    }
                }
            }

            // Defect 4: Non-self `EntitySpan::Card` inside `RestrictionBlock` (Blue-Eyes Jet Dragon `30576089`, Blue-Eyes Abyss Dragon `64202399`)
            for card_id in [30576089, 64202399] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == 89631139),
                        "Card {} ({}) must include Blue-Eyes White Dragon (89631139) in Specifically Named Cards",
                        c.id,
                        c.name
                    );
                }
            }

            // Defect 5: Wightbaking (`6128460`), Traptrix Myrmeleo (`91812341`), Keeper of Dragon Magic (`48048590`)
            if let Some(wightbaking) = full_index.get_card(6128460) {
                let doc = compile_card(wightbaking, Some(full_index));
                let reqs = build_resolved_requirements(wightbaking, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(wightbaking.id, &reqs, None, full_index);
                let skull_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Skull Servant\""
                    })
                    .expect("Wightbaking Monsters that mention \"Skull Servant\" group");
                assert!(
                    !skull_group.cards.iter().any(|c| c.id == 6128460),
                    "Wightbaking must exclude itself via `except \"Wightbaking\"`"
                );
                assert!(
                    skull_group.cards.iter().any(|c| c.id == 57473560)
                        && skull_group.cards.iter().any(|c| c.id == 40991587)
                        && skull_group.cards.iter().any(|c| c.id == 90243945),
                    "Wightbaking must include Wightprince (57473560), The Lady in Wight (40991587), and Wightprincess (90243945) whose names become \"Skull Servant\""
                );
            }
            if let Some(myrmeleo) = full_index.get_card(91812341) {
                let doc = compile_card(myrmeleo, Some(full_index));
                let reqs = build_resolved_requirements(myrmeleo, &doc, full_index);
                let drawer = expand_requirements_for_drawer(myrmeleo.id, &reqs, None, full_index);
                let hole_group = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"Hole\" Normal Traps")
                    .expect("Traptrix Myrmeleo \"Hole\" Normal Traps group");
                assert!(
                    hole_group.cards.iter().all(|c| {
                        let ct =
                            ygo_psct_core::types::CardType::from_bits_truncate(c.card_type_bits);
                        ct.is_trap()
                            && !ct.intersects(
                                ygo_psct_core::types::CardType::CONTINUOUS
                                    | ygo_psct_core::types::CardType::COUNTER,
                            )
                    }),
                    "Traptrix Myrmeleo \"Hole\" Normal Traps must exclude Counter/Continuous Traps"
                );
            }
            if let Some(keeper) = full_index.get_card(48048590) {
                let doc = compile_card(keeper, Some(full_index));
                let reqs = build_resolved_requirements(keeper, &doc, full_index);
                let drawer = expand_requirements_for_drawer(keeper.id, &reqs, None, full_index);
                let poly_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label) == "\"Polymerization\" Normal Spells"
                    })
                    .expect("Keeper of Dragon Magic \"Polymerization\" Normal Spells group");
                assert!(
                    poly_group.cards.iter().all(|c| {
                        let ct = ygo_psct_core::types::CardType::from_bits_truncate(c.card_type_bits);
                        ct.is_spell()
                            && !ct.intersects(
                                ygo_psct_core::types::CardType::QUICKPLAY
                                    | ygo_psct_core::types::CardType::CONTINUOUS
                                    | ygo_psct_core::types::CardType::EQUIP
                                    | ygo_psct_core::types::CardType::FIELD
                                    | ygo_psct_core::types::CardType::RITUAL,
                            )
                    }),
                    "Keeper of Dragon Magic \"Polymerization\" Normal Spells must only include Normal Spells"
                );
            }

            for card in full_index.cards().iter().step_by(25) {
                check_card_invariants(card, full_index);
            }

            // Defect 6: Real `* Counter` cards (e.g. Assault Counter `76407432` on Assault Lich `86098176`)
            // and suppression of 0-card Token/Counter groups
            if let Some(lich) = full_index.get_card(86098176) {
                let doc = compile_card(lich, Some(full_index));
                let reqs = build_resolved_requirements(lich, &doc, full_index);
                let drawer = expand_requirements_for_drawer(lich.id, &reqs, None, full_index);
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                let named_ids: Vec<u32> = drawer[0].cards.iter().map(|c| c.id).collect();
                assert_eq!(named_ids, vec![80280737, 40012727, 76407432]);
                assert!(drawer.iter().all(|g| !g.cards.is_empty()));
            }
            for cid in [27548199, 81767888, 44052074, 44586426] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert!(
                        drawer.iter().all(|g| !g.cards.is_empty()),
                        "Card {} ({}) must not render empty Token/Counter groups",
                        c.id,
                        c.name
                    );
                }
            }

            // Defect 7: `in its text` known cards, parenthesized MentionsCard, determiners, and anaphoric tails
            if let Some(smsd) = full_index.get_card(40939228) {
                let doc = compile_card(smsd, Some(full_index));
                let reqs = build_resolved_requirements(smsd, &doc, full_index);
                let drawer = expand_requirements_for_drawer(smsd.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(titles
                    .contains(&"Synchro Monsters that mention \"Stardust Dragon\"".to_string()));
                assert!(!titles.contains(&"\"Stardust Dragon\" Cards".to_string()));
            }
            if let Some(btd) = full_index.get_card(4008212) {
                let doc = compile_card(btd, Some(full_index));
                let reqs = build_resolved_requirements(btd, &doc, full_index);
                let drawer = expand_requirements_for_drawer(btd.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 76263644); // Destiny End Dragoon
                assert!(titles
                    .contains(&"Spells/Traps that mention \"Destiny End Dragoon\"".to_string()));
                assert!(!titles.contains(&"\"Destiny End Dragoon\" Cards".to_string()));
            }
            for (cid, expected_title) in [
                (
                    13708888,
                    "Fusion Monsters that mention \"Elemental HERO Neos\"",
                ),
                (43834302, "Monsters that mention \"Junk Warrior\""),
                (43834302, "Monsters that mention \"Stardust Dragon\""),
                (16449363, "Monsters that mention \"Junk Warrior\""),
                (92650749, "Monsters that mention \"Yubel\""),
                (54092240, "Cards that mention \"Adventurer Token\""),
                (54092240, "Spells that mention \"Adventurer Token\""),
                (
                    81945678,
                    "Spells that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\"",
                ),
                (
                    58415502,
                    "Monsters that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\"",
                ),
                (18711696, "Cards that mention \"Junk Warrior\""),
                (18711696, "Cards that mention \"Assault Mode Activate\""),
                (26387390, "Monsters that mention \"Junk Warrior\""),
                (26387390, "Monsters that mention \"Stardust Dragon\""),
                (22283204, "Fusion Monsters that mention \"Dark Magician\""),
                (
                    22283204,
                    "Fusion Monsters that mention \"Dark Magician Girl\"",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.iter().any(|t| t == expected_title),
                        "Card {} ({}) missing expected group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Defect 8: Exact card ID resolution for alias cards (`A Legendary Ocean`, `Neo-Spacian Marine Dolphin`, `Angry Burger`, `Crimson Blade Dragon`, `Cyber Harpie Lady`)
            for (cid, expected_named_id) in [
                (43797906, 295517),   // Warrior of Atlantis -> A Legendary Ocean (295517)
                (5128859, 78734254), // Elemental HERO Marine Neos -> Neo-Spacian Marine Dolphin (78734254)
                (28306253, 30243636), // Angry Burger -> Hungry Burger (30243636)
                (295517, 22702055),  // A Legendary Ocean -> Umi (22702055)
                (3294539, 80321197), // Crimson Blade Dragon -> Crimson Blader (80321197)
                (80316585, 76812113), // Cyber Harpie Lady -> Harpie Lady (76812113)
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == expected_named_id),
                        "Card {} ({}) Specifically Named Cards must contain {}, got {:?}",
                        c.id,
                        c.name,
                        expected_named_id,
                        drawer[0]
                            .cards
                            .iter()
                            .map(|m| (m.id, &m.name))
                            .collect::<Vec<_>>()
                    );
                }
            }

            // Defect 9: Clicking inline archetype pill preserves constrained clause query, and disjunctive `CardQuery::Or` groups have accurate combined titles
            for (cid, arch_name, expected_count) in [
                (63730624, "Morphtronic", 6usize),
                (20424878, "Springans", 9usize),
                (54374642, "@Ignister", 4usize),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let arch_ann = doc
                        .all_entities()
                        .into_iter()
                        .find(|ann| matches!(&ann.entity, ygo_psct_core::types::EntitySpan::Archetype { name, .. } if name == arch_name))
                        .expect("archetype entity on card");
                    let active_q = active_query_for_entity(&arch_ann.entity).expect("active query");
                    let expanded =
                        expand_requirements_for_drawer(c.id, &reqs, Some(&active_q), full_index);
                    assert_eq!(
                        expanded[0].cards.len(),
                        expected_count,
                        "Clicking '{}' pill on {} ({}) must preserve constrained count {}",
                        arch_name,
                        c.name,
                        c.id,
                        expected_count
                    );
                }
            }
            for (cid, combined_title, pure_title) in [
                (
                    68199168,
                    "\"Generaider\" or Spellcaster Monsters",
                    "\"Generaider\" Monsters",
                ),
                (
                    98715423,
                    "\"Gravekeeper's\" or EARTH Fairy Monsters",
                    "\"Gravekeeper's\" Monsters",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&combined_title.to_string())
                            && !titles.contains(&pure_title.to_string()),
                        "Card {} ({}) must contain '{}' and NOT redundant '{}', got {titles:?}",
                        c.id,
                        c.name,
                        combined_title,
                        pure_title
                    );
                }
            }

            // Defect 10: No generic non-material filters on Magician's Rod, Big Welcome Labrynth, Baronne de Fleur, Blue-Eyes Abyss Dragon, Return of the Dragon Lords, Swordsoul of Mo Ye, Joker's Wild
            for (cid, forbidden_title) in [
                (7084129, "Spellcaster Monsters"),
                (92714517, "Fiend Monsters"),
                (92714517, "Level 8 or higher Fiend Monsters"),
                (84815190, "Level 9 or lower Monsters"),
                (64202399, "Level 8 or higher Dragon Monsters"),
                (6853254, "Level 7/8 Dragon Monsters"),
                (6853254, "Dragon Monsters"),
                (20001443, "Wyrm Monsters"),
                (81945678, "LIGHT Warrior Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not emit generic non-material group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                }
            }

            // Defect 11: Tesea (`except a Normal Spell`), Royal Straight (`all of`), Scrap Synchron (`"Warrior" Synchro Monsters`)
            if let Some(tesea) = full_index.get_card(54092240) {
                let doc = compile_card(tesea, Some(full_index));
                let reqs = build_resolved_requirements(tesea, &doc, full_index);
                let drawer = expand_requirements_for_drawer(tesea.id, &reqs, None, full_index);
                let spell_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Spells that mention \"Adventurer Token\""
                    })
                    .expect("Tesea Spells that mention Adventurer Token group");
                assert!(
                    !spell_group.cards.iter().any(|c| c.id == 3285551),
                    "Celestial Apparatus Tesea must exclude Rite of Aramesir (3285551, Normal Spell)"
                );
            }
            if let Some(royal) = full_index.get_card(58415502) {
                let doc = compile_card(royal, Some(full_index));
                let reqs = build_resolved_requirements(royal, &doc, full_index);
                let drawer = expand_requirements_for_drawer(royal.id, &reqs, None, full_index);
                let qk_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\""
                    })
                    .expect("Royal Straight Monsters that mention Queen's Knight, King's Knight, and Jack's Knight group");
                assert!(
                    !qk_group.cards.iter().any(|c| c.id == 64788463),
                    "Royal Straight must exclude King's Knight (64788463) because it does not mention all 3 cards"
                );
            }
            if let Some(scrap) = full_index.get_card(16449363) {
                let doc = compile_card(scrap, Some(full_index));
                let reqs = build_resolved_requirements(scrap, &doc, full_index);
                let drawer = expand_requirements_for_drawer(scrap.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"\"Warrior\" Synchro Monsters".to_string())
                        && !titles.contains(&"\"Warrior\" Monsters".to_string()),
                    "Scrap Synchron must emit '\"Warrior\" Synchro Monsters' instead of '\"Warrior\" Monsters', got {titles:?}"
                );
            }

            // Defect 12: Negative reminder `(You do not use "Polymerization".)` and `except "<CardName>"` exclusions
            for cid in [
                1561110, 15291624, 41685633, 2129638, 27346636, 3779662, 12678870, 15661378,
                11502550, 40080312, 43378048,
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    if let Some(named_g) = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                    {
                        assert!(
                            !named_g.cards.iter().any(|m| m.id == 24094653),
                            "Contact Fusion {} ({}) must not list Polymerization (24094653) in Specifically Named Cards",
                            c.id,
                            c.name
                        );
                    }
                    assert!(
                        !full_index.card_mentions(c.id, 24094653),
                        "Contact Fusion {} ({}) must not be indexed as mentioning Polymerization",
                        c.id,
                        c.name
                    );
                }
            }
            for (cid, excluded_id) in [
                (20663556, 68638985), // Substitoad -> Slime Toad (Frog the Jam)
                (23408872, 68638985), // Tradetoad -> Slime Toad
                (34351849, 68638985), // Froggy Forcefield -> Slime Toad
                (81278754, 68638985), // Flip Flop Frog -> Slime Toad
                (56052205, 68638985), // Unifrog -> Slime Toad
                (15839054, 87880531), // Synchro Fusionist -> Diffusion Wave-Motion
                (43698897, 87880531), // Frightfur Factory -> Diffusion Wave-Motion
                (12152769, 41142615), // Scrounging Goblin -> Goblin Fan
                (12755462, 5052212),  // Goblin Pothole Squad -> Darkfall (Dark Trap Hole)
                (52382379, 70155677), // Nemleria Dream Devourer - Reveil -> Dreaming Nemleria
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    if let Some(named_g) = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                    {
                        assert!(
                            !named_g.cards.iter().any(|m| m.id == excluded_id),
                            "Card {} ({}) must not include excluded card {} in Specifically Named Cards",
                            c.id,
                            c.name,
                            excluded_id
                        );
                    }
                    assert!(
                        !full_index.card_mentions(c.id, excluded_id),
                        "Card {} ({}) must not be indexed as mentioning excluded card {}",
                        c.id,
                        c.name,
                        excluded_id
                    );
                }
            }

            // Defect 13: Compound archetype labels (Kozmo Soartroopers `1274455`, Performapal Sky Pupil `122520`, Kageki `2511717`)
            if let Some(soartroopers) = full_index.get_card(1274455) {
                let doc = compile_card(soartroopers, Some(full_index));
                let reqs = build_resolved_requirements(soartroopers, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(soartroopers.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Level 4 or higher \"Kozmo\" Monsters".to_string())
                        && titles.contains(&"Psychic \"Kozmo\" Monsters".to_string()),
                    "Kozmo Soartroopers must display both 'Level 4 or higher \"Kozmo\" Monsters' and 'Psychic \"Kozmo\" Monsters', got {titles:?}"
                );
            }
            for (cid, expected_constrained, expected_unconstrained) in [
                (
                    122520,
                    "Level 5 or higher \"Performapal\" Monsters",
                    "\"Performapal\" Monsters",
                ),
                (
                    2511717,
                    "Level 4 or lower \"Six Samurai\" Monsters",
                    "\"Six Samurai\" Monsters",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_constrained.to_string())
                            && titles.contains(&expected_unconstrained.to_string()),
                        "Card {} ({}) must contain both '{}' and '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_constrained,
                        expected_unconstrained
                    );
                }
            }

            // Defect 14: Unquoted constrained disjuncts in non-material clauses
            for (cid, expected_title) in [
                (52553471, "Level 10 Monsters"),                // Over Fusion
                (17947697, "Level 1 LIGHT Tuners"),             // Maiden of White
                (14386013, "Level 8 Fiend Monsters"),           // Dark Spirit's Mastery
                (86098176, "Level 4 or lower Zombie Monsters"), // Assault Lich
                (92595825, "Level 4 or lower Plant Monsters"),  // Twilight Rose Black Knight
                (58203736, "WATER Normal Monsters"),            // Sea Stealth II
                (6763530, "Level 8 or higher Fusion Monsters"), // Branded Banishment
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) must include disjoined group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Defect 15: Pre-head Level filters on MentionsCard, Engine Token, Majestic Mirage (`mentioned`), and `except` clauses
            for (cid, expected_title, max_or_min_level, is_le) in [
                (
                    78397661,
                    "Level 4 or lower Monsters that mention \"Fallen of Albaz\"",
                    4u8,
                    true,
                ),
                (
                    4064925,
                    "Level 5 or higher Monsters that mention \"Ancient Gear Golem\"",
                    5u8,
                    false,
                ),
                (
                    2333466,
                    "Level 7 or lower Monsters that mention \"Shining Sarcophagus\"",
                    7u8,
                    true,
                ),
                (
                    6089145,
                    "Level 7 or higher Monsters that mention \"Clear World\"",
                    7u8,
                    false,
                ),
                (
                    22819092,
                    "Level 7 or lower Monsters that mention \"Umi\"",
                    7u8,
                    true,
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing '{}', got {:?}",
                                c.id,
                                c.name,
                                expected_title,
                                drawer
                                    .iter()
                                    .map(|x| format_friendly_group_title(&x.label))
                                    .collect::<Vec<_>>()
                            )
                        });
                    assert!(!g.cards.is_empty());
                    assert!(g.cards.iter().all(|m| {
                        if is_le {
                            m.level <= max_or_min_level
                        } else {
                            m.level >= max_or_min_level
                        }
                    }));
                }
            }
            for (cid, expected_title) in [
                (44459942, "Monsters that mention \"Engine Token\""),
                (
                    98020526,
                    "Synchro Monsters that mention \"Stardust Dragon\"",
                ),
                (2133971, "Spells/Traps that mention \"Union monster\""),
                (33325951, "Spells/Traps that mention \"Spirit monster\""),
                (72305034, "Spells/Traps that mention \"Gemini monster\""),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing '{}', got {:?}",
                                c.id,
                                c.name,
                                expected_title,
                                drawer
                                    .iter()
                                    .map(|x| format_friendly_group_title(&x.label))
                                    .collect::<Vec<_>>()
                            )
                        });
                    assert!(!g.cards.is_empty());
                }
            }
            // Supreme King Gate Magician (`14513273`), Scrap Warrior (`42711820`), Tri-Brigade Springans Kitt (`19304410`) self/category exclusions
            if let Some(skgm) = full_index.get_card(14513273) {
                let doc = compile_card(skgm, Some(full_index));
                let reqs = build_resolved_requirements(skgm, &doc, full_index);
                let drawer = expand_requirements_for_drawer(skgm.id, &reqs, None, full_index);
                for g in &drawer {
                    let title = format_friendly_group_title(&g.label);
                    if title == "\"Supreme King Gate\" Pendulum Monsters" {
                        assert!(!g.cards.iter().any(|m| m.id == 14513273));
                    }
                    if title == "Cards that mention \"Supreme King Z-ARC\"" {
                        assert!(g.cards.iter().all(|m| {
                            (m.race_bits & ygo_psct_core::types::Race::SPELLCASTER.bits()) == 0
                        }));
                    }
                }
            }
            if let Some(scrap_w) = full_index.get_card(42711820) {
                let doc = compile_card(scrap_w, Some(full_index));
                let reqs = build_resolved_requirements(scrap_w, &doc, full_index);
                let drawer = expand_requirements_for_drawer(scrap_w.id, &reqs, None, full_index);
                let jw_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Junk Warrior\""
                    })
                    .expect("Scrap Warrior Monsters that mention Junk Warrior");
                assert!(!jw_group.cards.iter().any(|m| m.id == 42711820));
            }
            if let Some(kitt) = full_index.get_card(19304410) {
                let doc = compile_card(kitt, Some(full_index));
                let reqs = build_resolved_requirements(kitt, &doc, full_index);
                let drawer = expand_requirements_for_drawer(kitt.id, &reqs, None, full_index);
                for g in &drawer {
                    if g.label != "Specifically Named Cards" {
                        assert!(
                            !g.cards.iter().any(|m| m.id == 19304410),
                            "Tri-Brigade Springans Kitt group '{}' must exclude itself (19304410)",
                            g.label
                        );
                    }
                }
            }

            // Defect 16: No duplicate 1-card archetype groups on Dark Spirit's Mastery (`14386013`), Sentence of Doom (`40771118`), Drill Bug (`88733579`),
            // no 0-card groups on Fiendsmith's Rextremende (`11464648`) and Gagaga Magician - Gagaga Magic (`12908094`),
            // and accurate `0x3066`/`0xb066` setcode matching on Magnet Bonding (`65514302`)
            for (cid, forbidden_title) in [
                (14386013, "\"Destiny Board\" Cards"),
                (40771118, "\"Destiny Board\" Cards"),
                (88733579, "\"Parasite Paracide\" Cards"),
                (11464648, "\"Fiendsmith\" Equip Spells"),
                (12908094, "\"Dododo\" Xyz Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not emit '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                    assert!(drawer.iter().all(|g| !g.cards.is_empty()));
                }
            }
            if let Some(magnet_bonding) = full_index.get_card(65514302) {
                let doc = compile_card(magnet_bonding, Some(full_index));
                let reqs = build_resolved_requirements(magnet_bonding, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(magnet_bonding.id, &reqs, None, full_index);
                let mw_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Level 4 or lower \"Magnet Warrior\" Monsters"
                    })
                    .expect("Magnet Bonding Level 4 or lower Magnet Warrior Monsters group");
                assert!(
                    mw_group
                        .cards
                        .iter()
                        .all(|m| m.name.to_ascii_lowercase().contains("magnet warrior")),
                    "Magnet Bonding Magnet Warrior group must only include Magnet/Electromagnet Warrior monsters, got {:?}",
                    mw_group.cards.iter().map(|m| &m.name).collect::<Vec<_>>()
                );
            }
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Sheep Token".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Counter {
                    name: "Spell Counter".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Adventurer Token".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Engine Token".to_string()
                })
                .is_none()
            );
            assert_eq!(full_index.cards().len(), 14139);

            // Round 2 Defect 1: Eternal Sunshine (`28903523`) must not fabricate a self-mention group from its OPT restriction
            if let Some(es) = full_index.get_card(28903523) {
                let doc = compile_card(es, Some(full_index));
                let reqs = build_resolved_requirements(es, &doc, full_index);
                let drawer = expand_requirements_for_drawer(es.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Monsters that mention \"Ancient Fairy Dragon\"".to_string()),
                    "Eternal Sunshine must include 'Monsters that mention \"Ancient Fairy Dragon\"', got {titles:?}"
                );
                assert!(
                    !titles.iter().any(|t| t.contains("Eternal Sunshine")),
                    "Eternal Sunshine must not fabricate a self-mention group from its OPT restriction, got {titles:?}"
                );
            }

            // Round 2 Defect 2: Junk Signal (`26387390`), Concours de Cuisine (`14283055`), Zefra Pendulums (`20773176`, `21495657`, `22617205`),
            // Summoner of the Sacred Beasts (`22734799`), Magistus Theurgy (`7548747`), and Noh-P.U.N.K. Deer Note (`6609736`)
            if let Some(js) = full_index.get_card(26387390) {
                let doc = compile_card(js, Some(full_index));
                let reqs = build_resolved_requirements(js, &doc, full_index);
                let drawer = expand_requirements_for_drawer(js.id, &reqs, None, full_index);
                let sd_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Stardust Dragon\""
                    })
                    .expect("Junk Signal Monsters that mention Stardust Dragon");
                for synchro_id in [24696097u32, 7841112, 40939228, 30983281] {
                    assert!(
                        sd_group.cards.iter().any(|m| m.id == synchro_id),
                        "Junk Signal 'Monsters that mention \"Stardust Dragon\"' must not exclude Synchro Monster {synchro_id}"
                    );
                }
            }
            for (cid, forbidden_title) in [
                (14283055u32, "\"Patissciel\" Monsters"),
                (20773176, "\"Zefra\" Monsters"),
                (22617205, "\"Zefra\" Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not extract negative 'except' archetype '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                }
            }
            for (cid, group_title, excluded_level) in [
                (22734799u32, "\"Sacred Beast\" Monsters", 8u8),
                (7548747, "\"Magistus\" Monsters", 4u8),
                (6609736, "\"P.U.N.K.\" Monsters", 5u8),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing group {}", c.id, group_title));
                    assert!(
                        grp.cards.iter().all(|m| {
                            (m.card_type_bits
                                & (ygo_psct_core::types::CardType::XYZ
                                    | ygo_psct_core::types::CardType::LINK)
                                    .bits())
                                != 0
                                || m.level != excluded_level
                        }),
                        "Card {} ({}) group '{}' must exclude Level {} monsters",
                        c.id,
                        c.name,
                        group_title,
                        excluded_level
                    );
                }
            }

            // Round 2 Defect 3: `non-<SubType>`, `non-<Attribute>`, `non-<Race>`, and `non-Tuner` exclusions
            if let Some(ioc) = full_index.get_card(12266229) {
                let doc = compile_card(ioc, Some(full_index));
                let reqs = build_resolved_requirements(ioc, &doc, full_index);
                let drawer = expand_requirements_for_drawer(ioc.id, &reqs, None, full_index);
                let dm_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "non-Ritual Monsters that mention \"Dark Magician\""
                    })
                    .expect("Illusion of Chaos non-Ritual Monsters that mention Dark Magician");
                assert!(
                    dm_group.cards.iter().all(|m| {
                        (m.card_type_bits & ygo_psct_core::types::CardType::RITUAL.bits()) == 0
                    }),
                    "Illusion of Chaos must exclude Ritual Monsters from non-Ritual Monsters that mention Dark Magician"
                );
            }
            for (cid, expected_title, forbidden_type_bits) in [
                (
                    32519092u32,
                    "non-Link \"Tenyi\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    20515672,
                    "non-Link \"S-Force\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    23689428,
                    "non-Link \"Infinitrack\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    298846,
                    "non-Link \"Trickstar\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    35871958,
                    "non-Link \"Ghostrick\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    29251488,
                    "non-Pendulum \"Nouvelles\" Cards",
                    ygo_psct_core::types::CardType::PENDULUM.bits(),
                ),
                (
                    19491080,
                    "non-Pendulum \"Clown Crew\" Cards",
                    ygo_psct_core::types::CardType::PENDULUM.bits(),
                ),
                (
                    18514525,
                    "non-Fusion \"Prank-Kids\" Monsters",
                    ygo_psct_core::types::CardType::FUSION.bits(),
                ),
                (
                    44509529,
                    "non-Fusion \"Prank-Kids\" Monsters",
                    ygo_psct_core::types::CardType::FUSION.bits(),
                ),
                (
                    494922,
                    "non-Tuner \"Superheavy Samurai\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    2203790,
                    "non-Tuner \"X-Saber\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    25148255,
                    "non-Tuner \"Junk\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    8310162,
                    "non-Tuner \"Malefic\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    8316661,
                    "non-Tuner \"Fabled\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    9753964,
                    "non-Tuner DARK Dragon Synchro Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    900787,
                    "non-Tuner Winged Beast Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    2772236,
                    "non-Tuner Thunder Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    12018201,
                    "non-Tuner FIRE Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.card_type_bits & forbidden_type_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden card_type bits",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            for (cid, expected_title, forbidden_attr_bits) in [
                (
                    8491308u32,
                    "non-WIND \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::WIND.bits(),
                ),
                (
                    63288573,
                    "non-FIRE \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::FIRE.bits(),
                ),
                (
                    90673288,
                    "non-WATER \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::WATER.bits(),
                ),
                (
                    12421694,
                    "non-EARTH \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::EARTH.bits(),
                ),
                (
                    9069157,
                    "non-WIND \"roid\" Monsters",
                    ygo_psct_core::types::Attribute::WIND.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.attribute_bits & forbidden_attr_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden attribute",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            for (cid, expected_title, forbidden_race_bits) in [
                (
                    29302858u32,
                    "non-Warrior \"Vanquish Soul\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    91073013,
                    "non-Dragon \"Vanquish Soul\" Monsters",
                    ygo_psct_core::types::Race::DRAGON.bits(),
                ),
                (
                    23512906,
                    "non-Warrior \"Gold Pride\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    35886170,
                    "non-Warrior \"Gogogo\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    25342956,
                    "non-Rock \"Gem-\" Monsters",
                    ygo_psct_core::types::Race::ROCK.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.race_bits & forbidden_race_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden race",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 2 Defect 4: Accel/Double-Tuning Synchros, `Level/Rank/Link 2`, and `original ATK/DEF` materials
            for (cid, expected_title) in [
                (50954680u32, "non-Tuner Synchro Monsters"),
                (21123811, "Tuner Synchro Monsters"),
                (21123811, "non-Tuner Synchro Monsters"),
                (37442336, "Tuner Synchro Monsters"),
                (37442336, "non-Tuner Synchro Monsters"),
                (2743001, "Tuner Synchro Monsters"),
                (2743001, "non-Tuner Synchro Monsters"),
                (35952884, "Tuner Synchro Monsters"),
                (24696097, "Tuner Synchro Monsters"),
                (26268488, "Tuner Synchro Monsters"),
                (30698243, "non-Tuner Synchro Monsters"),
                (51447164, "Tuner Synchro Monsters"),
                (97836203, "Tuner Synchro Monsters"),
                (18239909, "non-Tuner Pendulum Monsters"),
                (27381364, "Level/Rank/Link 2 Monsters"),
                (72329844, "Level/Rank/Link 2 Monsters"),
                (41739381, "non-Link Machine 1000 or less ATK Monsters"),
                (3149401, "2500 ATK 2500 DEF Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 3 Defect 1: `LevelKind` enforcement (`Level` excludes Xyz & Link)
            for (cid, group_title) in [
                (84013237u32, "Level 4 Monsters"),
                (15808381, "Level 4 or lower \"@Ignister\" Monsters"),
                (4729591, "Level 4 or lower \"Appliancer\" Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing {}", c.id, group_title));
                    assert!(
                        grp.cards.iter().all(|m| {
                            (m.card_type_bits
                                & (ygo_psct_core::types::CardType::XYZ
                                    | ygo_psct_core::types::CardType::LINK)
                                    .bits())
                                == 0
                        }),
                        "Card {} ({}) Level group '{}' must exclude Xyz and Link monsters",
                        c.id,
                        c.name,
                        group_title
                    );
                }
            }
            let lv4_preset = crate::app::RequirementPresetKey::Lv4DarkSpellcaster.to_active_query();
            let lv4_matches = full_index.evaluate_query(&lv4_preset.query);
            assert!(
                lv4_matches.iter().all(|c| {
                    !c.card_type.intersects(
                        ygo_psct_core::types::CardType::XYZ | ygo_psct_core::types::CardType::LINK,
                    )
                }),
                "Lv<=4 DARK Spellcaster preset must exclude Xyz and Link monsters"
            );

            // Round 3 Defect 2: Setcode-backed Archetype matching without substring pollution and pruned 0x00a2 Magician
            assert_eq!(
                full_index.lookup_all_archetype_setcodes("Magician"),
                &[0x0098]
            );
            if let Some(brave_neos) = full_index.get_card(64655485) {
                let doc = compile_card(brave_neos, Some(full_index));
                let reqs = build_resolved_requirements(brave_neos, &doc, full_index);
                let drawer = expand_requirements_for_drawer(brave_neos.id, &reqs, None, full_index);
                let hero_grp = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"HERO\" Monsters")
                    .expect("Brave Neos HERO Monsters group");
                for non_hero in [
                    "Subterror Behemoth Phospheroglacier",
                    "Spherous Lady",
                    "Hero Kid",
                    "Oscillo Hero",
                ] {
                    assert!(
                        !hero_grp.cards.iter().any(|m| m.name == non_hero),
                        "HERO Monsters must not include substring false-positive '{non_hero}'"
                    );
                }
            }
            if let Some(dharma) = full_index.get_card(88757791) {
                let doc = compile_card(dharma, Some(full_index));
                let reqs = build_resolved_requirements(dharma, &doc, full_index);
                let drawer = expand_requirements_for_drawer(dharma.id, &reqs, None, full_index);
                let mag_grp = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label) == "\"Magician\" Pendulum Monsters"
                    })
                    .expect("Dharma-Eye Magician Pendulum Monsters group");
                assert!(
                    mag_grp.cards.iter().all(|m| {
                        (m.card_type_bits & ygo_psct_core::types::CardType::PENDULUM.bits()) != 0
                    }),
                    "Dharma-Eye Magician group must only contain Pendulum Monsters"
                );
                assert!(
                    !mag_grp.cards.iter().any(|m| m.name == "Dark Magician"),
                    "Dharma-Eye Magician must not match Dark Magician"
                );
            }

            // Round 3 Defect 4: Arsenal Summoner, Darklord Gulgolet, Therion Charge, Road Synchron, Clay Guardian, RestrictionBlock archetypes, self-exclusion upgrade
            if let Some(arsenal) = full_index.get_card(85489096) {
                let doc = compile_card(arsenal, Some(full_index));
                let reqs = build_resolved_requirements(arsenal, &doc, full_index);
                let drawer = expand_requirements_for_drawer(arsenal.id, &reqs, None, full_index);
                assert!(
                    !drawer.iter().any(|g| g.label == "Specifically Named Cards"),
                    "Arsenal Summoner must not leak excluded cards into Specifically Named Cards"
                );
            }
            if let Some(gulgolet) = full_index.get_card(84031359) {
                let doc = compile_card(gulgolet, Some(full_index));
                let reqs = build_resolved_requirements(gulgolet, &doc, full_index);
                let drawer = expand_requirements_for_drawer(gulgolet.id, &reqs, None, full_index);
                assert!(
                    drawer.iter().any(|g| {
                        format_friendly_group_title(&g.label) == "\"Forbidden\" Quick-Play Spells"
                    }),
                    "Darklord Gulgolet must include '\"Forbidden\" Quick-Play Spells'"
                );
            }
            for (cid, expected_named_name) in [
                (57285770u32, "Endless Engine Argyro System"),
                (71971554, "Road Warrior"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let named = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing Specifically Named Cards",
                                c.id, c.name
                            )
                        });
                    assert!(
                        named.cards.iter().any(|m| m.name == expected_named_name),
                        "Card {} ({}) must include '{}' in Specifically Named Cards, got {:?}",
                        c.id,
                        c.name,
                        expected_named_name,
                        named.cards.iter().map(|m| &m.name).collect::<Vec<_>>()
                    );
                }
            }
            if let Some(clay) = full_index.get_card(8593259) {
                let doc = compile_card(clay, Some(full_index));
                let reqs = build_resolved_requirements(clay, &doc, full_index);
                assert!(
                    !reqs.iter().any(|g| g.label.contains("Guardian")),
                    "Elemental HERO Clay Guardian ('not treated as a \"Guardian\" card') must not emit Guardian group"
                );
            }
            for (cid, expected_arch_sub) in [
                (18517177u32, "\"Koa'ki Meiru\""),
                (59069885, "\"Tistina\""),
                (44026393, "\"Mecha Phantom Beast\""),
                (42141493, "\"Mulcharmy\""),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert!(
                        drawer
                            .iter()
                            .any(|g| format_friendly_group_title(&g.label)
                                .contains(expected_arch_sub)),
                        "Card {} ({}) must include archetype group containing {}",
                        c.id,
                        c.name,
                        expected_arch_sub
                    );
                }
            }
            for (cid, group_title) in [
                (40140448u32, "\"Ancient Warriors\" Monsters"),
                (31102447, "\"Amazoness\" Monsters"),
                (51391183, "\"Abyss Actor\" Cards"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing {}", c.id, group_title));
                    assert!(
                        !g.cards.iter().any(|m| m.id == cid),
                        "Card {} ({}) group '{}' must exclude itself",
                        c.id,
                        c.name,
                        g.label
                    );
                }
            }

            // Round 3 Defect 5: Gemini / Spirit / Union / Flip / Toon categories and Vaalmonica Creation Link filter
            for (cid, expected_title, req_type_bits) in [
                (
                    98167225u32,
                    "\"Vaalmonica\" Link Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    96029574,
                    "non-Tuner Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    38026562,
                    "Level 8 Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    64463828,
                    "Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    71808988,
                    "Toon Monsters",
                    ygo_psct_core::types::CardType::TOON.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.card_type_bits & req_type_bits) != 0),
                        "Card {} ({}) group '{}' must only match required subtype bits",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 3 Defect 6: No duplicate archetype groups with identical card lists
            for cid in [15839054u32, 43698897, 83257450, 13035077, 88581108] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    for i in 0..drawer.len() {
                        for j in (i + 1)..drawer.len() {
                            if crate::requirements::extract_archetype_name(&drawer[i].query)
                                .is_some()
                                && crate::requirements::extract_archetype_name(&drawer[j].query)
                                    .is_some()
                            {
                                let same_ids = drawer[i].cards.len() == drawer[j].cards.len()
                                    && drawer[i]
                                        .cards
                                        .iter()
                                        .zip(drawer[j].cards.iter())
                                        .all(|(a, b)| a.id == b.id);
                                assert!(
                                    !same_ids,
                                    "Card {} ({}) emitted duplicate archetype groups '{}' and '{}' with identical {} cards",
                                    c.id,
                                    c.name,
                                    drawer[i].label,
                                    drawer[j].label,
                                    drawer[i].cards.len()
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
