use crate::query::{CmpOp, StatKind};
use crate::types::{Attribute, ConjunctionKind, Race, Span};
use crate::visualizer::DuelZone;
use logos::Logos;
use serde::{Deserialize, Serialize};

/// Action verb token classifier for mechanic and visual step extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionVerbToken {
    Target,
    Discard,
    Draw,
    Detach,
    Tribute,
    Banish,
    Send,
    Place,
    Add,
    SpecialSummon,
    ExtraSummon,
    NormalSummon,
    Destroy,
    Return,
    Shuffle,
    Set,
    Attach,
    Negate,
    Pay,
    ChangeStat,
    Inflict,
    Excavate,
    Reveal,
    Declare,
    TossOrRoll,
}

/// Level, Rank, or Link Rating keyword classifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LevelKind {
    #[default]
    Level,
    Rank,
    Link,
    LevelRank,
    LevelLink,
    RankLink,
    LevelRankLink,
}

impl LevelKind {
    pub const fn prefix_str(self) -> &'static str {
        match self {
            Self::Level => "Level ",
            Self::Rank => "Rank ",
            Self::Link => "Link-",
            Self::LevelRank => "Level/Rank ",
            Self::LevelLink => "Level/Link ",
            Self::RankLink => "Rank/Link ",
            Self::LevelRankLink => "Level/Rank/Link ",
        }
    }
}

/// Monster, Spell, or Trap sub-type token classifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubTypeToken {
    Fusion,
    Synchro,
    Xyz,
    Link,
    Pendulum,
    Ritual,
    Normal,
    Effect,
    Spirit,
    Gemini,
    Union,
    Flip,
    Toon,
    QuickPlay,
    Continuous,
    Equip,
    Field,
    Counter,
}

impl SubTypeToken {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Fusion => "Fusion",
            Self::Synchro => "Synchro",
            Self::Xyz => "Xyz",
            Self::Link => "Link",
            Self::Pendulum => "Pendulum",
            Self::Ritual => "Ritual",
            Self::Normal => "Normal",
            Self::Effect => "Effect",
            Self::Spirit => "Spirit",
            Self::Gemini => "Gemini",
            Self::Union => "Union",
            Self::Flip => "Flip",
            Self::Toon => "Toon",
            Self::QuickPlay => "Quick-Play",
            Self::Continuous => "Continuous",
            Self::Equip => "Equip",
            Self::Field => "Field",
            Self::Counter => "Counter",
        }
    }
}

/// Head category noun of a Yu-Gi-Oh! card requirement phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadCategory {
    Monster,
    Spell,
    Trap,
    SpellOrTrap,
    Tuner,
    NonTuner,
    Card,
    Tribute,
}

impl HeadCategory {
    pub const fn canonical_singular(self) -> &'static str {
        match self {
            Self::Monster | Self::Tribute => "monster",
            Self::Spell => "Spell",
            Self::Trap => "Trap",
            Self::SpellOrTrap => "Spell/Trap",
            Self::Tuner => "Tuner",
            Self::NonTuner => "non-Tuner",
            Self::Card => "card",
        }
    }

    pub const fn canonical_plural(self) -> &'static str {
        match self {
            Self::Monster | Self::Tribute => "monsters",
            Self::Spell => "Spells",
            Self::Trap => "Traps",
            Self::SpellOrTrap => "Spells/Traps",
            Self::Tuner => "Tuners",
            Self::NonTuner => "non-Tuners",
            Self::Card => "cards",
        }
    }
}

