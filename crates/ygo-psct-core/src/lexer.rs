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
        r"(?i),[ \t]*and[ \t]+if[ \t]+you[ \t]+do,[ \t]*",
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
        r"(?i)(specifically[ \t]+)?lists?([ \t]+the[ \t]+card)?|mentions?|named",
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
    #[regex(r"(?i)effects?[ \t]+per[ \t]+turn", priority = 16)]
    EffectPerTurn,
    #[regex(r"(?i)per[ \t]+turn", priority = 15)]
    PerTurn,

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

    #[regex(r"(?i)atk", |_| StatKind::Atk, priority = 10)]
    #[regex(r"(?i)def", |_| StatKind::Def, priority = 10)]
    StatKw(StatKind),

    #[regex(r"(?i)up[ \t]+to", priority = 14)]
    UpToKw,
    #[regex(r"(?i)all", priority = 8)]
    AllKw,
    #[regex(r"[0-9]+\+", |lex| lex.slice().trim_end_matches('+').parse::<u8>().ok(), priority = 11)]
    CountPlus(u8),
    #[regex(r"[0-9]+", |lex| lex.slice().parse::<u32>().ok(), priority = 9)]
    Number(u32),

    // --- Monster Attributes ---
    #[regex(r"(?i)non-light", |_| Attribute::LIGHT, priority = 15)]
    #[regex(r"(?i)non-dark", |_| Attribute::DARK, priority = 15)]
    #[regex(r"(?i)non-earth", |_| Attribute::EARTH, priority = 15)]
    #[regex(r"(?i)non-water", |_| Attribute::WATER, priority = 15)]
    #[regex(r"(?i)non-fire", |_| Attribute::FIRE, priority = 15)]
    #[regex(r"(?i)non-wind", |_| Attribute::WIND, priority = 15)]
    #[regex(r"(?i)non-divine", |_| Attribute::DIVINE, priority = 15)]
    NonAttribute(Attribute),

    #[regex(r"(?i)light", |_| Attribute::LIGHT, priority = 10)]
    #[regex(r"(?i)dark", |_| Attribute::DARK, priority = 10)]
    #[regex(r"(?i)earth", |_| Attribute::EARTH, priority = 10)]
    #[regex(r"(?i)water", |_| Attribute::WATER, priority = 10)]
    #[regex(r"(?i)fire", |_| Attribute::FIRE, priority = 10)]
    #[regex(r"(?i)wind", |_| Attribute::WIND, priority = 10)]
    #[regex(r"(?i)divine", |_| Attribute::DIVINE, priority = 10)]
    Attribute(Attribute),

    // --- Monster Races / Types (with optional legacy `-Type` suffix) ---
    #[regex(r"(?i)non-spellcaster(-type)?", |_| Race::SPELLCASTER, priority = 15)]
    #[regex(r"(?i)non-dragon(-type)?", |_| Race::DRAGON, priority = 15)]
    #[regex(r"(?i)non-warrior(-type)?", |_| Race::WARRIOR, priority = 15)]
    #[regex(r"(?i)non-fiend(-type)?", |_| Race::FIEND, priority = 15)]
    #[regex(r"(?i)non-fairy(-type)?", |_| Race::FAIRY, priority = 15)]
    #[regex(r"(?i)non-zombie(-type)?", |_| Race::ZOMBIE, priority = 15)]
    #[regex(r"(?i)non-machine(-type)?", |_| Race::MACHINE, priority = 15)]
    #[regex(r"(?i)non-cyberse(-type)?", |_| Race::CYBERSE, priority = 15)]
    #[regex(r"(?i)non-winged[ \t]+beast(-type)?", |_| Race::WINGEDBEAST, priority = 16)]
    #[regex(r"(?i)non-beast-warrior(-type)?", |_| Race::BEASTWARRIOR, priority = 16)]
    #[regex(r"(?i)non-sea[ \t]+serpent(-type)?", |_| Race::SEASERPENT, priority = 16)]
    #[regex(r"(?i)non-divine-beast(-type)?", |_| Race::DIVINE, priority = 16)]
    #[regex(r"(?i)non-creator[ \t]+god(-type)?", |_| Race::CREATORGOD, priority = 16)]
    #[regex(r"(?i)non-dinosaur(-type)?", |_| Race::DINOSAUR, priority = 15)]
    #[regex(r"(?i)non-psychic(-type)?", |_| Race::PSYCHIC, priority = 15)]
    #[regex(r"(?i)non-wyrm(-type)?", |_| Race::WYRM, priority = 15)]
    #[regex(r"(?i)non-illusion(-type)?", |_| Race::ILLUSION, priority = 15)]
    #[regex(r"(?i)non-thunder(-type)?", |_| Race::THUNDER, priority = 15)]
    #[regex(r"(?i)non-plant(-type)?", |_| Race::PLANT, priority = 15)]
    #[regex(r"(?i)non-insect(-type)?", |_| Race::INSECT, priority = 15)]
    #[regex(r"(?i)non-aqua(-type)?", |_| Race::AQUA, priority = 15)]
    #[regex(r"(?i)non-pyro(-type)?", |_| Race::PYRO, priority = 15)]
    #[regex(r"(?i)non-rock(-type)?", |_| Race::ROCK, priority = 15)]
    #[regex(r"(?i)non-reptile(-type)?", |_| Race::REPTILE, priority = 15)]
    #[regex(r"(?i)non-fish(-type)?", |_| Race::FISH, priority = 15)]
    #[regex(r"(?i)non-beast(-type)?", |_| Race::BEAST, priority = 15)]
    NonRace(Race),

    #[regex(r"(?i)spellcaster(-type)?", |_| Race::SPELLCASTER, priority = 11)]
    #[regex(r"(?i)dragon(-type)?", |_| Race::DRAGON, priority = 11)]
    #[regex(r"(?i)warrior(-type)?", |_| Race::WARRIOR, priority = 11)]
    #[regex(r"(?i)fiend(-type)?", |_| Race::FIEND, priority = 11)]
    #[regex(r"(?i)fairy(-type)?", |_| Race::FAIRY, priority = 11)]
    #[regex(r"(?i)zombie(-type)?", |_| Race::ZOMBIE, priority = 11)]
    #[regex(r"(?i)machine(-type)?", |_| Race::MACHINE, priority = 11)]
    #[regex(r"(?i)cyberse(-type)?", |_| Race::CYBERSE, priority = 11)]
    #[regex(r"(?i)winged[ \t]+beast(-type)?", |_| Race::WINGEDBEAST, priority = 14)]
    #[regex(r"(?i)beast-warrior(-type)?", |_| Race::BEASTWARRIOR, priority = 14)]
    #[regex(r"(?i)sea[ \t]+serpent(-type)?", |_| Race::SEASERPENT, priority = 14)]
    #[regex(r"(?i)divine-beast(-type)?", |_| Race::DIVINE, priority = 14)]
    #[regex(r"(?i)creator[ \t]+god(-type)?", |_| Race::CREATORGOD, priority = 14)]
    #[regex(r"(?i)dinosaur(-type)?", |_| Race::DINOSAUR, priority = 11)]
    #[regex(r"(?i)psychic(-type)?", |_| Race::PSYCHIC, priority = 11)]
    #[regex(r"(?i)wyrm(-type)?", |_| Race::WYRM, priority = 11)]
    #[regex(r"(?i)illusion(-type)?", |_| Race::ILLUSION, priority = 11)]
    #[regex(r"(?i)thunder(-type)?", |_| Race::THUNDER, priority = 11)]
    #[regex(r"(?i)plant(-type)?", |_| Race::PLANT, priority = 11)]
    #[regex(r"(?i)insect(-type)?", |_| Race::INSECT, priority = 11)]
    #[regex(r"(?i)aqua(-type)?", |_| Race::AQUA, priority = 11)]
    #[regex(r"(?i)pyro(-type)?", |_| Race::PYRO, priority = 11)]
    #[regex(r"(?i)rock(-type)?", |_| Race::ROCK, priority = 11)]
    #[regex(r"(?i)reptile(-type)?", |_| Race::REPTILE, priority = 11)]
    #[regex(r"(?i)fish(-type)?", |_| Race::FISH, priority = 11)]
    #[regex(r"(?i)beast(-type)?", |_| Race::BEAST, priority = 11)]
    Race(Race),

    // --- Card Sub-Types ---
    #[regex(r"(?i)non-fusion", |_| SubTypeToken::Fusion, priority = 15)]
    #[regex(r"(?i)non-synchro", |_| SubTypeToken::Synchro, priority = 15)]
    #[regex(r"(?i)non-xyz", |_| SubTypeToken::Xyz, priority = 15)]
    #[regex(r"(?i)non-link", |_| SubTypeToken::Link, priority = 15)]
    #[regex(r"(?i)non-pendulum", |_| SubTypeToken::Pendulum, priority = 15)]
    #[regex(r"(?i)non-ritual", |_| SubTypeToken::Ritual, priority = 15)]
    #[regex(r"(?i)non-normal", |_| SubTypeToken::Normal, priority = 15)]
    #[regex(r"(?i)non-effect", |_| SubTypeToken::Effect, priority = 15)]
    #[regex(r"(?i)non-spirit", |_| SubTypeToken::Spirit, priority = 15)]
    #[regex(r"(?i)non-gemini", |_| SubTypeToken::Gemini, priority = 15)]
    #[regex(r"(?i)non-union", |_| SubTypeToken::Union, priority = 15)]
    #[regex(r"(?i)non-flip", |_| SubTypeToken::Flip, priority = 15)]
    #[regex(r"(?i)non-toon", |_| SubTypeToken::Toon, priority = 15)]
    #[regex(r"(?i)non-quick-play", |_| SubTypeToken::QuickPlay, priority = 16)]
    #[regex(r"(?i)non-continuous", |_| SubTypeToken::Continuous, priority = 15)]
    #[regex(r"(?i)non-equip", |_| SubTypeToken::Equip, priority = 15)]
    #[regex(r"(?i)non-field", |_| SubTypeToken::Field, priority = 15)]
    #[regex(r"(?i)non-counter", |_| SubTypeToken::Counter, priority = 15)]
    NonSubType(SubTypeToken),

    #[regex(r"(?i)fusion", |_| SubTypeToken::Fusion, priority = 10)]
    #[regex(r"(?i)synchro", |_| SubTypeToken::Synchro, priority = 10)]
    #[regex(r"(?i)xyz", |_| SubTypeToken::Xyz, priority = 10)]
    #[regex(r"(?i)link", |_| SubTypeToken::Link, priority = 10)]
    #[regex(r"(?i)pendulum", |_| SubTypeToken::Pendulum, priority = 10)]
    #[regex(r"(?i)ritual", |_| SubTypeToken::Ritual, priority = 10)]
    #[regex(r"(?i)normal", |_| SubTypeToken::Normal, priority = 10)]
    #[regex(r"(?i)effect", |_| SubTypeToken::Effect, priority = 10)]
    #[regex(r"(?i)spirit", |_| SubTypeToken::Spirit, priority = 10)]
    #[regex(r"(?i)gemini", |_| SubTypeToken::Gemini, priority = 10)]
    #[regex(r"(?i)union", |_| SubTypeToken::Union, priority = 10)]
    #[regex(r"(?i)flip", |_| SubTypeToken::Flip, priority = 10)]
    #[regex(r"(?i)toon", |_| SubTypeToken::Toon, priority = 10)]
    #[regex(r"(?i)quick-play", |_| SubTypeToken::QuickPlay, priority = 12)]
    #[regex(r"(?i)continuous", |_| SubTypeToken::Continuous, priority = 10)]
    #[regex(r"(?i)equip", |_| SubTypeToken::Equip, priority = 10)]
    #[regex(r"(?i)field", |_| SubTypeToken::Field, priority = 10)]
    #[regex(r"(?i)counter", |_| SubTypeToken::Counter, priority = 10)]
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

    // --- Duel Zones ---
    #[regex(r"(?i)extra[ \t]+deck", |_| DuelZone::ExtraDeck, priority = 16)]
    #[regex(
        r"(?i)spells?[ \t]*(&|and)[ \t]*traps?[ \t]+zones?|spell/trap[ \t]+zones?|pendulum[ \t]+zones?",
        |_| DuelZone::SpellTrapZone,
        priority = 16
    )]
    #[regex(r"(?i)monster[ \t]+zones?", |_| DuelZone::MonsterZone, priority = 16)]
    #[regex(r"(?i)field[ \t]+zones?", |_| DuelZone::Field, priority = 16)]
    #[regex(r"(?i)hands?", |_| DuelZone::Hand, priority = 10)]
    #[regex(r"(?i)decks?", |_| DuelZone::Deck, priority = 10)]
    #[regex(r"(?i)gys?|graveyards?", |_| DuelZone::GY, priority = 10)]
    #[regex(r"(?i)banishment|banished", |_| DuelZone::Banished, priority = 10)]
    Zone(DuelZone),

    // --- Action Verbs ---
    #[regex(
        r"(?i)(fusion|synchro|xyz|link)[ \t]+summons?",
        |_| ActionVerbToken::ExtraSummon,
        priority = 18
    )]
    #[regex(
        r"(?i)(special|ritual|pendulum)[ \t]+summons?",
        |_| ActionVerbToken::SpecialSummon,
        priority = 18
    )]
    #[regex(
        r"(?i)normal[ \t]+summons?(/sets?)?",
        |_| ActionVerbToken::NormalSummon,
        priority = 18
    )]
    #[regex(r"(?i)targets?", |_| ActionVerbToken::Target, priority = 11)]
    #[regex(r"(?i)discards?", |_| ActionVerbToken::Discard, priority = 11)]
    #[regex(r"(?i)draws?", |_| ActionVerbToken::Draw, priority = 11)]
    #[regex(r"(?i)detach(es)?", |_| ActionVerbToken::Detach, priority = 11)]
    #[regex(r"(?i)tributing", |_| ActionVerbToken::Tribute, priority = 11)]
    #[regex(r"(?i)banish(es)?", |_| ActionVerbToken::Banish, priority = 11)]
    #[regex(r"(?i)sends?|sending", |_| ActionVerbToken::Send, priority = 11)]
    #[regex(r"(?i)places?|placing", |_| ActionVerbToken::Place, priority = 11)]
    #[regex(r"(?i)adds?", |_| ActionVerbToken::Add, priority = 11)]
    #[regex(r"(?i)destroys?", |_| ActionVerbToken::Destroy, priority = 11)]
    #[regex(r"(?i)returns?|returning", |_| ActionVerbToken::Return, priority = 11)]
    #[regex(r"(?i)shuffles?|shuffling", |_| ActionVerbToken::Shuffle, priority = 11)]
    #[regex(r"(?i)sets?", |_| ActionVerbToken::Set, priority = 11)]
    #[regex(r"(?i)attach(es)?", |_| ActionVerbToken::Attach, priority = 11)]
    #[regex(r"(?i)negates?", |_| ActionVerbToken::Negate, priority = 11)]
    #[regex(r"(?i)pays?|paying", |_| ActionVerbToken::Pay, priority = 11)]
    #[regex(r"(?i)gains|loses", |_| ActionVerbToken::ChangeStat, priority = 11)]
    ActionVerb(ActionVerbToken),

    // --- Catch-all Word ---
    #[regex(r#"[^\s:;.,/+()●"?*]+"#, priority = 1)]
    Word,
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

