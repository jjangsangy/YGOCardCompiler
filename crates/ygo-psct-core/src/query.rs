use crate::db::CardIndex;
use crate::lexer::{
    tokenize_psct, HeadCategory, LevelKind, ProtectionMap, SpannedToken, SubTypeToken, Token,
};
use crate::ner::{
    detect_archetype_context_with_card_check, is_counter_entity_name, is_token_entity_name,
};
use crate::types::{Attribute, CardData, CardType, Race, Span};
use serde::{Deserialize, Serialize};
use winnow::combinator::{alt, opt, repeat};
use winnow::error::{ContextError, ErrMode};
use winnow::prelude::*;
use winnow::token::any;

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
    LevelRankLink {
        #[serde(default)]
        kind: LevelKind,
        op: CmpOp,
        value: u8,
    },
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
    GeminiMonster,
    SpiritMonster,
    UnionMonster,
    FlipMonster,
    ToonMonster,
    Tuner,
    Spell,
    Trap,
    SpellOrTrap,
    NormalSpell,
    QuickPlaySpell,
    ContinuousSpell,
    EquipSpell,
    FieldSpell,
    RitualSpell,
    NormalTrap,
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
    pub const fn matches_u8(self, lhs: u8, rhs: u8) -> bool {
        match self {
            CmpOp::Eq => lhs == rhs,
            CmpOp::Le => lhs <= rhs,
            CmpOp::Ge => lhs >= rhs,
        }
    }

    pub const fn matches_stat_u32(self, card_stat: i32, rhs: u32) -> bool {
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
                    if *code != 0 {
                        if card.has_setcode(*code) {
                            return true;
                        }
                        for &alt_code in index.lookup_all_archetype_setcodes(name) {
                            if alt_code != 0 && card.has_setcode(alt_code) {
                                return true;
                            }
                        }
                        return false;
                    }
                }
                let alt_codes = index.lookup_all_archetype_setcodes(name);
                if alt_codes.iter().any(|&c| c != 0) {
                    return alt_codes.iter().any(|&c| c != 0 && card.has_setcode(c));
                }
                // Support name-substring matching for archetypes without a setcode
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
            CardQuery::LevelRankLink { kind, op, value } => {
                if !card.card_type.is_monster() {
                    return false;
                }
                let kind_ok = match kind {
                    LevelKind::Level => !card.card_type.intersects(CardType::XYZ | CardType::LINK),
                    LevelKind::Rank => card.card_type.contains(CardType::XYZ),
                    LevelKind::Link => card.card_type.contains(CardType::LINK),
                    LevelKind::LevelRank => !card.card_type.contains(CardType::LINK),
                    LevelKind::LevelLink => !card.card_type.contains(CardType::XYZ),
                    LevelKind::LevelRankLink => true,
                };
                kind_ok && op.matches_u8(card.level_or_rank(), *value)
            }
            CardQuery::Stat { kind, op, value } => {
                if !card.card_type.is_monster() {
                    return false;
                }
                match kind {
                    StatKind::Atk => op.matches_stat_u32(card.atk, *value),
                    StatKind::Def => match card.card_type.contains(CardType::LINK) {
                        true => false,
                        false => op.matches_stat_u32(card.def, *value),
                    },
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
            CardQuery::Archetype { name, setcode } => match setcode {
                Some(code) => format!("Archetype(\"{name}\", 0x{code:04x})"),
                None => format!("Archetype(\"{name}\")"),
            },
            CardQuery::MentionsCard(id) => format!("MentionsCard({id})"),
            CardQuery::Category(cat) => format!("Category({cat:?})"),
            CardQuery::Attribute(bits) => {
                let attr = Attribute::from_bits_truncate(*bits);
                let name = attr.display_name();
                match name.is_empty() {
                    true => format!("Attribute(0x{bits:x})"),
                    false => format!("Attribute({name})"),
                }
            }
            CardQuery::Race(bits) => {
                let race = Race::from_bits_truncate(*bits);
                let name = race.display_name();
                match name.is_empty() {
                    true => format!("Race(0x{bits:x})"),
                    false => format!("Race({name})"),
                }
            }
            CardQuery::LevelRankLink { op, value, .. } => {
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
        CardCategoryFilter::GeminiMonster => ct.is_monster() && ct.contains(CardType::GEMINI),
        CardCategoryFilter::SpiritMonster => ct.is_monster() && ct.contains(CardType::SPIRIT),
        CardCategoryFilter::UnionMonster => ct.is_monster() && ct.contains(CardType::UNION),
        CardCategoryFilter::FlipMonster => ct.is_monster() && ct.contains(CardType::FLIP),
        CardCategoryFilter::ToonMonster => ct.is_monster() && ct.contains(CardType::TOON),
        CardCategoryFilter::Tuner => ct.is_monster() && ct.contains(CardType::TUNER),
        CardCategoryFilter::Spell => ct.is_spell(),
        CardCategoryFilter::Trap => ct.is_trap(),
        CardCategoryFilter::SpellOrTrap => ct.is_spell() || ct.is_trap(),
        CardCategoryFilter::NormalSpell => {
            ct.is_spell()
                && !ct.intersects(
                    CardType::QUICKPLAY
                        | CardType::CONTINUOUS
                        | CardType::EQUIP
                        | CardType::FIELD
                        | CardType::RITUAL,
                )
        }
        CardCategoryFilter::QuickPlaySpell => ct.is_spell() && ct.contains(CardType::QUICKPLAY),
        CardCategoryFilter::ContinuousSpell => ct.is_spell() && ct.contains(CardType::CONTINUOUS),
        CardCategoryFilter::EquipSpell => ct.is_spell() && ct.contains(CardType::EQUIP),
        CardCategoryFilter::FieldSpell => ct.is_spell() && ct.contains(CardType::FIELD),
        CardCategoryFilter::RitualSpell => ct.is_spell() && ct.contains(CardType::RITUAL),
        CardCategoryFilter::NormalTrap => {
            ct.is_trap() && !ct.intersects(CardType::CONTINUOUS | CardType::COUNTER)
        }
        CardCategoryFilter::ContinuousTrap => ct.is_trap() && ct.contains(CardType::CONTINUOUS),
        CardCategoryFilter::CounterTrap => ct.is_trap() && ct.contains(CardType::COUNTER),
    }
}

/// Maps a `(Option<SubTypeToken>, HeadCategory)` token pair to a `CardCategoryFilter` via exhaustive `match`.
pub const fn resolve_category_filter(
    sub_type: Option<SubTypeToken>,
    head: HeadCategory,
) -> Option<CardCategoryFilter> {
    match (sub_type, head) {
        (_, HeadCategory::SpellOrTrap) => Some(CardCategoryFilter::SpellOrTrap),
        (_, HeadCategory::Tuner) => Some(CardCategoryFilter::Tuner),
        (Some(SubTypeToken::Fusion), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::FusionMonster)
        }
        (Some(SubTypeToken::Synchro), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::SynchroMonster)
        }
        (Some(SubTypeToken::Xyz), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::XyzMonster)
        }
        (Some(SubTypeToken::Link), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::LinkMonster)
        }
        (Some(SubTypeToken::Pendulum), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::PendulumMonster)
        }
        (Some(SubTypeToken::Ritual), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::RitualMonster)
        }
        (Some(SubTypeToken::Normal), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::NormalMonster)
        }
        (Some(SubTypeToken::Effect), HeadCategory::Monster | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::EffectMonster)
        }
        (
            Some(SubTypeToken::Gemini),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => Some(CardCategoryFilter::GeminiMonster),
        (
            Some(SubTypeToken::Spirit),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => Some(CardCategoryFilter::SpiritMonster),
        (
            Some(SubTypeToken::Union),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => Some(CardCategoryFilter::UnionMonster),
        (
            Some(SubTypeToken::Flip),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => Some(CardCategoryFilter::FlipMonster),
        (
            Some(SubTypeToken::Toon),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => Some(CardCategoryFilter::ToonMonster),
        (
            Some(
                SubTypeToken::Field
                | SubTypeToken::QuickPlay
                | SubTypeToken::Continuous
                | SubTypeToken::Equip
                | SubTypeToken::Counter,
            ),
            HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute,
        ) => None,
        (_, HeadCategory::Monster | HeadCategory::NonTuner | HeadCategory::Tribute) => {
            Some(CardCategoryFilter::Monster)
        }
        (Some(SubTypeToken::Normal), HeadCategory::Spell) => Some(CardCategoryFilter::NormalSpell),
        (Some(SubTypeToken::Ritual), HeadCategory::Spell) => Some(CardCategoryFilter::RitualSpell),
        (Some(SubTypeToken::QuickPlay), HeadCategory::Spell) => {
            Some(CardCategoryFilter::QuickPlaySpell)
        }
        (Some(SubTypeToken::Continuous), HeadCategory::Spell) => {
            Some(CardCategoryFilter::ContinuousSpell)
        }
        (Some(SubTypeToken::Equip), HeadCategory::Spell) => Some(CardCategoryFilter::EquipSpell),
        (Some(SubTypeToken::Field), HeadCategory::Spell) => Some(CardCategoryFilter::FieldSpell),
        (_, HeadCategory::Spell) => Some(CardCategoryFilter::Spell),
        (Some(SubTypeToken::Normal), HeadCategory::Trap) => Some(CardCategoryFilter::NormalTrap),
        (Some(SubTypeToken::Continuous), HeadCategory::Trap) => {
            Some(CardCategoryFilter::ContinuousTrap)
        }
        (Some(SubTypeToken::Counter), HeadCategory::Trap) => Some(CardCategoryFilter::CounterTrap),
        (_, HeadCategory::Trap) => Some(CardCategoryFilter::Trap),
        (_, HeadCategory::Card) => None,
    }
}

/// Maps a `(SubTypeToken, HeadCategory)` pair to its excluded `CardCategoryFilter` for `non-<SubType>` modifiers.
pub const fn sub_type_to_excluded_category(
    sub_type: SubTypeToken,
    head: HeadCategory,
) -> Option<CardCategoryFilter> {
    match (sub_type, head) {
        (SubTypeToken::Fusion, _) => Some(CardCategoryFilter::FusionMonster),
        (SubTypeToken::Synchro, _) => Some(CardCategoryFilter::SynchroMonster),
        (SubTypeToken::Xyz, _) => Some(CardCategoryFilter::XyzMonster),
        (SubTypeToken::Link, _) => Some(CardCategoryFilter::LinkMonster),
        (SubTypeToken::Pendulum, _) => Some(CardCategoryFilter::PendulumMonster),
        (SubTypeToken::Ritual, HeadCategory::Spell) => Some(CardCategoryFilter::RitualSpell),
        (SubTypeToken::Ritual, _) => Some(CardCategoryFilter::RitualMonster),
        (SubTypeToken::Effect, _) => Some(CardCategoryFilter::EffectMonster),
        (SubTypeToken::Normal, HeadCategory::Spell) => Some(CardCategoryFilter::NormalSpell),
        (SubTypeToken::Normal, HeadCategory::Trap) => Some(CardCategoryFilter::NormalTrap),
        (SubTypeToken::Normal, _) => Some(CardCategoryFilter::NormalMonster),
        (SubTypeToken::QuickPlay, _) => Some(CardCategoryFilter::QuickPlaySpell),
        (SubTypeToken::Equip, _) => Some(CardCategoryFilter::EquipSpell),
        (SubTypeToken::Field, _) => Some(CardCategoryFilter::FieldSpell),
        (SubTypeToken::Counter, _) => Some(CardCategoryFilter::CounterTrap),
        (SubTypeToken::Continuous, HeadCategory::Trap) => Some(CardCategoryFilter::ContinuousTrap),
        (SubTypeToken::Continuous, _) => Some(CardCategoryFilter::ContinuousSpell),
        (SubTypeToken::Gemini, _) => Some(CardCategoryFilter::GeminiMonster),
        (SubTypeToken::Spirit, _) => Some(CardCategoryFilter::SpiritMonster),
        (SubTypeToken::Union, _) => Some(CardCategoryFilter::UnionMonster),
        (SubTypeToken::Flip, _) => Some(CardCategoryFilter::FlipMonster),
        (SubTypeToken::Toon, _) => Some(CardCategoryFilter::ToonMonster),
    }
}

fn wrap_with_exclusion(query: CardQuery, excluded: CardQuery) -> CardQuery {
    match query {
        CardQuery::Except(base, prev_ex) => {
            let combined = match *prev_ex {
                CardQuery::Or(mut items) => {
                    if !items.contains(&excluded) {
                        items.push(excluded);
                    }
                    CardQuery::Or(items)
                }
                other => {
                    if other == excluded {
                        other
                    } else {
                        CardQuery::Or(vec![other, excluded])
                    }
                }
            };
            CardQuery::Except(base, Box::new(combined))
        }
        other => CardQuery::Except(Box::new(other), Box::new(excluded)),
    }
}

/// Maps an archetype category suffix (e.g., `"monster"`, `"monsters"`, `"Spell/Trap"`, `"Spells/Traps"`)
/// to its corresponding `CardCategoryFilter` by tokenizing with `logos` and dispatching via `resolve_category_filter`.
pub fn category_filter_from_suffix(suffix: &str) -> Option<CardCategoryFilter> {
    let tokens = tokenize_psct(suffix);
    let mut sub_type = None;
    let mut head_cat = None;
    for t in &tokens {
        match t.tok {
            Token::SubType(st) if sub_type.is_none() => sub_type = Some(st),
            Token::HeadCategory(hc) => head_cat = Some(hc),
            _ => {}
        }
    }
    match (sub_type, head_cat) {
        (sub, Some(head)) => resolve_category_filter(sub, head),
        (Some(SubTypeToken::Pendulum), None) => Some(CardCategoryFilter::PendulumMonster),
        _ => None,
    }
}

/// Formats a clean human-readable archetype requirement label without double-pluralization.
pub fn format_archetype_label(name: &str, category_suffix: &str) -> String {
    let trimmed = category_suffix.trim();
    match trimmed.is_empty() {
        true => format!("\"{name}\""),
        false => format!("\"{name}\" {trimmed}"),
    }
}

/// Constructs a `CardQuery` for an archetype and its optional category suffix.
pub fn build_archetype_query(name: &str, setcode: Option<u16>, category_suffix: &str) -> CardQuery {
    let base = CardQuery::Archetype {
        name: name.to_string(),
        setcode,
    };
    let is_non_tuner = tokenize_psct(category_suffix)
        .iter()
        .any(|t| t.tok == Token::HeadCategory(HeadCategory::NonTuner));
    let with_cat = match category_filter_from_suffix(category_suffix) {
        Some(cat) => CardQuery::And(vec![base, CardQuery::Category(cat)]),
        None => base,
    };
    if is_non_tuner {
        wrap_with_exclusion(with_cat, CardQuery::Category(CardCategoryFilter::Tuner))
    } else {
        with_cat
    }
}

// =============================================================================
// WINNOW PARSER COMBINATORS FOR `CardRequirementNP` & `MentionsPhrase`
// =============================================================================

#[derive(Debug, Clone)]
pub(crate) enum NPItem<'a> {
    Level(Vec<(LevelKind, CmpOp, u8)>),
    Attr(Attribute),
    NonAttr(Attribute),
    Race(Race),
    NonRace(Race),
    SubType(SubTypeToken),
    NonSubType(SubTypeToken),
    Tuner,
    NonTuner,
    Quoted(&'a str, Span),
    Connector,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedRequirementNP<'a> {
    pub span: Span,
    pub items: Vec<NPItem<'a>>,
    pub head_cat: HeadCategory,
    pub post_stats: Vec<(StatKind, CmpOp, u32)>,
    pub post_stats_is_or: bool,
    pub except_names: Vec<&'a str>,
}

pub(crate) fn parse_level_mod<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<Vec<(LevelKind, CmpOp, u8)>> {
    // 1. `Link-N` (`Token::LinkRating(val)`) followed by optional `or higher` / `or lower` or disjunctive `or Link-M`
    if let Some(first) = input.first() {
        if !first.in_paren {
            if let Token::LinkRating(val) = first.tok {
                if val <= 13 {
                    let _ = any.parse_next(input)?;
                    let op =
                        opt(
                            any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
                                (true, Token::CmpOp(op)) => Some(op),
                                _ => None,
                            }),
                        )
                        .parse_next(input)?
                        .unwrap_or(CmpOp::Eq);
                    return Ok(vec![(LevelKind::Link, op, val)]);
                }
            }
        }
    }

    // 2. `Level` / `Rank` / `Link-` (with optional `/ Rank`, `/ Link`, `/ Link-`) followed by number(s) or comparator
    let mut kind = any
        .verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::LevelRankLinkKw(k)) => Some(k),
            _ => None,
        })
        .parse_next(input)?;

    let mut saw_rank = kind == LevelKind::Rank;
    let mut saw_link = kind == LevelKind::Link;
    let mut inline_link_val: Option<u8> = None;
    loop {
        let cp = *input;
        let slash = opt(any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::Slash))
            .parse_next(input)?;
        if slash.is_none() {
            break;
        }
        if let Some(first) = input.first() {
            if !first.in_paren {
                match first.tok {
                    Token::LevelRankLinkKw(LevelKind::Rank) => {
                        let _ = any.parse_next(input)?;
                        saw_rank = true;
                        continue;
                    }
                    Token::LevelRankLinkKw(LevelKind::Link)
                    | Token::SubType(SubTypeToken::Link) => {
                        let _ = any.parse_next(input)?;
                        saw_link = true;
                        continue;
                    }
                    Token::LinkRating(v) if v <= 13 => {
                        let _ = any.parse_next(input)?;
                        saw_link = true;
                        inline_link_val = Some(v);
                        break;
                    }
                    _ => {}
                }
            }
        }
        *input = cp;
        break;
    }

    if kind == LevelKind::Level {
        kind = match (saw_rank, saw_link) {
            (true, true) => LevelKind::LevelRankLink,
            (true, false) => LevelKind::LevelRank,
            (false, true) => LevelKind::LevelLink,
            (false, false) => LevelKind::Level,
        };
    }

    let val = match inline_link_val {
        Some(v) => v,
        None => any
            .verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
                (true, Token::Number(n)) if n <= 13 => Some(n as u8),
                _ => None,
            })
            .parse_next(input)?,
    };
    if let Some(op) = opt(
        any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::CmpOp(op)) => Some(op),
            _ => None,
        }),
    )
    .parse_next(input)?
    {
        return Ok(vec![(kind, op, val)]);
    }

    // Check for disjunctive level/rank numbers (e.g., `Level 1 or 8`, `Level 3, 4, or 5`)
    let mut out = vec![(kind, CmpOp::Eq, val)];
    let mut prev_val = val;
    loop {
        let checkpoint = *input;
        let _ = opt(any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::Comma))
            .parse_next(input)?;
        let has_conn = opt(any.verify(|t: &SpannedToken<'a>| {
            !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr | Token::Slash)
        }))
        .parse_next(input)?
        .is_some();
        let next_num = opt(
            any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
                (true, Token::Number(n)) if n <= 13 && (n as u8) > prev_val => Some(n as u8),
                _ => None,
            }),
        )
        .parse_next(input)?;
        match (has_conn || checkpoint.len() > input.len() + 1, next_num) {
            (true, Some(n2)) => {
                out.push((kind, CmpOp::Eq, n2));
                prev_val = n2;
            }
            _ => {
                *input = checkpoint;
                break;
            }
        }
    }

    Ok(out)
}