/// Zero-copy compile-time DFA lexer for Yu-Gi-Oh! Problem-Solving Card Text (PSCT).
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\r\n]+")]
pub enum Token {
    // --- Structural Punctuation ---
    #[token(":")]
    Colon,
    #[token(";")]
    Semicolon,
    #[token(".")]
    Period,
    #[token(",")]
    Comma,
    #[token("/")]
    Slash,
    #[token("+")]
    Plus,
    #[token("●")]
    Bullet,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("?")]
    Question,
    #[token("*")]
    Star,
    #[regex(r"----+")]
    Divider,

    // --- Section Headers ---
    #[regex(r"(?i)\[[ \t]*pendulum[ \t]+effect[ \t]*\]", priority = 22)]
    HeaderPendulumEffect,
    #[regex(r"(?i)\[[ \t]*monster[ \t]+effect[ \t]*\]", priority = 22)]
    HeaderMonsterEffect,
    #[regex(r"(?i)\[[ \t]*flavor[ \t]+text[ \t]*\]", priority = 22)]
    HeaderFlavorText,

    // --- Quoted Span (`"..."`, `""...""`, or embedded card-name quotes) ---
    #[token("\"", lex_quoted_span)]
    Quoted,

    // --- Quick Effect Markers ---
    #[regex(r"(?i)\(quick[ \t]+effect\)", priority = 22)]
    QuickEffectMarker,
    #[regex(r"(?i)during[ \t]+either[ \t]+player's", priority = 18)]
    DuringEitherPlayers,

    // --- Official PSCT Resolution Conjunctions ---
    #[regex(
        r"(?i),[ \t]*and[ \t]+if[ \t]+(you[ \t]+do([ \t]+that)?|it[ \t]+does|they[ \t]+do),[ \t]*",
        |_| ConjunctionKind::AndIfYouDo,
        priority = 20
    )]
    #[regex(
        r"(?i),[ \t]*also,[ \t]*after[ \t]+that,[ \t]*",
        |_| ConjunctionKind::AlsoAfterThat,
        priority = 20
    )]
    #[regex(
        r"(?i),[ \t]*then,[ \t]*",
        |_| ConjunctionKind::Then,
        priority = 18
    )]
    #[regex(
        r"(?i),[ \t]*then[ \t]+",
        |_| ConjunctionKind::Then,
        priority = 18
    )]
    #[regex(
        r"(?i),[ \t]*also,[ \t]*",
        |_| ConjunctionKind::Also,
        priority = 18
    )]
    #[regex(
        r"(?i),[ \t]*also[ \t]+",
        |_| ConjunctionKind::Also,
        priority = 18
    )]
    Conjunction(ConjunctionKind),

    // --- Connectors & Clause Keywords ---
    #[regex(r"(?i)and/or", priority = 15)]
    AndOr,
    #[regex(r"(?i)or", priority = 6)]
    Or,
    #[regex(r"(?i)and", priority = 6)]
    And,
    #[regex(r"(?i)through", priority = 8)]
    Through,
    #[regex(r"(?i)except", priority = 10)]
    Except,
    #[regex(r"(?i)with", priority = 7)]
    With,
    #[regex(r"(?i)that", priority = 7)]
    That,
    #[regex(r"(?i)including", priority = 9)]
    Including,
    #[regex(r"(?i)using", priority = 9)]
    Using,

    // --- Mention & Name-Containment Keywords ---
    #[regex(
        r"(?i)(specifically[ \t]+)?(lists?|listed|listing)([ \t]+the[ \t]+card)?|mentions?|mentioned|mentioning|named",
        priority = 16
    )]
    MentionsMarker,
    #[regex(r"(?i)in[ \t]+its[ \t]+text", priority = 16)]
    InItsText,
    #[regex(
        r"(?i)in[ \t]+(its|their|the)[ \t]+(original[ \t]+|card[ \t]+)?names?",
        priority = 16
    )]
    InItsName,

    // --- Restriction & Scope Keywords ---
    #[regex(r"(?i)you[ \t]+can[ \t]+only", priority = 16)]
    YouCanOnly,
    #[regex(r"(?i)once[ \t]+per[ \t]+turn", priority = 16)]
    OncePerTurn,
    #[regex(r"(?i)once[ \t]+per[ \t]+duel", priority = 16)]
    OncePerDuel,
    #[regex(r"(?i)once[ \t]+per[ \t]+chain", priority = 16)]
    OncePerChain,
    #[regex(r"(?i)once[ \t]+while[ \t]+face-up", priority = 16)]
    OnceWhileFaceUp,
    #[regex(r"(?i)effects?[ \t]+per[ \t]+turn", priority = 16)]
    EffectPerTurn,
    #[regex(r"(?i)per[ \t]+turn", priority = 15)]
    PerTurn,
    #[regex(r"(?i)per[ \t]+duel", priority = 15)]
    PerDuel,

    // --- Level / Rank / Link / Stat Comparators & Numbers ---
    #[regex(r"(?i)level", |_| LevelKind::Level, priority = 10)]
    #[regex(r"(?i)rank", |_| LevelKind::Rank, priority = 10)]
    #[regex(r"(?i)link-", |_| LevelKind::Link, priority = 12)]
    LevelRankLinkKw(LevelKind),
    #[regex(r"(?i)link-[0-9]+", |lex| lex.slice()[5..].parse::<u8>().ok(), priority = 16)]
    LinkRating(u8),

    #[regex(
        r"(?i)or[ \t]+(lower|less)|less[ \t]+than[ \t]+or[ \t]+equal[ \t]+to",
        |_| CmpOp::Le,
        priority = 15
    )]
    #[regex(
        r"(?i)or[ \t]+(higher|more)|greater[ \t]+than[ \t]+or[ \t]+equal[ \t]+to",
        |_| CmpOp::Ge,
        priority = 15
    )]
    CmpOp(CmpOp),

    #[regex(r"(?i)atk('s)?", |_| StatKind::Atk, priority = 10)]
    #[regex(r"(?i)def('s)?", |_| StatKind::Def, priority = 10)]
    StatKw(StatKind),

    #[regex(r"(?i)up[ \t]+to", priority = 14)]
    UpToKw,
    #[regex(r"(?i)all", priority = 8)]
    AllKw,
    #[regex(r"[0-9]+\+", |lex| lex.slice().trim_end_matches('+').parse::<u8>().ok(), priority = 11)]
    CountPlus(u8),
    #[regex(r"[0-9]+", |lex| lex.slice().parse::<u32>().ok(), priority = 9)]
    Number(u32),

    // --- Monster Attributes (with optional legacy `-Attribute` suffix) ---
    #[regex(
        r"(?i)non-(light|dark|earth|water|fire|wind|divine)(-attribute)?",
        |lex| parse_attribute(&lex.slice()[4..]),
        priority = 15
    )]
    NonAttribute(Attribute),

    #[regex(
        r"(?i)(light|dark|earth|water|fire|wind|divine)(-attribute)?",
        |lex| parse_attribute(lex.slice()),
        priority = 10
    )]
    Attribute(Attribute),

    // --- Monster Races / Types (with optional legacy `-Type` suffix) ---
    #[regex(
        r"(?i)non-(spellcasters?|dragons?|warriors?|fiends?|fair(y|ies)|zombies?|machines?|cyberses?|dinosaurs?|psychics?|wyrms?|illusions?|thunders?|plants?|insects?|aquas?|pyros?|rocks?|reptiles?|fish(es)?|beasts?)(-type)?",
        |lex| parse_race(&lex.slice()[4..]),
        priority = 15
    )]
    #[regex(
        r"(?i)non-(winged[ \t]+beasts?|beast-warriors?|sea[ \t]+serpents?|divine-beasts?|creator[ \t]+gods?)(-type)?",
        |lex| parse_race(&lex.slice()[4..]),
        priority = 16
    )]
    NonRace(Race),

    #[regex(
        r"(?i)(spellcasters?|dragons?|warriors?|fiends?|fair(y|ies)|zombies?|machines?|cyberses?|dinosaurs?|psychics?|wyrms?|illusions?|thunders?|plants?|insects?|aquas?|pyros?|rocks?|reptiles?|fish(es)?|beasts?)(-type)?",
        |lex| parse_race(lex.slice()),
        priority = 11
    )]
    #[regex(
        r"(?i)(winged[ \t]+beasts?|beast-warriors?|sea[ \t]+serpents?|divine-beasts?|creator[ \t]+gods?)(-type)?",
        |lex| parse_race(lex.slice()),
        priority = 14
    )]
    Race(Race),

    // --- Card Sub-Types ---
    #[regex(
        r"(?i)non-(fusion|synchro|xyz|link|pendulum|ritual|normal|effect|spirit|gemini|union|flip|toon|continuous|equip|field|counter)",
        |lex| parse_subtype(&lex.slice()[4..]),
        priority = 15
    )]
    #[regex(r"(?i)non-quick-play", |_| SubTypeToken::QuickPlay, priority = 16)]
    NonSubType(SubTypeToken),

    #[regex(
        r"(?i)(fusion|synchro|xyz|link|pendulum|ritual|normal|effect|spirit|gemini|union|flip|toon|continuous|equip|field|counter)",
        |lex| parse_subtype(lex.slice()),
        priority = 10
    )]
    #[regex(r"(?i)quick-play", |_| SubTypeToken::QuickPlay, priority = 12)]
    SubType(SubTypeToken),

    // --- Head Category Nouns ---
    #[regex(
        r"(?i)(spells/traps|spell/trap([ \t]+cards?|s|\(s\))?|spells?[ \t]+or[ \t]+traps?([ \t]+cards?)?)",
        |_| HeadCategory::SpellOrTrap,
        priority = 16
    )]
    #[regex(
        r"(?i)non-tuner([ \t]+monsters?|s|\(s\))?",
        |_| HeadCategory::NonTuner,
        priority = 15
    )]
    #[regex(
        r"(?i)tuner([ \t]+monsters?|s|\(s\))?",
        |_| HeadCategory::Tuner,
        priority = 14
    )]
    #[regex(
        r"(?i)monsters?([ \t]+cards?|\(s\))?",
        |_| HeadCategory::Monster,
        priority = 12
    )]
    #[regex(
        r"(?i)spells?([ \t]+cards?|\(s\))?",
        |_| HeadCategory::Spell,
        priority = 12
    )]
    #[regex(
        r"(?i)traps?([ \t]+cards?|\(s\))?",
        |_| HeadCategory::Trap,
        priority = 12
    )]
    #[regex(
        r"(?i)cards?(\(s\))?",
        |_| HeadCategory::Card,
        priority = 12
    )]
    #[regex(
        r"(?i)tributes?",
        |_| HeadCategory::Tribute,
        priority = 12
    )]
    HeadCategory(HeadCategory),

    // --- Explicit Deck-Origin Negation & Duel Zones ---
    #[regex(r"(?i)non[- \t]+extra[- \t]+decks?", priority = 18)]
    NonExtraDeck,

    #[regex(r"(?i)extra[- \t]+decks?", |_| DuelZone::ExtraDeck, priority = 16)]
    #[regex(r"(?i)main[- \t]+decks?", |_| DuelZone::Deck, priority = 16)]
    #[regex(
        r"(?i)spells?[ \t]*(&|and)[ \t]*traps?[ \t]+(?:card[ \t]+)?zones?|spell/trap[ \t]+(?:card[ \t]+)?zones?|pendulum[ \t]+zones?",
        |_| DuelZone::SpellTrapZone,
        priority = 16
    )]
    #[regex(r"(?i)monster[ \t]+(?:card[ \t]+)?zones?", |_| DuelZone::MonsterZone, priority = 16)]
    #[regex(r"(?i)field[ \t]+zones?", |_| DuelZone::Field, priority = 16)]
    #[regex(r"(?i)hands?", |_| DuelZone::Hand, priority = 10)]
    #[regex(r"(?i)decks?", |_| DuelZone::Deck, priority = 10)]
    #[regex(r"(?i)gys?|graveyards?", |_| DuelZone::GY, priority = 10)]
    #[regex(r"(?i)banishment|banished", |_| DuelZone::Banished, priority = 10)]
    Zone(DuelZone),

    // --- Action Verbs ---
    #[regex(
        r"(?i)(fusion|synchro|xyz|link)[ \t]+(summons?|summoned|summoning)",
        |_| ActionVerbToken::ExtraSummon,
        priority = 18
    )]
    #[regex(
        r"(?i)(special|ritual|pendulum)[ \t]+(summons?|summoned|summoning)",
        |_| ActionVerbToken::SpecialSummon,
        priority = 18
    )]
    #[regex(
        r"(?i)(normal|tribute|flip)[ \t]+(summons?|summoned|summoning)(/(sets?|setting))?",
        |_| ActionVerbToken::NormalSummon,
        priority = 18
    )]
    #[regex(
        r"(?i)(removes?|removed|removing)[ \t]+from[ \t]+play",
        |_| ActionVerbToken::Banish,
        priority = 18
    )]
    #[regex(
        r"(?i)(toss(es|ed|ing)?)[ \t]+a[ \t]+coin|(rolls?|rolled|rolling)[ \t]+a[ \t]+six-sided[ \t]+die",
        |_| ActionVerbToken::TossOrRoll,
        priority = 18
    )]
    #[regex(r"(?i)targets?|targeting", |_| ActionVerbToken::Target, priority = 11)]
    #[regex(r"(?i)discards?|discarded|discarding", |_| ActionVerbToken::Discard, priority = 11)]
    #[regex(r"(?i)draws?|drawing|drew", |_| ActionVerbToken::Draw, priority = 11)]
    #[regex(r"(?i)detach(es)?|detaching", |_| ActionVerbToken::Detach, priority = 11)]
    #[regex(r"(?i)tributing", |_| ActionVerbToken::Tribute, priority = 11)]
    #[regex(r"(?i)banish(es)?|banishing", |_| ActionVerbToken::Banish, priority = 11)]
    #[regex(r"(?i)sends?|sending", |_| ActionVerbToken::Send, priority = 11)]
    #[regex(
        r"(?i)places?|placing|puts?|putting|distributes?|distributing",
        |_| ActionVerbToken::Place,
        priority = 11
    )]
    #[regex(r"(?i)adds?|adding", |_| ActionVerbToken::Add, priority = 11)]
    #[regex(r"(?i)destroys?|destroying", |_| ActionVerbToken::Destroy, priority = 11)]
    #[regex(r"(?i)returns?|returning", |_| ActionVerbToken::Return, priority = 11)]
    #[regex(r"(?i)shuffles?|shuffling", |_| ActionVerbToken::Shuffle, priority = 11)]
    #[regex(r"(?i)sets?", |_| ActionVerbToken::Set, priority = 11)]
    #[regex(r"(?i)attach(es)?|attaching", |_| ActionVerbToken::Attach, priority = 11)]
    #[regex(r"(?i)negates?|negating", |_| ActionVerbToken::Negate, priority = 11)]
    #[regex(r"(?i)pays?|paying", |_| ActionVerbToken::Pay, priority = 11)]
    #[regex(
        r"(?i)gains?|loses?|doubles?|doubled|halves?|halved|increases?|increased|decreases?|decreased|reduces?|reduced",
        |_| ActionVerbToken::ChangeStat,
        priority = 11
    )]
    #[regex(r"(?i)inflicts?", |_| ActionVerbToken::Inflict, priority = 11)]
    #[regex(r"(?i)excavates?|excavating", |_| ActionVerbToken::Excavate, priority = 11)]
    #[regex(r"(?i)reveals?|revealing", |_| ActionVerbToken::Reveal, priority = 11)]
    #[regex(r"(?i)declares?|declaring", |_| ActionVerbToken::Declare, priority = 11)]
    ActionVerb(ActionVerbToken),

    // --- Catch-all Word ---
    // `logos` permits multiple `#[regex]` attributes on one variant; Clippy 1.100+ flags shared callback/priority items as duplicated.
    #[allow(clippy::duplicated_attributes)]
    #[regex(r#"[\x21-\x7E&&[^:;.,/+()"?*]]+"#, lex_word_tail, priority = 1)]
    #[regex(r"[^\x00-\x7F●]", lex_word_tail, priority = 1)]
    Word,
}

