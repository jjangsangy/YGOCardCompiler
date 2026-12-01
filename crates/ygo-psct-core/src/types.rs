use crate::query::{contains_ignore_ascii_case, CardQuery};
use crate::visualizer::{DuelZone, VisualStep};
use bitflags::bitflags;
use serde::{Deserialize, Serialize};

/// Byte offset range `[start, end)` within the original UTF-8 card text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    #[inline]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    #[inline]
    pub fn slice<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.end]
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.type` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct CardType: u32 {
        const MONSTER     = 0x1;
        const SPELL       = 0x2;
        const TRAP        = 0x4;
        const NORMAL      = 0x10;
        const EFFECT      = 0x20;
        const FUSION      = 0x40;
        const RITUAL      = 0x80;
        const TRAPMONSTER = 0x100;
        const SPIRIT      = 0x200;
        const UNION       = 0x400;
        const GEMINI      = 0x800;
        const TUNER       = 0x1000;
        const SYNCHRO     = 0x2000;
        const TOKEN       = 0x4000;
        const QUICKPLAY   = 0x10000;
        const CONTINUOUS  = 0x20000;
        const EQUIP       = 0x40000;
        const FIELD       = 0x80000;
        const COUNTER     = 0x100000;
        const FLIP        = 0x200000;
        const TOON        = 0x400000;
        const XYZ         = 0x800000;
        const PENDULUM    = 0x1000000;
        const SPSUMMON    = 0x2000000;
        const LINK        = 0x4000000;
    }
}

impl CardType {
    pub fn is_monster(self) -> bool {
        self.contains(CardType::MONSTER)
    }

    pub fn is_spell(self) -> bool {
        self.contains(CardType::SPELL)
    }

    pub fn is_trap(self) -> bool {
        self.contains(CardType::TRAP)
    }

    #[inline]
    pub fn is_extra_deck(self) -> bool {
        self.intersects(CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK)
    }

    #[inline]
    pub fn is_main_deck_monster(self) -> bool {
        self.is_monster() && !self.is_extra_deck()
    }

    #[inline]
    pub fn is_pendulum(self) -> bool {
        self.contains(CardType::PENDULUM)
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.attribute` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct Attribute: u32 {
        const EARTH  = 0x01;
        const WATER  = 0x02;
        const FIRE   = 0x04;
        const WIND   = 0x08;
        const LIGHT  = 0x10;
        const DARK   = 0x20;
        const DIVINE = 0x40;
    }
}

impl Attribute {
    pub const ALL_ATTRIBUTES: &[(Self, &'static str)] = &[
        (Self::DARK, "DARK"),
        (Self::LIGHT, "LIGHT"),
        (Self::EARTH, "EARTH"),
        (Self::WATER, "WATER"),
        (Self::FIRE, "FIRE"),
        (Self::WIND, "WIND"),
        (Self::DIVINE, "DIVINE"),
    ];

    pub const fn display_name(self) -> &'static str {
        let primary = Self::from_bits_retain(self.bits() & self.bits().wrapping_neg());
        match primary {
            Self::DARK => "DARK",
            Self::LIGHT => "LIGHT",
            Self::EARTH => "EARTH",
            Self::WATER => "WATER",
            Self::FIRE => "FIRE",
            Self::WIND => "WIND",
            Self::DIVINE => "DIVINE",
            _ => "",
        }
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.race` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct Race: u64 {
        const WARRIOR      = 0x1;
        const SPELLCASTER  = 0x2;
        const FAIRY        = 0x4;
        const FIEND        = 0x8;
        const ZOMBIE       = 0x10;
        const MACHINE      = 0x20;
        const AQUA         = 0x40;
        const PYRO         = 0x80;
        const ROCK         = 0x100;
        const WINGEDBEAST  = 0x200;
        const PLANT        = 0x400;
        const INSECT       = 0x800;
        const THUNDER      = 0x1000;
        const DRAGON       = 0x2000;
        const BEAST        = 0x4000;
        const BEASTWARRIOR = 0x8000;
        const DINOSAUR     = 0x10000;
        const FISH         = 0x20000;
        const SEASERPENT   = 0x40000;
        const REPTILE      = 0x80000;
        const PSYCHIC      = 0x100000;
        const DIVINE       = 0x200000;
        const CREATORGOD   = 0x400000;
        const WYRM         = 0x800000;
        const CYBERSE      = 0x1000000;
        const ILLUSION     = 0x2000000;
    }
}

impl Race {
    pub const ALL_RACES: &[(Self, &'static str)] = &[
        (Self::DRAGON, "Dragon"),
        (Self::SPELLCASTER, "Spellcaster"),
        (Self::WARRIOR, "Warrior"),
        (Self::FIEND, "Fiend"),
        (Self::FAIRY, "Fairy"),
        (Self::ZOMBIE, "Zombie"),
        (Self::MACHINE, "Machine"),
        (Self::CYBERSE, "Cyberse"),
        (Self::WINGEDBEAST, "Winged Beast"),
        (Self::BEASTWARRIOR, "Beast-Warrior"),
        (Self::BEAST, "Beast"),
        (Self::AQUA, "Aqua"),
        (Self::PYRO, "Pyro"),
        (Self::ROCK, "Rock"),
        (Self::PLANT, "Plant"),
        (Self::INSECT, "Insect"),
        (Self::THUNDER, "Thunder"),
        (Self::DINOSAUR, "Dinosaur"),
        (Self::FISH, "Fish"),
        (Self::SEASERPENT, "Sea Serpent"),
        (Self::REPTILE, "Reptile"),
        (Self::PSYCHIC, "Psychic"),
        (Self::WYRM, "Wyrm"),
        (Self::ILLUSION, "Illusion"),
        (Self::DIVINE, "Divine-Beast"),
        (Self::CREATORGOD, "Creator God"),
    ];

    pub const fn display_name(self) -> &'static str {
        let primary = Self::from_bits_retain(self.bits() & self.bits().wrapping_neg());
        match primary {
            Self::WARRIOR => "Warrior",
            Self::SPELLCASTER => "Spellcaster",
            Self::FAIRY => "Fairy",
            Self::FIEND => "Fiend",
            Self::ZOMBIE => "Zombie",
            Self::MACHINE => "Machine",
            Self::AQUA => "Aqua",
            Self::PYRO => "Pyro",
            Self::ROCK => "Rock",
            Self::WINGEDBEAST => "Winged Beast",
            Self::PLANT => "Plant",
            Self::INSECT => "Insect",
            Self::THUNDER => "Thunder",
            Self::DRAGON => "Dragon",
            Self::BEAST => "Beast",
            Self::BEASTWARRIOR => "Beast-Warrior",
            Self::DINOSAUR => "Dinosaur",
            Self::FISH => "Fish",
            Self::SEASERPENT => "Sea Serpent",
            Self::REPTILE => "Reptile",
            Self::PSYCHIC => "Psychic",
            Self::DIVINE => "Divine-Beast",
            Self::CREATORGOD => "Creator God",
            Self::WYRM => "Wyrm",
            Self::CYBERSE => "Cyberse",
            Self::ILLUSION => "Illusion",
            _ => "",
        }
    }
}

bitflags! {
    /// Link Arrow bitmask stored in `card.def` for Link Monsters.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct LinkMarkers: u32 {
        const BOTTOM_LEFT  = 0x001;
        const BOTTOM       = 0x002;
        const BOTTOM_RIGHT = 0x004;
        const LEFT         = 0x008;
        const RIGHT        = 0x020;
        const TOP_LEFT     = 0x040;
        const TOP          = 0x080;
        const TOP_RIGHT    = 0x100;
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.category` bitflags (`!system 1100..1131`)
    /// plus Coarse Semantic Family masks for noise-tolerant oracle evaluation.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct EngineCategory: u32 {
        /// Bit 0 (`!system 1100`): Destroy Monster
        const DESTROY_MONSTER     = 1 << 0;
        /// Bit 1 (`!system 1101`): Destroy S/T
        const DESTROY_ST          = 1 << 1;
        /// Bit 2 (`!system 1102`): Destroy Deck (Mill / Foolish / Excavate to GY)
        const DESTROY_DECK        = 1 << 2;
        /// Bit 3 (`!system 1103`): Destroy Hand (Discard / Hand rip)
        const DESTROY_HAND        = 1 << 3;
        /// Bit 4 (`!system 1104`): Send to GY
        const SEND_TO_GY          = 1 << 4;
        /// Bit 5 (`!system 1105`): Send to Hand (Bounce / Recover / Add)
        const SEND_TO_HAND        = 1 << 5;
        /// Bit 6 (`!system 1106`): Send to Deck (Return / Shuffle / Place on Deck)
        const SEND_TO_DECK        = 1 << 6;
        /// Bit 7 (`!system 1107`): Banish
        const BANISH              = 1 << 7;
        /// Bit 8 (`!system 1108`): Draw
        const DRAW                = 1 << 8;
        /// Bit 9 (`!system 1109`): Search (Add from Deck to Hand)
        const SEARCH              = 1 << 9;
        /// Bit 10 (`!system 1110`): Change ATK/DEF
        const CHANGE_ATK_DEF      = 1 << 10;
        /// Bit 11 (`!system 1111`): Change Level/Rank
        const CHANGE_LEVEL_RANK   = 1 << 11;
        /// Bit 12 (`!system 1112`): Position (Flip / Battle Position)
        const POSITION            = 1 << 12;
        /// Bit 13 (`!system 1113`): Piercing
        const PIERCING            = 1 << 13;
        /// Bit 14 (`!system 1114`): Direct Attack
        const DIRECT_ATTACK       = 1 << 14;
        /// Bit 15 (`!system 1115`): Multi Attack
        const MULTI_ATTACK        = 1 << 15;
        /// Bit 16 (`!system 1116`): Negate Activation
        const NEGATE_ACTIVATION   = 1 << 16;
        /// Bit 17 (`!system 1117`): Negate Effect
        const NEGATE_EFFECT       = 1 << 17;
        /// Bit 18 (`!system 1118`): Damage LP (Burn)
        const DAMAGE_LP           = 1 << 18;
        /// Bit 19 (`!system 1119`): Recover LP
        const RECOVER_LP          = 1 << 19;
        /// Bit 20 (`!system 1120`): Special Summon
        const SPECIAL_SUMMON      = 1 << 20;
        /// Bit 21 (`!system 1121`): Non-effect-related (Normal Monster support)
        const NON_EFFECT_RELATED  = 1 << 21;
        /// Bit 22 (`!system 1122`): Token-related
        const TOKEN_RELATED       = 1 << 22;
        /// Bit 23 (`!system 1123`): Fusion-related
        const FUSION_RELATED      = 1 << 23;
        /// Bit 24 (`!system 1124`): Ritual-related
        const RITUAL_RELATED      = 1 << 24;
        /// Bit 25 (`!system 1125`): Synchro-related
        const SYNCHRO_RELATED     = 1 << 25;
        /// Bit 26 (`!system 1126`): Xyz-related
        const XYZ_RELATED         = 1 << 26;
        /// Bit 27 (`!system 1127`): Link-related
        const LINK_RELATED        = 1 << 27;
        /// Bit 28 (`!system 1128`): Counter-related
        const COUNTER_RELATED     = 1 << 28;
        /// Bit 29 (`!system 1129`): Gamble (Coin Toss / Dice Roll)
        const GAMBLE              = 1 << 29;
        /// Bit 30 (`!system 1130`): Control
        const CONTROL             = 1 << 30;
        /// Bit 31 (`!system 1131`): Move Zones
        const MOVE_ZONES          = 1 << 31;

        /// Coarse Semantic Family: Any card destruction (`DESTROY_MONSTER | DESTROY_ST`).
        const ANY_DESTROY         = (1 << 0) | (1 << 1);
        /// Coarse Semantic Family: Any send/mill/discard to GY (`DESTROY_DECK | DESTROY_HAND | SEND_TO_GY`).
        const ANY_TO_GY           = (1 << 2) | (1 << 3) | (1 << 4);
        /// Coarse Semantic Family: Any add/bounce/search to Hand (`SEND_TO_HAND | SEARCH`).
        const ANY_TO_HAND         = (1 << 5) | (1 << 9);
        /// Coarse Semantic Family: Any negation (`NEGATE_ACTIVATION | NEGATE_EFFECT`).
        const ANY_NEGATE          = (1 << 16) | (1 << 17);
    }
}