fn parse_single_stat_constraint<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<(StatKind, CmpOp, u32)> {
    let val = any
        .verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::Number(n)) => Some(n),
            _ => None,
        })
        .parse_next(input)?;
    let op = opt(
        any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::CmpOp(op)) => Some(op),
            _ => None,
        }),
    )
    .parse_next(input)?
    .unwrap_or(CmpOp::Eq);
    let _ = opt(any.verify(|t: &SpannedToken<'a>| {
        !t.in_paren && t.tok == Token::Word && t.slice.eq_ignore_ascii_case("original")
    }))
    .parse_next(input)?;
    let kind = any
        .verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::StatKw(k)) => Some(k),
            _ => None,
        })
        .parse_next(input)?;
    Ok((kind, op, val))
}

/// Parses a post-nominal stat filter introduced by `with` (e.g., `with 1500 or less ATK`,
/// `with 2500 ATK and 2100 DEF`, `with 2000 ATK or 1500 DEF`, `with 1500 or less ATK or DEF`,
/// `with 1000 or less original ATK`, `with 2500 original ATK/DEF`).
#[allow(clippy::type_complexity)]
pub(crate) fn parse_post_stat_clause<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<(Vec<(StatKind, CmpOp, u32)>, bool)> {
    let _ = any
        .verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::With)
        .parse_next(input)?;
    let first = parse_single_stat_constraint.parse_next(input)?;
    let mut stats = vec![first];
    let mut is_or = false;

    let checkpoint = *input;
    let conn_opt = opt(any.verify(|t: &SpannedToken<'a>| {
        !t.in_paren && matches!(t.tok, Token::And | Token::Or | Token::AndOr | Token::Slash)
    }))
    .parse_next(input)?;
    if let Some(conn_tok) = conn_opt {
        let conn_is_or = matches!(conn_tok.tok, Token::Or | Token::AndOr);
        if let Some(s2) = opt(parse_single_stat_constraint).parse_next(input)? {
            is_or = conn_is_or;
            stats.push(s2);
        } else {
            let _ = opt(any.verify(|t: &SpannedToken<'a>| {
                !t.in_paren && t.tok == Token::Word && t.slice.eq_ignore_ascii_case("original")
            }))
            .parse_next(input)?;
            if let Some(k2) =
                opt(
                    any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
                        (true, Token::StatKw(k)) => Some(k),
                        _ => None,
                    }),
                )
                .parse_next(input)?
            {
                is_or = conn_is_or;
                stats.push((k2, first.1, first.2));
            } else {
                *input = checkpoint;
            }
        }
    } else {
        *input = checkpoint;
    }

    Ok((stats, is_or))
}

fn is_modifier_token(tok: Token) -> bool {
    matches!(
        tok,
        Token::LevelRankLinkKw(_)
            | Token::LinkRating(_)
            | Token::Attribute(_)
            | Token::NonAttribute(_)
            | Token::Race(_)
            | Token::NonRace(_)
            | Token::SubType(_)
            | Token::NonSubType(_)
            | Token::Quoted
    )
}

fn is_non_structural_adj(t: &SpannedToken<'_>) -> bool {
    !t.in_paren
        && t.tok == Token::Word
        && (t.slice.eq_ignore_ascii_case("face-up")
            || t.slice.eq_ignore_ascii_case("face-down")
            || t.slice.eq_ignore_ascii_case("other"))
}

fn parse_connector_before_modifier<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    // Only consume a connector (`,`, `/`, `or`, `and`, `and/or`, `through`, or count `1`)
    // if another modifier token follows before the head noun
    let _ = any
        .verify(|t: &SpannedToken<'a>| {
            !t.in_paren
                && matches!(
                    t.tok,
                    Token::Comma
                        | Token::Slash
                        | Token::Or
                        | Token::And
                        | Token::AndOr
                        | Token::Through
                        | Token::Number(1)
                )
        })
        .parse_next(input)?;
    // Allow e.g. `, or 1 "Constellar"` by consuming up to 2 consecutive connector tokens if followed by a modifier
    repeat::<_, _, (), _, _>(
        0..=2,
        any.verify(|t: &SpannedToken<'a>| {
            !t.in_paren
                && matches!(
                    t.tok,
                    Token::Or | Token::And | Token::AndOr | Token::Through | Token::Number(1)
                )
        }),
    )
    .parse_next(input)?;

    match input.first() {
        Some(next)
            if !next.in_paren
                && (is_modifier_token(next.tok)
                    || matches!(
                        next.tok,
                        Token::HeadCategory(HeadCategory::Tuner | HeadCategory::NonTuner)
                    )) =>
        {
            Ok(NPItem::Connector)
        }
        _ => Err(ErrMode::Backtrack(ContextError::new())),
    }
}

fn parse_tuner_pre_item<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    let Some(first) = input.first() else {
        return Err(ErrMode::Backtrack(ContextError::new()));
    };
    if first.in_paren || first.slice.to_ascii_lowercase().contains("monster") {
        return Err(ErrMode::Backtrack(ContextError::new()));
    }
    let item = match first.tok {
        Token::HeadCategory(HeadCategory::Tuner) => NPItem::Tuner,
        Token::HeadCategory(HeadCategory::NonTuner) => NPItem::NonTuner,
        _ => return Err(ErrMode::Backtrack(ContextError::new())),
    };
    match input.get(1) {
        Some(next)
            if !next.in_paren
                && (is_modifier_token(next.tok) || matches!(next.tok, Token::HeadCategory(_))) =>
        {
            let _ = any.parse_next(input)?;
            Ok(item)
        }
        _ => Err(ErrMode::Backtrack(ContextError::new())),
    }
}

pub(crate) fn parse_np_pre_item<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    alt((
        parse_level_mod.map(NPItem::Level),
        parse_tuner_pre_item,
        any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::Attribute(a)) => Some(NPItem::Attr(a)),
            (true, Token::NonAttribute(a)) => Some(NPItem::NonAttr(a)),
            (true, Token::Race(r)) => Some(NPItem::Race(r)),
            (true, Token::NonRace(r)) => Some(NPItem::NonRace(r)),
            (true, Token::SubType(st)) => {
                if st == SubTypeToken::Field && t.slice == "field" {
                    None
                } else {
                    Some(NPItem::SubType(st))
                }
            }
            (true, Token::NonSubType(st)) => Some(NPItem::NonSubType(st)),
            (true, Token::Quoted) => {
                let inner = t.unquoted_inner().trim();
                let lower = inner.to_ascii_lowercase();
                if inner.is_empty()
                    || is_token_entity_name(&lower)
                    || is_counter_entity_name(&lower)
                {
                    None
                } else {
                    Some(NPItem::Quoted(inner, t.span))
                }
            }
            _ => None,
        }),
        parse_connector_before_modifier,
    ))
    .parse_next(input)
}

pub(crate) fn parse_head_category_token<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<(HeadCategory, bool, Span)> {
    any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
        (true, Token::HeadCategory(cat)) => Some((cat, t.is_plural_head(), t.span)),
        _ => None,
    })
    .parse_next(input)
}