#[inline]
fn lex_word_tail(lex: &mut logos::Lexer<Token>) {
    let rem = lex.remainder();
    if rem.as_bytes().first().is_some_and(|&b| {
        b >= 0x80
            || !matches!(
                b,
                b' ' | b'\t'
                    | b'\r'
                    | b'\n'
                    | b':'
                    | b';'
                    | b'.'
                    | b','
                    | b'/'
                    | b'+'
                    | b'('
                    | b')'
                    | b'"'
                    | b'?'
                    | b'*'
            )
    }) {
        let extra: usize = rem
            .chars()
            .take_while(|&c| {
                !c.is_whitespace()
                    && !matches!(
                        c,
                        ':' | ';' | '.' | ',' | '/' | '+' | '(' | ')' | '●' | '"' | '?' | '*'
                    )
            })
            .map(char::len_utf8)
            .sum();
        if extra > 0 {
            lex.bump(extra);
        }
    }
}

#[inline]
fn parse_attribute(s: &str) -> Attribute {
    match s.as_bytes()[0].to_ascii_lowercase() {
        b'l' => Attribute::LIGHT,
        b'd' => {
            if s.as_bytes()[1].eq_ignore_ascii_case(&b'a') {
                Attribute::DARK
            } else {
                Attribute::DIVINE
            }
        }
        b'e' => Attribute::EARTH,
        b'w' => {
            if s.as_bytes()[1].eq_ignore_ascii_case(&b'a') {
                Attribute::WATER
            } else {
                Attribute::WIND
            }
        }
        _ => Attribute::FIRE,
    }
}

#[inline]
fn parse_race(s: &str) -> Race {
    let b = s.as_bytes();
    match (b[0].to_ascii_lowercase(), b[1].to_ascii_lowercase()) {
        (b's', b'p') => Race::SPELLCASTER,
        (b's', _) => Race::SEASERPENT,
        (b'd', b'r') => Race::DRAGON,
        (b'd', b'i') => {
            if b[2].eq_ignore_ascii_case(&b'v') {
                Race::DIVINE
            } else {
                Race::DINOSAUR
            }
        }
        (b'w', b'a') => Race::WARRIOR,
        (b'w', b'i') => Race::WINGEDBEAST,
        (b'w', _) => Race::WYRM,
        (b'f', b'i') => {
            if b[2].eq_ignore_ascii_case(&b'e') {
                Race::FIEND
            } else {
                Race::FISH
            }
        }
        (b'f', _) => Race::FAIRY,
        (b'z', _) => Race::ZOMBIE,
        (b'm', _) => Race::MACHINE,
        (b'c', b'y') => Race::CYBERSE,
        (b'c', _) => Race::CREATORGOD,
        (b'b', _) => {
            if s.as_bytes()
                .get(6)
                .is_some_and(|b| b.eq_ignore_ascii_case(&b'w'))
            {
                Race::BEASTWARRIOR
            } else {
                Race::BEAST
            }
        }
        (b'p', b's') => Race::PSYCHIC,
        (b'p', b'l') => Race::PLANT,
        (b'p', _) => Race::PYRO,
        (b'i', b'l') => Race::ILLUSION,
        (b'i', _) => Race::INSECT,
        (b't', _) => Race::THUNDER,
        (b'a', _) => Race::AQUA,
        (b'r', b'o') => Race::ROCK,
        _ => Race::REPTILE,
    }
}

#[inline]
fn parse_subtype(s: &str) -> SubTypeToken {
    let b = s.as_bytes();
    match (b[0].to_ascii_lowercase(), b[1].to_ascii_lowercase()) {
        (b'f', b'u') => SubTypeToken::Fusion,
        (b'f', b'l') => SubTypeToken::Flip,
        (b'f', _) => SubTypeToken::Field,
        (b's', b'y') => SubTypeToken::Synchro,
        (b's', _) => SubTypeToken::Spirit,
        (b'x', _) => SubTypeToken::Xyz,
        (b'l', _) => SubTypeToken::Link,
        (b'p', _) => SubTypeToken::Pendulum,
        (b'r', _) => SubTypeToken::Ritual,
        (b'n', _) => SubTypeToken::Normal,
        (b'e', b'f') => SubTypeToken::Effect,
        (b'e', _) => SubTypeToken::Equip,
        (b'g', _) => SubTypeToken::Gemini,
        (b'u', _) => SubTypeToken::Union,
        (b't', _) => SubTypeToken::Toon,
        (b'c', b'o') => {
            if b[2].eq_ignore_ascii_case(&b'n') {
                SubTypeToken::Continuous
            } else {
                SubTypeToken::Counter
            }
        }
        _ => SubTypeToken::QuickPlay,
    }
}