impl EngineCategory {
    /// All 32 fine-grained `!system 1100..1131` engine category bits in bit-index order (`0..32`).
    pub const ALL_BITS: &[(Self, u16, &'static str)] = &[
        (Self::DESTROY_MONSTER, 1100, "Destroy Monster"),
        (Self::DESTROY_ST, 1101, "Destroy S/T"),
        (Self::DESTROY_DECK, 1102, "Destroy Deck"),
        (Self::DESTROY_HAND, 1103, "Destroy Hand"),
        (Self::SEND_TO_GY, 1104, "Send to GY"),
        (Self::SEND_TO_HAND, 1105, "Send to Hand"),
        (Self::SEND_TO_DECK, 1106, "Send to Deck"),
        (Self::BANISH, 1107, "Banish"),
        (Self::DRAW, 1108, "Draw"),
        (Self::SEARCH, 1109, "Search"),
        (Self::CHANGE_ATK_DEF, 1110, "Change ATK/DEF"),
        (Self::CHANGE_LEVEL_RANK, 1111, "Change Level/Rank"),
        (Self::POSITION, 1112, "Position"),
        (Self::PIERCING, 1113, "Piercing"),
        (Self::DIRECT_ATTACK, 1114, "Direct Attack"),
        (Self::MULTI_ATTACK, 1115, "Multi Attack"),
        (Self::NEGATE_ACTIVATION, 1116, "Negate Activation"),
        (Self::NEGATE_EFFECT, 1117, "Negate Effect"),
        (Self::DAMAGE_LP, 1118, "Damage LP"),
        (Self::RECOVER_LP, 1119, "Recover LP"),
        (Self::SPECIAL_SUMMON, 1120, "Special Summon"),
        (Self::NON_EFFECT_RELATED, 1121, "Non-effect-related"),
        (Self::TOKEN_RELATED, 1122, "Token-related"),
        (Self::FUSION_RELATED, 1123, "Fusion-related"),
        (Self::RITUAL_RELATED, 1124, "Ritual-related"),
        (Self::SYNCHRO_RELATED, 1125, "Synchro-related"),
        (Self::XYZ_RELATED, 1126, "Xyz-related"),
        (Self::LINK_RELATED, 1127, "Link-related"),
        (Self::COUNTER_RELATED, 1128, "Counter-related"),
        (Self::GAMBLE, 1129, "Gamble"),
        (Self::CONTROL, 1130, "Control"),
        (Self::MOVE_ZONES, 1131, "Move Zones"),
    ];

    /// Coarse semantic families that absorb CDB human-tag boundary ambiguities.
    pub const COARSE_FAMILIES: &[(Self, &'static str)] = &[
        (Self::ANY_DESTROY, "ANY_DESTROY"),
        (Self::ANY_TO_GY, "ANY_TO_GY"),
        (Self::ANY_TO_HAND, "ANY_TO_HAND"),
        (Self::ANY_NEGATE, "ANY_NEGATE"),
    ];

    #[inline]
    pub const fn display_name(self) -> &'static str {
        let mut i = 0;
        while i < Self::ALL_BITS.len() {
            if Self::ALL_BITS[i].0.bits() == self.bits() {
                return Self::ALL_BITS[i].2;
            }
            i += 1;
        }
        let mut j = 0;
        while j < Self::COARSE_FAMILIES.len() {
            if Self::COARSE_FAMILIES[j].0.bits() == self.bits() {
                return Self::COARSE_FAMILIES[j].1;
            }
            j += 1;
        }
        ""
    }

    /// Returns the EDOPro `!system 1100..1131` identifier for a single fine-grained bit, or `None` for empty/multi-bit masks.
    #[inline]
    pub const fn system_id(self) -> Option<u16> {
        let mut i = 0;
        while i < Self::ALL_BITS.len() {
            if Self::ALL_BITS[i].0.bits() == self.bits() {
                return Some(Self::ALL_BITS[i].1);
            }
            i += 1;
        }
        None
    }

    /// Looks up a single fine-grained `EngineCategory` bit by its EDOPro `!system 1100..1131` ID.
    #[inline]
    pub const fn from_system_id(sys_id: u16) -> Option<Self> {
        let mut i = 0;
        while i < Self::ALL_BITS.len() {
            if Self::ALL_BITS[i].1 == sys_id {
                return Some(Self::ALL_BITS[i].0);
            }
            i += 1;
        }
        None
    }

    /// Returns the Rust constant identifier for this category or coarse family (e.g. `"SEND_TO_DECK"`, `"ANY_NEGATE"`).
    #[inline]
    pub const fn const_ident(self) -> &'static str {
        let flags = <Self as bitflags::Flags>::FLAGS;
        let mut i = 0;
        while i < flags.len() {
            if flags[i].value().bits() == self.bits() {
                return flags[i].name();
            }
            i += 1;
        }
        ""
    }

    /// Formats a bitmask of fine-grained `EngineCategory` bits as `"Name(sys_id), ..."` (or `"None"` if empty).
    pub fn format_bits(self) -> String {
        if self.is_empty() {
            return "None".to_string();
        }
        Self::ALL_BITS
            .iter()
            .filter(|&&(b, _, _)| self.contains(b))
            .map(|&(_, sys_id, name)| format!("{name}({sys_id})"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Byte pointer into `/data/art-{chunk_id}.pack` for HTTP `Range` streaming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtPointer {
    pub chunk_id: u8,
    pub offset: u32,
    pub length: u32,
}

/// Complete metadata for a single card in `cards-index.bin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardData {
    pub id: u32,
    pub alias: u32,
    pub conditional_alias: Option<u32>,
    pub name: String,
    pub card_type: CardType,
    pub atk: i32,
    pub def: i32,
    pub level: u32,
    pub race: Race,
    pub attribute: Attribute,
    pub setcode: u64,
    pub desc: String,
    pub art: Option<ArtPointer>,
    /// Earliest official release date represented as days since `1999-01-01`
    /// (`0` = unknown, `u16::MAX` = 9-digit pre-release card).
    #[serde(default)]
    pub release_date: u16,
}

/// Sentinel `release_date` value (`u16::MAX`) assigned to 9-digit pre-release cards (`id > 100_000_000`).
pub const PRERELEASE_DATE_DAYS: u16 = u16::MAX;

/// Converts a proleptic Gregorian calendar date `(y, m, d)` into days since `1970-01-01`.
#[inline]
pub const fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i32 - 719468
}

/// Parses an ISO-8601 date prefix (`YYYY-MM-DD...`) into `u16` days since `1999-01-01`.
/// Dates on or before `1999-01-01` clamp to `1` so `0` remains reserved for unknown dates.
pub fn parse_iso_date_days_since_1999(iso_str: &str) -> Option<u16> {
    let s = iso_str.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if year < 1990 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let epoch_1999 = days_from_civil(1999, 1, 1);
    let diff = (days_from_civil(year, month, day) - epoch_1999).max(1);
    Some(diff.min((PRERELEASE_DATE_DAYS - 1) as i32) as u16)
}

/// Computes `min_nonzero(tcg_release, ocg_release, md_release)` as days since `1999-01-01`.
pub fn min_nonzero_release_days(
    tcg_release: Option<&str>,
    ocg_release: Option<&str>,
    md_release: Option<&str>,
) -> Option<u16> {
    [tcg_release, ocg_release, md_release]
        .into_iter()
        .flatten()
        .filter_map(parse_iso_date_days_since_1999)
        .filter(|&d| d > 0)
        .min()
}

/// Converts `u16` days since `1999-01-01` back into a `(year, month, day)` proleptic Gregorian date
/// in $O(1)$ without heap allocations. Returns `None` for `0` (unknown) or `PRERELEASE_DATE_DAYS`.
#[inline]
pub const fn civil_from_days_since_1999(days: u16) -> Option<(u16, u8, u8)> {
    if days == 0 || days == PRERELEASE_DATE_DAYS {
        return None;
    }
    let epoch_1999 = days_from_civil(1999, 1, 1);
    let z = epoch_1999 + (days as i32) + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i32) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    Some((year as u16, m as u8, d as u8))
}

/// Formats `u16` days since `1999-01-01` as an ISO-8601 `YYYY-MM-DD` string.
pub fn format_release_date_iso(days: u16) -> Option<String> {
    let (y, m, d) = civil_from_days_since_1999(days)?;
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Historical Yu-Gi-Oh! release era derived from `CardData::release_date`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ReleaseEra {
    Dm = 0,
    Gx = 1,
    FiveDs = 2,
    Zexal = 3,
    ArcV = 4,
    Vrains = 5,
    Series11 = 6,
    Series12 = 7,
    PreRelease = 8,
}

impl ReleaseEra {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dm => "DM Era",
            Self::Gx => "GX Era",
            Self::FiveDs => "5D's Era",
            Self::Zexal => "ZEXAL Era",
            Self::ArcV => "ARC-V Era",
            Self::Vrains => "VRAINS Era",
            Self::Series11 => "Series 11",
            Self::Series12 => "Series 12",
            Self::PreRelease => "Pre-Release",
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::Dm => "dm",
            Self::Gx => "gx",
            Self::FiveDs => "5ds",
            Self::Zexal => "zexal",
            Self::ArcV => "arc-v",
            Self::Vrains => "vrains",
            Self::Series11 => "series-11",
            Self::Series12 => "series-12",
            Self::PreRelease => "prerelease",
        }
    }
}