/// Per-byte protection flags for a string slice.
/// Any byte inside `"..."` or `(...)` is marked protected so top-level splitters
/// (`.`, `:`, `;`, conjunctions) never split inside card/archetype names or reminder text.
#[derive(Debug, Clone)]
pub struct ProtectionMap {
    in_quote: Vec<bool>,
    in_paren: Vec<bool>,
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
        let mut in_quote = vec![false; len];
        let mut in_paren = vec![false; len];
        let mut quoted_spans = Vec::new();

        let mut i = 0;
        while i < len {
            match bytes[i] {
                b'"' => {
                    if let Some(close) = find_closing_quote(bytes, i + 1) {
                        for flag in &mut in_quote[i..=close] {
                            *flag = true;
                        }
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
                        for flag in &mut in_paren[i..=close] {
                            *flag = true;
                        }
                        // Also record any quoted regions inside the parentheses (e.g., `(except "Frog the Jam")`)
                        let mut j = i + 1;
                        while j < close {
                            if bytes[j] == b'"' {
                                if let Some(q_close) =
                                    find_closing_quote_bounded(bytes, j + 1, close)
                                {
                                    for flag in &mut in_quote[j..=q_close] {
                                        *flag = true;
                                    }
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
            in_quote,
            in_paren,
            quoted_spans,
        }
    }

    /// Returns true if byte offset `idx` (relative to the slice passed to `build`)
    /// is inside a quoted string `"..."` or parenthesized group `(...)`.
    #[inline]
    pub fn is_protected(&self, idx: usize) -> bool {
        self.in_quote.get(idx).copied().unwrap_or(false)
            || self.in_paren.get(idx).copied().unwrap_or(false)
    }

    /// Returns true if byte offset `idx` is inside a quoted string `"..."`.
    #[inline]
    pub fn is_in_quote(&self, idx: usize) -> bool {
        self.in_quote.get(idx).copied().unwrap_or(false)
    }

    /// Returns true if byte offset `idx` is inside parentheses `(...)`.
    #[inline]
    pub fn is_in_paren(&self, idx: usize) -> bool {
        self.in_paren.get(idx).copied().unwrap_or(false)
    }

    /// Returns all matched `"..."` regions in order of appearance.
    #[inline]
    pub fn quoted_regions(&self) -> &[QuotedRegion] {
        &self.quoted_spans
    }
}

pub(crate) fn is_replacement_effect_quote(bytes: &[u8], quote_pos: usize) -> bool {
    let mut start = quote_pos.saturating_sub(80);
    while start < quote_pos && (bytes[start] & 0b1100_0000) == 0b1000_0000 {
        start += 1;
    }
    let Ok(prefix) = std::str::from_utf8(&bytes[start..quote_pos]) else {
        return false;
    };
    let tokens = tokenize_psct(prefix);
    if let Some(last) = tokens.last() {
        if last.slice.eq_ignore_ascii_case("becomes") || last.slice.eq_ignore_ascii_case("become") {
            let clause_tokens = match tokens[..tokens.len() - 1].iter().rposition(|t| {
                !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon | Token::Period)
            }) {
                Some(idx) => &tokens[idx + 1..tokens.len() - 1],
                None => &tokens[..tokens.len() - 1],
            };
            if clause_tokens.iter().any(|t| {
                t.tok == Token::SubType(SubTypeToken::Effect)
                    || t.slice.eq_ignore_ascii_case("effect")
                    || t.slice.eq_ignore_ascii_case("effects")
            }) || prefix[..last.span.start].trim_end().ends_with('"')
            {
                return true;
            }
        }
    }
    match tokens.as_slice() {
        [.., prev, last] => {
            (prev.slice.eq_ignore_ascii_case("effect") && last.tok == Token::Comma)
                || (prev.slice.eq_ignore_ascii_case("card's")
                    && last.slice.eq_ignore_ascii_case("effect"))
                || ((prev.slice.eq_ignore_ascii_case("heads")
                    || prev.slice.eq_ignore_ascii_case("tails"))
                    && last.tok == Token::Colon)
        }
        _ => false,
    }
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

    let eff = start > 0 && is_replacement_effect_quote(bytes, start - 1);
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
                && (eff || is_embedded_card_nickname_quote(bytes, i, line_end))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_punctuation_inside_quotes_and_parens() {
        let text = r#"If "D.D. Crow" or "Number 39: Utopia" is in your GY (Quick Effect): Target 1 "B.E.S. Big Core"; destroy it."#;
        let map = ProtectionMap::build(text);

        // The colon in "Number 39: Utopia" must be protected
        let utopia_colon = text.find("39:").unwrap() + 2;
        assert!(map.is_protected(utopia_colon));

        // The top-level colon after (Quick Effect) must NOT be protected
        let top_colon = find_top_level_byte(text, &map, b':').unwrap();
        assert_eq!(&text[top_colon..top_colon + 1], ":");
        assert!(top_colon > utopia_colon);

        // The top-level semicolon must NOT be protected
        let top_semi = find_top_level_byte(text, &map, b';').unwrap();
        assert_eq!(&text[top_semi..top_semi + 1], ";");
    }

    #[test]
    fn logos_lexer_handles_doubled_and_embedded_card_name_quotes() {
        let k9 = r#"You can only activate 1 ""A Case for K9"" per turn."#;
        let map_k9 = ProtectionMap::build(k9);
        assert_eq!(map_k9.quoted_regions().len(), 1);
        assert_eq!(
            map_k9.quoted_regions()[0].inner.slice(k9),
            r#""A Case for K9""#
        );

        let regulus = r#"You can only use each effect of "Therion "King" Regulus" once per turn."#;
        let map_reg = ProtectionMap::build(regulus);
        assert_eq!(map_reg.quoted_regions().len(), 1);
        assert_eq!(
            map_reg.quoted_regions()[0].inner.slice(regulus),
            r#"Therion "King" Regulus"#
        );

        let maxx_c = r#"You can only use this effect of "Maxx "C"" once per turn."#;
        let map_maxx = ProtectionMap::build(maxx_c);
        assert_eq!(map_maxx.quoted_regions().len(), 1);
        assert_eq!(
            map_maxx.quoted_regions()[0].inner.slice(maxx_c),
            r#"Maxx "C""#
        );

        let tokens = tokenize_psct(regulus);
        let quoted_tok = tokens.iter().find(|t| t.tok == Token::Quoted).unwrap();
        assert_eq!(quoted_tok.unquoted_inner(), r#"Therion "King" Regulus"#);
    }
}