fn lex_quoted_span(lex: &mut logos::Lexer<Token>) -> bool {
    let source_bytes = lex.source().as_bytes();
    let quote_open = lex.span().start;
    if let Some(close) =
        find_closing_quote_bounded(source_bytes, quote_open + 1, source_bytes.len())
    {
        lex.bump(close - quote_open);
        true
    } else {
        false
    }
}

/// A token paired with its zero-copy `&str` slice, byte `Span`, and parenthesis nesting flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpannedToken<'a> {
    pub tok: Token,
    pub slice: &'a str,
    pub span: Span,
    pub in_paren: bool,
}

impl<'a> SpannedToken<'a> {
    /// Returns the inner string of a `Token::Quoted` token by stripping strictly one
    /// surrounding `"` pair (preserving internal/doubled quotes on cards like `""A Case for K9""`
    /// or `"Maxx "C""`).
    #[inline]
    pub fn unquoted_inner(&self) -> &'a str {
        if self.slice.len() >= 2
            && self.slice.as_bytes().first() == Some(&b'"')
            && self.slice.as_bytes().last() == Some(&b'"')
        {
            &self.slice[1..self.slice.len() - 1]
        } else {
            self.slice
        }
    }

    /// Returns true if the head noun slice is plural (`monsters`, `cards`, `Spells`, `(s)`, etc.).
    #[inline]
    pub fn is_plural_head(&self) -> bool {
        let bytes = self.slice.as_bytes();
        bytes.ends_with(b"s") || bytes.ends_with(b"S") || bytes.ends_with(b"(s)")
    }

    /// Case-insensitive exact word check on the token slice.
    #[inline]
    pub fn is_word(&self, word: &str) -> bool {
        word_matches(self.slice, word)
    }

    /// Returns true if the token slice matches any word in `words` case-insensitively.
    #[inline]
    pub fn is_any_word(&self, words: &[&str]) -> bool {
        words.iter().any(|w| word_matches(self.slice, w))
    }
}

/// Case-insensitive word comparison that also normalizes PSCT `(s)` plural suffixes
/// (`"card(s)"` matches both `"card"` and `"cards"`).
#[inline]
pub fn word_matches(actual: &str, expected: &str) -> bool {
    if actual.eq_ignore_ascii_case(expected) {
        return true;
    }
    if actual.len() > 3 && (actual.ends_with("(s)") || actual.ends_with("(S)")) {
        let stem = &actual[..actual.len() - 3];
        if stem.eq_ignore_ascii_case(expected) {
            return true;
        }
        if expected.len() > 1
            && (expected.ends_with('s') || expected.ends_with('S'))
            && stem.eq_ignore_ascii_case(&expected[..expected.len() - 1])
        {
            return true;
        }
    }
    false
}