/// Classifies `u16` days since `1999-01-01` into its `ReleaseEra` in $O(1)$.
#[inline]
pub const fn classify_release_era(days: u16) -> Option<ReleaseEra> {
    if days == 0 {
        return None;
    }
    if days == PRERELEASE_DATE_DAYS {
        return Some(ReleaseEra::PreRelease);
    }
    let Some((year, _, _)) = civil_from_days_since_1999(days) else {
        return None;
    };
    Some(match year {
        0..=2004 => ReleaseEra::Dm,
        2005..=2007 => ReleaseEra::Gx,
        2008..=2010 => ReleaseEra::FiveDs,
        2011..=2013 => ReleaseEra::Zexal,
        2014..=2016 => ReleaseEra::ArcV,
        2017..=2019 => ReleaseEra::Vrains,
        2020..=2022 => ReleaseEra::Series11,
        _ => ReleaseEra::Series12,
    })
}

/// Official TCG debut date of Problem-Solving Card Text (`2011-07-08`, Starter Deck: Dawn of the Xyz)
/// represented as days since `1999-01-01` (`4571`).
pub const PSCT_DEBUT_DATE_DAYS: u16 =
    (days_from_civil(2011, 7, 8) - days_from_civil(1999, 1, 1)) as u16;

/// Official TCG debut date of Series 10 PSCT (`2017-07-21`, Starter Deck: Link Strike)
/// represented as days since `1999-01-01` (`6777`).
pub const SERIES10_DEBUT_DATE_DAYS: u16 =
    (days_from_civil(2017, 7, 21) - days_from_civil(1999, 1, 1)) as u16;

/// Problem-Solving Card Text (PSCT) standardization cohort of a card's English text.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[repr(u8)]
pub enum PsctCohort {
    /// Series 10+ PSCT (`"GY"`, `"LP"`, `"(Quick Effect)"`) or Normal Monsters with zero pre-PSCT markers.
    #[default]
    ModernPsct = 0,
    /// Post-2011 PSCT (`:` / `;`, `"Target "`, `"banish"`) that still spells out pre-Series-10
    /// terms (`"Graveyard"`, `"Life Points"`, `"either player's turn"`).
    EarlyPsct = 1,
    /// Un-errata'd pre-July-2011 card text lacking PSCT `:` / `;` activated-effect structure or
    /// using retired pre-PSCT vocabulary (`"remove from play"`, `"as a result of battle"`,
    /// `"side of the field"`, `"Select "` as targeting verb).
    LegacyPrePsct = 2,
}

impl PsctCohort {
    #[inline]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            1 => Self::EarlyPsct,
            2 => Self::LegacyPrePsct,
            _ => Self::ModernPsct,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ModernPsct => "Modern PSCT",
            Self::EarlyPsct => "Early PSCT",
            Self::LegacyPrePsct => "Pre-PSCT",
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::ModernPsct => "modern-psct",
            Self::EarlyPsct => "early-psct",
            Self::LegacyPrePsct => "legacy-pre-psct",
        }
    }

    #[inline]
    pub const fn is_legacy_pre_psct(self) -> bool {
        matches!(self, Self::LegacyPrePsct)
    }

    #[inline]
    pub const fn is_psct(self) -> bool {
        !matches!(self, Self::LegacyPrePsct)
    }
}

/// Deterministically classifies a card's `PsctCohort` by combining:
/// 1. Engine activated-effect punctuation invariant (`has_cdb_activated_prompt` or `CardType::FLIP`
///    with neither `:` nor `;` on pre-2011 / pre-Series-10 text),
/// 2. Banned pre-PSCT vocabulary fingerprints (`"remove from play"`, `"removed from play"`,
///    `"as a result of battle"`, `"side of the field"`, `"Select "` targeting verb), and
/// 3. Print-history / release-date cutoffs (`< 2011-07-08` `PSCT_DEBUT_DATE_DAYS`).
pub fn classify_psct_cohort(
    card_type: CardType,
    desc: &str,
    first_release_days: u16,
    latest_print_days: u16,
    has_cdb_activated_prompt: bool,
) -> PsctCohort {
    // Pure Normal Monsters (non-Pendulum, non-Effect) carry lore/flavor text rather than effect syntax.
    if card_type.contains(CardType::NORMAL)
        && !card_type.contains(CardType::PENDULUM)
        && !card_type.contains(CardType::EFFECT)
    {
        return PsctCohort::ModernPsct;
    }

    // Signal 2a: Banned pre-2011 LegacyPrePsct vocabulary markers (apply even if reprinted in a nostalgia set).
    if contains_ignore_ascii_case(desc, "remove from play")
        || contains_ignore_ascii_case(desc, "removed from play")
        || contains_ignore_ascii_case(desc, "remove it from play")
        || contains_ignore_ascii_case(desc, "remove them from play")
        || contains_ignore_ascii_case(desc, "remove from the game")
        || contains_ignore_ascii_case(desc, "removed from the game")
        || contains_ignore_ascii_case(desc, "as a result of battle")
        || contains_ignore_ascii_case(desc, "magic card")
        || desc.contains("Select ")
    {
        return PsctCohort::LegacyPrePsct;
    }

    let has_punct = desc.contains(':') || desc.contains(';');
    let after_flip = desc.strip_prefix("FLIP:");
    let body_after_flip = after_flip.unwrap_or(desc);
    let has_body_punct = body_after_flip.contains(':') || body_after_flip.contains(';');
    let has_series10_vocab = desc.contains("GY") || desc.contains("(Quick Effect)");
    let has_banish = contains_ignore_ascii_case(desc, "banish");
    let has_graveyard = contains_ignore_ascii_case(desc, "graveyard");
    let has_life_points = contains_ignore_ascii_case(desc, "life points");
    let has_side_of_field = contains_ignore_ascii_case(desc, "side of the field");

    let is_post2011_first = first_release_days >= PSCT_DEBUT_DATE_DAYS;
    let is_pre2011_first = first_release_days > 0 && first_release_days < PSCT_DEBUT_DATE_DAYS;
    let is_pre2011_latest = latest_print_days > 0 && latest_print_days < PSCT_DEBUT_DATE_DAYS;
    let is_pre2011 = !is_post2011_first && (is_pre2011_latest || is_pre2011_first);

    let has_modern_psct_markers = has_series10_vocab
        || has_banish
        || contains_ignore_ascii_case(desc, "cannot be normal summoned/set")
        || contains_ignore_ascii_case(desc, "must be special summoned")
        || contains_ignore_ascii_case(desc, "must first be special summoned")
        || contains_ignore_ascii_case(desc, "(from your hand)")
        || contains_ignore_ascii_case(desc, "(from your extra deck)")
        || desc.contains("[ Pendulum Effect ]")
        || contains_ignore_ascii_case(desc, "you can only use")
        || contains_ignore_ascii_case(desc, "you can only activate")
        || contains_ignore_ascii_case(desc, "target ")
        || contains_ignore_ascii_case(desc, "tribute summon")
        || contains_ignore_ascii_case(desc, "in addition to your normal summon/set")
        || contains_ignore_ascii_case(desc, "would be destroyed")
        || contains_ignore_ascii_case(desc, "spell/trap")
        || contains_ignore_ascii_case(desc, "piercing battle damage");

    let has_psct_structure = has_body_punct || is_post2011_first || has_modern_psct_markers;

    if has_side_of_field && !has_psct_structure {
        return PsctCohort::LegacyPrePsct;
    }

    if !has_psct_structure
        && !contains_ignore_ascii_case(desc, "target")
        && (contains_ignore_ascii_case(desc, "can select ")
            || contains_ignore_ascii_case(desc, "select 1 ")
            || contains_ignore_ascii_case(desc, "select up to ")
            || contains_ignore_ascii_case(desc, "select and "))
    {
        return PsctCohort::LegacyPrePsct;
    }

    // Pre-PSCT Flip monsters (`"FLIP: ..."` where the body after `"FLIP:"` has no PSCT structure or post-2011 markers).
    if let Some(flip_body) = after_flip {
        let has_flip_psct = has_psct_structure
            || contains_ignore_ascii_case(flip_body, "then")
            || contains_ignore_ascii_case(flip_body, "from your deck");
        if !has_flip_psct
            && (is_pre2011 || has_graveyard || has_life_points || has_side_of_field || !has_banish)
        {
            return PsctCohort::LegacyPrePsct;
        }
    }

    // Signal 1: Engine Activated-Effect Punctuation Invariant
    if !has_punct
        && !has_psct_structure
        && (has_cdb_activated_prompt || card_type.contains(CardType::FLIP))
        && (is_pre2011
            || has_graveyard
            || has_life_points
            || has_side_of_field
            || (card_type.is_monster() && !has_banish))
    {
        return PsctCohort::LegacyPrePsct;
    }

    // Signal 3: Pre-2011 print-history / first-release cutoff without PSCT punctuation or Series 8+ vocabulary
    if is_pre2011 && !has_punct && !has_psct_structure {
        return PsctCohort::LegacyPrePsct;
    }

    // Pre-PSCT activated phrasing with archaic Graveyard / Life Points / side of the field and zero ':' / ';'
    if !has_punct
        && !has_psct_structure
        && (has_graveyard || has_life_points || has_side_of_field)
        && (contains_ignore_ascii_case(desc, "when ")
            || contains_ignore_ascii_case(desc, "you can ")
            || contains_ignore_ascii_case(desc, "once per turn"))
    {
        return PsctCohort::LegacyPrePsct;
    }

    // Signal 2b: Pre-2017 EarlyPsct markers (post-2011 PSCT structure that still spells out Graveyard, Life Points, or side of the field)
    if has_graveyard
        || has_life_points
        || has_side_of_field
        || contains_ignore_ascii_case(desc, "either player's turn")
    {
        return PsctCohort::EarlyPsct;
    }

    PsctCohort::ModernPsct
}

impl CardData {
    /// Returns the canonical passcode, resolving unconditional `alias` ("always treated as").
    pub fn canonical_id(&self) -> u32 {
        if self.alias != 0 {
            self.alias
        } else {
            self.id
        }
    }

    /// Returns the effective release date in days since `1999-01-01`, treating 9-digit
    /// pre-release IDs (`> 100_000_000`) as `PRERELEASE_DATE_DAYS` (`u16::MAX`, newest).
    #[inline]
    pub const fn effective_release_date(&self) -> Option<u16> {
        if self.id > 100_000_000 {
            Some(PRERELEASE_DATE_DAYS)
        } else if self.release_date > 0 {
            Some(self.release_date)
        } else {
            None
        }
    }

    /// Lower 16 bits of `level` hold the Level, Rank, or Link Rating.
    pub fn level_or_rank(&self) -> u8 {
        (self.level & 0xFF) as u8
    }

    /// Bits 24..32 hold the Left Pendulum Scale in BabelCDB encoding.
    pub fn left_scale(&self) -> u8 {
        ((self.level >> 24) & 0xFF) as u8
    }

    /// Bits 16..24 hold the Right Pendulum Scale in BabelCDB encoding.
    pub fn right_scale(&self) -> u8 {
        ((self.level >> 16) & 0xFF) as u8
    }

    /// Checks whether the 64-bit packed setcode matches a 16-bit target setcode
    /// using YGOPro/EDOPro's 12-bit base archetype + 4-bit sub-archetype bitmask rule
    /// (`(part & 0x0fff) == (target & 0x0fff) && (part & target) == target`).
    #[inline]
    pub const fn has_setcode(&self, target: u16) -> bool {
        crate::archetype::packed_setcode_matches(self.setcode, target)
    }