pub(crate) fn parse_except_clause<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<Vec<&'a str>> {
    let _ = opt(any.verify(|t: &SpannedToken<'a>| matches!(t.tok, Token::Comma | Token::LParen)))
        .parse_next(input)?;
    alt((
        any.verify(|t: &SpannedToken<'a>| t.tok == Token::Except)
            .void(),
        (
            any.verify(|t: &SpannedToken<'a>| t.slice.eq_ignore_ascii_case("other")),
            any.verify(|t: &SpannedToken<'a>| t.slice.eq_ignore_ascii_case("than")),
        )
            .void(),
    ))
    .parse_next(input)?;
    // Skip optional category/article words before the quote (e.g. `except "Magician's Rod"` or `except a "Frog" monster`)
    let _ = opt(any.verify(|t: &SpannedToken<'a>| matches!(t.tok, Token::Word | Token::Number(1))))
        .parse_next(input)?;
    let first = any
        .verify_map(|t: SpannedToken<'a>| match t.tok {
            Token::Quoted => Some(t.unquoted_inner().trim()),
            _ => None,
        })
        .parse_next(input)?;
    let mut names = vec![first];
    loop {
        let checkpoint = *input;
        let has_comma = opt(any.verify(|t: &SpannedToken<'a>| t.tok == Token::Comma))
            .parse_next(input)?
            .is_some();
        let has_conn = opt(any
            .verify(|t: &SpannedToken<'a>| matches!(t.tok, Token::Or | Token::And | Token::AndOr)))
        .parse_next(input)?
        .is_some();
        if !has_comma && !has_conn {
            *input = checkpoint;
            break;
        }
        let _ = opt(any.verify(|t: &SpannedToken<'a>| {
            t.slice.eq_ignore_ascii_case("a")
                || t.slice.eq_ignore_ascii_case("an")
                || t.slice.eq_ignore_ascii_case("the")
        }))
        .parse_next(input)?;
        match opt(any.verify_map(|t: SpannedToken<'a>| match t.tok {
            Token::Quoted => Some(t.unquoted_inner().trim()),
            _ => None,
        }))
        .parse_next(input)?
        {
            Some(next_name) => names.push(next_name),
            None => {
                *input = checkpoint;
                break;
            }
        }
    }
    Ok(names)
}

/// Parses a complete `CardRequirementNP` starting at `input`:
/// `[Count/Determiner]? PreItem* HeadCategory PostStatClause? ExceptClause?`
pub(crate) fn parse_card_requirement_np<'a>(
    input: &mut &[SpannedToken<'a>],
) -> ModalResult<ParsedRequirementNP<'a>> {
    let start_span = input
        .first()
        .map(|t| t.span)
        .ok_or_else(|| ErrMode::Backtrack(ContextError::new()))?;

    // Optional leading count determiner (`1`, `2`, `1 or more`, `2 or more`, `2+`, `up to 2`)
    let has_count = opt(alt((
        (
            any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::UpToKw),
            any.verify(|t: &SpannedToken<'a>| !t.in_paren && matches!(t.tok, Token::Number(_))),
        )
            .void(),
        (
            any.verify(|t: &SpannedToken<'a>| !t.in_paren && matches!(t.tok, Token::Number(_))),
            opt(any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::CmpOp(CmpOp::Ge))),
        )
            .void(),
        any.verify(|t: &SpannedToken<'a>| !t.in_paren && matches!(t.tok, Token::CountPlus(_)))
            .void(),
    )))
    .parse_next(input)?
    .is_some();

    if has_count {
        repeat::<_, _, (), _, _>(0..=2, any.verify(is_non_structural_adj)).parse_next(input)?;
    }

    let items: Vec<NPItem<'a>> = repeat(0.., parse_np_pre_item).parse_next(input)?;
    let (head_cat, _head_is_plural, head_span) = parse_head_category_token.parse_next(input)?;

    let (post_stats, post_stats_is_or) = opt(parse_post_stat_clause)
        .parse_next(input)?
        .unwrap_or_default();

    // Check if an `except "X"` clause follows (either directly or after a short zone phrase like `from your hand or Deck in your Pendulum Zone, except "X"`)
    let mut except_names = opt(parse_except_clause)
        .parse_next(input)?
        .unwrap_or_default();
    if except_names.is_empty() {
        let lookahead = *input;
        for idx in 0..lookahead.len().min(14) {
            if matches!(
                lookahead[idx].tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::Quoted
            ) {
                break;
            }
            if lookahead[idx].tok == Token::Except {
                let mut ex_slice = &lookahead[idx..];
                except_names = opt(parse_except_clause)
                    .parse_next(&mut ex_slice)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                break;
            }
        }
    }

    let end_offset = head_span.end;
    Ok(ParsedRequirementNP {
        span: Span::new(start_span.start, end_offset),
        items,
        head_cat,
        post_stats,
        post_stats_is_or,
        except_names,
    })
}

impl<'a> ParsedRequirementNP<'a> {
    /// Returns true if this NP has at least one constraining filter (Level/Rank/Link, Attribute, Race, Stat,
    /// compound `Tuner`/`non-Tuner` + `SubType`, or Quoted Archetype).
    pub fn has_constraining_filter(&self) -> bool {
        let has_tuner_or_nontuner =
            matches!(self.head_cat, HeadCategory::Tuner | HeadCategory::NonTuner)
                || self
                    .items
                    .iter()
                    .any(|item| matches!(item, NPItem::Tuner | NPItem::NonTuner));
        let has_subtype = self
            .items
            .iter()
            .any(|item| matches!(item, NPItem::SubType(_) | NPItem::NonSubType(_)));

        let has_ability_subtype = self.items.iter().any(|item| {
            matches!(
                item,
                NPItem::SubType(
                    SubTypeToken::Gemini
                        | SubTypeToken::Spirit
                        | SubTypeToken::Union
                        | SubTypeToken::Flip
                        | SubTypeToken::Toon
                )
            )
        });

        !self.post_stats.is_empty()
            || (has_tuner_or_nontuner && has_subtype)
            || has_ability_subtype
            || self.items.iter().any(|item| {
                matches!(
                    item,
                    NPItem::Level(..)
                        | NPItem::Attr(_)
                        | NPItem::NonAttr(_)
                        | NPItem::Race(_)
                        | NPItem::NonRace(_)
                        | NPItem::Quoted(..)
                )
            })
    }

    /// Returns true when an unquoted NP has a specific compound or level/stat/subtype constraint
    /// (excluding bare single-Race or single-Attribute generic monster filters like `1 Wyrm monster`).
    pub fn has_specific_disjunct_constraint(&self) -> bool {
        if !self.post_stats.is_empty() {
            return true;
        }
        if self.items.iter().any(|item| {
            matches!(
                item,
                NPItem::Level(..)
                    | NPItem::SubType(
                        SubTypeToken::Gemini
                            | SubTypeToken::Spirit
                            | SubTypeToken::Union
                            | SubTypeToken::Flip
                            | SubTypeToken::Toon
                    )
            )
        }) {
            return true;
        }
        let has_tuner_or_nontuner =
            matches!(self.head_cat, HeadCategory::Tuner | HeadCategory::NonTuner)
                || self
                    .items
                    .iter()
                    .any(|item| matches!(item, NPItem::Tuner | NPItem::NonTuner));
        let has_subtype = self
            .items
            .iter()
            .any(|item| matches!(item, NPItem::SubType(_) | NPItem::NonSubType(_)))
            || matches!(self.head_cat, HeadCategory::Tuner);
        if has_tuner_or_nontuner
            && self
                .items
                .iter()
                .any(|item| matches!(item, NPItem::SubType(_) | NPItem::NonSubType(_)))
        {
            return true;
        }
        let attr_or_race_count = self
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    NPItem::Attr(_) | NPItem::NonAttr(_) | NPItem::Race(_) | NPItem::NonRace(_)
                )
            })
            .count();
        (has_subtype && attr_or_race_count >= 1) || attr_or_race_count >= 2
    }

    /// Builds the `CardCategoryFilter` list for this NP's subtypes and head category.
    pub fn resolve_categories(&self) -> Vec<CardCategoryFilter> {
        let mut sub_cats = Vec::new();
        for item in &self.items {
            if let NPItem::SubType(st) = *item {
                if let Some(cat) = resolve_category_filter(Some(st), self.head_cat) {
                    if !sub_cats.contains(&cat) {
                        sub_cats.push(cat);
                    }
                }
            }
        }
        if sub_cats.is_empty() {
            if let Some(cat) = resolve_category_filter(None, self.head_cat) {
                sub_cats.push(cat);
            }
        }
        sub_cats
    }

    fn build_unquoted_query_from_slice(
        &self,
        slice: &[NPItem<'a>],
        include_post_stats: bool,
        index: &CardIndex,
    ) -> Option<(String, CardQuery)> {
        let mut filters = Vec::new();
        let mut exclusions: Vec<CardQuery> = Vec::new();
        let mut label_parts = Vec::new();
        let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
        let mut has_tuner = false;
        let mut has_non_tuner = self.head_cat == HeadCategory::NonTuner;
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut attr_bits = 0u32;
        let mut attr_names = Vec::new();
        let mut non_attr_bits = 0u32;
        let mut non_attr_names = Vec::new();
        let mut race_bits = 0u64;
        let mut race_names = Vec::new();
        let mut non_race_bits = 0u64;
        let mut non_race_names = Vec::new();

        for item in slice {
            match item {
                NPItem::Level(levels) => {
                    for &(kind, op, val) in levels {
                        if !level_constraints.contains(&(kind, op, val)) {
                            level_constraints.push((kind, op, val));
                        }
                    }
                }
                NPItem::Tuner => {
                    has_tuner = true;
                }
                NPItem::NonTuner => {
                    has_non_tuner = true;
                }
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::Attr(attr) if (attr_bits & attr.bits()) == 0 => {
                    attr_bits |= attr.bits();
                    attr_names.push(attr.display_name());
                }
                NPItem::NonAttr(attr) if (non_attr_bits & attr.bits()) == 0 => {
                    non_attr_bits |= attr.bits();
                    non_attr_names.push(format!("non-{}", attr.display_name()));
                }
                NPItem::Race(race) if (race_bits & race.bits()) == 0 => {
                    race_bits |= race.bits();
                    race_names.push(race.display_name());
                }
                NPItem::NonRace(race) if (non_race_bits & race.bits()) == 0 => {
                    non_race_bits |= race.bits();
                    non_race_names.push(format!("non-{}", race.display_name()));
                }
                _ => {}
            }
        }

        match level_constraints.as_slice() {
            &[(kind, op, val)] => {
                filters.push(CardQuery::LevelRankLink {
                    kind,
                    op,
                    value: val,
                });
                let prefix = kind.prefix_str();
                let suffix = match op {
                    CmpOp::Le => " or lower",
                    CmpOp::Ge => " or higher",
                    CmpOp::Eq => "",
                };
                label_parts.push(format!("{prefix}{val}{suffix}"));
            }
            many if !many.is_empty() => {
                let kind = many[0].0;
                let prefix = kind.prefix_str();
                let nums: Vec<String> = many.iter().map(|(_, _, v)| v.to_string()).collect();
                label_parts.push(format!("{prefix}{}", nums.join("/")));
                filters.push(CardQuery::Or(
                    many.iter()
                        .map(|&(kind, op, value)| CardQuery::LevelRankLink { kind, op, value })
                        .collect(),
                ));
            }
            _ => {}
        }

        if has_tuner && self.head_cat != HeadCategory::Tuner {
            filters.push(CardQuery::Category(CardCategoryFilter::Tuner));
            label_parts.push("Tuner".to_string());
        }
        if has_non_tuner {
            exclusions.push(CardQuery::Category(CardCategoryFilter::Tuner));
            if self.head_cat != HeadCategory::NonTuner {
                label_parts.push("non-Tuner".to_string());
            }
        }
        for st in &non_subtypes {
            if let Some(ex_cat) = sub_type_to_excluded_category(*st, self.head_cat) {
                if !exclusions.contains(&CardQuery::Category(ex_cat)) {
                    exclusions.push(CardQuery::Category(ex_cat));
                }
            }
            label_parts.push(format!("non-{}", st.display_name()));
        }
        if non_attr_bits != 0 {
            exclusions.push(CardQuery::Attribute(non_attr_bits));
            label_parts.push(non_attr_names.join("/"));
        }
        if attr_bits != 0 {
            filters.push(CardQuery::Attribute(attr_bits));
            label_parts.push(attr_names.join("/"));
        }
        if non_race_bits != 0 {
            exclusions.push(CardQuery::Race(non_race_bits));
            label_parts.push(non_race_names.join("/"));
        }
        if race_bits != 0 {
            filters.push(CardQuery::Race(race_bits));
            label_parts.push(race_names.join("/"));
        }
        if include_post_stats && !self.post_stats.is_empty() {
            let mut stat_queries = Vec::with_capacity(self.post_stats.len());
            let mut stat_labels = Vec::with_capacity(self.post_stats.len());
            for &(kind, op, value) in &self.post_stats {
                stat_queries.push(CardQuery::Stat { kind, op, value });
                let stat_name = match kind {
                    StatKind::Atk => "ATK",
                    StatKind::Def => "DEF",
                };
                let op_str = match op {
                    CmpOp::Le => " or less ",
                    CmpOp::Ge => " or more ",
                    CmpOp::Eq => " ",
                };
                stat_labels.push(format!("{value}{op_str}{stat_name}"));
            }
            if stat_queries.len() > 1 && self.post_stats_is_or {
                filters.push(CardQuery::Or(stat_queries));
                label_parts.push(stat_labels.join(" or "));
            } else {
                filters.extend(stat_queries);
                label_parts.extend(stat_labels);
            }
        }

        let cats = self.resolve_categories();
        let has_ability_cat = cats.iter().any(|c| {
            matches!(
                c,
                CardCategoryFilter::GeminiMonster
                    | CardCategoryFilter::SpiritMonster
                    | CardCategoryFilter::UnionMonster
                    | CardCategoryFilter::FlipMonster
                    | CardCategoryFilter::ToonMonster
            )
        });
        if filters.is_empty() && exclusions.is_empty() && !has_ability_cat {
            return None;
        }

        match cats.as_slice() {
            [single] => {
                if !filters.contains(&CardQuery::Category(*single)) {
                    filters.push(CardQuery::Category(*single));
                }
                let head_label = match single {
                    CardCategoryFilter::Tuner => "Tuner",
                    CardCategoryFilter::FusionMonster => "Fusion Monster",
                    CardCategoryFilter::SynchroMonster => "Synchro Monster",
                    CardCategoryFilter::XyzMonster => "Xyz Monster",
                    CardCategoryFilter::LinkMonster => "Link Monster",
                    CardCategoryFilter::PendulumMonster => "Pendulum Monster",
                    CardCategoryFilter::RitualMonster => "Ritual Monster",
                    CardCategoryFilter::NormalMonster => "Normal Monster",
                    CardCategoryFilter::EffectMonster => "Effect Monster",
                    CardCategoryFilter::GeminiMonster => "Gemini Monster",
                    CardCategoryFilter::SpiritMonster => "Spirit Monster",
                    CardCategoryFilter::UnionMonster => "Union Monster",
                    CardCategoryFilter::FlipMonster => "Flip Monster",
                    CardCategoryFilter::ToonMonster => "Toon Monster",
                    CardCategoryFilter::NormalSpell => "Normal Spell",
                    CardCategoryFilter::QuickPlaySpell => "Quick-Play Spell",
                    CardCategoryFilter::ContinuousSpell => "Continuous Spell",
                    CardCategoryFilter::EquipSpell => "Equip Spell",
                    CardCategoryFilter::FieldSpell => "Field Spell",
                    CardCategoryFilter::RitualSpell => "Ritual Spell",
                    CardCategoryFilter::NormalTrap => "Normal Trap",
                    CardCategoryFilter::ContinuousTrap => "Continuous Trap",
                    CardCategoryFilter::CounterTrap => "Counter Trap",
                    _ => self.head_cat.canonical_singular(),
                };
                label_parts.push(head_label.to_string());
            }
            many if !many.is_empty() => {
                filters.push(CardQuery::Or(
                    many.iter().copied().map(CardQuery::Category).collect(),
                ));
                label_parts.push(self.head_cat.canonical_singular().to_string());
            }
            _ => {}
        }

        if filters.is_empty() {
            return None;
        }

        let mut final_query = match filters.len() {
            1 => filters.pop().unwrap(),
            _ => CardQuery::And(filters),
        };
        for ex in exclusions {
            final_query = wrap_with_exclusion(final_query, ex);
        }
        for &ex_name in &self.except_names {
            if let Some(ex_id) = index.lookup_card_id_by_name(ex_name) {
                final_query = wrap_with_exclusion(final_query, CardQuery::NamedCard(ex_id));
            }
        }
        Some((label_parts.join(" "), final_query))
    }

    /// Builds a `(label, CardQuery)` for an unquoted `ParsedRequirementNP`.
    pub fn build_unquoted_query(&self, index: &CardIndex) -> Option<(String, CardQuery)> {
        self.build_unquoted_query_from_slice(&self.items, true, index)
    }

    /// Extracts any unquoted modifier groups that are separated from quoted archetypes by a disjunctive
    /// connector (`or`, `and/or`, `/`), such as `or EARTH Fairy` in `1 "Gravekeeper's" or EARTH Fairy monster`,
    /// `and/or Spellcaster` in `2 "Generaider" and/or Spellcaster monsters`, or `or Level 10` in
    /// `1 "Elemental HERO", "Neo-Spacian", or Level 10 monster`.
    pub fn build_disjunct_unquoted_queries(&self, index: &CardIndex) -> Vec<(String, CardQuery)> {
        let mut out = Vec::new();
        let Some(first_quote_idx) = self
            .items
            .iter()
            .position(|item| matches!(item, NPItem::Quoted(..)))
        else {
            return out;
        };
        let last_quote_idx = self
            .items
            .iter()
            .rposition(|item| matches!(item, NPItem::Quoted(..)))
            .unwrap_or(first_quote_idx);

        // Pre-quote modifiers separated from the first quote by a trailing `Connector`
        let pre_slice = &self.items[..first_quote_idx];
        if matches!(pre_slice.last(), Some(NPItem::Connector)) {
            let seg = &pre_slice[..pre_slice.len() - 1];
            let has_constraint = seg.iter().any(|item| {
                matches!(
                    item,
                    NPItem::Level(..)
                        | NPItem::Attr(_)
                        | NPItem::NonAttr(_)
                        | NPItem::Race(_)
                        | NPItem::NonRace(_)
                )
            });
            if has_constraint {
                if let Some(q) = self.build_unquoted_query_from_slice(seg, false, index) {
                    out.push(q);
                }
            }
        }

        // Post-quote modifiers separated from the last quote by a leading `Connector`
        let tail_slice = &self.items[last_quote_idx + 1..];
        if matches!(tail_slice.first(), Some(NPItem::Connector)) {
            for seg in tail_slice[1..].split(|item| matches!(item, NPItem::Connector)) {
                let has_constraint = seg.iter().any(|item| {
                    matches!(
                        item,
                        NPItem::Level(..)
                            | NPItem::Attr(_)
                            | NPItem::NonAttr(_)
                            | NPItem::Race(_)
                            | NPItem::NonRace(_)
                    )
                });
                if has_constraint {
                    if let Some(q) = self.build_unquoted_query_from_slice(seg, false, index) {
                        out.push(q);
                    }
                }
            }
        }

        out
    }

    /// Builds a compound `CardQuery` for a quoted archetype `arch_name` inside this NP.
    /// Modifiers that precede all quotes without an intervening connector or directly follow `arch_name`
    /// without an intervening connector are conjoined (`CardQuery::And`), whereas modifier groups
    /// separated from the quote by `or`/`and/or` are emitted as disjuncts (`CardQuery::Or`).
    pub fn build_compound_archetype_query(
        &self,
        arch_name: &str,
        setcode: Option<u16>,
        category_suffix: &str,
        index: &CardIndex,
    ) -> CardQuery {
        let mut conjuncts = Vec::new();
        let mut exclusions: Vec<CardQuery> = Vec::new();
        let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
        let mut has_tuner = false;
        let mut has_non_tuner = self.head_cat == HeadCategory::NonTuner
            || tokenize_psct(category_suffix)
                .iter()
                .any(|t| t.tok == Token::HeadCategory(HeadCategory::NonTuner));
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut attr_bits = 0u32;
        let mut non_attr_bits = 0u32;
        let mut race_bits = 0u64;
        let mut non_race_bits = 0u64;

        let first_quote_idx = self
            .items
            .iter()
            .position(|item| matches!(item, NPItem::Quoted(..)))
            .unwrap_or(0);
        let last_quote_idx = self
            .items
            .iter()
            .rposition(|item| matches!(item, NPItem::Quoted(..)))
            .unwrap_or(0);
        let target_quote_idx = self
            .items
            .iter()
            .position(|item| {
                matches!(item, NPItem::Quoted(name, _) if name.eq_ignore_ascii_case(arch_name))
            })
            .unwrap_or(first_quote_idx);
        let quoted_count = self
            .items
            .iter()
            .filter(|item| matches!(item, NPItem::Quoted(..)))
            .count();

        // 1. Shared pre-quote modifiers (only when NOT separated from the first quote by `Connector`)
        let pre_slice = &self.items[..first_quote_idx];
        let conjunctive_pre = match matches!(pre_slice.last(), Some(NPItem::Connector)) {
            true => &[][..],
            false => pre_slice,
        };

        // 1b. Local pre-quote modifiers immediately preceding `target_quote_idx` after any `Connector`/`Quoted`
        //     (e.g., `Level 4 or higher Machine-Type "Morphtronic"` in `"Power Tool Dragon" or Level 4 or higher Machine-Type "Morphtronic" monster`)
        let local_pre_start = self.items[..target_quote_idx]
            .iter()
            .rposition(|item| matches!(item, NPItem::Connector | NPItem::Quoted(..)))
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let local_pre = &self.items[local_pre_start..target_quote_idx];

        // 2. Direct post-quote modifiers (only when NOT separated from the last quote by `Connector`)
        let tail_slice = &self.items[last_quote_idx + 1..];
        let conjunctive_post = match matches!(tail_slice.first(), Some(NPItem::Connector)) {
            true => &[][..],
            false => tail_slice,
        };

        for item in conjunctive_pre
            .iter()
            .chain(local_pre.iter())
            .chain(conjunctive_post.iter())
        {
            match item {
                NPItem::Level(levels) => {
                    for &(kind, op, val) in levels {
                        if !level_constraints.contains(&(kind, op, val)) {
                            level_constraints.push((kind, op, val));
                        }
                    }
                }
                NPItem::Tuner => has_tuner = true,
                NPItem::NonTuner => has_non_tuner = true,
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::Attr(attr) => attr_bits |= attr.bits(),
                NPItem::NonAttr(attr) => non_attr_bits |= attr.bits(),
                NPItem::Race(race) => race_bits |= race.bits(),
                NPItem::NonRace(race) => non_race_bits |= race.bits(),
                _ => {}
            }
        }

        match level_constraints.as_slice() {
            &[(kind, op, val)] => {
                conjuncts.push(CardQuery::LevelRankLink {
                    kind,
                    op,
                    value: val,
                });
            }
            many if !many.is_empty() => {
                conjuncts.push(CardQuery::Or(
                    many.iter()
                        .map(|&(kind, op, value)| CardQuery::LevelRankLink { kind, op, value })
                        .collect(),
                ));
            }
            _ => {}
        }

        conjuncts.push(CardQuery::Archetype {
            name: arch_name.to_string(),
            setcode,
        });

        if has_tuner && self.head_cat != HeadCategory::Tuner {
            conjuncts.push(CardQuery::Category(CardCategoryFilter::Tuner));
        }
        if has_non_tuner {
            exclusions.push(CardQuery::Category(CardCategoryFilter::Tuner));
        }
        for st in &non_subtypes {
            if let Some(ex_cat) = sub_type_to_excluded_category(*st, self.head_cat) {
                if !exclusions.contains(&CardQuery::Category(ex_cat)) {
                    exclusions.push(CardQuery::Category(ex_cat));
                }
            }
        }
        if non_attr_bits != 0 {
            exclusions.push(CardQuery::Attribute(non_attr_bits));
        }
        if attr_bits != 0 {
            conjuncts.push(CardQuery::Attribute(attr_bits));
        }
        if non_race_bits != 0 {
            exclusions.push(CardQuery::Race(non_race_bits));
        }
        if race_bits != 0 {
            conjuncts.push(CardQuery::Race(race_bits));
        }
        if !self.post_stats.is_empty() {
            let stat_queries: Vec<CardQuery> = self
                .post_stats
                .iter()
                .map(|&(kind, op, value)| CardQuery::Stat { kind, op, value })
                .collect();
            if stat_queries.len() > 1 && self.post_stats_is_or {
                conjuncts.push(CardQuery::Or(stat_queries));
            } else {
                conjuncts.extend(stat_queries);
            }
        }

        let cats = self.resolve_categories();
        match cats.as_slice() {
            [single] => {
                if !conjuncts.contains(&CardQuery::Category(*single)) {
                    conjuncts.push(CardQuery::Category(*single));
                }
            }
            many if !many.is_empty() => {
                conjuncts.push(CardQuery::Or(
                    many.iter().copied().map(CardQuery::Category).collect(),
                ));
            }
            _ => {
                if let Some(cat) = category_filter_from_suffix(category_suffix) {
                    if !conjuncts.contains(&CardQuery::Category(cat)) {
                        conjuncts.push(CardQuery::Category(cat));
                    }
                }
            }
        }

        let mut arch_query = match conjuncts.len() {
            1 => conjuncts.pop().unwrap(),
            _ => CardQuery::And(conjuncts),
        };
        for ex in exclusions {
            arch_query = wrap_with_exclusion(arch_query, ex);
        }
        for &ex_name in &self.except_names {
            if let Some(ex_id) = index.lookup_card_id_by_name(ex_name) {
                arch_query = wrap_with_exclusion(arch_query, CardQuery::NamedCard(ex_id));
            }
        }

        // If this NP has a single quoted archetype disjoined with unquoted modifier groups
        // (e.g., `1 "Gravekeeper's" or EARTH Fairy monster`, `2 "Generaider" and/or Spellcaster monsters`),
        // emit a `CardQuery::Or` over the archetype branch and the unquoted disjunct branch(es).
        if quoted_count == 1 {
            let disjuncts = self.build_disjunct_unquoted_queries(index);
            if !disjuncts.is_empty() {
                let mut branches = Vec::with_capacity(1 + disjuncts.len());
                branches.push(arch_query);
                branches.extend(disjuncts.into_iter().map(|(_, q)| q));
                return CardQuery::Or(branches);
            }
        }

        arch_query
    }

    /// Formats a human-readable label for a quoted archetype `arch_name` inside this NP,
    /// including any active conjunctive `Level/Rank/Link`, `Attribute`, `Race`, `non-...`, and `PostStat` modifiers
    /// (e.g., `Level 4 or higher Machine "Morphtronic" monster`, `non-Link "Tenyi" monster`,
    /// `non-WIND "Sky Striker Ace" monster`, `non-Warrior "Vanquish Soul" monster`, `non-Tuner "X-Saber" monsters`).
    pub fn format_compound_archetype_label(
        &self,
        arch_name: &str,
        category_suffix: &str,
    ) -> String {
        let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
        let mut has_tuner = false;
        let mut has_non_tuner = false;
        let mut pre_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut attr_bits = 0u32;
        let mut attr_names = Vec::new();
        let mut non_attr_bits = 0u32;
        let mut non_attr_names = Vec::new();
        let mut race_bits = 0u64;
        let mut race_names = Vec::new();
        let mut non_race_bits = 0u64;
        let mut non_race_names = Vec::new();

        let first_quote_idx = self
            .items
            .iter()
            .position(|item| matches!(item, NPItem::Quoted(..)))
            .unwrap_or(0);
        let last_quote_idx = self
            .items
            .iter()
            .rposition(|item| matches!(item, NPItem::Quoted(..)))
            .unwrap_or(0);
        let target_quote_idx = self
            .items
            .iter()
            .position(|item| {
                matches!(item, NPItem::Quoted(name, _) if name.eq_ignore_ascii_case(arch_name))
            })
            .unwrap_or(first_quote_idx);

        let pre_slice = &self.items[..first_quote_idx];
        let conjunctive_pre = match matches!(pre_slice.last(), Some(NPItem::Connector)) {
            true => &[][..],
            false => pre_slice,
        };

        let local_pre_start = self.items[..target_quote_idx]
            .iter()
            .rposition(|item| matches!(item, NPItem::Connector | NPItem::Quoted(..)))
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let local_pre = &self.items[local_pre_start..target_quote_idx];

        let tail_slice = &self.items[last_quote_idx + 1..];
        let conjunctive_post = match matches!(tail_slice.first(), Some(NPItem::Connector)) {
            true => &[][..],
            false => tail_slice,
        };

        for item in conjunctive_pre
            .iter()
            .chain(local_pre.iter())
            .chain(conjunctive_post.iter())
        {
            match item {
                NPItem::Level(levels) => {
                    for &(kind, op, val) in levels {
                        if !level_constraints.contains(&(kind, op, val)) {
                            level_constraints.push((kind, op, val));
                        }
                    }
                }
                NPItem::Tuner => has_tuner = true,
                NPItem::NonTuner => has_non_tuner = true,
                NPItem::SubType(st)
                    if matches!(
                        st,
                        SubTypeToken::Gemini
                            | SubTypeToken::Spirit
                            | SubTypeToken::Union
                            | SubTypeToken::Flip
                            | SubTypeToken::Toon
                    ) && !pre_subtypes.contains(st) =>
                {
                    pre_subtypes.push(*st);
                }
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::Attr(attr) if (attr_bits & attr.bits()) == 0 => {
                    attr_bits |= attr.bits();
                    attr_names.push(attr.display_name());
                }
                NPItem::NonAttr(attr) if (non_attr_bits & attr.bits()) == 0 => {
                    non_attr_bits |= attr.bits();
                    non_attr_names.push(format!("non-{}", attr.display_name()));
                }
                NPItem::Race(race) if (race_bits & race.bits()) == 0 => {
                    race_bits |= race.bits();
                    race_names.push(race.display_name());
                }
                NPItem::NonRace(race) if (non_race_bits & race.bits()) == 0 => {
                    non_race_bits |= race.bits();
                    non_race_names.push(format!("non-{}", race.display_name()));
                }
                _ => {}
            }
        }

        let mut prefix_parts = Vec::new();
        match level_constraints.as_slice() {
            &[(kind, op, val)] => {
                let prefix = kind.prefix_str();
                let suffix = match op {
                    CmpOp::Le => " or lower",
                    CmpOp::Ge => " or higher",
                    CmpOp::Eq => "",
                };
                prefix_parts.push(format!("{prefix}{val}{suffix}"));
            }
            many if !many.is_empty() => {
                let kind = many[0].0;
                let prefix = kind.prefix_str();
                let nums: Vec<String> = many.iter().map(|(_, _, v)| v.to_string()).collect();
                prefix_parts.push(format!("{prefix}{}", nums.join("/")));
            }
            _ => {}
        }
        let lower_suffix = category_suffix.to_ascii_lowercase();
        if has_tuner && !lower_suffix.contains("tuner") {
            prefix_parts.push("Tuner".to_string());
        }
        if has_non_tuner && !lower_suffix.contains("non-tuner") {
            prefix_parts.push("non-Tuner".to_string());
        }
        for st in &pre_subtypes {
            if !lower_suffix.contains(&st.display_name().to_ascii_lowercase()) {
                prefix_parts.push(st.display_name().to_string());
            }
        }
        for st in &non_subtypes {
            prefix_parts.push(format!("non-{}", st.display_name()));
        }
        if !non_attr_names.is_empty() {
            prefix_parts.push(non_attr_names.join("/"));
        }
        if !attr_names.is_empty() {
            prefix_parts.push(attr_names.join("/"));
        }
        if !non_race_names.is_empty() {
            prefix_parts.push(non_race_names.join("/"));
        }
        if !race_names.is_empty() {
            prefix_parts.push(race_names.join("/"));
        }

        let base_arch_label = format_archetype_label(arch_name, category_suffix);
        let mut label = if prefix_parts.is_empty() {
            base_arch_label
        } else {
            format!("{} {}", prefix_parts.join(" "), base_arch_label)
        };

        if !self.post_stats.is_empty() {
            let mut stat_labels = Vec::with_capacity(self.post_stats.len());
            for &(kind, op, value) in &self.post_stats {
                let stat_name = match kind {
                    StatKind::Atk => "ATK",
                    StatKind::Def => "DEF",
                };
                let op_str = match op {
                    CmpOp::Le => " or less ",
                    CmpOp::Ge => " or more ",
                    CmpOp::Eq => " ",
                };
                stat_labels.push(format!("{value}{op_str}{stat_name}"));
            }
            let joiner = if self.post_stats_is_or {
                " or "
            } else {
                " and "
            };
            label.push_str(&format!(" with {}", stat_labels.join(joiner)));
        }

        label
    }
}

/// Returns `true` when the quoted archetype at `span` in `raw_text` is enclosed inside a
/// `ParsedRequirementNP` that adds conjunctive `Level/Rank/Link`, `Attribute`, `Race`, `PostStat`,
/// `Except`, or disjunctive `or` constraints to `arch_name`.
pub fn is_archetype_span_constrained_or_disjunctive(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    category_suffix: &str,
    index: &CardIndex,
) -> bool {
    let clause_start = raw_text[..span.start.min(raw_text.len())]
        .rfind([':', ';', '.', '\n'])
        .map(|i| i + 1)
        .unwrap_or(0);
    let clause_end = raw_text[span.end.min(raw_text.len())..]
        .find([':', ';', '.', '\n'])
        .map(|i| span.end + i)
        .unwrap_or(raw_text.len());
    let clause_slice = &raw_text[clause_start..clause_end];
    let rel_span = Span::new(
        span.start.saturating_sub(clause_start),
        span.end.saturating_sub(clause_start),
    );
    let tokens = tokenize_psct(clause_slice);
    let nps = scan_clause_nps(&tokens);
    let Some(np) = nps.iter().find(|np| {
        np.items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == rel_span))
    }) else {
        return false;
    };
    let quoted_count = np
        .items
        .iter()
        .filter(|item| matches!(item, NPItem::Quoted(..)))
        .count();
    let has_post_except = matches!(
        attach_except_clause(
            CardQuery::NamedCard(0),
            &clause_slice[rel_span.end.min(clause_slice.len())..],
            index
        ),
        CardQuery::Except(..)
    );
    np.format_compound_archetype_label(arch_name, category_suffix)
        != format_archetype_label(arch_name, category_suffix)
        || !np.except_names.is_empty()
        || has_post_except
        || (quoted_count == 1 && !np.build_disjunct_unquoted_queries(index).is_empty())
}

fn is_excluded_start_in_tokens(tokens: &[SpannedToken<'_>], pos: usize) -> bool {
    if tokens[pos].tok == Token::SubType(SubTypeToken::Field) {
        if tokens[pos].slice == "field" {
            return true;
        }
        if pos > 0
            && matches!(
                tokens[pos - 1].slice.to_ascii_lowercase().as_str(),
                "the" | "your" | "their" | "either" | "opponent's" | "on" | "from"
            )
        {
            return true;
        }
    }
    if pos == 0 {
        return false;
    }
    if matches!(tokens[pos - 1].tok, Token::MentionsMarker | Token::Except) {
        return true;
    }
    if pos >= 2
        && tokens[pos - 2].tok == Token::Except
        && (tokens[pos - 1].slice.eq_ignore_ascii_case("a")
            || tokens[pos - 1].slice.eq_ignore_ascii_case("an")
            || tokens[pos - 1].slice.eq_ignore_ascii_case("the")
            || matches!(tokens[pos - 1].tok, Token::Number(1)))
    {
        return true;
    }
    if tokens[pos].tok == Token::Quoted {
        let mut idx = pos;
        while idx > 0 {
            let tok = &tokens[idx - 1];
            if tok.tok == Token::Except {
                return true;
            }
            if tok.slice.eq_ignore_ascii_case("than")
                && idx >= 2
                && tokens[idx - 2].slice.eq_ignore_ascii_case("other")
            {
                return tokens.get(pos + 1).is_some_and(|next| {
                    matches!(next.tok, Token::HeadCategory(_) | Token::SubType(_))
                });
            }
            if matches!(tok.tok, Token::Number(1)) {
                if idx >= 2 && tokens[idx - 2].tok == Token::Except {
                    idx -= 1;
                    continue;
                }
                break;
            }
            if tok.slice.eq_ignore_ascii_case("a")
                || tok.slice.eq_ignore_ascii_case("an")
                || tok.slice.eq_ignore_ascii_case("the")
                || matches!(
                    tok.tok,
                    Token::Quoted | Token::Comma | Token::Or | Token::And | Token::AndOr
                )
            {
                idx -= 1;
            } else {
                break;
            }
        }
    }
    false
}

/// Scans `tokens` for all `ParsedRequirementNP` spans using `winnow`.
pub(crate) fn scan_clause_nps<'a>(tokens: &[SpannedToken<'a>]) -> Vec<ParsedRequirementNP<'a>> {
    let mut nps = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        // Do not start an NP at a quote or modifier that is preceded by `mentions` or `except`
        if is_excluded_start_in_tokens(tokens, i) {
            i += 1;
            continue;
        }
        let mut slice = &tokens[i..];
        if let Ok(np) = parse_card_requirement_np.parse_next(&mut slice) {
            let consumed = tokens.len() - i - slice.len();
            nps.push(np);
            i += consumed.max(1);
        } else {
            i += 1;
        }
    }
    nps
}