/// Checks if `tokens[idx..]` begins a self-reference NP (`"this card"`, `"this face-up card"`,
/// `"this Fusion Summoned card"`, `"itself"`), returning the token length of the self-reference.
pub fn match_self_ref_at(tokens: &[SpannedToken<'_>], idx: usize) -> Option<usize> {
    let first = tokens.get(idx)?;
    if first.is_word("itself") {
        return Some(1);
    }
    if !first.is_word("this") {
        return None;
    }
    let max_lookahead = (tokens.len() - idx).min(5);
    for k in 1..max_lookahead {
        let cand = &tokens[idx + k];
        if matches!(
            cand.tok,
            Token::HeadCategory(
                HeadCategory::Card
                    | HeadCategory::Monster
                    | HeadCategory::Spell
                    | HeadCategory::Trap
            )
        ) && cand.is_any_word(&["card", "monster", "spell", "trap"])
        {
            let valid_modifiers = tokens[idx + 1..idx + k].iter().all(|m| {
                matches!(
                    m.tok,
                    Token::SubType(_)
                        | Token::ActionVerb(
                            ActionVerbToken::SpecialSummon
                                | ActionVerbToken::ExtraSummon
                                | ActionVerbToken::NormalSummon
                        )
                ) || m.is_any_word(&[
                    "face-up",
                    "face-down",
                    "attack",
                    "defense",
                    "position",
                    "summoned",
                    "ed",
                    "set",
                    "normal",
                    "special",
                    "tribute",
                    "ritual",
                    "fusion",
                    "synchro",
                    "xyz",
                    "pendulum",
                    "link",
                    "flip",
                    "tuner",
                    "equipped",
                    "destroyed",
                    "banished",
                ])
            });
            if valid_modifiers {
                return Some(k + 1);
            }
        }
    }
    None
}

/// Returns `true` if `tokens` contains any self-reference NP (`"this card"`, `"itself"`, etc.).
#[inline]
pub fn has_self_ref(tokens: &[SpannedToken<'_>]) -> bool {
    (0..tokens.len()).any(|idx| match_self_ref_at(tokens, idx).is_some())
}

/// Returns `true` if `tokens[idx]` marks the end of a verb's direct object and the start of a
/// prepositional, participial, material, exclusion, relative, comparison, or subordinate modifier.
pub fn is_direct_object_boundary(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let Some(t) = tokens.get(idx) else {
        return true;
    };
    if matches!(
        t.tok,
        Token::Using
            | Token::Including
            | Token::Except
            | Token::With
            | Token::That
            | Token::CmpOp(_)
            | Token::Colon
            | Token::Semicolon
            | Token::Period
            | Token::Conjunction(_)
    ) {
        return true;
    }
    if matches!(t.tok, Token::ActionVerb(_)) {
        let prev_is_or = idx > 0 && tokens[idx - 1].tok == Token::Or;
        if !prev_is_or {
            return true;
        }
    }
    if t.is_word("other") && tokens.get(idx + 1).is_some_and(|n| n.is_word("than")) {
        return true;
    }
    if t.is_word("points") && tokens.get(idx + 1).is_some_and(|n| n.is_word("to")) {
        return true;
    }
    t.is_any_word(&[
        "from", "to", "into", "onto", "in", "on", "by", "as", "for", "whose", "where", "than",
        "while", "if", "when", "until", "unless", "after", "before", "during", "instead", "but",
        "battles", "battled", "attacked", "equipped",
    ])
}

/// Determines whether the action verb at `verb_idx` takes `"this card"` / `"itself"` as its
/// direct object (before any prepositional/participial/material/exclusion boundary such as
/// `"using ..."`, `"including this card"`, `"except this card"`, `"from ..."`, `"to ..."`,
/// or a contact relative clause such as `"1 monster [that] this card points to"`).
pub fn verb_targets_self(tokens: &[SpannedToken<'_>], verb_idx: usize) -> bool {
    // Passive-voice self subject (`"This card is sent to the GY"`, `"This monster is destroyed"`):
    // when `"this card"` / `"this monster"` is the grammatical subject of a passive auxiliary
    // immediately preceding `verb_idx`, the verb acts on self.
    if verb_idx >= 3
        && !matches!(
            tokens[verb_idx].tok,
            Token::ActionVerb(
                ActionVerbToken::NormalSummon
                    | ActionVerbToken::SpecialSummon
                    | ActionVerbToken::ExtraSummon
            )
        )
    {
        let prev_aux = tokens[..verb_idx].iter().rposition(|t| !t.in_paren);
        if let Some(aux_idx) = prev_aux {
            let aux_tok = &tokens[aux_idx];
            if aux_tok.is_any_word(&["is", "was", "be", "been", "becomes", "become"]) {
                let subj_end = tokens[..aux_idx].iter().rposition(|t| !t.in_paren);
                if let Some(head_idx) = subj_end {
                    let head_tok = &tokens[head_idx];
                    if head_tok.is_any_word(&["card", "monster"]) {
                        let det_idx = tokens[..head_idx].iter().rposition(|t| !t.in_paren);
                        if let Some(di) = det_idx {
                            if tokens[di].is_word("this") {
                                let before_det = tokens[..di].iter().rposition(|t| !t.in_paren);
                                let blocked_by_coord_or_prep = before_det.is_some_and(|bi| {
                                    tokens[bi].tok == Token::And
                                        || tokens[bi].is_any_word(&[
                                            "both", "with", "of", "turn", "phase", "after", "if",
                                            "when", "while",
                                        ])
                                });
                                if !blocked_by_coord_or_prep {
                                    return true;
                                }
                            }
                        }
                    } else if aux_tok.is_any_word(&["becomes", "become"]) {
                        // Inchoative self subject with locative PP (`"this card in your hand becomes revealed"`).
                        let mut first_idx = None;
                        for (i, t) in tokens[..aux_idx].iter().enumerate() {
                            if !t.in_paren {
                                first_idx = Some(i);
                                break;
                            }
                        }
                        if let Some(fi) = first_idx {
                            if tokens[fi].is_word("this")
                                && tokens.get(fi + 1).is_some_and(|n| {
                                    !n.in_paren && n.is_any_word(&["card", "monster"])
                                })
                                && !tokens[fi + 2..aux_idx].iter().any(|t| {
                                    !t.in_paren
                                        && (matches!(
                                            t.tok,
                                            Token::ActionVerb(_)
                                                | Token::Comma
                                                | Token::And
                                                | Token::Or
                                        ))
                                })
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut seen_non_self_head = false;
    let mut seen_both = false;
    for j in (verb_idx + 1)..tokens.len() {
        let tok = &tokens[j];
        if tok.in_paren || matches!(tok.tok, Token::LParen | Token::RParen) {
            continue;
        }
        if is_direct_object_boundary(tokens, j) {
            break;
        }
        if tok.is_word("both") {
            seen_both = true;
        }
        if let Some(self_len) = match_self_ref_at(tokens, j) {
            if seen_both || seen_non_self_head {
                return false;
            }
            let mut has_coord_after = false;
            for k in (j + self_len)..tokens.len() {
                let kt = &tokens[k];
                if kt.in_paren || matches!(kt.tok, Token::LParen | Token::RParen) {
                    continue;
                }
                if is_direct_object_boundary(tokens, k) {
                    break;
                }
                if kt.tok == Token::And {
                    let next_is_coord_verb = tokens
                        .get(k + 1..)
                        .and_then(|rest| {
                            rest.iter().find(|nt| {
                                !nt.in_paren && !matches!(nt.tok, Token::LParen | Token::RParen)
                            })
                        })
                        .is_some_and(|nt| {
                            matches!(nt.tok, Token::ActionVerb(_))
                                || nt.is_any_word(&[
                                    "activate", "apply", "pay", "declare", "choose", "target",
                                    "roll", "toss", "reveal", "show", "look", "check", "place",
                                    "remove", "detach", "attach", "equip", "flip", "change",
                                    "negate", "make", "inflict", "gain", "lose", "end",
                                ])
                        });
                    if !next_is_coord_verb {
                        has_coord_after = true;
                    }
                    break;
                }
            }
            return !has_coord_after;
        }
        if matches!(tok.tok, Token::HeadCategory(_))
            || tok.is_any_word(&["it", "them", "that", "those"])
        {
            seen_non_self_head = true;
        }
    }
    false
}

/// Determines whether `tokens[idx]` is an active `Tribute` / `Tributing` verb rather than
/// a nominal `"Tribute"` noun (`"1 Tribute"`, `"for a Tribute"`, `"as 2 Tributes"`, `"Tribute Summon"`).
pub fn is_active_tribute_verb_at(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let Some(t) = tokens.get(idx) else {
        return false;
    };
    if t.in_paren {
        return false;
    }
    if t.tok == Token::ActionVerb(ActionVerbToken::Tribute) {
        let prev_without = idx > 0 && tokens[idx - 1].is_word("without");
        return !prev_without;
    }
    if t.tok != Token::HeadCategory(HeadCategory::Tribute)
        || !t.slice.eq_ignore_ascii_case("tribute")
    {
        return false;
    }
    if idx > 0 {
        let prev = &tokens[idx - 1];
        if matches!(prev.tok, Token::Number(_) | Token::CountPlus(_))
            || prev.is_any_word(&[
                "a",
                "an",
                "the",
                "no",
                "any",
                "1",
                "2",
                "3",
                "for",
                "as",
                "of",
                "without",
                "this",
                "that",
                "each",
                "extra",
                "additional",
                "double",
                "triple",
            ])
        {
            return false;
        }
    }
    let Some(next) = tokens.get(idx + 1) else {
        return false;
    };
    if matches!(
        next.tok,
        Token::ActionVerb(
            ActionVerbToken::NormalSummon
                | ActionVerbToken::SpecialSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::Set
        )
    ) || next.is_any_word(&[
        "summon",
        "summons",
        "summoned",
        "summoning",
        "set",
        "monsters",
        "monster",
    ]) && idx > 0
        && tokens[idx - 1].is_any_word(&["is", "was", "were", "are", "be", "been"])
    {
        return false;
    }
    matches!(
        next.tok,
        Token::Number(_)
            | Token::CountPlus(_)
            | Token::UpToKw
            | Token::AllKw
            | Token::Quoted
            | Token::HeadCategory(_)
            | Token::SubType(_)
            | Token::Attribute(_)
            | Token::Race(_)
            | Token::LevelRankLinkKw(_)
    ) || next.is_any_word(&[
        "this",
        "it",
        "them",
        "that",
        "those",
        "a",
        "an",
        "the",
        "any",
        "all",
        "both",
        "1",
        "2",
        "3",
        "as",
        "your",
        "either",
        "face-up",
        "additional",
        "face-down",
        "other",
        "another",
    ])
}

/// Slices a pre-tokenized `tokens` slice to the sub-slice contained within `span` in $O(\log N)$.
#[inline]
pub fn slice_tokens_in_span<'a>(
    tokens: &'a [SpannedToken<'a>],
    span: Span,
) -> &'a [SpannedToken<'a>] {
    if span.is_empty() || tokens.is_empty() {
        return &[];
    }
    let start_idx = tokens.partition_point(|t| t.span.start < span.start);
    let end_len = tokens[start_idx..].partition_point(|t| t.span.end <= span.end);
    &tokens[start_idx..start_idx + end_len]
}

/// Populates `tokens_out` and `quotes_out` for `clause_span` inside `raw_text` using the
/// pre-tokenized `all_tokens` slice (`DC-G15`), shifting token spans to clause-relative
/// offsets (`0..clause_span.len()`) without re-running `tokenize_psct` or `ProtectionMap::build`
/// unless a token straddles the clause boundary or contains a replacement-effect quote.
pub fn populate_relative_clause_tokens_and_quotes<'a>(
    raw_text: &'a str,
    all_tokens: &[SpannedToken<'a>],
    clause_span: Span,
    tokens_out: &mut Vec<SpannedToken<'a>>,
    quotes_out: &mut Vec<QuotedRegion>,
) {
    tokens_out.clear();
    quotes_out.clear();
    if clause_span.is_empty() {
        return;
    }
    let slice = clause_span.slice(raw_text);
    let base = clause_span.start;

    let start_idx = all_tokens.partition_point(|t| t.span.start < clause_span.start);
    let end_len = all_tokens[start_idx..].partition_point(|t| t.span.end <= clause_span.end);
    let raw_slice = &all_tokens[start_idx..start_idx + end_len];

    let boundary_straddled = (start_idx > 0
        && all_tokens[start_idx - 1].span.end > clause_span.start)
        || (start_idx + end_len < all_tokens.len()
            && all_tokens[start_idx + end_len].span.start < clause_span.end)
        || raw_slice.first().is_some_and(|t| t.in_paren);

    if boundary_straddled {
        *tokens_out = tokenize_psct(slice);
    } else {
        tokens_out.reserve(raw_slice.len());
        for t in raw_slice {
            tokens_out.push(SpannedToken {
                tok: t.tok,
                slice: t.slice,
                span: Span::new(t.span.start - base, t.span.end - base),
                in_paren: t.in_paren,
            });
        }
    }

    let slice_bytes = slice.as_bytes();
    let needs_protection_map = tokens_out.iter().any(|t| {
        if t.tok == Token::Quoted {
            is_replacement_effect_quote(slice_bytes, t.span.start)
        } else {
            t.slice.as_bytes().contains(&b'"')
        }
    });

    if needs_protection_map {
        let map = ProtectionMap::build(slice);
        quotes_out.extend_from_slice(map.quoted_regions());
    } else {
        for t in tokens_out.iter() {
            if t.tok == Token::Quoted && t.span.len() >= 2 {
                quotes_out.push(QuotedRegion {
                    outer: t.span,
                    inner: Span::new(t.span.start + 1, t.span.end - 1),
                });
            }
        }
    }
}

const MAX_CLAUSE_WORDS: usize = 192;

/// Zero-allocation stack view over a clause's `SpannedToken` slice for AST semantic analysis.
/// Uses `MaybeUninit` so only the `words_len` active slots are written (avoiding 3 KB stack zeroing),
/// and treats `Token::Quoted` (`"..."`) as an opaque `"\""` atom so words inside quoted card/archetype
/// names never cause false-positive grammatical matches.
pub struct ClauseTokenView<'a> {
    pub tokens: &'a [SpannedToken<'a>],
    words_buf: [std::mem::MaybeUninit<&'a str>; MAX_CLAUSE_WORDS],
    words_len: usize,
}

impl<'a> ClauseTokenView<'a> {
    #[inline]
    pub fn from_tokens(tokens: &'a [SpannedToken<'a>]) -> Self {
        Self::build_view(tokens, false)
    }

    #[inline]
    pub fn from_tokens_with_parens(tokens: &'a [SpannedToken<'a>]) -> Self {
        Self::build_view(tokens, true)
    }

    fn build_view(tokens: &'a [SpannedToken<'a>], include_parens: bool) -> Self {
        // Uninitialized stack array avoids zeroing 3,072 bytes on every clause view construction.
        let mut words_buf: [std::mem::MaybeUninit<&'a str>; MAX_CLAUSE_WORDS] =
            unsafe { std::mem::MaybeUninit::uninit().assume_init() };
        let mut words_len = 0usize;

        let all_in_paren = include_parens
            || tokens.iter().all(|t| {
                t.in_paren
                    || matches!(
                        t.tok,
                        Token::LParen | Token::RParen | Token::Period | Token::Star
                    )
            });

        let mut push_word = |w: &'a str| {
            if w.is_empty() {
                return;
            }
            if w.eq_ignore_ascii_case("ed") && words_len > 0 {
                let prev = unsafe { words_buf[words_len - 1].assume_init() };
                if prev.eq_ignore_ascii_case("summon") {
                    words_buf[words_len - 1].write("summoned");
                    return;
                }
            }
            if w.eq_ignore_ascii_case("ing") && words_len > 0 {
                let prev = unsafe { words_buf[words_len - 1].assume_init() };
                if prev.eq_ignore_ascii_case("summon") {
                    words_buf[words_len - 1].write("summoning");
                    return;
                }
            }
            if words_len < MAX_CLAUSE_WORDS {
                words_buf[words_len].write(w);
                words_len += 1;
            }
        };

        for t in tokens {
            if t.in_paren && !all_in_paren && t.tok != Token::QuickEffectMarker {
                continue;
            }
            match t.tok {
                Token::LParen
                | Token::RParen
                | Token::Colon
                | Token::Semicolon
                | Token::Period
                | Token::Bullet
                | Token::Divider
                | Token::Star
                | Token::Question
                | Token::Plus => {}
                Token::Comma => push_word(","),
                Token::Quoted => push_word("\""),
                Token::QuickEffectMarker => {
                    push_word("quick");
                    push_word("effect");
                }
                Token::Conjunction(_) => {
                    push_word(",");
                    for w in t.slice.split(|c: char| c.is_ascii_whitespace() || c == ',') {
                        push_word(w);
                    }
                }
                Token::AndOr => push_word("and/or"),
                _ => {
                    for w in t.slice.split(|c: char| c.is_ascii_whitespace() || c == '/') {
                        let cleaned = w.trim_matches([',', '.', ';', ':']);
                        push_word(cleaned);
                    }
                }
            }
        }

        Self {
            tokens,
            words_buf,
            words_len,
        }
    }

    #[inline]
    pub fn words(&self) -> &[&'a str] {
        unsafe {
            std::slice::from_raw_parts(self.words_buf.as_ptr() as *const &'a str, self.words_len)
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.words_len == 0
    }

    #[inline]
    pub fn has_word(&self, expected: &str) -> bool {
        self.words().iter().any(|w| word_matches(w, expected))
    }

    #[inline]
    pub fn has_any_word(&self, list: &[&str]) -> bool {
        self.words()
            .iter()
            .any(|w| list.iter().any(|exp| word_matches(w, exp)))
    }

    #[inline]
    pub fn has_seq(&self, seq: &[&str]) -> bool {
        if seq.is_empty() || self.words_len < seq.len() {
            return false;
        }
        self.words().windows(seq.len()).any(|win| {
            win.iter()
                .zip(seq.iter())
                .all(|(actual, exp)| word_matches(actual, exp))
        })
    }

    #[inline]
    pub fn has_any_seq(&self, seqs: &[&[&str]]) -> bool {
        seqs.iter().any(|s| self.has_seq(s))
    }

    #[inline]
    pub fn starts_with_seq(&self, seq: &[&str]) -> bool {
        if seq.is_empty() || self.words_len < seq.len() {
            return false;
        }
        self.words()[..seq.len()]
            .iter()
            .zip(seq.iter())
            .all(|(actual, exp)| word_matches(actual, exp))
    }

    /// Checks if the clause starts with `seq` after skipping an optional leading `"Once per turn,"`.
    pub fn starts_with_after_opt(&self, seq: &[&str]) -> bool {
        let words = self.words();
        let offset = if words.len() >= 4
            && word_matches(words[0], "once")
            && word_matches(words[1], "per")
            && word_matches(words[2], "turn")
            && words[3] == ","
        {
            4
        } else if words.len() >= 3
            && word_matches(words[0], "once")
            && word_matches(words[1], "per")
            && word_matches(words[2], "turn")
        {
            3
        } else {
            0
        };
        let rem = &words[offset..];
        if seq.is_empty() || rem.len() < seq.len() {
            return false;
        }
        rem[..seq.len()]
            .iter()
            .zip(seq.iter())
            .all(|(actual, exp)| word_matches(actual, exp))
    }

    #[inline]
    pub fn has_zone(&self, zone: DuelZone) -> bool {
        self.tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::Zone(zone))
    }

    #[inline]
    pub fn has_any_zone(&self, zones: &[DuelZone]) -> bool {
        self.tokens
            .iter()
            .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(z) if zones.contains(&z)))
    }

    #[inline]
    pub fn has_verb(&self, verb: ActionVerbToken) -> bool {
        self.tokens.iter().enumerate().any(|(idx, t)| {
            !t.in_paren
                && match verb {
                    ActionVerbToken::Tribute => is_active_tribute_verb_at(self.tokens, idx),
                    ActionVerbToken::SpecialSummon
                    | ActionVerbToken::ExtraSummon
                    | ActionVerbToken::NormalSummon => {
                        t.tok == Token::ActionVerb(verb)
                            && !crate::query::contains_ignore_ascii_case(t.slice, "summoned")
                            && !crate::query::contains_ignore_ascii_case(t.slice, "summoning")
                    }
                    _ => t.tok == Token::ActionVerb(verb),
                }
        })
    }

    #[inline]
    pub fn has_counter_noun(&self) -> bool {
        self.tokens.iter().any(|t| {
            if t.in_paren {
                return false;
            }
            if t.tok == Token::SubType(SubTypeToken::Counter) {
                return true;
            }
            if t.is_any_word(&["counter", "counters"]) {
                return true;
            }
            let s = if t.tok == Token::Quoted {
                t.unquoted_inner().trim()
            } else {
                t.slice
            };
            let b = s.as_bytes();
            (b.len() > 8
                && (b[b.len() - 8..].eq_ignore_ascii_case(b"-counter")
                    || b[b.len() - 8..].eq_ignore_ascii_case(b" counter")))
                || (b.len() > 9
                    && (b[b.len() - 9..].eq_ignore_ascii_case(b"-counters")
                        || b[b.len() - 9..].eq_ignore_ascii_case(b" counters")))
                || (b.len() > 11
                    && (b[b.len() - 11..].eq_ignore_ascii_case(b"-counter(s)")
                        || b[b.len() - 11..].eq_ignore_ascii_case(b" counter(s)")))
        })
    }

    #[inline]
    pub fn has_head(&self, head: HeadCategory) -> bool {
        self.tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::HeadCategory(head))
    }

    #[inline]
    pub fn has_self_ref(&self) -> bool {
        has_self_ref(self.tokens)
    }

    #[inline]
    pub fn has_unqualified_card_or_effect(&self) -> bool {
        self.has_any_seq(&[
            &["a", "card", "or", "effect"],
            &["any", "card", "or", "effect"],
            &["cards", "or", "effects"],
            &["other", "card", "or", "effect"],
            &["effect", "of", "a", "card"],
            &["effects", "of", "a", "card"],
            &["effects", "of", "cards"],
            &["activated", "card", "effects"],
            &["activated", "card", "effect"],
            &["opponent's", "card", "effects"],
            &["opponent's", "card", "effect"],
        ])
    }
}