    /// Returns `true` if `sync-assets` recorded a non-empty CDB activated-effect prompt (`texts.str1..str16`)
    /// in bit `11` of `self.level`.
    #[inline]
    pub const fn has_cdb_activated_prompt(&self) -> bool {
        (self.level & (1 << 11)) != 0
    }

    /// Sets or clears the CDB activated-effect prompt flag in bit `11` of `self.level`.
    #[inline]
    pub fn set_has_cdb_activated_prompt(&mut self, has_prompt: bool) {
        if has_prompt {
            self.level |= 1 << 11;
        } else {
            self.level &= !(1 << 11);
        }
    }

    /// Returns `true` if `sync-assets` persisted an explicit `PsctCohort` in bits `8..10` of `self.level`.
    #[inline]
    pub const fn has_persisted_psct_cohort(&self) -> bool {
        ((self.level >> 8) & 0b11) != 0
    }

    /// Persists `PsctCohort` into bits `8..10` of `self.level` (`1` = `ModernPsct`, `2` = `EarlyPsct`, `3` = `LegacyPrePsct`).
    #[inline]
    pub fn set_psct_cohort(&mut self, cohort: PsctCohort) {
        let encoded = ((cohort as u32) + 1) & 0b11;
        self.level = (self.level & !(0b11 << 8)) | (encoded << 8);
    }

    /// Returns the card's `PsctCohort` (reading the persisted cohort from `cards-index.bin` when present,
    /// or deterministically classifying on the fly).
    #[inline]
    pub fn psct_cohort(&self) -> PsctCohort {
        let encoded = ((self.level >> 8) & 0b11) as u8;
        match encoded {
            1 => PsctCohort::ModernPsct,
            2 => PsctCohort::EarlyPsct,
            3 => PsctCohort::LegacyPrePsct,
            _ => classify_psct_cohort(
                self.card_type,
                &self.desc,
                self.effective_release_date().unwrap_or(0),
                0,
                self.has_cdb_activated_prompt(),
            ),
        }
    }
}

/// Top-level compiled AST for a Yu-Gi-Oh! card's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDocument {
    pub raw_text: String,
    pub pendulum_blocks: Vec<Block>,
    pub monster_blocks: Vec<Block>,
    pub unclassified_warnings: Vec<String>,
}

impl CardDocument {
    /// Iterates over all pendulum and monster `Block`s in document order.
    #[inline]
    pub fn all_blocks(&self) -> impl Iterator<Item = &Block> {
        self.pendulum_blocks
            .iter()
            .chain(self.monster_blocks.iter())
    }

    /// Iterates over all `ParsedSentence`s across all `NumberedEffect` blocks in the document.
    #[inline]
    pub fn all_sentences(&self) -> impl Iterator<Item = &ParsedSentence> {
        self.all_blocks().flat_map(Block::all_sentences)
    }

    /// Collects all leaf spans in strictly ordered sequence across the entire document.
    pub fn leaf_spans(&self) -> Vec<Span> {
        let mut out = Vec::new();
        for block in self.all_blocks() {
            block.collect_leaf_spans(&mut out);
        }
        out
    }

    /// Reconstructs the original text by concatenating all leaf spans in AST order.
    pub fn reconstruct(&self) -> String {
        let mut buf = String::with_capacity(self.raw_text.len());
        for span in self.leaf_spans() {
            buf.push_str(span.slice(&self.raw_text));
        }
        buf
    }

    /// Collects all resolved `EntitySpan` instances across the document.
    pub fn all_entities(&self) -> Vec<&AnnotatedSpan> {
        let mut out = Vec::new();
        for block in self.all_blocks() {
            block.collect_entities(&mut out);
        }
        out
    }

    /// Collects all `VisualStep` transitions across the document.
    pub fn all_visual_steps(&self) -> Vec<&VisualStep> {
        let mut out = Vec::new();
        for block in self.all_blocks() {
            block.collect_visual_steps(&mut out);
        }
        out
    }
}

/// Structural block in Pass 1 (`splitter.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// Section headers like `[ Pendulum Effect ]` or separator lines, preserved for lossless round-trip.
    HeaderMarker {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
    },
    /// First line of Fusion/Synchro/Xyz/Link monsters listing summoning materials.
    MaterialLine {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        query: Option<CardQuery>,
        #[serde(default)]
        uses_opponent_field_as_material: bool,
    },
    /// Non-activated summoning constraint (`Must be Special Summoned...`, `Cannot be Normal Summoned/Set.`).
    SummonCondition {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        #[serde(default)]
        has_inherent_summon_proc: bool,
        #[serde(default)]
        tributes_opponent_monsters: bool,
        #[serde(default)]
        summons_from_gy_or_banished: bool,
        #[serde(default)]
        has_self_lock: bool,
        #[serde(default)]
        self_lock_zones_mask: u16,
        #[serde(default)]
        procedure_summary: String,
        #[serde(default)]
        visual_steps: Vec<VisualStep>,
    },
    /// Unclassified summoning procedure (`You can Special Summon this card (from your hand)...` with no `:` or `;`).
    InherentSummon {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        visual_steps: Vec<VisualStep>,
        #[serde(default)]
        tributes_opponent_monsters: bool,
        #[serde(default)]
        summons_from_gy_or_banished: bool,
        #[serde(default)]
        has_self_lock: bool,
        #[serde(default)]
        self_lock_zones_mask: u16,
        #[serde(default)]
        procedure_summary: String,
    },
    /// OCG-numbered effect (`①`, `②`, `③`...) with main/continuation sentences and optional `●` modal bullets.
    NumberedEffect {
        index: u8,
        span: Span,
        sentences: Vec<ParsedSentence>,
        bullets: Vec<ModalBullet>,
        #[serde(default)]
        trailing_sentences: Vec<ParsedSentence>,
    },
    /// Trailing OPT or activation restriction (`You can only use this effect of "..." once per turn.`).
    RestrictionBlock {
        span: Span,
        kind: RestrictionKind,
        leaves: Vec<AnnotatedSpan>,
        #[serde(default)]
        is_self_lock: bool,
        /// Explicit prohibition zones named inside a self-locking restriction block
        /// (e.g. `"also you cannot Special Summon from the Extra Deck the turn you activate..."`).
        #[serde(default)]
        self_lock_zones_mask: u16,
        /// `true` when this self-lock applies strictly to this single card (e.g. `"This card cannot attack."`,
        /// `"Cannot attack directly."`, `"Cannot be used as Link Material the turn it is Link Summoned."`).
        #[serde(default)]
        is_single_card_self_lock: bool,
        /// `true` when this restriction is an attack prohibition rather than a summon restriction.
        #[serde(default)]
        is_attack_restriction: bool,
        /// `true` when this restriction forbids using the card as Summon Material (`"Cannot be used as ... Material"`).
        #[serde(default)]
        is_material_restriction: bool,
        /// Structured prohibition verb kind for standalone self-locks (`B4-10`).
        #[serde(default)]
        self_lock_kind: SelfLockKind,
        /// Optional second prohibition verb kind for coordinated multi-verb self-locks
        /// (e.g. `"You cannot Special Summon or conduct your Battle Phase..."`, `B4-10`).
        #[serde(default)]
        secondary_self_lock_kind: SelfLockKind,
        /// Optional visual steps synthesized for structured turn/phase restrictions (e.g., `"You cannot conduct your Battle Phase the turn you activate this card."`).
        #[serde(default)]
        visual_steps: Vec<VisualStep>,
    },
    /// Normal monster flavor text or parenthetical rule reminder (`(This card is always treated as...)`).
    FlavorOrReminder {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        #[serde(default)]
        is_always_treated_as_rule: bool,
    },
    /// Whitespace / newline trivia between blocks to guarantee byte-for-byte lossless reconstruction.
    TriviaGap { span: Span },
}

impl Block {
    pub fn span(&self) -> Span {
        match self {
            Block::HeaderMarker { span, .. }
            | Block::MaterialLine { span, .. }
            | Block::SummonCondition { span, .. }
            | Block::InherentSummon { span, .. }
            | Block::NumberedEffect { span, .. }
            | Block::RestrictionBlock { span, .. }
            | Block::FlavorOrReminder { span, .. }
            | Block::TriviaGap { span } => *span,
        }
    }

    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        match self {
            Block::HeaderMarker { leaves, .. }
            | Block::MaterialLine { leaves, .. }
            | Block::SummonCondition { leaves, .. }
            | Block::InherentSummon { leaves, .. }
            | Block::RestrictionBlock { leaves, .. }
            | Block::FlavorOrReminder { leaves, .. } => {
                for leaf in leaves {
                    out.push(leaf.span);
                }
            }
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                for s in sentences {
                    s.collect_leaf_spans(out);
                }
                for b in bullets {
                    b.collect_leaf_spans(out);
                }
                for s in trailing_sentences {
                    s.collect_leaf_spans(out);
                }
            }
            Block::TriviaGap { span } => {
                if !span.is_empty() {
                    out.push(*span);
                }
            }
        }
    }

    /// Iterates over all `ParsedSentence`s in this block (main sentences, modal bullet sentences, and trailing sentences).
    #[inline]
    pub fn all_sentences(&self) -> impl Iterator<Item = &ParsedSentence> {
        let opt = match self {
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => Some(
                sentences
                    .iter()
                    .chain(bullets.iter().flat_map(|b| b.all_sentences()))
                    .chain(trailing_sentences.iter()),
            ),
            _ => None,
        };
        opt.into_iter().flatten()
    }

    pub fn collect_entities<'a>(&'a self, out: &mut Vec<&'a AnnotatedSpan>) {
        match self {
            Block::HeaderMarker { leaves, .. }
            | Block::MaterialLine { leaves, .. }
            | Block::SummonCondition { leaves, .. }
            | Block::InherentSummon { leaves, .. }
            | Block::RestrictionBlock { leaves, .. }
            | Block::FlavorOrReminder { leaves, .. } => {
                for leaf in leaves {
                    if !matches!(leaf.entity, EntitySpan::PlainText) {
                        out.push(leaf);
                    }
                }
            }
            Block::NumberedEffect { .. } => {
                for s in self.all_sentences() {
                    s.collect_entities(out);
                }
            }
            Block::TriviaGap { .. } => {}
        }
    }

    pub fn collect_visual_steps<'a>(&'a self, out: &mut Vec<&'a VisualStep>) {
        match self {
            Block::SummonCondition { visual_steps, .. }
            | Block::InherentSummon { visual_steps, .. }
            | Block::RestrictionBlock { visual_steps, .. } => {
                out.extend(visual_steps.iter());
            }
            Block::NumberedEffect { .. } => {
                for s in self.all_sentences() {
                    s.collect_visual_steps(out);
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SelfLockKind {
    #[default]
    None,
    SummonLock,
    ActivationLock,
    AttackOrBattlePhaseLock,
    MaterialLock,
    DrawLock,
    SetLock,
    GenericLock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionKind {
    HardOncePerTurnUse,
    HardOncePerTurnActivate,
    OncePerDuel,
    OncePerChain,
    SoftOncePerTurn,
    OtherRestriction,
}

/// Specific Summon mechanic parsed from PSCT summon verbs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SummonMechanic {
    #[default]
    Standard,
    Fusion,
    Synchro,
    Xyz,
    Link,
    Ritual,
    Pendulum,
    Token,
}

impl SummonMechanic {
    #[inline]
    pub const fn is_extra_deck_summon(self) -> bool {
        matches!(self, Self::Fusion | Self::Synchro | Self::Xyz | Self::Link)
    }

    #[inline]
    pub const fn verb_label(self) -> &'static str {
        match self {
            Self::Standard => "Special Summon",
            Self::Fusion => "Fusion Summon",
            Self::Synchro => "Synchro Summon",
            Self::Xyz => "Xyz Summon",
            Self::Link => "Link Summon",
            Self::Ritual => "Ritual Summon",
            Self::Pendulum => "Pendulum Summon",
            Self::Token => "Special Summon Token",
        }
    }
}

/// Controller / ownership scope of targeted or affected cards in a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TargetController {
    #[default]
    Any,
    SelfControl,
    OpponentControl,
    Either,
    SelfCard,
    AllOnField,
}

#[allow(non_upper_case_globals)]
impl TargetController {
    pub const Opponent: Self = Self::OpponentControl;
    pub const You: Self = Self::SelfControl;
    pub const Player: Self = Self::SelfControl;
    pub const Both: Self = Self::Either;

    #[inline]
    pub const fn is_player(self) -> bool {
        matches!(self, Self::SelfControl | Self::SelfCard)
    }

    #[inline]
    pub const fn is_opponent(self) -> bool {
        matches!(self, Self::OpponentControl)
    }

    #[inline]
    pub const fn is_either_or_both(self) -> bool {
        matches!(self, Self::Either | Self::AllOnField)
    }

    #[inline]
    pub const fn is_specified(self) -> bool {
        !matches!(self, Self::Any)
    }
}

/// Grammatical actor (subject) executing the main verb(s) of a clause or sub-clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ClauseActor {
    #[default]
    You,
    Opponent,
    Both,
}