/// Attempts to parse a natural-language PSCT requirement clause or sub-clause into `CardQuery` ASTs
/// using the `logos` tokenizer and `winnow` parser combinators.
pub fn extract_queries_from_clause(
    clause_text: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery)> {
    extract_queries_from_clause_with_context(clause_text, "", index)
}

/// Attempts to parse a natural-language PSCT requirement clause or sub-clause into `CardQuery` ASTs,
/// using `sentence_prefix` (earlier clauses of the same sentence) as fallback context for anaphoric
/// card references (`that monster`, `it`, `that card`, etc.).
pub fn extract_queries_from_clause_with_context(
    clause_text: &str,
    sentence_prefix: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery)> {
    extract_queries_from_clause_with_anchor_info(clause_text, sentence_prefix, index)
        .into_iter()
        .map(|(l, q, _)| (l, q))
        .collect()
}

/// Extracts `(label, query, is_anchored_or_disjoined)` tuples from `clause_text`.
/// `is_anchored_or_disjoined` is `true` for `MentionsCard`, `Archetype`, and constrained unquoted
/// requirements that are disjoined (`or` / `and/or`) with an anchored requirement in the same NP or clause.
pub fn extract_queries_from_clause_with_anchor_info(
    clause_text: &str,
    sentence_prefix: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool)> {
    let mut results: Vec<(String, CardQuery, bool)> = Vec::new();
    let tokens = tokenize_psct(clause_text);
    let map = ProtectionMap::build(clause_text);

    // 1. Extract "that mentions \"X\"" / "that specifically lists [the card] \"X\"" requirements using `logos` + `winnow`
    let mut mention_results = Vec::new();
    extract_mentions_queries(
        &tokens,
        clause_text,
        sentence_prefix,
        index,
        &mut mention_results,
    );
    for (lbl, q) in mention_results {
        results.push((lbl, q, true));
    }

    // Scan all compositional `CardRequirementNP` phrases in the token stream
    let nps = scan_clause_nps(&tokens);

    // 2. Extract quoted archetype requirements, enriching them with any pre/post modifiers from their enclosing `CardRequirementNP`
    let mut folded_single_arch_nps = Vec::new();
    for q in map.quoted_regions() {
        let inner = q.inner.slice(clause_text).trim();
        if inner.is_empty() {
            continue;
        }
        let is_known_card = index.lookup_card_id_by_name(inner).is_some();
        let lower_inner = inner.to_ascii_lowercase();
        if is_token_entity_name(&lower_inner)
            || (!is_known_card && is_counter_entity_name(&lower_inner))
        {
            continue;
        }
        if crate::db::is_negative_or_excluded_card_reference(clause_text, q.outer)
            || crate::db::is_restriction_self_reference(clause_text, q.outer)
        {
            continue;
        }
        let before_quote = &clause_text[..q.outer.start];
        let after_quote = &clause_text[q.outer.end..];
        if let Some(category_suffix) = detect_archetype_context_with_card_check(
            inner,
            before_quote,
            after_quote,
            is_known_card,
        ) {
            let setcode = index.lookup_archetype_setcode(inner);
            let enclosing_np = nps.iter().find(|np| {
                np.items
                    .iter()
                    .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == q.outer))
            });
            let (label, final_query) = match enclosing_np {
                Some(np) => {
                    let quoted_count = np
                        .items
                        .iter()
                        .filter(|item| matches!(item, NPItem::Quoted(..)))
                        .count();
                    let mut final_q =
                        np.build_compound_archetype_query(inner, setcode, &category_suffix, index);
                    if np.except_names.is_empty() && !matches!(final_q, CardQuery::Or(..)) {
                        let prev_q = final_q.clone();
                        final_q = attach_except_clause(final_q, after_quote, index);
                        if final_q == prev_q && !sentence_prefix.is_empty() {
                            final_q = attach_except_clause(final_q, sentence_prefix, index);
                        }
                    }
                    let base_lbl = np.format_compound_archetype_label(inner, &category_suffix);
                    let lbl = if quoted_count == 1 {
                        folded_single_arch_nps.push(np.span);
                        let disjuncts = np.build_disjunct_unquoted_queries(index);
                        if !disjuncts.is_empty() {
                            let disj_labels: Vec<&str> =
                                disjuncts.iter().map(|(dl, _)| dl.as_str()).collect();
                            if base_lbl == format_archetype_label(inner, &category_suffix) {
                                format!("\"{}\" or {}", inner, disj_labels.join(" or "))
                            } else {
                                format!("{} or {}", base_lbl, disj_labels.join(" or "))
                            }
                        } else {
                            base_lbl
                        }
                    } else {
                        base_lbl
                    };
                    (lbl, final_q)
                }
                None => {
                    let base_query = build_archetype_query(inner, setcode, &category_suffix);
                    let mut final_q = attach_except_clause(base_query, after_quote, index);
                    if !matches!(final_q, CardQuery::Except(..)) && !sentence_prefix.is_empty() {
                        final_q = attach_except_clause(final_q, sentence_prefix, index);
                    }
                    let is_in_its_text = !is_known_card
                        && tokenize_psct(after_quote)
                            .first()
                            .is_some_and(|t| t.tok == Token::InItsText);
                    let lbl = if is_in_its_text {
                        if category_suffix.eq_ignore_ascii_case("card")
                            || category_suffix.eq_ignore_ascii_case("cards")
                        {
                            format!("Cards mentioning \"{inner}\"")
                        } else {
                            format!("{category_suffix} that mentions \"{inner}\"")
                        }
                    } else {
                        format_archetype_label(inner, &category_suffix)
                    };
                    (lbl, final_q)
                }
            };
            if !results.iter().any(|(l, _, _)| l == &label) {
                results.push((label, final_query, true));
            }
        }
    }

    // 3. Extract unquoted `CardRequirementNP` queries (Level/Rank/Link, Attribute, Race, ATK/DEF Stat, SubType, Except)
    //    and any unquoted disjunct branches inside mixed NPs (e.g., `1 "Elemental HERO", "Neo-Spacian", or Level 10 monster`
    //    or `"Red-Eyes Black Dragon" or 1 Dragon Effect Monster`)
    for np in &nps {
        if is_np_followed_by_mentions_clause(np, &tokens) {
            continue;
        }
        let has_quoted = np
            .items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(..)));
        if !has_quoted && np.has_constraining_filter() {
            if let Some((label, q)) = np.build_unquoted_query(index) {
                let is_disjoined_with_anchor = np.has_specific_disjunct_constraint()
                    && is_np_disjoined_with_anchor(np, &tokens);
                if !results.iter().any(|(l, _, _)| l == &label) {
                    results.push((label, q, is_disjoined_with_anchor));
                }
            }
        } else if has_quoted {
            let quoted_count = np
                .items
                .iter()
                .filter(|item| matches!(item, NPItem::Quoted(..)))
                .count();
            if quoted_count > 1 || !folded_single_arch_nps.contains(&np.span) {
                for (label, q) in np.build_disjunct_unquoted_queries(index) {
                    if !results.iter().any(|(l, _, _)| l == &label) {
                        results.push((label, q, true));
                    }
                }
            }
        }
    }

    results
}