/// Formats a normalized clause label from a raw clause slice for AST display without character truncation.
pub fn format_clause_summary_label(raw: &str, _max_chars: usize) -> String {
    let trimmed = raw.trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix("You can ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("you can ") {
        rest
    } else {
        trimmed
    };
    let clean = stripped.trim().trim_end_matches(['.', ';', ':']);
    if clean.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(clean.len());
    let mut prev_space = false;
    for ch in clean.chars() {
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        prev_space = false;
        out.push(ch);
    }
    let trimmed_end = out.trim_end().len();
    out.truncate(trimmed_end);
    if let Some(first) = out.chars().next() {
        if first.is_ascii_lowercase() {
            if let Some(b) = unsafe { out.as_bytes_mut().first_mut() } {
                *b = b.to_ascii_uppercase();
            }
        }
    }
    out
}

/// Tokenizes `input` into a `Vec<SpannedToken>` using the `logos` DFA, annotating each token
/// with its byte `Span` and whether it lies inside parentheses `(...)`.
pub fn tokenize_psct(input: &str) -> Vec<SpannedToken<'_>> {
    let mut out = Vec::with_capacity(input.len() / 5 + 1);
    let mut lex = Token::lexer(input);
    let mut paren_depth = 0usize;

    while let Some(res) = lex.next() {
        let range = lex.span();
        let span = Span::new(range.start, range.end);
        let slice = &input[range];
        match res {
            Ok(Token::LParen) => {
                out.push(SpannedToken {
                    tok: Token::LParen,
                    slice,
                    span,
                    in_paren: paren_depth > 0,
                });
                paren_depth = paren_depth.saturating_add(1);
            }
            Ok(Token::RParen) => {
                paren_depth = paren_depth.saturating_sub(1);
                out.push(SpannedToken {
                    tok: Token::RParen,
                    slice,
                    span,
                    in_paren: paren_depth > 0,
                });
            }
            Ok(mut tok) => {
                if tok == Token::Word && slice.eq_ignore_ascii_case("mentioned") {
                    tok = Token::MentionsMarker;
                }
                out.push(SpannedToken {
                    tok,
                    slice,
                    span,
                    in_paren: paren_depth > 0,
                });
            }
            Err(()) => {
                out.push(SpannedToken {
                    tok: Token::Word,
                    slice,
                    span,
                    in_paren: paren_depth > 0,
                });
            }
        }
    }
    out
}