impl ClauseActor {
    #[inline]
    pub const fn default_controller(self) -> TargetController {
        match self {
            Self::You => TargetController::SelfControl,
            Self::Opponent => TargetController::OpponentControl,
            Self::Both => TargetController::Either,
        }
    }
}

/// Compiler-resolved location and controller semantics for a clause or sub-clause.
/// Bit position for a `DuelZone` inside compact `u16` location-semantics bitmasks.
#[inline]
pub const fn duel_zone_mask_bit(zone: crate::visualizer::DuelZone) -> u16 {
    use crate::visualizer::DuelZone;
    match zone {
        DuelZone::Hand => 1 << 0,
        DuelZone::Deck => 1 << 1,
        DuelZone::ExtraDeck => 1 << 2,
        DuelZone::GY => 1 << 3,
        DuelZone::Banished => 1 << 4,
        DuelZone::MonsterZone => 1 << 5,
        DuelZone::SpellTrapZone => 1 << 6,
        DuelZone::Field => 1 << 7,
        DuelZone::XyzMaterial => 1 << 8,
    }
}

/// Canonical deterministic ordering of all 9 `DuelZone` variants for bitmask decoding.
pub const ALL_DUEL_ZONES: [crate::visualizer::DuelZone; 9] = {
    use crate::visualizer::DuelZone;
    [
        DuelZone::Hand,
        DuelZone::Deck,
        DuelZone::ExtraDeck,
        DuelZone::GY,
        DuelZone::Banished,
        DuelZone::MonsterZone,
        DuelZone::SpellTrapZone,
        DuelZone::Field,
        DuelZone::XyzMaterial,
    ]
};

/// Invokes `f` for each `DuelZone` set in a `duel_zone_mask_bit` bitmask in deterministic order.
#[inline]
pub fn for_each_zone_in_mask(mask: u16, mut f: impl FnMut(crate::visualizer::DuelZone)) {
    if mask == 0 {
        return;
    }
    for z in ALL_DUEL_ZONES {
        if (mask & duel_zone_mask_bit(z)) != 0 {
            f(z);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClauseLocationSemantics {
    pub actor: ClauseActor,
    pub has_causative_make_opponent: bool,
    pub explicit_from_controller: TargetController,
    pub explicit_to_controller: TargetController,
    pub dest_inherits_source_owner: bool,
    pub is_anaphoric_object: bool,
    /// Explicit source zones extracted from `ObliqueRole::Source` / `SubjectChunk` / `ObjectChunk`
    /// (bitmask over `DuelZone`), excluding `leading_conditions`, `inline_condition`, and `except`.
    #[serde(default)]
    pub explicit_source_zones_mask: u16,
    /// Explicit destination zones extracted from `ObliqueRole::Destination` (bitmask over `DuelZone`).
    #[serde(default)]
    pub explicit_dest_zones_mask: u16,
    /// Explicit source/destination zones strictly from `ProhibitionCannot` predicate frames
    /// (excluding affirmative sibling frames like `"Special Summon from your Extra Deck, but..."`
    /// and excluding `"except ..."` phrases).
    #[serde(default)]
    pub explicit_prohibition_zones_mask: u16,
    /// Explicit self-presence zones inside `while` conditions (e.g. `"while on the field or in the GY"`).
    #[serde(default)]
    pub while_presence_zones_mask: u16,
    /// Explicit `"from <Zone>"` source zones inside leading hypothetical `"if ... would ..."`
    /// condition chunks (e.g. `"if a monster would be Special Summoned from the Extra Deck"`).
    #[serde(default)]
    pub hypothetical_if_would_zones_mask: u16,
    /// True when the sub-clause carries an explicit temporary duration bound (`"until ..."`,
    /// `"for the rest of this/that turn"`, `"this turn"`, `"that turn"`), indicating a
    /// turn/phase-scoped modifier rather than an indefinite continuous field aura.
    #[serde(default)]
    pub has_temporary_duration: bool,
    /// True when the sub-clause carries a single-battle duration framing (`"For that battle"`,
    /// `"During that battle"`, `"In that battle"`), scoping protection to one battling monster
    /// rather than a field-wide aura.
    #[serde(default)]
    pub has_single_battle_duration: bool,
    /// True when the sub-clause carries a one-shot `"until the end of this turn / the Battle Phase /
    /// the Damage Step / your opponent's turn"` snapshot bound (as opposed to dynamic `"this turn"`,
    /// `"for the rest of this turn"`, or continuous field auras).
    #[serde(default)]
    pub has_until_end_snapshot_duration: bool,
    /// True when the sub-clause carries a permanent `"for the rest of this Duel"` duration
    /// (e.g. `Dominus Impulse`, `Time-Tearing Morganite`), distinct from turn-expiring temporary durations.
    #[serde(default)]
    pub has_rest_of_duel_duration: bool,
    /// True when the sub-clause explicitly modifies `"face-up"` cards on the field
    /// (distinguishing one-shot face-up card snapshots from universal `"all other card effects"` /
    /// `"all Trap effects"` lingering negates).
    #[serde(default)]
    pub targets_face_up_cards: bool,
    /// True when the sub-clause begins with a leading `"when ..."` conditional clause
    /// (without a colon), distinguishing continuous trigger adjustments from static auras.
    #[serde(default)]
    pub has_when_condition_prefix: bool,
    /// Bitmask of concrete source zones (`Field`, `MonsterZone`, `SpellTrapZone`, `Hand`, `Deck`,
    /// `ExtraDeck`) extracted from a passive nominal subject's `"sent from <Zone(s)>"` modifier
    /// (e.g., `"from the hand or Main Deck"` -> `Hand | Deck`).
    #[serde(default)]
    pub restricted_sent_from_zones_mask: u16,
    /// True when a passive nominal subject carries an explicit source-restricted `"sent from <Zone>"`
    /// participial modifier (`restricted_sent_from_zones_mask != 0`), distinguishing
    /// restricted-source GY redirects from global unrestricted redirects (`Macro Cosmos`).
    #[serde(default)]
    pub has_restricted_sent_from_source: bool,
    /// True when the sub-clause begins with an uncoloned `"If ..."` one-shot event trigger
    /// (e.g., `"If this card attacks, ..."`, `"If Summoned this way, ..."`)
    /// rather than a static field condition or persistent summon-method state.
    #[serde(default)]
    pub has_event_trigger_if_prefix: bool,
    /// True when the sub-clause begins with an uncoloned `"If ... was [Fusion/Synchro/Xyz/Link/Ritual/Tribute/Special/Normal] Summoned ..."`
    /// persistent summon-method state predicate (continuous protection auras stay active,
    /// while single-card base-stat setters like `Gladiator Beast Laquari` are still excluded).
    #[serde(default)]
    pub has_summon_method_if_prefix: bool,
    /// True when the sub-clause targets a one-shot `"currently control(s)"` / `"currently on the field"`
    /// snapshot group (`Hero Flash!!`, `Infestation Pandemic`) that Lua applies via `EFFECT_TYPE_SINGLE`.
    #[serde(default)]
    pub is_currently_controlled_snapshot: bool,
    /// True when the sub-clause is conditioned on this card being equipped
    /// (`"While this card is an Equip Card, ..."`, `"While this card is equipped to a monster, ..."`).
    #[serde(default)]
    pub is_while_equipped_condition: bool,
    /// True when the main clause explicitly targets a plural / board-wide group of cards
    /// (`"all monsters your opponent controls"`, `"all other Spell/Trap effects"`,
    /// `"Level 7 or higher Synchro Monsters you control"`) rather than a single card
    /// (`"your monster's ATK"`, `"that opponent's monster"`).
    #[serde(default)]
    pub is_plural_field_group: bool,
}

/// Grammatical card/item class affected or referenced by a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AffectedItemClass {
    #[default]
    Unspecified,
    AnyCard,
    Monster,
    MainDeckMonster,
    ExtraDeckMonster,
    SpellTrap,
    Token,
    HandCard,
    TopOfDeck,
}

/// Semantic classification of a condition clause's trigger or timing window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TriggerKind {
    #[default]
    None,
    OnSummon,
    GyOrBanishEvent,
    PhaseEvent,
    ActivationResponse,
    BattleOrDamageEvent,
    StateEvent,
}

/// Once-per-turn or once-per-duel restriction scope parsed inside a sentence or clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OptScope {
    #[default]
    None,
    SoftOncePerTurn,
    HardOncePerTurnUse,
    HardOncePerTurnActivate,
    OncePerDuel,
    OncePerChain,
    OnceWhileFaceUp,
}

/// Scope of an active or passive negation clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NegateScope {
    #[default]
    None,
    OmniCardOrEffect,
    ConditionalCardOrEffect,
    BoardCardEffects,
    MonsterEffect,
    SpellTrapCardOrEffect,
    Summon,
    Attack,
    ActivationOnly,
}

/// Polarity of a resolution sub-clause (active action vs. prohibition, protection, unrespondable, or drawback).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ClausePolarity {
    #[default]
    ActiveAction,
    Prohibition,
    Protection,
    Unrespondable,
    SelfSummonDrawback,
}