fn is_np_followed_by_mentions_clause(
    np: &ParsedRequirementNP<'_>,
    tokens: &[SpannedToken<'_>],
) -> bool {
    let Some(after_idx) = tokens.iter().position(|t| t.span.start >= np.span.end) else {
        return false;
    };
    let tail = &tokens[after_idx..];
    for idx in 0..tail.len().min(10) {
        let tok = &tail[idx];
        if !tok.in_paren
            && matches!(
                tok.tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::HeadCategory(_)
                    | Token::Or
                    | Token::And
                    | Token::AndOr
            )
        {
            break;
        }
        if tok.tok == Token::That
            && tail[idx + 1..tail.len().min(idx + 4)]
                .iter()
                .any(|t| t.tok == Token::MentionsMarker && !t.slice.eq_ignore_ascii_case("named"))
        {
            return true;
        }
        if tok.tok == Token::With
            && tail.get(idx + 1).is_some_and(|t| t.tok == Token::Quoted)
            && tail.get(idx + 2).is_some_and(|t| t.tok == Token::InItsText)
        {
            return true;
        }
    }
    false
}

fn is_np_disjoined_with_anchor(np: &ParsedRequirementNP<'_>, tokens: &[SpannedToken<'_>]) -> bool {
    let Some(np_idx) = tokens.iter().position(|t| t.span.start >= np.span.start) else {
        return false;
    };
    let has_leading_or_in_np = matches!(np.items.first(), Some(NPItem::Connector))
        && tokens[np_idx..tokens.len().min(np_idx + 4)]
            .iter()
            .any(|t| matches!(t.tok, Token::Or | Token::AndOr));

    let search_before_idx = if has_leading_or_in_np {
        np_idx
    } else {
        let mut cur = np_idx;
        while cur > 0 {
            let prev = &tokens[cur - 1];
            if prev.slice.eq_ignore_ascii_case("a")
                || prev.slice.eq_ignore_ascii_case("an")
                || prev.slice.eq_ignore_ascii_case("the")
                || prev.slice.eq_ignore_ascii_case("is")
                || prev.slice.eq_ignore_ascii_case("are")
                || matches!(prev.tok, Token::Number(1))
            {
                cur -= 1;
            } else {
                break;
            }
        }
        if cur == 0 || !matches!(tokens[cur - 1].tok, Token::Or | Token::AndOr) {
            return false;
        }
        cur - 1
    };

    for prev in tokens[..search_before_idx].iter().rev() {
        if !prev.in_paren
            && matches!(
                prev.tok,
                Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
            )
        {
            break;
        }
        if prev.tok == Token::Word
            && (prev.slice.eq_ignore_ascii_case("if")
                || prev.slice.eq_ignore_ascii_case("when")
                || prev.slice.eq_ignore_ascii_case("while")
                || prev.slice.eq_ignore_ascii_case("unless"))
        {
            break;
        }
        if matches!(prev.tok, Token::Quoted | Token::MentionsMarker) {
            return true;
        }
    }
    false
}