/// Span-based protection map for a string slice.
/// Any byte inside `"..."` or `(...)` is marked protected so top-level splitters
/// (`.`, `:`, `;`, conjunctions) never split inside card/archetype names or reminder text.
/// Stores compact `Span` ranges rather than per-byte `Vec<bool>` arrays, performing zero heap
/// allocations when no quotes or parentheses are present.
#[derive(Debug, Clone, Default)]
pub struct ProtectionMap {
    paren_spans: Vec<Span>,
    quoted_spans: Vec<QuotedRegion>,
}

/// A matched `"..."` region within the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotedRegion {
    /// Span including the surrounding double quotes `"..."`.
    pub outer: Span,
    /// Span strictly inside the double quotes.
    pub inner: Span,
}

impl ProtectionMap {
    /// Builds a protection map over `text` (or a slice of `text`).
    /// Unclosed quotes or parentheses on a line gracefully fall back to literal characters.
    pub fn build(text: &str) -> Self {
        let len = text.len();
        let bytes = text.as_bytes();
        let mut paren_spans = Vec::new();
        let mut quoted_spans = Vec::new();

        let mut i = 0;
        while i < len {
            match bytes[i] {
                b'"' => {
                    if let Some(close) = find_closing_quote(bytes, i + 1) {
                        if is_replacement_effect_quote(bytes, i) {
                            let before_len = quoted_spans.len();
                            let mut j = i + 1;
                            while j < close {
                                if bytes[j] == b'"' {
                                    if let Some(q_close) =
                                        find_closing_quote_bounded(bytes, j + 1, close)
                                    {
                                        quoted_spans.push(QuotedRegion {
                                            outer: Span::new(j, q_close + 1),
                                            inner: Span::new(j + 1, q_close),
                                        });
                                        j = q_close + 1;
                                        continue;
                                    }
                                }
                                j += 1;
                            }
                            if quoted_spans.len() == before_len {
                                quoted_spans.push(QuotedRegion {
                                    outer: Span::new(i, close + 1),
                                    inner: Span::new(i + 1, close),
                                });
                            }
                        } else {
                            quoted_spans.push(QuotedRegion {
                                outer: Span::new(i, close + 1),
                                inner: Span::new(i + 1, close),
                            });
                        }
                        i = close + 1;
                        continue;
                    }
                }
                b'(' => {
                    if let Some(close) = find_closing_paren(bytes, i + 1) {
                        paren_spans.push(Span::new(i, close + 1));
                        // Also record any quoted regions inside the parentheses (e.g., `(except "Frog the Jam")`)
                        let mut j = i + 1;
                        while j < close {
                            if bytes[j] == b'"' {
                                if let Some(q_close) =
                                    find_closing_quote_bounded(bytes, j + 1, close)
                                {
                                    quoted_spans.push(QuotedRegion {
                                        outer: Span::new(j, q_close + 1),
                                        inner: Span::new(j + 1, q_close),
                                    });
                                    j = q_close + 1;
                                    continue;
                                }
                            }
                            j += 1;
                        }
                        i = close + 1;
                        continue;
                    }
                }
                _ => {}
            }
            i += 1;
        }

        Self {
            paren_spans,
            quoted_spans,
        }
    }

    /// Returns true if byte offset `idx` (relative to the slice passed to `build`)
    /// is inside a quoted string `"..."` or parenthesized group `(...)`.
    #[inline]
    pub fn is_protected(&self, idx: usize) -> bool {
        self.is_in_quote(idx) || self.is_in_paren(idx)
    }

    /// Returns true if byte offset `idx` is inside a quoted string `"..."`.
    #[inline]
    pub fn is_in_quote(&self, idx: usize) -> bool {
        self.quoted_spans
            .iter()
            .any(|q| idx >= q.outer.start && idx < q.outer.end)
    }

    /// Returns true if byte offset `idx` is inside parentheses `(...)`.
    #[inline]
    pub fn is_in_paren(&self, idx: usize) -> bool {
        self.paren_spans
            .iter()
            .any(|p| idx >= p.start && idx < p.end)
    }

    /// Returns all matched `"..."` regions in order of appearance.
    #[inline]
    pub fn quoted_regions(&self) -> &[QuotedRegion] {
        &self.quoted_spans
    }
}

#[inline]
fn prev_ascii_word(bytes: &[u8], mut end: usize) -> (&[u8], usize) {
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let word_end = end;
    while end > 0 {
        let b = bytes[end - 1];
        if b.is_ascii_whitespace()
            || matches!(
                b,
                b':' | b';' | b'.' | b',' | b'(' | b')' | b'"' | b'?' | b'*' | b'/'
            )
        {
            break;
        }
        end -= 1;
    }
    (&bytes[end..word_end], end)
}