/// Modal `●` bullet attached to a parent `NumberedEffect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModalBullet {
    pub span: Span,
    pub leading_trivia_and_marker: Span,
    pub sentence: ParsedSentence,
    #[serde(default)]
    pub trailing_sentences: Vec<ParsedSentence>,
}

impl ModalBullet {
    #[inline]
    pub fn all_sentences(&self) -> impl Iterator<Item = &ParsedSentence> {
        std::iter::once(&self.sentence).chain(self.trailing_sentences.iter())
    }

    #[inline]
    pub fn all_sentences_mut(&mut self) -> impl Iterator<Item = &mut ParsedSentence> {
        std::iter::once(&mut self.sentence).chain(self.trailing_sentences.iter_mut())
    }

    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        if !self.leading_trivia_and_marker.is_empty() {
            out.push(self.leading_trivia_and_marker);
        }
        for s in self.all_sentences() {
            s.collect_leaf_spans(out);
        }
    }
}

/// A parsed PSCT sentence split into Condition (`:`), Cost/Target (`;`), and Resolution sub-clauses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedSentence {
    pub span: Span,
    pub leading_trivia: Span,
    pub condition: Option<ConditionClause>,
    pub cost_or_target: Option<CostOrTargetClause>,
    pub resolution: ResolutionClause,
    pub trailing_trivia: Span,
    #[serde(default)]
    pub opt_scope: OptScope,
    #[serde(default)]
    pub is_optional_when: bool,
    #[serde(default)]
    pub is_destruction_replacement: bool,
    #[serde(default)]
    pub is_trap_hand_activation: bool,
    #[serde(default)]
    pub is_spell_hand_activation: bool,
    #[serde(default)]
    pub is_trap_set_turn_activation: bool,
    #[serde(default)]
    pub is_quick_effect_continuation: bool,
    #[serde(default)]
    pub is_conditional_name_alias: bool,
    #[serde(default)]
    pub starts_with_activate_this_card: bool,
    #[serde(default)]
    pub is_otherwise_fallback: bool,
    #[serde(default)]
    pub is_must_be_in_gy_to_activate: bool,
    /// True when this preamble sentence grants its bullet effect(s) to an Extra Deck monster
    /// that uses this card as material (`"An Xyz Monster that has this card as material gains this effect"`).
    #[serde(default)]
    pub grants_material_effect_bullets: bool,
    /// True when this non-activated preamble sentence grants bulleted `EFFECT_TYPE_XMATERIAL`
    /// effects to an Xyz Monster that has this card as material.
    #[serde(default)]
    pub grants_xmaterial_effect_bullets: bool,
    /// True when this non-activated preamble sentence grants self bullets gated by
    /// `EFFECT_MATERIAL_CHECK` / Tribute-material identity (`Super-Electromagnetic Voltech Dragon`,
    /// `Ancient Gear Gadjiltron Chimera`, `GMX - COMPREX`).
    #[serde(default)]
    pub grants_material_check_bullets: bool,
    /// True when this sentence grants bulleted effects via `EFFECT_TYPE_GRANT` to controlled or
    /// on-field monsters (`"\"Ryu-Ge\" Pendulum Monsters ... that you control, gain this effect."`).
    #[serde(default)]
    pub grants_field_monster_effect_bullets: bool,
    /// True when this sentence establishes the equipped monster as the grammatical subject
    /// (`"Equip only to ..."` / `"You can only equip this card to ..."`), enabling anaphoric
    /// `"It ..."` rules in the immediately following sentence on an Equip Spell.
    #[serde(default)]
    pub establishes_equip_subject: bool,
    /// True when this sentence grants continuous/lingering bulleted effects onto this card or an
    /// equipped monster (`"this card gains this effect."`, `"as an Equip Spell with these effects."`,
    /// `"this card gets the appropriate effect:"`, `"apply this effect until the end of"`).
    #[serde(default)]
    pub grants_continuous_effect_bullets: bool,
    /// True when this sentence grants permission to activate a Trap/Quick-Play Spell the turn it was Set
    /// (e.g. `Labrynth Cooclock`: `"this turn, you can activate 1 Normal Trap Card that was Set this turn"`).
    #[serde(default)]
    pub grants_set_turn_trap_activation: bool,
    /// True when this sentence carries a trailing inline `"(this is a Quick Effect)"` marker
    /// inside its resolution clause (e.g., `Chow Chow Chan`, `Crystron Quan`, `U.A. Perfect Ace`).
    #[serde(default)]
    pub is_quick_effect_inline: bool,
    /// True when this standalone continuation sentence grants same-turn activation anaphorically
    /// (`"It can be activated this turn."`, `"They can be activated this turn."`, `"These Set ..."`).
    #[serde(default)]
    pub is_anaphoric_set_turn_grant: bool,
}

impl ParsedSentence {
    pub fn is_activated(&self) -> bool {
        self.condition
            .as_ref()
            .is_some_and(|c| !c.is_bullet_label_only)
            || self.cost_or_target.is_some()
    }

    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        if !self.leading_trivia.is_empty() {
            out.push(self.leading_trivia);
        }
        if let Some(cond) = &self.condition {
            for leaf in &cond.leaves {
                out.push(leaf.span);
            }
            out.push(cond.colon_span);
        }
        if let Some(cost) = &self.cost_or_target {
            for leaf in &cost.leaves {
                out.push(leaf.span);
            }
            out.push(cost.semicolon_span);
        }
        self.resolution.collect_leaf_spans(out);
        if !self.trailing_trivia.is_empty() {
            out.push(self.trailing_trivia);
        }
    }

    pub fn collect_entities<'a>(&'a self, out: &mut Vec<&'a AnnotatedSpan>) {
        if let Some(cond) = &self.condition {
            for leaf in &cond.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
        if let Some(cost) = &self.cost_or_target {
            for leaf in &cost.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
        for sub in &self.resolution.sub_clauses {
            for leaf in &sub.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
    }

    pub fn collect_visual_steps<'a>(&'a self, out: &mut Vec<&'a VisualStep>) {
        if let Some(cond) = &self.condition {
            out.extend(cond.visual_steps.iter());
        }
        if let Some(cost) = &self.cost_or_target {
            out.extend(cost.visual_steps.iter());
        }
        for sub in &self.resolution.sub_clauses {
            out.extend(sub.visual_steps.iter());
        }
    }

    /// Collects all extracted `CardQuery` filters across Condition, Cost/Target, and Resolution sub-clauses.
    pub fn all_queries(&self) -> Vec<&CardQuery> {
        let mut out = Vec::new();
        if let Some(cond) = &self.condition {
            out.extend(cond.queries.iter());
        }
        if let Some(cost) = &self.cost_or_target {
            out.extend(cost.queries.iter());
        }
        for sub in &self.resolution.sub_clauses {
            out.extend(sub.queries.iter());
        }
        out
    }
}

/// Clause preceding `:` (Activation condition, trigger timing, or soft OPT).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionClause {
    pub span: Span,
    pub colon_span: Span,
    pub leaves: Vec<AnnotatedSpan>,
    pub is_quick_effect: bool,
    #[serde(default)]
    pub trigger_kind: TriggerKind,
    #[serde(default)]
    pub can_miss_timing_when: bool,
    #[serde(default)]
    pub is_umbrella_negation: bool,
    #[serde(default)]
    pub is_conditional_mechanic_negation: bool,
    #[serde(default)]
    pub is_bullet_label_only: bool,
    #[serde(default)]
    pub activates_from_hand: bool,
    #[serde(default)]
    pub is_gy_or_banished_self: bool,
    #[serde(default)]
    pub self_in_hand: bool,
    #[serde(default)]
    pub self_in_gy: bool,
    #[serde(default)]
    pub self_in_banished: bool,
    #[serde(default)]
    pub self_on_field: bool,
    #[serde(default)]
    pub self_destroyed: bool,
    #[serde(default)]
    pub self_tributed: bool,
    #[serde(default)]
    pub self_discarded: bool,
    /// `true` for delayed End-Phase self-Tributed triggers
    /// (`"during the End Phase, if this card was Tributed this turn"`).
    /// Resolved to `SelfOriginKind::Gy` only in `CardType`-aware passes when `!is_pendulum`.
    #[serde(default)]
    pub self_tributed_end_phase_delayed: bool,
    /// `true` for self-destruction triggers while equipped to a monster
    /// (`"destroyed ... while equipped to"`).
    /// Resolved to `SelfOriginKind::Gy` only in `CardType`-aware passes when `!is_pendulum`.
    #[serde(default)]
    pub self_destroyed_while_equipped: bool,
    #[serde(default)]
    pub is_trap_gy_fast_condition: bool,
    #[serde(default)]
    pub is_opponent_trigger: bool,
    #[serde(default)]
    pub is_card_activation_window: bool,
    /// Structured activation phase window extracted strictly from Condition (`:`) clauses
    /// (`During the Standby Phase:`, `During your Main Phase:`, `During the End Phase:`).
    #[serde(default)]
    pub activation_phase: Option<crate::visualizer::DuelPhase>,
    /// `true` when this Condition clause represents an Ignition-eligible Main Phase / OPT / state guard
    /// rather than a triggered event (`Fusion Gate`, `Mausoleum of the Emperor`, `Once per turn:`).
    #[serde(default)]
    pub is_ignition_condition: bool,
    #[serde(default)]
    pub is_damage_step_window: bool,
    #[serde(default)]
    pub excludes_damage_step: bool,
    #[serde(default)]
    pub context_item_class: AffectedItemClass,
    /// Structured Extra Deck / Ritual summon mechanic detected on an explicit summon-trigger
    /// condition (`"When you Xyz Summon..."`, `"Each time you Synchro Summon..."`).
    #[serde(default)]
    pub trigger_summon_mechanic: SummonMechanic,
    #[serde(default)]
    pub opt_scope: OptScope,
    #[serde(default)]
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
}

/// Clause preceding `;` (Costs paid at activation and target declarations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostOrTargetClause {
    pub span: Span,
    pub semicolon_span: Span,
    pub leaves: Vec<AnnotatedSpan>,
    pub is_quick_effect: bool,
    pub targets: bool,
    #[serde(default)]
    pub starts_with_you_can: bool,
    #[serde(default)]
    pub target_zones: Vec<DuelZone>,
    #[serde(default)]
    pub target_controller: TargetController,
    #[serde(default)]
    pub target_item_class: AffectedItemClass,
    #[serde(default)]
    pub activates_from_hand_self: bool,
    #[serde(default)]
    pub banishes_self_from_gy: bool,
    #[serde(default)]
    pub declares_card_name: bool,
    #[serde(default)]
    pub reveals_for_cost: bool,
    #[serde(default)]
    pub pays_lp_for_cost: bool,
    #[serde(default)]
    pub removes_counter_for_cost: bool,
    #[serde(default)]
    pub is_modal_preamble: bool,
    #[serde(default)]
    pub is_sequential_bullet_preamble: bool,
    #[serde(default)]
    pub excludes_damage_step: bool,
    /// Explicit prohibition zones extracted from parenthetical self-locks inside the cost/activation
    /// clause (e.g. `"(also you cannot Special Summon from the Extra Deck for the rest of this turn)"`).
    #[serde(default)]
    pub paren_self_lock_zones_mask: u16,
    /// True when the cost/preamble clause itself carries a lingering field-wide attack or
    /// activation lock (`Sacred Spirit Sword Aiwass`, `Clown Crew Soiree Operations`).
    #[serde(default)]
    pub has_field_lock: bool,
    /// Exact count of unused zones chosen in a physical zone-lock cost/selection clause
    /// (e.g. `"choose 1 unused Main Monster Zone or Spell & Trap Zone"` -> `1`).
    #[serde(default)]
    pub selected_zone_count: u8,
    #[serde(default)]
    pub summary_label: String,
    #[serde(default)]
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
}