/// Parses an Extra Deck `MaterialLine` (`"Dark Magician" + 1 Dragon monster`, `2 Level 4 monsters`,
/// `2+ Effect Monsters`, etc.) into a composable `CardQuery` across `+`-separated material slots.
pub fn extract_material_line_query(line_text: &str, index: &CardIndex) -> Option<CardQuery> {
    let tokens = tokenize_psct(line_text);
    if tokens.is_empty() {
        return None;
    }

    let mut operand_queries = Vec::new();
    for part in tokens.split(|t| !t.in_paren && t.tok == Token::Plus) {
        if part.is_empty() {
            continue;
        }
        let part_nps = scan_clause_nps(part);
        let mut part_disjuncts = Vec::new();
        let mut consumed_quotes = Vec::new();

        for np in &part_nps {
            let quoted_archs: Vec<&str> = np
                .items
                .iter()
                .filter_map(|item| match *item {
                    NPItem::Quoted(name, sp) => {
                        consumed_quotes.push(sp);
                        Some(name)
                    }
                    _ => None,
                })
                .collect();

            if !quoted_archs.is_empty() {
                for arch in quoted_archs {
                    let setcode = index.lookup_archetype_setcode(arch);
                    let q = np.build_compound_archetype_query(
                        arch,
                        setcode,
                        np.head_cat.canonical_singular(),
                        index,
                    );
                    part_disjuncts.push(q);
                }
            } else if np.has_constraining_filter() {
                if let Some((_, q)) = np.build_unquoted_query(index) {
                    part_disjuncts.push(q);
                }
            } else {
                let cats = np.resolve_categories();
                if let [single] = cats.as_slice() {
                    part_disjuncts.push(CardQuery::Category(*single));
                }
            }
        }

        // Also check for standalone quoted card names in the material slot (e.g., `"Dark Magician"` in `"Dark Magician" + 1 Dragon monster`)
        for tok in part {
            if tok.tok == Token::Quoted && !consumed_quotes.contains(&tok.span) {
                let name = tok.unquoted_inner().trim();
                if let Some(id) = index.lookup_card_id_by_name(name) {
                    part_disjuncts.push(CardQuery::NamedCard(id));
                }
            }
        }

        match part_disjuncts.len() {
            0 => {}
            1 => operand_queries.push(part_disjuncts.pop().unwrap()),
            _ => operand_queries.push(CardQuery::Or(part_disjuncts)),
        }
    }

    match operand_queries.len() {
        0 => extract_queries_from_clause(line_text, index)
            .into_iter()
            .map(|(_, q)| q)
            .next(),
        1 => operand_queries.pop(),
        _ => Some(CardQuery::Or(operand_queries)),
    }
}