pub(crate) fn is_replacement_effect_quote(bytes: &[u8], quote_pos: usize) -> bool {
    let mut pos = quote_pos.min(bytes.len());
    while pos > 0 && bytes[pos - 1].is_ascii_whitespace() {
        pos -= 1;
    }
    if pos == 0 {
        return false;
    }

    if bytes[pos - 1] == b',' {
        let (w, _) = prev_ascii_word(bytes, pos - 1);
        return w.eq_ignore_ascii_case(b"effect");
    }
    if bytes[pos - 1] == b':' {
        let (w, _) = prev_ascii_word(bytes, pos - 1);
        return w.eq_ignore_ascii_case(b"heads") || w.eq_ignore_ascii_case(b"tails");
    }

    let (last_word, last_start) = prev_ascii_word(bytes, pos);
    if last_word.eq_ignore_ascii_case(b"effect") {
        let (prev_word, _) = prev_ascii_word(bytes, last_start);
        return prev_word.eq_ignore_ascii_case(b"card's");
    }

    if last_word.eq_ignore_ascii_case(b"becomes") || last_word.eq_ignore_ascii_case(b"become") {
        let mut before_becomes = last_start;
        while before_becomes > 0 && bytes[before_becomes - 1].is_ascii_whitespace() {
            before_becomes -= 1;
        }
        if before_becomes > 0 && bytes[before_becomes - 1] == b'"' {
            return true;
        }
        let bound = quote_pos.saturating_sub(80);
        let mut cur = before_becomes;
        let mut paren_depth = 0usize;
        while cur > bound {
            let b = bytes[cur - 1];
            if b == b')' {
                paren_depth += 1;
                cur -= 1;
                continue;
            }
            if b == b'(' {
                paren_depth = paren_depth.saturating_sub(1);
                cur -= 1;
                continue;
            }
            if paren_depth == 0 && matches!(b, b':' | b';' | b'.' | b'\n') {
                break;
            }
            if b.is_ascii_alphabetic() {
                let w_end = cur;
                while cur > bound
                    && (bytes[cur - 1].is_ascii_alphanumeric()
                        || bytes[cur - 1] == b'\''
                        || bytes[cur - 1] == b'-')
                {
                    cur -= 1;
                }
                if paren_depth == 0 {
                    let w = &bytes[cur..w_end];
                    if w.eq_ignore_ascii_case(b"effect") || w.eq_ignore_ascii_case(b"effects") {
                        return true;
                    }
                }
                continue;
            }
            cur -= 1;
        }
    }

    false
}

fn find_closing_quote(bytes: &[u8], start: usize) -> Option<usize> {
    find_closing_quote_bounded(bytes, start, bytes.len())
}

pub(crate) fn find_closing_quote_bounded(
    bytes: &[u8],
    start: usize,
    limit: usize,
) -> Option<usize> {
    let max_end = limit.min(bytes.len());
    let mut line_end = start;
    while line_end < max_end && bytes[line_end] != b'\n' && bytes[line_end] != b'\r' {
        line_end += 1;
    }

    // 1. Doubled opening quote `""A Case for K9""` or `""Infernoble Arms - Almace""`:
    //    `start` is the index of the second `"`. Advance to the matching closing `""`.
    if start < line_end && bytes[start] == b'"' {
        let mut k = start + 1;
        while k + 1 < line_end {
            if bytes[k] == b'"' && bytes[k + 1] == b'"' {
                return Some(k + 1);
            }
            k += 1;
        }
    }

    let mut eff: Option<bool> = None;
    let mut depth = 1usize;
    let mut i = start;
    while i < line_end {
        if bytes[i] == b'"' {
            let rem_quotes = bytes[i + 1..line_end]
                .iter()
                .filter(|&&b| b == b'"')
                .count();
            let preceded_by_space_or_start =
                i == start || bytes[i - 1] == b' ' || bytes[i - 1] == b'-';
            let followed_by_word =
                i + 1 < line_end && bytes[i + 1] != b'"' && !bytes[i + 1].is_ascii_whitespace();
            if depth == 1
                && preceded_by_space_or_start
                && followed_by_word
                && rem_quotes >= 2
                && (is_embedded_card_nickname_quote(bytes, i, line_end)
                    || *eff.get_or_insert_with(|| {
                        start > 0 && is_replacement_effect_quote(bytes, start - 1)
                    }))
            {
                depth += 1;
            } else {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Checks whether a `"` at `open_idx` (preceded by a space inside an open quote) is an embedded
/// card-name nickname quote such as `"Therion "King" Regulus"`, `"Gigantic "Champion" Sargas"`,
/// `"Maxx "C""`, `"K9-17 "Ripper""`, or `"Deftero Enneacraft - "alazoneIA""`.
fn is_embedded_card_nickname_quote(bytes: &[u8], open_idx: usize, line_end: usize) -> bool {
    let mut close_nick = open_idx + 1;
    while close_nick < line_end && bytes[close_nick] != b'"' {
        if matches!(bytes[close_nick], b';' | b':') {
            return false;
        }
        close_nick += 1;
    }
    if close_nick >= line_end {
        return false;
    }

    // Case A: The nickname quote is at the very end of the card name, so it closes with `""`
    // (e.g., `"Maxx "C""`, `"Retaliating "C""`, `"K9-17 "Ripper""`, `"Deftero Enneacraft - "alazoneIA""`,
    // `"Layer 19 "Sudden Incursion! Super Quantum Black!!""`).
    if close_nick + 1 < line_end && bytes[close_nick + 1] == b'"' {
        return true;
    }

    if (close_nick - open_idx) > 24 {
        return false;
    }

    // Case B: The nickname is in the middle of the card name (e.g., `"Therion "King" Regulus"`
    // or `"Gigantic "Champion" Sargas"`), followed by a space and the rest of the card name before `"`.
    if close_nick + 2 < line_end && bytes[close_nick + 1] == b' ' {
        let mut outer_close = close_nick + 2;
        while outer_close < line_end && bytes[outer_close] != b'"' {
            if matches!(bytes[outer_close], b',' | b';' | b':' | b'.') {
                return false;
            }
            outer_close += 1;
        }
        if outer_close < line_end && (outer_close - close_nick) <= 28 {
            let tail = String::from_utf8_lossy(&bytes[close_nick + 2..outer_close]);
            let first_word = tail.split_whitespace().next().unwrap_or("");
            // Must start with an uppercase letter (part of the proper card name), not a lowercase PSCT keyword
            return first_word
                .chars()
                .next()
                .map(|c| c.is_ascii_uppercase())
                .unwrap_or(false);
        }
    }

    false
}

fn find_closing_paren(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' | b'\r' => return None,
            b'"' => {
                if let Some(q_close) = find_closing_quote(bytes, i + 1) {
                    i = q_close + 1;
                    continue;
                }
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Finds the first top-level (unprotected) occurrence of `needle_byte` (such as `b':'` or `b';'`)
/// within `slice`, returning its byte offset relative to `slice`.
pub fn find_top_level_byte(slice: &str, map: &ProtectionMap, needle_byte: u8) -> Option<usize> {
    let bytes = slice.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == needle_byte && !map.is_protected(idx) {
            return Some(idx);
        }
    }
    None
}

/// Splits `slice` into leading whitespace, trimmed content, and trailing whitespace spans,
/// all with offsets adjusted by `base_offset`.
pub fn split_outer_trivia(slice: &str, base_offset: usize) -> (Span, Span, Span) {
    let total_len = slice.len();
    let trimmed_start = slice.trim_start();
    let leading_len = total_len - trimmed_start.len();
    let trimmed_both = trimmed_start.trim_end();
    let content_len = trimmed_both.len();

    let lead = Span::new(base_offset, base_offset + leading_len);
    let content = Span::new(
        base_offset + leading_len,
        base_offset + leading_len + content_len,
    );
    let trail = Span::new(
        base_offset + leading_len + content_len,
        base_offset + total_len,
    );
    (lead, content, trail)
}