/// Clause after `:` / `;` (or entire sentence for continuous/non-activated effects).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionClause {
    pub span: Span,
    pub sub_clauses: Vec<ResolutionSubClause>,
    #[serde(default)]
    pub starts_with_you_can: bool,
    #[serde(default)]
    pub mentions_main_deck: bool,
    #[serde(default)]
    pub is_modal_preamble: bool,
    #[serde(default)]
    pub is_sequential_bullet_preamble: bool,
    #[serde(default)]
    pub summary_label: String,
}

impl ResolutionClause {
    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        for sub in &self.sub_clauses {
            if let Some(conj) = &sub.leading_conjunction {
                out.push(conj.span);
            }
            for leaf in &sub.leaves {
                out.push(leaf.span);
            }
        }
    }
}

/// Sub-clause inside a resolution, potentially joined by an official PSCT conjunction.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionSubClause {
    pub span: Span,
    pub leading_conjunction: Option<ConjunctionToken>,
    pub leaves: Vec<AnnotatedSpan>,
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
    #[serde(default)]
    pub polarity: ClausePolarity,
    #[serde(default)]
    pub passive_negate_scope: NegateScope,
    #[serde(default)]
    pub is_target_immune: bool,
    #[serde(default)]
    pub is_destruction_immune: bool,
    #[serde(default)]
    pub is_unaffected: bool,
    #[serde(default)]
    /// `true` when the clause prevents chain responses (`"in response to"`) or negation (`"cannot be negated"`).
    pub is_unrespondable: bool,
    /// `true` specifically for negation-immunity clauses (`"cannot be negated"`), distinct from
    /// chain-response locks (`"in response to"`).
    #[serde(default)]
    pub is_negation_immune: bool,
    #[serde(default)]
    pub is_self_lock: bool,
    #[serde(default)]
    pub is_floodgate: bool,
    #[serde(default)]
    pub is_tribute_removal: bool,
    #[serde(default)]
    pub is_control_or_st_place_removal: bool,
    #[serde(default)]
    pub is_hand_rip: bool,
    #[serde(default)]
    pub is_direct_st_set: bool,
    #[serde(default, alias = "is_quick_extra_summon")]
    pub performs_extra_deck_summon: bool,
    #[serde(default)]
    pub is_deck_search: bool,
    #[serde(default)]
    pub is_grave_banish_recovery: bool,
    #[serde(default)]
    pub is_non_targeting_opponent_choice: bool,
    #[serde(default)]
    pub is_battle_indestructible: bool,
    /// `true` for mutual battle protection (`"neither can be destroyed by that battle"`) or
    /// count-limited protection (`"The first time ... would be destroyed ... each turn"`),
    /// which always project `OnField` (`EFFECT_TYPE_FIELD` / `EFFECT_INDESTRUCTABLE_COUNT`).
    #[serde(default)]
    pub is_mutual_or_count_battle_prot: bool,
    #[serde(default)]
    pub is_attack_target_immune: bool,
    /// `true` for attack prohibitions or compulsions (`"cannot attack"`, `"can only attack"`,
    /// `"must attack"`, `"cannot select ... as an attack target"`).
    #[serde(default)]
    pub is_attack_lock: bool,
    /// `true` specifically for field-wide / group / battle-target attack locks
    /// (`"monsters you control cannot attack"`, `"your monsters cannot attack"`,
    /// `"can only attack with"`, `"must attack"`, `"cannot target/select ... for attacks"`),
    /// excluding single-card `"it cannot attack"`, `"this card cannot attack"`, and subjectless `"Cannot attack"`.
    #[serde(default)]
    pub is_field_wide_attack_lock: bool,
    /// `true` for optional reactive `"you can negate"` clauses (e.g. Dinomist Pendulum effects),
    /// distinguishing them from continuous mandatory `EFFECT_DISABLE` auras.
    #[serde(default)]
    pub is_optional_you_can_negate: bool,
    /// `true` for battle-destruction negate triggers (`"Negate the effects of [a] monster(s) destroyed by battle..."`),
    /// which use `EVENT_BATTLED` in Lua rather than a static `OnField` `EFFECT_DISABLE` aura.
    #[serde(default)]
    pub is_battle_destroyed_negate: bool,
    /// `true` when this sub-clause equips this card itself to a monster (`"equip this card ... to ..."`).
    #[serde(default)]
    pub equips_self: bool,
    /// `true` for `"can attack while in [face-up] Defense Position"` (`EFFECT_DEFENSE_ATTACK`).
    #[serde(default)]
    pub is_defense_attack: bool,
    /// `true` for banish immunity (`"cannot be banished"`, `"cannot be destroyed, or banished"`).
    #[serde(default)]
    pub is_banish_immune: bool,
    /// `true` for continuous battle-calculation stat modifiers or continuous battle-phase
    /// monster-effect negations (`"When an Xyz Monster battles..., ... during damage calculation only"`,
    /// `"If ... battles an opponent's monster, ... has its effects negated during the Battle Phase"`).
    #[serde(default)]
    pub is_battle_damage_calc_stat_aura: bool,
    /// `true` for continuous non-activated battle/attack rules (`"cannot destroy monsters by battle"`,
    /// `"gains 1 additional attack each Battle Phase"`, continuous `"cannot declare an attack"` locks).
    #[serde(default)]
    pub is_continuous_battle_rule_aura: bool,
    /// `true` for continuous non-activated field monster-rule modifiers (Gemini `"becomes an Effect Monster"`,
    /// `"equipped monster ... treated as ..."`, `"Fusion Materials are treated as ..."`, continuous self-targeting Spell negation).
    #[serde(default)]
    pub is_continuous_field_modifier_aura: bool,
    /// `true` for continuous non-activated clauses whose grammatical subject is the equipped monster
    /// (`"The equipped monster ..."`, `"A monster equipped with this card ..."`).
    #[serde(default)]
    pub is_continuous_equip_subject_rule: bool,
    /// `true` for non-activated clauses beginning with anaphoric subject pronoun `"It ..."`,
    /// which inherits the equipped-monster subject when immediately following `"Equip only to ..."`.
    #[serde(default)]
    pub starts_with_anaphoric_it_subject: bool,
    /// `true` for continuous Link Material zone-extension rules (`EFFECT_EXTRA_LINK_MATERIAL`:
    /// `"you can also use ... as Link Material"` / `"for its Link Summon"`). Never set for
    /// Continuous Spell Fusion Material extensions.
    #[serde(default)]
    pub is_extra_link_material_aura: bool,
    /// `true` for live-recalculated stat scaling (`"gains 300 DEF for each ... in your GY"`),
    /// distinguishing continuous `EFFECT_FLAG_SINGLE_RANGE` scaling from one-time stat setters.
    #[serde(default)]
    pub is_dynamic_stat_scaling: bool,
    /// `true` for inline `"as an Equip Spell/Card that gives ..."` clauses attached to an active `Equip` step.
    #[serde(default)]
    pub has_inline_equip_stat_grant: bool,
    /// `true` for continuous hand-reveal auras (`"keep your/their hand(s) revealed"`, `"play with their hand revealed"`).
    #[serde(default)]
    pub is_hand_reveal_aura: bool,
    /// `true` for field-group destruction replacement (`"if a [monster/card](s) you control/on the field would be destroyed..."`).
    #[serde(default)]
    pub is_field_group_destruction_replacement: bool,
    /// `true` when the sub-clause opens with `"If you do,"` / `"If you did,"` continuing a prior activated sentence.
    #[serde(default)]
    pub is_continuation_if_you_do: bool,
    /// `true` for resolve-time chain-solving negation (`"that resolves"`, `"effect resolves"`).
    #[serde(default)]
    pub is_resolve_negate_trigger: bool,
    /// `true` for optional material-treatment procs (`"you can treat ... as a Tuner"`).
    #[serde(default)]
    pub is_optional_you_can_treat: bool,
    /// `true` for continuous on-field non-Tuner treatment (`EFFECT_NONTUNER`:
    /// `"If this card you control would be used as Synchro Material, you can treat it as a non-Tuner"`).
    #[serde(default)]
    pub is_non_tuner_material_aura: bool,
    /// `true` for Fusion Material substitute auras (`EFFECT_FUSION_SUBSTITUTE`:
    /// `"This card can be used as a substitute for any 1 Fusion Material..."` -> `[Hand, Field, GY]`).
    #[serde(default)]
    pub is_fusion_substitute_aura: bool,
    /// `true` for continuous piercing battle-damage auras granted to controlled monsters
    /// (`"if a/your [X] monster you control attacks a Defense Position monster, inflict piercing..."`).
    #[serde(default)]
    pub is_field_piercing_aura: bool,
    /// `true` for continuous max-field-card-limit floodgates (`Spatial Collapse`).
    #[serde(default)]
    pub is_max_field_limit_floodgate: bool,
    /// `true` for physical zone/column usage locks (`Iron Dragon Tiamaton`, `Phantom Dragon`,
    /// `Lane Restriction`, `Sour Scheduling - Red Vinegar Vamoose`).
    #[serde(default)]
    pub is_physical_zone_lock: bool,
    /// `true` for any visual physical zone-lock predicate (`"Monster Card Zone cannot be used"`,
    /// `"that zone cannot be used"`, `"those zones cannot be used"`, `"unused Monster Zones
    /// this card points to cannot be used"`, etc.), decoupled from Lua `aura_scope_zones` gating.
    #[serde(default)]
    pub is_visual_zone_lock: bool,
    /// `true` for control-switch immunity (`"Control of this card/it cannot switch"`).
    #[serde(default)]
    pub is_control_switch_immune: bool,
    /// `true` for continuous activation cost-exemption rules (`Guiding Ariadne`:
    /// `"You do not pay LP to activate Counter Trap Cards."`, `"You do not discard to activate ..."`).
    #[serde(default)]
    pub is_cost_exemption_rule: bool,
    /// `true` for lingering zone-wide card negates (`Beyond the Pendulum`, `PenduLuMoon`:
    /// `"the effects of any cards in your Pendulum Zones are negated"`).
    #[serde(default)]
    pub has_lingering_zone_negate: bool,
    /// `true` for lingering/continuous on-field activation locks (`"cannot activate the effects of
    /// monsters on the field"`, `"cards in your Pendulum Zones cannot activate their effects"`).
    #[serde(default)]
    pub is_field_activation_lock: bool,
    /// `true` when this sub-clause explicitly references a prior activated effect (`"by this effect"` / `"with this effect"`).
    #[serde(default)]
    pub references_prior_effect: bool,
    #[serde(default)]
    pub is_damage_prevention: bool,
    /// `true` when `is_damage_prevention` is self-only battle damage avoidance
    /// (`"battles/attacks involving this card"` -> `EFFECT_TYPE_SINGLE`, no field aura scope).
    #[serde(default)]
    pub is_damage_prevention_self_battle: bool,
    /// `true` when `is_damage_prevention` is player-level effect damage prevention
    /// (`"neither player takes any effect damage"` -> `EFFECT_FLAG_PLAYER_TARGET`, no MZONE scope).
    #[serde(default)]
    pub is_damage_prevention_player_effect: bool,
    /// `true` for passive un-tributable card restrictions (`"cannot be Tributed"` -> `EFFECT_UNRELEASABLE_SUM` + `SetRange(LOCATION_MZONE)`).
    #[serde(default)]
    pub is_unreleasable: bool,
    #[serde(default)]
    pub is_piercing: bool,
    #[serde(default)]
    pub is_direct_attack: bool,
    #[serde(default)]
    pub is_multi_attack: bool,
    /// `true` for monster-only multi-attack (`"can make up to 2 attacks on monsters"` ->
    /// `EFFECT_EXTRA_ATTACK_MONSTER` with `SetRange(LOCATION_MZONE)`).
    #[serde(default)]
    pub is_extra_attack_on_monsters: bool,
    /// `true` for effects granted to a monster Summoned using this card as material
    /// (`"The monster Ritual Summoned using this card..."`, `"A Link Monster that used this card as material..."`).
    #[serde(default)]
    pub is_material_granted_effect: bool,
    /// `true` for unconditional deck/everywhere name aliases (`"This card's name is also treated as..."`
    /// without a `"while ... on the field"` presence clause).
    #[serde(default)]
    pub is_always_on_code_alias: bool,
    #[serde(default)]
    pub is_extra_normal_summon: bool,
    #[serde(default)]
    pub is_material_extension: bool,
    #[serde(default)]
    pub ignores_summon_conditions: bool,
    /// `true` when this prohibition clause forbids Normal/Special/Flip Summoning
    /// (`EFFECT_CANNOT_SPECIAL_SUMMON` / `EFFECT_CANNOT_SUMMON`), even with zero visual steps.
    #[serde(default)]
    pub is_summon_lock: bool,
    /// `true` when protection applies only to a single monster (`1 <NP>`) or a single battle
    /// (`"for that battle"` / `"by that battle"`, e.g. `Dinowrestler Martial Ampelo`).
    #[serde(default)]
    pub is_single_target_protection: bool,
    /// `true` for lingering negates scoped strictly to activated effects without an on-field clause
    /// (`"negate the activated effects"` without `"on the field"`, e.g. `Dark Magic Talisman`).
    #[serde(default)]
    pub is_activated_effects_only_negate: bool,
    /// `true` for optional `"you can change"` position-change actions (not continuous auras).
    #[serde(default)]
    pub is_optional_you_can_change: bool,
    /// `true` for universal count-limited battle/destruction protection across each controlled or
    /// opponent's monster (`"the first time each ... monster ... would be destroyed, it is not destroyed"`).
    #[serde(default)]
    pub is_each_monster_count_prot: bool,
    /// `true` for pure parenthetical reminder clauses (e.g., `"(This card is also still a Trap.)"`).
    #[serde(default)]
    pub is_parenthetical_only: bool,
    /// `true` for continuous Normal Summon Tribute-requirement rules scoped to the Hand
    /// (`EFFECT_LIMIT_SUMMON_PROC` on `LOCATION_HAND`, e.g. `Leo Wizard the Dark Fiend`).
    #[serde(default)]
    pub is_hand_summon_rule_aura: bool,
    /// `true` for continuous GY Special Summon cost restrictions (`EFFECT_SPSUMMON_COST` on
    /// `LOCATION_GRAVE`, e.g. `"This card cannot be Special Summoned from the GY, unless you Tribute..."`).
    #[serde(default)]
    pub is_gy_summon_cost_aura: bool,
    /// `true` for Xyz Summon material-level treatment rules (`EFFECT_XYZ_LEVEL`, e.g.
    /// `Star Drawing`, `Eclipse Twins`, `Satellarknight Capella`).
    #[serde(default)]
    pub is_xyz_level_treatment: bool,
    /// `true` for GY-replacement redirect clauses (`"instead of going to the GY"`,
    /// `"instead of being sent to the GY"`, e.g. `Amazoness Trainee`, `Grave Protector`).
    #[serde(default)]
    pub is_gy_replacement_redirect: bool,
    /// `true` when this clause prohibits activating cards or effects (`"cannot activate"`,
    /// `"cannot be activated"`, `"must [first] be Set"`), distinct from continuous effect negation.
    #[serde(default)]
    pub is_activation_prohibition: bool,
    /// `true` when this clause prohibits banishing cards (`"cannot banish"`, `"cannot be banished"`).
    #[serde(default)]
    pub is_banish_prohibition: bool,
    /// `true` when the prohibition modal directly governs a Summon verb (excluding temporal
    /// `"when a monster is Fusion Summoned"` suffixes on activation locks like `Branded Lost`).
    #[serde(default)]
    pub is_direct_summon_prohibition: bool,
    /// `true` when the clause prohibits using a monster as Summon material
    /// (`"cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon"`,
    /// `"or used as material for a ... Summon"`).
    #[serde(default)]
    pub is_material_lock: bool,
    /// `true` for target/zone selection eligibility rules (`"You cannot select a zone that is occupied..."`
    /// on `Ground Collapse`), which are not gameplay self-locks.
    #[serde(default)]
    pub is_zone_select_eligibility_rule: bool,
    /// Card category strictly inside the prohibition predicate (excluding leading `"If ...,"`
    /// conditions and trailing `"when ..."`/`"except ..."` clauses), e.g. `SpellTrap` on
    /// `Secret Village of the Spellcasters`, `Anti-Spell Fragrance`, `Red Reboot`; `Monster` on `Mystic Mine`.
    #[serde(default)]
    pub prohibition_item_class: AffectedItemClass,
    /// Exact count (`1..=5`) of zones chosen in a zone-lock selection sentence
    /// (`"Choose up to 3 ... Monster Zones"` -> `3`, `"Choose up to 2 ..."` -> `2`, `"Select 2 ..."` -> `2`).
    #[serde(default)]
    pub selected_zone_count: u8,
    /// `true` when the protection clause strictly protects `"this card"` (its grammatical subject
    /// or direct object is `"this [...] card"`, excluding `"this card points to"` / `"except this card"`).
    #[serde(default)]
    pub is_self_card_protection: bool,
    /// `true` when `is_attack_target_immune` strictly protects `"this card"` (e.g., `"cannot target
    /// this card for attacks"` on `Ultimaya Tzolkin`, `Sphere Mode`, `Command Knight`, `Otoshidamashi`),
    /// distinct from multi-monster attack-target shields (`Avramax`, `Watthopper`).
    #[serde(default)]
    pub is_self_attack_target_immune: bool,
    /// `true` when the sub-clause's grammatical subject or object refers to monsters/cards this
    /// Link Monster points to (`"monsters this card points to"`, `"linked to this card"`), even in
    /// non-protection clauses (e.g., `Excode Talker` stat gain preceding `"also they cannot be destroyed"`).
    #[serde(default)]
    pub is_linked_target_subject: bool,
    /// `true` when a protection clause protects cards/monsters this Link Monster points to
    /// (`"monsters this card points to"` on `Spright Elf`, `Protocol Gardna`).
    #[serde(default)]
    pub is_linked_target_protection: bool,
    /// `true` when this resolution sub-clause explicitly excludes the Damage Step
    /// (`"(except during the Damage Step)"`, e.g., `Soul Union`, `Supreme King Dragon Lightwurm`).
    #[serde(default)]
    pub excludes_damage_step: bool,
    #[serde(default)]
    pub location_semantics: ClauseLocationSemantics,
    #[serde(default)]
    pub summary_label: String,
}