fn extract_mentions_queries(
    tokens: &[SpannedToken<'_>],
    clause_text: &str,
    sentence_prefix: &str,
    index: &CardIndex,
    results: &mut Vec<(String, CardQuery)>,
) {
    let prefix_tokens = if sentence_prefix.is_empty() {
        Vec::new()
    } else {
        tokenize_psct(sentence_prefix)
    };

    for (idx, tok) in tokens.iter().enumerate() {
        // Support `<Category> with "<KnownCard>" in its text` (e.g. Shooting Majestic Star Dragon `40939228`)
        if tok.tok == Token::InItsText
            && idx >= 2
            && tokens[idx - 1].tok == Token::Quoted
            && tokens[idx - 2].tok == Token::With
        {
            let q_tok = &tokens[idx - 1];
            let mentioned_name = q_tok.unquoted_inner().trim();
            if let Some(target_id) = index.lookup_card_id_by_name(mentioned_name) {
                let (detected_cat, pre_conjuncts, pre_exclusions, mod_prefix) =
                    detect_head_modifiers_from_tokens(&tokens[..idx - 2], tok.in_paren);
                let after_quote = &clause_text[tok.span.end..];
                let clause_prefix_start = tokens[..idx - 2]
                    .iter()
                    .rev()
                    .find(|t| {
                        !t.in_paren
                            && matches!(
                                t.tok,
                                Token::Colon
                                    | Token::Semicolon
                                    | Token::Period
                                    | Token::Conjunction(_)
                            )
                    })
                    .map(|t| t.span.end)
                    .unwrap_or(0);
                let before_marker = &clause_text[clause_prefix_start..tokens[idx - 2].span.start];
                let mentioned_display = format!("\"{mentioned_name}\"");
                push_mentions_query_result(
                    &mentioned_display,
                    &[target_id],
                    detected_cat,
                    &pre_conjuncts,
                    &pre_exclusions,
                    &mod_prefix,
                    after_quote,
                    before_marker,
                    sentence_prefix,
                    index,
                    results,
                );
            }
            continue;
        }

        if tok.tok != Token::MentionsMarker || tok.slice.eq_ignore_ascii_case("named") {
            continue;
        }
        // Must be preceded by `that` or `with` (e.g. `that mentions "X"`, `that is a "Yubel" monster or mentions "Yubel"`, or `that specifically lists the card "X"`)
        let preceded_by_that = idx > 0
            && tokens[idx.saturating_sub(12)..idx]
                .iter()
                .any(|t| matches!(t.tok, Token::That | Token::With));
        if !preceded_by_that {
            continue;
        }

        let mut is_all_or_both = false;
        let mut quote_start = idx + 1;
        while let Some(t) = tokens.get(quote_start) {
            if t.slice.eq_ignore_ascii_case("both") || t.slice.eq_ignore_ascii_case("all") {
                is_all_or_both = true;
                quote_start += 1;
            } else if t.slice.eq_ignore_ascii_case("a")
                || t.slice.eq_ignore_ascii_case("an")
                || t.slice.eq_ignore_ascii_case("the")
                || t.slice.eq_ignore_ascii_case("of")
            {
                quote_start += 1;
            } else {
                break;
            }
        }

        let mut quoted_toks: Vec<&SpannedToken<'_>> = Vec::new();
        if let Some(first_tok) = tokens.get(quote_start) {
            if first_tok.tok == Token::Quoted {
                // Collect all conjoined quoted card names after `MentionsMarker`
                // (e.g. `lists the card "Dark Magician" or "Dark Magician Girl"`,
                //  `lists all of "Queen's Knight", "King's Knight", and "Jack's Knight"`,
                //  `lists a "Destiny HERO" monster's card name or "Destiny End Dragoon" in its text`)
                quoted_toks.push(first_tok);
                let mut cur = quote_start + 1;
                while cur < tokens.len() {
                    let prev_cur = cur;
                    while cur < tokens.len()
                        && (tokens[cur].slice.eq_ignore_ascii_case("monster's")
                            || tokens[cur].slice.eq_ignore_ascii_case("card's")
                            || tokens[cur].slice.eq_ignore_ascii_case("card")
                            || tokens[cur].slice.eq_ignore_ascii_case("name")
                            || tokens[cur].slice.eq_ignore_ascii_case("names"))
                    {
                        cur += 1;
                    }
                    if cur < tokens.len() && tokens[cur].tok == Token::Comma {
                        cur += 1;
                    }
                    if cur < tokens.len()
                        && matches!(tokens[cur].tok, Token::Or | Token::And | Token::AndOr)
                    {
                        cur += 1;
                    }
                    if cur == prev_cur {
                        break;
                    }
                    while cur < tokens.len()
                        && (tokens[cur].slice.eq_ignore_ascii_case("a")
                            || tokens[cur].slice.eq_ignore_ascii_case("an")
                            || tokens[cur].slice.eq_ignore_ascii_case("the"))
                    {
                        cur += 1;
                    }
                    if cur < tokens.len() && tokens[cur].tok == Token::Quoted {
                        quoted_toks.push(&tokens[cur]);
                        cur += 1;
                    } else {
                        break;
                    }
                }
            } else if let Some(anaphora_kind) =
                is_anaphoric_card_mention_tail(&tokens[quote_start..])
            {
                // Anaphoric card mention in the same clause or earlier clause of the same sentence
                // (e.g., `1 "Flame Swordsman" or 1 monster that mentions it`,
                //  `"Elemental HERO Neos" (or 1 Fusion Monster that mentions it)`,
                //  `If you control "Junk Warrior", "Assault Mode Activate", or a card that mentions either of those cards`,
                //  `that is "Junk Warrior" or "Stardust Dragon", or that mentions either of them`,
                //  `Target 1 "Dark Magician" or "Dark Magician Girl" ...; Fusion Summon 1 Fusion Monster ... that mentions that monster`)
                collect_anaphoric_quoted_cards(
                    &tokens[..idx],
                    clause_text,
                    anaphora_kind,
                    index,
                    &mut quoted_toks,
                );
                if quoted_toks.is_empty() && !prefix_tokens.is_empty() {
                    collect_anaphoric_quoted_cards(
                        &prefix_tokens,
                        sentence_prefix,
                        anaphora_kind,
                        index,
                        &mut quoted_toks,
                    );
                }
            }
        }

        if quoted_toks.is_empty() {
            continue;
        }

        let (detected_cat, pre_conjuncts, pre_exclusions, mod_prefix) =
            detect_head_modifiers_from_tokens(&tokens[..idx], tok.in_paren);
        let last_quote_end = quoted_toks
            .last()
            .map(|t| {
                if t.span.end <= clause_text.len() {
                    t.span.end
                } else {
                    tok.span.end
                }
            })
            .unwrap_or(tok.span.end)
            .max(tok.span.end);
        let after_quote = &clause_text[last_quote_end.min(clause_text.len())..];
        let clause_prefix_start = tokens[..idx]
            .iter()
            .rev()
            .find(|t| {
                !t.in_paren
                    && matches!(
                        t.tok,
                        Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                    )
            })
            .map(|t| t.span.end)
            .unwrap_or(0);
        let before_marker = &clause_text[clause_prefix_start..tok.span.start];

        let resolved_targets: Vec<(&str, u32)> = quoted_toks
            .iter()
            .filter_map(|q_tok| {
                let mentioned_name = q_tok.unquoted_inner().trim();
                index
                    .lookup_card_id_by_name(mentioned_name)
                    .map(|id| (mentioned_name, id))
            })
            .collect();

        if is_all_or_both && resolved_targets.len() > 1 {
            let all_ids: Vec<u32> = resolved_targets.iter().map(|(_, id)| *id).collect();
            let mentioned_display = match resolved_targets.as_slice() {
                [(a, _), (b, _)] => format!("\"{a}\" and \"{b}\""),
                many => {
                    let head: Vec<String> = many[..many.len() - 1]
                        .iter()
                        .map(|(n, _)| format!("\"{n}\""))
                        .collect();
                    let last = many[many.len() - 1].0;
                    format!("{}, and \"{}\"", head.join(", "), last)
                }
            };
            push_mentions_query_result(
                &mentioned_display,
                &all_ids,
                detected_cat,
                &pre_conjuncts,
                &pre_exclusions,
                &mod_prefix,
                after_quote,
                before_marker,
                sentence_prefix,
                index,
                results,
            );
        } else {
            for (mentioned_name, target_id) in resolved_targets {
                let mentioned_display = format!("\"{mentioned_name}\"");
                push_mentions_query_result(
                    &mentioned_display,
                    &[target_id],
                    detected_cat,
                    &pre_conjuncts,
                    &pre_exclusions,
                    &mod_prefix,
                    after_quote,
                    before_marker,
                    sentence_prefix,
                    index,
                    results,
                );
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnaphoricKind {
    Singular,
    PluralOrDisjunctive,
}

fn collect_anaphoric_quoted_cards<'a>(
    scan_tokens: &'a [SpannedToken<'a>],
    source_text: &str,
    anaphora_kind: AnaphoricKind,
    index: &CardIndex,
    out: &mut Vec<&'a SpannedToken<'a>>,
) {
    let mut candidates: Vec<(usize, &'a SpannedToken<'a>)> = Vec::new();
    for (q_idx, prev_tok) in scan_tokens.iter().enumerate() {
        if !prev_tok.in_paren && prev_tok.tok == Token::Quoted {
            if crate::db::is_restriction_self_reference(source_text, prev_tok.span)
                || crate::db::is_negative_or_excluded_card_reference(source_text, prev_tok.span)
            {
                continue;
            }
            let inner = prev_tok.unquoted_inner().trim();
            let before_q = &source_text[..prev_tok.span.start];
            let after_q = &source_text[prev_tok.span.end..];
            let is_known = index.lookup_card_id_by_name(inner).is_some();
            if is_known
                && detect_archetype_context_with_card_check(inner, before_q, after_q, true)
                    .is_none()
            {
                candidates.push((q_idx, prev_tok));
            }
        }
    }

    match anaphora_kind {
        AnaphoricKind::PluralOrDisjunctive => {
            for (_, tok) in candidates {
                out.push(tok);
            }
        }
        AnaphoricKind::Singular => {
            if candidates.is_empty() {
                return;
            }
            let mut start_k = candidates.len() - 1;
            while start_k > 0 {
                let prev_idx = candidates[start_k - 1].0;
                let curr_idx = candidates[start_k].0;
                let between = &scan_tokens[prev_idx + 1..curr_idx];
                let same_np = between.iter().all(|t| {
                    !t.in_paren
                        && (t.slice.eq_ignore_ascii_case("a")
                            || t.slice.eq_ignore_ascii_case("an")
                            || t.slice.eq_ignore_ascii_case("the")
                            || matches!(
                                t.tok,
                                Token::Comma
                                    | Token::Or
                                    | Token::And
                                    | Token::AndOr
                                    | Token::Slash
                                    | Token::Number(1)
                            ))
                });
                if same_np {
                    start_k -= 1;
                } else {
                    break;
                }
            }
            for (_, tok) in &candidates[start_k..] {
                out.push(*tok);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_mentions_query_result(
    mentioned_display: &str,
    target_ids: &[u32],
    detected_cat: Option<CardCategoryFilter>,
    pre_conjuncts: &[CardQuery],
    pre_exclusions: &[CardQuery],
    mod_prefix: &str,
    after_quote: &str,
    before_marker: &str,
    sentence_prefix: &str,
    index: &CardIndex,
    results: &mut Vec<(String, CardQuery)>,
) {
    let mut conjuncts = Vec::new();
    conjuncts.extend_from_slice(pre_conjuncts);
    if let Some(cat) = detected_cat {
        conjuncts.push(CardQuery::Category(cat));
    }
    for &tid in target_ids {
        conjuncts.push(CardQuery::MentionsCard(tid));
    }

    let mut base_query = match conjuncts.len() {
        1 => conjuncts.pop().unwrap(),
        _ => CardQuery::And(conjuncts),
    };
    for ex in pre_exclusions {
        base_query = wrap_with_exclusion(base_query, ex.clone());
    }

    let after_q_res = attach_except_clause(base_query.clone(), after_quote, index);
    let final_query = if after_q_res != base_query {
        after_q_res
    } else {
        let before_m_res = attach_except_clause(base_query.clone(), before_marker, index);
        if before_m_res != base_query {
            before_m_res
        } else if !sentence_prefix.is_empty() {
            attach_except_clause(base_query, sentence_prefix, index)
        } else {
            base_query
        }
    };
    let prefix = if mod_prefix.is_empty() {
        String::new()
    } else {
        format!("{mod_prefix} ")
    };
    let label = match detected_cat {
        Some(CardCategoryFilter::Monster) => {
            format!("{prefix}Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::NormalMonster) => {
            format!("{prefix}Normal Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::EffectMonster) => {
            format!("{prefix}Effect Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::PendulumMonster) => {
            format!("{prefix}Pendulum Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::Tuner) => {
            format!("{prefix}Tuner that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::Spell) => {
            format!("{prefix}Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::Trap) => {
            format!("{prefix}Trap that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::SpellOrTrap) => {
            format!("{prefix}Spell/Trap that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::FusionMonster) => {
            format!("{prefix}Fusion Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::SynchroMonster) => {
            format!("{prefix}Synchro Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::XyzMonster) => {
            format!("{prefix}Xyz Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::LinkMonster) => {
            format!("{prefix}Link Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::RitualMonster) => {
            format!("{prefix}Ritual Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::GeminiMonster) => {
            format!("{prefix}Gemini Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::SpiritMonster) => {
            format!("{prefix}Spirit Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::UnionMonster) => {
            format!("{prefix}Union Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::FlipMonster) => {
            format!("{prefix}Flip Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::ToonMonster) => {
            format!("{prefix}Toon Monster that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::NormalSpell) => {
            format!("{prefix}Normal Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::EquipSpell) => {
            format!("{prefix}Equip Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::FieldSpell) => {
            format!("{prefix}Field Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::ContinuousSpell) => {
            format!("{prefix}Continuous Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::QuickPlaySpell) => {
            format!("{prefix}Quick-Play Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::RitualSpell) => {
            format!("{prefix}Ritual Spell that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::NormalTrap) => {
            format!("{prefix}Normal Trap that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::ContinuousTrap) => {
            format!("{prefix}Continuous Trap that mentions {mentioned_display}")
        }
        Some(CardCategoryFilter::CounterTrap) => {
            format!("{prefix}Counter Trap that mentions {mentioned_display}")
        }
        _ => format!("Cards mentioning {mentioned_display}"),
    };
    if !results.iter().any(|(l, _)| l == &label) {
        results.push((label, final_query));
    }
}

fn is_anaphoric_card_mention_tail(tail: &[SpannedToken<'_>]) -> Option<AnaphoricKind> {
    match tail {
        [first, ..] if first.tok == Token::Word && first.slice.eq_ignore_ascii_case("it") => {
            Some(AnaphoricKind::Singular)
        }
        [first, second, ..]
            if first.tok == Token::That
                && ((second.tok == Token::HeadCategory(HeadCategory::Card)
                    && second.slice.eq_ignore_ascii_case("card"))
                    || (second.tok == Token::HeadCategory(HeadCategory::Monster)
                        && second.slice.eq_ignore_ascii_case("monster"))) =>
        {
            Some(AnaphoricKind::Singular)
        }
        [first, second, third, fourth, ..]
            if (first.slice.eq_ignore_ascii_case("any")
                || first.slice.eq_ignore_ascii_case("either"))
                && second.slice.eq_ignore_ascii_case("of")
                && third.slice.eq_ignore_ascii_case("those")
                && fourth.tok == Token::HeadCategory(HeadCategory::Card) =>
        {
            Some(AnaphoricKind::PluralOrDisjunctive)
        }
        [first, second, third, ..]
            if (first.slice.eq_ignore_ascii_case("any")
                || first.slice.eq_ignore_ascii_case("either"))
                && second.slice.eq_ignore_ascii_case("of")
                && third.slice.eq_ignore_ascii_case("them") =>
        {
            Some(AnaphoricKind::PluralOrDisjunctive)
        }
        _ => None,
    }
}

fn detect_head_modifiers_from_tokens(
    prefix_tokens: &[SpannedToken<'_>],
    allow_in_paren: bool,
) -> (
    Option<CardCategoryFilter>,
    Vec<CardQuery>,
    Vec<CardQuery>,
    String,
) {
    let window_start = prefix_tokens.len().saturating_sub(28);
    let window = &prefix_tokens[window_start..];
    let mut head_w_idx = None;
    let mut head_cat = None;
    for (idx, t) in window.iter().enumerate().rev() {
        if !allow_in_paren && t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            break;
        }
        if let Token::HeadCategory(hc) = t.tok {
            head_w_idx = Some(idx);
            head_cat = Some(hc);
            break;
        }
    }

    let (Some(h_idx), Some(hc)) = (head_w_idx, head_cat) else {
        return (None, Vec::new(), Vec::new(), String::new());
    };

    let mut mod_start = h_idx;
    while mod_start > 0 {
        let prev = &window[mod_start - 1];
        if !allow_in_paren && prev.in_paren {
            break;
        }
        if matches!(
            prev.tok,
            Token::SubType(_)
                | Token::NonSubType(_)
                | Token::Race(_)
                | Token::NonRace(_)
                | Token::Attribute(_)
                | Token::NonAttribute(_)
                | Token::LevelRankLinkKw(_)
                | Token::LinkRating(_)
                | Token::CmpOp(_)
                | Token::Number(_)
                | Token::CountPlus(_)
                | Token::UpToKw
                | Token::Slash
        ) || (matches!(
            prev.tok,
            Token::HeadCategory(HeadCategory::Tuner | HeadCategory::NonTuner)
        ) && !prev.slice.to_ascii_lowercase().contains("monster"))
            || is_non_structural_adj(prev)
        {
            mod_start -= 1;
        } else {
            break;
        }
    }

    let mod_slice = &window[mod_start..h_idx];
    let mut sub_type = None;
    let mut non_sub_types: Vec<SubTypeToken> = Vec::new();
    let mut has_tuner = false;
    let mut has_non_tuner = hc == HeadCategory::NonTuner;
    let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
    let mut attr_bits = 0u32;
    let mut attr_names = Vec::new();
    let mut non_attr_bits = 0u32;
    let mut non_attr_names = Vec::new();
    let mut race_bits = 0u64;
    let mut race_names = Vec::new();
    let mut non_race_bits = 0u64;
    let mut non_race_names = Vec::new();

    let mut m_idx = 0;
    while m_idx < mod_slice.len() {
        if matches!(
            mod_slice[m_idx].tok,
            Token::LinkRating(_) | Token::LevelRankLinkKw(_)
        ) {
            let mut lvl_slice = &mod_slice[m_idx..];
            if let Ok(lvls) = parse_level_mod.parse_next(&mut lvl_slice) {
                let consumed = mod_slice[m_idx..].len() - lvl_slice.len();
                level_constraints.extend(lvls);
                m_idx += consumed.max(1);
                continue;
            }
        }
        match mod_slice[m_idx].tok {
            Token::HeadCategory(HeadCategory::Tuner) => {
                has_tuner = true;
            }
            Token::HeadCategory(HeadCategory::NonTuner) => {
                has_non_tuner = true;
            }
            Token::Attribute(attr) if (attr_bits & attr.bits()) == 0 => {
                attr_bits |= attr.bits();
                attr_names.push(attr.display_name());
            }
            Token::NonAttribute(attr) if (non_attr_bits & attr.bits()) == 0 => {
                non_attr_bits |= attr.bits();
                non_attr_names.push(format!("non-{}", attr.display_name()));
            }
            Token::Race(race) if (race_bits & race.bits()) == 0 => {
                race_bits |= race.bits();
                race_names.push(race.display_name());
            }
            Token::NonRace(race) if (non_race_bits & race.bits()) == 0 => {
                non_race_bits |= race.bits();
                non_race_names.push(format!("non-{}", race.display_name()));
            }
            Token::SubType(st) => {
                sub_type = Some(st);
            }
            Token::NonSubType(st) if !non_sub_types.contains(&st) => {
                non_sub_types.push(st);
            }
            _ => {}
        }
        m_idx += 1;
    }

    let mut pre_conjuncts = Vec::new();
    let mut pre_exclusions = Vec::new();
    let mut mod_parts = Vec::new();
    if let &[(kind, op, val)] = level_constraints.as_slice() {
        pre_conjuncts.push(CardQuery::LevelRankLink {
            kind,
            op,
            value: val,
        });
        let prefix = kind.prefix_str();
        let suffix = match op {
            CmpOp::Le => " or lower",
            CmpOp::Ge => " or higher",
            CmpOp::Eq => "",
        };
        mod_parts.push(format!("{prefix}{val}{suffix}"));
    }
    if has_tuner && hc != HeadCategory::Tuner {
        pre_conjuncts.push(CardQuery::Category(CardCategoryFilter::Tuner));
        mod_parts.push("Tuner".to_string());
    }
    if has_non_tuner {
        pre_exclusions.push(CardQuery::Category(CardCategoryFilter::Tuner));
        mod_parts.push("non-Tuner".to_string());
    }
    for st in &non_sub_types {
        if let Some(ex_cat) = sub_type_to_excluded_category(*st, hc) {
            if !pre_exclusions.contains(&CardQuery::Category(ex_cat)) {
                pre_exclusions.push(CardQuery::Category(ex_cat));
            }
        }
        mod_parts.push(format!("non-{}", st.display_name()));
    }
    if non_attr_bits != 0 {
        pre_exclusions.push(CardQuery::Attribute(non_attr_bits));
        mod_parts.push(non_attr_names.join("/"));
    }
    if attr_bits != 0 {
        pre_conjuncts.push(CardQuery::Attribute(attr_bits));
        mod_parts.push(attr_names.join("/"));
    }
    if non_race_bits != 0 {
        pre_exclusions.push(CardQuery::Race(non_race_bits));
        mod_parts.push(non_race_names.join("/"));
    }
    if race_bits != 0 {
        pre_conjuncts.push(CardQuery::Race(race_bits));
        mod_parts.push(race_names.join("/"));
    }

    (
        resolve_category_filter(sub_type, hc),
        pre_conjuncts,
        pre_exclusions,
        mod_parts.join(" "),
    )
}

fn is_prohibition_except(tokens: &[SpannedToken<'_>], except_idx: usize) -> bool {
    for k in (0..except_idx).rev() {
        let t = &tokens[k];
        if matches!(
            t.tok,
            Token::Period
                | Token::Semicolon
                | Token::Colon
                | Token::Conjunction(_)
                | Token::LParen
                | Token::RParen
        ) {
            break;
        }
        if t.tok == Token::YouCanOnly
            || t.slice.eq_ignore_ascii_case("cannot")
            || t.slice.eq_ignore_ascii_case("can't")
            || (t.slice.eq_ignore_ascii_case("only")
                && k > 0
                && tokens[k - 1].slice.eq_ignore_ascii_case("can"))
        {
            return true;
        }
    }
    false
}

fn attach_except_clause(base: CardQuery, after_text: &str, index: &CardIndex) -> CardQuery {
    let tokens = tokenize_psct(after_text);
    for (idx, tok) in tokens.iter().enumerate() {
        if !tok.in_paren && tok.tok == Token::Period {
            break;
        }
        if tok.tok == Token::Except {
            if is_prohibition_except(&tokens, idx) {
                continue;
            }
            let mut slice = &tokens[idx..];
            if let Ok(excluded_names) = parse_except_clause.parse_next(&mut slice) {
                let mut result = base.clone();
                let mut matched_any = false;
                for excluded_name in excluded_names {
                    if let Some(ex_id) = index.lookup_card_id_by_name(excluded_name) {
                        result = wrap_with_exclusion(result, CardQuery::NamedCard(ex_id));
                        matched_any = true;
                    }
                }
                if matched_any {
                    return result;
                }
            }
            let mut cat_idx = idx + 1;
            if let Some(det) = tokens.get(cat_idx) {
                if det.slice.eq_ignore_ascii_case("a")
                    || det.slice.eq_ignore_ascii_case("an")
                    || det.slice.eq_ignore_ascii_case("the")
                {
                    cat_idx += 1;
                }
            }
            let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
            let mut sub_type = None;
            let mut attr_bits = 0u32;
            let mut race_bits = 0u64;
            let mut head_cat = None;
            let mut scan_idx = cat_idx;
            while let Some(t) = tokens.get(scan_idx) {
                if matches!(t.tok, Token::LevelRankLinkKw(_) | Token::LinkRating(_)) {
                    let mut lvl_slice = &tokens[scan_idx..];
                    if let Ok(lvls) = parse_level_mod.parse_next(&mut lvl_slice) {
                        let consumed = tokens[scan_idx..].len() - lvl_slice.len();
                        level_constraints.extend(lvls);
                        scan_idx += consumed.max(1);
                        continue;
                    }
                }
                match t.tok {
                    Token::SubType(st) => {
                        sub_type = Some(st);
                        scan_idx += 1;
                    }
                    Token::Attribute(a) => {
                        attr_bits |= a.bits();
                        scan_idx += 1;
                    }
                    Token::Race(r) => {
                        race_bits |= r.bits();
                        scan_idx += 1;
                    }
                    Token::HeadCategory(hc) => {
                        head_cat = Some(hc);
                        break;
                    }
                    _ => break,
                }
            }
            if let Some(hc) = head_cat {
                let mut ex_conjuncts = Vec::new();
                match level_constraints.as_slice() {
                    &[(kind, op, value)] => {
                        ex_conjuncts.push(CardQuery::LevelRankLink { kind, op, value });
                    }
                    many if !many.is_empty() => {
                        ex_conjuncts.push(CardQuery::Or(
                            many.iter()
                                .map(|&(kind, op, value)| CardQuery::LevelRankLink {
                                    kind,
                                    op,
                                    value,
                                })
                                .collect(),
                        ));
                    }
                    _ => {}
                }
                if attr_bits != 0 {
                    ex_conjuncts.push(CardQuery::Attribute(attr_bits));
                }
                if race_bits != 0 {
                    ex_conjuncts.push(CardQuery::Race(race_bits));
                }
                if let Some(cat) = resolve_category_filter(sub_type, hc) {
                    if sub_type.is_some() || !ex_conjuncts.is_empty() {
                        ex_conjuncts.push(CardQuery::Category(cat));
                    }
                }
                if !ex_conjuncts.is_empty() {
                    let ex_query = match ex_conjuncts.len() {
                        1 => ex_conjuncts.pop().unwrap(),
                        _ => CardQuery::And(ex_conjuncts),
                    };
                    return wrap_with_exclusion(base, ex_query);
                }
            }
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winnow_extracts_compound_archetype_stat_and_disjunctive_queries() {
        let index = CardIndex::builtin_demo_index();

        // 1. Compound Archetype + Race + SubType (`"Number" Dragon Xyz Monster`)
        let numeron = r#"Special Summon 1 "Number" Dragon Xyz Monster from your Extra Deck"#;
        let num_queries = extract_queries_from_clause(numeron, &index);
        assert_eq!(num_queries.len(), 1);
        assert_eq!(
            num_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Archetype {
                    name: "Number".to_string(),
                    setcode: Some(0x48),
                },
                CardQuery::Race(Race::DRAGON.bits()),
                CardQuery::Category(CardCategoryFilter::XyzMonster),
            ])
        );

        // 2. Pre-quote Level + Archetype (`1 Level 4 or lower "Dark Magician" monster`)
        let pre_level =
            r#"Special Summon 1 Level 4 or lower "Dark Magician" monster from your Deck"#;
        let pre_queries = extract_queries_from_clause(pre_level, &index);
        assert_eq!(pre_queries.len(), 1);
        assert_eq!(
            pre_queries[0].1,
            CardQuery::And(vec![
                CardQuery::LevelRankLink {
                    kind: LevelKind::Level,
                    op: CmpOp::Le,
                    value: 4,
                },
                CardQuery::Archetype {
                    name: "Dark Magician".to_string(),
                    setcode: Some(0x10a2),
                },
                CardQuery::Category(CardCategoryFilter::Monster),
            ])
        );

        // 3. Post-head Stat requirement (`1 Pendulum Monster with 1500 or less ATK`)
        let odd_eyes = "add 1 Pendulum Monster with 1500 or less ATK from your Deck to your hand";
        let stat_queries = extract_queries_from_clause(odd_eyes, &index);
        assert_eq!(stat_queries.len(), 1);
        assert_eq!(
            stat_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Stat {
                    kind: StatKind::Atk,
                    op: CmpOp::Le,
                    value: 1500,
                },
                CardQuery::Category(CardCategoryFilter::PendulumMonster),
            ])
        );

        // 4. Disjunctive Attributes & Races (`1 LIGHT or DARK Dragon or Spellcaster monster`)
        let chaos = "add 1 LIGHT or DARK Dragon or Spellcaster monster from your Deck to your hand";
        let chaos_queries = extract_queries_from_clause(chaos, &index);
        assert_eq!(chaos_queries.len(), 1);
        assert_eq!(
            chaos_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Attribute((Attribute::LIGHT | Attribute::DARK).bits()),
                CardQuery::Race((Race::DRAGON | Race::SPELLCASTER).bits()),
                CardQuery::Category(CardCategoryFilter::Monster),
            ])
        );
    }

    fn query_contains_mentions(q: &CardQuery) -> bool {
        match q {
            CardQuery::MentionsCard(_) => true,
            CardQuery::And(items) | CardQuery::Or(items) => {
                items.iter().any(query_contains_mentions)
            }
            CardQuery::Except(base, _) => query_contains_mentions(base),
            _ => false,
        }
    }

    #[test]
    fn extract_queries_never_fabricates_mentions_card_without_mentions_marker() {
        let index = CardIndex::builtin_demo_index();

        // Dark Magician Girl (`38033121`) references "Dark Magician" and "Magician of Black Chaos",
        // but does NOT ask for cards that mention them.
        let dmg = index.get_card(38033121).expect("Dark Magician Girl");
        let dmg_queries = extract_queries_from_clause(&dmg.desc, &index);
        assert!(
            dmg_queries.is_empty(),
            "Dark Magician Girl must not extract any MentionsCard or Archetype clause query, got {dmg_queries:?}"
        );

        // Magician's Rod (`7084129`) explicitly asks for `1 Spell/Trap ... that mentions "Dark Magician"`
        let rod = index.get_card(7084129).expect("Magician's Rod");
        let rod_queries = extract_queries_from_clause(&rod.desc, &index);
        assert!(rod_queries.iter().any(|(label, q)| {
            label == "Spell/Trap that mentions \"Dark Magician\""
                && *q
                    == CardQuery::And(vec![
                        CardQuery::Category(CardCategoryFilter::SpellOrTrap),
                        CardQuery::MentionsCard(46986414),
                    ])
        }));

        // Dark Magic Inheritance (`41735184`) explicitly asks for `1 Spell/Trap ... that specifically lists the card "Dark Magician" or "Dark Magician Girl" in its text, except "Dark Magic Inheritance"`
        let dmi = index.get_card(41735184).expect("Dark Magic Inheritance");
        let dmi_queries = extract_queries_from_clause(&dmi.desc, &index);
        assert_eq!(dmi_queries.len(), 2);
        assert_eq!(
            dmi_queries[0].0,
            "Spell/Trap that mentions \"Dark Magician\""
        );
        assert_eq!(
            dmi_queries[1].0,
            "Spell/Trap that mentions \"Dark Magician Girl\""
        );

        // Elemental HERO Brave Neos (`64655485`) explicitly asks for `1 Spell/Trap ... that specifically lists the card "Elemental HERO Neos" in its text`
        let brave_neos = index.get_card(64655485).expect("Elemental HERO Brave Neos");
        let bn_queries = extract_queries_from_clause(&brave_neos.desc, &index);
        assert!(bn_queries.iter().any(|(label, q)| {
            label == "Spell/Trap that mentions \"Elemental HERO Neos\""
                && *q
                    == CardQuery::And(vec![
                        CardQuery::Category(CardCategoryFilter::SpellOrTrap),
                        CardQuery::MentionsCard(89943723),
                    ])
        }));

        // Corpus-wide invariant on builtin_demo_index: any card whose extracted queries contain `MentionsCard`
        // must have a mentions-marker (`mention` / `list` / `in its text`) in its description.
        for card in index.cards() {
            let extracted = extract_queries_from_clause(&card.desc, &index);
            let has_mentions_q = extracted.iter().any(|(_, q)| query_contains_mentions(q));
            if has_mentions_q {
                let lower = card.desc.to_ascii_lowercase();
                assert!(
                    lower.contains("mention")
                        || lower.contains("list")
                        || lower.contains("in its text"),
                    "Card {} ({}) produced a MentionsCard query without a mentions-marker in text: {:?}",
                    card.id,
                    card.name,
                    extracted
                );
            }
        }
    }
}
