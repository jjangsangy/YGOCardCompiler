use crate::db::CardIndex;
use crate::lexer::ProtectionMap;
use crate::ner::{
    detect_archetype_category_suffix, is_counter_entity_name, is_preceded_by_card_mention_marker,
    is_token_entity_name,
};
use crate::types::{Attribute, CardData, CardType, Race};
use serde::{Deserialize, Serialize};

/// Composable query AST for resolving Yu-Gi-Oh! card requirements against `CardIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardQuery {
    /// Exact passcode match (including unconditional `alias` "always treated as" cards).
    NamedCard(u32),
    /// Matches members of an archetype by name and/or 16-bit YGOPro setcode.
    Archetype { name: String, setcode: Option<u16> },
    /// Matches cards whose compiled AST contains `EntitySpan::Card { id }` (enforces *The Eye of Timaeus* rule).
    MentionsCard(u32),
    /// Matches card frame/sub-type category (`Monster`, `Spell`, `Trap`, `SpellOrTrap`, `Fusion`, `Tuner`, etc.).
    Category(CardCategoryFilter),
    /// Matches monster Attribute bitmask (`Attribute::DARK`, `Attribute::LIGHT`, etc.).
    Attribute(u32),
    /// Matches monster Race/Type bitmask (`Race::SPELLCASTER`, `Race::DRAGON`, etc.).
    Race(u64),
    /// Matches Level, Rank, or Link Rating (`Level 4 or lower`, `Rank 8`, etc.).
    LevelRankLink { op: CmpOp, value: u8 },
    /// Matches ATK or DEF stat (`2500 or less ATK`, `0 DEF`, etc.).
    Stat {
        kind: StatKind,
        op: CmpOp,
        value: u32,
    },
    /// Logical conjunction of sub-queries.
    And(Vec<CardQuery>),
    /// Logical disjunction of sub-queries.
    Or(Vec<CardQuery>),
    /// Set difference (`base, except excluded`).
    Except(Box<CardQuery>, Box<CardQuery>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardCategoryFilter {
    Monster,
    NormalMonster,
    EffectMonster,
    RitualMonster,
    FusionMonster,
    SynchroMonster,
    XyzMonster,
    PendulumMonster,
    LinkMonster,
    Tuner,
    Spell,
    Trap,
    SpellOrTrap,
    QuickPlaySpell,
    ContinuousSpell,
    EquipSpell,
    FieldSpell,
    RitualSpell,
    ContinuousTrap,
    CounterTrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CmpOp {
    Eq,
    Le,
    Ge,
}

impl CmpOp {
    pub fn matches_u8(self, lhs: u8, rhs: u8) -> bool {
        match self {
            CmpOp::Eq => lhs == rhs,
            CmpOp::Le => lhs <= rhs,
            CmpOp::Ge => lhs >= rhs,
        }
    }

    pub fn matches_stat_u32(self, card_stat: i32, rhs: u32) -> bool {
        if card_stat < 0 {
            // `?` ATK/DEF (-2 in BabelCDB) cannot satisfy numeric stat comparisons in Deck/GY searches
            return false;
        }
        let lhs = card_stat as u32;
        match self {
            CmpOp::Eq => lhs == rhs,
            CmpOp::Le => lhs <= rhs,
            CmpOp::Ge => lhs >= rhs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatKind {
    Atk,
    Def,
}

impl CardQuery {
    /// Evaluates whether a single `CardData` satisfies this query within `index`.
    pub fn matches(&self, card: &CardData, index: &CardIndex) -> bool {
        // Tokens are never searchable/targetable as regular cards in queries
        if card.card_type.contains(CardType::TOKEN) {
            return false;
        }

        match self {
            CardQuery::NamedCard(target_id) => {
                card.canonical_id() == *target_id || card.id == *target_id
            }
            CardQuery::Archetype { name, setcode } => {
                if let Some(code) = setcode {
                    if *code != 0 && card.has_setcode(*code) {
                        return true;
                    }
                }
                // Also support name-substring matching for archetypes without a setcode or English name matches
                let lower_card = card.name.to_ascii_lowercase();
                let lower_arch = name.to_ascii_lowercase();
                lower_card.contains(&lower_arch)
            }
            CardQuery::MentionsCard(target_id) => index.card_mentions(card.id, *target_id),
            CardQuery::Category(cat) => matches_category(card.card_type, *cat),
            CardQuery::Attribute(attr_bits) => {
                card.card_type.is_monster() && (card.attribute.bits() & *attr_bits) != 0
            }
            CardQuery::Race(race_bits) => {
                card.card_type.is_monster() && (card.race.bits() & *race_bits) != 0
            }
            CardQuery::LevelRankLink { op, value } => {
                card.card_type.is_monster() && op.matches_u8(card.level_or_rank(), *value)
            }
            CardQuery::Stat { kind, op, value } => {
                if !card.card_type.is_monster() {
                    return false;
                }
                match kind {
                    StatKind::Atk => op.matches_stat_u32(card.atk, *value),
                    StatKind::Def => {
                        if card.card_type.contains(CardType::LINK) {
                            false
                        } else {
                            op.matches_stat_u32(card.def, *value)
                        }
                    }
                }
            }
            CardQuery::And(children) => children.iter().all(|q| q.matches(card, index)),
            CardQuery::Or(children) => children.iter().any(|q| q.matches(card, index)),
            CardQuery::Except(base, excluded) => {
                base.matches(card, index) && !excluded.matches(card, index)
            }
        }
    }

    /// Formats a human-readable AST summary string for the UI Requirement Drawer.
    pub fn summary(&self) -> String {
        match self {
            CardQuery::NamedCard(id) => format!("NamedCard({id})"),
            CardQuery::Archetype { name, setcode } => {
                if let Some(code) = setcode {
                    format!("Archetype(\"{name}\", 0x{code:04x})")
                } else {
                    format!("Archetype(\"{name}\")")
                }
            }
            CardQuery::MentionsCard(id) => format!("MentionsCard({id})"),
            CardQuery::Category(cat) => format!("Category({cat:?})"),
            CardQuery::Attribute(bits) => {
                let attr = Attribute::from_bits_truncate(*bits);
                let name = attr.display_name();
                if name.is_empty() {
                    format!("Attribute(0x{bits:x})")
                } else {
                    format!("Attribute({name})")
                }
            }
            CardQuery::Race(bits) => {
                let race = Race::from_bits_truncate(*bits);
                let name = race.display_name();
                if name.is_empty() {
                    format!("Race(0x{bits:x})")
                } else {
                    format!("Race({name})")
                }
            }
            CardQuery::LevelRankLink { op, value } => {
                let op_str = match op {
                    CmpOp::Eq => "==",
                    CmpOp::Le => "<=",
                    CmpOp::Ge => ">=",
                };
                format!("LevelRankLink({op_str} {value})")
            }
            CardQuery::Stat { kind, op, value } => {
                let op_str = match op {
                    CmpOp::Eq => "==",
                    CmpOp::Le => "<=",
                    CmpOp::Ge => ">=",
                };
                format!("Stat({kind:?} {op_str} {value})")
            }
            CardQuery::And(children) => {
                let inner: Vec<String> = children.iter().map(CardQuery::summary).collect();
                format!("And([{}])", inner.join(", "))
            }
            CardQuery::Or(children) => {
                let inner: Vec<String> = children.iter().map(CardQuery::summary).collect();
                format!("Or([{}])", inner.join(", "))
            }
            CardQuery::Except(base, excluded) => {
                format!("Except({}, {})", base.summary(), excluded.summary())
            }
        }
    }
}

fn matches_category(ct: CardType, cat: CardCategoryFilter) -> bool {
    match cat {
        CardCategoryFilter::Monster => ct.is_monster(),
        CardCategoryFilter::NormalMonster => ct.is_monster() && ct.contains(CardType::NORMAL),
        CardCategoryFilter::EffectMonster => ct.is_monster() && ct.contains(CardType::EFFECT),
        CardCategoryFilter::RitualMonster => ct.is_monster() && ct.contains(CardType::RITUAL),
        CardCategoryFilter::FusionMonster => ct.is_monster() && ct.contains(CardType::FUSION),
        CardCategoryFilter::SynchroMonster => ct.is_monster() && ct.contains(CardType::SYNCHRO),
        CardCategoryFilter::XyzMonster => ct.is_monster() && ct.contains(CardType::XYZ),
        CardCategoryFilter::PendulumMonster => ct.is_monster() && ct.contains(CardType::PENDULUM),
        CardCategoryFilter::LinkMonster => ct.is_monster() && ct.contains(CardType::LINK),
        CardCategoryFilter::Tuner => ct.is_monster() && ct.contains(CardType::TUNER),
        CardCategoryFilter::Spell => ct.is_spell(),
        CardCategoryFilter::Trap => ct.is_trap(),
        CardCategoryFilter::SpellOrTrap => ct.is_spell() || ct.is_trap(),
        CardCategoryFilter::QuickPlaySpell => ct.is_spell() && ct.contains(CardType::QUICKPLAY),
        CardCategoryFilter::ContinuousSpell => ct.is_spell() && ct.contains(CardType::CONTINUOUS),
        CardCategoryFilter::EquipSpell => ct.is_spell() && ct.contains(CardType::EQUIP),
        CardCategoryFilter::FieldSpell => ct.is_spell() && ct.contains(CardType::FIELD),
        CardCategoryFilter::RitualSpell => ct.is_spell() && ct.contains(CardType::RITUAL),
        CardCategoryFilter::ContinuousTrap => ct.is_trap() && ct.contains(CardType::CONTINUOUS),
        CardCategoryFilter::CounterTrap => ct.is_trap() && ct.contains(CardType::COUNTER),
    }
}

/// Maps an archetype category suffix (e.g., `"monster"`, `"monsters"`, `"Spell/Trap"`, `"Spells/Traps"`)
/// to its corresponding `CardCategoryFilter`. Returns `None` for generic `"card"` / `"cards"`.
pub fn category_filter_from_suffix(suffix: &str) -> Option<CardCategoryFilter> {
    let lower = suffix.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "card" || lower == "cards" {
        return None;
    }
    if lower.contains("spell/trap")
        || lower.contains("spells/traps")
        || lower.contains("spell or trap")
    {
        Some(CardCategoryFilter::SpellOrTrap)
    } else if lower.contains("pendulum monster") {
        Some(CardCategoryFilter::PendulumMonster)
    } else if lower.contains("synchro monster") {
        Some(CardCategoryFilter::SynchroMonster)
    } else if lower.contains("fusion monster") {
        Some(CardCategoryFilter::FusionMonster)
    } else if lower.contains("ritual monster") {
        Some(CardCategoryFilter::RitualMonster)
    } else if lower.contains("normal monster") {
        Some(CardCategoryFilter::NormalMonster)
    } else if lower.contains("effect monster") {
        Some(CardCategoryFilter::EffectMonster)
    } else if lower.contains("link monster") {
        Some(CardCategoryFilter::LinkMonster)
    } else if lower.contains("xyz monster") {
        Some(CardCategoryFilter::XyzMonster)
    } else if lower.starts_with("tuner") {
        Some(CardCategoryFilter::Tuner)
    } else if lower.contains("ritual spell") {
        Some(CardCategoryFilter::RitualSpell)
    } else if lower.contains("quick-play spell") {
        Some(CardCategoryFilter::QuickPlaySpell)
    } else if lower.contains("continuous spell") {
        Some(CardCategoryFilter::ContinuousSpell)
    } else if lower.contains("equip spell") {
        Some(CardCategoryFilter::EquipSpell)
    } else if lower.contains("field spell") {
        Some(CardCategoryFilter::FieldSpell)
    } else if lower.contains("continuous trap") {
        Some(CardCategoryFilter::ContinuousTrap)
    } else if lower.contains("counter trap") {
        Some(CardCategoryFilter::CounterTrap)
    } else if lower.contains("monster") || lower.contains("non-tuner") {
        Some(CardCategoryFilter::Monster)
    } else if lower.contains("spell") {
        Some(CardCategoryFilter::Spell)
    } else if lower.contains("trap") {
        Some(CardCategoryFilter::Trap)
    } else {
        None
    }
}

/// Formats a clean human-readable archetype requirement label without double-pluralization.
pub fn format_archetype_label(name: &str, category_suffix: &str) -> String {
    let trimmed = category_suffix.trim();
    if trimmed.is_empty() {
        format!("\"{name}\"")
    } else {
        format!("\"{name}\" {trimmed}")
    }
}

/// Constructs a `CardQuery` for an archetype and its optional category suffix.
pub fn build_archetype_query(name: &str, setcode: Option<u16>, category_suffix: &str) -> CardQuery {
    let base = CardQuery::Archetype {
        name: name.to_string(),
        setcode,
    };
    if let Some(cat) = category_filter_from_suffix(category_suffix) {
        CardQuery::And(vec![base, CardQuery::Category(cat)])
    } else {
        base
    }
}

/// Attempts to parse a natural-language PSCT requirement clause or sub-clause into a `CardQuery`.
/// Examples:
/// - `add 1 Spell/Trap that mentions "Dark Magician" from your Deck to your hand`
/// - `1 Level 4 or lower DARK Spellcaster monster, except "Magician's Rod"`
pub fn extract_queries_from_clause(
    clause_text: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery)> {
    let mut results = Vec::new();
    let lower = clause_text.to_ascii_lowercase();
    let map = ProtectionMap::build(clause_text);

    // 1. Check for "that mentions \"X\"" or "that specifically lists \"X\""
    for marker in ["that mentions \"", "that specifically lists the card \""] {
        let mut search_from = 0usize;
        while let Some(rel_pos) = lower[search_from..].find(marker) {
            let marker_pos = search_from + rel_pos;
            let quote_open = marker_pos + marker.len() - 1;
            if let Some(quote_close_rel) = clause_text[quote_open + 1..].find('"') {
                let quote_close = quote_open + 1 + quote_close_rel;
                let mentioned_name = &clause_text[quote_open + 1..quote_close];
                if let Some(target_id) = index.lookup_card_id_by_name(mentioned_name) {
                    let prefix = &lower[..marker_pos];
                    let mut conjuncts = Vec::new();
                    let detected_cat = detect_category_before_mentions(prefix);
                    if let Some(cat) = detected_cat {
                        conjuncts.push(CardQuery::Category(cat));
                    }
                    conjuncts.push(CardQuery::MentionsCard(target_id));

                    let base_query = if conjuncts.len() == 1 {
                        conjuncts.pop().unwrap()
                    } else {
                        CardQuery::And(conjuncts)
                    };

                    // Check for trailing `, except "Y"`
                    let after_quote = &clause_text[quote_close + 1..];
                    let final_query = attach_except_clause(base_query, after_quote, index);
                    let cat_prefix = match detected_cat {
                        Some(CardCategoryFilter::Monster) => "Monster that ",
                        Some(CardCategoryFilter::Spell) => "Spell that ",
                        Some(CardCategoryFilter::Trap) => "Trap that ",
                        Some(CardCategoryFilter::SpellOrTrap) => "Spell/Trap that ",
                        Some(CardCategoryFilter::FusionMonster) => "Fusion Monster that ",
                        Some(CardCategoryFilter::SynchroMonster) => "Synchro Monster that ",
                        Some(CardCategoryFilter::XyzMonster) => "Xyz Monster that ",
                        Some(CardCategoryFilter::LinkMonster) => "Link Monster that ",
                        Some(CardCategoryFilter::RitualMonster) => "Ritual Monster that ",
                        _ => "",
                    };
                    let label = format!("{cat_prefix}mentions \"{mentioned_name}\"");
                    results.push((label, final_query));
                }
                search_from = quote_close + 1;
            } else {
                break;
            }
        }
    }

    // 2. Extract quoted archetype requirements (e.g., `"Dark Magician" monster`, `"Cyber" Spell/Trap`)
    for q in map.quoted_regions() {
        let inner = q.inner.slice(clause_text).trim();
        if inner.is_empty() {
            continue;
        }
        let lower_inner = inner.to_ascii_lowercase();
        if is_token_entity_name(&lower_inner) || is_counter_entity_name(&lower_inner) {
            continue;
        }
        let before_quote = &clause_text[..q.outer.start];
        if is_preceded_by_card_mention_marker(before_quote)
            || before_quote
                .trim_end()
                .to_ascii_lowercase()
                .ends_with("except")
        {
            continue;
        }
        let after_quote = &clause_text[q.outer.end..];
        if let Some(category_suffix) = detect_archetype_category_suffix(after_quote) {
            let setcode = index.lookup_archetype_setcode(inner);
            let base_query = build_archetype_query(inner, setcode, &category_suffix);
            let final_query = attach_except_clause(base_query, after_quote, index);
            let label = format_archetype_label(inner, &category_suffix);
            if !results.iter().any(|(l, _)| l == &label) {
                results.push((label, final_query));
            }
        }
    }

    // 3. Check for unquoted stat / attribute / race / level monster requirements when no "mentions" or archetype matched
    if results.is_empty() {
        if let Some((label, q)) = parse_stat_type_requirement(clause_text, &map, index) {
            results.push((label, q));
        }
    }

    results
}

fn detect_category_before_mentions(prefix_lower: &str) -> Option<CardCategoryFilter> {
    let mut window_start = prefix_lower.len().saturating_sub(45);
    while window_start < prefix_lower.len() && !prefix_lower.is_char_boundary(window_start) {
        window_start += 1;
    }
    let tail = &prefix_lower[window_start..];
    if tail.contains("spell/trap")
        || tail.contains("spell or trap")
        || tail.contains("spells/traps")
    {
        Some(CardCategoryFilter::SpellOrTrap)
    } else if tail.contains("fusion monster") {
        Some(CardCategoryFilter::FusionMonster)
    } else if tail.contains("synchro monster") {
        Some(CardCategoryFilter::SynchroMonster)
    } else if tail.contains("xyz monster") {
        Some(CardCategoryFilter::XyzMonster)
    } else if tail.contains("link monster") {
        Some(CardCategoryFilter::LinkMonster)
    } else if tail.contains("ritual monster") {
        Some(CardCategoryFilter::RitualMonster)
    } else if tail.contains("monster") {
        Some(CardCategoryFilter::Monster)
    } else if tail.contains("spell") {
        Some(CardCategoryFilter::Spell)
    } else if tail.contains("trap") {
        Some(CardCategoryFilter::Trap)
    } else {
        None
    }
}

fn attach_except_clause(base: CardQuery, after_text: &str, index: &CardIndex) -> CardQuery {
    let lower = after_text.to_ascii_lowercase();
    if let Some(ex_pos) = lower.find("except \"") {
        let q_open = ex_pos + "except \"".len() - 1;
        if let Some(q_close_rel) = after_text[q_open + 1..].find('"') {
            let excluded_name = &after_text[q_open + 1..q_open + 1 + q_close_rel];
            if let Some(ex_id) = index.lookup_card_id_by_name(excluded_name) {
                return CardQuery::Except(Box::new(base), Box::new(CardQuery::NamedCard(ex_id)));
            }
        }
    }
    base
}

fn parse_stat_type_requirement(
    clause_text: &str,
    map: &ProtectionMap,
    index: &CardIndex,
) -> Option<(String, CardQuery)> {
    let lower = clause_text.to_ascii_lowercase();
    if !contains_whole_word(&lower, map, "monster")
        && !contains_whole_word(&lower, map, "monsters")
        && !contains_whole_word(&lower, map, "tuner")
        && !contains_whole_word(&lower, map, "tuners")
    {
        return None;
    }

    let mut filters = Vec::new();
    let mut label_parts = Vec::new();

    // Level / Rank / Link filter: e.g., "Level 4 or lower", "Level 7 or higher", "Level 4"
    'level_search: for prefix in ["level ", "rank ", "link-"] {
        let mut search_from = 0usize;
        while let Some(rel_pos) = lower[search_from..].find(prefix) {
            let pos = search_from + rel_pos;
            if map.is_in_quote(pos) {
                search_from = pos + prefix.len();
                continue;
            }
            let after = &lower[pos + prefix.len()..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(val) = digits.parse::<u8>() {
                let rest = &after[digits.len()..];
                let op = if rest.starts_with(" or lower") || rest.starts_with(" or less") {
                    CmpOp::Le
                } else if rest.starts_with(" or higher") || rest.starts_with(" or more") {
                    CmpOp::Ge
                } else {
                    CmpOp::Eq
                };
                filters.push(CardQuery::LevelRankLink { op, value: val });
                let formatted_prefix = match prefix {
                    "level " => "Level ",
                    "rank " => "Rank ",
                    "link-" => "Link-",
                    _ => prefix,
                };
                label_parts.push(format!(
                    "{}{}{}",
                    formatted_prefix,
                    val,
                    match op {
                        CmpOp::Le => " or lower",
                        CmpOp::Ge => " or higher",
                        CmpOp::Eq => "",
                    }
                ));
                break 'level_search;
            }
            search_from = pos + prefix.len();
        }
    }

    // Attribute filter
    const ATTRS: &[(&str, Attribute)] = &[
        ("dark", Attribute::DARK),
        ("light", Attribute::LIGHT),
        ("earth", Attribute::EARTH),
        ("water", Attribute::WATER),
        ("fire", Attribute::FIRE),
        ("wind", Attribute::WIND),
        ("divine", Attribute::DIVINE),
    ];
    for &(word, attr) in ATTRS {
        if contains_whole_word(&lower, map, word) {
            filters.push(CardQuery::Attribute(attr.bits()));
            label_parts.push(attr.display_name().to_string());
            break;
        }
    }

    // Race filter
    const RACES: &[(&str, Race)] = &[
        ("spellcaster", Race::SPELLCASTER),
        ("dragon", Race::DRAGON),
        ("warrior", Race::WARRIOR),
        ("fiend", Race::FIEND),
        ("fairy", Race::FAIRY),
        ("zombie", Race::ZOMBIE),
        ("machine", Race::MACHINE),
        ("cyberse", Race::CYBERSE),
        ("winged beast", Race::WINGEDBEAST),
        ("beast-warrior", Race::BEASTWARRIOR),
        ("sea serpent", Race::SEASERPENT),
        ("dinosaur", Race::DINOSAUR),
        ("psychic", Race::PSYCHIC),
        ("wyrm", Race::WYRM),
        ("illusion", Race::ILLUSION),
        ("thunder", Race::THUNDER),
        ("plant", Race::PLANT),
        ("insect", Race::INSECT),
        ("aqua", Race::AQUA),
        ("pyro", Race::PYRO),
        ("rock", Race::ROCK),
        ("reptile", Race::REPTILE),
        ("fish", Race::FISH),
        ("beast", Race::BEAST),
    ];
    for &(word, race) in RACES {
        if contains_whole_word(&lower, map, word) {
            filters.push(CardQuery::Race(race.bits()));
            label_parts.push(race.display_name().to_string());
            break;
        }
    }

    if filters.is_empty() {
        return None;
    }

    if contains_whole_word(&lower, map, "tuner") || contains_whole_word(&lower, map, "tuners") {
        filters.push(CardQuery::Category(CardCategoryFilter::Tuner));
        label_parts.push("Tuner".to_string());
    } else {
        filters.push(CardQuery::Category(CardCategoryFilter::Monster));
        label_parts.push("monster".to_string());
    }

    let base = CardQuery::And(filters);
    let final_query = attach_except_clause(base, clause_text, index);
    Some((label_parts.join(" "), final_query))
}

fn contains_whole_word(haystack_lower: &str, map: &ProtectionMap, word_lower: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = haystack_lower[start..].find(word_lower) {
        let abs = start + pos;
        let end = abs + word_lower.len();
        let in_quote = (abs..end).any(|idx| map.is_in_quote(idx));
        let before_ok = abs == 0 || !haystack_lower.as_bytes()[abs - 1].is_ascii_alphanumeric();
        let after_ok =
            end >= haystack_lower.len() || !haystack_lower.as_bytes()[end].is_ascii_alphanumeric();
        if !in_quote && before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}