impl ResolutionSubClause {
    /// Returns the byte span of the sub-clause body excluding any `leading_conjunction`.
    #[inline]
    pub const fn body_span(&self) -> Span {
        match &self.leading_conjunction {
            Some(conj) => Span::new(conj.span.end, self.span.end),
            None => self.span,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConjunctionToken {
    pub span: Span,
    pub kind: ConjunctionKind,
}

/// The official PSCT resolution conjunctions and their timing/causal semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConjunctionKind {
    /// `", and if you do, "` — Simultaneous timeline, A required for B.
    AndIfYouDo,
    /// `", then "` — Sequential timeline, A required for B.
    Then,
    /// `", also "` — Simultaneous timeline, A and B independent.
    Also,
    /// `", also, after that, "` — Sequential timeline, A and B independent.
    AlsoAfterThat,
    /// `" and "` within a dual verb phrase — Simultaneous timeline, both required.
    And,
}

impl ConjunctionKind {
    pub fn timeline(self) -> ConjunctionTimeline {
        match self {
            ConjunctionKind::AndIfYouDo | ConjunctionKind::Also | ConjunctionKind::And => {
                ConjunctionTimeline::Simultaneous
            }
            ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat => {
                ConjunctionTimeline::Sequential
            }
        }
    }

    pub fn dependency(self) -> CausalDependency {
        match self {
            ConjunctionKind::AndIfYouDo | ConjunctionKind::Then => CausalDependency::ARequiredForB,
            ConjunctionKind::Also | ConjunctionKind::AlsoAfterThat => CausalDependency::Independent,
            ConjunctionKind::And => CausalDependency::AllRequired,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConjunctionTimeline {
    Simultaneous,
    Sequential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CausalDependency {
    ARequiredForB,
    Independent,
    AllRequired,
}

/// Leaf span annotated by Pass 3 (`ner.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotatedSpan {
    pub span: Span,
    pub entity: EntitySpan,
}

/// Disambiguated entity classification for a span of card text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntitySpan {
    PlainText,
    /// Exact reference to a specific card by canonical 8-digit Passcode (`"Dark Magician"`).
    /// Counts as `"mentions X"`!
    Card {
        id: u32,
        name: String,
    },
    /// Reference to an archetype (`"Dark Magician" monster`, `"Elemental HERO" Spell/Trap`).
    /// Does NOT count as `"mentions X"` per *The Eye of Timaeus* ruling.
    Archetype {
        name: String,
        setcode: Option<u16>,
        category_suffix: String,
    },
    /// Reference to a monster token (`"Kuriboh Token"`).
    Token {
        name: String,
    },
    /// Reference to a counter (`Spell Counter`, `"Predator Counter"`).
    Counter {
        name: String,
    },
    /// Interactive requirement filter span (`1 Spell/Trap that mentions "Dark Magician"`).
    Requirement {
        label: String,
        query: CardQuery,
    },
    /// Quick Effect marker (`(Quick Effect)`).
    QuickEffectMarker,
}
