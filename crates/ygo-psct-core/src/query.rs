use crate::db::CardIndex;
use crate::lexer::{
    tokenize_psct, ActionVerbToken, HeadCategory, LevelKind, SpannedToken, SubTypeToken, Token,
};
use crate::ner::{
    detect_archetype_context_with_card_check, is_counter_entity_name, is_token_entity_name,
};
use crate::types::{
    Attribute, CardData, CardType, ClauseActor, ClauseLocationSemantics, Race, Span,
    TargetController,
};
use crate::visualizer::{
    ActionKind, DuelZone, MoveReason, StepTiming, SubActionDetail, VisualStep,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use winnow::combinator::{alt, opt, repeat};
use winnow::error::{ContextError, ErrMode};
use winnow::prelude::*;
use winnow::token::any;

/// Zero-allocation case-insensitive ASCII substring check.
#[inline]
pub fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteParamParseError(pub &'static str);

impl fmt::Display for RouteParamParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CorpusCategoryFilter {
    #[default]
    All,
    Monster,
    MainDeckMonster,
    Spell,
    Trap,
    ExtraDeck,
    Pendulum,
}

impl CorpusCategoryFilter {
    pub fn code(self) -> &'static str {
        match self {
            CorpusCategoryFilter::All => "ALL",
            CorpusCategoryFilter::Monster => "MONSTER",
            CorpusCategoryFilter::MainDeckMonster => "MAINDECK",
            CorpusCategoryFilter::Spell => "SPELL",
            CorpusCategoryFilter::Trap => "TRAP",
            CorpusCategoryFilter::ExtraDeck => "EXTRADEK",
            CorpusCategoryFilter::Pendulum => "PENDULUM",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CorpusCategoryFilter::All => "All",
            CorpusCategoryFilter::Monster => "Monsters",
            CorpusCategoryFilter::MainDeckMonster => "Main Deck",
            CorpusCategoryFilter::Spell => "Spells",
            CorpusCategoryFilter::Trap => "Traps",
            CorpusCategoryFilter::ExtraDeck => "Extra Deck",
            CorpusCategoryFilter::Pendulum => "Pendulum",
        }
    }

    pub fn matches(self, bits: u32) -> bool {
        let ct = CardType::from_bits_truncate(bits);
        match self {
            CorpusCategoryFilter::All => true,
            CorpusCategoryFilter::Monster => ct.is_monster(),
            CorpusCategoryFilter::MainDeckMonster => ct.is_main_deck_monster(),
            CorpusCategoryFilter::Spell => ct.is_spell(),
            CorpusCategoryFilter::Trap => ct.is_trap(),
            CorpusCategoryFilter::ExtraDeck => ct.is_extra_deck(),
            CorpusCategoryFilter::Pendulum => ct.is_pendulum(),
        }
    }
}

/// Supported card sort fields across the Card Browser (`/browse`) and `RequirementDrawerView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CardSortField {
    #[default]
    Popularity,
    ReleaseDate,
    Name,
    Atk,
    Def,
    LevelRankLink,
    Scale,
    Centrality,
}

impl CardSortField {
    pub const ALL: &'static [CardSortField] = &[
        CardSortField::Popularity,
        CardSortField::ReleaseDate,
        CardSortField::Name,
        CardSortField::Atk,
        CardSortField::Def,
        CardSortField::LevelRankLink,
        CardSortField::Scale,
        CardSortField::Centrality,
    ];

    #[inline]
    pub const fn code(self) -> &'static str {
        match self {
            CardSortField::Popularity => "popularity",
            CardSortField::ReleaseDate => "release_date",
            CardSortField::Name => "name",
            CardSortField::Atk => "atk",
            CardSortField::Def => "def",
            CardSortField::LevelRankLink => "level",
            CardSortField::Scale => "scale",
            CardSortField::Centrality => "centrality",
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            CardSortField::Popularity => "Popularity",
            CardSortField::ReleaseDate => "Release Date",
            CardSortField::Name => "Name",
            CardSortField::Atk => "ATK",
            CardSortField::Def => "DEF",
            CardSortField::LevelRankLink => "Level / Rank / Link",
            CardSortField::Scale => "Pendulum Scale",
            CardSortField::Centrality => "Card Mentions",
        }
    }

    /// Returns the natural default sort direction when a user switches to `self`.
    #[inline]
    pub const fn default_direction(self) -> SortDirection {
        match self {
            CardSortField::Name => SortDirection::Asc,
            CardSortField::Popularity
            | CardSortField::ReleaseDate
            | CardSortField::Atk
            | CardSortField::Def
            | CardSortField::LevelRankLink
            | CardSortField::Scale
            | CardSortField::Centrality => SortDirection::Desc,
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim() {
            "popularity" | "pop" => Some(CardSortField::Popularity),
            "release_date" | "release" | "date" => Some(CardSortField::ReleaseDate),
            "name" => Some(CardSortField::Name),
            "atk" => Some(CardSortField::Atk),
            "def" => Some(CardSortField::Def),
            "level" | "level_rank_link" | "lv" => Some(CardSortField::LevelRankLink),
            "scale" => Some(CardSortField::Scale),
            "centrality" | "support" => Some(CardSortField::Centrality),
            _ => None,
        }
    }
}

/// Ascending or Descending sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SortDirection {
    Asc,
    #[default]
    Desc,
}

impl SortDirection {
    #[inline]
    pub const fn toggle(self) -> Self {
        match self {
            SortDirection::Asc => SortDirection::Desc,
            SortDirection::Desc => SortDirection::Asc,
        }
    }

    #[inline]
    pub const fn code(self) -> &'static str {
        match self {
            SortDirection::Asc => "asc",
            SortDirection::Desc => "desc",
        }
    }

    #[inline]
    pub const fn button_label(self) -> &'static str {
        match self {
            SortDirection::Asc => "↑ Asc",
            SortDirection::Desc => "↓ Desc",
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim() {
            "asc" | "ascending" => Some(SortDirection::Asc),
            "desc" | "descending" => Some(SortDirection::Desc),
            _ => None,
        }
    }
}

/// Zero-allocation borrowed card view for unified sorting across `CardData` and `CardSummary`.
#[derive(Debug, Clone, Copy)]
pub struct SortableCard<'a> {
    pub id: u32,
    pub name: &'a str,
    pub name_rank: u32,
    pub card_type: CardType,
    pub atk: i32,
    pub def: i32,
    pub level: u8,
    pub scale: Option<u8>,
    pub release_date: u16,
    pub popularity_score: u64,
    pub centrality_score: u32,
}

impl<'a> SortableCard<'a> {
    #[inline]
    pub const fn effective_release_date(&self) -> Option<u16> {
        if self.id > 100_000_000 && self.id != 99_999_999 {
            Some(crate::types::PRERELEASE_DATE_DAYS)
        } else if self.release_date > 0 {
            Some(self.release_date)
        } else {
            None
        }
    }
}

/// Zero-allocation case-insensitive ASCII name comparison with exact string and ID tie-breaking.
#[inline]
pub fn cmp_card_names_ascii_insensitive(
    a_name: &str,
    a_id: u32,
    b_name: &str,
    b_id: u32,
) -> std::cmp::Ordering {
    a_name
        .bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b_name.bytes().map(|c| c.to_ascii_lowercase()))
        .then_with(|| a_name.cmp(b_name))
        .then_with(|| a_id.cmp(&b_id))
}

#[inline]
pub fn cmp_sortable_names(a: &SortableCard<'_>, b: &SortableCard<'_>) -> std::cmp::Ordering {
    if a.name_rank > 0 && b.name_rank > 0 {
        a.name_rank.cmp(&b.name_rank)
    } else {
        cmp_card_names_ascii_insensitive(a.name, a.id, b.name, b.id)
    }
}

/// Compares two `SortableCard` entries according to `field` and `dir`.
/// Non-applicable cards (e.g., Spells/Traps during ATK/DEF/Level/Scale sorts, Link monsters during DEF sort,
/// or non-Pendulum monsters during Scale sort) always sort after applicable cards regardless of `Asc`/`Desc`.
#[inline]
pub fn compare_sortable_cards(
    a: &SortableCard<'_>,
    b: &SortableCard<'_>,
    field: CardSortField,
    dir: SortDirection,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match field {
        CardSortField::Popularity => {
            let ord = a
                .popularity_score
                .cmp(&b.popularity_score)
                .then_with(|| a.centrality_score.cmp(&b.centrality_score))
                .then_with(|| {
                    a.effective_release_date()
                        .unwrap_or(0)
                        .cmp(&b.effective_release_date().unwrap_or(0))
                });
            let dir_ord = match dir {
                SortDirection::Desc => ord.reverse(),
                SortDirection::Asc => ord,
            };
            dir_ord.then_with(|| cmp_sortable_names(a, b))
        }
        CardSortField::ReleaseDate => {
            match (a.effective_release_date(), b.effective_release_date()) {
                (Some(da), Some(db)) => {
                    let ord = da.cmp(&db).then_with(|| {
                        if da == crate::types::PRERELEASE_DATE_DAYS
                            && db == crate::types::PRERELEASE_DATE_DAYS
                        {
                            a.id.cmp(&b.id)
                        } else {
                            Ordering::Equal
                        }
                    });
                    let dir_ord = match dir {
                        SortDirection::Desc => ord.reverse(),
                        SortDirection::Asc => ord,
                    };
                    dir_ord
                        .then_with(|| b.popularity_score.cmp(&a.popularity_score))
                        .then_with(|| cmp_sortable_names(a, b))
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => b
                    .popularity_score
                    .cmp(&a.popularity_score)
                    .then_with(|| cmp_sortable_names(a, b)),
            }
        }
        CardSortField::Name => {
            let ord = cmp_sortable_names(a, b);
            match dir {
                SortDirection::Asc => ord,
                SortDirection::Desc => ord.reverse(),
            }
        }
        CardSortField::Atk => {
            let tier = |c: &SortableCard<'_>| -> u8 {
                if !c.card_type.is_monster() {
                    2
                } else if c.atk < 0 {
                    1
                } else {
                    0
                }
            };
            let ta = tier(a);
            let tb = tier(b);
            if ta != tb {
                return ta.cmp(&tb);
            }
            if ta == 0 {
                let ord = a.atk.cmp(&b.atk);
                let dir_ord = match dir {
                    SortDirection::Desc => ord.reverse(),
                    SortDirection::Asc => ord,
                };
                return dir_ord
                    .then_with(|| b.popularity_score.cmp(&a.popularity_score))
                    .then_with(|| cmp_sortable_names(a, b));
            }
            b.popularity_score
                .cmp(&a.popularity_score)
                .then_with(|| cmp_sortable_names(a, b))
        }
        CardSortField::Def => {
            let tier = |c: &SortableCard<'_>| -> u8 {
                if !c.card_type.is_monster() {
                    3
                } else if c.card_type.contains(CardType::LINK) {
                    2
                } else if c.def < 0 {
                    1
                } else {
                    0
                }
            };
            let ta = tier(a);
            let tb = tier(b);
            if ta != tb {
                return ta.cmp(&tb);
            }
            if ta == 0 {
                let ord = a.def.cmp(&b.def);
                let dir_ord = match dir {
                    SortDirection::Desc => ord.reverse(),
                    SortDirection::Asc => ord,
                };
                return dir_ord
                    .then_with(|| b.popularity_score.cmp(&a.popularity_score))
                    .then_with(|| cmp_sortable_names(a, b));
            }
            b.popularity_score
                .cmp(&a.popularity_score)
                .then_with(|| cmp_sortable_names(a, b))
        }
        CardSortField::LevelRankLink => {
            let ta = u8::from(!a.card_type.is_monster());
            let tb = u8::from(!b.card_type.is_monster());
            if ta != tb {
                return ta.cmp(&tb);
            }
            if ta == 0 {
                let ord = a.level.cmp(&b.level);
                let dir_ord = match dir {
                    SortDirection::Desc => ord.reverse(),
                    SortDirection::Asc => ord,
                };
                return dir_ord
                    .then_with(|| b.popularity_score.cmp(&a.popularity_score))
                    .then_with(|| cmp_sortable_names(a, b));
            }
            b.popularity_score
                .cmp(&a.popularity_score)
                .then_with(|| cmp_sortable_names(a, b))
        }
        CardSortField::Scale => {
            let scale_opt = |c: &SortableCard<'_>| -> Option<u8> {
                if c.card_type.is_pendulum() {
                    c.scale
                } else {
                    None
                }
            };
            match (scale_opt(a), scale_opt(b)) {
                (Some(sa), Some(sb)) => {
                    let ord = sa.cmp(&sb);
                    let dir_ord = match dir {
                        SortDirection::Desc => ord.reverse(),
                        SortDirection::Asc => ord,
                    };
                    dir_ord
                        .then_with(|| b.popularity_score.cmp(&a.popularity_score))
                        .then_with(|| cmp_sortable_names(a, b))
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => b
                    .popularity_score
                    .cmp(&a.popularity_score)
                    .then_with(|| cmp_sortable_names(a, b)),
            }
        }
        CardSortField::Centrality => {
            let ord = a
                .centrality_score
                .cmp(&b.centrality_score)
                .then_with(|| a.popularity_score.cmp(&b.popularity_score));
            let dir_ord = match dir {
                SortDirection::Desc => ord.reverse(),
                SortDirection::Asc => ord,
            };
            dir_ord.then_with(|| cmp_sortable_names(a, b))
        }
    }
}

/// Multi-faceted bitwise card filter and sort configuration over `CardData` and `CardSummary`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSearchFilter {
    pub category: CorpusCategoryFilter,
    pub card_type_mask: CardType,
    #[serde(default)]
    pub sub_categories: Vec<CardCategoryFilter>,
    pub race_mask: Race,
    pub attribute_mask: Attribute,
    pub level_rank_link: Option<u8>,
    #[serde(default)]
    pub scale: Option<u8>,
    #[serde(default)]
    pub min_atk: Option<i32>,
    #[serde(default)]
    pub max_atk: Option<i32>,
    #[serde(default)]
    pub min_def: Option<i32>,
    #[serde(default)]
    pub max_def: Option<i32>,
    pub archetype: Option<String>,
    #[serde(default)]
    pub archetypes: Vec<String>,
    #[serde(default)]
    pub sort_by: Option<CardSortField>,
    #[serde(default)]
    pub sort_dir: Option<SortDirection>,
}

impl CardSearchFilter {
    pub const CATEGORY_OPTIONS: &[(CorpusCategoryFilter, &'static str)] = &[
        (CorpusCategoryFilter::All, "All"),
        (CorpusCategoryFilter::Monster, "Monsters"),
        (CorpusCategoryFilter::MainDeckMonster, "Main Deck"),
        (CorpusCategoryFilter::ExtraDeck, "Extra Deck"),
        (CorpusCategoryFilter::Spell, "Spells"),
        (CorpusCategoryFilter::Trap, "Traps"),
    ];

    pub const MAIN_DECK_FRAME_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::NORMAL, "Normal"),
        (CardType::EFFECT, "Effect"),
        (CardType::RITUAL, "Ritual"),
        (CardType::PENDULUM, "Pendulum"),
    ];

    pub const MONSTER_FRAME_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::NORMAL, "Normal"),
        (CardType::EFFECT, "Effect"),
        (CardType::RITUAL, "Ritual"),
        (CardType::FUSION, "Fusion"),
        (CardType::SYNCHRO, "Synchro"),
        (CardType::XYZ, "Xyz"),
        (CardType::PENDULUM, "Pendulum"),
        (CardType::LINK, "Link"),
    ];

    pub const EXTRA_DECK_FRAME_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::EFFECT, "Effect"),
        (CardType::FUSION, "Fusion"),
        (CardType::SYNCHRO, "Synchro"),
        (CardType::XYZ, "Xyz"),
        (CardType::PENDULUM, "Pendulum"),
        (CardType::LINK, "Link"),
    ];

    pub const MONSTER_ABILITY_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::TUNER, "Tuner"),
        (CardType::FLIP, "Flip"),
        (CardType::SPIRIT, "Spirit"),
        (CardType::UNION, "Union"),
        (CardType::GEMINI, "Gemini"),
        (CardType::TOON, "Toon"),
        (CardType::SPSUMMON, "Special Summon"),
    ];

    pub const TUNER_ONLY_ABILITY_OPTIONS: &[(CardType, &'static str)] =
        &[(CardType::TUNER, "Tuner")];

    pub const TUNER_TOON_ABILITY_OPTIONS: &[(CardType, &'static str)] =
        &[(CardType::TUNER, "Tuner"), (CardType::TOON, "Toon")];

    pub const RITUAL_ABILITY_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::TUNER, "Tuner"),
        (CardType::FLIP, "Flip"),
        (CardType::SPIRIT, "Spirit"),
    ];

    pub const PENDULUM_ABILITY_OPTIONS: &[(CardType, &'static str)] = &[
        (CardType::TUNER, "Tuner"),
        (CardType::FLIP, "Flip"),
        (CardType::SPIRIT, "Spirit"),
        (CardType::SPSUMMON, "Special Summon"),
    ];

    pub const ALL_MONSTER_FRAMES: CardType = CardType::from_bits_retain(
        CardType::NORMAL.bits()
            | CardType::EFFECT.bits()
            | CardType::RITUAL.bits()
            | CardType::FUSION.bits()
            | CardType::SYNCHRO.bits()
            | CardType::XYZ.bits()
            | CardType::PENDULUM.bits()
            | CardType::LINK.bits(),
    );

    pub const ALL_MONSTER_ABILITIES: CardType = CardType::from_bits_retain(
        CardType::TUNER.bits()
            | CardType::FLIP.bits()
            | CardType::SPIRIT.bits()
            | CardType::UNION.bits()
            | CardType::GEMINI.bits()
            | CardType::TOON.bits()
            | CardType::SPSUMMON.bits(),
    );

    pub const SPELL_SUBTYPE_OPTIONS: &[(CardCategoryFilter, &'static str)] = &[
        (CardCategoryFilter::NormalSpell, "Normal"),
        (CardCategoryFilter::QuickPlaySpell, "Quick-Play"),
        (CardCategoryFilter::ContinuousSpell, "Continuous"),
        (CardCategoryFilter::EquipSpell, "Equip"),
        (CardCategoryFilter::FieldSpell, "Field"),
        (CardCategoryFilter::RitualSpell, "Ritual"),
    ];

    pub const TRAP_SUBTYPE_OPTIONS: &[(CardCategoryFilter, &'static str)] = &[
        (CardCategoryFilter::NormalTrap, "Normal"),
        (CardCategoryFilter::ContinuousTrap, "Continuous"),
        (CardCategoryFilter::CounterTrap, "Counter"),
    ];

    #[inline]
    pub const fn is_spell_sub_category(cat: CardCategoryFilter) -> bool {
        matches!(
            cat,
            CardCategoryFilter::NormalSpell
                | CardCategoryFilter::QuickPlaySpell
                | CardCategoryFilter::ContinuousSpell
                | CardCategoryFilter::EquipSpell
                | CardCategoryFilter::FieldSpell
                | CardCategoryFilter::RitualSpell
        )
    }

    #[inline]
    pub const fn is_trap_sub_category(cat: CardCategoryFilter) -> bool {
        matches!(
            cat,
            CardCategoryFilter::NormalTrap
                | CardCategoryFilter::ContinuousTrap
                | CardCategoryFilter::CounterTrap
        )
    }

    #[inline]
    pub const fn visible_monster_frame_options(&self) -> &'static [(CardType, &'static str)] {
        match self.category {
            CorpusCategoryFilter::MainDeckMonster => Self::MAIN_DECK_FRAME_OPTIONS,
            CorpusCategoryFilter::ExtraDeck => Self::EXTRA_DECK_FRAME_OPTIONS,
            _ => Self::MONSTER_FRAME_OPTIONS,
        }
    }

    #[inline]
    pub const fn allowed_abilities_for_frame(frame: CardType) -> CardType {
        match frame {
            CardType::LINK | CardType::XYZ => CardType::empty(),
            CardType::NORMAL | CardType::SYNCHRO => CardType::TUNER,
            CardType::FUSION => {
                CardType::from_bits_retain(CardType::TUNER.bits() | CardType::TOON.bits())
            }
            CardType::RITUAL => CardType::from_bits_retain(
                CardType::TUNER.bits() | CardType::FLIP.bits() | CardType::SPIRIT.bits(),
            ),
            CardType::PENDULUM => CardType::from_bits_retain(
                CardType::TUNER.bits()
                    | CardType::FLIP.bits()
                    | CardType::SPIRIT.bits()
                    | CardType::SPSUMMON.bits(),
            ),
            CardType::EFFECT => Self::ALL_MONSTER_ABILITIES,
            _ => CardType::empty(),
        }
    }

    #[inline]
    pub fn allowed_ability_mask(&self) -> CardType {
        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        let frame_allowed = if selected_frames.is_empty() {
            Self::ALL_MONSTER_ABILITIES
        } else {
            let mut mask = CardType::empty();
            for &(frame_flag, _) in Self::MONSTER_FRAME_OPTIONS {
                if selected_frames.contains(frame_flag) {
                    mask |= Self::allowed_abilities_for_frame(frame_flag);
                }
            }
            mask
        };
        if self.category == CorpusCategoryFilter::ExtraDeck {
            frame_allowed & (CardType::TUNER | CardType::TOON)
        } else {
            frame_allowed
        }
    }

    #[inline]
    pub fn visible_monster_ability_options(&self) -> &'static [(CardType, &'static str)] {
        let mask = self.allowed_ability_mask();
        if mask.is_empty() {
            &[]
        } else if mask == CardType::TUNER {
            Self::TUNER_ONLY_ABILITY_OPTIONS
        } else if mask == (CardType::TUNER | CardType::TOON) {
            Self::TUNER_TOON_ABILITY_OPTIONS
        } else if mask == (CardType::TUNER | CardType::FLIP | CardType::SPIRIT) {
            Self::RITUAL_ABILITY_OPTIONS
        } else if mask == (CardType::TUNER | CardType::FLIP | CardType::SPIRIT | CardType::SPSUMMON)
        {
            Self::PENDULUM_ABILITY_OPTIONS
        } else {
            Self::MONSTER_ABILITY_OPTIONS
        }
    }

    #[inline]
    pub fn has_monster_facets(&self) -> bool {
        !self.card_type_mask.is_empty()
            || !self.race_mask.is_empty()
            || !self.attribute_mask.is_empty()
            || self.level_rank_link.is_some()
            || self.scale.is_some()
            || self.min_atk.is_some()
            || self.max_atk.is_some()
            || self.min_def.is_some()
            || self.max_def.is_some()
    }

    #[inline]
    pub fn shows_monster_facets(&self) -> bool {
        matches!(
            self.category,
            CorpusCategoryFilter::Monster
                | CorpusCategoryFilter::MainDeckMonster
                | CorpusCategoryFilter::ExtraDeck
                | CorpusCategoryFilter::Pendulum
        ) || self.has_monster_facets()
    }

    #[inline]
    pub fn shows_spell_subtypes(&self) -> bool {
        self.category == CorpusCategoryFilter::Spell
            || self
                .sub_categories
                .iter()
                .any(|&c| Self::is_spell_sub_category(c))
    }

    #[inline]
    pub fn shows_trap_subtypes(&self) -> bool {
        self.category == CorpusCategoryFilter::Trap
            || self
                .sub_categories
                .iter()
                .any(|&c| Self::is_trap_sub_category(c))
    }

    #[inline]
    pub fn shows_scale_input(&self) -> bool {
        if !matches!(
            self.category,
            CorpusCategoryFilter::All
                | CorpusCategoryFilter::Monster
                | CorpusCategoryFilter::MainDeckMonster
                | CorpusCategoryFilter::ExtraDeck
                | CorpusCategoryFilter::Pendulum
        ) {
            return false;
        }
        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        if !selected_frames.is_empty() && !selected_frames.contains(CardType::PENDULUM) {
            return false;
        }
        let selected_abilities = self.card_type_mask & Self::ALL_MONSTER_ABILITIES;
        if selected_abilities.intersects(CardType::UNION | CardType::GEMINI | CardType::TOON)
            && !selected_frames.contains(CardType::PENDULUM)
        {
            return false;
        }
        true
    }

    #[inline]
    pub fn shows_def_inputs(&self) -> bool {
        if !matches!(
            self.category,
            CorpusCategoryFilter::All
                | CorpusCategoryFilter::Monster
                | CorpusCategoryFilter::MainDeckMonster
                | CorpusCategoryFilter::ExtraDeck
                | CorpusCategoryFilter::Pendulum
        ) {
            return false;
        }
        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        selected_frames != CardType::LINK
    }

    #[inline]
    pub fn level_rank_link_bounds(&self) -> (u8, u8) {
        if self.category == CorpusCategoryFilter::MainDeckMonster {
            return (1, 12);
        }
        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        if selected_frames == CardType::LINK {
            (1, 6)
        } else if !selected_frames.is_empty() && !selected_frames.contains(CardType::XYZ) {
            (1, 12)
        } else {
            (0, 13)
        }
    }

    #[inline]
    pub fn level_rank_link_label(&self) -> &'static str {
        if self.category == CorpusCategoryFilter::MainDeckMonster {
            return "Level:";
        }
        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        if selected_frames == CardType::LINK {
            "Link:"
        } else if selected_frames == CardType::XYZ {
            "Rank:"
        } else if !selected_frames.is_empty()
            && !selected_frames.intersects(CardType::XYZ | CardType::LINK)
        {
            "Level:"
        } else {
            "Lv/Rk/Link:"
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.category == CorpusCategoryFilter::All && !self.has_non_category_facets()
    }

    #[inline]
    pub fn has_non_category_facets(&self) -> bool {
        self.active_facet_count() > 0
    }

    #[inline]
    pub fn has_archetypes(&self) -> bool {
        self.archetypes.iter().any(|s| !s.trim().is_empty())
            || self
                .archetype
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    #[inline]
    pub fn active_archetype_count(&self) -> usize {
        let multi_cnt = self
            .archetypes
            .iter()
            .filter(|s| !s.trim().is_empty())
            .count();
        let single_extra = self.archetype.as_deref().is_some_and(|s| {
            let trimmed = s.trim();
            !trimmed.is_empty()
                && !self
                    .archetypes
                    .iter()
                    .any(|a| a.trim().eq_ignore_ascii_case(trimmed))
        });
        multi_cnt + usize::from(single_extra)
    }

    #[inline]
    pub fn has_archetype(&self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.archetypes
            .iter()
            .any(|a| a.trim().eq_ignore_ascii_case(trimmed))
            || self
                .archetype
                .as_deref()
                .is_some_and(|a| a.trim().eq_ignore_ascii_case(trimmed))
    }

    pub fn add_archetype(&mut self, name: impl Into<String>) -> bool {
        let raw = name.into();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(prev) = self.archetype.take() {
            let prev_trimmed = prev.trim();
            if !prev_trimmed.is_empty()
                && !self
                    .archetypes
                    .iter()
                    .any(|a| a.trim().eq_ignore_ascii_case(prev_trimmed))
            {
                self.archetypes.push(prev_trimmed.to_string());
            }
        }
        if self
            .archetypes
            .iter()
            .any(|a| a.trim().eq_ignore_ascii_case(trimmed))
        {
            return false;
        }
        self.archetypes.push(trimmed.to_string());
        true
    }

    pub fn remove_archetype(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let before_len = self.archetypes.len();
        self.archetypes
            .retain(|a| !a.trim().eq_ignore_ascii_case(trimmed));
        let mut removed = self.archetypes.len() != before_len;
        if self
            .archetype
            .as_deref()
            .is_some_and(|a| a.trim().eq_ignore_ascii_case(trimmed))
        {
            self.archetype = None;
            removed = true;
        }
        removed
    }

    pub fn clear_archetypes(&mut self) {
        self.archetypes.clear();
        self.archetype = None;
    }

    pub fn selected_archetypes(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .archetypes
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        if let Some(ref single) = self.archetype {
            let trimmed = single.trim();
            if !trimmed.is_empty() && !out.iter().any(|a| a.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    pub fn prepare_archetype_filter<'a>(
        &'a self,
        registry: &'a crate::archetype::ArchetypeRegistry,
    ) -> crate::archetype::PreparedArchetypeFilter<'a> {
        if self.archetypes.is_empty() {
            match self.archetype.as_deref() {
                Some(arch) => registry.prepare_filter(arch),
                None => crate::archetype::PreparedArchetypeFilter::None,
            }
        } else if let Some(ref single) = self.archetype {
            registry.prepare_filter_iter(
                self.archetypes
                    .iter()
                    .map(String::as_str)
                    .chain(std::iter::once(single.as_str())),
            )
        } else {
            registry.prepare_multi_filter(&self.archetypes)
        }
    }

    #[inline]
    pub fn active_facet_count(&self) -> usize {
        (self.card_type_mask.bits().count_ones() as usize)
            + self.sub_categories.len()
            + (self.race_mask.bits().count_ones() as usize)
            + (self.attribute_mask.bits().count_ones() as usize)
            + usize::from(self.level_rank_link.is_some())
            + usize::from(self.scale.is_some())
            + usize::from(self.min_atk.is_some())
            + usize::from(self.max_atk.is_some())
            + usize::from(self.min_def.is_some())
            + usize::from(self.max_def.is_some())
            + self.active_archetype_count()
    }

    #[inline]
    pub fn total_active_filter_count(&self) -> usize {
        self.active_facet_count() + usize::from(self.category != CorpusCategoryFilter::All)
    }

    pub fn clear_monster_facets(&mut self) {
        self.card_type_mask = CardType::empty();
        self.race_mask = Race::empty();
        self.attribute_mask = Attribute::empty();
        self.level_rank_link = None;
        self.scale = None;
        self.min_atk = None;
        self.max_atk = None;
        self.min_def = None;
        self.max_def = None;
    }

    fn enter_monster_context(&mut self) {
        self.sub_categories.clear();
        if matches!(
            self.category,
            CorpusCategoryFilter::All | CorpusCategoryFilter::Spell | CorpusCategoryFilter::Trap
        ) {
            self.category = CorpusCategoryFilter::Monster;
        }
    }

    fn sanitize_intra_monster_facets(&mut self) {
        let allowed_ab = self.allowed_ability_mask();
        let disallowed_ab = Self::ALL_MONSTER_ABILITIES - allowed_ab;
        self.card_type_mask.remove(disallowed_ab);

        if !self.shows_scale_input() {
            self.scale = None;
        }
        if !self.shows_def_inputs() {
            self.min_def = None;
            self.max_def = None;
        }
        let (min_lv, max_lv) = self.level_rank_link_bounds();
        if let Some(lv) = self.level_rank_link {
            if lv < min_lv || lv > max_lv {
                self.level_rank_link = None;
            }
        }
    }

    pub fn reset_facets(&mut self) {
        self.category = CorpusCategoryFilter::All;
        self.clear_monster_facets();
        self.sub_categories.clear();
        self.clear_archetypes();
        self.sort_by = None;
        self.sort_dir = None;
    }

    /// Returns `(active_sort_field, active_sort_direction)`, defaulting to `(Popularity, Desc)`.
    #[inline]
    pub fn effective_sort(&self) -> (CardSortField, SortDirection) {
        let field = self.sort_by.unwrap_or(CardSortField::Popularity);
        let dir = self.sort_dir.unwrap_or_else(|| field.default_direction());
        (field, dir)
    }

    /// Returns `true` if the user has explicitly selected a sort field or direction.
    #[inline]
    pub const fn has_explicit_sort(&self) -> bool {
        self.sort_by.is_some() || self.sort_dir.is_some()
    }

    /// Returns `true` if the active sort `(field, direction)` differs from the default
    /// `(CardSortField::Popularity, SortDirection::Desc)`.
    #[inline]
    pub fn has_non_default_sort(&self) -> bool {
        self.effective_sort() != (CardSortField::Popularity, SortDirection::Desc)
    }

    /// Sets `sort_by = Some(field)` and automatically sets `sort_dir` to `field.default_direction()`.
    #[inline]
    pub fn set_sort_field(&mut self, field: CardSortField) {
        self.sort_by = Some(field);
        self.sort_dir = Some(field.default_direction());
    }

    /// Toggles the active sort direction between `Asc` and `Desc`, locking in the active `sort_by`.
    #[inline]
    pub fn toggle_sort_direction(&mut self) {
        let (field, cur_dir) = self.effective_sort();
        self.sort_by = Some(field);
        self.sort_dir = Some(cur_dir.toggle());
    }

    pub fn has_sub_category(&self, cat: CardCategoryFilter) -> bool {
        self.sub_categories.contains(&cat)
    }

    pub fn toggle_card_type(&mut self, flag: CardType) {
        if self.card_type_mask.contains(flag) {
            self.card_type_mask.remove(flag);
            self.sanitize_intra_monster_facets();
        } else {
            self.card_type_mask.insert(flag);
            self.enter_monster_context();
            if (self.category == CorpusCategoryFilter::ExtraDeck
                && flag.intersects(CardType::NORMAL | CardType::RITUAL))
                || (self.category == CorpusCategoryFilter::MainDeckMonster
                    && flag.intersects(
                        CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK,
                    ))
            {
                self.category = CorpusCategoryFilter::Monster;
            }
            self.sanitize_intra_monster_facets();
        }
    }

    pub fn set_frame(&mut self, frame: Option<CardType>) {
        self.card_type_mask.remove(Self::ALL_MONSTER_FRAMES);
        if let Some(f) = frame {
            let valid_f = f & Self::ALL_MONSTER_FRAMES;
            if !valid_f.is_empty() {
                self.card_type_mask.insert(valid_f);
                self.enter_monster_context();
                if (self.category == CorpusCategoryFilter::ExtraDeck
                    && valid_f.intersects(CardType::NORMAL | CardType::RITUAL))
                    || (self.category == CorpusCategoryFilter::MainDeckMonster
                        && valid_f.intersects(
                            CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK,
                        ))
                {
                    self.category = CorpusCategoryFilter::Monster;
                }
            }
        }
        self.sanitize_intra_monster_facets();
    }

    pub fn set_ability(&mut self, ability: Option<CardType>) {
        self.card_type_mask.remove(Self::ALL_MONSTER_ABILITIES);
        if let Some(a) = ability {
            let valid_a = a & Self::ALL_MONSTER_ABILITIES;
            if !valid_a.is_empty() {
                self.card_type_mask.insert(valid_a);
                self.enter_monster_context();
            }
        }
        self.sanitize_intra_monster_facets();
    }

    pub fn toggle_sub_category(&mut self, cat: CardCategoryFilter) {
        if let Some(pos) = self.sub_categories.iter().position(|&c| c == cat) {
            self.sub_categories.remove(pos);
        } else if Self::is_spell_sub_category(cat) {
            self.category = CorpusCategoryFilter::Spell;
            self.clear_monster_facets();
            self.sub_categories
                .retain(|&c| Self::is_spell_sub_category(c));
            self.sub_categories.push(cat);
        } else if Self::is_trap_sub_category(cat) {
            self.category = CorpusCategoryFilter::Trap;
            self.clear_monster_facets();
            self.sub_categories
                .retain(|&c| Self::is_trap_sub_category(c));
            self.sub_categories.push(cat);
        } else {
            self.sub_categories.push(cat);
        }
    }

    pub fn toggle_race(&mut self, race: Race) {
        if self.race_mask.contains(race) {
            self.race_mask.remove(race);
        } else {
            self.race_mask.insert(race);
            self.enter_monster_context();
        }
    }

    pub fn set_race(&mut self, race: Option<Race>) {
        match race {
            Some(r) if !r.is_empty() => {
                self.race_mask = r;
                self.enter_monster_context();
            }
            _ => {
                self.race_mask = Race::empty();
            }
        }
    }

    pub fn toggle_attribute(&mut self, attr: Attribute) {
        if self.attribute_mask.contains(attr) {
            self.attribute_mask.remove(attr);
        } else {
            self.attribute_mask.insert(attr);
            self.enter_monster_context();
        }
    }

    pub fn set_attribute(&mut self, attr: Option<Attribute>) {
        match attr {
            Some(a) if !a.is_empty() => {
                self.attribute_mask = a;
                self.enter_monster_context();
            }
            _ => {
                self.attribute_mask = Attribute::empty();
            }
        }
    }

    pub fn set_level_rank_link(&mut self, lv: Option<u8>) {
        let (min_lv, max_lv) = self.level_rank_link_bounds();
        self.level_rank_link = lv.filter(|&v| v >= min_lv && v <= max_lv);
        if self.level_rank_link.is_some() {
            self.enter_monster_context();
        }
    }

    pub fn set_scale(&mut self, scale: Option<u8>) {
        self.scale = scale.filter(|&v| v <= 13);
        if self.scale.is_some() {
            self.enter_monster_context();
            let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
            if !selected_frames.is_empty() && !selected_frames.contains(CardType::PENDULUM) {
                self.card_type_mask.remove(Self::ALL_MONSTER_FRAMES);
            }
            self.card_type_mask
                .remove(CardType::UNION | CardType::GEMINI | CardType::TOON);
        }
    }

    pub fn set_min_atk(&mut self, atk: Option<i32>) {
        self.min_atk = atk.filter(|&v| v >= 0);
        if self.min_atk.is_some() {
            self.enter_monster_context();
        }
    }

    pub fn set_max_atk(&mut self, atk: Option<i32>) {
        self.max_atk = atk.filter(|&v| v >= 0);
        if self.max_atk.is_some() {
            self.enter_monster_context();
        }
    }

    pub fn set_min_def(&mut self, def: Option<i32>) {
        self.min_def = def.filter(|&v| v >= 0);
        if self.min_def.is_some() {
            self.enter_monster_context();
            self.card_type_mask.remove(CardType::LINK);
        }
    }

    pub fn set_max_def(&mut self, def: Option<i32>) {
        self.max_def = def.filter(|&v| v >= 0);
        if self.max_def.is_some() {
            self.enter_monster_context();
            self.card_type_mask.remove(CardType::LINK);
        }
    }

    /// Updates `self.category = cat` and clears any facet masks that are incompatible with `cat`.
    pub fn sanitize_for_category(&mut self, cat: CorpusCategoryFilter) {
        const NON_MONSTER_MASK_FLAGS: CardType = CardType::from_bits_retain(
            CardType::SPELL.bits()
                | CardType::TRAP.bits()
                | CardType::QUICKPLAY.bits()
                | CardType::CONTINUOUS.bits()
                | CardType::EQUIP.bits()
                | CardType::FIELD.bits()
                | CardType::COUNTER.bits(),
        );
        self.category = cat;
        match cat {
            CorpusCategoryFilter::All => {
                self.clear_monster_facets();
                self.sub_categories.clear();
            }
            CorpusCategoryFilter::Spell => {
                self.clear_monster_facets();
                self.sub_categories
                    .retain(|&c| Self::is_spell_sub_category(c));
            }
            CorpusCategoryFilter::Trap => {
                self.clear_monster_facets();
                self.sub_categories
                    .retain(|&c| Self::is_trap_sub_category(c));
            }
            CorpusCategoryFilter::Monster => {
                self.sub_categories.clear();
                self.card_type_mask.remove(NON_MONSTER_MASK_FLAGS);
                self.sanitize_intra_monster_facets();
            }
            CorpusCategoryFilter::MainDeckMonster => {
                self.sub_categories.clear();
                self.card_type_mask.remove(
                    NON_MONSTER_MASK_FLAGS
                        | CardType::FUSION
                        | CardType::SYNCHRO
                        | CardType::XYZ
                        | CardType::LINK,
                );
                self.sanitize_intra_monster_facets();
            }
            CorpusCategoryFilter::ExtraDeck => {
                self.sub_categories.clear();
                self.card_type_mask
                    .remove(NON_MONSTER_MASK_FLAGS | CardType::NORMAL | CardType::RITUAL);
                self.sanitize_intra_monster_facets();
            }
            CorpusCategoryFilter::Pendulum => {
                self.sub_categories.clear();
                self.card_type_mask
                    .remove(NON_MONSTER_MASK_FLAGS | CardType::LINK);
                self.sanitize_intra_monster_facets();
            }
        }
    }

    #[inline]
    fn matches_card_type_mask(&self, ct: CardType) -> bool {
        if self.card_type_mask.is_empty() {
            return true;
        }
        if self.card_type_mask == (CardType::SPELL | CardType::NORMAL)
            || (self.category == CorpusCategoryFilter::Spell
                && self.card_type_mask == CardType::NORMAL)
        {
            return matches_category(ct, CardCategoryFilter::NormalSpell);
        }
        if self.card_type_mask == (CardType::TRAP | CardType::NORMAL)
            || (self.category == CorpusCategoryFilter::Trap
                && self.card_type_mask == CardType::NORMAL)
        {
            return matches_category(ct, CardCategoryFilter::NormalTrap);
        }
        if self.category == CorpusCategoryFilter::Spell {
            if !ct.is_spell() {
                return false;
            }
            let mut matched_any = false;
            let mut checked_any = false;
            if self.card_type_mask.contains(CardType::NORMAL) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::NormalSpell);
            }
            if self.card_type_mask.contains(CardType::RITUAL) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::RitualSpell);
            }
            if self.card_type_mask.contains(CardType::CONTINUOUS) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::ContinuousSpell);
            }
            if self.card_type_mask.contains(CardType::EQUIP) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::EquipSpell);
            }
            if self.card_type_mask.contains(CardType::QUICKPLAY) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::QuickPlaySpell);
            }
            if self.card_type_mask.contains(CardType::FIELD) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::FieldSpell);
            }
            return !checked_any || matched_any;
        }
        if self.category == CorpusCategoryFilter::Trap {
            if !ct.is_trap() {
                return false;
            }
            let mut matched_any = false;
            let mut checked_any = false;
            if self.card_type_mask.contains(CardType::NORMAL) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::NormalTrap);
            }
            if self.card_type_mask.contains(CardType::CONTINUOUS) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::ContinuousTrap);
            }
            if self.card_type_mask.contains(CardType::COUNTER) {
                checked_any = true;
                matched_any |= matches_category(ct, CardCategoryFilter::CounterTrap);
            }
            return !checked_any || matched_any;
        }

        let selected_frames = self.card_type_mask & Self::ALL_MONSTER_FRAMES;
        let selected_abilities = self.card_type_mask & Self::ALL_MONSTER_ABILITIES;
        let other_flags =
            self.card_type_mask - (Self::ALL_MONSTER_FRAMES | Self::ALL_MONSTER_ABILITIES);

        if !ct.is_monster() {
            if !other_flags.is_empty()
                && selected_frames.is_empty()
                && selected_abilities.is_empty()
            {
                return ct.contains(other_flags);
            }
            return false;
        }

        if !other_flags.is_empty() && !ct.contains(other_flags) {
            return false;
        }
        if !selected_frames.is_empty() && !ct.intersects(selected_frames) {
            return false;
        }
        if !selected_abilities.is_empty() && !ct.intersects(selected_abilities) {
            return false;
        }
        true
    }

    #[inline]
    pub fn matches_bits(
        &self,
        card_type_bits: u32,
        race_bits: u64,
        attribute_bits: u32,
        level: u8,
    ) -> bool {
        self.matches_full(card_type_bits, race_bits, attribute_bits, level, None, 0, 0)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn matches_full(
        &self,
        card_type_bits: u32,
        race_bits: u64,
        attribute_bits: u32,
        level: u8,
        scale: Option<u8>,
        atk: i32,
        def: i32,
    ) -> bool {
        if !self.category.matches(card_type_bits) {
            return false;
        }
        let ct = CardType::from_bits_truncate(card_type_bits);
        let has_monster_only_stat_facets = !self.race_mask.is_empty()
            || !self.attribute_mask.is_empty()
            || self.level_rank_link.is_some()
            || self.scale.is_some()
            || self.min_atk.is_some()
            || self.max_atk.is_some()
            || self.min_def.is_some()
            || self.max_def.is_some();
        let has_type_or_stat_facets =
            !self.card_type_mask.is_empty() || has_monster_only_stat_facets;
        let has_st_sub_facets = !self.sub_categories.is_empty();

        if !has_type_or_stat_facets && !has_st_sub_facets {
            return true;
        }

        let matches_st_sub_facets = self
            .sub_categories
            .iter()
            .any(|&sub_cat| matches_category(ct, sub_cat));

        let matches_type_and_stat_facets = {
            let mut ok = true;
            if !self.race_mask.is_empty()
                && (!ct.is_monster() || (race_bits & self.race_mask.bits()) == 0)
            {
                ok = false;
            }
            if ok
                && !self.attribute_mask.is_empty()
                && (!ct.is_monster() || (attribute_bits & self.attribute_mask.bits()) == 0)
            {
                ok = false;
            }
            if ok {
                if let Some(lv) = self.level_rank_link {
                    if !ct.is_monster() || level != lv {
                        ok = false;
                    }
                }
            }
            if ok {
                if let Some(sc) = self.scale {
                    if !ct.is_pendulum() || scale != Some(sc) {
                        ok = false;
                    }
                }
            }
            if ok && (self.min_atk.is_some() || self.max_atk.is_some()) {
                if !ct.is_monster() || atk < 0 {
                    ok = false;
                } else {
                    match (self.min_atk, self.max_atk) {
                        (Some(min_a), Some(max_a)) if max_a >= min_a => {
                            if atk < min_a || atk > max_a {
                                ok = false;
                            }
                        }
                        (Some(min_a), _) => {
                            if atk < min_a {
                                ok = false;
                            }
                        }
                        (None, Some(max_a)) => {
                            if atk > max_a {
                                ok = false;
                            }
                        }
                        (None, None) => {}
                    }
                }
            }
            if ok && (self.min_def.is_some() || self.max_def.is_some()) {
                if !ct.is_monster() || ct.contains(CardType::LINK) || def < 0 {
                    ok = false;
                } else {
                    match (self.min_def, self.max_def) {
                        (Some(min_d), Some(max_d)) if max_d >= min_d => {
                            if def < min_d || def > max_d {
                                ok = false;
                            }
                        }
                        (Some(min_d), _) => {
                            if def < min_d {
                                ok = false;
                            }
                        }
                        (None, Some(max_d)) => {
                            if def > max_d {
                                ok = false;
                            }
                        }
                        (None, None) => {}
                    }
                }
            }
            if ok && !self.card_type_mask.is_empty() {
                ok = self.matches_card_type_mask(ct);
            }
            ok
        };

        match (has_type_or_stat_facets, has_st_sub_facets) {
            (true, false) => matches_type_and_stat_facets,
            (false, true) => matches_st_sub_facets,
            (true, true) => {
                if !self.card_type_mask.is_empty() {
                    if ct.is_monster() {
                        matches_type_and_stat_facets
                    } else if (ct.is_spell() || ct.is_trap()) && !has_monster_only_stat_facets {
                        matches_st_sub_facets
                    } else {
                        false
                    }
                } else {
                    matches_type_and_stat_facets && matches_st_sub_facets
                }
            }
            (false, false) => true,
        }
    }

    #[inline]
    pub fn matches_card_with_prepared_archetype(
        &self,
        card: &CardData,
        prepared_arch: &crate::archetype::PreparedArchetypeFilter<'_>,
    ) -> bool {
        if card.card_type.contains(CardType::TOKEN) {
            return false;
        }
        let scale = if card.card_type.is_pendulum() {
            Some(card.left_scale())
        } else {
            None
        };
        if !self.matches_full(
            card.card_type.bits(),
            card.race.bits(),
            card.attribute.bits(),
            card.level_or_rank(),
            scale,
            card.atk,
            card.def,
        ) {
            return false;
        }
        prepared_arch.matches_card(card)
    }

    pub fn matches_card(&self, card: &CardData, index: &CardIndex) -> bool {
        if card.card_type.contains(CardType::TOKEN) {
            return false;
        }
        let scale = if card.card_type.is_pendulum() {
            Some(card.left_scale())
        } else {
            None
        };
        if !self.matches_full(
            card.card_type.bits(),
            card.race.bits(),
            card.attribute.bits(),
            card.level_or_rank(),
            scale,
            card.atk,
            card.def,
        ) {
            return false;
        }
        if self.has_archetypes() {
            return self
                .archetypes
                .iter()
                .map(String::as_str)
                .chain(self.archetype.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|arch| {
                    index.card_matches_archetype_filter(card.id, &card.name, card.setcode, arch)
                });
        }
        true
    }
}

/// Composable query AST for resolving Yu-Gi-Oh! card requirements against `CardIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// Matches cards whose PSCT text contains a category/mechanic phrase (`"Union monster"`, `"Gemini monster"`, `"Spirit monster"`).
    TextContains(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardCategoryFilter {
    Monster,
    MainDeckMonster,
    ExtraDeckMonster,
    MainDeckCard,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CmpOp {
    Eq,
    Le,
    Ge,
}

pub const STAT_QUESTION_MARK: u32 = u32::MAX;

impl CmpOp {
    pub const fn matches_u8(self, lhs: u8, rhs: u8) -> bool {
        match self {
            CmpOp::Eq => lhs == rhs,
            CmpOp::Le => lhs <= rhs,
            CmpOp::Ge => lhs >= rhs,
        }
    }

    pub const fn matches_stat_u32(self, card_stat: i32, rhs: u32) -> bool {
        if rhs == STAT_QUESTION_MARK {
            return card_stat == -2;
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatKind {
    Atk,
    Def,
}

/// Pre-resolved `CardQuery` execution plan that hoists `HashMap` lookups and ASCII lowercasing
/// out of per-card inner loops during `CardIndex::evaluate_query`.
pub enum PreparedCardQuery<'a> {
    NamedCard(u32),
    ArchetypeSetcode {
        primary_code: u16,
        alt_codes: &'a [u16],
        extra_by_name: &'a [u32],
        extra_by_sc_indices: &'a [usize],
    },
    ArchetypeNameSubstring(&'a str),
    MentionsCard(u32),
    Category(CardCategoryFilter),
    Attribute(u32),
    Race(u64),
    LevelRankLink {
        kind: LevelKind,
        op: CmpOp,
        value: u8,
    },
    Stat {
        kind: StatKind,
        op: CmpOp,
        value: u32,
    },
    And(Vec<PreparedCardQuery<'a>>),
    Or(Vec<PreparedCardQuery<'a>>),
    Except(Box<PreparedCardQuery<'a>>, Box<PreparedCardQuery<'a>>),
    TextContains(&'a str),
}

impl<'a> PreparedCardQuery<'a> {
    pub fn prepare(query: &'a CardQuery, index: &'a CardIndex) -> Self {
        match query {
            CardQuery::NamedCard(id) => Self::NamedCard(*id),
            CardQuery::Archetype { name, setcode } => {
                let alt_codes = index.lookup_all_archetype_setcodes(name);
                let primary_code = setcode.unwrap_or(0);
                if primary_code != 0 || alt_codes.iter().any(|&c| c != 0) {
                    let eff_sc = if primary_code != 0 {
                        Some(primary_code)
                    } else {
                        alt_codes.first().copied()
                    };
                    let (extra_by_name, extra_by_sc_indices) = index
                        .archetype_registry()
                        .prepare_extra_mechanical_slices(name, eff_sc);
                    Self::ArchetypeSetcode {
                        primary_code,
                        alt_codes,
                        extra_by_name,
                        extra_by_sc_indices,
                    }
                } else {
                    Self::ArchetypeNameSubstring(name.as_str())
                }
            }
            CardQuery::MentionsCard(id) => Self::MentionsCard(*id),
            CardQuery::Category(cat) => Self::Category(*cat),
            CardQuery::Attribute(bits) => Self::Attribute(*bits),
            CardQuery::Race(bits) => Self::Race(*bits),
            CardQuery::LevelRankLink { kind, op, value } => Self::LevelRankLink {
                kind: *kind,
                op: *op,
                value: *value,
            },
            CardQuery::Stat { kind, op, value } => Self::Stat {
                kind: *kind,
                op: *op,
                value: *value,
            },
            CardQuery::And(children) => {
                Self::And(children.iter().map(|q| Self::prepare(q, index)).collect())
            }
            CardQuery::Or(children) => {
                Self::Or(children.iter().map(|q| Self::prepare(q, index)).collect())
            }
            CardQuery::Except(base, excluded) => Self::Except(
                Box::new(Self::prepare(base, index)),
                Box::new(Self::prepare(excluded, index)),
            ),
            CardQuery::TextContains(phrase) => Self::TextContains(phrase.as_str()),
        }
    }

    #[inline]
    pub fn matches(&self, card: &CardData, index: &CardIndex) -> bool {
        if card.card_type.contains(CardType::TOKEN) {
            return false;
        }
        match self {
            Self::NamedCard(target_id) => {
                card.canonical_id() == *target_id || card.id == *target_id
            }
            Self::ArchetypeSetcode {
                primary_code,
                alt_codes,
                extra_by_name,
                extra_by_sc_indices,
            } => {
                if card.setcode != 0 {
                    if *primary_code != 0 && card.has_setcode(*primary_code) {
                        return true;
                    }
                    for &alt_code in *alt_codes {
                        if alt_code != 0 && card.has_setcode(alt_code) {
                            return true;
                        }
                    }
                }
                if extra_by_name.is_empty() && extra_by_sc_indices.is_empty() {
                    return false;
                }
                index
                    .archetype_registry()
                    .matches_prepared_extra_mechanical(card.id, extra_by_name, extra_by_sc_indices)
            }
            Self::ArchetypeNameSubstring(name) => contains_ignore_ascii_case(&card.name, name),
            Self::MentionsCard(target_id) => index.card_mentions(card.id, *target_id),
            Self::Category(cat) => matches_category(card.card_type, *cat),
            Self::Attribute(attr_bits) => {
                card.card_type.is_monster() && (card.attribute.bits() & *attr_bits) != 0
            }
            Self::Race(race_bits) => {
                card.card_type.is_monster() && (card.race.bits() & *race_bits) != 0
            }
            Self::LevelRankLink { kind, op, value } => {
                if !card.card_type.is_monster() {
                    return false;
                }
                let kind_ok = match kind {
                    LevelKind::Level => !card.card_type.intersects(CardType::XYZ | CardType::LINK),
                    LevelKind::Rank => card.card_type.contains(CardType::XYZ),
                    LevelKind::Link => card.card_type.contains(CardType::LINK),
                    LevelKind::LevelRank => !card.card_type.contains(CardType::LINK),
                    LevelKind::LevelLink => !card.card_type.contains(CardType::XYZ),
                    LevelKind::RankLink => {
                        card.card_type.intersects(CardType::XYZ | CardType::LINK)
                    }
                    LevelKind::LevelRankLink => true,
                };
                kind_ok && op.matches_u8(card.level_or_rank(), *value)
            }
            Self::Stat { kind, op, value } => {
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
            Self::And(children) => children.iter().all(|q| q.matches(card, index)),
            Self::Or(children) => children.iter().any(|q| q.matches(card, index)),
            Self::Except(base, excluded) => {
                base.matches(card, index) && !excluded.matches(card, index)
            }
            Self::TextContains(phrase) => contains_ignore_ascii_case(&card.desc, phrase),
        }
    }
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
                        return index.is_extra_mechanical_archetype_member(card.id, name, *setcode);
                    }
                }
                let alt_codes = index.lookup_all_archetype_setcodes(name);
                if alt_codes.iter().any(|&c| c != 0) {
                    if alt_codes.iter().any(|&c| c != 0 && card.has_setcode(c)) {
                        return true;
                    }
                    return index.is_extra_mechanical_archetype_member(
                        card.id,
                        name,
                        alt_codes.first().copied(),
                    );
                }
                // Support name-substring matching for archetypes without a setcode
                contains_ignore_ascii_case(&card.name, name)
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
                    LevelKind::RankLink => {
                        card.card_type.intersects(CardType::XYZ | CardType::LINK)
                    }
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
            CardQuery::TextContains(phrase) => contains_ignore_ascii_case(&card.desc, phrase),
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
                if *value == STAT_QUESTION_MARK {
                    format!("Stat({kind:?} == ?)")
                } else {
                    let op_str = match op {
                        CmpOp::Eq => "==",
                        CmpOp::Le => "<=",
                        CmpOp::Ge => ">=",
                    };
                    format!("Stat({kind:?} {op_str} {value})")
                }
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
            CardQuery::TextContains(phrase) => format!("TextContains({phrase:?})"),
        }
    }
}

pub fn matches_category(ct: CardType, cat: CardCategoryFilter) -> bool {
    match cat {
        CardCategoryFilter::Monster => ct.is_monster(),
        CardCategoryFilter::MainDeckMonster => ct.is_main_deck_monster(),
        CardCategoryFilter::ExtraDeckMonster => ct.is_monster() && ct.is_extra_deck(),
        CardCategoryFilter::MainDeckCard => !ct.is_extra_deck(),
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

fn query_conflicts_with_exclusion(base: &CardQuery, excluded: &CardQuery) -> bool {
    if base == excluded {
        return true;
    }
    match base {
        CardQuery::And(items) => items.iter().any(|item| item == excluded),
        CardQuery::Except(inner, _) => query_conflicts_with_exclusion(inner, excluded),
        _ => false,
    }
}

fn wrap_with_exclusion(query: CardQuery, excluded: CardQuery) -> CardQuery {
    if query_conflicts_with_exclusion(&query, &excluded) {
        return query;
    }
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
    use logos::Logos;
    let mut sub_type = None;
    let mut head_cat = None;
    for tok in Token::lexer(suffix).flatten() {
        match tok {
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

/// If `name` is a composite `<SubType> <Race>` monster phrase (such as `"Pendulum Dragon"`,
/// `"Xyz Dragon"`, `"Synchro Dragon"`, or `"Fusion Dragon"`), returns `(SubTypeToken, CardCategoryFilter, Race)`.
pub fn decompose_composite_subtype_race_archetype(
    name: &str,
) -> Option<(SubTypeToken, CardCategoryFilter, Race)> {
    use logos::Logos;
    let mut lex = Token::lexer(name);
    let first = lex.next()?.ok()?;
    let second = lex.next()?.ok()?;
    if lex.next().is_some() {
        return None;
    }
    if let (Token::SubType(st), Token::Race(race)) = (first, second) {
        if let Some(cat) = resolve_category_filter(Some(st), HeadCategory::Monster) {
            return Some((st, cat, race));
        }
    }
    None
}

/// Constructs a `CardQuery` for an archetype and its optional category suffix.
pub fn build_archetype_query(name: &str, setcode: Option<u16>, category_suffix: &str) -> CardQuery {
    use logos::Logos;
    let base = CardQuery::Archetype {
        name: name.to_string(),
        setcode,
    };
    let mut is_non_tuner = false;
    let mut sub_type = None;
    let mut head_cat = None;
    for tok in Token::lexer(category_suffix).flatten() {
        match tok {
            Token::HeadCategory(HeadCategory::NonTuner) => {
                is_non_tuner = true;
                head_cat = Some(HeadCategory::NonTuner);
            }
            Token::SubType(st) if sub_type.is_none() => sub_type = Some(st),
            Token::HeadCategory(hc) => head_cat = Some(hc),
            _ => {}
        }
    }
    let with_cat = match (sub_type, head_cat) {
        (Some(SubTypeToken::Normal), Some(HeadCategory::SpellOrTrap)) => CardQuery::And(vec![
            base,
            CardQuery::Or(vec![
                CardQuery::Category(CardCategoryFilter::NormalSpell),
                CardQuery::Category(CardCategoryFilter::NormalTrap),
            ]),
        ]),
        (Some(SubTypeToken::Continuous), Some(HeadCategory::SpellOrTrap)) => CardQuery::And(vec![
            base,
            CardQuery::Or(vec![
                CardQuery::Category(CardCategoryFilter::ContinuousSpell),
                CardQuery::Category(CardCategoryFilter::ContinuousTrap),
            ]),
        ]),
        _ => match category_filter_from_suffix(category_suffix) {
            Some(cat) => CardQuery::And(vec![base, CardQuery::Category(cat)]),
            None => base,
        },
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

/// Source/location deck-origin scope inferred from PSCT zone phrases or Master Rule cost legality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DeckZoneScope {
    #[default]
    Any,
    MainDeckOnly,
    ExtraDeckOnly,
    FaceUpExtraDeckOnly,
    FaceDownExtraDeckOnly,
}

impl DeckZoneScope {
    #[inline]
    pub const fn disambiguation_suffix(self) -> &'static str {
        match self {
            Self::Any => "",
            Self::MainDeckOnly => " (Main Deck)",
            Self::ExtraDeckOnly | Self::FaceDownExtraDeckOnly => " (Extra Deck)",
            Self::FaceUpExtraDeckOnly => " (Face-up Extra Deck)",
        }
    }
}

const ZONE_DECK: u8 = 1 << 0;
const ZONE_HAND: u8 = 1 << 1;
const ZONE_EXTRA: u8 = 1 << 2;
const ZONE_OTHER: u8 = 1 << 3;
const ZONE_MAIN_DECK: u8 = 1 << 4;

const SUMMON_SUBTYPE_FUSION: u8 = 1 << 0;
const SUMMON_SUBTYPE_SYNCHRO: u8 = 1 << 1;
const SUMMON_SUBTYPE_XYZ: u8 = 1 << 2;
const SUMMON_SUBTYPE_LINK: u8 = 1 << 3;
const SUMMON_SUBTYPE_RITUAL: u8 = 1 << 4;
const SUMMON_SUBTYPE_ALL_ED: u8 =
    SUMMON_SUBTYPE_FUSION | SUMMON_SUBTYPE_SYNCHRO | SUMMON_SUBTYPE_XYZ | SUMMON_SUBTYPE_LINK;

#[inline]
const fn summon_subtype_mask_to_scope(mask: u8) -> DeckZoneScope {
    if mask == 0 {
        DeckZoneScope::Any
    } else if (mask & !SUMMON_SUBTYPE_ALL_ED) == 0 {
        DeckZoneScope::FaceDownExtraDeckOnly
    } else if mask == SUMMON_SUBTYPE_RITUAL {
        DeckZoneScope::MainDeckOnly
    } else {
        DeckZoneScope::Any
    }
}

fn summon_subtype_mask_to_categories(mask: u8) -> Vec<CardCategoryFilter> {
    let mut out = Vec::new();
    if (mask & SUMMON_SUBTYPE_FUSION) != 0 {
        out.push(CardCategoryFilter::FusionMonster);
    }
    if (mask & SUMMON_SUBTYPE_SYNCHRO) != 0 {
        out.push(CardCategoryFilter::SynchroMonster);
    }
    if (mask & SUMMON_SUBTYPE_XYZ) != 0 {
        out.push(CardCategoryFilter::XyzMonster);
    }
    if (mask & SUMMON_SUBTYPE_LINK) != 0 {
        out.push(CardCategoryFilter::LinkMonster);
    }
    if (mask & SUMMON_SUBTYPE_RITUAL) != 0 {
        out.push(CardCategoryFilter::RitualMonster);
    }
    out
}

fn apply_summon_subtype_mask_to_query(query: CardQuery, mask: u8) -> CardQuery {
    if mask == 0 {
        return query;
    }
    let sum_cats = summon_subtype_mask_to_categories(mask);
    if sum_cats.is_empty() {
        return query;
    }
    let sum_filter = match sum_cats.as_slice() {
        [single] => CardQuery::Category(*single),
        many => CardQuery::Or(many.iter().copied().map(CardQuery::Category).collect()),
    };
    let is_generic_monster_or_ed_md = |cat: CardCategoryFilter| {
        matches!(
            cat,
            CardCategoryFilter::Monster
                | CardCategoryFilter::MainDeckMonster
                | CardCategoryFilter::ExtraDeckMonster
                | CardCategoryFilter::MainDeckCard
        )
    };
    match query {
        CardQuery::Category(cat) if is_generic_monster_or_ed_md(cat) => sum_filter,
        CardQuery::Category(cat) => {
            if sum_cats.as_slice() == [cat] {
                CardQuery::Category(cat)
            } else {
                CardQuery::And(vec![CardQuery::Category(cat), sum_filter])
            }
        }
        CardQuery::And(mut items) => {
            let mut replaced = false;
            for it in &mut items {
                if let CardQuery::Category(cat) = *it {
                    if is_generic_monster_or_ed_md(cat) {
                        *it = sum_filter.clone();
                        replaced = true;
                        break;
                    }
                    if sum_cats.as_slice() == [cat] {
                        replaced = true;
                        break;
                    }
                }
            }
            if !replaced && !items.contains(&sum_filter) {
                items.push(sum_filter);
            }
            CardQuery::And(items)
        }
        CardQuery::Except(base, ex) => CardQuery::Except(
            Box::new(apply_summon_subtype_mask_to_query(*base, mask)),
            ex,
        ),
        other => CardQuery::And(vec![other, sum_filter]),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ZoneScanBits {
    pub(crate) source_bits: u8,
    pub(crate) dest_bits: u8,
    pub(crate) face_up_extra: bool,
    pub(crate) face_down_extra: bool,
    pub(crate) only_pendulum_zone: bool,
    pub(crate) normal_or_tribute_summoned: bool,
    pub(crate) summon_subtype_mask: u8,
    pub(crate) post_origin: Option<DeckOriginMod>,
}

impl ZoneScanBits {
    #[inline]
    pub(crate) const fn merge(self, other: Self) -> Self {
        let only_pendulum_zone = match (self.source_bits != 0, other.source_bits != 0) {
            (false, false) => false,
            (true, false) => self.only_pendulum_zone,
            (false, true) => other.only_pendulum_zone,
            (true, true) => self.only_pendulum_zone && other.only_pendulum_zone,
        };
        let post_origin = match self.post_origin {
            Some(origin) => Some(origin),
            None => other.post_origin,
        };
        Self {
            source_bits: self.source_bits | other.source_bits,
            dest_bits: self.dest_bits | other.dest_bits,
            face_up_extra: self.face_up_extra || other.face_up_extra,
            face_down_extra: self.face_down_extra || other.face_down_extra,
            only_pendulum_zone,
            normal_or_tribute_summoned: self.normal_or_tribute_summoned
                || other.normal_or_tribute_summoned,
            summon_subtype_mask: self.summon_subtype_mask | other.summon_subtype_mask,
            post_origin,
        }
    }

    #[inline]
    pub(crate) fn add_other_source(&mut self) {
        self.source_bits |= ZONE_OTHER;
        self.only_pendulum_zone = false;
    }

    #[inline]
    pub(crate) fn add_duel_zone_source(
        &mut self,
        z: DuelZone,
        slice: &str,
        face_up: bool,
        face_down: bool,
    ) {
        let is_pzone =
            z == DuelZone::SpellTrapZone && starts_with_ignore_ascii_case(slice, "pendulum");
        self.only_pendulum_zone = if self.source_bits == 0 {
            is_pzone
        } else {
            self.only_pendulum_zone && is_pzone
        };
        self.source_bits |= duel_zone_bit(z);
        if z == DuelZone::ExtraDeck {
            if face_up {
                self.face_up_extra = true;
            }
            if face_down {
                self.face_down_extra = true;
            }
        }
    }

    #[inline]
    pub(crate) const fn to_scope(self, is_cost_to_hand: bool) -> DeckZoneScope {
        if self.summon_subtype_mask != 0 {
            let s_scope = summon_subtype_mask_to_scope(self.summon_subtype_mask);
            if !matches!(s_scope, DeckZoneScope::Any) {
                return s_scope;
            }
        }
        if let Some(origin) = self.post_origin {
            return origin.to_zone_scope();
        }
        if self.source_bits == ZONE_EXTRA {
            if self.face_up_extra && !self.face_down_extra {
                DeckZoneScope::FaceUpExtraDeckOnly
            } else if self.face_down_extra && !self.face_up_extra {
                DeckZoneScope::FaceDownExtraDeckOnly
            } else {
                DeckZoneScope::ExtraDeckOnly
            }
        } else if self.normal_or_tribute_summoned
            || is_cost_to_hand
            || (self.source_bits != 0 && (self.source_bits & !(ZONE_DECK | ZONE_HAND)) == 0)
        {
            DeckZoneScope::MainDeckOnly
        } else {
            DeckZoneScope::Any
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DeckOriginMod {
    Main,
    Extra,
    ExtraSummoned,
    NonExtra,
}

impl DeckOriginMod {
    #[inline]
    pub const fn label_prefix(self) -> &'static str {
        match self {
            Self::Main => "Main Deck",
            Self::Extra | Self::ExtraSummoned => "Extra Deck",
            Self::NonExtra => "non-Extra Deck",
        }
    }

    #[inline]
    pub const fn to_zone_scope(self) -> DeckZoneScope {
        match self {
            Self::Main | Self::NonExtra => DeckZoneScope::MainDeckOnly,
            Self::Extra => DeckZoneScope::FaceDownExtraDeckOnly,
            Self::ExtraSummoned => DeckZoneScope::ExtraDeckOnly,
        }
    }
}

#[inline]
pub(crate) fn classify_deck_origin_token(t: &SpannedToken<'_>) -> Option<DeckOriginMod> {
    match t.tok {
        Token::NonExtraDeck => Some(DeckOriginMod::NonExtra),
        Token::Zone(DuelZone::ExtraDeck) => Some(DeckOriginMod::Extra),
        Token::Zone(DuelZone::Deck) if starts_with_ignore_ascii_case(t.slice, "main") => {
            Some(DeckOriginMod::Main)
        }
        _ => None,
    }
}

#[inline]
const fn category_implies_main_deck(cat: CardCategoryFilter) -> bool {
    matches!(
        cat,
        CardCategoryFilter::MainDeckMonster
            | CardCategoryFilter::MainDeckCard
            | CardCategoryFilter::NormalMonster
            | CardCategoryFilter::RitualMonster
            | CardCategoryFilter::GeminiMonster
            | CardCategoryFilter::SpiritMonster
            | CardCategoryFilter::UnionMonster
            | CardCategoryFilter::FlipMonster
            | CardCategoryFilter::Spell
            | CardCategoryFilter::Trap
            | CardCategoryFilter::SpellOrTrap
            | CardCategoryFilter::NormalSpell
            | CardCategoryFilter::QuickPlaySpell
            | CardCategoryFilter::ContinuousSpell
            | CardCategoryFilter::EquipSpell
            | CardCategoryFilter::FieldSpell
            | CardCategoryFilter::RitualSpell
            | CardCategoryFilter::NormalTrap
            | CardCategoryFilter::ContinuousTrap
            | CardCategoryFilter::CounterTrap
    )
}

#[inline]
const fn category_implies_extra_deck(cat: CardCategoryFilter) -> bool {
    matches!(
        cat,
        CardCategoryFilter::ExtraDeckMonster
            | CardCategoryFilter::FusionMonster
            | CardCategoryFilter::SynchroMonster
            | CardCategoryFilter::XyzMonster
            | CardCategoryFilter::LinkMonster
    )
}

#[inline]
const fn category_capable_of_extra_deck(cat: CardCategoryFilter) -> bool {
    category_implies_extra_deck(cat) || matches!(cat, CardCategoryFilter::PendulumMonster)
}

/// Returns true if `q` is an excluded `CardQuery::Archetype` (or a disjunction of archetypes).
pub fn query_is_archetype_exclusion(q: &CardQuery) -> bool {
    match q {
        CardQuery::Archetype { .. } => true,
        CardQuery::Or(items) => !items.is_empty() && items.iter().all(query_is_archetype_exclusion),
        _ => false,
    }
}

/// Returns true if `q` carries at least one specific positive card-pool anchor (archetype, mentions,
/// named card, level/rank/link, attribute, race, stat, or specific monster/spell/trap subtype).
/// Excluded `CardQuery::Archetype` complements (`non-"Archetype"`) require `query_has_specific_anchor(base)`.
pub fn query_has_specific_anchor(q: &CardQuery) -> bool {
    match q {
        CardQuery::Archetype { .. }
        | CardQuery::MentionsCard(_)
        | CardQuery::NamedCard(_)
        | CardQuery::TextContains(_)
        | CardQuery::LevelRankLink { .. }
        | CardQuery::Attribute(_)
        | CardQuery::Race(_)
        | CardQuery::Stat { .. } => true,
        CardQuery::Category(cat) => matches!(
            cat,
            CardCategoryFilter::RitualMonster
                | CardCategoryFilter::PendulumMonster
                | CardCategoryFilter::NormalMonster
                | CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster
                | CardCategoryFilter::Tuner
                | CardCategoryFilter::GeminiMonster
                | CardCategoryFilter::SpiritMonster
                | CardCategoryFilter::UnionMonster
                | CardCategoryFilter::FlipMonster
                | CardCategoryFilter::ToonMonster
                | CardCategoryFilter::NormalSpell
                | CardCategoryFilter::QuickPlaySpell
                | CardCategoryFilter::ContinuousSpell
                | CardCategoryFilter::EquipSpell
                | CardCategoryFilter::FieldSpell
                | CardCategoryFilter::RitualSpell
                | CardCategoryFilter::NormalTrap
                | CardCategoryFilter::ContinuousTrap
                | CardCategoryFilter::CounterTrap
        ),
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().any(query_has_specific_anchor)
        }
        CardQuery::Except(base, excluded) => {
            query_has_specific_anchor(base)
                || (!query_is_archetype_exclusion(excluded)
                    && !matches!(
                        excluded.as_ref(),
                        CardQuery::Category(CardCategoryFilter::Tuner)
                    )
                    && (query_has_specific_anchor(excluded)
                        || matches!(
                            excluded.as_ref(),
                            CardQuery::Category(CardCategoryFilter::EffectMonster)
                        )))
        }
    }
}

/// Returns true if `q`'s deck-origin or frame category contradicts `scope` (and optional `is_cost_to_hand`).
pub fn query_deck_origin_contradicts_scope(
    q: &CardQuery,
    scope: DeckZoneScope,
    is_cost_to_hand: bool,
) -> bool {
    if scope == DeckZoneScope::Any {
        return false;
    }
    fn query_has_pendulum(q: &CardQuery) -> bool {
        match q {
            CardQuery::Category(CardCategoryFilter::PendulumMonster) => true,
            CardQuery::And(items) => items.iter().any(query_has_pendulum),
            CardQuery::Except(base, _) => query_has_pendulum(base),
            _ => false,
        }
    }
    fn inner(q: &CardQuery, scope: DeckZoneScope, is_cost_to_hand: bool, has_pend: bool) -> bool {
        match q {
            CardQuery::Category(cat) => match scope {
                DeckZoneScope::Any => false,
                DeckZoneScope::MainDeckOnly => category_implies_extra_deck(*cat),
                DeckZoneScope::ExtraDeckOnly => {
                    if matches_category(CardType::SPELL, *cat)
                        || matches_category(CardType::TRAP, *cat)
                        || *cat == CardCategoryFilter::MainDeckCard
                    {
                        true
                    } else if has_pend {
                        false
                    } else {
                        category_implies_main_deck(*cat)
                    }
                }
                DeckZoneScope::FaceDownExtraDeckOnly => category_implies_main_deck(*cat),
                DeckZoneScope::FaceUpExtraDeckOnly => {
                    if matches_category(CardType::SPELL, *cat)
                        || matches_category(CardType::TRAP, *cat)
                        || matches!(
                            cat,
                            CardCategoryFilter::MainDeckCard | CardCategoryFilter::LinkMonster
                        )
                    {
                        true
                    } else if is_cost_to_hand {
                        category_implies_extra_deck(*cat)
                    } else {
                        *cat == CardCategoryFilter::MainDeckMonster && !has_pend
                    }
                }
            },
            CardQuery::And(items) => {
                let pend = has_pend || query_has_pendulum(q);
                items
                    .iter()
                    .any(|it| inner(it, scope, is_cost_to_hand, pend))
            }
            CardQuery::Or(branches) => {
                !branches.is_empty()
                    && branches
                        .iter()
                        .all(|b| inner(b, scope, is_cost_to_hand, has_pend))
            }
            CardQuery::Except(base, _) => inner(base, scope, is_cost_to_hand, has_pend),
            _ => false,
        }
    }
    let has_pend = query_has_pendulum(q);
    inner(q, scope, is_cost_to_hand, has_pend)
}

fn prune_contradictory_scope_branches(
    q: CardQuery,
    scope: DeckZoneScope,
    is_cost_to_hand: bool,
) -> Option<CardQuery> {
    if scope == DeckZoneScope::Any {
        return Some(q);
    }
    if query_deck_origin_contradicts_scope(&q, scope, is_cost_to_hand) {
        return None;
    }
    match q {
        CardQuery::Or(branches) => {
            let mut kept: Vec<CardQuery> = branches
                .into_iter()
                .filter_map(|b| prune_contradictory_scope_branches(b, scope, is_cost_to_hand))
                .collect();
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => Some(CardQuery::Or(kept)),
            }
        }
        CardQuery::And(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    CardQuery::Or(_) => {
                        out.push(prune_contradictory_scope_branches(
                            item,
                            scope,
                            is_cost_to_hand,
                        )?);
                    }
                    other => out.push(other),
                }
            }
            Some(CardQuery::And(out))
        }
        CardQuery::Except(base, ex) => {
            prune_contradictory_scope_branches(*base, scope, is_cost_to_hand)
                .map(|new_base| CardQuery::Except(Box::new(new_base), ex))
        }
        other => Some(other),
    }
}

#[inline]
fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

#[inline]
fn ends_with_ignore_ascii_case(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len()
        && s.as_bytes()[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

#[derive(Debug, Clone)]
pub(crate) enum NPItem<'a> {
    Level(Vec<(LevelKind, CmpOp, u8)>),
    Attr(Attribute),
    NonAttr(Attribute),
    Race(Race),
    NonRace(Race),
    SubType(SubTypeToken),
    NonSubType(SubTypeToken),
    DeckOrigin(DeckOriginMod),
    Tuner,
    NonTuner,
    Quoted(&'a str, Span),
    NonQuoted(&'a str, Span),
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
    pub zone_scope: DeckZoneScope,
    pub post_origin: Option<DeckOriginMod>,
    pub summon_subtype_mask: u8,
    pub is_cost_to_hand: bool,
    pub has_explicit_zone: bool,
    pub only_pendulum_zone: bool,
    pub mid_zone_bits: ZoneScanBits,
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
    } else if kind == LevelKind::Rank && saw_link {
        kind = LevelKind::RankLink;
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
            (true, Token::Question) => Some(STAT_QUESTION_MARK),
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
        !t.in_paren
            && (matches!(t.tok, Token::And | Token::Or | Token::AndOr | Token::Slash)
                || t.slice == "&")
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
            | Token::NonExtraDeck
            | Token::Quoted
    )
}

pub(crate) fn is_non_quoted_at_allow_paren(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    allow_in_paren: bool,
) -> bool {
    let (Some(t0), Some(t1)) = (tokens.get(idx), tokens.get(idx + 1)) else {
        return false;
    };
    if t0.in_paren != t1.in_paren
        || (!allow_in_paren && t0.in_paren)
        || t0.tok != Token::Word
        || !t0.slice.eq_ignore_ascii_case("non-")
        || t1.tok != Token::Quoted
    {
        return false;
    }
    let inner = t1.unquoted_inner().trim();
    let lower = inner.to_ascii_lowercase();
    !inner.is_empty() && !is_token_entity_name(&lower) && !is_counter_entity_name(&lower)
}

#[inline]
pub(crate) fn is_non_quoted_at(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    is_non_quoted_at_allow_paren(tokens, idx, false)
}

fn is_non_structural_adj(t: &SpannedToken<'_>) -> bool {
    !t.in_paren
        && ((t.tok == Token::Word
            && (t.slice.eq_ignore_ascii_case("face-up")
                || t.slice.eq_ignore_ascii_case("face-down")
                || t.slice.eq_ignore_ascii_case("other")
                || t.slice.eq_ignore_ascii_case("excavated")
                || t.slice.eq_ignore_ascii_case("drawn")
                || t.slice.eq_ignore_ascii_case("revealed")))
            || (t.tok == Token::ActionVerb(ActionVerbToken::Discard)
                && t.slice.eq_ignore_ascii_case("discarded"))
            || (t.tok == Token::Zone(DuelZone::Banished)
                && t.slice.eq_ignore_ascii_case("banished")))
}

fn consume_non_structural_adjectives<'a>(input: &mut &[SpannedToken<'a>]) {
    loop {
        if let Some(first) = input.first() {
            if is_non_structural_adj(first) {
                *input = &input[1..];
                continue;
            }
        }
        // `[Attack|Defense] Position`
        if input.len() >= 2
            && !input[0].in_paren
            && !input[1].in_paren
            && (input[0].slice.eq_ignore_ascii_case("attack")
                || input[0].slice.eq_ignore_ascii_case("defense"))
            && input[1].slice.eq_ignore_ascii_case("position")
        {
            *input = &input[2..];
            continue;
        }
        // `Normal Summoned/Set`, `Special Summoned`, etc.
        if !input.is_empty()
            && !input[0].in_paren
            && matches!(
                input[0].tok,
                Token::ActionVerb(
                    ActionVerbToken::NormalSummon
                        | ActionVerbToken::SpecialSummon
                        | ActionVerbToken::ExtraSummon
                )
            )
            && (contains_ignore_ascii_case(input[0].slice, "summoned")
                || input
                    .get(1)
                    .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("ed")))
        {
            let mut step = if input
                .get(1)
                .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("ed"))
            {
                2usize
            } else {
                1usize
            };
            if input.len() >= step + 2
                && !input[step].in_paren
                && !input[step + 1].in_paren
                && input[step].tok == Token::Slash
                && (input[step + 1].tok == Token::ActionVerb(ActionVerbToken::Set)
                    || input[step + 1].slice.eq_ignore_ascii_case("set"))
            {
                step += 2;
            }
            if input.get(step).is_some_and(|next| {
                !next.in_paren
                    && (is_modifier_token(next.tok)
                        || is_non_quoted_at(input, step)
                        || classify_deck_origin_token(next).is_some()
                        || matches!(next.tok, Token::HeadCategory(_))
                        || is_non_structural_adj(next))
            }) {
                *input = &input[step..];
                continue;
            }
        }
        // `Tribute Summoned`, `Flip Summoned`, etc.
        if input.len() >= 2
            && !input[0].in_paren
            && !input[1].in_paren
            && (matches!(input[0].tok, Token::HeadCategory(HeadCategory::Tribute))
                || matches!(input[0].tok, Token::SubType(_))
                || input[0].slice.eq_ignore_ascii_case("special")
                || input[0].slice.eq_ignore_ascii_case("normal"))
            && (input[1].slice.eq_ignore_ascii_case("summoned")
                || input[1].slice.eq_ignore_ascii_case("summoned/set"))
        {
            let mut step = 2usize;
            if input.len() >= 4
                && !input[2].in_paren
                && !input[3].in_paren
                && input[2].tok == Token::Slash
                && (input[3].tok == Token::ActionVerb(ActionVerbToken::Set)
                    || input[3].slice.eq_ignore_ascii_case("set"))
            {
                step = 4;
            }
            if input.get(step).is_some_and(|next| {
                !next.in_paren
                    && (is_modifier_token(next.tok)
                        || is_non_quoted_at(input, step)
                        || classify_deck_origin_token(next).is_some()
                        || matches!(next.tok, Token::HeadCategory(_))
                        || is_non_structural_adj(next))
            }) {
                *input = &input[step..];
                continue;
            }
        }
        break;
    }
}

fn parse_connector_before_modifier<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    // Only consume a connector (`,`, `/`, `or`, `and`, `and/or`, or `through`)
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
                    || is_non_quoted_at(input, 0)
                    || classify_deck_origin_token(next).is_some()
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
    if first.in_paren || contains_ignore_ascii_case(first.slice, "monster") {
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
                && (is_modifier_token(next.tok)
                    || is_non_quoted_at(input, 1)
                    || classify_deck_origin_token(next).is_some()
                    || matches!(next.tok, Token::HeadCategory(_))) =>
        {
            let _ = any.parse_next(input)?;
            Ok(item)
        }
        _ => Err(ErrMode::Backtrack(ContextError::new())),
    }
}

fn parse_non_quoted_pre_item<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    if !is_non_quoted_at(input, 0) {
        return Err(ErrMode::Backtrack(ContextError::new()));
    }
    let quote_tok = input[1];
    *input = &input[2..];
    Ok(NPItem::NonQuoted(
        quote_tok.unquoted_inner().trim(),
        quote_tok.span,
    ))
}

pub(crate) fn parse_np_pre_item<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<NPItem<'a>> {
    let item = alt((
        parse_level_mod.map(NPItem::Level),
        parse_tuner_pre_item,
        parse_non_quoted_pre_item,
        any.verify_map(|t: SpannedToken<'a>| {
            if t.in_paren {
                return None;
            }
            if let Some(origin) = classify_deck_origin_token(&t) {
                return Some(NPItem::DeckOrigin(origin));
            }
            match t.tok {
                Token::Attribute(a) => Some(NPItem::Attr(a)),
                Token::NonAttribute(a) => Some(NPItem::NonAttr(a)),
                Token::Race(r) => Some(NPItem::Race(r)),
                Token::NonRace(r) => Some(NPItem::NonRace(r)),
                Token::SubType(st) => {
                    if st == SubTypeToken::Field && t.slice == "field" {
                        None
                    } else {
                        Some(NPItem::SubType(st))
                    }
                }
                Token::NonSubType(st) => Some(NPItem::NonSubType(st)),
                Token::Quoted => {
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
            }
        }),
        parse_connector_before_modifier,
    ))
    .parse_next(input)?;
    consume_non_structural_adjectives(input);
    Ok(item)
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
    let _has_count = opt(alt((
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

    consume_non_structural_adjectives(input);

    let mut items: Vec<NPItem<'a>> = repeat(0.., parse_np_pre_item).parse_next(input)?;
    if !items.is_empty() {
        let _ = opt(any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::Comma))
            .parse_next(input)?;
    }
    let (head_cat, _head_is_plural, head_span) = parse_head_category_token.parse_next(input)?;

    let mut end_offset = head_span.end;
    let mut mid_zone_bits = ZoneScanBits::default();
    if let Some(first_tok) = input.first() {
        if !first_tok.in_paren && first_tok.tok == Token::Quoted {
            let inner = first_tok.unquoted_inner().trim();
            if inner.eq_ignore_ascii_case("Fur Hire") {
                items.push(NPItem::Quoted(inner, first_tok.span));
                end_offset = first_tok.span.end;
                *input = &input[1..];
            }
        }
    }

    // Check for a following parenthesized Race/Attribute group (immediately or after `with different Types`, etc.),
    // e.g. `1 LIGHT Ritual Monster (Warrior or Dragon)`, `1 LIGHT monster (Beast, Plant, or Fairy)`,
    // or `2 monsters with different Types (Fiend, Illusion, or Spellcaster)`
    let mut lparen_opt: Option<usize> = None;
    for idx in 0..input.len().min(7) {
        let t = &input[idx];
        if t.in_paren {
            continue;
        }
        if t.tok == Token::LParen {
            lparen_opt = Some(idx);
            break;
        }
        if matches!(
            t.tok,
            Token::Colon
                | Token::Semicolon
                | Token::Period
                | Token::Conjunction(_)
                | Token::HeadCategory(_)
                | Token::Quoted
                | Token::ActionVerb(_)
                | Token::StatKw(_)
                | Token::LevelRankLinkKw(_)
                | Token::LinkRating(_)
                | Token::Comma
                | Token::Or
                | Token::AndOr
        ) {
            break;
        }
    }
    if let Some(lparen_idx) = lparen_opt {
        if let Some(rparen_rel) = input[lparen_idx + 1..]
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::RParen)
        {
            let rparen_idx = lparen_idx + 1 + rparen_rel;
            let inner = &input[lparen_idx + 1..rparen_idx];
            let has_race_or_attr = inner.iter().any(|t| {
                matches!(
                    t.tok,
                    Token::Race(_)
                        | Token::NonRace(_)
                        | Token::Attribute(_)
                        | Token::NonAttribute(_)
                )
            });
            let all_valid = !inner.is_empty()
                && inner.iter().all(|t| {
                    matches!(
                        t.tok,
                        Token::Race(_)
                            | Token::NonRace(_)
                            | Token::Attribute(_)
                            | Token::NonAttribute(_)
                            | Token::Or
                            | Token::And
                            | Token::AndOr
                            | Token::Comma
                            | Token::Slash
                            | Token::Number(1)
                    )
                });
            if has_race_or_attr && all_valid {
                if lparen_idx > 0 {
                    mid_zone_bits =
                        mid_zone_bits.merge(scan_post_np_zones(&input[..lparen_idx], 0, 0));
                }
                for t in inner {
                    match t.tok {
                        Token::Race(r) => items.push(NPItem::Race(r)),
                        Token::NonRace(r) => items.push(NPItem::NonRace(r)),
                        Token::Attribute(a) => items.push(NPItem::Attr(a)),
                        Token::NonAttribute(a) => items.push(NPItem::NonAttr(a)),
                        _ => {}
                    }
                }
                end_offset = input[rparen_idx].span.end;
                *input = &input[rparen_idx + 1..];
            }
        }
    }

    // Check for post-head `that is/are <Race/Attribute list>` (directly or after short zone phrases like `in your field and GY`)
    {
        let lookahead = *input;
        for idx in 0..lookahead.len().min(10) {
            let t = &lookahead[idx];
            if t.in_paren {
                continue;
            }
            if matches!(
                t.tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::HeadCategory(_)
                    | Token::Quoted
                    | Token::ActionVerb(_)
            ) {
                break;
            }
            if t.tok == Token::That
                && lookahead.get(idx + 1).is_some_and(|next| {
                    !next.in_paren
                        && (next.slice.eq_ignore_ascii_case("is")
                            || next.slice.eq_ignore_ascii_case("are"))
                })
            {
                let mut cur = idx + 2;
                let mut last_matched: Option<usize> = None;
                let mut extracted = Vec::new();
                while cur < lookahead.len() {
                    let ct = &lookahead[cur];
                    if ct.in_paren {
                        break;
                    }
                    match ct.tok {
                        Token::Race(r) => {
                            extracted.push(NPItem::Race(r));
                            last_matched = Some(cur);
                            cur += 1;
                        }
                        Token::NonRace(r) => {
                            extracted.push(NPItem::NonRace(r));
                            last_matched = Some(cur);
                            cur += 1;
                        }
                        Token::Attribute(a) => {
                            extracted.push(NPItem::Attr(a));
                            last_matched = Some(cur);
                        }
                        Token::NonAttribute(a) => {
                            extracted.push(NPItem::NonAttr(a));
                            last_matched = Some(cur);
                        }
                        Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
                            if last_matched.is_some() =>
                        {
                            cur += 1;
                            continue;
                        }
                        _ => break,
                    }
                    if matches!(ct.tok, Token::Attribute(_) | Token::NonAttribute(_)) {
                        cur += 1;
                    }
                }
                if let Some(last_idx) = last_matched {
                    let followed_by_noun = lookahead.get(last_idx + 1).is_some_and(|next| {
                        matches!(
                            next.tok,
                            Token::HeadCategory(_) | Token::SubType(_) | Token::NonSubType(_)
                        )
                    });
                    if !followed_by_noun && !extracted.is_empty() {
                        if idx > 0 {
                            mid_zone_bits =
                                mid_zone_bits.merge(scan_post_np_zones(&lookahead[..idx], 0, 0));
                        }
                        items.extend(extracted);
                        end_offset = lookahead[last_idx].span.end;
                        *input = &lookahead[last_idx + 1..];
                    }
                }
                break;
            }
        }
    }

    let before_post_stats = *input;
    let (mut post_stats, mut post_stats_is_or) = opt(parse_post_stat_clause)
        .parse_next(input)?
        .unwrap_or_default();
    if !post_stats.is_empty() {
        let consumed_stats = before_post_stats.len() - input.len();
        if consumed_stats > 0 {
            end_offset = before_post_stats[consumed_stats - 1].span.end;
        }
    }
    if post_stats.is_empty() {
        let lookahead = *input;
        for idx in 0..lookahead.len().min(14) {
            if lookahead[idx].in_paren {
                continue;
            }
            if matches!(
                lookahead[idx].tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::HeadCategory(_)
                    | Token::Quoted
            ) || (matches!(lookahead[idx].tok, Token::Or | Token::And | Token::AndOr)
                && !lookahead[idx + 1..lookahead.len().min(idx + 4)]
                    .iter()
                    .any(|t| {
                        matches!(t.tok, Token::Zone(_)) || t.slice.eq_ignore_ascii_case("field")
                    }))
                || (lookahead[idx].tok == Token::Comma
                    && !lookahead
                        .get(idx + 1)
                        .is_some_and(|next| next.tok == Token::With))
            {
                break;
            }
            if !lookahead[idx].in_paren && lookahead[idx].tok == Token::With {
                let mut stat_slice = &lookahead[idx..];
                if let Ok((st, is_or)) = parse_post_stat_clause.parse_next(&mut stat_slice) {
                    post_stats = st;
                    post_stats_is_or = is_or;
                }
                break;
            }
        }
    }

    // Check if an `except "X"` clause follows (either directly or after a short zone phrase like `from your hand or Deck in your Pendulum Zone, except "X"`)
    let before_except = *input;
    let mut except_names = opt(parse_except_clause)
        .parse_next(input)?
        .unwrap_or_default();
    if !except_names.is_empty() {
        let consumed_except = before_except.len() - input.len();
        if consumed_except > 0 {
            end_offset = before_except[consumed_except - 1].span.end;
        }
    }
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
                    | Token::HeadCategory(_)
                    | Token::ActionVerb(_)
                    | Token::YouCanOnly
            ) || lookahead[idx]
                .is_any_word(&["cannot", "can't", "but", "while", "if", "when", "unless"])
            {
                break;
            }
            if lookahead[idx].tok == Token::Except {
                if is_prohibition_except(lookahead, idx) {
                    break;
                }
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

    Ok(ParsedRequirementNP {
        span: Span::new(start_span.start, end_offset),
        items,
        head_cat,
        post_stats,
        post_stats_is_or,
        except_names,
        zone_scope: DeckZoneScope::Any,
        post_origin: None,
        summon_subtype_mask: 0,
        is_cost_to_hand: false,
        has_explicit_zone: false,
        only_pendulum_zone: false,
        mid_zone_bits,
    })
}

impl<'a> ParsedRequirementNP<'a> {
    #[inline]
    pub fn has_explicit_deck_origin(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, NPItem::DeckOrigin(_)))
    }

    #[inline]
    pub fn has_any_explicit_deck_origin(&self) -> bool {
        self.has_explicit_deck_origin()
            || matches!(
                self.post_origin,
                Some(DeckOriginMod::Main | DeckOriginMod::Extra | DeckOriginMod::NonExtra)
            )
    }

    /// Returns true if this NP has at least one constraining filter (Level/Rank/Link, Attribute, Race, Stat,
    /// compound `Tuner`/`non-Tuner` + `SubType`, specific Monster/Spell/Trap SubType, explicit DeckOrigin, or Quoted Archetype).
    pub fn has_constraining_filter(&self) -> bool {
        let has_tuner = self.head_cat == HeadCategory::Tuner
            || self.items.iter().any(|item| matches!(item, NPItem::Tuner));
        let has_tuner_or_nontuner = has_tuner
            || self.head_cat == HeadCategory::NonTuner
            || self
                .items
                .iter()
                .any(|item| matches!(item, NPItem::NonTuner));
        let has_subtype = self
            .items
            .iter()
            .any(|item| matches!(item, NPItem::SubType(_) | NPItem::NonSubType(_)));

        let has_specific_monster_subtype = matches!(
            self.head_cat,
            HeadCategory::Monster
                | HeadCategory::Tribute
                | HeadCategory::Tuner
                | HeadCategory::NonTuner
        ) && self.items.iter().any(|item| {
            matches!(
                item,
                NPItem::SubType(
                    SubTypeToken::Fusion
                        | SubTypeToken::Synchro
                        | SubTypeToken::Xyz
                        | SubTypeToken::Link
                        | SubTypeToken::Pendulum
                        | SubTypeToken::Ritual
                        | SubTypeToken::Normal
                        | SubTypeToken::Gemini
                        | SubTypeToken::Spirit
                        | SubTypeToken::Union
                        | SubTypeToken::Flip
                        | SubTypeToken::Toon
                ) | NPItem::NonSubType(_)
            )
        });

        let has_spell_trap_subtype = matches!(
            self.head_cat,
            HeadCategory::Spell | HeadCategory::Trap | HeadCategory::SpellOrTrap
        ) && self
            .items
            .iter()
            .any(|item| matches!(item, NPItem::SubType(_) | NPItem::NonSubType(_)));

        !self.post_stats.is_empty()
            || self.post_origin.is_some()
            || self.summon_subtype_mask != 0
            || has_tuner
            || (has_tuner_or_nontuner && has_subtype)
            || has_specific_monster_subtype
            || has_spell_trap_subtype
            || self.items.iter().any(|item| {
                matches!(
                    item,
                    NPItem::Level(..)
                        | NPItem::Attr(_)
                        | NPItem::NonAttr(_)
                        | NPItem::Race(_)
                        | NPItem::NonRace(_)
                        | NPItem::DeckOrigin(_)
                        | NPItem::Quoted(..)
                )
            })
    }

    /// Returns true when an unquoted NP has a specific compound or level/stat/subtype constraint
    /// (excluding bare single-Race or single-Attribute generic monster filters like `1 Wyrm monster`).
    pub fn has_specific_disjunct_constraint(&self) -> bool {
        if !self.post_stats.is_empty()
            || self.post_origin.is_some()
            || self.head_cat == HeadCategory::Tuner
        {
            return true;
        }
        if self.items.iter().any(|item| {
            matches!(
                item,
                NPItem::Level(..)
                    | NPItem::Tuner
                    | NPItem::DeckOrigin(_)
                    | NPItem::SubType(
                        SubTypeToken::Fusion
                            | SubTypeToken::Synchro
                            | SubTypeToken::Xyz
                            | SubTypeToken::Link
                            | SubTypeToken::Pendulum
                            | SubTypeToken::Ritual
                            | SubTypeToken::Normal
                            | SubTypeToken::Gemini
                            | SubTypeToken::Spirit
                            | SubTypeToken::Union
                            | SubTypeToken::Flip
                            | SubTypeToken::Toon
                            | SubTypeToken::QuickPlay
                            | SubTypeToken::Continuous
                            | SubTypeToken::Equip
                            | SubTypeToken::Field
                            | SubTypeToken::Counter
                    )
                    | NPItem::NonSubType(_)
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

    /// Builds the `CardCategoryFilter` list for this NP's subtypes and head category (prior to zone-scope refinement).
    pub fn resolve_categories(&self) -> Vec<CardCategoryFilter> {
        self.resolve_categories_from_iter(self.items.iter())
    }

    fn resolve_categories_from_iter<'b>(
        &self,
        items_iter: impl Iterator<Item = &'b NPItem<'a>>,
    ) -> Vec<CardCategoryFilter>
    where
        'a: 'b,
    {
        let mut sub_cats = Vec::new();
        for item in items_iter {
            if let NPItem::SubType(st) = *item {
                if self.head_cat == HeadCategory::SpellOrTrap {
                    match st {
                        SubTypeToken::Normal => {
                            for c in [
                                CardCategoryFilter::NormalSpell,
                                CardCategoryFilter::NormalTrap,
                            ] {
                                if !sub_cats.contains(&c) {
                                    sub_cats.push(c);
                                }
                            }
                            continue;
                        }
                        SubTypeToken::Continuous => {
                            for c in [
                                CardCategoryFilter::ContinuousSpell,
                                CardCategoryFilter::ContinuousTrap,
                            ] {
                                if !sub_cats.contains(&c) {
                                    sub_cats.push(c);
                                }
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                if let Some(cat) = resolve_category_filter(Some(st), self.head_cat) {
                    if !sub_cats.contains(&cat) {
                        sub_cats.push(cat);
                    }
                }
            }
        }
        if sub_cats.is_empty() {
            if self.summon_subtype_mask != 0
                && matches!(
                    self.head_cat,
                    HeadCategory::Monster | HeadCategory::Card | HeadCategory::Tribute
                )
            {
                sub_cats.extend(summon_subtype_mask_to_categories(self.summon_subtype_mask));
            } else if let Some(cat) = resolve_category_filter(None, self.head_cat) {
                sub_cats.push(cat);
            }
        }
        sub_cats
    }

    #[inline]
    fn effective_deck_scope(&self, explicit_origin: Option<DeckOriginMod>) -> DeckZoneScope {
        if self.summon_subtype_mask != 0 {
            let s_scope = summon_subtype_mask_to_scope(self.summon_subtype_mask);
            if s_scope != DeckZoneScope::Any {
                return s_scope;
            }
        }
        match explicit_origin.or(self.post_origin) {
            Some(origin) => origin.to_zone_scope(),
            None => self.zone_scope,
        }
    }

    fn build_unquoted_query_from_slice(
        &self,
        slice: &[NPItem<'a>],
        include_post_stats: bool,
        index: Option<&CardIndex>,
    ) -> Option<(String, CardQuery)> {
        let mut filters = Vec::new();
        let mut exclusions: Vec<CardQuery> = Vec::new();
        let mut label_parts = Vec::new();
        let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
        let mut has_tuner = false;
        let mut has_non_tuner = self.head_cat == HeadCategory::NonTuner;
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut non_quoted_archs: Vec<&'a str> = Vec::new();
        let mut explicit_origin: Option<DeckOriginMod> = None;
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
                NPItem::DeckOrigin(origin) if explicit_origin.is_none() => {
                    explicit_origin = Some(*origin);
                }
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::NonQuoted(arch, _)
                    if !non_quoted_archs
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(arch)) =>
                {
                    non_quoted_archs.push(arch);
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
                label_parts.push(format_level_constraints_label(&[(kind, op, val)]));
            }
            many if !many.is_empty() => {
                label_parts.push(format_level_constraints_label(many));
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
        for &ex_arch in &non_quoted_archs {
            let setcode = index.and_then(|idx| idx.lookup_archetype_setcode(ex_arch));
            let ex_q = CardQuery::Archetype {
                name: ex_arch.to_string(),
                setcode,
            };
            if !exclusions.contains(&ex_q) {
                exclusions.push(ex_q);
            }
            label_parts.push(format!("non-\"{ex_arch}\""));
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
        if let Some(origin) = explicit_origin {
            label_parts.push(origin.label_prefix().to_string());
        }
        let mut post_stat_suffix = String::new();
        if include_post_stats && !self.post_stats.is_empty() {
            let mut stat_queries = Vec::with_capacity(self.post_stats.len());
            let mut stat_labels = Vec::with_capacity(self.post_stats.len());
            for &(kind, op, value) in &self.post_stats {
                stat_queries.push(CardQuery::Stat { kind, op, value });
                let stat_name = match kind {
                    StatKind::Atk => "ATK",
                    StatKind::Def => "DEF",
                };
                if value == STAT_QUESTION_MARK {
                    stat_labels.push(format!("? {stat_name}"));
                } else {
                    let op_str = match op {
                        CmpOp::Le => " or less ",
                        CmpOp::Ge => " or more ",
                        CmpOp::Eq => " ",
                    };
                    stat_labels.push(format!("{value}{op_str}{stat_name}"));
                }
            }
            if stat_queries.len() > 1 && self.post_stats_is_or {
                filters.push(CardQuery::Or(stat_queries));
            } else {
                filters.extend(stat_queries);
            }
            let joiner = if self.post_stats_is_or {
                " or "
            } else {
                " and "
            };
            post_stat_suffix = format!(" with {}", stat_labels.join(joiner));
        }

        let mut cats = self.resolve_categories();
        if self.summon_subtype_mask != 0 {
            let sum_cats = summon_subtype_mask_to_categories(self.summon_subtype_mask);
            if cats.is_empty() || cats.as_slice() == [CardCategoryFilter::Monster] {
                cats = sum_cats;
            } else if cats != sum_cats {
                let sum_q = match sum_cats.as_slice() {
                    [single] => CardQuery::Category(*single),
                    many => CardQuery::Or(many.iter().copied().map(CardQuery::Category).collect()),
                };
                if !filters.contains(&sum_q) {
                    filters.push(sum_q);
                }
            }
        }
        let eff_scope = self.effective_deck_scope(explicit_origin);
        let mut extra_scope_guards: [Option<CardCategoryFilter>; 2] = [None, None];

        match eff_scope {
            DeckZoneScope::MainDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] {
                    cats[0] = CardCategoryFilter::MainDeckMonster;
                } else if cats.is_empty() {
                    cats.push(CardCategoryFilter::MainDeckCard);
                } else if !cats.iter().all(|&c| category_implies_main_deck(c)) {
                    extra_scope_guards[0] = Some(CardCategoryFilter::MainDeckMonster);
                }
            }
            DeckZoneScope::ExtraDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                    cats.clear();
                    cats.push(CardCategoryFilter::ExtraDeckMonster);
                } else if cats.len() == 1
                    && !cats.iter().all(|&c| category_capable_of_extra_deck(c))
                {
                    extra_scope_guards[0] = Some(CardCategoryFilter::ExtraDeckMonster);
                }
            }
            DeckZoneScope::FaceDownExtraDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                    cats.clear();
                    cats.push(CardCategoryFilter::ExtraDeckMonster);
                } else if !cats.iter().all(|&c| category_implies_extra_deck(c)) {
                    extra_scope_guards[0] = Some(CardCategoryFilter::ExtraDeckMonster);
                }
            }
            DeckZoneScope::FaceUpExtraDeckOnly => {
                let is_spell_trap = !cats.is_empty()
                    && cats.iter().all(|&c| {
                        matches!(
                            c,
                            CardCategoryFilter::Spell
                                | CardCategoryFilter::Trap
                                | CardCategoryFilter::SpellOrTrap
                        )
                    });
                if !is_spell_trap {
                    if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                        cats.clear();
                        cats.push(CardCategoryFilter::PendulumMonster);
                    } else if !cats.contains(&CardCategoryFilter::PendulumMonster) {
                        extra_scope_guards[0] = Some(CardCategoryFilter::PendulumMonster);
                    }
                    if self.is_cost_to_hand {
                        extra_scope_guards[1] = Some(CardCategoryFilter::MainDeckMonster);
                    }
                }
            }
            DeckZoneScope::Any => {}
        }

        let has_specific_cat_without_origin = cats.iter().any(|c| {
            matches!(
                c,
                CardCategoryFilter::RitualMonster
                    | CardCategoryFilter::PendulumMonster
                    | CardCategoryFilter::NormalMonster
                    | CardCategoryFilter::FusionMonster
                    | CardCategoryFilter::SynchroMonster
                    | CardCategoryFilter::XyzMonster
                    | CardCategoryFilter::LinkMonster
                    | CardCategoryFilter::Tuner
                    | CardCategoryFilter::GeminiMonster
                    | CardCategoryFilter::SpiritMonster
                    | CardCategoryFilter::UnionMonster
                    | CardCategoryFilter::FlipMonster
                    | CardCategoryFilter::ToonMonster
                    | CardCategoryFilter::NormalSpell
                    | CardCategoryFilter::QuickPlaySpell
                    | CardCategoryFilter::ContinuousSpell
                    | CardCategoryFilter::EquipSpell
                    | CardCategoryFilter::FieldSpell
                    | CardCategoryFilter::RitualSpell
                    | CardCategoryFilter::NormalTrap
                    | CardCategoryFilter::ContinuousTrap
                    | CardCategoryFilter::CounterTrap
            )
        });
        if explicit_origin.is_none()
            && filters.is_empty()
            && exclusions.is_empty()
            && !has_specific_cat_without_origin
        {
            if let Some(po) = self.post_origin {
                label_parts.push(po.label_prefix().to_string());
            }
        }
        let has_specific_cat = explicit_origin.is_some()
            || self.post_origin.is_some()
            || has_specific_cat_without_origin;
        if filters.is_empty() && exclusions.is_empty() && !has_specific_cat && !self.is_cost_to_hand
        {
            return None;
        }

        match cats.as_slice() {
            [single] => {
                if filters.is_empty() && has_specific_cat && self.head_cat != HeadCategory::Card {
                    let parent_cat = match self.head_cat {
                        HeadCategory::Spell => CardCategoryFilter::Spell,
                        HeadCategory::Trap => CardCategoryFilter::Trap,
                        _ => CardCategoryFilter::Monster,
                    };
                    if parent_cat != *single
                        && !matches!(
                            *single,
                            CardCategoryFilter::MainDeckMonster
                                | CardCategoryFilter::ExtraDeckMonster
                        )
                    {
                        filters.push(CardQuery::Category(parent_cat));
                    }
                }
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
                    many.iter()
                        .copied()
                        .map(|c| {
                            if eff_scope == DeckZoneScope::ExtraDeckOnly
                                && !category_capable_of_extra_deck(c)
                            {
                                CardQuery::And(vec![
                                    CardQuery::Category(c),
                                    CardQuery::Category(CardCategoryFilter::ExtraDeckMonster),
                                ])
                            } else {
                                CardQuery::Category(c)
                            }
                        })
                        .collect(),
                ));
                let mut st_names: Vec<&str> = Vec::new();
                for item in slice {
                    if let NPItem::SubType(st) = *item {
                        let name = st.display_name();
                        if !st_names.contains(&name) {
                            st_names.push(name);
                        }
                    }
                }
                if st_names.is_empty() {
                    label_parts.push(self.head_cat.canonical_singular().to_string());
                } else {
                    label_parts.push(format!(
                        "{} {}",
                        st_names.join(" or "),
                        self.head_cat.canonical_singular()
                    ));
                }
            }
            _ => {}
        }

        for guard_cat in extra_scope_guards.into_iter().flatten() {
            if !filters.contains(&CardQuery::Category(guard_cat)) {
                filters.push(CardQuery::Category(guard_cat));
            }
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
            if let Some(ex_q) = resolve_except_name_query_opt(ex_name, index) {
                final_query = wrap_with_exclusion(final_query, ex_q);
            }
        }
        (final_query, _) = fallback_extra_deck_only_to_pendulum(final_query, eff_scope, index);
        let base_label = label_parts.join(" ");
        let full_label = if post_stat_suffix.is_empty() {
            base_label
        } else {
            format!("{base_label}{post_stat_suffix}")
        };
        Some((full_label, final_query))
    }

    /// Builds a `(label, CardQuery)` for an unquoted `ParsedRequirementNP`.
    pub fn build_unquoted_query(&self, index: &CardIndex) -> Option<(String, CardQuery)> {
        self.build_unquoted_query_from_slice(&self.items, true, Some(index))
    }

    /// Extracts any unquoted modifier groups that are separated from quoted archetypes by a disjunctive
    /// connector (`or`, `and/or`, `/`), such as `or EARTH Fairy` in `1 "Gravekeeper's" or EARTH Fairy monster`,
    /// `and/or Spellcaster` in `2 "Generaider" and/or Spellcaster monsters`, or `or Level 10` in
    /// `1 "Elemental HERO", "Neo-Spacian", or Level 10 monster`.
    pub fn build_disjunct_unquoted_queries(&self, index: &CardIndex) -> Vec<(String, CardQuery)> {
        self.build_disjunct_unquoted_queries_opt(Some(index))
    }

    fn build_disjunct_unquoted_queries_opt(
        &self,
        index: Option<&CardIndex>,
    ) -> Vec<(String, CardQuery)> {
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
        let seg_has_constraint = |seg: &[NPItem<'_>]| -> bool {
            seg.iter().any(|item| match item {
                NPItem::Level(..)
                | NPItem::Attr(_)
                | NPItem::NonAttr(_)
                | NPItem::Race(_)
                | NPItem::NonRace(_)
                | NPItem::DeckOrigin(_)
                | NPItem::Tuner
                | NPItem::NonSubType(_)
                | NPItem::NonQuoted(..) => true,
                NPItem::SubType(st) => match self.head_cat {
                    HeadCategory::Monster
                    | HeadCategory::Tribute
                    | HeadCategory::Tuner
                    | HeadCategory::NonTuner => matches!(
                        st,
                        SubTypeToken::Fusion
                            | SubTypeToken::Synchro
                            | SubTypeToken::Xyz
                            | SubTypeToken::Link
                            | SubTypeToken::Pendulum
                            | SubTypeToken::Ritual
                            | SubTypeToken::Normal
                            | SubTypeToken::Gemini
                            | SubTypeToken::Spirit
                            | SubTypeToken::Union
                            | SubTypeToken::Flip
                            | SubTypeToken::Toon
                    ),
                    HeadCategory::Spell | HeadCategory::Trap | HeadCategory::SpellOrTrap => true,
                    HeadCategory::Card => false,
                },
                _ => false,
            })
        };
        let push_disjunct_slice = |out: &mut Vec<(String, CardQuery)>,
                                   slice_items: &[NPItem<'a>]| {
            let has_non_quoted = slice_items
                .iter()
                .any(|item| matches!(item, NPItem::NonQuoted(..)));
            if let Some((lbl, q)) = self.build_unquoted_query_from_slice(slice_items, false, index)
            {
                if !has_non_quoted || query_has_specific_anchor(&q) {
                    out.push((lbl, q));
                }
            }
        };
        let pre_slice = &self.items[..first_quote_idx];
        let conjunctive_pre = if matches!(pre_slice.last(), Some(NPItem::Connector)) {
            &[][..]
        } else {
            pre_slice
        };
        if matches!(pre_slice.last(), Some(NPItem::Connector)) {
            let seg = &pre_slice[..pre_slice.len() - 1];
            if seg_has_constraint(seg) {
                push_disjunct_slice(&mut out, seg);
            }
        }

        // Post-quote modifiers separated from the last quote by a leading `Connector`
        let tail_slice = &self.items[last_quote_idx + 1..];
        if matches!(tail_slice.first(), Some(NPItem::Connector)) {
            for seg in tail_slice[1..].split(|item| matches!(item, NPItem::Connector)) {
                if seg_has_constraint(seg) {
                    let seg_has_level = seg.iter().any(|item| matches!(item, NPItem::Level(..)));
                    if !conjunctive_pre.is_empty() && !seg_has_level {
                        let mut combined = Vec::with_capacity(conjunctive_pre.len() + seg.len());
                        combined.extend_from_slice(conjunctive_pre);
                        combined.extend_from_slice(seg);
                        push_disjunct_slice(&mut out, &combined);
                    } else {
                        push_disjunct_slice(&mut out, seg);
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
        self.build_compound_archetype_query_opt(arch_name, setcode, category_suffix, Some(index))
    }

    pub(crate) fn build_compound_archetype_query_opt(
        &self,
        arch_name: &str,
        setcode: Option<u16>,
        category_suffix: &str,
        index: Option<&CardIndex>,
    ) -> CardQuery {
        let mut conjuncts = Vec::new();
        let mut exclusions: Vec<CardQuery> = Vec::new();
        let mut level_constraints: Vec<(LevelKind, CmpOp, u8)> = Vec::new();
        let mut has_tuner = false;
        let mut has_non_tuner = self.head_cat == HeadCategory::NonTuner
            || contains_ignore_ascii_case(category_suffix, "non-tuner");
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut non_quoted_archs: Vec<&'a str> = Vec::new();
        let mut explicit_origin: Option<DeckOriginMod> = None;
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
                NPItem::DeckOrigin(origin) if explicit_origin.is_none() => {
                    explicit_origin = Some(*origin);
                }
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::NonQuoted(arch, _)
                    if !non_quoted_archs
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(arch)) =>
                {
                    non_quoted_archs.push(arch);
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
        for &ex_arch in &non_quoted_archs {
            let setcode = index.and_then(|idx| idx.lookup_archetype_setcode(ex_arch));
            let ex_q = CardQuery::Archetype {
                name: ex_arch.to_string(),
                setcode,
            };
            if !exclusions.contains(&ex_q) {
                exclusions.push(ex_q);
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

        let mut cats = self.resolve_categories_from_iter(
            conjunctive_pre
                .iter()
                .chain(local_pre.iter())
                .chain(conjunctive_post.iter()),
        );
        let has_conjunctive_subtype = conjunctive_pre
            .iter()
            .chain(local_pre.iter())
            .chain(conjunctive_post.iter())
            .any(|item| matches!(item, NPItem::SubType(_)));
        if let Some(suf_cat) = category_filter_from_suffix(category_suffix) {
            if cats.is_empty()
                || (!has_conjunctive_subtype
                    && self.summon_subtype_mask == 0
                    && cats.as_slice() == [CardCategoryFilter::Monster]
                    && suf_cat != CardCategoryFilter::Monster
                    && !matches!(tail_slice.first(), Some(NPItem::Connector))
                    && !matches!(pre_slice.last(), Some(NPItem::Connector)))
            {
                cats.clear();
                cats.push(suf_cat);
            }
        }
        if self.summon_subtype_mask != 0 {
            let sum_cats = summon_subtype_mask_to_categories(self.summon_subtype_mask);
            if cats.is_empty() || cats.as_slice() == [CardCategoryFilter::Monster] {
                cats = sum_cats;
            } else if cats != sum_cats {
                let sum_q = match sum_cats.as_slice() {
                    [single] => CardQuery::Category(*single),
                    many => CardQuery::Or(many.iter().copied().map(CardQuery::Category).collect()),
                };
                if !conjuncts.contains(&sum_q) {
                    conjuncts.push(sum_q);
                }
            }
        }
        let eff_scope = self.effective_deck_scope(explicit_origin);
        let mut extra_scope_guards: [Option<CardCategoryFilter>; 2] = [None, None];
        match eff_scope {
            DeckZoneScope::MainDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] {
                    cats[0] = CardCategoryFilter::MainDeckMonster;
                } else if cats.is_empty() {
                    cats.push(CardCategoryFilter::MainDeckCard);
                } else if !cats.iter().all(|&c| category_implies_main_deck(c)) {
                    extra_scope_guards[0] = Some(CardCategoryFilter::MainDeckMonster);
                }
            }
            DeckZoneScope::ExtraDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                    cats.clear();
                    cats.push(CardCategoryFilter::ExtraDeckMonster);
                } else if cats.len() == 1
                    && !cats.iter().all(|&c| category_capable_of_extra_deck(c))
                {
                    extra_scope_guards[0] = Some(CardCategoryFilter::ExtraDeckMonster);
                }
            }
            DeckZoneScope::FaceDownExtraDeckOnly => {
                if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                    cats.clear();
                    cats.push(CardCategoryFilter::ExtraDeckMonster);
                } else if !cats.iter().all(|&c| category_implies_extra_deck(c)) {
                    extra_scope_guards[0] = Some(CardCategoryFilter::ExtraDeckMonster);
                }
            }
            DeckZoneScope::FaceUpExtraDeckOnly => {
                let is_spell_trap = !cats.is_empty()
                    && cats.iter().all(|&c| {
                        matches!(
                            c,
                            CardCategoryFilter::Spell
                                | CardCategoryFilter::Trap
                                | CardCategoryFilter::SpellOrTrap
                        )
                    });
                if !is_spell_trap {
                    if cats.as_slice() == [CardCategoryFilter::Monster] || cats.is_empty() {
                        cats.clear();
                        cats.push(CardCategoryFilter::PendulumMonster);
                    } else if !cats.contains(&CardCategoryFilter::PendulumMonster) {
                        extra_scope_guards[0] = Some(CardCategoryFilter::PendulumMonster);
                    }
                    if self.is_cost_to_hand {
                        extra_scope_guards[1] = Some(CardCategoryFilter::MainDeckMonster);
                    }
                }
            }
            DeckZoneScope::Any => {
                if self.only_pendulum_zone
                    && explicit_origin.is_none()
                    && (cats.is_empty() || cats.as_slice() == [CardCategoryFilter::Monster])
                {
                    let p_probe = CardQuery::And(vec![
                        CardQuery::Archetype {
                            name: arch_name.to_string(),
                            setcode,
                        },
                        CardQuery::Category(CardCategoryFilter::PendulumMonster),
                    ]);
                    if index.is_none_or(|idx| idx.has_any_match(&p_probe)) {
                        cats.clear();
                        cats.push(CardCategoryFilter::PendulumMonster);
                    }
                }
            }
        }

        match cats.as_slice() {
            [single] => {
                if !conjuncts.contains(&CardQuery::Category(*single)) {
                    conjuncts.push(CardQuery::Category(*single));
                }
            }
            many if !many.is_empty() => {
                conjuncts.push(CardQuery::Or(
                    many.iter()
                        .copied()
                        .map(|c| {
                            if eff_scope == DeckZoneScope::ExtraDeckOnly
                                && !category_capable_of_extra_deck(c)
                            {
                                CardQuery::And(vec![
                                    CardQuery::Category(c),
                                    CardQuery::Category(CardCategoryFilter::ExtraDeckMonster),
                                ])
                            } else {
                                CardQuery::Category(c)
                            }
                        })
                        .collect(),
                ));
            }
            _ => {}
        }
        for guard_cat in extra_scope_guards.into_iter().flatten() {
            if !conjuncts.contains(&CardQuery::Category(guard_cat)) {
                conjuncts.push(CardQuery::Category(guard_cat));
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
            if let Some(ex_q) = resolve_except_name_query_opt(ex_name, index) {
                arch_query = wrap_with_exclusion(arch_query, ex_q);
            }
        }
        (arch_query, _) = fallback_extra_deck_only_to_pendulum(arch_query, eff_scope, index);

        // If this NP has a single quoted archetype disjoined with unquoted modifier groups
        // (e.g., `1 "Gravekeeper's" or EARTH Fairy monster`, `2 "Generaider" and/or Spellcaster monsters`),
        // emit a `CardQuery::Or` over the archetype branch and the unquoted disjunct branch(es).
        if quoted_count == 1 {
            let disjuncts = self.build_disjunct_unquoted_queries_opt(index);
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
        let mut all_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut non_subtypes: Vec<SubTypeToken> = Vec::new();
        let mut non_quoted_archs: Vec<&'a str> = Vec::new();
        let mut explicit_origin: Option<DeckOriginMod> = None;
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
                NPItem::DeckOrigin(origin) if explicit_origin.is_none() => {
                    explicit_origin = Some(*origin);
                }
                NPItem::SubType(st) if !all_subtypes.contains(st) => {
                    all_subtypes.push(*st);
                }
                NPItem::NonSubType(st) if !non_subtypes.contains(st) => {
                    non_subtypes.push(*st);
                }
                NPItem::NonQuoted(arch, _)
                    if !non_quoted_archs
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(arch)) =>
                {
                    non_quoted_archs.push(arch);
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
        if !level_constraints.is_empty() {
            prefix_parts.push(format_level_constraints_label(&level_constraints));
        }
        if has_tuner && !contains_ignore_ascii_case(category_suffix, "tuner") {
            prefix_parts.push("Tuner".to_string());
        }
        if has_non_tuner && !contains_ignore_ascii_case(category_suffix, "non-tuner") {
            prefix_parts.push("non-Tuner".to_string());
        }
        let single_ability_pre_subtype = match all_subtypes.as_slice() {
            [st] if matches!(
                st,
                SubTypeToken::Gemini
                    | SubTypeToken::Spirit
                    | SubTypeToken::Union
                    | SubTypeToken::Flip
                    | SubTypeToken::Toon
            ) =>
            {
                Some(*st)
            }
            _ => None,
        };
        if let Some(st) = single_ability_pre_subtype {
            if !contains_ignore_ascii_case(category_suffix, st.display_name()) {
                prefix_parts.push(st.display_name().to_string());
            }
        }
        for st in &non_subtypes {
            prefix_parts.push(format!("non-{}", st.display_name()));
        }
        for &ex_arch in &non_quoted_archs {
            prefix_parts.push(format!("non-\"{ex_arch}\""));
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
        if let Some(origin) = explicit_origin {
            prefix_parts.push(origin.label_prefix().to_string());
        }

        let effective_cat_suffix: std::borrow::Cow<'_, str> = if single_ability_pre_subtype
            .is_none()
            && (!all_subtypes.is_empty()
                && (all_subtypes.len() >= 2
                    || !contains_ignore_ascii_case(
                        category_suffix,
                        all_subtypes[0].display_name(),
                    ))) {
            let st_joined: String = all_subtypes
                .iter()
                .map(|st| st.display_name())
                .collect::<Vec<_>>()
                .join(" or ");
            let head_noun = if category_suffix.eq_ignore_ascii_case("monster") {
                "Monster"
            } else if category_suffix.eq_ignore_ascii_case("monsters") {
                "Monsters"
            } else if category_suffix.eq_ignore_ascii_case("spell") {
                "Spell"
            } else if category_suffix.eq_ignore_ascii_case("spells") {
                "Spells"
            } else if category_suffix.eq_ignore_ascii_case("trap") {
                "Trap"
            } else if category_suffix.eq_ignore_ascii_case("traps") {
                "Traps"
            } else if category_suffix.eq_ignore_ascii_case("spell/trap") {
                "Spell/Trap"
            } else if category_suffix.eq_ignore_ascii_case("spells/traps") {
                "Spells/Traps"
            } else if category_suffix.eq_ignore_ascii_case("tuner") {
                "Tuner"
            } else if category_suffix.eq_ignore_ascii_case("tuners") {
                "Tuners"
            } else if category_suffix.eq_ignore_ascii_case("non-tuner") {
                "non-Tuner"
            } else if category_suffix.eq_ignore_ascii_case("non-tuners") {
                "non-Tuners"
            } else if category_suffix.eq_ignore_ascii_case("card") {
                "Card"
            } else if category_suffix.eq_ignore_ascii_case("cards") {
                "Cards"
            } else {
                category_suffix
            };
            if head_noun.is_empty() {
                std::borrow::Cow::Owned(st_joined)
            } else {
                std::borrow::Cow::Owned(format!("{st_joined} {head_noun}"))
            }
        } else if self.only_pendulum_zone
            && explicit_origin.is_none()
            && self.zone_scope == DeckZoneScope::Any
            && (category_suffix.eq_ignore_ascii_case("card")
                || category_suffix.eq_ignore_ascii_case("cards")
                || category_suffix.eq_ignore_ascii_case("monster")
                || category_suffix.eq_ignore_ascii_case("monsters"))
        {
            std::borrow::Cow::Borrowed("Pendulum Monster")
        } else {
            std::borrow::Cow::Borrowed(category_suffix)
        };
        let base_arch_label = format_archetype_label(arch_name, &effective_cat_suffix);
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
                if value == STAT_QUESTION_MARK {
                    stat_labels.push(format!("? {stat_name}"));
                } else {
                    let op_str = match op {
                        CmpOp::Le => " or less ",
                        CmpOp::Ge => " or more ",
                        CmpOp::Eq => " ",
                    };
                    stat_labels.push(format!("{value}{op_str}{stat_name}"));
                }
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

    pub(crate) fn format_compound_or_disjunct_archetype_label(
        &self,
        arch_name: &str,
        category_suffix: &str,
        index: Option<&CardIndex>,
    ) -> String {
        let base_lbl = self.format_compound_archetype_label(arch_name, category_suffix);
        let quoted_count = self
            .items
            .iter()
            .filter(|item| matches!(item, NPItem::Quoted(..)))
            .count();
        if quoted_count == 1 {
            let disjuncts = self.build_disjunct_unquoted_queries_opt(index);
            if !disjuncts.is_empty() {
                let disj_labels: Vec<&str> = disjuncts.iter().map(|(dl, _)| dl.as_str()).collect();
                return if base_lbl == format_archetype_label(arch_name, category_suffix) {
                    format!("\"{}\" or {}", arch_name, disj_labels.join(" or "))
                } else {
                    format!("{} or {}", base_lbl, disj_labels.join(" or "))
                };
            }
        }
        base_lbl
    }
}

fn cats_imply_fixed_deck_origin(cats: &[CardCategoryFilter], category_suffix: &str) -> bool {
    if !cats.is_empty() {
        return cats.iter().all(|&c| category_implies_main_deck(c))
            || cats.iter().all(|&c| category_implies_extra_deck(c));
    }
    category_filter_from_suffix(category_suffix)
        .is_some_and(|c| category_implies_main_deck(c) || category_implies_extra_deck(c))
}

fn cats_narrow_category_suffix(
    resolved_np_cats: &[CardCategoryFilter],
    category_suffix: &str,
) -> bool {
    if resolved_np_cats.is_empty() {
        return false;
    }
    match category_filter_from_suffix(category_suffix) {
        None => true,
        Some(suf_cat) => {
            resolved_np_cats != [suf_cat]
                && (resolved_np_cats.len() > 1
                    || matches!(
                        suf_cat,
                        CardCategoryFilter::Monster
                            | CardCategoryFilter::Spell
                            | CardCategoryFilter::Trap
                            | CardCategoryFilter::SpellOrTrap
                    ))
        }
    }
}

fn is_possessive_category_or_apostrophe(slice: &str) -> bool {
    if matches!(slice, "'s" | "'S" | "'") {
        return true;
    }
    let Some(stem) = slice
        .strip_suffix("'s")
        .or_else(|| slice.strip_suffix("'S"))
        .or_else(|| slice.strip_suffix('\''))
    else {
        return false;
    };
    [
        "card", "cards", "monster", "monsters", "spell", "spells", "trap", "traps", "tuner",
        "tuners", "pendulum",
    ]
    .iter()
    .any(|w| stem.eq_ignore_ascii_case(w))
}

fn is_non_np_quote_prohibited_or_effect_reference(
    tokens: &[SpannedToken<'_>],
    quote_span: Span,
) -> bool {
    let quote_in_paren = tokens
        .iter()
        .find(|t| t.span.start >= quote_span.start)
        .is_some_and(|t| t.in_paren);
    if let Some(mut k) = tokens.iter().position(|t| t.span.start >= quote_span.end) {
        while tokens.get(k).is_some_and(|t| {
            if t.in_paren != quote_in_paren || t.is_any_word(&["type", "types"]) {
                return false;
            }
            if starts_with_ignore_ascii_case(t.slice, "effect") {
                return tokens.get(k + 1).is_some_and(|nt| {
                    nt.in_paren == quote_in_paren
                        && (matches!(nt.tok, Token::HeadCategory(_))
                            || is_possessive_category_or_apostrophe(nt.slice)
                            || starts_with_ignore_ascii_case(nt.slice, "effect"))
                });
            }
            matches!(
                t.tok,
                Token::SubType(_)
                    | Token::HeadCategory(_)
                    | Token::Attribute(_)
                    | Token::Race(_)
                    | Token::Slash
            ) || is_possessive_category_or_apostrophe(t.slice)
                || t.is_any_word(&["activated", "trigger", "ignition", "quick"])
        }) {
            k += 1;
        }
        if let Some(nt) = tokens.get(k) {
            if nt.in_paren == quote_in_paren
                && (starts_with_ignore_ascii_case(nt.slice, "effect")
                    || nt.is_any_word(&["type", "types"]))
            {
                return true;
            }
        }
    }
    if let Some(mut pre_idx) = tokens.iter().position(|t| t.span.start >= quote_span.start) {
        while pre_idx > 0 && tokens[pre_idx - 1].in_paren == quote_in_paren {
            let prev = &tokens[pre_idx - 1];
            if prev.is_any_word(&["a", "an", "the", "card", "cards"])
                || matches!(
                    prev.tok,
                    Token::Quoted | Token::Comma | Token::And | Token::Or | Token::AndOr
                )
            {
                pre_idx -= 1;
            } else {
                break;
            }
        }
        if pre_idx > 0 && tokens[pre_idx - 1].in_paren == quote_in_paren {
            if tokens[pre_idx - 1].is_any_word(&["as", "become", "becomes"]) {
                return true;
            }
            if quote_in_paren
                && tokens[pre_idx - 1].is_word("of")
                && pre_idx >= 2
                && tokens[pre_idx - 2].in_paren == quote_in_paren
                && starts_with_ignore_ascii_case(tokens[pre_idx - 2].slice, "effect")
            {
                return true;
            }
        }
    }
    false
}

fn format_level_constraints_label(many: &[(LevelKind, CmpOp, u8)]) -> String {
    match many {
        &[(kind, op, val)] => {
            let prefix = kind.prefix_str();
            let suffix = match op {
                CmpOp::Le => " or lower",
                CmpOp::Ge => " or higher",
                CmpOp::Eq => "",
            };
            format!("{prefix}{val}{suffix}")
        }
        many if !many.is_empty() => {
            let first_kind = many[0].0;
            let all_same_kind_eq = many
                .iter()
                .all(|&(k, op, _)| k == first_kind && op == CmpOp::Eq);
            if all_same_kind_eq {
                let prefix = first_kind.prefix_str();
                let nums: Vec<String> = many.iter().map(|(_, _, v)| v.to_string()).collect();
                format!("{prefix}{}", nums.join("/"))
            } else {
                many.iter()
                    .map(|&(kind, op, val)| {
                        let prefix = kind.prefix_str();
                        let suffix = match op {
                            CmpOp::Le => " or lower",
                            CmpOp::Ge => " or higher",
                            CmpOp::Eq => "",
                        };
                        format!("{prefix}{val}{suffix}")
                    })
                    .collect::<Vec<_>>()
                    .join(" or ")
            }
        }
        _ => String::new(),
    }
}

fn normalize_label_for_scope_collision(lbl: &str) -> String {
    let lower = lbl.trim().to_ascii_lowercase();
    if let Some(stem) = lower.strip_suffix(" monsters") {
        format!("{stem} monster")
    } else if let Some(stem) = lower.strip_suffix(" cards") {
        format!("{stem} card")
    } else if let Some(stem) = lower.strip_suffix(" spells/traps") {
        format!("{stem} spell/trap")
    } else if let Some(stem) = lower.strip_suffix(" tuners") {
        format!("{stem} tuner")
    } else {
        lower
    }
}

/// Iterates `(seg_start, seg_end, delimiter_opt)` over top-level `'.' | '\n'` sentence
/// boundaries in `raw_text`, ignoring periods inside `"..."` quotes (resetting quote state on `\n`).
pub fn for_each_quote_aware_sentence_segment(
    raw_text: &str,
    mut f: impl FnMut(usize, usize, Option<char>) -> bool,
) -> bool {
    let mut in_quotes = false;
    let mut seg_start = 0usize;
    for (idx, ch) in raw_text.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch == '\n' {
            in_quotes = false;
            if f(seg_start, idx, Some('\n')) {
                return true;
            }
            seg_start = idx + 1;
            continue;
        }
        if !in_quotes && ch == '.' {
            if f(seg_start, idx, Some('.')) {
                return true;
            }
            seg_start = idx + ch.len_utf8();
        }
    }
    if seg_start < raw_text.len() {
        return f(seg_start, raw_text.len(), None);
    }
    false
}

pub(crate) fn enclosing_quote_aware_sentence_prefix(raw_text: &str, offset: usize) -> &str {
    let target = offset.min(raw_text.len());
    let mut sent_start = 0usize;
    for_each_quote_aware_sentence_segment(raw_text, |seg_start, seg_end, _delim| {
        if target >= seg_start && target <= seg_end {
            sent_start = seg_start;
            return true;
        }
        false
    });
    &raw_text[sent_start..target]
}

/// Iterates `(seg_start, seg_end, delimiter_opt)` over top-level `':' | ';' | '.' | '\n'` clause
/// boundaries in `raw_text`, ignoring delimiters inside `"..."` quotes (resetting quote state on `\n`).
fn for_each_quote_aware_clause_segment(
    raw_text: &str,
    mut f: impl FnMut(usize, usize, Option<char>) -> bool,
) -> bool {
    let mut in_quotes = false;
    let mut seg_start = 0usize;
    for (idx, ch) in raw_text.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch == '\n' {
            in_quotes = false;
            if f(seg_start, idx, Some('\n')) {
                return true;
            }
            seg_start = idx + 1;
            continue;
        }
        if !in_quotes && matches!(ch, ':' | ';' | '.') {
            if f(seg_start, idx, Some(ch)) {
                return true;
            }
            seg_start = idx + ch.len_utf8();
        }
    }
    if seg_start < raw_text.len() {
        return f(seg_start, raw_text.len(), None);
    }
    false
}

pub(crate) fn enclosing_quote_aware_clause_bounds(
    raw_text: &str,
    span: Span,
) -> (usize, usize, bool) {
    let target = span.start.min(raw_text.len());
    let mut found = (0usize, raw_text.len(), false);
    for_each_quote_aware_clause_segment(raw_text, |seg_start, seg_end, delim| {
        let contains_target = match delim {
            Some(_) => target >= seg_start && target < seg_end,
            None => target >= seg_start && target <= seg_end,
        };
        if contains_target {
            found = (seg_start, seg_end, delim == Some(';'));
            return true;
        }
        false
    });
    found
}

fn query_contains_pendulum_filter(q: &CardQuery) -> bool {
    match q {
        CardQuery::Category(CardCategoryFilter::PendulumMonster) => true,
        CardQuery::And(items) | CardQuery::Or(items) => {
            items.iter().any(query_contains_pendulum_filter)
        }
        CardQuery::Except(base, _) => query_contains_pendulum_filter(base),
        _ => false,
    }
}

fn replace_extra_deck_monster_with_pendulum(query: &CardQuery) -> Option<CardQuery> {
    match query {
        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster) => {
            Some(CardQuery::Category(CardCategoryFilter::PendulumMonster))
        }
        CardQuery::And(items) => {
            let mut changed = false;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if let Some(rep) = replace_extra_deck_monster_with_pendulum(item) {
                    changed = true;
                    if !out.contains(&rep) {
                        out.push(rep);
                    }
                } else if !out.contains(item) {
                    out.push(item.clone());
                }
            }
            changed.then(|| match out.len() {
                1 => out.pop().unwrap(),
                _ => CardQuery::And(out),
            })
        }
        CardQuery::Or(branches) => {
            let mut changed = false;
            let mut out = Vec::with_capacity(branches.len());
            for b in branches {
                if let Some(rep) = replace_extra_deck_monster_with_pendulum(b) {
                    changed = true;
                    out.push(rep);
                } else {
                    out.push(b.clone());
                }
            }
            changed.then_some(CardQuery::Or(out))
        }
        CardQuery::Except(base, ex) => replace_extra_deck_monster_with_pendulum(base)
            .map(|new_base| CardQuery::Except(Box::new(new_base), ex.clone())),
        _ => None,
    }
}

fn fallback_extra_deck_only_to_pendulum(
    query: CardQuery,
    scope: DeckZoneScope,
    index: Option<&CardIndex>,
) -> (CardQuery, DeckZoneScope) {
    if scope == DeckZoneScope::ExtraDeckOnly
        && !query_deck_origin_contradicts_scope(&query, scope, false)
    {
        if let Some(idx) = index {
            if !idx.has_any_match(&query) {
                if let Some(pend_q) = replace_extra_deck_monster_with_pendulum(&query) {
                    if idx.has_any_match(&pend_q) {
                        return (pend_q, DeckZoneScope::FaceUpExtraDeckOnly);
                    }
                }
            }
        }
    }
    (query, scope)
}

/// Intermediate single-pass archetype span resolution that defers whole-card scope-collision
/// scanning until a caller actually needs the disambiguated label.
pub struct ConstrainedArchetypeSpan {
    base_label: String,
    pub query: CardQuery,
    disambig_scope: Option<DeckZoneScope>,
    raw_scope: DeckZoneScope,
}

impl ConstrainedArchetypeSpan {
    pub fn into_label_and_query(
        self,
        raw_text: &str,
        span: Span,
        arch_name: &str,
    ) -> (String, CardQuery) {
        self.into_label_and_query_with_index(raw_text, span, arch_name, None)
    }

    pub fn into_label_and_query_with_index(
        mut self,
        raw_text: &str,
        span: Span,
        arch_name: &str,
        index: Option<&CardIndex>,
    ) -> (String, CardQuery) {
        if let Some(sc) = self.disambig_scope {
            let norm_self = normalize_label_for_scope_collision(&self.base_label);
            if has_conflicting_archetype_scope_in_text(
                raw_text,
                span,
                arch_name,
                &norm_self,
                sc,
                self.raw_scope,
                index,
            ) {
                self.base_label.push_str(sc.disambiguation_suffix());
            }
        }
        (self.base_label, self.query)
    }

    pub fn into_label_and_query_with_precomputed(
        mut self,
        precomputed: &PrecomputedArchetypeClauses<'_>,
        span: Span,
        arch_name: &str,
    ) -> (String, CardQuery) {
        if let Some(sc) = self.disambig_scope {
            let norm_self = normalize_label_for_scope_collision(&self.base_label);
            if precomputed.has_conflicting_scope(span, arch_name, &norm_self, sc, self.raw_scope) {
                self.base_label.push_str(sc.disambiguation_suffix());
            }
        }
        (self.base_label, self.query)
    }

    pub fn raw_scope_suffix(&self) -> &'static str {
        self.raw_scope.disambiguation_suffix()
    }

    pub fn effective_scope_suffix(&self) -> Option<&'static str> {
        self.disambig_scope
            .map(DeckZoneScope::disambiguation_suffix)
    }

    pub fn base_label(&self) -> &str {
        &self.base_label
    }
}

/// Three-state classification of a quoted archetype span within its enclosing PSCT clause.
pub enum ArchetypeSpanResolution {
    /// Span appears in a prohibited (`cannot ...`), self-treatment (`treated as a "X" card`),
    /// or effect/type-reference (`"X" effect`) position rather than a card requirement NP.
    ProhibitedOrEffectRef,
    /// Span is an archetype mention with no additional compound, disjunctive, or pool-narrowing constraints.
    Unconstrained,
    /// Span carries conjunctive modifiers, `except` exclusions, disjunctive branches, or a pool-narrowing `DeckZoneScope`.
    Constrained(ConstrainedArchetypeSpan),
}

enum SpanResolutionInner {
    ProhibitedOrEffectRef,
    Unconstrained(Option<(String, CardQuery)>),
    Constrained(ConstrainedArchetypeSpan),
}

struct QuotedArchScopeSummary<'a> {
    abs_span: Span,
    arch_name: &'a str,
    norm_label: String,
    scope: DeckZoneScope,
}

struct PrecomputedQuotedClause<'a> {
    seg_start: usize,
    seg_end: usize,
    has_delim: bool,
    is_pre_semicolon: bool,
    sent_prefix: &'a str,
    in_bullet_line: bool,
    bullet_scope: DeckZoneScope,
    tokens: Vec<SpannedToken<'a>>,
    nps: Vec<ParsedRequirementNP<'a>>,
}

/// Pre-tokenized clause and archetype NP scope table for a card's `raw_text`,
/// avoiding `O(K * C)` clause re-tokenization and NP re-scanning across `K` archetype spans.
pub struct PrecomputedArchetypeClauses<'a> {
    raw_text: &'a str,
    clauses: Vec<PrecomputedQuotedClause<'a>>,
    quote_scopes: Vec<QuotedArchScopeSummary<'a>>,
}

impl<'a> PrecomputedArchetypeClauses<'a> {
    pub fn new(raw_text: &'a str) -> Self {
        Self::new_with_index(raw_text, None)
    }

    pub fn new_with_index(raw_text: &'a str, index: Option<&CardIndex>) -> Self {
        let mut clauses = Vec::new();
        let mut quote_scopes = Vec::new();
        for_each_quote_aware_clause_segment(raw_text, |seg_start, seg_end, delim| {
            let seg = &raw_text[seg_start..seg_end];
            if !seg.as_bytes().contains(&b'"') {
                return false;
            }
            let is_pre_semicolon = delim == Some(';');
            let tokens = tokenize_psct(seg);
            let in_bullet_line = is_offset_in_bullet_line(raw_text, seg_start);
            let bullet_scope = if in_bullet_line {
                find_bullet_intro_scope_in_raw_text_with_tokens(raw_text, seg_start, &tokens)
            } else {
                DeckZoneScope::Any
            };
            let sent_prefix = enclosing_quote_aware_sentence_prefix(raw_text, seg_start);
            let mut nps =
                scan_clause_nps_with_sentence_context(&tokens, sent_prefix, is_pre_semicolon);
            if bullet_scope != DeckZoneScope::Any {
                for np in &mut nps {
                    if np.zone_scope == DeckZoneScope::Any && !np.has_explicit_zone {
                        np.zone_scope = bullet_scope;
                    }
                }
            }
            collect_clause_quote_scopes(
                raw_text,
                seg,
                seg_start,
                is_pre_semicolon,
                sent_prefix,
                in_bullet_line,
                bullet_scope,
                &tokens,
                &nps,
                index,
                &mut quote_scopes,
            );
            clauses.push(PrecomputedQuotedClause {
                seg_start,
                seg_end,
                has_delim: delim.is_some(),
                is_pre_semicolon,
                sent_prefix,
                in_bullet_line,
                bullet_scope,
                tokens,
                nps,
            });
            false
        });
        Self {
            raw_text,
            clauses,
            quote_scopes,
        }
    }

    pub fn resolve_span(
        &self,
        span: Span,
        arch_name: &str,
        setcode: Option<u16>,
        category_suffix: &str,
        index: &CardIndex,
    ) -> ArchetypeSpanResolution {
        let target = span.start.min(self.raw_text.len());
        let Some(cl) = self.clauses.iter().find(|cl| {
            if cl.has_delim {
                target >= cl.seg_start && target < cl.seg_end
            } else {
                target >= cl.seg_start && target <= cl.seg_end
            }
        }) else {
            return resolve_archetype_span_in_text(
                self.raw_text,
                span,
                arch_name,
                setcode,
                category_suffix,
                index,
            );
        };
        let clause_slice = &self.raw_text[cl.seg_start..cl.seg_end];
        match resolve_archetype_span_in_clause(
            clause_slice,
            cl.seg_start,
            cl.is_pre_semicolon,
            cl.sent_prefix,
            cl.in_bullet_line,
            cl.bullet_scope,
            &cl.tokens,
            &cl.nps,
            span,
            arch_name,
            setcode,
            category_suffix,
            Some(index),
        ) {
            SpanResolutionInner::ProhibitedOrEffectRef => {
                ArchetypeSpanResolution::ProhibitedOrEffectRef
            }
            SpanResolutionInner::Unconstrained(_) => ArchetypeSpanResolution::Unconstrained,
            SpanResolutionInner::Constrained(cs) => ArchetypeSpanResolution::Constrained(cs),
        }
    }

    fn has_conflicting_scope(
        &self,
        target_span: Span,
        arch_name: &str,
        norm_self_label: &str,
        self_scope: DeckZoneScope,
        raw_self_scope: DeckZoneScope,
    ) -> bool {
        self.quote_scopes.iter().any(|qs| {
            qs.abs_span != target_span
                && qs.arch_name.eq_ignore_ascii_case(arch_name)
                && qs.norm_label == norm_self_label
                && qs.scope != self_scope
                && qs.scope != raw_self_scope
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_clause_quote_scopes<'a>(
    raw_text: &'a str,
    seg: &'a str,
    seg_start: usize,
    is_pre_semicolon: bool,
    sent_prefix: &str,
    in_bullet_line: bool,
    bullet_scope: DeckZoneScope,
    tokens: &[SpannedToken<'a>],
    nps: &[ParsedRequirementNP<'a>],
    index: Option<&CardIndex>,
    out: &mut Vec<QuotedArchScopeSummary<'a>>,
) {
    for qt in tokens {
        if qt.tok != Token::Quoted {
            continue;
        }
        let q_name = qt.unquoted_inner().trim();
        if q_name.is_empty() {
            continue;
        }
        let rel_sp = qt.span;
        let abs_sp = Span::new(seg_start + rel_sp.start, seg_start + rel_sp.end);
        if crate::db::is_negative_or_excluded_card_reference(raw_text, abs_sp)
            || crate::db::is_restriction_self_reference(raw_text, abs_sp)
        {
            continue;
        }
        let is_known_card = index.is_some_and(|idx| idx.lookup_card_id_by_name(q_name).is_some());
        let detected_cat = crate::ner::detect_archetype_context_with_card_check(
            q_name,
            &seg[..rel_sp.start],
            &seg[rel_sp.end..],
            is_known_card,
        );
        let enclosing_np = nps.iter().find(|np| {
            np.items
                .iter()
                .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == rel_sp))
        });
        if let Some(np) = enclosing_np {
            if is_np_prohibited_or_effect_reference(np, tokens) {
                continue;
            }
            let cat_suf = detected_cat
                .as_deref()
                .unwrap_or_else(|| np.head_cat.canonical_singular());
            if cats_imply_fixed_deck_origin(&np.resolve_categories(), cat_suf) {
                continue;
            }
            let other_lbl = np.format_compound_or_disjunct_archetype_label(q_name, cat_suf, None);
            let explicit_origin = np.items.iter().find_map(|item| match item {
                NPItem::DeckOrigin(o) => Some(*o),
                _ => None,
            });
            let other_scope = np.effective_deck_scope(explicit_origin);
            out.push(QuotedArchScopeSummary {
                abs_span: abs_sp,
                arch_name: q_name,
                norm_label: normalize_label_for_scope_collision(&other_lbl),
                scope: other_scope,
            });
        } else if let Some(cat_suf) = detected_cat {
            if is_non_np_quote_prohibited_or_effect_reference(tokens, rel_sp)
                || cats_imply_fixed_deck_origin(&[], &cat_suf)
            {
                continue;
            }
            let other_lbl = format_archetype_label(q_name, &cat_suf);
            let (mut other_scope, fb_explicit, _, _) = infer_non_np_quote_zone_scope_with_prefix(
                tokens,
                rel_sp,
                is_pre_semicolon,
                sent_prefix,
            );
            if other_scope == DeckZoneScope::Any && !fb_explicit && in_bullet_line {
                other_scope = bullet_scope;
            }
            out.push(QuotedArchScopeSummary {
                abs_span: abs_sp,
                arch_name: q_name,
                norm_label: normalize_label_for_scope_collision(&other_lbl),
                scope: other_scope,
            });
        }
    }
}

fn resolve_archetype_span_inner(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    setcode: Option<u16>,
    category_suffix: &str,
    index: Option<&CardIndex>,
) -> SpanResolutionInner {
    let (clause_start, clause_end, is_pre_semicolon) =
        enclosing_quote_aware_clause_bounds(raw_text, span);
    let clause_slice = &raw_text[clause_start..clause_end];
    let sent_prefix = enclosing_quote_aware_sentence_prefix(raw_text, clause_start);
    let tokens = tokenize_psct(clause_slice);
    let in_bullet_line = is_offset_in_bullet_line(raw_text, span.start);
    let bullet_scope = if in_bullet_line {
        find_bullet_intro_scope_in_raw_text_with_tokens(raw_text, clause_start, &tokens)
    } else {
        DeckZoneScope::Any
    };
    let mut nps = scan_clause_nps_with_sentence_context(&tokens, sent_prefix, is_pre_semicolon);
    if bullet_scope != DeckZoneScope::Any {
        for np in &mut nps {
            if np.zone_scope == DeckZoneScope::Any && !np.has_explicit_zone {
                np.zone_scope = bullet_scope;
            }
        }
    }
    resolve_archetype_span_in_clause(
        clause_slice,
        clause_start,
        is_pre_semicolon,
        sent_prefix,
        in_bullet_line,
        bullet_scope,
        &tokens,
        &nps,
        span,
        arch_name,
        setcode,
        category_suffix,
        index,
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_archetype_span_in_clause(
    clause_slice: &str,
    clause_start: usize,
    is_pre_semicolon: bool,
    sent_prefix: &str,
    in_bullet_line: bool,
    bullet_scope: DeckZoneScope,
    tokens: &[SpannedToken<'_>],
    nps: &[ParsedRequirementNP<'_>],
    span: Span,
    arch_name: &str,
    setcode: Option<u16>,
    category_suffix: &str,
    index: Option<&CardIndex>,
) -> SpanResolutionInner {
    let rel_span = Span::new(
        span.start.saturating_sub(clause_start),
        span.end.saturating_sub(clause_start),
    );
    if let Some(found_np) = nps.iter().find(|np| {
        np.items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == rel_span))
    }) {
        if is_np_prohibited_or_effect_reference(found_np, tokens) {
            return SpanResolutionInner::ProhibitedOrEffectRef;
        }
        let mut np = found_np.clone();
        if np.only_pendulum_zone {
            if let Some(idx) = index {
                let p_probe = CardQuery::And(vec![
                    CardQuery::Archetype {
                        name: arch_name.to_string(),
                        setcode,
                    },
                    CardQuery::Category(CardCategoryFilter::PendulumMonster),
                ]);
                if !idx.has_any_match(&p_probe) {
                    np.only_pendulum_zone = false;
                }
            }
        }
        let base_label =
            np.format_compound_or_disjunct_archetype_label(arch_name, category_suffix, index);
        let raw_scope = np.zone_scope;
        let mut eff_scope = raw_scope;
        let has_explicit_origin = np.has_explicit_deck_origin();
        let resolved_np_cats = np.resolve_categories();
        let had_explicit_pendulum = resolved_np_cats.contains(&CardCategoryFilter::PendulumMonster)
            || category_filter_from_suffix(category_suffix)
                == Some(CardCategoryFilter::PendulumMonster);
        let implies_fixed_origin = cats_imply_fixed_deck_origin(&resolved_np_cats, category_suffix);
        let after_tokens =
            crate::lexer::slice_tokens_in_span(tokens, Span::new(rel_span.end, clause_slice.len()));
        let mut query =
            np.build_compound_archetype_query_opt(arch_name, setcode, category_suffix, index);
        let mut scope_excludes_cards = true;
        let mut has_post_except = false;
        if let Some(idx) = index {
            has_post_except = matches!(
                attach_except_clause_with_tokens(CardQuery::NamedCard(0), after_tokens, idx),
                CardQuery::Except(..)
            );
            if np.except_names.is_empty() && !matches!(query, CardQuery::Or(..)) && has_post_except
            {
                query = attach_except_clause_with_tokens(query, after_tokens, idx);
            }
            (query, eff_scope) = fallback_extra_deck_only_to_pendulum(query, eff_scope, Some(idx));
            if eff_scope == DeckZoneScope::ExtraDeckOnly
                && !had_explicit_pendulum
                && query_contains_pendulum_filter(&query)
            {
                eff_scope = DeckZoneScope::FaceUpExtraDeckOnly;
            }
            if raw_scope != DeckZoneScope::Any && !has_explicit_origin {
                np.post_origin = None;
                np.summon_subtype_mask = 0;
                np.is_cost_to_hand = false;
                np.zone_scope = DeckZoneScope::Any;
                let mut unscoped_q = np.build_compound_archetype_query_opt(
                    arch_name,
                    setcode,
                    category_suffix,
                    index,
                );
                if np.except_names.is_empty()
                    && !matches!(unscoped_q, CardQuery::Or(..))
                    && has_post_except
                {
                    unscoped_q = attach_except_clause_with_tokens(unscoped_q, after_tokens, idx);
                }
                if idx.has_any_match(&query) {
                    let diff_probe =
                        CardQuery::Except(Box::new(unscoped_q.clone()), Box::new(query.clone()));
                    if !idx.has_any_match(&diff_probe) {
                        scope_excludes_cards = false;
                        query = unscoped_q;
                    }
                }
            }
        }
        let quoted_count = np
            .items
            .iter()
            .filter(|item| matches!(item, NPItem::Quoted(..)))
            .count();
        let has_disjunct = quoted_count == 1
            && index.is_some_and(|idx| !np.build_disjunct_unquoted_queries(idx).is_empty());
        let is_constrained = (eff_scope != DeckZoneScope::Any && scope_excludes_cards)
            || has_explicit_origin
            || cats_narrow_category_suffix(&resolved_np_cats, category_suffix)
            || np.format_compound_archetype_label(arch_name, category_suffix)
                != format_archetype_label(arch_name, category_suffix)
            || !np.except_names.is_empty()
            || has_post_except
            || has_disjunct;
        if !is_constrained {
            return SpanResolutionInner::Unconstrained(Some((base_label, query)));
        }
        let disambig_scope = (eff_scope != DeckZoneScope::Any
            && scope_excludes_cards
            && !has_explicit_origin
            && !implies_fixed_origin)
            .then_some(eff_scope);
        return SpanResolutionInner::Constrained(ConstrainedArchetypeSpan {
            base_label,
            query,
            disambig_scope,
            raw_scope,
        });
    }

    if is_non_np_quote_prohibited_or_effect_reference(tokens, rel_span) {
        return SpanResolutionInner::ProhibitedOrEffectRef;
    }
    let implied_summon_monster = (category_suffix.is_empty()
        || category_suffix.eq_ignore_ascii_case("card")
        || category_suffix.eq_ignore_ascii_case("cards"))
        && index.is_none_or(|idx| idx.lookup_card_id_by_name(arch_name).is_none())
        && is_bare_quote_direct_object_of_active_summon(tokens, rel_span);
    let eff_cat_suffix = if implied_summon_monster {
        "monster"
    } else {
        category_suffix
    };
    let (mut fallback_scope, fb_explicit, fb_cost_to_hand, fb_sum_mask) =
        infer_non_np_quote_zone_scope_with_prefix(tokens, rel_span, is_pre_semicolon, sent_prefix);
    if fallback_scope == DeckZoneScope::Any && !fb_explicit && in_bullet_line {
        fallback_scope = bullet_scope;
    }
    if fallback_scope != DeckZoneScope::Any
        || fb_sum_mask != 0
        || (implied_summon_monster && !category_suffix.eq_ignore_ascii_case("monster"))
    {
        let caller_base_q = build_archetype_query(arch_name, setcode, category_suffix);
        let base_q = build_archetype_query(arch_name, setcode, eff_cat_suffix);
        let mut scoped_q = apply_zone_scope_and_dest_to_query(
            base_q.clone(),
            fallback_scope,
            fb_cost_to_hand,
            index,
        );
        scoped_q = apply_summon_subtype_mask_to_query(scoped_q, fb_sum_mask);
        let eff_fb_scope = if fallback_scope == DeckZoneScope::ExtraDeckOnly
            && !query_contains_pendulum_filter(&base_q)
            && query_contains_pendulum_filter(&scoped_q)
        {
            DeckZoneScope::FaceUpExtraDeckOnly
        } else {
            fallback_scope
        };
        if let Some(idx) = index {
            if idx.has_any_match(&scoped_q) {
                let diff_probe =
                    CardQuery::Except(Box::new(caller_base_q), Box::new(scoped_q.clone()));
                if !idx.has_any_match(&diff_probe) {
                    return SpanResolutionInner::Unconstrained(None);
                }
            }
        }
        let base_label = format_archetype_label(arch_name, eff_cat_suffix);
        let scope_narrows_monster = eff_fb_scope != DeckZoneScope::Any
            && index.is_none_or(|idx| {
                if !idx.has_any_match(&scoped_q) {
                    return true;
                }
                let m_diff = CardQuery::Except(Box::new(base_q), Box::new(scoped_q.clone()));
                idx.has_any_match(&m_diff)
            });
        let disambig_scope = (scope_narrows_monster
            && !cats_imply_fixed_deck_origin(&[], eff_cat_suffix))
        .then_some(eff_fb_scope);
        return SpanResolutionInner::Constrained(ConstrainedArchetypeSpan {
            base_label,
            query: scoped_q,
            disambig_scope,
            raw_scope: fallback_scope,
        });
    }
    SpanResolutionInner::Unconstrained(None)
}

/// Classifies a quoted archetype span in a single clause tokenization pass into
/// `ProhibitedOrEffectRef`, `Unconstrained`, or `Constrained(ConstrainedArchetypeSpan)`.
pub fn resolve_archetype_span_in_text(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    setcode: Option<u16>,
    category_suffix: &str,
    index: &CardIndex,
) -> ArchetypeSpanResolution {
    match resolve_archetype_span_inner(
        raw_text,
        span,
        arch_name,
        setcode,
        category_suffix,
        Some(index),
    ) {
        SpanResolutionInner::ProhibitedOrEffectRef => {
            ArchetypeSpanResolution::ProhibitedOrEffectRef
        }
        SpanResolutionInner::Unconstrained(_) => ArchetypeSpanResolution::Unconstrained,
        SpanResolutionInner::Constrained(cs) => ArchetypeSpanResolution::Constrained(cs),
    }
}

/// Resolves a constrained/disjunctive archetype span in a single clause tokenization pass,
/// returning `None` when the span is unconstrained or prohibited/excluded.
pub fn resolve_constrained_archetype_in_text(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    setcode: Option<u16>,
    category_suffix: &str,
    index: &CardIndex,
) -> Option<ConstrainedArchetypeSpan> {
    match resolve_archetype_span_in_text(raw_text, span, arch_name, setcode, category_suffix, index)
    {
        ArchetypeSpanResolution::Constrained(cs) => Some(cs),
        ArchetypeSpanResolution::ProhibitedOrEffectRef | ArchetypeSpanResolution::Unconstrained => {
            None
        }
    }
}

/// Resolves the enclosing `ParsedRequirementNP`'s compound/scoped `(label, CardQuery)` for a
/// quoted archetype at `span` in `raw_text`, including same-card scope disambiguation (`" (Main Deck)"` / `" (Extra Deck)"`).
pub fn resolve_archetype_scoped_in_text(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    setcode: Option<u16>,
    category_suffix: &str,
    index: Option<&CardIndex>,
) -> Option<(String, CardQuery)> {
    match resolve_archetype_span_inner(raw_text, span, arch_name, setcode, category_suffix, index) {
        SpanResolutionInner::ProhibitedOrEffectRef => None,
        SpanResolutionInner::Unconstrained(pair) => pair,
        SpanResolutionInner::Constrained(cs) => {
            Some(cs.into_label_and_query_with_index(raw_text, span, arch_name, index))
        }
    }
}

fn has_conflicting_archetype_scope_in_text(
    raw_text: &str,
    target_span: Span,
    arch_name: &str,
    norm_self_label: &str,
    self_scope: DeckZoneScope,
    raw_self_scope: DeckZoneScope,
    index: Option<&CardIndex>,
) -> bool {
    for_each_quote_aware_clause_segment(raw_text, |seg_start, seg_end, delim| {
        check_clause_for_conflicting_arch_scope(
            raw_text,
            seg_start,
            seg_end,
            delim == Some(';'),
            target_span,
            arch_name,
            norm_self_label,
            self_scope,
            raw_self_scope,
            index,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn check_clause_for_conflicting_arch_scope(
    raw_text: &str,
    seg_start: usize,
    seg_end: usize,
    is_pre_semicolon: bool,
    target_span: Span,
    arch_name: &str,
    norm_self_label: &str,
    self_scope: DeckZoneScope,
    raw_self_scope: DeckZoneScope,
    index: Option<&CardIndex>,
) -> bool {
    let seg = &raw_text[seg_start..seg_end];
    if !contains_ignore_ascii_case(seg, arch_name) {
        return false;
    }
    let tokens = tokenize_psct(seg);
    let in_bullet_line = is_offset_in_bullet_line(raw_text, seg_start);
    let bullet_scope = if in_bullet_line {
        find_bullet_intro_scope_in_raw_text_with_tokens(raw_text, seg_start, &tokens)
    } else {
        DeckZoneScope::Any
    };
    let sent_prefix = enclosing_quote_aware_sentence_prefix(raw_text, seg_start);
    let mut nps = scan_clause_nps_with_sentence_context(&tokens, sent_prefix, is_pre_semicolon);
    if bullet_scope != DeckZoneScope::Any {
        for np in &mut nps {
            if np.zone_scope == DeckZoneScope::Any && !np.has_explicit_zone {
                np.zone_scope = bullet_scope;
            }
        }
    }
    for qt in &tokens {
        if qt.tok != Token::Quoted {
            continue;
        }
        let q_name = qt.unquoted_inner().trim();
        let rel_sp = qt.span;
        let abs_sp = Span::new(seg_start + rel_sp.start, seg_start + rel_sp.end);
        if abs_sp == target_span || !q_name.eq_ignore_ascii_case(arch_name) {
            continue;
        }
        if crate::db::is_negative_or_excluded_card_reference(raw_text, abs_sp)
            || crate::db::is_restriction_self_reference(raw_text, abs_sp)
        {
            continue;
        }
        let is_known_card = index.is_some_and(|idx| idx.lookup_card_id_by_name(q_name).is_some());
        let detected_cat = crate::ner::detect_archetype_context_with_card_check(
            q_name,
            &seg[..rel_sp.start],
            &seg[rel_sp.end..],
            is_known_card,
        );
        let enclosing_np = nps.iter().find(|np| {
            np.items
                .iter()
                .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == rel_sp))
        });
        if let Some(np) = enclosing_np {
            if is_np_prohibited_or_effect_reference(np, &tokens) {
                continue;
            }
            let cat_suf = detected_cat
                .as_deref()
                .unwrap_or_else(|| np.head_cat.canonical_singular());
            if cats_imply_fixed_deck_origin(&np.resolve_categories(), cat_suf) {
                continue;
            }
            let other_lbl =
                np.format_compound_or_disjunct_archetype_label(arch_name, cat_suf, None);
            let explicit_origin = np.items.iter().find_map(|item| match item {
                NPItem::DeckOrigin(o) => Some(*o),
                _ => None,
            });
            let other_scope = np.effective_deck_scope(explicit_origin);
            if normalize_label_for_scope_collision(&other_lbl) == norm_self_label
                && other_scope != self_scope
                && other_scope != raw_self_scope
            {
                return true;
            }
        } else if let Some(cat_suf) = detected_cat {
            if is_non_np_quote_prohibited_or_effect_reference(&tokens, rel_sp)
                || cats_imply_fixed_deck_origin(&[], &cat_suf)
            {
                continue;
            }
            let other_lbl = format_archetype_label(arch_name, &cat_suf);
            let (mut other_scope, fb_explicit, ..) = infer_non_np_quote_zone_scope_with_prefix(
                &tokens,
                rel_sp,
                is_pre_semicolon,
                sent_prefix,
            );
            if other_scope == DeckZoneScope::Any && !fb_explicit && in_bullet_line {
                other_scope = bullet_scope;
            }
            if normalize_label_for_scope_collision(&other_lbl) == norm_self_label
                && other_scope != self_scope
                && other_scope != raw_self_scope
            {
                return true;
            }
        }
    }
    false
}

/// Resolves the enclosing `ParsedRequirementNP`'s compound archetype label when the quoted
/// archetype at `span` in `raw_text` has compound modifiers (e.g., `Level 4 or lower "Appliancer" monster`
/// or `Level 4 "Springans" monsters`) or same-card deck-scope collisions.
pub fn resolve_archetype_compound_label_in_text(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    category_suffix: &str,
) -> Option<String> {
    let (label, _) =
        resolve_archetype_scoped_in_text(raw_text, span, arch_name, None, category_suffix, None)?;
    if label != format_archetype_label(arch_name, category_suffix) {
        Some(label)
    } else {
        None
    }
}

/// Returns `true` when the quoted archetype at `span` in `raw_text` is enclosed inside a
/// `ParsedRequirementNP` that adds conjunctive `Level/Rank/Link`, `Attribute`, `Race`, `PostStat`,
/// `Except`, `DeckZoneScope`, or disjunctive `or` constraints to `arch_name`.
pub fn is_archetype_span_constrained_or_disjunctive(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    category_suffix: &str,
    index: &CardIndex,
) -> bool {
    let setcode = index.lookup_archetype_setcode(arch_name);
    resolve_constrained_archetype_in_text(
        raw_text,
        span,
        arch_name,
        setcode,
        category_suffix,
        index,
    )
    .is_some()
}

fn has_np_head_after_deck_origin(tokens: &[SpannedToken<'_>], start: usize) -> bool {
    let mut k = start;
    while k < tokens.len() {
        let t = &tokens[k];
        if t.in_paren {
            return false;
        }
        if matches!(
            t.tok,
            Token::HeadCategory(HeadCategory::Tuner | HeadCategory::NonTuner)
        ) {
            if tokens
                .get(k + 1)
                .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::HeadCategory(_)))
            {
                k += 1;
                continue;
            }
            return true;
        }
        if matches!(t.tok, Token::HeadCategory(_)) {
            return true;
        }
        if is_modifier_token(t.tok)
            || is_non_quoted_at(tokens, k)
            || is_non_structural_adj(t)
            || classify_deck_origin_token(t).is_some()
            || matches!(
                t.tok,
                Token::Number(_)
                    | Token::CmpOp(_)
                    | Token::Comma
                    | Token::Or
                    | Token::And
                    | Token::AndOr
                    | Token::Slash
                    | Token::Through
            )
        {
            k += 1;
            continue;
        }
        return false;
    }
    false
}

fn is_excluded_start_in_tokens(tokens: &[SpannedToken<'_>], pos: usize) -> bool {
    if matches!(
        tokens[pos].tok,
        Token::Comma | Token::Slash | Token::Or | Token::And | Token::AndOr | Token::Through
    ) {
        return true;
    }
    if tokens[pos].tok == Token::SubType(SubTypeToken::Field) {
        if tokens[pos].slice == "field" {
            return true;
        }
        if pos > 0
            && tokens[pos - 1].is_any_word(&[
                "the",
                "your",
                "their",
                "either",
                "opponent's",
                "on",
                "from",
            ])
        {
            return true;
        }
    }
    if matches!(
        classify_deck_origin_token(&tokens[pos]),
        Some(DeckOriginMod::Extra | DeckOriginMod::Main)
    ) && pos > 0
    {
        let mut p = pos;
        while p > 0
            && tokens[p - 1].is_any_word(&[
                "your",
                "their",
                "the",
                "either",
                "player's",
                "opponent's",
                "both",
                "players'",
                "owner's",
                "face-up",
                "face-down",
            ])
        {
            p -= 1;
        }
        if p > 0 {
            if tokens[p - 1].is_any_word(&["from", "in", "into", "to"]) {
                return true;
            }
            if tokens[p - 1].slice.eq_ignore_ascii_case("of")
                && ((p >= 2 && tokens[p - 2].is_any_word(&["top", "bottom"]))
                    || !has_np_head_after_deck_origin(tokens, pos + 1))
            {
                return true;
            }
        }
    }
    if pos == 0 {
        return false;
    }
    if matches!(tokens[pos - 1].tok, Token::MentionsMarker | Token::Except)
        || (tokens[pos].tok == Token::Quoted
            && tokens[pos - 1].in_paren == tokens[pos].in_paren
            && tokens[pos - 1].tok == Token::Word
            && tokens[pos - 1].slice.eq_ignore_ascii_case("non-"))
    {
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
    if matches!(
        tokens[pos].tok,
        Token::Quoted | Token::HeadCategory(_) | Token::SubType(_)
    ) {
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
                return tokens[pos].tok != Token::Quoted
                    || tokens.get(pos + 1).is_some_and(|next| {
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
                || tok.slice.eq_ignore_ascii_case("for")
                || matches!(
                    tok.tok,
                    Token::Quoted
                        | Token::SubType(_)
                        | Token::Comma
                        | Token::Or
                        | Token::And
                        | Token::AndOr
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

#[inline]
const fn duel_zone_bit(z: DuelZone) -> u8 {
    match z {
        DuelZone::Deck => ZONE_DECK,
        DuelZone::Hand => ZONE_HAND,
        DuelZone::ExtraDeck => ZONE_EXTRA,
        DuelZone::MonsterZone
        | DuelZone::SpellTrapZone
        | DuelZone::Field
        | DuelZone::GY
        | DuelZone::Banished
        | DuelZone::XyzMaterial => ZONE_OTHER,
    }
}

#[inline]
fn duel_zone_dest_bit(z: DuelZone, slice: &str) -> u8 {
    if z == DuelZone::Deck && starts_with_ignore_ascii_case(slice, "main") {
        ZONE_MAIN_DECK
    } else {
        duel_zone_bit(z)
    }
}

fn is_on_top_or_bottom_of_at<'a, F>(len: usize, tok_at: F, on_idx: usize) -> bool
where
    F: Fn(usize) -> &'a SpannedToken<'a>,
{
    if on_idx >= len {
        return false;
    }
    let t = tok_at(on_idx);
    if t.in_paren || !t.slice.eq_ignore_ascii_case("on") {
        return false;
    }
    let mut cur = on_idx + 1;
    if cur < len && !tok_at(cur).in_paren && tok_at(cur).slice.eq_ignore_ascii_case("the") {
        cur += 1;
    }
    if cur >= len || tok_at(cur).in_paren || !tok_at(cur).is_any_word(&["top", "bottom"]) {
        return false;
    }
    cur += 1;
    if cur < len
        && !tok_at(cur).in_paren
        && matches!(tok_at(cur).tok, Token::Or | Token::And | Token::AndOr)
    {
        let mut c2 = cur + 1;
        if c2 < len && !tok_at(c2).in_paren && tok_at(c2).slice.eq_ignore_ascii_case("the") {
            c2 += 1;
        }
        if c2 < len && !tok_at(c2).in_paren && tok_at(c2).is_any_word(&["top", "bottom"]) {
            cur = c2 + 1;
        }
    }
    cur < len && !tok_at(cur).in_paren && tok_at(cur).slice.eq_ignore_ascii_case("of")
}

#[inline]
fn is_on_top_or_bottom_of(tokens: &[SpannedToken<'_>], on_idx: usize) -> bool {
    is_on_top_or_bottom_of_at(tokens.len(), |i| &tokens[i], on_idx)
}

fn has_upcoming_zone_target(tokens: &[SpannedToken<'_>], start: usize) -> bool {
    let mut k = start;
    while k < tokens.len() && k < start + 7 {
        let tk = &tokens[k];
        if tk.in_paren {
            k += 1;
            continue;
        }
        if is_clause_subject_transition(tokens, k) {
            return false;
        }
        if matches!(tk.tok, Token::Zone(_))
            || (tk.tok == Token::SubType(SubTypeToken::Field)
                && tk.slice.eq_ignore_ascii_case("field"))
        {
            return true;
        }
        if is_zone_filler_word(tk)
            || tk.is_any_word(&[
                "each",
                "face-up",
                "face-down",
                "your",
                "their",
                "opponent",
                "side",
            ])
        {
            k += 1;
            continue;
        }
        break;
    }
    false
}

fn match_that_began_duel_origin(
    tokens: &[SpannedToken<'_>],
    that_idx: usize,
) -> Option<(DeckOriginMod, usize)> {
    let t = tokens.get(that_idx)?;
    if t.in_paren || t.tok != Token::That {
        return None;
    }
    let began = tokens.get(that_idx + 1)?;
    if began.in_paren || !began.is_any_word(&["began", "started"]) {
        return None;
    }
    let mut cur = that_idx + 2;
    if tokens
        .get(cur)
        .is_some_and(|tk| !tk.in_paren && tk.slice.eq_ignore_ascii_case("the"))
        && tokens
            .get(cur + 1)
            .is_some_and(|tk| !tk.in_paren && tk.slice.eq_ignore_ascii_case("duel"))
    {
        cur += 2;
    }
    if !tokens
        .get(cur)
        .is_some_and(|tk| !tk.in_paren && tk.slice.eq_ignore_ascii_case("in"))
    {
        return None;
    }
    cur += 1;
    while let Some(tk) = tokens.get(cur) {
        if tk.in_paren {
            break;
        }
        if let Some(origin) = classify_deck_origin_token(tk) {
            return Some((origin, cur + 1));
        }
        if is_zone_filler_word(tk) || tk.slice.eq_ignore_ascii_case("its") {
            cur += 1;
            continue;
        }
        break;
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZonePrepMode {
    None,
    Source,
    Dest,
}

fn is_zone_filler_word(t: &SpannedToken<'_>) -> bool {
    t.is_any_word(&[
        "a",
        "an",
        "your",
        "their",
        "the",
        "either",
        "player's",
        "opponent's",
        "both",
        "players'",
        "owner's",
        "top",
        "bottom",
        "of",
        "currently",
        "directly",
    ])
}

fn is_clause_subject_transition(tokens: &[SpannedToken<'_>], k: usize) -> bool {
    let Some(t) = tokens.get(k) else {
        return false;
    };
    if t.in_paren {
        return false;
    }
    let next_idx = if t.slice.eq_ignore_ascii_case("you") {
        Some(k + 1)
    } else if (t.is_any_word(&["your", "the"])
        && tokens
            .get(k + 1)
            .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("opponent")))
        || (t.is_any_word(&["each", "either", "both", "neither"])
            && tokens
                .get(k + 1)
                .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["player", "players"])))
    {
        Some(k + 2)
    } else {
        None
    };
    next_idx.and_then(|ni| tokens.get(ni)).is_some_and(|vt| {
        !vt.in_paren
            && (matches!(vt.tok, Token::ActionVerb(_) | Token::YouCanOnly)
                || vt.is_any_word(&[
                    "can", "cannot", "can't", "must", "may", "will", "would", "also", "choose",
                    "select", "take", "pick", "apply", "activate", "make", "gain",
                ]))
    })
}

fn is_in_conditional_antecedent(tokens: &[SpannedToken<'_>], pos: usize) -> bool {
    let clamped = pos.min(tokens.len());
    for k in (0..clamped).rev() {
        let t = &tokens[k];
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            return false;
        }
        if t.tok == Token::Comma
            && tokens.get(k + 1).is_some_and(|nt| {
                !nt.in_paren
                    && (matches!(nt.tok, Token::ActionVerb(_) | Token::YouCanOnly)
                        || is_clause_subject_transition(tokens, k + 1))
            })
        {
            return false;
        }
        if t.is_any_word(&["if", "when", "while", "unless"]) {
            return true;
        }
    }
    false
}

fn has_upcoming_zone_phrase(tokens: &[SpannedToken<'_>], start: usize) -> bool {
    let mut k = start;
    while k < tokens.len() && k < start + 8 {
        let tk = &tokens[k];
        if tk.in_paren {
            k += 1;
            continue;
        }
        if is_clause_subject_transition(tokens, k) {
            return false;
        }
        if matches!(tk.tok, Token::Zone(_))
            || (tk.tok == Token::SubType(SubTypeToken::Field)
                && tk.slice.eq_ignore_ascii_case("field"))
            || tk.is_any_word(&[
                "from",
                "in",
                "on",
                "to",
                "into",
                "control",
                "controls",
                "controlled",
            ])
        {
            return true;
        }
        if matches!(tk.tok, Token::Comma | Token::Number(_) | Token::UpToKw)
            || is_zone_filler_word(tk)
            || tk.is_any_word(&[
                "each",
                "face-up",
                "face-down",
                "is",
                "are",
                "was",
                "were",
                "your",
                "their",
                "opponent",
                "side",
                "they",
                "you",
                "different",
                "name",
                "names",
            ])
        {
            k += 1;
            continue;
        }
        break;
    }
    false
}

fn try_skip_conjoined_named_card(tokens: &[SpannedToken<'_>], conn_idx: usize) -> Option<usize> {
    let mut cur = conn_idx;
    while cur < tokens.len() {
        let prev = cur;
        if tokens[cur].tok == Token::Comma {
            cur += 1;
        }
        if cur < tokens.len() && matches!(tokens[cur].tok, Token::Or | Token::And | Token::AndOr) {
            cur += 1;
        }
        if cur == prev {
            break;
        }
        while cur < tokens.len()
            && (matches!(tokens[cur].tok, Token::Number(1))
                || tokens[cur].is_any_word(&["a", "an", "the"]))
        {
            cur += 1;
        }
        if cur < tokens.len() && tokens[cur].tok == Token::Quoted {
            let after_q = cur + 1;
            let followed_by_np_tail = tokens.get(after_q).is_some_and(|nt| {
                !nt.in_paren
                    && (matches!(nt.tok, Token::HeadCategory(_))
                        || is_modifier_token(nt.tok)
                        || classify_deck_origin_token(nt).is_some())
            });
            if followed_by_np_tail {
                return None;
            }
            cur += 1;
        } else {
            return None;
        }
    }
    (cur > conn_idx).then_some(cur)
}

fn try_skip_summonability_that_clause(tokens: &[SpannedToken<'_>], start: usize) -> Option<usize> {
    let mut cur = start;
    if cur < tokens.len() && !tokens[cur].in_paren && tokens[cur].tok == Token::Comma {
        cur += 1;
    }
    if cur >= tokens.len() || tokens[cur].in_paren || tokens[cur].tok != Token::That {
        return None;
    }
    cur += 1;
    if cur >= tokens.len()
        || tokens[cur].in_paren
        || !tokens[cur].is_any_word(&["cannot", "can't", "can"])
    {
        return None;
    }
    cur += 1;
    if cur >= tokens.len() || tokens[cur].in_paren || !tokens[cur].slice.eq_ignore_ascii_case("be")
    {
        return None;
    }
    cur += 1;
    if cur + 1 < tokens.len()
        && !tokens[cur].in_paren
        && (matches!(
            tokens[cur].tok,
            Token::SubType(SubTypeToken::Normal) | Token::HeadCategory(HeadCategory::Tribute)
        ) || tokens[cur].is_any_word(&["normal", "special", "ritual", "flip"]))
        && matches!(tokens[cur + 1].tok, Token::Or | Token::Slash)
    {
        cur += 2;
    }
    if cur >= tokens.len() || tokens[cur].in_paren {
        return None;
    }
    if matches!(
        tokens[cur].tok,
        Token::ActionVerb(
            ActionVerbToken::NormalSummon
                | ActionVerbToken::SpecialSummon
                | ActionVerbToken::ExtraSummon
        )
    ) {
        cur += 1;
        if cur < tokens.len()
            && !tokens[cur].in_paren
            && tokens[cur].slice.eq_ignore_ascii_case("ed")
        {
            cur += 1;
        }
    } else if cur + 1 < tokens.len()
        && !tokens[cur + 1].in_paren
        && (matches!(
            tokens[cur].tok,
            Token::HeadCategory(HeadCategory::Tribute) | Token::SubType(_)
        ) || tokens[cur].is_any_word(&["special", "normal", "flip", "ritual"]))
        && tokens[cur + 1].is_any_word(&["summoned", "summoned/set", "summon"])
    {
        cur += 2;
    } else {
        return None;
    }
    if cur + 1 < tokens.len()
        && !tokens[cur].in_paren
        && !tokens[cur + 1].in_paren
        && matches!(tokens[cur].tok, Token::Slash | Token::Or)
        && (tokens[cur + 1].tok == Token::ActionVerb(ActionVerbToken::Set)
            || tokens[cur + 1].is_any_word(&["set", "setting"]))
    {
        cur += 2;
    }
    Some(cur)
}

fn is_nominal_action_verb_at(tokens: &[SpannedToken<'_>], k: usize) -> bool {
    if !matches!(tokens[k].tok, Token::ActionVerb(_)) || k == 0 {
        return false;
    }
    let prev = &tokens[k - 1];
    if prev.in_paren {
        return false;
    }
    prev.is_any_word(&[
        "the", "those", "this", "a", "an", "its", "your", "their", "whose",
    ]) || (prev.tok == Token::That
        && (k < 2 || !matches!(tokens[k - 2].tok, Token::HeadCategory(_) | Token::Quoted)))
        || (tokens[k].slice.eq_ignore_ascii_case("discarded")
            && (matches!(prev.tok, Token::Number(_) | Token::UpToKw)
                || prev.is_any_word(&["other", "any", "all", "each", "either", "both"])))
}

fn is_active_discard_verb_at(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let t = &tokens[idx];
    if t.tok != Token::ActionVerb(ActionVerbToken::Discard) {
        return false;
    }
    if !t.slice.eq_ignore_ascii_case("discarded") {
        return true;
    }
    if idx == 0 || is_nominal_action_verb_at(tokens, idx) {
        return false;
    }
    let prev = &tokens[idx - 1];
    !prev.in_paren
        && !matches!(
            prev.tok,
            Token::Number(_) | Token::UpToKw | Token::HeadCategory(_) | Token::Quoted
        )
        && !prev.is_any_word(&[
            "is", "are", "was", "were", "be", "been", "being", "other", "any", "all", "each",
            "both", "either",
        ])
}

fn try_skip_except_or_self_clause(tokens: &[SpannedToken<'_>], idx: usize) -> Option<usize> {
    let t = tokens.get(idx)?;
    let is_except_lead = t.tok == Token::Except
        || (t.tok == Token::Comma
            && tokens.get(idx + 1).is_some_and(|nt| {
                nt.tok == Token::Except || nt.slice.eq_ignore_ascii_case("other")
            }))
        || (t.slice.eq_ignore_ascii_case("other")
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| nt.slice.eq_ignore_ascii_case("than")));
    if !is_except_lead {
        return None;
    }
    let mut cur = idx;
    if tokens.get(cur).is_some_and(|tk| tk.tok == Token::Comma) {
        cur += 1;
    }
    let has_ex = if tokens.get(cur).is_some_and(|tk| tk.tok == Token::Except) {
        cur += 1;
        true
    } else if tokens
        .get(cur)
        .is_some_and(|tk| tk.slice.eq_ignore_ascii_case("other"))
        && tokens
            .get(cur + 1)
            .is_some_and(|tk| tk.slice.eq_ignore_ascii_case("than"))
    {
        cur += 2;
        true
    } else {
        false
    };
    if has_ex
        && tokens
            .get(cur)
            .is_some_and(|tk| tk.slice.eq_ignore_ascii_case("this"))
        && tokens.get(cur + 1).is_some_and(|tk| {
            matches!(
                tk.tok,
                Token::HeadCategory(HeadCategory::Card | HeadCategory::Monster)
            )
        })
    {
        return Some(cur + 2);
    }
    let mut ex_slice = &tokens[idx..];
    if parse_except_clause.parse_next(&mut ex_slice).is_ok() {
        let consumed = (tokens[idx..].len() - ex_slice.len()).max(1);
        return Some(idx + consumed);
    }
    None
}

fn is_comparison_ref_np_start(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    tokens.get(idx).is_some_and(|t| {
        !t.in_paren
            && (matches!(
                t.tok,
                Token::HeadCategory(_) | Token::Quoted | Token::Number(_) | Token::That
            ) || t.is_any_word(&[
                "the", "that", "those", "this", "these", "a", "an", "each", "either", "both",
                "your", "their", "its",
            ]))
    })
}

fn skip_relative_modifier_to_zone_prep(tokens: &[SpannedToken<'_>], start: usize) -> usize {
    let mut k = start;
    let mut saw_different = false;
    let mut in_comparison_ref = false;
    let mut saw_comp_ref_head = false;
    let mut saw_comp_post_participle = false;
    while k < tokens.len() {
        if tokens[k].in_paren {
            k += 1;
            continue;
        }
        if (matches!(tokens[k].tok, Token::ActionVerb(_)) && !is_nominal_action_verb_at(tokens, k))
            || tokens[k].tok == Token::YouCanOnly
            || is_clause_subject_transition(tokens, k)
            || tokens[k].is_any_word(&[
                "if", "when", "while", "unless", "until", "during", "after", "before", "instead",
                "where", "cannot", "can't",
            ])
        {
            return tokens.len();
        }
        if matches!(
            tokens[k].tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) || (!in_comparison_ref && matches!(tokens[k].tok, Token::Zone(_)))
            || tokens[k].is_any_word(&["to", "into"])
        {
            break;
        }
        if tokens[k].tok == Token::Comma {
            if tokens
                .get(k + 1)
                .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("but"))
                && tokens.get(k + 2).is_some_and(|t2| {
                    !t2.in_paren && t2.is_any_word(&["a", "an", "with", "different"])
                })
            {
                saw_different = true;
                in_comparison_ref = false;
                saw_comp_ref_head = false;
                saw_comp_post_participle = false;
                k += 2;
                continue;
            }
            if tokens
                .get(k + 1)
                .is_some_and(|nt| !nt.in_paren && nt.tok == Token::Except)
            {
                return k;
            }
            if tokens.get(k + 1).is_some_and(|nt| {
                !nt.in_paren
                    && (matches!(nt.tok, Token::With | Token::That)
                        || nt.is_any_word(&[
                            "whose",
                            "from",
                            "in",
                            "on",
                            "to",
                            "into",
                            "face-up",
                            "face-down",
                        ]))
            }) {
                return k + 1;
            }
            return tokens.len();
        }
        if tokens[k].is_any_word(&["from", "in", "on"])
            && tokens.get(k + 1).is_some_and(|nt| {
                matches!(nt.tok, Token::Zone(_))
                    || nt.is_any_word(&["your", "their", "either", "both"])
                    || (nt.slice.eq_ignore_ascii_case("the")
                        && tokens[k + 2..tokens.len().min(k + 4)].iter().any(|z2| {
                            matches!(z2.tok, Token::Zone(_))
                                || z2.slice.eq_ignore_ascii_case("field")
                        }))
            })
        {
            let attached_to_comp_ref = in_comparison_ref
                && (!tokens[k].slice.eq_ignore_ascii_case("from") || saw_comp_post_participle);
            if !attached_to_comp_ref {
                break;
            }
        }
        if tokens[k].is_any_word(&["different", "other"]) {
            saw_different = true;
        } else if (tokens[k].is_any_word(&["than", "as"])
            || (saw_different && tokens[k].slice.eq_ignore_ascii_case("from")))
            && is_comparison_ref_np_start(tokens, k + 1)
        {
            in_comparison_ref = true;
            saw_comp_ref_head = false;
            saw_comp_post_participle = false;
        } else if in_comparison_ref {
            if matches!(tokens[k].tok, Token::HeadCategory(_))
                || tokens[k].is_any_word(&["target", "targets", "one", "ones"])
            {
                saw_comp_ref_head = true;
            } else if saw_comp_ref_head
                && tokens[k].is_any_word(&["sent", "banished", "used", "destroyed", "tributed"])
            {
                saw_comp_post_participle = true;
            }
        }
        k += 1;
    }
    k
}

fn scan_paren_zone_split(
    inner: &[SpannedToken<'_>],
    pre_face_up: bool,
    pre_face_down: bool,
) -> ZoneScanBits {
    let mut out = ZoneScanBits::default();
    if inner.is_empty()
        || inner
            .iter()
            .any(|t| matches!(t.tok, Token::HeadCategory(_)))
        || !matches!(inner[0].tok, Token::Number(_) | Token::UpToKw | Token::Word)
    {
        return out;
    }
    let mut mode = ZonePrepMode::None;
    let mut saw_face_up = pre_face_up;
    let mut saw_face_down = pre_face_down;
    for (i, t) in inner.iter().enumerate() {
        if t.is_any_word(&["from", "in", "on"]) {
            if is_on_top_or_bottom_of(inner, i) {
                mode = ZonePrepMode::Dest;
            } else {
                mode = ZonePrepMode::Source;
            }
            saw_face_up = pre_face_up;
            saw_face_down = pre_face_down;
        } else if t.is_any_word(&["to", "into"]) {
            mode = ZonePrepMode::Dest;
        } else if t.slice.eq_ignore_ascii_case("face-up") {
            saw_face_up = true;
        } else if t.slice.eq_ignore_ascii_case("face-down") {
            saw_face_down = true;
        } else if t.is_any_word(&["control", "controls", "controlled"])
            || (t.tok == Token::SubType(SubTypeToken::Field)
                && t.slice.eq_ignore_ascii_case("field")
                && mode == ZonePrepMode::Source)
        {
            out.add_other_source();
        } else if let Token::Zone(z) = t.tok {
            if z == DuelZone::Banished
                && t.slice.eq_ignore_ascii_case("banished")
                && inner
                    .get(i + 1)
                    .is_some_and(|n| n.slice.eq_ignore_ascii_case("from"))
            {
                continue;
            }
            match mode {
                ZonePrepMode::Source => {
                    out.add_duel_zone_source(z, t.slice, saw_face_up, saw_face_down);
                }
                ZonePrepMode::Dest => {
                    out.dest_bits |= duel_zone_dest_bit(z, t.slice);
                }
                ZonePrepMode::None => {}
            }
        }
    }
    out
}

fn scan_post_np_zones(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> ZoneScanBits {
    let mut res = ZoneScanBits::default();
    let in_cond_antecedent = is_in_conditional_antecedent(tokens, np_start_idx);
    let pre_window = &tokens[np_start_idx.saturating_sub(2)..np_end_idx.min(tokens.len())];
    let pre_face_up = pre_window
        .iter()
        .any(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("face-up"));
    let pre_face_down = pre_window
        .iter()
        .any(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("face-down"));

    let mut mode = ZonePrepMode::None;
    let mut saw_from_source = false;
    let mut saw_coord_since_source = false;
    let mut prep_face_up = false;
    let mut prep_face_down = false;
    let mut pending_face_up = false;
    let mut pending_face_down = false;
    let mut that_is_face_up = false;
    let mut that_is_face_down = false;
    let mut idx = np_end_idx;

    while idx < tokens.len() {
        let t = &tokens[idx];

        if !t.in_paren && t.tok == Token::LParen {
            if let Some(rp_rel) = tokens[idx + 1..]
                .iter()
                .position(|pt| !pt.in_paren && pt.tok == Token::RParen)
            {
                let inner = &tokens[idx + 1..idx + 1 + rp_rel];
                let paren_bits = scan_paren_zone_split(inner, pre_face_up, pre_face_down);
                res = res.merge(paren_bits);
                idx += rp_rel + 2;
                continue;
            }
        }
        if t.in_paren {
            idx += 1;
            continue;
        }

        if res.source_bits == 0 {
            if let Some(after_sum) = try_skip_summonability_that_clause(tokens, idx) {
                idx = after_sum;
                continue;
            }
        }

        if matches!(
            t.tok,
            Token::Colon
                | Token::Semicolon
                | Token::Period
                | Token::Conjunction(_)
                | Token::YouCanOnly
                | Token::Using
                | Token::Including
                | Token::UpToKw
        ) {
            break;
        }
        if is_clause_subject_transition(tokens, idx)
            || is_negation_token(t)
            || t.is_any_word(&[
                "if", "when", "while", "unless", "until", "during", "after", "before", "instead",
                "where",
            ])
        {
            break;
        }
        if t.slice.eq_ignore_ascii_case("whose") {
            if res.source_bits != 0 {
                break;
            }
            idx = skip_relative_modifier_to_zone_prep(tokens, idx + 1);
            continue;
        }
        if t.slice.eq_ignore_ascii_case("but") {
            let is_diff_name = res.source_bits == 0
                && tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.is_any_word(&["a", "an", "with", "different"]));
            if !is_diff_name {
                break;
            }
        }
        if t.slice.eq_ignore_ascii_case("by") {
            let next_is_participle = tokens.get(idx + 1).is_some_and(|nt| {
                matches!(nt.tok, Token::ActionVerb(_))
                    || ends_with_ignore_ascii_case(nt.slice, "ing")
            });
            if next_is_participle {
                break;
            }
        }

        // Skip inline `, except "..."` or `, except this card` so a zone phrase either before or after `except` is preserved
        if t.tok == Token::Except
            || (t.tok == Token::Comma
                && tokens.get(idx + 1).is_some_and(|nt| {
                    nt.tok == Token::Except || nt.slice.eq_ignore_ascii_case("other")
                }))
            || (t.slice.eq_ignore_ascii_case("other")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.slice.eq_ignore_ascii_case("than")))
        {
            if let Some(mut after_ex) = try_skip_except_or_self_clause(tokens, idx) {
                if after_ex < tokens.len()
                    && tokens[after_ex].tok == Token::Comma
                    && tokens
                        .get(after_ex + 1)
                        .is_some_and(|nt| nt.is_any_word(&["from", "in", "on", "to", "into"]))
                {
                    after_ex += 1;
                }
                idx = after_ex;
                continue;
            }
            break;
        }

        // Handle `with ...`: stop at `with ...` once a source zone was already found;
        // when `res.source_bits == 0`, consume exact `parse_post_stat_clause` or skip relative
        // `with <comparison>` modifiers (`with a different Level than that monster`, `with less ATK than ...`,
        // `with the same Level as ...`) up to the NP's source/dest zone preposition.
        if t.tok == Token::With {
            let mut stat_slice = &tokens[idx..];
            if parse_post_stat_clause.parse_next(&mut stat_slice).is_ok() {
                let consumed = tokens[idx..].len() - stat_slice.len();
                idx += consumed.max(1);
                continue;
            }
            if res.source_bits != 0 {
                break;
            }
            idx = skip_relative_modifier_to_zone_prep(tokens, idx + 1);
            continue;
        }

        // Handle `that/which/who ...`: allow `that began the Duel in ...`, `that is/are [face-up/face-down] in ...`,
        // `that is/are/was/were [Normal/Tribute] Summoned`, skip `that mentions "..."`, break on negated or other `that ...`
        if t.tok == Token::That || t.is_any_word(&["which", "who"]) {
            if tokens.get(idx + 1).is_some_and(is_negation_token) {
                break;
            }
            if let Some((origin, after_began)) = match_that_began_duel_origin(tokens, idx) {
                res.post_origin = Some(origin);
                idx = after_began;
                continue;
            }
            if !saw_coord_since_source {
                if let Some(after_ed_ss) =
                    match_post_np_special_summoned_from_extra_deck(tokens, idx)
                {
                    res.post_origin = Some(DeckOriginMod::ExtraSummoned);
                    idx = after_ed_ss;
                    continue;
                }
            }
            if let Some(nt) = tokens.get(idx + 1) {
                if nt.is_any_word(&["is", "are", "was", "were"]) {
                    if tokens.get(idx + 2).is_some_and(is_negation_token) {
                        break;
                    }
                    if let Some(after_sum) =
                        match_passive_pure_normal_or_tribute_summon(tokens, idx + 1)
                    {
                        res.normal_or_tribute_summoned = true;
                        idx = after_sum;
                        continue;
                    }
                    if !saw_coord_since_source {
                        if let Some((mask, after_sum)) =
                            match_passive_pure_summon_subtype(tokens, idx + 1)
                        {
                            res.summon_subtype_mask |= mask;
                            idx = after_sum;
                            continue;
                        }
                    }
                    if let Some(ft) = tokens.get(idx + 2) {
                        if ft.slice.eq_ignore_ascii_case("face-up") {
                            that_is_face_up = true;
                        } else if ft.slice.eq_ignore_ascii_case("face-down") {
                            that_is_face_down = true;
                        }
                    }
                    idx += 2;
                    continue;
                }
                if tokens[idx + 1..tokens.len().min(idx + 5)]
                    .iter()
                    .any(|mt| mt.tok == Token::MentionsMarker)
                {
                    idx += 1;
                    while idx < tokens.len()
                        && !tokens[idx].is_any_word(&["from", "in", "on", "to", "into"])
                        && !matches!(
                            tokens[idx].tok,
                            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                        )
                    {
                        idx += 1;
                    }
                    continue;
                }
                if res.source_bits == 0 && nt.is_any_word(&["has", "have", "had"]) {
                    if tokens.get(idx + 2).is_some_and(is_negation_token) {
                        break;
                    }
                    idx = skip_relative_modifier_to_zone_prep(tokens, idx + 2);
                    continue;
                }
            }
            break;
        }

        if t.is_any_word(&["is", "are", "was", "were"]) {
            if tokens.get(idx + 1).is_some_and(is_negation_token) {
                break;
            }
            if let Some(after_sum) = match_passive_pure_normal_or_tribute_summon(tokens, idx) {
                res.normal_or_tribute_summoned = true;
                idx = after_sum;
                continue;
            }
            if !saw_coord_since_source && is_np_in_clause_subject_position(tokens, np_start_idx) {
                if let Some(after_ed_ss) =
                    match_post_np_special_summoned_from_extra_deck(tokens, idx)
                {
                    res.post_origin = Some(DeckOriginMod::ExtraSummoned);
                    idx = after_ed_ss;
                    continue;
                }
                if let Some((mask, after_sum)) = match_passive_pure_summon_subtype(tokens, idx) {
                    res.summon_subtype_mask |= mask;
                    idx = after_sum;
                    continue;
                }
            }
        }

        // Action verbs: allow passive `is/are/be <Verb> from ...` and post-nominal past-participle
        // `<Verb-ed> [face-up/face-down]? from <Zone>` (e.g. `Special Summoned from the Extra Deck`)
        if matches!(t.tok, Token::ActionVerb(_)) {
            let preceded_by_negation = (idx > np_end_idx && is_negation_token(&tokens[idx - 1]))
                || (idx > np_end_idx + 1
                    && tokens[idx - 1].is_any_word(&["be", "been", "being", "also"])
                    && is_negation_token(&tokens[idx - 2]));
            if preceded_by_negation {
                break;
            }
            let is_dest_infinitive = idx > np_end_idx
                && tokens[idx - 1].slice.eq_ignore_ascii_case("to")
                && res.source_bits != 0;
            if !saw_coord_since_source
                && !is_dest_infinitive
                && (idx == np_end_idx || (res.source_bits & !ZONE_OTHER) == 0)
            {
                if let Some(after_ed_ss) =
                    match_post_np_special_summoned_from_extra_deck(tokens, idx)
                {
                    res.post_origin = Some(DeckOriginMod::ExtraSummoned);
                    idx = after_ed_ss;
                    continue;
                }
                let bare_mask = pure_summon_subtype_participle_mask_at(tokens, idx);
                if bare_mask != 0 {
                    res.summon_subtype_mask |= bare_mask;
                    idx += 1;
                    continue;
                }
            }
            let preceded_by_be = idx > np_end_idx
                && tokens[idx - 1]
                    .is_any_word(&["is", "are", "was", "were", "be", "been", "being"]);
            if preceded_by_be && !is_dest_infinitive {
                idx += 1;
                continue;
            }
            let is_participle = ends_with_ignore_ascii_case(t.slice, "ed")
                || contains_ignore_ascii_case(t.slice, "summoned");
            if is_participle && !is_dest_infinitive {
                let mut f_idx = idx + 1;
                if tokens
                    .get(f_idx)
                    .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["face-up", "face-down"]))
                {
                    f_idx += 1;
                }
                if tokens
                    .get(f_idx)
                    .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("from"))
                    && has_upcoming_zone_target(tokens, f_idx + 1)
                {
                    idx += 1;
                    continue;
                }
            }
            break;
        }

        // Stop if we hit a new NP head or modifier (unless `"field"` as zone)
        if matches!(t.tok, Token::HeadCategory(_)) {
            break;
        }
        if (is_modifier_token(t.tok) || is_non_quoted_at(tokens, idx))
            && !(t.tok == Token::SubType(SubTypeToken::Field)
                && t.slice.eq_ignore_ascii_case("field"))
        {
            break;
        }

        // Handle commas and conjunctions (`or`, `and`, `and/or`, `/`)
        if t.tok == Token::Slash {
            saw_coord_since_source = true;
            idx += 1;
            continue;
        }
        if matches!(t.tok, Token::Comma | Token::Or | Token::And | Token::AndOr) {
            if matches!(t.tok, Token::Or | Token::And | Token::AndOr)
                || tokens
                    .get(idx + 1)
                    .is_some_and(|nt| matches!(nt.tok, Token::Or | Token::And | Token::AndOr))
            {
                saw_coord_since_source = true;
            }
            if t.tok == Token::Comma
                && res.source_bits == 0
                && tokens.get(idx + 1).is_some_and(|nt| {
                    nt.tok == Token::With || nt.slice.eq_ignore_ascii_case("whose")
                })
            {
                idx += 1;
                continue;
            }
            if res.source_bits == 0 {
                if let Some(after_named) = try_skip_conjoined_named_card(tokens, idx) {
                    idx = after_named;
                    continue;
                }
            }
            let mut next_idx = idx + 1;
            while next_idx < tokens.len()
                && matches!(tokens[next_idx].tok, Token::Or | Token::And | Token::AndOr)
            {
                next_idx += 1;
            }
            if in_cond_antecedent && t.tok == Token::Comma {
                if (mode == ZonePrepMode::Source && has_upcoming_zone_target(tokens, next_idx))
                    || tokens.get(next_idx).is_some_and(|nt| {
                        !nt.in_paren
                            && nt.is_any_word(&[
                                "from",
                                "in",
                                "on",
                                "to",
                                "into",
                                "face-up",
                                "face-down",
                            ])
                    })
                {
                    idx = next_idx;
                    continue;
                }
                break;
            }
            if has_upcoming_zone_phrase(tokens, next_idx) {
                idx = next_idx;
                continue;
            }
            break;
        }

        if t.is_any_word(&["from", "in", "on"]) {
            // Ignore battle-position `in [face-up/face-down] Attack/Defense Position` and `in its text`
            let is_position_or_text = tokens[idx + 1..tokens.len().min(idx + 4)].iter().any(|nt| {
                nt.is_any_word(&["attack", "defense", "position", "its"])
                    || nt.tok == Token::InItsText
            });
            if is_position_or_text {
                mode = ZonePrepMode::None;
            } else if is_on_top_or_bottom_of(tokens, idx)
                || (!t.slice.eq_ignore_ascii_case("from")
                    && saw_from_source
                    && !saw_coord_since_source)
            {
                // Placement destination (`on [the] top/bottom of ...` or after an explicit `from <Zone>` source)
                mode = ZonePrepMode::Dest;
                prep_face_up = false;
                prep_face_down = false;
            } else {
                mode = ZonePrepMode::Source;
                if t.slice.eq_ignore_ascii_case("from") {
                    saw_from_source = true;
                    saw_coord_since_source = false;
                }
                prep_face_up = pending_face_up;
                prep_face_down = pending_face_down;
            }
            pending_face_up = false;
            pending_face_down = false;
            idx += 1;
            continue;
        }
        if t.is_any_word(&["to", "into"]) {
            mode = ZonePrepMode::Dest;
            prep_face_up = false;
            prep_face_down = false;
            pending_face_up = false;
            pending_face_down = false;
            idx += 1;
            continue;
        }

        if t.slice.eq_ignore_ascii_case("face-up") {
            if mode == ZonePrepMode::Source {
                prep_face_up = true;
            } else if mode == ZonePrepMode::None
                && tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.is_any_word(&["in", "from"]) || nt.tok == Token::Or)
            {
                pending_face_up = true;
            }
            idx += 1;
            continue;
        }
        if t.slice.eq_ignore_ascii_case("face-down") {
            if mode == ZonePrepMode::Source {
                prep_face_down = true;
            } else if mode == ZonePrepMode::None
                && tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.is_any_word(&["in", "from"]) || nt.tok == Token::Or)
            {
                pending_face_down = true;
            }
            idx += 1;
            continue;
        }

        if t.is_any_word(&["control", "controls", "controlled"]) && mode != ZonePrepMode::Dest {
            res.add_other_source();
            idx += 1;
            continue;
        }

        if t.tok == Token::SubType(SubTypeToken::Field) && t.slice.eq_ignore_ascii_case("field") {
            match mode {
                ZonePrepMode::Source => res.add_other_source(),
                ZonePrepMode::Dest => res.dest_bits |= ZONE_OTHER,
                ZonePrepMode::None => {}
            }
            idx += 1;
            continue;
        }

        if let Token::Zone(z) = t.tok {
            if z == DuelZone::Banished
                && t.slice.eq_ignore_ascii_case("banished")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.slice.eq_ignore_ascii_case("from"))
            {
                idx += 1;
                continue;
            }
            match mode {
                ZonePrepMode::Source => {
                    saw_coord_since_source = false;
                    res.add_duel_zone_source(
                        z,
                        t.slice,
                        pre_face_up || prep_face_up || that_is_face_up,
                        pre_face_down || prep_face_down || that_is_face_down,
                    );
                }
                ZonePrepMode::Dest => {
                    res.dest_bits |= duel_zone_dest_bit(z, t.slice);
                }
                ZonePrepMode::None => {
                    if z == DuelZone::Banished
                        && idx > np_end_idx
                        && tokens[idx - 1].is_any_word(&["is", "are", "was", "were"])
                    {
                        res.add_other_source();
                    }
                }
            }
            idx += 1;
            continue;
        }

        idx += 1;
    }

    if res.source_bits != 0 {
        res = res.merge(scan_elided_instead_zone_bits(tokens, np_start_idx, idx));
    }

    res
}

fn scan_elided_instead_zone_bits(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    resume_idx: usize,
) -> ZoneScanBits {
    let mut out = ZoneScanBits::default();
    if resume_idx >= tokens.len() {
        return out;
    }
    let clause_end = tokens[resume_idx..]
        .iter()
        .position(|t| {
            !t.in_paren
                && matches!(
                    t.tok,
                    Token::Colon
                        | Token::Semicolon
                        | Token::Period
                        | Token::Conjunction(_)
                        | Token::YouCanOnly
                )
        })
        .map(|rel| resume_idx + rel)
        .unwrap_or(tokens.len());
    let tail = &tokens[resume_idx..clause_end];
    if !tail
        .iter()
        .any(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("instead"))
    {
        return out;
    }
    let Some(or_rel) = tail.iter().position(|t| !t.in_paren && t.tok == Token::Or) else {
        return out;
    };
    if tail[..or_rel]
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_) | Token::Quoted))
    {
        return out;
    }
    let after_or = &tail[or_rel + 1..];
    let Some(instead_rel) = after_or
        .iter()
        .position(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("instead"))
    else {
        return out;
    };
    let branch = &after_or[..instead_rel];
    let gov_verb = find_governing_verb_before_np(tokens, np_start_idx).map(|(_, v)| v);
    let Some((v_pos, prep_pos)) = branch.iter().enumerate().find_map(|(vi, vt)| {
        if vt.in_paren {
            return None;
        }
        let Token::ActionVerb(v) = vt.tok else {
            return None;
        };
        if gov_verb.is_some_and(|gv| gv != v) {
            return None;
        }
        let pi_rel = branch[vi + 1..]
            .iter()
            .position(|pt| !pt.in_paren && pt.is_any_word(&["from", "in", "on"]))?;
        let pi = vi + 1 + pi_rel;
        let only_pronoun_between = branch[vi + 1..pi]
            .iter()
            .all(|bt| bt.in_paren || bt.is_any_word(&["it", "them", "also"]));
        only_pronoun_between.then_some((vi, pi))
    }) else {
        return out;
    };
    let _ = v_pos;
    let mut mode = ZonePrepMode::None;
    let mut face_up = false;
    let mut face_down = false;
    let branch_slice = &branch[prep_pos..];
    for (bi, t) in branch_slice.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["from", "in", "on"]) {
            mode = if is_on_top_or_bottom_of(branch_slice, bi) {
                ZonePrepMode::Dest
            } else {
                ZonePrepMode::Source
            };
            face_up = false;
            face_down = false;
        } else if t.is_any_word(&["to", "into"]) {
            mode = ZonePrepMode::Dest;
        } else if t.slice.eq_ignore_ascii_case("face-up") {
            face_up = true;
        } else if t.slice.eq_ignore_ascii_case("face-down") {
            face_down = true;
        } else if (t.is_any_word(&["control", "controls", "controlled"])
            && mode != ZonePrepMode::Dest)
            || (t.tok == Token::SubType(SubTypeToken::Field)
                && t.slice.eq_ignore_ascii_case("field")
                && mode == ZonePrepMode::Source)
        {
            out.add_other_source();
        } else if let Token::Zone(z) = t.tok {
            if mode == ZonePrepMode::Source {
                out.add_duel_zone_source(z, t.slice, face_up, face_down);
            } else if mode == ZonePrepMode::Dest {
                out.dest_bits |= duel_zone_dest_bit(z, t.slice);
            }
        }
    }
    out
}

fn find_governing_verb_before_np(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
) -> Option<(usize, ActionVerbToken)> {
    let mut nearest_verb: Option<(usize, ActionVerbToken)> = None;
    for k in (0..np_start_idx).rev() {
        let t = &tokens[k];
        if !t.in_paren
            && matches!(
                t.tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::LParen
                    | Token::RParen
            )
        {
            break;
        }
        if !t.in_paren && t.is_any_word(&["if", "when", "while", "unless"]) {
            break;
        }
        if let Token::ActionVerb(v) = t.tok {
            if v == ActionVerbToken::Discard && !is_active_discard_verb_at(tokens, k) {
                continue;
            }
            if nearest_verb.is_none() {
                nearest_verb = Some((k, v));
            }
        } else if nearest_verb.is_none() {
            if t.is_any_word(&["select", "choose", "take", "pick"])
                || (t.slice.eq_ignore_ascii_case("added") && is_active_past_verb_at(tokens, k))
            {
                nearest_verb = Some((k, ActionVerbToken::Add));
            } else if t.slice.eq_ignore_ascii_case("revealed") && is_active_past_verb_at(tokens, k)
            {
                nearest_verb = Some((k, ActionVerbToken::Reveal));
            }
        }
    }
    match nearest_verb {
        Some((_, ActionVerbToken::Target)) => None,
        Some((idx, ActionVerbToken::Return))
            if idx > 0
                && !tokens[idx - 1].in_paren
                && tokens[idx - 1].slice.eq_ignore_ascii_case("to") =>
        {
            None
        }
        other => other,
    }
}

fn is_pre_np_passive_or_material_boundary(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    if t.slice.eq_ignore_ascii_case("by")
        || t.is_any_word(&["sent", "destroyed", "tributed", "used"])
    {
        return true;
    }
    if t.tok == Token::Zone(DuelZone::Banished)
        && t.slice.eq_ignore_ascii_case("banished")
        && idx > 0
        && tokens[idx - 1].is_any_word(&["is", "are", "was", "were", "be", "been", "being"])
    {
        return true;
    }
    if t.slice.eq_ignore_ascii_case("as")
        && tokens
            .get(idx + 1)
            .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["material", "materials"]))
    {
        return true;
    }
    if t.slice.eq_ignore_ascii_case("for")
        && tokens
            .get(idx + 1)
            .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("the"))
    {
        return true;
    }
    false
}

fn scan_pre_np_verb_zones(tokens: &[SpannedToken<'_>], np_start_idx: usize) -> ZoneScanBits {
    let mut res = ZoneScanBits::default();
    if np_start_idx == 0 {
        return res;
    }
    if tokens[np_start_idx - 1].is_any_word(&["to", "into", "as", "with"]) {
        return res;
    }
    let Some((verb_idx, gov_verb)) = find_governing_verb_before_np(tokens, np_start_idx) else {
        return res;
    };
    let between = &tokens[verb_idx + 1..np_start_idx];
    if between
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)))
        || (verb_idx + 1..np_start_idx).any(|k| is_pre_np_passive_or_material_boundary(tokens, k))
    {
        return res;
    }

    let mut mode = ZonePrepMode::None;
    let mut prep_face_up = false;
    let mut prep_face_down = false;
    for (i, t) in between.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["from", "in", "on"]) {
            let is_pos = between[i + 1..between.len().min(i + 4)]
                .iter()
                .any(|nt| nt.is_any_word(&["attack", "defense", "position"]));
            mode = if is_pos {
                ZonePrepMode::None
            } else if is_on_top_or_bottom_of(between, i) {
                ZonePrepMode::Dest
            } else {
                ZonePrepMode::Source
            };
            prep_face_up = false;
            prep_face_down = false;
        } else if t.is_any_word(&["to", "into"]) {
            mode = ZonePrepMode::Dest;
            prep_face_up = false;
            prep_face_down = false;
        } else if t.slice.eq_ignore_ascii_case("face-up") && mode == ZonePrepMode::Source {
            prep_face_up = true;
        } else if t.slice.eq_ignore_ascii_case("face-down") && mode == ZonePrepMode::Source {
            prep_face_down = true;
        } else if (t.is_any_word(&["control", "controls", "controlled"])
            && mode != ZonePrepMode::Dest)
            || (t.tok == Token::SubType(SubTypeToken::Field)
                && t.slice.eq_ignore_ascii_case("field")
                && mode == ZonePrepMode::Source)
        {
            res.add_other_source();
        } else if let Token::Zone(z) = t.tok {
            match mode {
                ZonePrepMode::Source => {
                    res.add_duel_zone_source(z, t.slice, prep_face_up, prep_face_down);
                }
                ZonePrepMode::Dest => {
                    res.dest_bits |= duel_zone_dest_bit(z, t.slice);
                }
                ZonePrepMode::None => {
                    if z == DuelZone::Banished && t.slice.eq_ignore_ascii_case("banished") {
                        res.add_other_source();
                    }
                }
            }
        }
    }
    if res.source_bits == 0 && verb_idx > 0 && gov_verb != ActionVerbToken::ExtraSummon {
        let verb_in_cond = is_in_conditional_antecedent(tokens, verb_idx);
        let mut saw_zone_in_pre_verb = false;
        let mut clause_start = verb_idx;
        while clause_start > 0 {
            let prev_idx = clause_start - 1;
            let pt = &tokens[prev_idx];
            if (!pt.in_paren
                && (matches!(
                    pt.tok,
                    Token::Colon
                        | Token::Semicolon
                        | Token::Period
                        | Token::Conjunction(_)
                        | Token::LParen
                        | Token::RParen
                        | Token::HeadCategory(_)
                        | Token::ActionVerb(_)
                        | Token::Quoted
                ) || pt.is_any_word(&["if", "when", "while", "unless"])
                    || (matches!(pt.tok, Token::Or | Token::And | Token::AndOr)
                        && !saw_zone_in_pre_verb)))
                || is_in_conditional_antecedent(tokens, prev_idx) != verb_in_cond
                || is_pre_np_passive_or_material_boundary(tokens, prev_idx)
                || (prev_idx > 0 && is_pre_np_passive_or_material_boundary(tokens, prev_idx - 1))
            {
                break;
            }
            if !pt.in_paren
                && (matches!(pt.tok, Token::Zone(_))
                    || (pt.tok == Token::SubType(SubTypeToken::Field)
                        && pt.slice.eq_ignore_ascii_case("field")))
            {
                saw_zone_in_pre_verb = true;
            }
            clause_start -= 1;
        }
        let pre_verb = &tokens[clause_start..verb_idx];
        let mut pre_mode = ZonePrepMode::None;
        let mut pre_face = false;
        let mut pre_face_down = false;
        for (pi, t) in pre_verb.iter().enumerate() {
            if t.in_paren {
                continue;
            }
            if t.is_any_word(&["from", "in", "on"]) {
                pre_mode = if is_on_top_or_bottom_of(pre_verb, pi) {
                    ZonePrepMode::Dest
                } else {
                    ZonePrepMode::Source
                };
                pre_face = false;
                pre_face_down = false;
            } else if t.is_any_word(&["to", "into"]) {
                pre_mode = ZonePrepMode::Dest;
                pre_face = false;
                pre_face_down = false;
            } else if t.slice.eq_ignore_ascii_case("face-up") && pre_mode == ZonePrepMode::Source {
                pre_face = true;
            } else if t.slice.eq_ignore_ascii_case("face-down") && pre_mode == ZonePrepMode::Source
            {
                pre_face_down = true;
            } else if t.tok == Token::SubType(SubTypeToken::Field)
                && t.slice.eq_ignore_ascii_case("field")
                && pre_mode == ZonePrepMode::Source
            {
                res.add_other_source();
            } else if let Token::Zone(z) = t.tok {
                if pre_mode == ZonePrepMode::Source {
                    res.add_duel_zone_source(z, t.slice, pre_face, pre_face_down);
                } else if pre_mode == ZonePrepMode::Dest {
                    res.dest_bits |= duel_zone_dest_bit(z, t.slice);
                }
            }
        }
    }
    res
}

fn is_non_hand_summon_coord_token(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::ActionVerb(ActionVerbToken::SpecialSummon | ActionVerbToken::ExtraSummon)
            | Token::SubType(
                SubTypeToken::Flip
                    | SubTypeToken::Ritual
                    | SubTypeToken::Pendulum
                    | SubTypeToken::Fusion
                    | SubTypeToken::Synchro
                    | SubTypeToken::Xyz
                    | SubTypeToken::Link
            )
    ) || (t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
        && starts_with_ignore_ascii_case(t.slice, "flip"))
        || t.is_any_word(&[
            "flip", "flipped", "special", "ritual", "pendulum", "fusion", "synchro", "xyz", "link",
        ])
}

fn is_hand_summon_coord_token(t: &SpannedToken<'_>) -> bool {
    (t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
        && !starts_with_ignore_ascii_case(t.slice, "flip"))
        || t.tok == Token::SubType(SubTypeToken::Normal)
        || t.tok == Token::HeadCategory(HeadCategory::Tribute)
        || t.is_any_word(&["normal", "tribute", "set"])
}

#[inline]
fn is_negation_token(t: &SpannedToken<'_>) -> bool {
    !t.in_paren
        && t.is_any_word(&[
            "not", "never", "cannot", "can't", "isn't", "aren't", "wasn't", "weren't", "hasn't",
            "haven't", "hadn't", "didn't", "doesn't", "don't",
        ])
}

fn is_uncoordinated_pure_normal_or_tribute_at(
    tokens: &[SpannedToken<'_>],
    verb_idx: usize,
) -> bool {
    if verb_idx > 0 && !tokens[verb_idx - 1].in_paren {
        let p1 = &tokens[verb_idx - 1];
        if is_negation_token(p1) || starts_with_ignore_ascii_case(p1.slice, "non-") {
            return false;
        }
        if verb_idx > 1
            && !tokens[verb_idx - 2].in_paren
            && p1.is_any_word(&["be", "been", "being"])
            && is_negation_token(&tokens[verb_idx - 2])
        {
            return false;
        }
    }
    let mut cur = verb_idx;
    while cur > 0 {
        let conn = &tokens[cur - 1];
        if conn.in_paren
            || !matches!(
                conn.tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            break;
        }
        while cur > 0
            && !tokens[cur - 1].in_paren
            && matches!(
                tokens[cur - 1].tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            cur -= 1;
        }
        if cur == 0 {
            break;
        }
        let prev = &tokens[cur - 1];
        if prev.in_paren {
            break;
        }
        if is_non_hand_summon_coord_token(prev) {
            return false;
        }
        if is_hand_summon_coord_token(prev) {
            cur -= 1;
            continue;
        }
        break;
    }

    let mut r = verb_idx + 1;
    if r + 1 < tokens.len()
        && !tokens[r].in_paren
        && !tokens[r + 1].in_paren
        && tokens[r].tok == Token::Slash
        && (tokens[r + 1].tok == Token::ActionVerb(ActionVerbToken::Set)
            || tokens[r + 1].slice.eq_ignore_ascii_case("set"))
    {
        r += 2;
    }
    if tokens
        .get(r)
        .is_some_and(|t| !t.in_paren && t.is_any_word(&["face-up", "face-down"]))
    {
        r += 1;
    }
    while r < tokens.len() {
        let conn = &tokens[r];
        if conn.in_paren
            || !matches!(
                conn.tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            break;
        }
        while r < tokens.len()
            && !tokens[r].in_paren
            && matches!(
                tokens[r].tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            r += 1;
        }
        let Some(rt) = tokens.get(r) else {
            break;
        };
        if rt.in_paren {
            break;
        }
        if is_non_hand_summon_coord_token(rt) {
            return false;
        }
        if is_hand_summon_coord_token(rt) {
            r += 1;
            continue;
        }
        break;
    }
    true
}

fn is_pure_active_normal_or_tribute_summon(tokens: &[SpannedToken<'_>], verb_idx: usize) -> bool {
    let v_slice = tokens[verb_idx].slice;
    if starts_with_ignore_ascii_case(v_slice, "flip")
        || contains_ignore_ascii_case(v_slice, "summoned")
        || contains_ignore_ascii_case(v_slice, "summoning")
    {
        return false;
    }
    is_uncoordinated_pure_normal_or_tribute_at(tokens, verb_idx)
}

fn is_pure_normal_or_tribute_summoned_participle_at(
    tokens: &[SpannedToken<'_>],
    verb_idx: usize,
) -> bool {
    let Some(vt) = tokens.get(verb_idx) else {
        return false;
    };
    if vt.in_paren
        || vt.tok != Token::ActionVerb(ActionVerbToken::NormalSummon)
        || starts_with_ignore_ascii_case(vt.slice, "flip")
        || !contains_ignore_ascii_case(vt.slice, "summoned")
    {
        return false;
    }
    is_uncoordinated_pure_normal_or_tribute_at(tokens, verb_idx)
}

fn match_passive_pure_normal_or_tribute_summon(
    tokens: &[SpannedToken<'_>],
    be_idx: usize,
) -> Option<usize> {
    let bt = tokens.get(be_idx)?;
    if bt.in_paren || !bt.is_any_word(&["is", "are", "was", "were"]) {
        return None;
    }
    if be_idx > 0 && is_negation_token(&tokens[be_idx - 1]) {
        return None;
    }
    let mut cur = be_idx + 1;
    if let Some(nt) = tokens.get(cur) {
        if is_negation_token(nt) {
            return None;
        }
        if !nt.in_paren && nt.slice.eq_ignore_ascii_case("also") {
            cur += 1;
        }
    }
    while cur + 1 < tokens.len() {
        let t0 = &tokens[cur];
        if !t0.in_paren
            && (t0.tok == Token::SubType(SubTypeToken::Normal)
                || t0.tok == Token::HeadCategory(HeadCategory::Tribute)
                || t0.is_any_word(&["normal", "tribute"]))
            && tokens.get(cur + 1).is_some_and(|c| {
                !c.in_paren
                    && matches!(
                        c.tok,
                        Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
                    )
            })
        {
            cur += 1;
            while cur < tokens.len()
                && !tokens[cur].in_paren
                && matches!(
                    tokens[cur].tok,
                    Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
                )
            {
                cur += 1;
            }
            continue;
        }
        break;
    }
    is_pure_normal_or_tribute_summoned_participle_at(tokens, cur).then_some(cur + 1)
}

fn is_np_in_clause_subject_position(tokens: &[SpannedToken<'_>], np_start_idx: usize) -> bool {
    for k in (0..np_start_idx.min(tokens.len())).rev() {
        let t = &tokens[k];
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            break;
        }
        if matches!(
            t.tok,
            Token::With | Token::Using | Token::Including | Token::That | Token::ActionVerb(_)
        ) || t.is_any_word(&[
            "by", "to", "into", "from", "in", "on", "than", "as", "whose",
        ]) {
            return false;
        }
    }
    true
}

fn match_post_np_special_summoned_from_extra_deck(
    tokens: &[SpannedToken<'_>],
    start_idx: usize,
) -> Option<usize> {
    let mut cur = start_idx;
    let first = tokens.get(cur)?;
    if first.in_paren {
        return None;
    }
    if first.tok == Token::That || first.is_any_word(&["which", "who"]) {
        cur += 1;
        let be = tokens.get(cur)?;
        if be.in_paren || !be.is_any_word(&["is", "are", "was", "were"]) {
            return None;
        }
        cur += 1;
    } else if first.is_any_word(&["is", "are", "was", "were"]) {
        if cur > 0 && is_negation_token(&tokens[cur - 1]) {
            return None;
        }
        cur += 1;
    } else if cur > 0
        && !tokens[cur - 1].in_paren
        && (is_negation_token(&tokens[cur - 1]) || tokens[cur - 1].is_any_word(&["without", "be"]))
    {
        return None;
    }
    if let Some(nt) = tokens.get(cur) {
        if is_negation_token(nt) {
            return None;
        }
        if !nt.in_paren && nt.slice.eq_ignore_ascii_case("also") {
            cur += 1;
        }
    }
    let vt = tokens.get(cur)?;
    if vt.in_paren
        || vt.tok != Token::ActionVerb(ActionVerbToken::SpecialSummon)
        || !starts_with_ignore_ascii_case(vt.slice, "special")
        || !ends_with_ignore_ascii_case(vt.slice, "summoned")
    {
        return None;
    }
    if cur > start_idx
        && matches!(
            tokens[cur - 1].tok,
            Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
        )
    {
        return None;
    }
    cur += 1;
    if tokens
        .get(cur)
        .is_some_and(|t| !t.in_paren && t.is_any_word(&["face-up", "face-down"]))
    {
        cur += 1;
    }
    if !tokens
        .get(cur)
        .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("from"))
    {
        return None;
    }
    cur += 1;

    let mut zone_bits = 0u8;
    let mut saw_zone = false;
    while cur < tokens.len() {
        let tk = &tokens[cur];
        if tk.in_paren {
            cur += 1;
            continue;
        }
        if let Token::Zone(z) = tk.tok {
            zone_bits |= duel_zone_bit(z);
            saw_zone = true;
            cur += 1;
            continue;
        }
        if tk.tok == Token::SubType(SubTypeToken::Field) && tk.slice.eq_ignore_ascii_case("field") {
            zone_bits |= ZONE_OTHER;
            saw_zone = true;
            cur += 1;
            continue;
        }
        if tk.slice.eq_ignore_ascii_case("main")
            && tokens.get(cur + 1).is_some_and(|nt| {
                !nt.in_paren
                    && matches!(nt.tok, Token::Or | Token::And | Token::AndOr | Token::Slash)
            })
        {
            zone_bits |= ZONE_DECK;
            saw_zone = true;
            cur += 1;
            continue;
        }
        if is_zone_filler_word(tk) || tk.is_any_word(&["face-up", "face-down", "opponent", "side"])
        {
            cur += 1;
            continue;
        }
        if saw_zone
            && matches!(
                tk.tok,
                Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
            )
        {
            let mut next_k = cur + 1;
            while next_k < tokens.len()
                && !tokens[next_k].in_paren
                && (matches!(
                    tokens[next_k].tok,
                    Token::Or | Token::And | Token::AndOr | Token::Slash
                ) || tokens[next_k].is_any_word(&["from", "in"]))
            {
                next_k += 1;
            }
            if has_upcoming_zone_target(tokens, next_k)
                || tokens
                    .get(next_k)
                    .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("main"))
            {
                cur = next_k;
                continue;
            }
        }
        break;
    }

    (zone_bits == ZONE_EXTRA).then_some(cur)
}

fn classify_summon_subtype_bit(t: &SpannedToken<'_>) -> Option<u8> {
    if t.in_paren {
        return None;
    }
    match t.tok {
        Token::ActionVerb(ActionVerbToken::ExtraSummon) => {
            if starts_with_ignore_ascii_case(t.slice, "fusion") {
                Some(SUMMON_SUBTYPE_FUSION)
            } else if starts_with_ignore_ascii_case(t.slice, "synchro") {
                Some(SUMMON_SUBTYPE_SYNCHRO)
            } else if starts_with_ignore_ascii_case(t.slice, "xyz") {
                Some(SUMMON_SUBTYPE_XYZ)
            } else if starts_with_ignore_ascii_case(t.slice, "link") {
                Some(SUMMON_SUBTYPE_LINK)
            } else {
                None
            }
        }
        Token::ActionVerb(ActionVerbToken::SpecialSummon)
            if starts_with_ignore_ascii_case(t.slice, "ritual") =>
        {
            Some(SUMMON_SUBTYPE_RITUAL)
        }
        Token::SubType(SubTypeToken::Fusion) => Some(SUMMON_SUBTYPE_FUSION),
        Token::SubType(SubTypeToken::Synchro) => Some(SUMMON_SUBTYPE_SYNCHRO),
        Token::SubType(SubTypeToken::Xyz) => Some(SUMMON_SUBTYPE_XYZ),
        Token::SubType(SubTypeToken::Link) => Some(SUMMON_SUBTYPE_LINK),
        Token::SubType(SubTypeToken::Ritual) => Some(SUMMON_SUBTYPE_RITUAL),
        _ => None,
    }
}

fn is_conflicting_non_subtype_summon_coord_token(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::ActionVerb(ActionVerbToken::NormalSummon)
            | Token::SubType(SubTypeToken::Normal | SubTypeToken::Flip | SubTypeToken::Pendulum)
            | Token::HeadCategory(HeadCategory::Tribute)
    ) || (t.tok == Token::ActionVerb(ActionVerbToken::SpecialSummon)
        && !starts_with_ignore_ascii_case(t.slice, "ritual"))
        || t.is_any_word(&[
            "normal", "tribute", "flip", "flipped", "special", "pendulum", "set",
        ])
}

fn extract_pure_summon_subtype_mask_at(tokens: &[SpannedToken<'_>], verb_idx: usize) -> u8 {
    let Some(vt) = tokens.get(verb_idx) else {
        return 0;
    };
    let Some(mut mask) = classify_summon_subtype_bit(vt) else {
        return 0;
    };
    if !matches!(
        vt.tok,
        Token::ActionVerb(ActionVerbToken::ExtraSummon | ActionVerbToken::SpecialSummon)
    ) {
        return 0;
    }
    if verb_idx > 0 && !tokens[verb_idx - 1].in_paren {
        let p1 = &tokens[verb_idx - 1];
        if is_negation_token(p1)
            || p1.slice.eq_ignore_ascii_case("without")
            || starts_with_ignore_ascii_case(p1.slice, "non-")
        {
            return 0;
        }
        if verb_idx > 1
            && !tokens[verb_idx - 2].in_paren
            && p1.is_any_word(&["be", "been", "being"])
            && is_negation_token(&tokens[verb_idx - 2])
        {
            return 0;
        }
    }

    let mut cur = verb_idx;
    while cur > 0 {
        let conn = &tokens[cur - 1];
        if conn.in_paren
            || !matches!(
                conn.tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            break;
        }
        while cur > 0
            && !tokens[cur - 1].in_paren
            && matches!(
                tokens[cur - 1].tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            cur -= 1;
        }
        if cur == 0 {
            break;
        }
        let prev = &tokens[cur - 1];
        if prev.in_paren {
            break;
        }
        if is_conflicting_non_subtype_summon_coord_token(prev) {
            return 0;
        }
        if let Some(bit) = classify_summon_subtype_bit(prev) {
            mask |= bit;
            cur -= 1;
            continue;
        }
        break;
    }

    let mut r = verb_idx + 1;
    while r < tokens.len() {
        let conn = &tokens[r];
        if conn.in_paren
            || !matches!(
                conn.tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            break;
        }
        while r < tokens.len()
            && !tokens[r].in_paren
            && matches!(
                tokens[r].tok,
                Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Comma
            )
        {
            r += 1;
        }
        let Some(rt) = tokens.get(r) else {
            break;
        };
        if rt.in_paren {
            break;
        }
        if is_conflicting_non_subtype_summon_coord_token(rt) {
            return 0;
        }
        if let Some(bit) = classify_summon_subtype_bit(rt) {
            if matches!(
                rt.tok,
                Token::ActionVerb(ActionVerbToken::ExtraSummon | ActionVerbToken::SpecialSummon)
            ) {
                mask |= bit;
                r += 1;
                continue;
            }
        }
        break;
    }

    mask
}

fn pure_summon_subtype_participle_mask_at(tokens: &[SpannedToken<'_>], verb_idx: usize) -> u8 {
    let Some(vt) = tokens.get(verb_idx) else {
        return 0;
    };
    if vt.in_paren || !ends_with_ignore_ascii_case(vt.slice, "summoned") {
        return 0;
    }
    extract_pure_summon_subtype_mask_at(tokens, verb_idx)
}

fn match_passive_pure_summon_subtype(
    tokens: &[SpannedToken<'_>],
    be_idx: usize,
) -> Option<(u8, usize)> {
    let bt = tokens.get(be_idx)?;
    if bt.in_paren || !bt.is_any_word(&["is", "are", "was", "were"]) {
        return None;
    }
    if be_idx > 0 && is_negation_token(&tokens[be_idx - 1]) {
        return None;
    }
    let mut cur = be_idx + 1;
    if let Some(nt) = tokens.get(cur) {
        if is_negation_token(nt) {
            return None;
        }
        if !nt.in_paren && nt.slice.eq_ignore_ascii_case("also") {
            cur += 1;
        }
    }
    while cur + 1 < tokens.len() {
        let t0 = &tokens[cur];
        if !t0.in_paren
            && classify_summon_subtype_bit(t0).is_some()
            && !matches!(t0.tok, Token::ActionVerb(_))
            && tokens.get(cur + 1).is_some_and(|c| {
                !c.in_paren
                    && matches!(
                        c.tok,
                        Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
                    )
            })
        {
            cur += 1;
            while cur < tokens.len()
                && !tokens[cur].in_paren
                && matches!(
                    tokens[cur].tok,
                    Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
                )
            {
                cur += 1;
            }
            continue;
        }
        break;
    }
    let mask = pure_summon_subtype_participle_mask_at(tokens, cur);
    (mask != 0).then_some((mask, cur + 1))
}

fn prenominal_pure_summon_subtype_mask(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> u8 {
    let end_clamped = np_end_idx.min(tokens.len());
    for k in np_start_idx..end_clamped {
        let m = pure_summon_subtype_participle_mask_at(tokens, k);
        if m != 0 {
            return m;
        }
    }
    let mut k = np_start_idx.min(tokens.len());
    while k > 0 {
        let m = pure_summon_subtype_participle_mask_at(tokens, k - 1);
        if m != 0 {
            return if k < 2
                || !tokens[k - 2].is_any_word(&["is", "are", "was", "were", "be", "been", "being"])
            {
                m
            } else {
                0
            };
        }
        if is_prenominal_det_filler(&tokens[k - 1]) {
            k -= 1;
            continue;
        }
        break;
    }
    0
}

fn infer_active_summon_subtype_mask_for_np(tokens: &[SpannedToken<'_>], np_start_idx: usize) -> u8 {
    if np_start_idx == 0
        || tokens[np_start_idx - 1].is_any_word(&[
            "to",
            "into",
            "as",
            "with",
            "than",
            "for",
            "by",
            "using",
            "including",
        ])
    {
        return 0;
    }
    let Some((verb_idx, verb)) = find_governing_verb_before_np(tokens, np_start_idx) else {
        return 0;
    };
    if !matches!(
        verb,
        ActionVerbToken::ExtraSummon | ActionVerbToken::SpecialSummon
    ) {
        return 0;
    }
    let v_slice = tokens[verb_idx].slice;
    if ends_with_ignore_ascii_case(v_slice, "summoned")
        || is_nominal_action_verb_at(tokens, verb_idx)
        || (verb_idx > 0
            && !tokens[verb_idx - 1].in_paren
            && tokens[verb_idx - 1].is_any_word(&["for", "of", "during", "after", "before"]))
    {
        return 0;
    }
    let between = &tokens[verb_idx + 1..np_start_idx];
    let has_non_object_boundary = between.iter().enumerate().any(|(rel, t)| {
        !t.in_paren
            && (matches!(t.tok, Token::Using | Token::Including | Token::With)
                || is_clause_subject_transition(tokens, verb_idx + 1 + rel)
                || t.is_any_word(&[
                    "it", "them", "for", "equal", "than", "as", "to", "into", "without", "based",
                    "by",
                ]))
    });
    if has_non_object_boundary {
        return 0;
    }
    let has_uncoordinated_intervening_head = between
        .iter()
        .rposition(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)))
        .is_some_and(|last_h| {
            let tail = &between[last_h + 1..];
            let has_coord = tail.iter().any(|t| {
                !t.in_paren && matches!(t.tok, Token::Or | Token::And | Token::AndOr | Token::Slash)
            });
            !has_coord
                || !tail.iter().all(|t| {
                    t.in_paren
                        || matches!(
                            t.tok,
                            Token::Comma
                                | Token::Or
                                | Token::And
                                | Token::AndOr
                                | Token::Slash
                                | Token::Number(_)
                                | Token::UpToKw
                        )
                        || t.is_any_word(&[
                            "a",
                            "an",
                            "the",
                            "any",
                            "all",
                            "other",
                            "face-up",
                            "face-down",
                        ])
                })
        });
    if has_uncoordinated_intervening_head {
        return 0;
    }
    extract_pure_summon_subtype_mask_at(tokens, verb_idx)
}

fn is_prenominal_det_filler(t: &SpannedToken<'_>) -> bool {
    !t.in_paren
        && (matches!(
            t.tok,
            Token::Number(_) | Token::UpToKw | Token::CountPlus(_)
        ) || t.is_any_word(&[
            "a",
            "an",
            "the",
            "any",
            "all",
            "each",
            "both",
            "other",
            "another",
            "face-up",
            "face-down",
            "of",
            "your",
            "their",
            "his",
            "her",
            "its",
            "opponent's",
            "player's",
            "players'",
            "owner's",
        ]))
}

fn has_prenominal_banished_modifier(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> bool {
    let end_clamped = np_end_idx.min(tokens.len());
    if np_start_idx < end_clamped
        && tokens[np_start_idx..end_clamped].iter().any(|t| {
            !t.in_paren
                && t.tok == Token::Zone(DuelZone::Banished)
                && t.slice.eq_ignore_ascii_case("banished")
        })
    {
        return true;
    }
    let mut k = np_start_idx.min(tokens.len());
    while k > 0 {
        let pt = &tokens[k - 1];
        if !pt.in_paren
            && pt.tok == Token::Zone(DuelZone::Banished)
            && pt.slice.eq_ignore_ascii_case("banished")
        {
            return k < 2
                || !tokens[k - 2]
                    .is_any_word(&["is", "are", "was", "were", "be", "been", "being"]);
        }
        if is_prenominal_det_filler(pt) {
            k -= 1;
            continue;
        }
        break;
    }
    false
}

fn has_prenominal_pure_normal_or_tribute_summon(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> bool {
    let end_clamped = np_end_idx.min(tokens.len());
    for k in np_start_idx..end_clamped {
        if is_pure_normal_or_tribute_summoned_participle_at(tokens, k) {
            return true;
        }
    }
    let mut k = np_start_idx.min(tokens.len());
    while k > 0 {
        if is_pure_normal_or_tribute_summoned_participle_at(tokens, k - 1) {
            return k < 2
                || !tokens[k - 2]
                    .is_any_word(&["is", "are", "was", "were", "be", "been", "being"]);
        }
        if is_prenominal_det_filler(&tokens[k - 1]) {
            k -= 1;
            continue;
        }
        break;
    }
    false
}

fn is_conflicting_summoned_participle_at(tokens: &[SpannedToken<'_>], verb_idx: usize) -> bool {
    let Some(vt) = tokens.get(verb_idx) else {
        return false;
    };
    if vt.in_paren {
        return false;
    }
    match vt.tok {
        Token::ActionVerb(ActionVerbToken::SpecialSummon | ActionVerbToken::ExtraSummon) => {
            ends_with_ignore_ascii_case(vt.slice, "summoned")
        }
        Token::ActionVerb(ActionVerbToken::NormalSummon) => {
            (ends_with_ignore_ascii_case(vt.slice, "summoned")
                || contains_ignore_ascii_case(vt.slice, "summoned/"))
                && !is_pure_normal_or_tribute_summoned_participle_at(tokens, verb_idx)
        }
        _ => {
            vt.slice.eq_ignore_ascii_case("summoned")
                && verb_idx > 0
                && !tokens[verb_idx - 1].in_paren
                && matches!(tokens[verb_idx - 1].tok, Token::SubType(_))
        }
    }
}

fn has_prenominal_conflicting_summon_modifier(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> bool {
    let end_clamped = np_end_idx.min(tokens.len());
    for k in np_start_idx..end_clamped {
        if is_conflicting_summoned_participle_at(tokens, k) {
            return true;
        }
    }
    let mut k = np_start_idx.min(tokens.len());
    while k > 0 {
        if is_conflicting_summoned_participle_at(tokens, k - 1) {
            return k < 2
                || !tokens[k - 2]
                    .is_any_word(&["is", "are", "was", "were", "be", "been", "being"]);
        }
        if is_prenominal_det_filler(&tokens[k - 1]) {
            k -= 1;
            continue;
        }
        break;
    }
    false
}

fn has_post_np_among_them(tokens: &[SpannedToken<'_>], end_idx: usize) -> bool {
    let mut k = end_idx.min(tokens.len());
    if tokens
        .get(k)
        .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("from"))
    {
        k += 1;
    }
    tokens
        .get(k)
        .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("among"))
        && tokens
            .get(k + 1)
            .is_some_and(|t| !t.in_paren && t.slice.eq_ignore_ascii_case("them"))
}

fn match_if_it_is_before_np(tokens: &[SpannedToken<'_>], np_start_idx: usize) -> Option<usize> {
    let mut p = np_start_idx;
    while p > 0 && !tokens[p - 1].in_paren && tokens[p - 1].is_any_word(&["a", "an"]) {
        p -= 1;
    }
    if p >= 3
        && !tokens[p - 1].in_paren
        && tokens[p - 1].is_any_word(&["is", "was"])
        && !tokens[p - 2].in_paren
        && tokens[p - 2].slice.eq_ignore_ascii_case("it")
        && !tokens[p - 3].in_paren
        && tokens[p - 3].slice.eq_ignore_ascii_case("if")
    {
        Some(p - 3)
    } else {
        None
    }
}

fn has_post_np_from_or_in_it(tokens: &[SpannedToken<'_>], end_idx: usize) -> bool {
    let mut idx = end_idx.min(tokens.len());
    while idx < tokens.len() {
        let t = &tokens[idx];
        if t.in_paren {
            idx += 1;
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon
                | Token::Semicolon
                | Token::Period
                | Token::Conjunction(_)
                | Token::YouCanOnly
                | Token::HeadCategory(_)
                | Token::ActionVerb(_)
        ) || is_clause_subject_transition(tokens, idx)
            || t.is_any_word(&[
                "if", "when", "while", "unless", "until", "during", "after", "before", "instead",
            ])
        {
            break;
        }
        if t.tok == Token::Except
            || (t.tok == Token::Comma
                && tokens.get(idx + 1).is_some_and(|nt| {
                    nt.tok == Token::Except || nt.slice.eq_ignore_ascii_case("other")
                }))
        {
            if let Some(after_ex) = try_skip_except_or_self_clause(tokens, idx) {
                idx = after_ex;
                continue;
            }
            break;
        }
        if t.tok == Token::With {
            let mut stat_slice = &tokens[idx..];
            if parse_post_stat_clause.parse_next(&mut stat_slice).is_ok() {
                let consumed = tokens[idx..].len() - stat_slice.len();
                idx += consumed.max(1);
                continue;
            }
            break;
        }
        if t.is_any_word(&["from", "in"])
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("it"))
        {
            return true;
        }
        idx += 1;
    }
    false
}

fn resolve_zone_pool_antecedent_bits_in_slice(tokens: &[SpannedToken<'_>]) -> ZoneScanBits {
    resolve_singular_zone_it_antecedent_bits(tokens, &[])
}

fn resolve_singular_zone_it_antecedent_bits(
    prefix_tokens: &[SpannedToken<'_>],
    local_before_np: &[SpannedToken<'_>],
) -> ZoneScanBits {
    let gov_verb_pos = local_before_np
        .iter()
        .rposition(|t| {
            !t.in_paren
                && (matches!(t.tok, Token::ActionVerb(_))
                    || t.is_any_word(&["select", "choose", "take", "pick"]))
        })
        .unwrap_or(local_before_np.len());
    let local_ante = &local_before_np[..gov_verb_pos];
    let total_len = prefix_tokens.len() + local_ante.len();
    if total_len == 0 {
        return ZoneScanBits::default();
    }
    let tok_at = |idx: usize| -> &SpannedToken<'_> {
        if idx < prefix_tokens.len() {
            &prefix_tokens[idx]
        } else {
            &local_ante[idx - prefix_tokens.len()]
        }
    };
    let is_pool_filler = |t: &SpannedToken<'_>| -> bool {
        is_zone_filler_word(t) || t.is_any_word(&["entire", "whole", "all", "face-up", "face-down"])
    };

    for k in (0..total_len).rev() {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(t.tok, Token::HeadCategory(_)) {
            return ZoneScanBits::default();
        }
        if let Token::Zone(z) = t.tok {
            let mut p = k;
            let mut face_up = false;
            let mut face_down = false;
            while p > 0 {
                let pt = tok_at(p - 1);
                if pt.in_paren {
                    p -= 1;
                    continue;
                }
                if pt.slice.eq_ignore_ascii_case("face-up") {
                    face_up = true;
                    p -= 1;
                } else if pt.slice.eq_ignore_ascii_case("face-down") {
                    face_down = true;
                    p -= 1;
                } else if is_pool_filler(pt) {
                    p -= 1;
                } else {
                    break;
                }
            }
            if p == 0 {
                continue;
            }
            let head_v = tok_at(p - 1);
            let is_look_at = head_v.slice.eq_ignore_ascii_case("at")
                && p >= 2
                && !tok_at(p - 2).in_paren
                && tok_at(p - 2).is_any_word(&["look", "looks", "looked", "looking"]);
            let is_reveal_or_check = !head_v.in_paren
                && (head_v.tok == Token::ActionVerb(ActionVerbToken::Reveal)
                    || head_v.is_any_word(&["check", "checks", "view", "views"]));
            if is_look_at || is_reveal_or_check {
                let mut out = ZoneScanBits::default();
                out.add_duel_zone_source(z, t.slice, face_up, face_down);
                return out;
            }
        }
    }
    ZoneScanBits::default()
}

fn has_drawn_or_excavated_copular_subject_before_np(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
) -> bool {
    let mut p = np_start_idx;
    while p > 0 && !tokens[p - 1].in_paren && tokens[p - 1].is_any_word(&["a", "an"]) {
        p -= 1;
    }
    if p == 0 || tokens[p - 1].in_paren || !tokens[p - 1].is_any_word(&["is", "are", "was", "were"])
    {
        return false;
    }
    let mut subj_end = p - 1;
    while subj_end > 0
        && (tokens[subj_end - 1].in_paren
            || matches!(tokens[subj_end - 1].tok, Token::LParen | Token::RParen))
    {
        subj_end -= 1;
    }
    if subj_end < 2 {
        return false;
    }
    let t1 = &tokens[subj_end - 1];
    let t0 = &tokens[subj_end - 2];
    !t1.in_paren
        && !t0.in_paren
        && ((matches!(t1.tok, Token::HeadCategory(_)) && t0.is_any_word(&["drawn", "excavated"]))
            || (t1.is_any_word(&["drawn", "excavated"])
                && matches!(t0.tok, Token::HeadCategory(_))))
}

fn resolve_plural_among_them_source_bits(
    prefix_tokens: &[SpannedToken<'_>],
    local_before: &[SpannedToken<'_>],
) -> u8 {
    let gov_verb_pos = local_before
        .iter()
        .rposition(|t| !t.in_paren && matches!(t.tok, Token::ActionVerb(_)))
        .unwrap_or(local_before.len());
    let local_ante = &local_before[..gov_verb_pos];
    let total_len = prefix_tokens.len() + local_ante.len();
    let tok_at = |idx: usize| -> &SpannedToken<'_> {
        if idx < prefix_tokens.len() {
            &prefix_tokens[idx]
        } else {
            &local_ante[idx - prefix_tokens.len()]
        }
    };
    let mut saw_deck_or_hand = false;
    let mut saw_other_or_extra = false;
    let mut reset_pending = false;
    let mut saw_verb_since_delim = false;
    let mut dest_mode = false;
    let mut in_on_top_bottom_dest = false;
    for k in 0..total_len {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            if saw_deck_or_hand || saw_other_or_extra {
                reset_pending = true;
                saw_verb_since_delim = false;
            }
            dest_mode = false;
            in_on_top_bottom_dest = false;
            continue;
        }
        if t.is_any_word(&["to", "into"]) {
            dest_mode = true;
            in_on_top_bottom_dest = false;
        } else if t.slice.eq_ignore_ascii_case("on") {
            if is_on_top_or_bottom_of_at(total_len, tok_at, k) {
                dest_mode = true;
                in_on_top_bottom_dest = true;
            } else {
                dest_mode = false;
                in_on_top_bottom_dest = false;
            }
        } else if t.slice.eq_ignore_ascii_case("of") {
            if in_on_top_bottom_dest {
                in_on_top_bottom_dest = false;
            } else {
                dest_mode = false;
            }
        } else if t.is_any_word(&["from", "in"]) {
            dest_mode = false;
            in_on_top_bottom_dest = false;
        } else if matches!(
            t.tok,
            Token::ActionVerb(ActionVerbToken::Excavate | ActionVerbToken::Draw)
        ) {
            if reset_pending {
                saw_other_or_extra = false;
                reset_pending = false;
                saw_verb_since_delim = false;
            }
            saw_deck_or_hand = true;
        } else if let Token::ActionVerb(v) = t.tok {
            if reset_pending && v != ActionVerbToken::Reveal {
                saw_verb_since_delim = true;
            }
        } else if reset_pending && saw_verb_since_delim && matches!(t.tok, Token::HeadCategory(_)) {
            saw_deck_or_hand = false;
            saw_other_or_extra = false;
            reset_pending = false;
            saw_verb_since_delim = false;
        } else if !dest_mode
            && (t.is_any_word(&["control", "controls", "controlled"])
                || (t.tok == Token::SubType(SubTypeToken::Field)
                    && t.slice.eq_ignore_ascii_case("field")))
        {
            if reset_pending {
                saw_deck_or_hand = false;
                reset_pending = false;
                saw_verb_since_delim = false;
            }
            saw_other_or_extra = true;
        } else if let Token::Zone(z) = t.tok {
            if !dest_mode {
                if reset_pending {
                    saw_deck_or_hand = false;
                    saw_other_or_extra = false;
                    reset_pending = false;
                    saw_verb_since_delim = false;
                }
                if matches!(z, DuelZone::Deck | DuelZone::Hand) {
                    saw_deck_or_hand = true;
                } else {
                    saw_other_or_extra = true;
                }
            }
        }
    }
    if saw_deck_or_hand && !saw_other_or_extra {
        ZONE_DECK
    } else {
        0
    }
}

fn resolve_singular_it_antecedent_source_bits(
    prefix_tokens: &[SpannedToken<'_>],
    local_before_if: &[SpannedToken<'_>],
) -> u8 {
    let total_len = prefix_tokens.len() + local_before_if.len();
    if total_len == 0 {
        return 0;
    }
    let tok_at = |idx: usize| -> &SpannedToken<'_> {
        if idx < prefix_tokens.len() {
            &prefix_tokens[idx]
        } else {
            &local_before_if[idx - prefix_tokens.len()]
        }
    };
    let is_delim = |t: &SpannedToken<'_>| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
            )
    };

    let mut anchor_idx: Option<usize> = None;
    for k in (0..total_len).rev() {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(t.tok, Token::ActionVerb(ActionVerbToken::Draw)) {
            return ZONE_DECK;
        }
        if matches!(
            t.tok,
            Token::HeadCategory(_) | Token::ActionVerb(ActionVerbToken::Excavate)
        ) || t.is_any_word(&["target", "targets"])
        {
            anchor_idx = Some(k);
            break;
        }
    }
    let Some(anchor) = anchor_idx else {
        return 0;
    };
    let mut sub_start = anchor;
    while sub_start > 0 && !is_delim(tok_at(sub_start - 1)) {
        sub_start -= 1;
    }
    let mut sub_end = anchor + 1;
    while sub_end < total_len && !is_delim(tok_at(sub_end)) {
        sub_end += 1;
    }
    let mut saw_main_src = false;
    let mut saw_non_main_src = false;
    let mut dest_mode = false;
    let mut in_on_top_bottom_dest = false;
    for k in sub_start..sub_end {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(t.tok, Token::ActionVerb(ActionVerbToken::Draw)) {
            return ZONE_DECK;
        }
        if t.is_any_word(&["to", "into"]) {
            dest_mode = true;
            in_on_top_bottom_dest = false;
        } else if t.slice.eq_ignore_ascii_case("on") {
            if is_on_top_or_bottom_of_at(sub_end, tok_at, k) {
                dest_mode = true;
                in_on_top_bottom_dest = true;
            } else {
                dest_mode = false;
                in_on_top_bottom_dest = false;
            }
        } else if t.slice.eq_ignore_ascii_case("of") {
            if in_on_top_bottom_dest {
                in_on_top_bottom_dest = false;
            } else {
                dest_mode = false;
            }
        } else if t.is_any_word(&["from", "in"]) {
            dest_mode = false;
            in_on_top_bottom_dest = false;
        } else if !dest_mode
            && (t.is_any_word(&["control", "controls", "controlled"])
                || (t.tok == Token::SubType(SubTypeToken::Field)
                    && t.slice.eq_ignore_ascii_case("field")))
        {
            saw_non_main_src = true;
        } else if let Token::Zone(z) = t.tok {
            if !dest_mode {
                if matches!(z, DuelZone::Deck | DuelZone::Hand) {
                    saw_main_src = true;
                } else {
                    saw_non_main_src = true;
                }
            }
        }
    }
    if saw_main_src && !saw_non_main_src {
        ZONE_DECK
    } else {
        0
    }
}

fn is_active_past_verb_at(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    if idx == 0 || is_nominal_action_verb_at(tokens, idx) {
        return false;
    }
    let prev = &tokens[idx - 1];
    !prev.in_paren
        && !matches!(
            prev.tok,
            Token::Number(_) | Token::UpToKw | Token::HeadCategory(_) | Token::Quoted
        )
        && !prev.is_any_word(&[
            "is", "are", "was", "were", "be", "been", "being", "not", "never", "cannot", "can't",
            "didn't", "haven't", "hasn't", "other", "any", "all", "each", "both", "either",
        ])
}

fn preceding_add_targets_only_extra_deck(
    prefix_tokens: &[SpannedToken<'_>],
    local_before_verb: &[SpannedToken<'_>],
) -> bool {
    let total_len = prefix_tokens.len() + local_before_verb.len();
    if total_len == 0 {
        return false;
    }
    let tok_at = |idx: usize| -> &SpannedToken<'_> {
        if idx < prefix_tokens.len() {
            &prefix_tokens[idx]
        } else {
            &local_before_verb[idx - prefix_tokens.len()]
        }
    };
    let mut add_pos = None;
    for k in (0..total_len).rev() {
        let t = tok_at(k);
        if !t.in_paren
            && t.tok == Token::ActionVerb(ActionVerbToken::Add)
            && !t.slice.eq_ignore_ascii_case("added")
        {
            add_pos = Some(k);
            break;
        }
    }
    let Some(start) = add_pos else {
        return false;
    };
    let mut dest_mode = false;
    let mut saw_extra_dest = false;
    let mut saw_hand_dest = false;
    for k in (start + 1)..total_len {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) || t.is_any_word(&["if", "when", "while", "unless"])
        {
            break;
        }
        if t.is_any_word(&["to", "into"]) {
            dest_mode = true;
        } else if t.is_any_word(&["from", "in", "of"]) {
            dest_mode = false;
        } else if dest_mode {
            if t.tok == Token::Zone(DuelZone::ExtraDeck) {
                saw_extra_dest = true;
            } else if t.tok == Token::Zone(DuelZone::Hand) {
                saw_hand_dest = true;
            }
        }
    }
    saw_extra_dest && !saw_hand_dest
}

fn resolve_antecedent_reveal_source(
    prefix_tokens: &[SpannedToken<'_>],
    local_before_verb: &[SpannedToken<'_>],
) -> ZoneScanBits {
    let total_len = prefix_tokens.len() + local_before_verb.len();
    if total_len == 0 {
        return ZoneScanBits::default();
    }
    let tok_at = |idx: usize| -> &SpannedToken<'_> {
        if idx < prefix_tokens.len() {
            &prefix_tokens[idx]
        } else {
            &local_before_verb[idx - prefix_tokens.len()]
        }
    };
    let mut rev_pos = None;
    for k in (0..total_len).rev() {
        let t = tok_at(k);
        if !t.in_paren
            && t.tok == Token::ActionVerb(ActionVerbToken::Reveal)
            && !t.slice.eq_ignore_ascii_case("revealed")
        {
            rev_pos = Some(k);
            break;
        }
    }
    let Some(start) = rev_pos else {
        return ZoneScanBits::default();
    };
    let mut scan = ZoneScanBits::default();
    let mut dest_mode = false;
    let mut saw_coord = false;
    let mut face_up = false;
    let mut face_down = false;
    for k in (start + 1)..total_len {
        let t = tok_at(k);
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_) | Token::That
        ) || t.is_any_word(&["if", "when", "while", "unless"])
        {
            break;
        }
        if matches!(t.tok, Token::Comma | Token::And | Token::Or | Token::AndOr) {
            saw_coord = true;
            face_up = false;
            face_down = false;
            continue;
        }
        if saw_coord && t.is_any_word(&["you", "can", "also", "your", "opponent"]) {
            continue;
        }
        if saw_coord && matches!(t.tok, Token::ActionVerb(_)) {
            break;
        }
        saw_coord = false;
        if t.is_any_word(&["to", "into"]) {
            dest_mode = true;
            face_up = false;
            face_down = false;
        } else if t.is_any_word(&["from", "in", "of"]) {
            dest_mode = false;
        } else if !dest_mode {
            if t.slice.eq_ignore_ascii_case("face-up") {
                face_up = true;
            } else if t.slice.eq_ignore_ascii_case("face-down") {
                face_down = true;
            } else if t.is_any_word(&["control", "controls", "controlled", "set"])
                || (t.tok == Token::SubType(SubTypeToken::Field)
                    && t.slice.eq_ignore_ascii_case("field"))
                || t.tok == Token::ActionVerb(ActionVerbToken::Set)
            {
                scan.add_other_source();
            } else if let Token::Zone(z) = t.tok {
                scan.add_duel_zone_source(z, t.slice, face_up, face_down);
                face_up = false;
                face_down = false;
            }
        }
    }
    if scan.source_bits == ZONE_EXTRA {
        scan
    } else if (scan.source_bits & (ZONE_HAND | ZONE_DECK)) != 0
        && (scan.source_bits & !(ZONE_HAND | ZONE_DECK)) == 0
    {
        ZoneScanBits {
            source_bits: scan.source_bits & (ZONE_HAND | ZONE_DECK),
            ..Default::default()
        }
    } else {
        ZoneScanBits::default()
    }
}

fn infer_implicit_verb_or_modifier_source(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
) -> ZoneScanBits {
    infer_implicit_verb_or_modifier_source_with_prefix(tokens, np_start_idx, np_end_idx, &[])
}

fn infer_implicit_verb_or_modifier_source_with_prefix(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
    prefix_tokens: &[SpannedToken<'_>],
) -> ZoneScanBits {
    let from_bits = |source_bits: u8| ZoneScanBits {
        source_bits,
        ..Default::default()
    };
    let end_clamped = np_end_idx.min(tokens.len());
    let is_deck_participle =
        |t: &SpannedToken<'_>| !t.in_paren && t.is_any_word(&["excavated", "drawn"]);
    let is_hand_participle = |t: &SpannedToken<'_>| {
        !t.in_paren
            && t.tok == Token::ActionVerb(ActionVerbToken::Discard)
            && t.slice.eq_ignore_ascii_case("discarded")
    };
    let is_revealed_participle =
        |t: &SpannedToken<'_>| !t.in_paren && t.slice.eq_ignore_ascii_case("revealed");
    let resolve_revealed_at = |rev_tok_idx: usize| -> Option<ZoneScanBits> {
        let post_scan = scan_post_np_zones(tokens, np_start_idx, end_clamped);
        if (post_scan.source_bits & !(ZONE_HAND | ZONE_DECK | ZONE_EXTRA)) != 0 {
            return None;
        }
        let rev_scan = resolve_antecedent_reveal_source(prefix_tokens, &tokens[..rev_tok_idx]);
        if rev_scan.source_bits != 0
            && (post_scan.source_bits == 0 || (post_scan.source_bits & rev_scan.source_bits) != 0)
        {
            Some(rev_scan)
        } else {
            None
        }
    };
    if np_start_idx < end_clamped {
        if tokens[np_start_idx..end_clamped]
            .iter()
            .any(is_deck_participle)
        {
            return from_bits(ZONE_DECK);
        }
        if tokens[np_start_idx..end_clamped]
            .iter()
            .any(is_hand_participle)
        {
            return from_bits(ZONE_HAND);
        }
        if let Some(rel_idx) = tokens[np_start_idx..end_clamped]
            .iter()
            .position(is_revealed_participle)
        {
            if let Some(rev_scan) = resolve_revealed_at(np_start_idx + rel_idx) {
                return rev_scan;
            }
        }
    }
    if tokens.get(end_clamped).is_some_and(is_deck_participle) {
        return from_bits(ZONE_DECK);
    }
    if np_start_idx > 0 {
        let mut p = np_start_idx;
        while p > 0
            && !tokens[p - 1].in_paren
            && (matches!(tokens[p - 1].tok, Token::Number(_) | Token::UpToKw)
                || tokens[p - 1].is_any_word(&[
                    "a",
                    "an",
                    "the",
                    "any",
                    "all",
                    "other",
                    "face-up",
                    "face-down",
                ]))
        {
            p -= 1;
        }
        if p > 0 {
            if is_deck_participle(&tokens[p - 1]) {
                return from_bits(ZONE_DECK);
            }
            if is_hand_participle(&tokens[p - 1]) {
                return from_bits(ZONE_HAND);
            }
            if is_revealed_participle(&tokens[p - 1]) {
                if let Some(rev_scan) = resolve_revealed_at(p - 1) {
                    return rev_scan;
                }
            }
        }
    }

    if has_post_np_among_them(tokens, end_clamped) {
        let among_bits =
            resolve_plural_among_them_source_bits(prefix_tokens, &tokens[..np_start_idx]);
        if among_bits != 0 {
            return from_bits(among_bits);
        }
    }

    if has_post_np_from_or_in_it(tokens, end_clamped) {
        let it_zone_scan =
            resolve_singular_zone_it_antecedent_bits(prefix_tokens, &tokens[..np_start_idx]);
        if it_zone_scan.source_bits != 0 {
            return it_zone_scan;
        }
    }

    if has_drawn_or_excavated_copular_subject_before_np(tokens, np_start_idx) {
        return from_bits(ZONE_DECK);
    }

    if let Some(if_idx) = match_if_it_is_before_np(tokens, np_start_idx) {
        let it_bits = resolve_singular_it_antecedent_source_bits(prefix_tokens, &tokens[..if_idx]);
        if it_bits != 0 {
            return from_bits(it_bits);
        }
    }

    if np_start_idx > 0
        && !tokens[np_start_idx - 1].is_any_word(&["to", "into", "as", "with", "than", "for", "by"])
    {
        if let Some((verb_idx, verb)) = find_governing_verb_before_np(tokens, np_start_idx) {
            let between = &tokens[verb_idx + 1..np_start_idx];
            let has_non_object_prep = between.iter().any(|t| {
                !t.in_paren
                    && t.is_any_word(&[
                        "for", "equal", "than", "as", "to", "into", "without", "based", "by",
                    ])
            });
            let has_uncoordinated_intervening_head = between
                .iter()
                .rposition(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)))
                .is_some_and(|last_h| {
                    let tail = &between[last_h + 1..];
                    let has_coord = tail.iter().any(|t| {
                        !t.in_paren
                            && matches!(t.tok, Token::Or | Token::And | Token::AndOr | Token::Slash)
                    });
                    !has_coord
                        || !tail.iter().all(|t| {
                            t.in_paren
                                || matches!(
                                    t.tok,
                                    Token::Comma
                                        | Token::Or
                                        | Token::And
                                        | Token::AndOr
                                        | Token::Slash
                                        | Token::Number(_)
                                        | Token::UpToKw
                                )
                                || t.is_any_word(&[
                                    "a",
                                    "an",
                                    "the",
                                    "any",
                                    "all",
                                    "other",
                                    "face-up",
                                    "face-down",
                                    "excavated",
                                    "drawn",
                                    "revealed",
                                ])
                        })
                });
            if !has_non_object_prep && !has_uncoordinated_intervening_head {
                if matches!(verb, ActionVerbToken::Excavate | ActionVerbToken::Draw)
                    && !between
                        .iter()
                        .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
                {
                    return from_bits(ZONE_DECK);
                }
                let is_active_hand_verb = (verb == ActionVerbToken::Discard
                    && is_active_discard_verb_at(tokens, verb_idx))
                    || (verb == ActionVerbToken::NormalSummon
                        && is_pure_active_normal_or_tribute_summon(tokens, verb_idx));
                if is_active_hand_verb {
                    return from_bits(ZONE_HAND);
                }
                let no_between_zone = !between
                    .iter()
                    .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)));
                if no_between_zone && is_active_past_verb_at(tokens, verb_idx) {
                    if verb == ActionVerbToken::Add
                        && tokens[verb_idx].slice.eq_ignore_ascii_case("added")
                    {
                        let post_scan = scan_post_np_zones(tokens, np_start_idx, end_clamped);
                        let pre_scan = scan_pre_np_verb_zones(tokens, np_start_idx);
                        let has_extra_dest =
                            ((post_scan.dest_bits | pre_scan.dest_bits) & ZONE_EXTRA) != 0;
                        if !has_extra_dest
                            && !preceding_add_targets_only_extra_deck(
                                prefix_tokens,
                                &tokens[..verb_idx],
                            )
                        {
                            return from_bits(ZONE_HAND);
                        }
                    } else if verb == ActionVerbToken::Reveal
                        && tokens[verb_idx].slice.eq_ignore_ascii_case("revealed")
                    {
                        if let Some(rev_scan) = resolve_revealed_at(verb_idx) {
                            return rev_scan;
                        }
                    }
                }
            }
        }
    }
    ZoneScanBits::default()
}

fn is_np_pre_semicolon_cost_to_hand(
    tokens: &[SpannedToken<'_>],
    np_start_idx: usize,
    np_end_idx: usize,
    dest_bits: u8,
    is_pre_semicolon_clause: bool,
) -> bool {
    let is_explicit_main_deck_dest =
        (dest_bits & ZONE_MAIN_DECK) != 0 && (dest_bits & !(ZONE_MAIN_DECK | ZONE_HAND)) == 0;
    if dest_bits != ZONE_HAND && !is_explicit_main_deck_dest {
        return false;
    }
    if np_start_idx > 0
        && tokens[np_start_idx - 1].is_any_word(&["to", "into", "as", "with", "than", "for", "by"])
    {
        return false;
    }
    let Some((verb_idx, verb)) = find_governing_verb_before_np(tokens, np_start_idx) else {
        return false;
    };
    let valid_verb = matches!(
        verb,
        ActionVerbToken::Return
            | ActionVerbToken::Add
            | ActionVerbToken::Place
            | ActionVerbToken::Send
    ) || (is_explicit_main_deck_dest && verb == ActionVerbToken::Shuffle);
    if !valid_verb {
        return false;
    }
    let between = &tokens[verb_idx + 1..np_start_idx];
    let is_allowed_dest_prep = |b_idx: usize| -> bool {
        let mut cur = b_idx + 1;
        while let Some(ft) = between.get(cur) {
            if !ft.in_paren && (is_zone_filler_word(ft) || ft.slice.eq_ignore_ascii_case("its")) {
                cur += 1;
            } else {
                break;
            }
        }
        between.get(cur).is_some_and(|zt| {
            !zt.in_paren
                && (zt.tok == Token::Zone(DuelZone::Hand)
                    || (zt.tok == Token::Zone(DuelZone::Deck)
                        && (starts_with_ignore_ascii_case(zt.slice, "main")
                            || is_explicit_main_deck_dest)))
        })
    };
    let has_non_object_prep = between.iter().enumerate().any(|(b_idx, t)| {
        !t.in_paren
            && (t.is_any_word(&["for", "equal", "than", "as", "without", "based", "by"])
                || (t.is_any_word(&["to", "into"]) && !is_allowed_dest_prep(b_idx)))
    });
    let has_uncoordinated_intervening_head = between
        .iter()
        .rposition(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)))
        .is_some_and(|last_h| {
            let tail = &between[last_h + 1..];
            let has_coord = tail.iter().any(|t| {
                !t.in_paren && matches!(t.tok, Token::Or | Token::And | Token::AndOr | Token::Slash)
            });
            !has_coord
                || !tail.iter().all(|t| {
                    t.in_paren
                        || matches!(
                            t.tok,
                            Token::Comma
                                | Token::Or
                                | Token::And
                                | Token::AndOr
                                | Token::Slash
                                | Token::Number(_)
                                | Token::UpToKw
                        )
                        || t.is_any_word(&[
                            "a",
                            "an",
                            "the",
                            "any",
                            "all",
                            "other",
                            "face-up",
                            "face-down",
                            "excavated",
                            "drawn",
                        ])
                })
        });
    if has_non_object_prep || has_uncoordinated_intervening_head {
        return false;
    }
    if is_explicit_main_deck_dest {
        return true;
    }
    // Check either pre-semicolon cost clause OR `"by returning/placing ... to the hand"` summon/cost procedure
    let is_by_gerund = verb_idx > 0
        && tokens[verb_idx - 1].slice.eq_ignore_ascii_case("by")
        && ends_with_ignore_ascii_case(tokens[verb_idx].slice, "ing");
    if is_pre_semicolon_clause || is_by_gerund {
        return true;
    }
    for t in &tokens[np_end_idx.min(tokens.len())..] {
        if !t.in_paren {
            match t.tok {
                Token::Semicolon => return true,
                Token::Period | Token::Colon => return false,
                _ => {}
            }
        }
    }
    false
}

fn infer_non_np_quote_zone_scope_with_prefix(
    tokens: &[SpannedToken<'_>],
    quote_span: Span,
    is_pre_semicolon_clause: bool,
    sentence_prefix: &str,
) -> (DeckZoneScope, bool, bool, u8) {
    let clause_prefix_str = same_sentence_prefix_slice(sentence_prefix);
    let prefix_tokens = if clause_prefix_str.is_empty() {
        Vec::new()
    } else {
        tokenize_psct(clause_prefix_str)
    };
    let q_idx = tokens
        .iter()
        .position(|t| t.span.start >= quote_span.start)
        .unwrap_or(0);
    let q_end_idx = tokens
        .iter()
        .position(|t| t.span.start >= quote_span.end)
        .unwrap_or(tokens.len());

    // If inside `(...)` (e.g. Draco Awakening `66092596`: `add 1 monster from your Deck to your hand ("True Draco", ...)`),
    // locate the enclosing `(` and inspect the clause's head NP / pre-paren zone phrase.
    if tokens.get(q_idx).is_some_and(|t| t.in_paren) {
        if let Some(lparen_idx) = (0..q_idx)
            .rev()
            .find(|&k| !tokens[k].in_paren && tokens[k].tok == Token::LParen)
        {
            let rparen_end = tokens[q_end_idx..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::RParen)
                .map(|rel| q_end_idx + rel + 1)
                .unwrap_or(tokens.len());
            let mut bits = scan_post_np_zones(tokens, lparen_idx, rparen_end);
            let verb_start = find_governing_verb_before_np(tokens, lparen_idx)
                .map(|(v_idx, _)| v_idx)
                .unwrap_or(0);
            let head_idx = (verb_start..lparen_idx)
                .rev()
                .find(|&k| !tokens[k].in_paren && matches!(tokens[k].tok, Token::HeadCategory(_)));
            if bits.source_bits == 0 {
                // Scan backwards before `(` up to the enclosing head category (e.g. `1 monster` in `add 1 monster from your Deck to your hand ("True Draco", ...)`)
                let scan_from = head_idx.map(|h| h + 1).unwrap_or(verb_start);
                bits = scan_post_np_zones(&tokens[..lparen_idx], verb_start, scan_from);
            }
            let cost_to_hand = is_np_pre_semicolon_cost_to_hand(
                tokens,
                head_idx.unwrap_or(lparen_idx),
                rparen_end,
                bits.dest_bits,
                is_pre_semicolon_clause,
            );
            return (
                bits.to_scope(cost_to_hand),
                bits.source_bits != 0
                    || bits.post_origin.is_some()
                    || bits.normal_or_tribute_summoned
                    || bits.summon_subtype_mask != 0
                    || cost_to_hand,
                cost_to_hand,
                bits.summon_subtype_mask,
            );
        }
    }

    let mut bits = scan_post_np_zones(tokens, q_idx, q_end_idx);
    if has_prenominal_banished_modifier(tokens, q_idx, q_end_idx) {
        bits.add_other_source();
    }
    if has_prenominal_pure_normal_or_tribute_summon(tokens, q_idx, q_end_idx) {
        bits.normal_or_tribute_summoned = true;
    }
    bits.summon_subtype_mask |= prenominal_pure_summon_subtype_mask(tokens, q_idx, q_end_idx);
    bits.summon_subtype_mask |= infer_active_summon_subtype_mask_for_np(tokens, q_idx);
    if bits.source_bits == 0 || bits.dest_bits == 0 {
        let pre = scan_pre_np_verb_zones(tokens, q_idx);
        if bits.source_bits == 0 {
            bits.source_bits = pre.source_bits;
            bits.only_pendulum_zone = pre.only_pendulum_zone;
            bits.face_up_extra |= pre.face_up_extra;
            bits.face_down_extra |= pre.face_down_extra;
        }
        if bits.dest_bits == 0 {
            bits.dest_bits = pre.dest_bits;
        }
    }
    if bits.source_bits == 0 {
        bits = bits.merge(infer_implicit_verb_or_modifier_source_with_prefix(
            tokens,
            q_idx,
            q_end_idx,
            &prefix_tokens,
        ));
    }
    if bits.source_bits == 0 && q_idx >= 3 {
        if let Some(that_pos) = (1..q_idx).rev().find(|&k| {
            !tokens[k].in_paren
                && tokens[k].tok == Token::That
                && tokens
                    .get(k + 1)
                    .is_some_and(|nt| nt.is_any_word(&["is", "are", "was", "were"]))
                && !tokens.get(k + 2).is_some_and(is_negation_token)
        }) {
            let between_that_and_quote = &tokens[that_pos + 2..q_idx];
            let only_appositive_list = between_that_and_quote.iter().all(|t| {
                t.in_paren
                    || matches!(
                        t.tok,
                        Token::Quoted
                            | Token::HeadCategory(_)
                            | Token::SubType(_)
                            | Token::Comma
                            | Token::Or
                            | Token::And
                            | Token::AndOr
                    )
                    || t.is_any_word(&["a", "an"])
            });
            if only_appositive_list {
                if let Some(head_pos) = (0..that_pos).rev().find(|&k| {
                    !tokens[k].in_paren && matches!(tokens[k].tok, Token::HeadCategory(_))
                }) {
                    let head_bits = scan_post_np_zones(&tokens[..that_pos], head_pos, head_pos + 1);
                    bits.source_bits = head_bits.source_bits;
                    bits.face_up_extra |= head_bits.face_up_extra;
                    bits.face_down_extra |= head_bits.face_down_extra;
                }
            }
        }
    }
    let obj_idx = if q_idx > 0
        && tokens
            .get(q_idx)
            .is_some_and(|t| t.unquoted_inner().trim().eq_ignore_ascii_case("fur hire"))
        && matches!(tokens[q_idx - 1].tok, Token::HeadCategory(_))
    {
        q_idx - 1
    } else {
        q_idx
    };
    let cost_to_hand = is_np_pre_semicolon_cost_to_hand(
        tokens,
        obj_idx,
        q_end_idx,
        bits.dest_bits,
        is_pre_semicolon_clause,
    );
    (
        bits.to_scope(cost_to_hand),
        bits.source_bits != 0
            || bits.post_origin.is_some()
            || bits.normal_or_tribute_summoned
            || bits.summon_subtype_mask != 0
            || cost_to_hand,
        cost_to_hand,
        bits.summon_subtype_mask,
    )
}

pub fn apply_zone_scope_and_dest_to_query(
    query: CardQuery,
    scope: DeckZoneScope,
    is_cost_to_hand: bool,
    index: Option<&CardIndex>,
) -> CardQuery {
    let scoped = apply_zone_scope_to_query(query, scope, index);
    if is_cost_to_hand && scope == DeckZoneScope::FaceUpExtraDeckOnly {
        apply_zone_scope_to_query(scoped, DeckZoneScope::MainDeckOnly, index)
    } else {
        scoped
    }
}

/// Applies `scope` (`MainDeckOnly`, `ExtraDeckOnly`, `FaceUpExtraDeckOnly`, `FaceDownExtraDeckOnly`)
/// to an extracted or inline `CardQuery`, including Master Rule Pendulum fallback for `ExtraDeckOnly`.
pub fn apply_zone_scope_to_query(
    query: CardQuery,
    scope: DeckZoneScope,
    index: Option<&CardIndex>,
) -> CardQuery {
    if scope == DeckZoneScope::Any {
        return query;
    }
    let scoped = match query {
        CardQuery::Category(cat) => match scope {
            DeckZoneScope::MainDeckOnly => {
                if category_implies_main_deck(cat) {
                    CardQuery::Category(cat)
                } else if cat == CardCategoryFilter::Monster {
                    CardQuery::Category(CardCategoryFilter::MainDeckMonster)
                } else {
                    CardQuery::And(vec![
                        CardQuery::Category(cat),
                        CardQuery::Category(CardCategoryFilter::MainDeckMonster),
                    ])
                }
            }
            DeckZoneScope::ExtraDeckOnly => {
                if category_capable_of_extra_deck(cat) {
                    CardQuery::Category(cat)
                } else if cat == CardCategoryFilter::Monster {
                    CardQuery::Category(CardCategoryFilter::ExtraDeckMonster)
                } else {
                    CardQuery::And(vec![
                        CardQuery::Category(cat),
                        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster),
                    ])
                }
            }
            DeckZoneScope::FaceDownExtraDeckOnly => {
                if category_implies_extra_deck(cat) {
                    CardQuery::Category(cat)
                } else if cat == CardCategoryFilter::Monster {
                    CardQuery::Category(CardCategoryFilter::ExtraDeckMonster)
                } else {
                    CardQuery::And(vec![
                        CardQuery::Category(cat),
                        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster),
                    ])
                }
            }
            DeckZoneScope::FaceUpExtraDeckOnly => {
                if cat == CardCategoryFilter::Monster {
                    CardQuery::Category(CardCategoryFilter::PendulumMonster)
                } else if cat == CardCategoryFilter::PendulumMonster {
                    CardQuery::Category(cat)
                } else {
                    CardQuery::And(vec![
                        CardQuery::Category(cat),
                        CardQuery::Category(CardCategoryFilter::PendulumMonster),
                    ])
                }
            }
            DeckZoneScope::Any => CardQuery::Category(cat),
        },
        CardQuery::And(mut items) => {
            let has_cat = items.iter().any(|c| matches!(c, CardQuery::Category(_)));
            let has_or_cat = !has_cat
                && items.iter().any(|c| {
                    matches!(
                        c,
                        CardQuery::Or(sub)
                            if !sub.is_empty()
                                && sub.iter().all(|s| {
                                    matches!(s, CardQuery::Category(_))
                                        || matches!(
                                            s,
                                            CardQuery::And(inner)
                                                if inner.iter().any(|ic| matches!(ic, CardQuery::Category(_)))
                                        )
                                })
                    )
                });
            if has_cat {
                let already_satisfies = match scope {
                    DeckZoneScope::MainDeckOnly => items.iter().any(|it| {
                        matches!(it, CardQuery::Category(c) if category_implies_main_deck(*c))
                    }),
                    DeckZoneScope::ExtraDeckOnly => items.iter().any(|it| {
                        matches!(it, CardQuery::Category(c) if category_capable_of_extra_deck(*c))
                    }),
                    DeckZoneScope::FaceDownExtraDeckOnly => items.iter().any(|it| {
                        matches!(it, CardQuery::Category(c) if category_implies_extra_deck(*c))
                    }),
                    DeckZoneScope::FaceUpExtraDeckOnly => items.iter().any(|it| {
                        matches!(it, CardQuery::Category(CardCategoryFilter::PendulumMonster))
                    }),
                    DeckZoneScope::Any => true,
                };
                if already_satisfies {
                    return fallback_extra_deck_only_to_pendulum(
                        CardQuery::And(items),
                        scope,
                        index,
                    )
                    .0;
                }
                let mut extra_guard = None;
                for item in &mut items {
                    if let CardQuery::Category(cat) = *item {
                        match scope {
                            DeckZoneScope::MainDeckOnly => {
                                if cat == CardCategoryFilter::Monster {
                                    *item =
                                        CardQuery::Category(CardCategoryFilter::MainDeckMonster);
                                } else if !category_implies_main_deck(cat) {
                                    extra_guard = Some(CardCategoryFilter::MainDeckMonster);
                                }
                            }
                            DeckZoneScope::ExtraDeckOnly => {
                                if cat == CardCategoryFilter::Monster {
                                    *item =
                                        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster);
                                } else if !category_capable_of_extra_deck(cat) {
                                    extra_guard = Some(CardCategoryFilter::ExtraDeckMonster);
                                }
                            }
                            DeckZoneScope::FaceDownExtraDeckOnly => {
                                if cat == CardCategoryFilter::Monster {
                                    *item =
                                        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster);
                                } else if !category_implies_extra_deck(cat) {
                                    extra_guard = Some(CardCategoryFilter::ExtraDeckMonster);
                                }
                            }
                            DeckZoneScope::FaceUpExtraDeckOnly => {
                                if cat == CardCategoryFilter::Monster {
                                    *item =
                                        CardQuery::Category(CardCategoryFilter::PendulumMonster);
                                } else if cat != CardCategoryFilter::PendulumMonster {
                                    extra_guard = Some(CardCategoryFilter::PendulumMonster);
                                }
                            }
                            DeckZoneScope::Any => {}
                        }
                    }
                }
                if let Some(g) = extra_guard {
                    if !items.contains(&CardQuery::Category(g)) {
                        items.push(CardQuery::Category(g));
                    }
                }
                CardQuery::And(items)
            } else if has_or_cat {
                for item in &mut items {
                    if matches!(item, CardQuery::Or(_)) {
                        let prev = std::mem::replace(
                            item,
                            CardQuery::Category(CardCategoryFilter::Monster),
                        );
                        *item = apply_zone_scope_to_query(prev, scope, index);
                    }
                }
                CardQuery::And(items)
            } else {
                let guard = match scope {
                    DeckZoneScope::MainDeckOnly => CardCategoryFilter::MainDeckCard,
                    DeckZoneScope::ExtraDeckOnly | DeckZoneScope::FaceDownExtraDeckOnly => {
                        CardCategoryFilter::ExtraDeckMonster
                    }
                    DeckZoneScope::FaceUpExtraDeckOnly => CardCategoryFilter::PendulumMonster,
                    DeckZoneScope::Any => return CardQuery::And(items),
                };
                items.push(CardQuery::Category(guard));
                CardQuery::And(items)
            }
        }
        CardQuery::Or(branches) => CardQuery::Or(
            branches
                .into_iter()
                .map(|b| apply_zone_scope_to_query(b, scope, index))
                .collect(),
        ),
        CardQuery::Except(base, ex) => {
            CardQuery::Except(Box::new(apply_zone_scope_to_query(*base, scope, index)), ex)
        }
        other => {
            let guard = match scope {
                DeckZoneScope::MainDeckOnly => CardCategoryFilter::MainDeckCard,
                DeckZoneScope::ExtraDeckOnly | DeckZoneScope::FaceDownExtraDeckOnly => {
                    CardCategoryFilter::ExtraDeckMonster
                }
                DeckZoneScope::FaceUpExtraDeckOnly => CardCategoryFilter::PendulumMonster,
                DeckZoneScope::Any => return other,
            };
            CardQuery::And(vec![other, CardQuery::Category(guard)])
        }
    };
    fallback_extra_deck_only_to_pendulum(scoped, scope, index).0
}

fn same_sentence_prefix_slice(sentence_prefix: &str) -> &str {
    let trimmed = sentence_prefix.trim_end();
    if trimmed.is_empty() {
        return "";
    }
    let mut tail_seg = "";
    let mut bullet_intro_seg = "";
    for_each_quote_aware_sentence_segment(trimmed, |seg_start, seg_end, delim| {
        let seg = &trimmed[seg_start..seg_end];
        if delim.is_none() {
            tail_seg = seg;
        } else {
            tail_seg = "";
            if has_bullet_intro_marker(seg) {
                bullet_intro_seg = seg;
            } else {
                bullet_intro_seg = "";
            }
        }
        false
    });
    if tail_seg.is_empty() && !bullet_intro_seg.is_empty() {
        tail_seg = bullet_intro_seg;
    }
    if let Some(bullet_idx) = tail_seg.rfind('●') {
        tail_seg = &tail_seg[bullet_idx + '●'.len_utf8()..];
    }
    let mut after_bullet_intro = tail_seg;
    for_each_quote_aware_clause_segment(tail_seg, |seg_start, seg_end, delim| {
        if delim == Some(':') && has_bullet_intro_marker(&tail_seg[seg_start..seg_end]) {
            after_bullet_intro = &tail_seg[(seg_end + 1).min(tail_seg.len())..];
        }
        false
    });
    after_bullet_intro.trim()
}

fn has_closing_instead_in_subclause(tokens: &[SpannedToken<'_>], start: usize) -> bool {
    for t in &tokens[start.min(tokens.len())..] {
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon
                | Token::Semicolon
                | Token::Period
                | Token::Conjunction(_)
                | Token::YouCanOnly
        ) {
            break;
        }
        if t.slice.eq_ignore_ascii_case("instead") {
            return true;
        }
    }
    false
}

fn is_anaphoric_backref_np(tokens: &[SpannedToken<'_>], np_start_idx: usize) -> bool {
    let mut det_idx = np_start_idx;
    while det_idx > 0
        && !tokens[det_idx - 1].in_paren
        && tokens[det_idx - 1].is_any_word(&["other", "face-up", "face-down"])
    {
        det_idx -= 1;
    }
    if det_idx == 0 || tokens[det_idx - 1].in_paren {
        return false;
    }
    let det = &tokens[det_idx - 1];
    let is_def_det = det.tok == Token::That || det.is_any_word(&["that", "the", "those"]);
    if !is_def_det {
        return false;
    }
    if det_idx >= 2
        && !tokens[det_idx - 2].in_paren
        && tokens[det_idx - 2].is_any_word(&["as", "than"])
    {
        return false;
    }
    true
}

fn np_item_matches_antecedent(item: &NPItem<'_>, ante: &ParsedRequirementNP<'_>) -> Option<bool> {
    match item {
        NPItem::Quoted(name, _) => Some(
            ante.items
                .iter()
                .any(|ai| matches!(ai, NPItem::Quoted(an, _) if an.eq_ignore_ascii_case(name))),
        ),
        NPItem::Race(r) => Some(
            ante.items
                .iter()
                .any(|ai| matches!(ai, NPItem::Race(ar) if ar == r)),
        ),
        NPItem::Attr(a) => Some(
            ante.items
                .iter()
                .any(|ai| matches!(ai, NPItem::Attr(aa) if aa == a)),
        ),
        NPItem::SubType(st) => Some(
            ante.items
                .iter()
                .any(|ai| matches!(ai, NPItem::SubType(ast) if ast == st)),
        ),
        NPItem::Level(lv) => Some(
            ante.items
                .iter()
                .any(|ai| matches!(ai, NPItem::Level(alv) if alv == lv)),
        ),
        _ => None,
    }
}

fn try_inherit_anaphoric_scope<'a>(
    curr: &mut ParsedRequirementNP<'a>,
    prefix_nps: &[ParsedRequirementNP<'_>],
    local_nps: &[ParsedRequirementNP<'a>],
) {
    let heads_compatible = |ante_head: HeadCategory, curr_head: HeadCategory| {
        ante_head == curr_head || curr_head == HeadCategory::Card || ante_head == HeadCategory::Card
    };
    let mut saw_key = false;
    let mut agreed_scope: Option<DeckZoneScope> = None;
    let mut matched_single_local_idx: Option<usize> = None;
    let mut matched_multiple_sources = false;

    for item in &curr.items {
        if np_item_matches_antecedent(item, curr).is_none() {
            continue;
        }
        saw_key = true;
        let local_hit = local_nps.iter().enumerate().rev().find(|(_, a)| {
            heads_compatible(a.head_cat, curr.head_cat)
                && np_item_matches_antecedent(item, a) == Some(true)
        });
        let (hit_scope, local_idx_opt) = if let Some((li, la)) = local_hit {
            (la.zone_scope, Some(li))
        } else if let Some(pa) = prefix_nps.iter().rev().find(|a| {
            heads_compatible(a.head_cat, curr.head_cat)
                && np_item_matches_antecedent(item, a) == Some(true)
        }) {
            (pa.zone_scope, None)
        } else {
            return;
        };

        if hit_scope == DeckZoneScope::Any {
            return;
        }
        match agreed_scope {
            None => agreed_scope = Some(hit_scope),
            Some(prev) if prev != hit_scope => return,
            _ => {}
        }
        match (matched_single_local_idx, local_idx_opt) {
            (_, None) => {
                matched_multiple_sources = true;
            }
            (None, Some(li)) if !matched_multiple_sources => {
                matched_single_local_idx = Some(li);
            }
            (Some(prev_li), Some(li)) if prev_li != li => {
                matched_multiple_sources = true;
                matched_single_local_idx = None;
            }
            _ => {}
        }
    }

    if saw_key {
        if let Some(sc) = agreed_scope {
            curr.zone_scope = sc;
            if curr.except_names.is_empty() && !matched_multiple_sources {
                if let Some(li) = matched_single_local_idx {
                    if !local_nps[li].except_names.is_empty() {
                        curr.except_names = local_nps[li].except_names.clone();
                    }
                }
            }
        }
    }
}

/// Scans `tokens` for all `ParsedRequirementNP` spans using `winnow` and attaches `DeckZoneScope`.
pub(crate) fn scan_clause_nps<'a>(tokens: &[SpannedToken<'a>]) -> Vec<ParsedRequirementNP<'a>> {
    scan_clause_nps_with_sentence_context(tokens, "", false)
}

pub(crate) fn scan_clause_nps_with_context<'a>(
    tokens: &[SpannedToken<'a>],
    is_pre_semicolon_clause: bool,
) -> Vec<ParsedRequirementNP<'a>> {
    scan_clause_nps_with_sentence_context(tokens, "", is_pre_semicolon_clause)
}

pub(crate) fn scan_clause_nps_with_sentence_context<'a>(
    tokens: &[SpannedToken<'a>],
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
) -> Vec<ParsedRequirementNP<'a>> {
    let sent_prefix_str = same_sentence_prefix_slice(sentence_prefix);
    if sent_prefix_str.is_empty() {
        return scan_clause_nps_inner(tokens, &[], &[], is_pre_semicolon_clause);
    }
    let full_prefix_tokens = tokenize_psct(sent_prefix_str);
    let mut seg_token_vecs: Vec<(Vec<SpannedToken<'_>>, bool)> = Vec::new();
    for_each_quote_aware_clause_segment(sent_prefix_str, |seg_start, seg_end, delim| {
        let seg = sent_prefix_str[seg_start..seg_end].trim();
        if !seg.is_empty() {
            let seg_is_pre_semi = match delim {
                Some(';') => true,
                Some(_) => false,
                None => is_pre_semicolon_clause,
            };
            seg_token_vecs.push((tokenize_psct(seg), seg_is_pre_semi));
        }
        false
    });
    let mut prefix_nps: Vec<ParsedRequirementNP<'_>> = Vec::new();
    let mut prior_prefix_tokens: Vec<SpannedToken<'_>> = Vec::new();
    for (seg_idx, (seg_toks, seg_is_pre_semi)) in seg_token_vecs.iter().enumerate() {
        let seg_nps = scan_clause_nps_inner(
            seg_toks,
            &prior_prefix_tokens,
            &prefix_nps,
            *seg_is_pre_semi,
        );
        prefix_nps.extend(seg_nps);
        if seg_idx + 1 < seg_token_vecs.len() {
            prior_prefix_tokens.extend_from_slice(seg_toks);
        }
    }
    scan_clause_nps_inner(
        tokens,
        &full_prefix_tokens,
        &prefix_nps,
        is_pre_semicolon_clause,
    )
}

fn scan_clause_nps_inner<'a>(
    tokens: &[SpannedToken<'a>],
    prefix_tokens: &[SpannedToken<'_>],
    prefix_nps: &[ParsedRequirementNP<'_>],
    is_pre_semicolon_clause: bool,
) -> Vec<ParsedRequirementNP<'a>> {
    let mut raw_nps: Vec<(usize, usize, Option<DeckZoneScope>, ParsedRequirementNP<'a>)> =
        Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        // Also scan appositive parenthesized requirement lists like
        // `(1 Level 8 or higher Tuner and 1 non-Tuner Synchro Monster)` or `(1 Psychic-Type Tuner and 1 Psychic-Type non-Tuner)`
        if !tokens[i].in_paren && tokens[i].tok == Token::LParen {
            if let Some(rparen_rel) = tokens[i + 1..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::RParen)
            {
                let rparen_abs = i + 1 + rparen_rel;
                let inner = &tokens[i + 1..rparen_abs];
                let preceded_by_as = i > 0 && tokens[i - 1].slice.eq_ignore_ascii_case("as");
                let has_head_cat = inner
                    .iter()
                    .any(|t| matches!(t.tok, Token::HeadCategory(_)));
                let has_constraining_modifier = inner.iter().any(|t| {
                    matches!(
                        t.tok,
                        Token::LevelRankLinkKw(_)
                            | Token::LinkRating(_)
                            | Token::Attribute(_)
                            | Token::NonAttribute(_)
                            | Token::Race(_)
                            | Token::NonRace(_)
                            | Token::SubType(_)
                            | Token::NonSubType(_)
                            | Token::NonExtraDeck
                            | Token::Quoted
                    ) || classify_deck_origin_token(t).is_some()
                });
                let has_sentence_punct_or_stat_block = inner.iter().any(|t| {
                    matches!(
                        t.tok,
                        Token::Period | Token::Colon | Token::Semicolon | Token::StatKw(_)
                    )
                });
                let starts_with_req_count = inner
                    .first()
                    .is_some_and(|first| matches!(first.tok, Token::Number(1..=4) | Token::UpToKw));
                if !preceded_by_as
                    && has_head_cat
                    && has_constraining_modifier
                    && !has_sentence_punct_or_stat_block
                    && starts_with_req_count
                {
                    let enclosing_scope = raw_nps
                        .last()
                        .map(|&(s_idx, e_idx, _, _)| {
                            let bits = scan_post_np_zones(tokens, s_idx, e_idx);
                            bits.to_scope(false)
                        })
                        .filter(|&sc| sc != DeckZoneScope::Any)
                        .or_else(|| {
                            let post_paren = scan_post_np_zones(tokens, i, rparen_abs + 1);
                            let sc = post_paren.to_scope(false);
                            (sc != DeckZoneScope::Any).then_some(sc)
                        });

                    let unparen_inner: Vec<SpannedToken<'a>> = inner
                        .iter()
                        .copied()
                        .map(|mut t| {
                            t.in_paren = false;
                            t
                        })
                        .collect();
                    for mut inner_np in scan_clause_nps_with_context(&unparen_inner, false) {
                        if inner_np.zone_scope == DeckZoneScope::Any {
                            if let Some(enc_sc) = enclosing_scope {
                                inner_np.zone_scope = enc_sc;
                            }
                        }
                        raw_nps.push((i, rparen_abs + 1, Some(inner_np.zone_scope), inner_np));
                    }
                }
                i += rparen_rel + 2;
                continue;
            }
        }
        // Do not start an NP at a quote or modifier that is preceded by `mentions` or `except`
        if is_excluded_start_in_tokens(tokens, i) {
            i += 1;
            continue;
        }
        let mut slice = &tokens[i..];
        if let Ok(np) = parse_card_requirement_np.parse_next(&mut slice) {
            let consumed = tokens.len() - i - slice.len();
            let np_end_idx = tokens[i..]
                .iter()
                .position(|t| t.span.start >= np.span.end)
                .map(|rel| i + rel)
                .unwrap_or(tokens.len());
            raw_nps.push((i, np_end_idx, None, np));
            i += consumed.max(1);
        } else {
            i += 1;
        }
    }

    // Compute direct post-NP / mid-NP zone scans + pre-NP / implicit verb zone scans,
    // then propagate shared zones backwards and forwards across purely conjoined NPs.
    let mut scans: Vec<ZoneScanBits> = raw_nps
        .iter()
        .map(|&(s_idx, e_idx, preset, ref np)| match preset {
            Some(_) => ZoneScanBits::default(),
            None => {
                let mut b = np
                    .mid_zone_bits
                    .merge(scan_post_np_zones(tokens, s_idx, e_idx));
                if has_prenominal_banished_modifier(tokens, s_idx, e_idx) {
                    b.add_other_source();
                }
                b.summon_subtype_mask |= infer_active_summon_subtype_mask_for_np(tokens, s_idx);
                if b.source_bits == 0 || b.dest_bits == 0 {
                    let pre = scan_pre_np_verb_zones(tokens, s_idx);
                    if b.source_bits == 0 {
                        b.source_bits = pre.source_bits;
                        b.only_pendulum_zone = pre.only_pendulum_zone;
                        b.face_up_extra |= pre.face_up_extra;
                        b.face_down_extra |= pre.face_down_extra;
                    }
                    if b.dest_bits == 0 {
                        b.dest_bits = pre.dest_bits;
                    }
                }
                if b.source_bits == 0 {
                    b = b.merge(infer_implicit_verb_or_modifier_source_with_prefix(
                        tokens,
                        s_idx,
                        e_idx,
                        prefix_tokens,
                    ));
                }
                b
            }
        })
        .collect();

    let is_purely_conjoined_np_pair = |left_end: usize,
                                       right_start: usize,
                                       right_end: usize|
     -> bool {
        let mut right_core_start = right_start;
        while right_core_start < right_end
            && !tokens[right_core_start].in_paren
            && matches!(
                tokens[right_core_start].tok,
                Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
            )
        {
            right_core_start += 1;
        }
        let mut eff_end = left_end;
        loop {
            if eff_end < right_core_start {
                if let Some(after_ex) =
                    try_skip_except_or_self_clause(&tokens[..right_core_start], eff_end)
                {
                    eff_end = after_ex;
                    continue;
                }
            }
            if let Some(after_sum) = try_skip_summonability_that_clause(tokens, eff_end) {
                if after_sum <= right_core_start {
                    eff_end = after_sum;
                    continue;
                }
            }
            break;
        }
        if eff_end >= right_core_start {
            return false;
        }
        let is_np_lead_or_conn = |t: &SpannedToken<'_>| {
            !t.in_paren
                && (matches!(
                    t.tok,
                    Token::Comma
                        | Token::Or
                        | Token::And
                        | Token::AndOr
                        | Token::Slash
                        | Token::Number(_)
                        | Token::UpToKw
                ) || t.is_any_word(&[
                    "a",
                    "an",
                    "the",
                    "other",
                    "face-up",
                    "face-down",
                    "excavated",
                    "drawn",
                    "revealed",
                ]))
        };
        let mut conn_start = right_core_start;
        while conn_start > eff_end && is_np_lead_or_conn(&tokens[conn_start - 1]) {
            conn_start -= 1;
        }
        let has_coordinator = tokens[conn_start..right_core_start].iter().any(|t| {
            matches!(
                t.tok,
                Token::Comma | Token::Or | Token::And | Token::AndOr | Token::Slash
            )
        });
        if !has_coordinator {
            return false;
        }
        if eff_end == conn_start {
            return true;
        }
        let mut mod_idx = eff_end;
        if mod_idx < conn_start && !tokens[mod_idx].in_paren && tokens[mod_idx].tok == Token::Comma
        {
            mod_idx += 1;
        }
        if mod_idx >= conn_start
            || tokens[mod_idx].in_paren
            || !(tokens[mod_idx].tok == Token::With
                || tokens[mod_idx].slice.eq_ignore_ascii_case("whose"))
        {
            return false;
        }
        for k in (mod_idx + 1)..conn_start {
            let tk = &tokens[k];
            if tk.in_paren {
                continue;
            }
            if (matches!(tk.tok, Token::ActionVerb(_)) && !is_nominal_action_verb_at(tokens, k))
                || matches!(
                    tk.tok,
                    Token::Colon
                        | Token::Semicolon
                        | Token::Period
                        | Token::Conjunction(_)
                        | Token::YouCanOnly
                        | Token::Zone(_)
                )
                || is_clause_subject_transition(tokens, k)
                || (tk.tok == Token::SubType(SubTypeToken::Field)
                    && tk.slice.eq_ignore_ascii_case("field"))
                || tk.is_any_word(&[
                    "if",
                    "when",
                    "while",
                    "unless",
                    "until",
                    "during",
                    "after",
                    "before",
                    "instead",
                    "where",
                    "cannot",
                    "can't",
                    "control",
                    "controls",
                    "controlled",
                ])
            {
                return false;
            }
        }
        true
    };

    for idx in (0..raw_nps.len().saturating_sub(1)).rev() {
        if raw_nps[idx].2.is_some()
            || (scans[idx].source_bits != 0
                && scans[idx].dest_bits != 0
                && scans[idx].post_origin.is_some())
        {
            continue;
        }
        for j in (idx + 1)..raw_nps.len() {
            if raw_nps[j].2.is_some()
                || is_in_conditional_antecedent(tokens, raw_nps[idx].0)
                    != is_in_conditional_antecedent(tokens, raw_nps[j].0)
            {
                continue;
            }
            if (scans[j].source_bits != 0
                || scans[j].dest_bits != 0
                || scans[j].post_origin.is_some()
                || scans[j].normal_or_tribute_summoned
                || scans[j].summon_subtype_mask != 0)
                && is_purely_conjoined_np_pair(raw_nps[idx].1, raw_nps[j].0, raw_nps[j].1)
            {
                if scans[idx].source_bits == 0 && scans[j].source_bits != 0 {
                    scans[idx].source_bits = scans[j].source_bits;
                    scans[idx].only_pendulum_zone = scans[j].only_pendulum_zone;
                    scans[idx].face_up_extra = scans[j].face_up_extra;
                    scans[idx].face_down_extra = scans[j].face_down_extra;
                }
                if scans[idx].dest_bits == 0 && scans[j].dest_bits != 0 {
                    scans[idx].dest_bits = scans[j].dest_bits;
                }
                if scans[idx].post_origin.is_none() {
                    scans[idx].post_origin = scans[j].post_origin;
                }
                if scans[j].normal_or_tribute_summoned
                    && !has_prenominal_conflicting_summon_modifier(
                        tokens,
                        raw_nps[idx].0,
                        raw_nps[idx].1,
                    )
                {
                    scans[idx].normal_or_tribute_summoned = true;
                }
                if scans[idx].summon_subtype_mask == 0
                    && scans[j].summon_subtype_mask != 0
                    && !has_prenominal_conflicting_summon_modifier(
                        tokens,
                        raw_nps[idx].0,
                        raw_nps[idx].1,
                    )
                {
                    scans[idx].summon_subtype_mask = scans[j].summon_subtype_mask;
                }
                break;
            }
        }
    }

    for idx in 0..raw_nps.len().saturating_sub(1) {
        if raw_nps[idx].2.is_some()
            || raw_nps[idx + 1].2.is_some()
            || is_in_conditional_antecedent(tokens, raw_nps[idx].0)
                != is_in_conditional_antecedent(tokens, raw_nps[idx + 1].0)
        {
            continue;
        }
        if ((scans[idx + 1].source_bits == 0 && scans[idx].source_bits != 0)
            || (scans[idx + 1].dest_bits == 0 && scans[idx].dest_bits != 0)
            || (scans[idx + 1].post_origin.is_none() && scans[idx].post_origin.is_some())
            || (scans[idx + 1].summon_subtype_mask == 0 && scans[idx].summon_subtype_mask != 0))
            && is_purely_conjoined_np_pair(raw_nps[idx].1, raw_nps[idx + 1].0, raw_nps[idx + 1].1)
        {
            if scans[idx + 1].source_bits == 0 && scans[idx].source_bits != 0 {
                scans[idx + 1].source_bits = scans[idx].source_bits;
                scans[idx + 1].only_pendulum_zone = scans[idx].only_pendulum_zone;
                scans[idx + 1].face_up_extra = scans[idx].face_up_extra;
                scans[idx + 1].face_down_extra = scans[idx].face_down_extra;
            }
            if scans[idx + 1].dest_bits == 0 && scans[idx].dest_bits != 0 {
                scans[idx + 1].dest_bits = scans[idx].dest_bits;
            }
            if scans[idx + 1].post_origin.is_none() {
                scans[idx + 1].post_origin = scans[idx].post_origin;
            }
            if scans[idx + 1].summon_subtype_mask == 0
                && !has_prenominal_conflicting_summon_modifier(
                    tokens,
                    raw_nps[idx + 1].0,
                    raw_nps[idx + 1].1,
                )
            {
                scans[idx + 1].summon_subtype_mask = scans[idx].summon_subtype_mask;
            }
        }
    }

    let mut out: Vec<ParsedRequirementNP<'a>> = Vec::with_capacity(raw_nps.len());
    let mut out_bounds: Vec<(usize, usize, Option<ActionVerbToken>, bool)> =
        Vec::with_capacity(raw_nps.len());
    for ((s_idx, e_idx, preset, mut np), mut bits) in raw_nps.into_iter().zip(scans) {
        let gov_verb = find_governing_verb_before_np(tokens, s_idx).map(|(_, v)| v);
        if let Some(sc) = preset {
            np.zone_scope = sc;
            np.has_explicit_zone = sc != DeckZoneScope::Any;
            out.push(np);
            out_bounds.push((s_idx, e_idx, gov_verb, sc != DeckZoneScope::Any));
            continue;
        }
        if bits.source_bits == 0 && s_idx >= 3 {
            if let Some(that_pos) = (1..s_idx).rev().find(|&k| {
                !tokens[k].in_paren
                    && tokens[k].tok == Token::That
                    && tokens
                        .get(k + 1)
                        .is_some_and(|nt| nt.is_any_word(&["is", "are", "was", "were"]))
            }) {
                let between_that_and_np = &tokens[that_pos + 2..s_idx];
                let only_appositive_list = between_that_and_np.iter().all(|t| {
                    t.in_paren
                        || matches!(
                            t.tok,
                            Token::Quoted
                                | Token::HeadCategory(_)
                                | Token::SubType(_)
                                | Token::Comma
                                | Token::Or
                                | Token::And
                                | Token::AndOr
                        )
                        || t.is_any_word(&["a", "an"])
                });
                if only_appositive_list {
                    if let Some(head_pos) = (0..that_pos).rev().find(|&k| {
                        !tokens[k].in_paren && matches!(tokens[k].tok, Token::HeadCategory(_))
                    }) {
                        let head_bits =
                            scan_post_np_zones(&tokens[..that_pos], head_pos, head_pos + 1);
                        bits.source_bits = head_bits.source_bits;
                        bits.only_pendulum_zone = head_bits.only_pendulum_zone;
                        bits.face_up_extra |= head_bits.face_up_extra;
                        bits.face_down_extra |= head_bits.face_down_extra;
                    }
                }
            }
        }
        let has_inheritable_zone = bits.source_bits != 0
            || bits.post_origin.is_some()
            || bits.normal_or_tribute_summoned
            || bits.summon_subtype_mask != 0;
        if has_prenominal_pure_normal_or_tribute_summon(tokens, s_idx, e_idx) {
            bits.normal_or_tribute_summoned = true;
        }
        bits.summon_subtype_mask |= prenominal_pure_summon_subtype_mask(tokens, s_idx, e_idx);
        let cost_to_hand = is_np_pre_semicolon_cost_to_hand(
            tokens,
            s_idx,
            e_idx,
            bits.dest_bits,
            is_pre_semicolon_clause,
        );
        np.post_origin = bits.post_origin;
        np.summon_subtype_mask = bits.summon_subtype_mask;
        np.is_cost_to_hand = cost_to_hand;
        np.has_explicit_zone = bits.source_bits != 0
            || bits.post_origin.is_some()
            || bits.normal_or_tribute_summoned
            || bits.summon_subtype_mask != 0
            || cost_to_hand;
        np.only_pendulum_zone = bits.only_pendulum_zone && bits.source_bits == ZONE_OTHER;
        np.zone_scope = bits.to_scope(cost_to_hand);

        // Inherit enclosing NP zone scope across `, including [at least] <NP>` (e.g. Beginning of Heaven and Earth `32360466`)
        if np.zone_scope == DeckZoneScope::Any
            && bits.source_bits == 0
            && bits.dest_bits == 0
            && !out.is_empty()
        {
            let &(prev_s_idx, prev_end, _, _) = out_bounds.last().unwrap();
            let prev_scope = out.last().unwrap().zone_scope;
            if prev_scope != DeckZoneScope::Any
                && !out.last().unwrap().is_cost_to_hand
                && is_in_conditional_antecedent(tokens, prev_s_idx)
                    == is_in_conditional_antecedent(tokens, s_idx)
            {
                let mid = &tokens[prev_end..s_idx];
                let has_including = mid.iter().any(|t| !t.in_paren && t.tok == Token::Including);
                let no_hard_break = !mid.iter().any(|t| {
                    !t.in_paren
                        && (matches!(
                            t.tok,
                            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                        ) || t.is_any_word(&["if", "when", "while", "unless"]))
                });
                if has_including && no_hard_break {
                    np.zone_scope = prev_scope;
                }
            }
        }

        let is_inheritable_zone_verb = matches!(
            gov_verb,
            Some(
                ActionVerbToken::SpecialSummon
                    | ActionVerbToken::Add
                    | ActionVerbToken::Send
                    | ActionVerbToken::Place
                    | ActionVerbToken::Set
                    | ActionVerbToken::Banish
                    | ActionVerbToken::Reveal
            )
        );
        if np.zone_scope == DeckZoneScope::Any
            && bits.source_bits == 0
            && bits.dest_bits == 0
            && is_inheritable_zone_verb
        {
            let in_cond = is_in_conditional_antecedent(tokens, s_idx);
            if let Some(prev_idx) = out_bounds.iter().rposition(|&(ps_idx, _, pv, _)| {
                pv == gov_verb && is_in_conditional_antecedent(tokens, ps_idx) == in_cond
            }) {
                let prev_scope = out[prev_idx].zone_scope;
                if prev_scope != DeckZoneScope::Any
                    && !out[prev_idx].is_cost_to_hand
                    && out_bounds[prev_idx].3
                {
                    let mid = &tokens[out_bounds[prev_idx].1..s_idx];
                    let has_or = mid.iter().any(|t| !t.in_paren && t.tok == Token::Or);
                    let no_clause_delim = !mid.iter().any(|t| {
                        !t.in_paren
                            && matches!(
                                t.tok,
                                Token::Colon
                                    | Token::Semicolon
                                    | Token::Period
                                    | Token::Conjunction(_)
                                    | Token::YouCanOnly
                            )
                    });
                    if has_or && no_clause_delim {
                        let first_cond_pos = mid.iter().position(|t| {
                            !t.in_paren && t.is_any_word(&["if", "when", "while", "unless"])
                        });
                        let allow = match first_cond_pos {
                            None => true,
                            Some(cp) => {
                                !in_cond
                                    && mid[..cp].iter().any(|t| !t.in_paren && t.tok == Token::Or)
                                    && has_closing_instead_in_subclause(tokens, e_idx)
                            }
                        };
                        if allow {
                            np.zone_scope = prev_scope;
                        }
                    }
                }
            }
            if np.zone_scope == DeckZoneScope::Any {
                if let Some((cur_verb_idx, gv)) = find_governing_verb_before_np(tokens, s_idx) {
                    for v1_idx in (0..cur_verb_idx).rev() {
                        let vt = &tokens[v1_idx];
                        if vt.in_paren {
                            continue;
                        }
                        if matches!(
                            vt.tok,
                            Token::Colon
                                | Token::Semicolon
                                | Token::Period
                                | Token::Conjunction(_)
                                | Token::YouCanOnly
                        ) {
                            break;
                        }
                        if vt.tok != Token::ActionVerb(gv)
                            || is_in_conditional_antecedent(tokens, v1_idx) != in_cond
                        {
                            continue;
                        }
                        let mut q_idx = v1_idx + 1;
                        while q_idx < cur_verb_idx
                            && (matches!(tokens[q_idx].tok, Token::Number(1) | Token::UpToKw)
                                || tokens[q_idx].is_any_word(&["a", "an", "the"]))
                        {
                            q_idx += 1;
                        }
                        if q_idx < cur_verb_idx && tokens[q_idx].tok == Token::Quoted {
                            let q_scope =
                                scan_post_np_zones(tokens, q_idx, q_idx + 1).to_scope(false);
                            if q_scope != DeckZoneScope::Any {
                                let mid = &tokens[q_idx + 1..s_idx];
                                let has_or = mid.iter().any(|t| !t.in_paren && t.tok == Token::Or);
                                let first_cond_pos = mid.iter().position(|t| {
                                    !t.in_paren && t.is_any_word(&["if", "when", "while", "unless"])
                                });
                                let allow = has_or
                                    && match first_cond_pos {
                                        None => true,
                                        Some(cp) => {
                                            !in_cond
                                                && mid[..cp]
                                                    .iter()
                                                    .any(|t| !t.in_paren && t.tok == Token::Or)
                                                && has_closing_instead_in_subclause(tokens, e_idx)
                                        }
                                    };
                                if allow {
                                    np.zone_scope = q_scope;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        if np.zone_scope == DeckZoneScope::Any
            && !np.has_explicit_zone
            && bits.source_bits == 0
            && is_anaphoric_backref_np(tokens, s_idx)
        {
            try_inherit_anaphoric_scope(&mut np, prefix_nps, &out);
        }

        out.push(np);
        out_bounds.push((s_idx, e_idx, gov_verb, has_inheritable_zone));
    }

    out
}

/// Parses a pure modifier chain (`Level/Rank/Link` + `Attribute` + `Race`) with no trailing head category
/// as an implied `HeadCategory::Monster` when the bullet intro sentence specifies `following monsters`.
pub(crate) fn parse_headless_monster_bullet_np<'a>(
    tokens: &[SpannedToken<'a>],
) -> Option<ParsedRequirementNP<'a>> {
    let start_tok = tokens
        .iter()
        .find(|t| !t.in_paren && t.tok != Token::Bullet)?;
    let start_idx = tokens
        .iter()
        .position(|t| t.span.start == start_tok.span.start)?;
    let mut slice = &tokens[start_idx..];
    let items: Vec<NPItem<'a>> = repeat(1.., parse_np_pre_item).parse_next(&mut slice).ok()?;
    let all_consumed = slice
        .iter()
        .all(|t| matches!(t.tok, Token::Period | Token::Comma));
    if !all_consumed {
        return None;
    }
    let has_modifier = items.iter().any(|item| {
        matches!(
            item,
            NPItem::Level(..)
                | NPItem::Attr(_)
                | NPItem::Race(_)
                | NPItem::SubType(_)
                | NPItem::DeckOrigin(_)
                | NPItem::NonQuoted(..)
        )
    });
    if !has_modifier {
        return None;
    }
    let consumed_count = tokens[start_idx..].len() - slice.len();
    let end_span = tokens[start_idx + consumed_count.saturating_sub(1)].span;
    Some(ParsedRequirementNP {
        span: Span::new(start_tok.span.start, end_span.end),
        items,
        head_cat: HeadCategory::Monster,
        post_stats: Vec::new(),
        post_stats_is_or: false,
        except_names: Vec::new(),
        zone_scope: DeckZoneScope::Any,
        post_origin: None,
        summon_subtype_mask: 0,
        is_cost_to_hand: false,
        has_explicit_zone: false,
        only_pendulum_zone: false,
        mid_zone_bits: ZoneScanBits::default(),
    })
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

/// Extracts `(label, query)` tuples from `clause_text` using pre-sliced clause `tokens` and `quoted_regions` (`DC-G15`).
pub fn extract_queries_from_clause_with_tokens(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery)> {
    extract_queries_from_clause_with_tokens_and_role(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        false,
        index,
    )
}

pub fn extract_queries_from_clause_with_tokens_and_role(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery)> {
    extract_queries_from_clause_with_anchor_info_tokens_and_role(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
    )
    .into_iter()
    .map(|(l, q, _)| (l, q))
    .collect()
}

/// Extracts `(label, query, is_anchored_or_disjoined)` tuples from `clause_text`.
/// `is_anchored_or_disjoined` is `true` for `MentionsCard`, `Archetype`, explicit deck-origin modifiers,
/// and constrained unquoted requirements that are disjoined (`or` / `and/or`) with an anchored requirement.
pub fn extract_queries_from_clause_with_anchor_info(
    clause_text: &str,
    sentence_prefix: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool)> {
    extract_queries_from_clause_with_anchor_info_and_role(
        clause_text,
        sentence_prefix,
        false,
        index,
    )
}

pub fn extract_queries_from_clause_with_anchor_info_and_role(
    clause_text: &str,
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool)> {
    extract_queries_from_clause_with_scope_and_role(
        clause_text,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
    )
    .into_iter()
    .map(|(l, q, a, _)| (l, q, a))
    .collect()
}

pub fn extract_queries_from_clause_with_scope_and_role(
    clause_text: &str,
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool, DeckZoneScope)> {
    let all_tokens = tokenize_psct(clause_text);
    let mut tokens = Vec::with_capacity(all_tokens.len());
    let mut quoted_regions = Vec::new();
    crate::lexer::populate_relative_clause_tokens_and_quotes(
        clause_text,
        &all_tokens,
        Span::new(0, clause_text.len()),
        &mut tokens,
        &mut quoted_regions,
    );
    extract_queries_from_clause_with_scope_tokens_and_role(
        clause_text,
        &tokens,
        &quoted_regions,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
    )
}

pub fn extract_queries_from_clause_with_anchor_info_tokens(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool)> {
    extract_queries_from_clause_with_anchor_info_tokens_and_role(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        false,
        index,
    )
}

pub fn extract_queries_from_clause_with_anchor_info_tokens_and_role(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool)> {
    extract_queries_from_clause_with_scope_tokens_and_role(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
    )
    .into_iter()
    .map(|(l, q, a, _)| (l, q, a))
    .collect()
}

pub(crate) fn is_tokens_prefix_active_summon_direct_object(
    before_tokens: &[SpannedToken<'_>],
) -> bool {
    let np_start_idx = before_tokens.len();
    if np_start_idx == 0 {
        return false;
    }
    let Some((verb_idx, gov_verb)) = find_governing_verb_before_np(before_tokens, np_start_idx)
    else {
        return false;
    };
    if !matches!(
        gov_verb,
        ActionVerbToken::SpecialSummon
            | ActionVerbToken::NormalSummon
            | ActionVerbToken::ExtraSummon
    ) {
        return false;
    }
    let v_slice = before_tokens[verb_idx].slice;
    if contains_ignore_ascii_case(v_slice, "summoned")
        || is_nominal_action_verb_at(before_tokens, verb_idx)
        || (verb_idx > 0
            && !before_tokens[verb_idx - 1].in_paren
            && (is_negation_token(&before_tokens[verb_idx - 1])
                || before_tokens[verb_idx - 1]
                    .is_any_word(&["for", "of", "during", "after", "before", "without"])))
    {
        return false;
    }
    let between = &before_tokens[verb_idx + 1..np_start_idx];
    between.iter().enumerate().all(|(rel, t)| {
        t.in_paren
            || matches!(
                t.tok,
                Token::Number(_)
                    | Token::CountPlus(_)
                    | Token::UpToKw
                    | Token::AllKw
                    | Token::Quoted
                    | Token::Comma
                    | Token::Or
                    | Token::And
                    | Token::AndOr
                    | Token::Slash
                    | Token::Attribute(_)
                    | Token::NonAttribute(_)
                    | Token::Race(_)
                    | Token::NonRace(_)
                    | Token::SubType(_)
                    | Token::NonSubType(_)
                    | Token::LevelRankLinkKw(_)
                    | Token::LinkRating(_)
                    | Token::CmpOp(_)
            )
            || (!is_clause_subject_transition(before_tokens, verb_idx + 1 + rel)
                && t.is_any_word(&[
                    "a",
                    "an",
                    "the",
                    "any",
                    "other",
                    "another",
                    "number",
                    "of",
                    "your",
                    "their",
                    "face-up",
                    "face-down",
                    "one",
                ]))
    })
}

pub(crate) fn is_bare_quote_direct_object_of_active_summon(
    tokens: &[SpannedToken<'_>],
    quote_span: Span,
) -> bool {
    let Some(q_idx) = tokens.iter().position(|t| t.span.start >= quote_span.start) else {
        return false;
    };
    let q_end_idx = tokens
        .iter()
        .position(|t| t.span.start >= quote_span.end)
        .unwrap_or(tokens.len());
    if tokens
        .get(q_end_idx)
        .is_some_and(|nt| matches!(nt.tok, Token::HeadCategory(_) | Token::InItsText))
    {
        return false;
    }
    is_tokens_prefix_active_summon_direct_object(&tokens[..q_idx])
}

pub fn extract_queries_from_clause_with_scope_tokens_and_role(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool, DeckZoneScope)> {
    extract_queries_from_clause_with_spans_and_scope(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
    )
    .into_iter()
    .map(|(l, q, a, sc, _)| (l, q, a, sc))
    .collect()
}

pub(crate) fn extract_queries_from_clause_with_spans_and_scope(
    clause_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
) -> Vec<(String, CardQuery, bool, DeckZoneScope, Span)> {
    let mut results: Vec<(String, CardQuery, bool, DeckZoneScope, Span)> = Vec::new();

    // 1. Extract "that mentions \"X\"" / "that specifically lists [the card] \"X\"" requirements using `logos` + `winnow`
    let mut mention_results = Vec::new();
    extract_mentions_queries(
        tokens,
        clause_text,
        sentence_prefix,
        is_pre_semicolon_clause,
        index,
        &mut mention_results,
    );
    for (lbl, q, m_scope, m_span) in mention_results {
        if let Some(pruned_q) =
            prune_contradictory_scope_branches(q, m_scope, is_pre_semicolon_clause)
        {
            results.push((lbl, pruned_q, true, m_scope, m_span));
        }
    }

    // Scan all compositional `CardRequirementNP` phrases in the token stream
    let mut nps =
        scan_clause_nps_with_sentence_context(tokens, sentence_prefix, is_pre_semicolon_clause);
    let bullet_intro_info = analyze_bullet_intro_str(sentence_prefix);
    if nps.is_empty() && bullet_intro_info.is_some_and(|(_, _, is_monster)| is_monster) {
        if let Some(mut bullet_np) = parse_headless_monster_bullet_np(tokens) {
            bullet_np.zone_scope =
                infer_bullet_intro_zone_scope_for_tokens(sentence_prefix, Some(tokens));
            nps.push(bullet_np);
        }
    } else if bullet_intro_info.is_some() {
        let intro_scope = infer_bullet_intro_zone_scope_for_tokens(sentence_prefix, Some(tokens));
        if intro_scope != DeckZoneScope::Any {
            for np in &mut nps {
                if np.zone_scope == DeckZoneScope::Any && !np.has_explicit_zone {
                    np.zone_scope = intro_scope;
                }
            }
        }
    }

    // 2. Extract quoted archetype requirements, enriching them with any pre/post modifiers from their enclosing `CardRequirementNP`
    let mut folded_single_arch_nps = Vec::new();
    for q in quoted_regions {
        let inner = q.inner.slice(clause_text).trim();
        if inner.is_empty() {
            continue;
        }
        let is_known_card = index.lookup_card_id_by_name(inner).is_some();
        let lower_inner = inner.to_ascii_lowercase();
        if is_token_entity_name(&lower_inner)
            || (!is_known_card && is_counter_entity_name(&lower_inner))
            || (!is_known_card && inner.bytes().all(|b| b.is_ascii_digit()))
            || lower_inner.starts_with("your opponent ")
            || lower_inner.starts_with("you must ")
            || lower_inner.starts_with("both players ")
            || lower_inner.starts_with("each player ")
            || lower_inner.starts_with("neither player ")
            || crate::lexer::is_replacement_effect_quote(clause_text.as_bytes(), q.outer.start)
        {
            continue;
        }
        let before_quote = &clause_text[..q.outer.start];
        let after_quote = &clause_text[q.outer.end..];
        let has_quote_parity_mismatch = tokens.iter().any(|t| {
            (t.span.start < q.outer.start && t.span.end > q.outer.start)
                || (t.span.start < q.outer.end && t.span.end > q.outer.end)
        });
        let owned_before_toks;
        let owned_after_toks;
        let (before_tokens, after_tokens) = if has_quote_parity_mismatch {
            owned_before_toks = tokenize_psct(before_quote);
            owned_after_toks = tokenize_psct(after_quote);
            (owned_before_toks.as_slice(), owned_after_toks.as_slice())
        } else {
            (
                crate::lexer::slice_tokens_in_span(tokens, Span::new(0, q.outer.start)),
                crate::lexer::slice_tokens_in_span(
                    tokens,
                    Span::new(q.outer.end, clause_text.len()),
                ),
            )
        };
        let archetype_ctx = crate::ner::detect_archetype_context_with_tokens(
            inner,
            before_quote,
            before_tokens,
            after_tokens,
            is_known_card,
        );
        if crate::db::is_negative_or_excluded_card_reference(clause_text, q.outer)
            || (archetype_ctx.is_none()
                && crate::db::is_restriction_self_reference(clause_text, q.outer))
        {
            continue;
        }
        if let Some(category_suffix) = archetype_ctx {
            let setcode = index.lookup_archetype_setcode(inner);
            if is_known_card && setcode.is_none() {
                continue;
            }
            let enclosing_np = nps.iter().find(|np| {
                np.items
                    .iter()
                    .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == q.outer))
            });
            if enclosing_np.is_some_and(|np| is_np_prohibited_or_effect_reference(np, tokens)) {
                continue;
            }
            let is_in_its_text = !is_known_card
                && after_tokens
                    .first()
                    .is_some_and(|t| t.tok == Token::InItsText);
            let (label, final_query, eff_scope, q_cost_to_hand) = match enclosing_np {
                Some(np) => {
                    let explicit_origin = np.items.iter().find_map(|item| match item {
                        NPItem::DeckOrigin(o) => Some(*o),
                        _ => None,
                    });
                    let mut np_scope = np.effective_deck_scope(explicit_origin);
                    let had_explicit_pendulum = np
                        .resolve_categories()
                        .contains(&CardCategoryFilter::PendulumMonster)
                        || category_filter_from_suffix(&category_suffix)
                            == Some(CardCategoryFilter::PendulumMonster);
                    let quoted_count = np
                        .items
                        .iter()
                        .filter(|item| matches!(item, NPItem::Quoted(..)))
                        .count();
                    let mut final_q =
                        np.build_compound_archetype_query(inner, setcode, &category_suffix, index);
                    let pzone_satisfied = np.only_pendulum_zone
                        && index.has_any_match(&CardQuery::And(vec![
                            CardQuery::Archetype {
                                name: inner.to_string(),
                                setcode,
                            },
                            CardQuery::Category(CardCategoryFilter::PendulumMonster),
                        ]));
                    if np.except_names.is_empty() && !matches!(final_q, CardQuery::Or(..)) {
                        let base_q = final_q.clone();
                        final_q = attach_except_clause_with_tokens(final_q, after_tokens, index);
                        if final_q == base_q && !sentence_prefix.is_empty() {
                            final_q =
                                attach_bullet_intro_except_clause(final_q, sentence_prefix, index);
                        }
                    }
                    (final_q, np_scope) =
                        fallback_extra_deck_only_to_pendulum(final_q, np_scope, Some(index));
                    if np_scope == DeckZoneScope::ExtraDeckOnly
                        && !had_explicit_pendulum
                        && query_contains_pendulum_filter(&final_q)
                    {
                        np_scope = DeckZoneScope::FaceUpExtraDeckOnly;
                    }
                    let base_lbl = if np.only_pendulum_zone && !pzone_satisfied {
                        let mut np_no_pz = np.clone();
                        np_no_pz.only_pendulum_zone = false;
                        np_no_pz.format_compound_archetype_label(inner, &category_suffix)
                    } else {
                        np.format_compound_archetype_label(inner, &category_suffix)
                    };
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
                    (lbl, final_q, np_scope, np.is_cost_to_hand)
                }
                None => {
                    let (mut fallback_scope, fb_explicit, fb_cost_to_hand, fb_sum_mask) =
                        infer_non_np_quote_zone_scope_with_prefix(
                            tokens,
                            q.outer,
                            is_pre_semicolon_clause,
                            sentence_prefix,
                        );
                    if fallback_scope == DeckZoneScope::Any
                        && !fb_explicit
                        && bullet_intro_info.is_some()
                    {
                        fallback_scope =
                            infer_bullet_intro_zone_scope_for_tokens(sentence_prefix, Some(tokens));
                    }
                    let raw_base = if is_in_its_text && setcode.is_none() {
                        match category_filter_from_suffix(&category_suffix) {
                            Some(cat) => CardQuery::And(vec![
                                CardQuery::TextContains(inner.to_string()),
                                CardQuery::Category(cat),
                            ]),
                            None => CardQuery::TextContains(inner.to_string()),
                        }
                    } else {
                        build_archetype_query(inner, setcode, &category_suffix)
                    };
                    let had_base_pendulum = query_contains_pendulum_filter(&raw_base);
                    let mut base_query = apply_zone_scope_and_dest_to_query(
                        raw_base,
                        fallback_scope,
                        fb_cost_to_hand,
                        Some(index),
                    );
                    base_query = apply_summon_subtype_mask_to_query(base_query, fb_sum_mask);
                    let mut final_q =
                        attach_except_clause_with_tokens(base_query.clone(), after_tokens, index);
                    if final_q == base_query && !sentence_prefix.is_empty() {
                        final_q =
                            attach_bullet_intro_except_clause(final_q, sentence_prefix, index);
                    }
                    (final_q, fallback_scope) =
                        fallback_extra_deck_only_to_pendulum(final_q, fallback_scope, Some(index));
                    if fallback_scope == DeckZoneScope::ExtraDeckOnly
                        && !had_base_pendulum
                        && query_contains_pendulum_filter(&final_q)
                    {
                        fallback_scope = DeckZoneScope::FaceUpExtraDeckOnly;
                    }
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
                    (lbl, final_q, fallback_scope, fb_cost_to_hand)
                }
            };
            if let Some(pruned_q) =
                prune_contradictory_scope_branches(final_query, eff_scope, q_cost_to_hand)
            {
                if !results.iter().any(|(_, eq, _, _, _)| eq == &pruned_q) {
                    let q_rel_span = enclosing_np.map_or(q.outer, |np| np.span);
                    results.push((label, pruned_q, true, eff_scope, q_rel_span));
                }
            }
        } else if is_known_card {
            if let Some(card_id) = index.lookup_card_id_by_name(inner) {
                let mut stat_slice = after_tokens;
                if let Ok((post_stats, post_stats_is_or)) =
                    parse_post_stat_clause.parse_next(&mut stat_slice)
                {
                    if !post_stats.is_empty() {
                        let mut stat_queries = Vec::with_capacity(post_stats.len());
                        let mut stat_labels = Vec::with_capacity(post_stats.len());
                        for (kind, op, value) in post_stats {
                            stat_queries.push(CardQuery::Stat { kind, op, value });
                            let stat_name = match kind {
                                StatKind::Atk => "ATK",
                                StatKind::Def => "DEF",
                            };
                            if value == STAT_QUESTION_MARK {
                                stat_labels.push(format!("? {stat_name}"));
                            } else {
                                let op_str = match op {
                                    CmpOp::Le => " or less ",
                                    CmpOp::Ge => " or more ",
                                    CmpOp::Eq => " ",
                                };
                                stat_labels.push(format!("{value}{op_str}{stat_name}"));
                            }
                        }
                        let mut conjuncts = vec![CardQuery::NamedCard(card_id)];
                        if stat_queries.len() > 1 && post_stats_is_or {
                            conjuncts.push(CardQuery::Or(stat_queries));
                        } else {
                            conjuncts.extend(stat_queries);
                        }
                        let joiner = if post_stats_is_or { " or " } else { " and " };
                        let label = format!("\"{inner}\" with {}", stat_labels.join(joiner));
                        let final_query = CardQuery::And(conjuncts);
                        if !results.iter().any(|(l, _, _, _, _)| l == &label) {
                            results.push((label, final_query, true, DeckZoneScope::Any, q.outer));
                        }
                    }
                }
            }
        }
    }

    // 3. Extract unquoted `CardRequirementNP` queries (Level/Rank/Link, Attribute, Race, ATK/DEF Stat, SubType, Except,
    //    explicit DeckOrigin, and Master Rule pre-semicolon cost-to-hand) and any unquoted disjunct branches inside mixed NPs
    for np in &nps {
        if is_np_followed_by_mentions_clause(np, tokens)
            || is_np_prohibited_or_effect_reference(np, tokens)
        {
            continue;
        }
        let explicit_origin = np.items.iter().find_map(|item| match item {
            NPItem::DeckOrigin(o) => Some(*o),
            _ => None,
        });
        let np_scope = np.effective_deck_scope(explicit_origin);
        let has_quoted = np
            .items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(..)));
        if !has_quoted
            && (np.has_constraining_filter()
                || np.is_cost_to_hand
                || np.zone_scope == DeckZoneScope::FaceUpExtraDeckOnly)
        {
            if let Some((label, q)) = np.build_unquoted_query(index) {
                let mut eff_unquoted_scope = np_scope;
                if eff_unquoted_scope == DeckZoneScope::ExtraDeckOnly
                    && !np
                        .resolve_categories()
                        .contains(&CardCategoryFilter::PendulumMonster)
                    && query_contains_pendulum_filter(&q)
                {
                    eff_unquoted_scope = DeckZoneScope::FaceUpExtraDeckOnly;
                }
                let has_non_quoted = np
                    .items
                    .iter()
                    .any(|item| matches!(item, NPItem::NonQuoted(..)));
                let is_anchored = (!has_non_quoted && np.has_any_explicit_deck_origin())
                    || (has_non_quoted && query_has_specific_anchor(&q))
                    || (np.has_specific_disjunct_constraint()
                        && is_np_disjoined_with_anchor(np, tokens));
                if let Some(pruned_q) =
                    prune_contradictory_scope_branches(q, eff_unquoted_scope, np.is_cost_to_hand)
                {
                    if !results.iter().any(|(_, eq, _, _, _)| eq == &pruned_q) {
                        results.push((label, pruned_q, is_anchored, eff_unquoted_scope, np.span));
                    }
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
                    if let Some(pruned_q) =
                        prune_contradictory_scope_branches(q, np.zone_scope, np.is_cost_to_hand)
                    {
                        if !results.iter().any(|(_, eq, _, _, _)| eq == &pruned_q) {
                            results.push((label, pruned_q, true, np.zone_scope, np.span));
                        }
                    }
                }
            }
        }
    }

    results
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SentenceIntroKind {
    ParentheticalOrHopt,
    BulletIntro {
        start: usize,
        end: usize,
        introduces_monsters: bool,
    },
    Other,
}

fn classify_bullet_intro_tokens(tokens: &[SpannedToken<'_>]) -> SentenceIntroKind {
    if tokens.is_empty()
        || tokens
            .iter()
            .all(|t| t.in_paren || matches!(t.tok, Token::LParen | Token::RParen | Token::Period))
    {
        return SentenceIntroKind::ParentheticalOrHopt;
    }
    if tokens
        .iter()
        .any(|t| !t.in_paren && t.tok == Token::YouCanOnly)
    {
        return SentenceIntroKind::ParentheticalOrHopt;
    }

    for (i, t) in tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["following", "appropriate"]) {
            let next_non_paren = tokens[i + 1..].iter().find(|nt| !nt.in_paren);
            if let Some(nt) = next_non_paren {
                if matches!(
                    nt.tok,
                    Token::HeadCategory(
                        HeadCategory::Monster | HeadCategory::Tuner | HeadCategory::NonTuner
                    )
                ) {
                    return SentenceIntroKind::BulletIntro {
                        start: t.span.start,
                        end: nt.span.end,
                        introduces_monsters: true,
                    };
                }
                if matches!(nt.tok, Token::HeadCategory(_))
                    || nt.is_any_word(&["effect", "effects", "effect(s)", "ability", "abilities"])
                {
                    return SentenceIntroKind::BulletIntro {
                        start: t.span.start,
                        end: nt.span.end,
                        introduces_monsters: false,
                    };
                }
            }
            if t.slice.eq_ignore_ascii_case("following")
                && i > 0
                && !tokens[i - 1].in_paren
                && tokens[i - 1].slice.eq_ignore_ascii_case("the")
            {
                return SentenceIntroKind::BulletIntro {
                    start: t.span.start,
                    end: t.span.end,
                    introduces_monsters: false,
                };
            }
        }
        if t.slice.eq_ignore_ascii_case("listed")
            && tokens
                .get(i + 1)
                .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("below"))
        {
            return SentenceIntroKind::BulletIntro {
                start: t.span.start,
                end: tokens[i + 1].span.end,
                introduces_monsters: false,
            };
        }
        if t.is_any_word(&["this", "these", "that", "the"]) {
            let mut eff_idx = i + 1;
            if tokens
                .get(eff_idx)
                .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["additional", "appropriate"]))
            {
                eff_idx += 1;
            }
            if let Some(eff_tok) = tokens.get(eff_idx) {
                if !eff_tok.in_paren && eff_tok.is_any_word(&["effect", "effects", "effect(s)"]) {
                    let prev_non_paren = tokens[..i].iter().rev().find(|pt| !pt.in_paren);
                    let preceded_by_non_intro_prep = prev_non_paren
                        .is_some_and(|pt| pt.is_any_word(&["by", "if", "when", "after", "before"]));
                    let followed_by_finite_state = tokens[eff_idx + 1..]
                        .iter()
                        .find(|nt| !nt.in_paren)
                        .is_some_and(|nt| nt.is_any_word(&["resolves", "resolved", "is", "was"]));
                    if !preceded_by_non_intro_prep && !followed_by_finite_state {
                        let mut clause_start = i;
                        while clause_start > 0 {
                            let pt = &tokens[clause_start - 1];
                            if !pt.in_paren
                                && (matches!(
                                    pt.tok,
                                    Token::Colon
                                        | Token::Semicolon
                                        | Token::Period
                                        | Token::Conjunction(_)
                                ) || pt.is_any_word(&["also", "but"]))
                            {
                                break;
                            }
                            clause_start -= 1;
                        }
                        let clause_slice = &tokens[clause_start..i];
                        let has_negation = clause_slice
                            .iter()
                            .any(|ct| !ct.in_paren && ct.is_any_word(&["cannot", "can't", "not"]));
                        let has_intro_verb = clause_slice.iter().any(|ct| {
                            !ct.in_paren
                                && (ct.tok == Token::ActionVerb(ActionVerbToken::Add)
                                    || ct.is_any_word(&[
                                        "activate",
                                        "activates",
                                        "apply",
                                        "applies",
                                        "gain",
                                        "gains",
                                        "get",
                                        "gets",
                                        "choose",
                                        "chooses",
                                        "select",
                                        "selects",
                                        "execute",
                                        "executes",
                                        "resolve",
                                        "with",
                                    ]))
                        });
                        if !has_negation && has_intro_verb {
                            return SentenceIntroKind::BulletIntro {
                                start: t.span.start,
                                end: eff_tok.span.end,
                                introduces_monsters: false,
                            };
                        }
                    }
                }
            }
        }
        if t.tok == Token::ActionVerb(ActionVerbToken::TossOrRoll) {
            return SentenceIntroKind::BulletIntro {
                start: t.span.start,
                end: t.span.end,
                introduces_monsters: false,
            };
        }
    }

    if let Some(last_tok) = tokens.iter().rev().find(|t| !t.in_paren) {
        if matches!(last_tok.tok, Token::Colon | Token::Semicolon) {
            return SentenceIntroKind::BulletIntro {
                start: last_tok.span.start,
                end: last_tok.span.end,
                introduces_monsters: false,
            };
        }
    }

    SentenceIntroKind::Other
}

fn analyze_bullet_intro_str(text: &str) -> Option<(usize, usize, bool)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lead_ws = text.len() - text.trim_start().len();
    let tokens = tokenize_psct(trimmed);
    match classify_bullet_intro_tokens(&tokens) {
        SentenceIntroKind::BulletIntro {
            start,
            end,
            introduces_monsters,
        } => Some((lead_ws + start, lead_ws + end, introduces_monsters)),
        SentenceIntroKind::ParentheticalOrHopt | SentenceIntroKind::Other => None,
    }
}

pub fn has_bullet_intro_marker(text: &str) -> bool {
    analyze_bullet_intro_str(text).is_some()
}

pub fn select_bullet_intro_sentence<'a>(
    raw_text: &'a str,
    sentences: &[crate::types::ParsedSentence],
    first_bullet_start: Option<usize>,
) -> &'a str {
    for s in sentences.iter().rev() {
        let slice = s.span.slice(raw_text).trim();
        let tokens = tokenize_psct(slice);
        match classify_bullet_intro_tokens(&tokens) {
            SentenceIntroKind::ParentheticalOrHopt => continue,
            SentenceIntroKind::BulletIntro { .. } => return slice,
            SentenceIntroKind::Other => break,
        }
    }
    if let Some(b_start) = first_bullet_start {
        if let Some((intro, _)) = find_bullet_intro_sentence_in_raw_text(raw_text, b_start) {
            return intro;
        }
    }
    ""
}

pub(crate) fn is_offset_in_bullet_line(raw_text: &str, offset: usize) -> bool {
    let clamped = offset.min(raw_text.len());
    let line_start = raw_text[..clamped].rfind('\n').map(|i| i + 1).unwrap_or(0);
    raw_text[line_start..].trim_start().starts_with('●')
}

fn find_bullet_intro_sentence_in_raw_text(
    raw_text: &str,
    bullet_clause_start: usize,
) -> Option<(&str, bool)> {
    let clamped = bullet_clause_start.min(raw_text.len());
    let before = &raw_text[..clamped];
    let last_nl = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prefix = if before[last_nl..].trim_start().starts_with('●') {
        &before[..last_nl]
    } else {
        before
    };
    for line in prefix.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('●') {
            continue;
        }
        let mut segments: Vec<&str> = Vec::new();
        let mut in_quotes = false;
        let mut paren_depth = 0usize;
        let mut seg_start = 0usize;
        for (idx, ch) in trimmed.char_indices() {
            if ch == '"' {
                in_quotes = !in_quotes;
                continue;
            }
            if !in_quotes {
                if ch == '(' {
                    paren_depth += 1;
                } else if ch == ')' {
                    paren_depth = paren_depth.saturating_sub(1);
                    if paren_depth == 0 && trimmed[seg_start..].trim_start().starts_with('(') {
                        let end = idx + ch.len_utf8();
                        let s = trimmed[seg_start..end].trim();
                        if !s.is_empty() {
                            segments.push(s);
                        }
                        seg_start = end;
                    }
                } else if paren_depth == 0 && ch == '.' {
                    let end = idx + ch.len_utf8();
                    let s = trimmed[seg_start..end].trim();
                    if !s.is_empty() {
                        segments.push(s);
                    }
                    seg_start = end;
                }
            }
        }
        if seg_start < trimmed.len() {
            let s = trimmed[seg_start..].trim();
            if !s.is_empty() {
                segments.push(s);
            }
        }
        for seg in segments.into_iter().rev() {
            let tokens = tokenize_psct(seg);
            match classify_bullet_intro_tokens(&tokens) {
                SentenceIntroKind::ParentheticalOrHopt => continue,
                SentenceIntroKind::BulletIntro {
                    introduces_monsters,
                    ..
                } => return Some((seg, introduces_monsters)),
                SentenceIntroKind::Other => return None,
            }
        }
        return None;
    }
    None
}

pub(crate) fn find_bullet_intro_context_in_raw_text_with_tokens(
    raw_text: &str,
    bullet_clause_start: usize,
    bullet_tokens: &[SpannedToken<'_>],
) -> (DeckZoneScope, bool) {
    find_bullet_intro_sentence_in_raw_text(raw_text, bullet_clause_start)
        .map(|(intro, introduces_monsters)| {
            (
                infer_bullet_intro_zone_scope_for_tokens(intro, Some(bullet_tokens)),
                introduces_monsters,
            )
        })
        .unwrap_or((DeckZoneScope::Any, false))
}

pub(crate) fn find_bullet_intro_scope_in_raw_text_with_tokens(
    raw_text: &str,
    bullet_clause_start: usize,
    bullet_tokens: &[SpannedToken<'_>],
) -> DeckZoneScope {
    find_bullet_intro_context_in_raw_text_with_tokens(raw_text, bullet_clause_start, bullet_tokens)
        .0
}

fn tokens_have_anaphoric_zone_pool_ref(tokens: &[SpannedToken<'_>]) -> bool {
    (0..tokens.len()).any(|i| {
        !tokens[i].in_paren
            && ((tokens[i].is_any_word(&["from", "in"])
                && tokens
                    .get(i + 1)
                    .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("it")))
                || (tokens[i].slice.eq_ignore_ascii_case("among")
                    && tokens
                        .get(i + 1)
                        .is_some_and(|nt| !nt.in_paren && nt.slice.eq_ignore_ascii_case("them"))))
    })
}

fn find_bullet_marker_span(sentence_prefix: &str) -> Option<(usize, usize)> {
    analyze_bullet_intro_str(sentence_prefix).map(|(s, e, _)| (s, e))
}

fn infer_bullet_intro_zone_scope_for_tokens(
    sentence_prefix: &str,
    bullet_tokens: Option<&[SpannedToken<'_>]>,
) -> DeckZoneScope {
    let Some((marker_start, marker_end)) = find_bullet_marker_span(sentence_prefix) else {
        return DeckZoneScope::Any;
    };
    let post_toks = tokenize_psct(&sentence_prefix[marker_start..]);
    let post_start = post_toks
        .iter()
        .take(5)
        .position(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)))
        .map(|h| h + 1)
        .unwrap_or(0);
    let mut bits = scan_post_np_zones(&post_toks, 0, post_start);
    if bits.source_bits == 0 && marker_start > 0 {
        let mut pre_clause_start = 0usize;
        for_each_quote_aware_clause_segment(
            &sentence_prefix[..marker_start],
            |seg_start, seg_end, delim| {
                pre_clause_start = match delim {
                    Some(ch) => seg_end + ch.len_utf8(),
                    None => seg_start,
                };
                false
            },
        );
        let pre_toks = tokenize_psct(&sentence_prefix[pre_clause_start..marker_end]);
        let verb_pos = pre_toks
            .iter()
            .rposition(|t| !t.in_paren && matches!(t.tok, Token::ActionVerb(_)))
            .unwrap_or(0);
        for (k, t) in pre_toks.iter().enumerate().skip(verb_pos) {
            if !t.in_paren && matches!(t.tok, Token::HeadCategory(_)) {
                let mut h_bits = scan_post_np_zones(&pre_toks, k, k + 1);
                if h_bits.source_bits == 0 {
                    h_bits = h_bits.merge(scan_pre_np_verb_zones(&pre_toks, k));
                }
                if h_bits.source_bits == 0 {
                    h_bits =
                        h_bits.merge(infer_implicit_verb_or_modifier_source(&pre_toks, k, k + 1));
                }
                if h_bits.source_bits != 0 {
                    bits = bits.merge(h_bits);
                    break;
                }
            }
        }
        if bits.source_bits == 0 {
            bits = bits.merge(scan_post_np_zones(&pre_toks, 0, 0));
        }
        if bits.source_bits == 0 && bullet_tokens.is_none_or(tokens_have_anaphoric_zone_pool_ref) {
            bits = bits.merge(resolve_zone_pool_antecedent_bits_in_slice(&pre_toks));
        }
    }
    bits.to_scope(false)
}

pub(crate) fn is_np_followed_by_mentions_clause(
    np: &ParsedRequirementNP<'_>,
    tokens: &[SpannedToken<'_>],
) -> bool {
    let Some(after_idx) = tokens.iter().position(|t| t.span.start >= np.span.end) else {
        return false;
    };
    let tail = &tokens[after_idx..];
    for idx in 0..tail.len().min(12) {
        let tok = &tail[idx];
        if !tok.in_paren
            && matches!(
                tok.tok,
                Token::Colon
                    | Token::Semicolon
                    | Token::Period
                    | Token::Conjunction(_)
                    | Token::HeadCategory(_)
            )
        {
            break;
        }
        if !tok.in_paren && matches!(tok.tok, Token::Or | Token::And | Token::AndOr) {
            let next_is_zone = tail[idx + 1..tail.len().min(idx + 4)]
                .iter()
                .any(|t| matches!(t.tok, Token::Zone(_)));
            if !next_is_zone {
                break;
            }
        }
        if tok.tok == Token::That
            && tail[idx + 1..tail.len().min(idx + 5)]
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

pub(crate) fn is_np_prohibited_or_effect_reference(
    np: &ParsedRequirementNP<'_>,
    tokens: &[SpannedToken<'_>],
) -> bool {
    let has_subtype_item = np
        .items
        .iter()
        .any(|item| matches!(item, NPItem::SubType(_)));
    let is_bare_category_np = np.post_stats.is_empty()
        && np.except_names.is_empty()
        && !np.items.iter().any(|item| {
            matches!(
                item,
                NPItem::Level(..)
                    | NPItem::Attr(_)
                    | NPItem::NonAttr(_)
                    | NPItem::Race(_)
                    | NPItem::NonRace(_)
                    | NPItem::NonSubType(_)
                    | NPItem::Quoted(..)
                    | NPItem::NonQuoted(..)
            )
        });

    if let Some(mut after_idx) = tokens.iter().position(|t| t.span.start >= np.span.end) {
        let mut saw_possessive = false;
        while tokens
            .get(after_idx)
            .is_some_and(|t| !t.in_paren && matches!(t.slice, "'s" | "'"))
        {
            saw_possessive = true;
            after_idx += 1;
        }
        if saw_possessive {
            while tokens.get(after_idx).is_some_and(|t| {
                !t.in_paren
                    && (matches!(t.tok, Token::SubType(_) | Token::HeadCategory(_))
                        || t.is_any_word(&["activated", "trigger", "ignition", "quick"]))
            }) && tokens
                .get(after_idx + 1)
                .is_some_and(|nt| !nt.in_paren && starts_with_ignore_ascii_case(nt.slice, "effect"))
            {
                after_idx += 1;
            }
        }
        if let Some(next_tok) = tokens.get(after_idx) {
            if !next_tok.in_paren
                && (starts_with_ignore_ascii_case(next_tok.slice, "effect")
                    || next_tok.is_any_word(&["type", "types"])
                    || (next_tok.slice.eq_ignore_ascii_case("card")
                        && tokens
                            .get(after_idx + 1)
                            .is_some_and(|t2| !t2.in_paren && t2.is_any_word(&["type", "types"]))))
            {
                return true;
            }
        }
        if is_bare_category_np {
            let tail_window = &tokens[after_idx..tokens.len().min(after_idx + 8)];
            let has_material = tail_window.iter().any(|t| {
                t.slice.eq_ignore_ascii_case("material")
                    || t.slice.eq_ignore_ascii_case("materials")
            });
            let has_this_card_or_it = tail_window.iter().any(|t| {
                t.slice.eq_ignore_ascii_case("this") || t.slice.eq_ignore_ascii_case("it")
            });
            if has_material && has_this_card_or_it {
                return true;
            }
        }
    }
    if let Some(np_idx) = tokens.iter().position(|t| t.span.start >= np.span.start) {
        // 1. Suppress self-treatment phrases (`treated as a Normal Monster`, `Special Summon this card as a Tuner`,
        //    `become an Effect Monster`, `While this card is a Normal Monster`)
        let mut pre_idx = np_idx;
        while pre_idx > 0
            && (tokens[pre_idx - 1].slice.eq_ignore_ascii_case("a")
                || tokens[pre_idx - 1].slice.eq_ignore_ascii_case("an")
                || tokens[pre_idx - 1].slice.eq_ignore_ascii_case("the"))
        {
            pre_idx -= 1;
        }
        if pre_idx > 0 {
            if !has_subtype_item && tokens[pre_idx - 1].tok == Token::Except {
                let has_prior_negation = tokens[..pre_idx - 1].iter().rev().any(|pt| {
                    if !pt.in_paren
                        && matches!(
                            pt.tok,
                            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                        )
                    {
                        return false;
                    }
                    pt.is_any_word(&["cannot", "can't"])
                });
                if !has_prior_negation {
                    return true;
                }
            }
            let prev_w = tokens[pre_idx - 1].slice;
            if prev_w.eq_ignore_ascii_case("as")
                || prev_w.eq_ignore_ascii_case("become")
                || prev_w.eq_ignore_ascii_case("becomes")
            {
                return true;
            }
            if prev_w.eq_ignore_ascii_case("is")
                && pre_idx >= 3
                && tokens[pre_idx - 2].slice.eq_ignore_ascii_case("card")
                && tokens[pre_idx - 3].slice.eq_ignore_ascii_case("this")
            {
                return true;
            }
        }

        // 2. For bare single-category NPs (`Ritual Monster`, `Synchro Monster`, `Tuner`, `Normal Spell/Trap`, etc.),
        //    suppress anaphoric determiners (`that`, `the`, `those`, `this`, `another`, `each`) and `opponent activates` triggers
        if is_bare_category_np {
            let mut det_idx = np_idx;
            while det_idx > 0
                && (matches!(tokens[det_idx - 1].tok, Token::Zone(DuelZone::Banished))
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("face-up")
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("face-down")
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("other")
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("excavated")
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("drawn"))
            {
                det_idx -= 1;
            }
            if det_idx > 0 {
                let det_tok = &tokens[det_idx - 1];
                if det_tok.tok == Token::That
                    || det_tok.slice.eq_ignore_ascii_case("that")
                    || det_tok.slice.eq_ignore_ascii_case("the")
                    || det_tok.slice.eq_ignore_ascii_case("those")
                    || det_tok.slice.eq_ignore_ascii_case("this")
                    || det_tok.slice.eq_ignore_ascii_case("another")
                    || det_tok.slice.eq_ignore_ascii_case("each")
                {
                    return true;
                }
            }
        }

        let mut idx = np_idx;
        let mut saw_active_verb = false;
        while idx > 0 {
            let prev = &tokens[idx - 1];
            if !prev.in_paren
                && matches!(
                    prev.tok,
                    Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                )
            {
                break;
            }
            if is_bare_category_np
                && prev.slice.eq_ignore_ascii_case("activates")
                && idx >= 2
                && tokens[idx - 2].slice.eq_ignore_ascii_case("opponent")
            {
                return true;
            }
            if prev.is_any_word(&["unless", "while", "if", "when"]) {
                break;
            }
            if !prev.in_paren
                && matches!(
                    prev.tok,
                    Token::ActionVerb(v)
                        if v != ActionVerbToken::Discard
                            || is_active_discard_verb_at(tokens, idx - 1)
                )
                && !is_nominal_action_verb_at(tokens, idx - 1)
            {
                saw_active_verb = true;
            }
            if !saw_active_verb && prev.tok == Token::Except && idx - 1 < np_idx - 1 {
                let mut has_passive_cannot_be = false;
                let mut has_any_cannot = false;
                for k in (0..idx - 1).rev() {
                    let t = &tokens[k];
                    if !t.in_paren
                        && matches!(
                            t.tok,
                            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
                        )
                    {
                        break;
                    }
                    if t.slice.eq_ignore_ascii_case("cannot")
                        || t.slice.eq_ignore_ascii_case("can't")
                    {
                        has_any_cannot = true;
                        if tokens
                            .get(k + 1)
                            .is_some_and(|next| next.slice.eq_ignore_ascii_case("be"))
                        {
                            has_passive_cannot_be = true;
                        }
                        break;
                    }
                }
                let is_except_by_or_with = tokens.get(idx).is_some_and(|next| {
                    next.slice.eq_ignore_ascii_case("by") || next.slice.eq_ignore_ascii_case("with")
                });
                if !has_subtype_item && !has_any_cannot && !is_except_by_or_with {
                    return true;
                }
                if has_passive_cannot_be || is_except_by_or_with {
                    break;
                }
            }
            if prev.slice.eq_ignore_ascii_case("cannot") || prev.slice.eq_ignore_ascii_case("can't")
            {
                let is_relative_that_cannot = idx >= 2 && tokens[idx - 2].tok == Token::That;
                let is_protective_cannot_target = tokens.get(idx).is_some_and(|next| {
                    next.tok == Token::ActionVerb(ActionVerbToken::Target)
                        || next.slice.eq_ignore_ascii_case("target")
                }) && tokens
                    [(idx - 1).saturating_sub(5)..idx - 1]
                    .iter()
                    .any(|t| {
                        t.slice.eq_ignore_ascii_case("opponent")
                            || t.slice.eq_ignore_ascii_case("opponent's")
                            || t.slice.eq_ignore_ascii_case("monsters")
                            || t.slice.eq_ignore_ascii_case("they")
                    });
                if !is_relative_that_cannot && !is_protective_cannot_target {
                    return true;
                }
            }
            // 3. Turn-lock restrictions with `you can only [Special] Summon <NP>`
            let is_you_can_only = prev.tok == Token::YouCanOnly
                && !tokens
                    .get(idx)
                    .is_some_and(|next| next.slice.eq_ignore_ascii_case("be"));
            if is_you_can_only {
                let has_summon_between = tokens[idx..np_idx].iter().any(|t| {
                    matches!(
                        t.tok,
                        Token::ActionVerb(
                            ActionVerbToken::SpecialSummon
                                | ActionVerbToken::NormalSummon
                                | ActionVerbToken::ExtraSummon
                        )
                    ) || contains_ignore_ascii_case(t.slice, "summon")
                });
                let has_per_turn_tail =
                    tokens[np_idx..tokens.len().min(np_idx + 10)]
                        .iter()
                        .any(|t| {
                            matches!(
                                t.tok,
                                Token::OncePerTurn
                                    | Token::OncePerDuel
                                    | Token::PerTurn
                                    | Token::EffectPerTurn
                            )
                        });
                if has_summon_between && !has_per_turn_tail {
                    return true;
                }
            }
            idx -= 1;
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
    let all_tokens = tokenize_psct(line_text);
    let mut tokens = Vec::with_capacity(all_tokens.len());
    let mut quoted_regions = Vec::new();
    crate::lexer::populate_relative_clause_tokens_and_quotes(
        line_text,
        &all_tokens,
        Span::new(0, line_text.len()),
        &mut tokens,
        &mut quoted_regions,
    );
    extract_material_line_query_with_tokens(line_text, &tokens, &quoted_regions, index)
}

pub fn extract_material_line_query_with_tokens(
    line_text: &str,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    index: &CardIndex,
) -> Option<CardQuery> {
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
                    NPItem::NonQuoted(_, sp) => {
                        consumed_quotes.push(sp);
                        None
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
            } else if np.has_constraining_filter()
                || np
                    .items
                    .iter()
                    .any(|item| matches!(item, NPItem::NonQuoted(..)))
            {
                if let Some((_, q)) = np.build_unquoted_query(index) {
                    part_disjuncts.push(q);
                }
            } else {
                let explicit_origin = np.items.iter().find_map(|item| match item {
                    NPItem::DeckOrigin(o) => Some(*o),
                    _ => None,
                });
                let eff_scope = np.effective_deck_scope(explicit_origin);
                let cats = np.resolve_categories();
                if let [single] = cats.as_slice() {
                    part_disjuncts.push(apply_zone_scope_to_query(
                        CardQuery::Category(*single),
                        eff_scope,
                        Some(index),
                    ));
                } else if cats.is_empty() && eff_scope == DeckZoneScope::MainDeckOnly {
                    part_disjuncts.push(CardQuery::Category(CardCategoryFilter::MainDeckCard));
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
        0 => extract_queries_from_clause_with_tokens(line_text, tokens, quoted_regions, "", index)
            .into_iter()
            .map(|(_, q)| q)
            .next(),
        1 => operand_queries.pop(),
        _ => Some(CardQuery::Or(operand_queries)),
    }
}

#[allow(clippy::too_many_arguments)]
fn infer_mentions_zone_scope(
    tokens: &[SpannedToken<'_>],
    head_abs_idx: Option<usize>,
    marker_idx: usize,
    after_mentions_idx: usize,
    in_paren: bool,
    is_pre_semicolon_clause: bool,
    sentence_prefix: &str,
    prefix_tokens: &[SpannedToken<'_>],
) -> DeckZoneScope {
    let mut start_after = after_mentions_idx;
    if tokens
        .get(start_after)
        .is_some_and(|t| t.tok == Token::InItsText)
    {
        start_after += 1;
    }
    let mut bits = ZoneScanBits::default();
    if let Some(h_idx) = head_abs_idx {
        // 1. Check zone phrase between head category and `that mentions` (e.g. Assault Sentinel `39015`:
        //    `Special Summon 1 monster from your hand or Deck that specifically lists "Assault Mode Activate"`)
        if h_idx + 1 < marker_idx {
            let mid = scan_post_np_zones(&tokens[..marker_idx], h_idx, h_idx + 1);
            bits = bits.merge(mid);
        }
    }
    // 2. Check zone phrase after the mentioned quote(s) (e.g. Guiding Quem `45883110`:
    //    `send 1 "Fallen of Albaz" or 1 card that mentions it from your Deck to the GY`)
    if after_mentions_idx < tokens.len() {
        let post = scan_post_np_zones(tokens, head_abs_idx.unwrap_or(marker_idx), start_after);
        bits = bits.merge(post);
    }
    // 3. If inside `(...)` (e.g. Synchro Fellowship `43834302`: `Add 2 monsters from your Deck to your hand (1 "Junk Synchron" and 1 monster that mentions ...)`),
    //    check the enclosing clause's source zone when no zone is present inside `(...)`.
    if bits.source_bits == 0 && in_paren {
        if let Some(lparen_idx) = (0..marker_idx)
            .rev()
            .find(|&k| !tokens[k].in_paren && tokens[k].tok == Token::LParen)
        {
            let rparen_end = tokens[after_mentions_idx..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::RParen)
                .map(|rel| after_mentions_idx + rel + 1)
                .unwrap_or(tokens.len());
            let post_p = scan_post_np_zones(tokens, lparen_idx, rparen_end);
            bits = bits.merge(post_p);
            if bits.source_bits == 0 {
                let verb_start = find_governing_verb_before_np(tokens, lparen_idx)
                    .map(|(v_idx, _)| v_idx)
                    .unwrap_or(0);
                let head_before_paren = (verb_start..lparen_idx).rev().find(|&k| {
                    !tokens[k].in_paren && matches!(tokens[k].tok, Token::HeadCategory(_))
                });
                if let Some(h_pos) = head_before_paren {
                    let pre_p = scan_post_np_zones(&tokens[..lparen_idx], h_pos, h_pos + 1);
                    bits = bits.merge(pre_p);
                }
                if bits.source_bits == 0 {
                    let pre_v =
                        scan_pre_np_verb_zones(tokens, head_before_paren.unwrap_or(lparen_idx));
                    bits = bits.merge(pre_v);
                }
            }
        }
    }
    // 4. Pre-NP action verb zone (`Special Summon from your Deck 1 monster that mentions ...`) and implicit verb/modifier zone (`Discard` / `excavated`)
    if let Some(h_idx) = head_abs_idx {
        if has_prenominal_banished_modifier(tokens, h_idx, h_idx + 1) {
            bits.add_other_source();
        }
        if has_prenominal_pure_normal_or_tribute_summon(tokens, h_idx, h_idx + 1) {
            bits.normal_or_tribute_summoned = true;
        }
        bits.summon_subtype_mask |= prenominal_pure_summon_subtype_mask(tokens, h_idx, h_idx + 1);
        bits.summon_subtype_mask |= infer_active_summon_subtype_mask_for_np(tokens, h_idx);
    }
    if bits.source_bits == 0 {
        if let Some(h_idx) = head_abs_idx {
            let pre = scan_pre_np_verb_zones(tokens, h_idx);
            bits.source_bits |= pre.source_bits;
            bits.face_up_extra |= pre.face_up_extra;
            bits.face_down_extra |= pre.face_down_extra;
            if bits.dest_bits == 0 {
                bits.dest_bits = pre.dest_bits;
            }
            if bits.source_bits == 0 {
                bits = bits.merge(infer_implicit_verb_or_modifier_source_with_prefix(
                    tokens,
                    h_idx,
                    start_after,
                    prefix_tokens,
                ));
            }
        }
    }
    let cost_to_hand = is_np_pre_semicolon_cost_to_hand(
        tokens,
        head_abs_idx.unwrap_or(marker_idx),
        after_mentions_idx,
        bits.dest_bits,
        is_pre_semicolon_clause,
    );
    let scope = bits.to_scope(cost_to_hand);
    if scope == DeckZoneScope::Any
        && bits.source_bits == 0
        && bits.post_origin.is_none()
        && !bits.normal_or_tribute_summoned
        && bits.summon_subtype_mask == 0
        && !cost_to_hand
        && has_bullet_intro_marker(sentence_prefix)
    {
        infer_bullet_intro_zone_scope_for_tokens(sentence_prefix, Some(tokens))
    } else {
        scope
    }
}

fn extract_mentions_queries(
    tokens: &[SpannedToken<'_>],
    clause_text: &str,
    sentence_prefix: &str,
    is_pre_semicolon_clause: bool,
    index: &CardIndex,
    results: &mut Vec<(String, CardQuery, DeckZoneScope, Span)>,
) {
    if !tokens
        .iter()
        .any(|t| matches!(t.tok, Token::InItsText | Token::MentionsMarker))
    {
        return;
    }
    let mut raw_mentions = Vec::new();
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
                let (
                    detected_cat,
                    head_abs_idx,
                    explicit_origin,
                    pre_conjuncts,
                    pre_exclusions,
                    mod_prefix,
                ) = detect_head_modifiers_from_tokens(&tokens[..idx - 2], tok.in_paren, index);
                let zone_scope = match explicit_origin {
                    Some(origin) => origin.to_zone_scope(),
                    None => infer_mentions_zone_scope(
                        tokens,
                        head_abs_idx,
                        idx - 2,
                        idx + 1,
                        tok.in_paren,
                        is_pre_semicolon_clause,
                        sentence_prefix,
                        &prefix_tokens,
                    ),
                };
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
                let head_span = head_abs_idx
                    .and_then(|hi| tokens.get(hi))
                    .map(|t| t.span)
                    .unwrap_or(tok.span);
                let prev_len = raw_mentions.len();
                push_mentions_query_result(
                    &mentioned_display,
                    &[target_id],
                    detected_cat,
                    zone_scope,
                    &pre_conjuncts,
                    &pre_exclusions,
                    &mod_prefix,
                    after_quote,
                    before_marker,
                    sentence_prefix,
                    index,
                    &mut raw_mentions,
                );
                for (l, q, sc) in raw_mentions.drain(prev_len..) {
                    results.push((l, q, sc, head_span));
                }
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
        let mut after_mentions_idx = quote_start;
        if let Some(first_tok) = tokens.get(quote_start) {
            if first_tok.tok == Token::Quoted {
                // Collect all conjoined quoted card names after `MentionsMarker`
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
                after_mentions_idx = cur;
            } else if let Some((anaphora_kind, anaphora_len)) =
                is_anaphoric_card_mention_tail(&tokens[quote_start..])
            {
                after_mentions_idx = quote_start + anaphora_len;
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

        let (
            detected_cat,
            head_abs_idx,
            explicit_origin,
            pre_conjuncts,
            pre_exclusions,
            mod_prefix,
        ) = detect_head_modifiers_from_tokens(&tokens[..idx], tok.in_paren, index);
        let zone_scope = match explicit_origin {
            Some(origin) => origin.to_zone_scope(),
            None => infer_mentions_zone_scope(
                tokens,
                head_abs_idx,
                idx,
                after_mentions_idx,
                tok.in_paren,
                is_pre_semicolon_clause,
                sentence_prefix,
                &prefix_tokens,
            ),
        };
        let after_quote_byte = tokens
            .get(after_mentions_idx)
            .map(|t| t.span.start)
            .unwrap_or_else(|| {
                quoted_toks
                    .last()
                    .and_then(|t| (t.span.end <= clause_text.len()).then_some(t.span.end))
                    .unwrap_or(tok.span.end)
                    .max(tok.span.end)
            });
        let after_quote = &clause_text[after_quote_byte.min(clause_text.len())..];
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

        let head_span = head_abs_idx
            .and_then(|hi| tokens.get(hi))
            .map(|t| t.span)
            .unwrap_or(tok.span);
        let prev_len = raw_mentions.len();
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
                zone_scope,
                &pre_conjuncts,
                &pre_exclusions,
                &mod_prefix,
                after_quote,
                before_marker,
                sentence_prefix,
                index,
                &mut raw_mentions,
            );
        } else {
            for (mentioned_name, target_id) in resolved_targets {
                let mentioned_display = format!("\"{mentioned_name}\"");
                push_mentions_query_result(
                    &mentioned_display,
                    &[target_id],
                    detected_cat,
                    zone_scope,
                    &pre_conjuncts,
                    &pre_exclusions,
                    &mod_prefix,
                    after_quote,
                    before_marker,
                    sentence_prefix,
                    index,
                    &mut raw_mentions,
                );
            }
        }
        for (l, q, sc) in raw_mentions.drain(prev_len..) {
            results.push((l, q, sc, head_span));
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
    zone_scope: DeckZoneScope,
    pre_conjuncts: &[CardQuery],
    pre_exclusions: &[CardQuery],
    mod_prefix: &str,
    after_quote: &str,
    before_marker: &str,
    sentence_prefix: &str,
    index: &CardIndex,
    results: &mut Vec<(String, CardQuery, DeckZoneScope)>,
) {
    let mut conjuncts = Vec::new();
    conjuncts.extend_from_slice(pre_conjuncts);
    match (detected_cat, zone_scope) {
        (Some(cat), DeckZoneScope::MainDeckOnly) => {
            if cat == CardCategoryFilter::Monster {
                conjuncts.push(CardQuery::Category(CardCategoryFilter::MainDeckMonster));
            } else {
                conjuncts.push(CardQuery::Category(cat));
                if !category_implies_main_deck(cat) {
                    conjuncts.push(CardQuery::Category(CardCategoryFilter::MainDeckMonster));
                }
            }
        }
        (None, DeckZoneScope::MainDeckOnly) => {
            conjuncts.push(CardQuery::Category(CardCategoryFilter::MainDeckCard));
        }
        (Some(cat), DeckZoneScope::ExtraDeckOnly) => {
            if cat == CardCategoryFilter::Monster {
                conjuncts.push(CardQuery::Category(CardCategoryFilter::ExtraDeckMonster));
            } else {
                conjuncts.push(CardQuery::Category(cat));
                if !category_capable_of_extra_deck(cat) {
                    conjuncts.push(CardQuery::Category(CardCategoryFilter::ExtraDeckMonster));
                }
            }
        }
        (Some(cat), DeckZoneScope::FaceDownExtraDeckOnly) => {
            if cat == CardCategoryFilter::Monster {
                conjuncts.push(CardQuery::Category(CardCategoryFilter::ExtraDeckMonster));
            } else {
                conjuncts.push(CardQuery::Category(cat));
                if !category_implies_extra_deck(cat) {
                    conjuncts.push(CardQuery::Category(CardCategoryFilter::ExtraDeckMonster));
                }
            }
        }
        (None, DeckZoneScope::ExtraDeckOnly | DeckZoneScope::FaceDownExtraDeckOnly) => {
            conjuncts.push(CardQuery::Category(CardCategoryFilter::ExtraDeckMonster));
        }
        (Some(cat), DeckZoneScope::FaceUpExtraDeckOnly) => {
            if cat == CardCategoryFilter::Monster {
                conjuncts.push(CardQuery::Category(CardCategoryFilter::PendulumMonster));
            } else {
                conjuncts.push(CardQuery::Category(cat));
                if cat != CardCategoryFilter::PendulumMonster
                    && !matches!(
                        cat,
                        CardCategoryFilter::Spell
                            | CardCategoryFilter::Trap
                            | CardCategoryFilter::SpellOrTrap
                    )
                {
                    conjuncts.push(CardQuery::Category(CardCategoryFilter::PendulumMonster));
                }
            }
        }
        (None, DeckZoneScope::FaceUpExtraDeckOnly) => {
            conjuncts.push(CardQuery::Category(CardCategoryFilter::PendulumMonster));
        }
        (Some(cat), DeckZoneScope::Any) => {
            conjuncts.push(CardQuery::Category(cat));
        }
        (None, DeckZoneScope::Any) => {}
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
        let before_q_res = attach_except_clause(base_query.clone(), before_marker, index);
        if before_q_res != base_query || sentence_prefix.is_empty() {
            before_q_res
        } else {
            attach_bullet_intro_except_clause(base_query, sentence_prefix, index)
        }
    };
    let (final_query, zone_scope) =
        fallback_extra_deck_only_to_pendulum(final_query, zone_scope, Some(index));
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
        _ if !prefix.is_empty() => format!("{prefix}Card that mentions {mentioned_display}"),
        _ => format!("Cards mentioning {mentioned_display}"),
    };
    if !results.iter().any(|(_, eq, _)| eq == &final_query) {
        results.push((label, final_query, zone_scope));
    }
}

fn is_anaphoric_card_mention_tail(tail: &[SpannedToken<'_>]) -> Option<(AnaphoricKind, usize)> {
    match tail {
        [first, ..] if first.tok == Token::Word && first.slice.eq_ignore_ascii_case("it") => {
            Some((AnaphoricKind::Singular, 1))
        }
        [first, second, ..]
            if first.tok == Token::That
                && ((second.tok == Token::HeadCategory(HeadCategory::Card)
                    && second.slice.eq_ignore_ascii_case("card"))
                    || (second.tok == Token::HeadCategory(HeadCategory::Monster)
                        && second.slice.eq_ignore_ascii_case("monster"))) =>
        {
            Some((AnaphoricKind::Singular, 2))
        }
        [first, second, third, fourth, ..]
            if (first.slice.eq_ignore_ascii_case("any")
                || first.slice.eq_ignore_ascii_case("either"))
                && second.slice.eq_ignore_ascii_case("of")
                && third.slice.eq_ignore_ascii_case("those")
                && fourth.tok == Token::HeadCategory(HeadCategory::Card) =>
        {
            Some((AnaphoricKind::PluralOrDisjunctive, 4))
        }
        [first, second, third, ..]
            if (first.slice.eq_ignore_ascii_case("any")
                || first.slice.eq_ignore_ascii_case("either"))
                && second.slice.eq_ignore_ascii_case("of")
                && third.slice.eq_ignore_ascii_case("them") =>
        {
            Some((AnaphoricKind::PluralOrDisjunctive, 3))
        }
        _ => None,
    }
}

#[allow(clippy::type_complexity)]
fn detect_head_modifiers_from_tokens(
    prefix_tokens: &[SpannedToken<'_>],
    allow_in_paren: bool,
    index: &CardIndex,
) -> (
    Option<CardCategoryFilter>,
    Option<usize>,
    Option<DeckOriginMod>,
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
        return (None, None, None, Vec::new(), Vec::new(), String::new());
    };
    let head_abs_idx = window_start + h_idx;

    let mut mod_start = h_idx;
    while mod_start > 0 {
        let prev = &window[mod_start - 1];
        if !allow_in_paren && prev.in_paren {
            break;
        }
        if mod_start >= 2 && is_non_quoted_at_allow_paren(window, mod_start - 2, allow_in_paren) {
            mod_start -= 2;
        } else if matches!(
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
                | Token::NonExtraDeck
        ) || (classify_deck_origin_token(prev).is_some()
            && !is_excluded_start_in_tokens(prefix_tokens, window_start + mod_start - 1))
            || (matches!(
                prev.tok,
                Token::HeadCategory(HeadCategory::Tuner | HeadCategory::NonTuner)
            ) && !contains_ignore_ascii_case(prev.slice, "monster"))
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
    let mut non_quoted_archs: Vec<&str> = Vec::new();
    let mut explicit_origin: Option<DeckOriginMod> = None;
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
        if is_non_quoted_at_allow_paren(mod_slice, m_idx, allow_in_paren) {
            let ex_arch = mod_slice[m_idx + 1].unquoted_inner().trim();
            if !non_quoted_archs
                .iter()
                .any(|a| a.eq_ignore_ascii_case(ex_arch))
            {
                non_quoted_archs.push(ex_arch);
            }
            m_idx += 2;
            continue;
        }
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
        if let Some(origin) = classify_deck_origin_token(&mod_slice[m_idx]) {
            if explicit_origin.is_none() {
                explicit_origin = Some(origin);
            }
            m_idx += 1;
            continue;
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
    for &ex_arch in &non_quoted_archs {
        let ex_q = CardQuery::Archetype {
            name: ex_arch.to_string(),
            setcode: index.lookup_archetype_setcode(ex_arch),
        };
        if !pre_exclusions.contains(&ex_q) {
            pre_exclusions.push(ex_q);
        }
        mod_parts.push(format!("non-\"{ex_arch}\""));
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
    if let Some(origin) = explicit_origin {
        mod_parts.push(origin.label_prefix().to_string());
    }

    (
        resolve_category_filter(sub_type, hc),
        Some(head_abs_idx),
        explicit_origin,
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

fn resolve_except_name_query(ex_name: &str, index: &CardIndex) -> Option<CardQuery> {
    resolve_except_name_query_opt(ex_name, Some(index))
}

fn resolve_except_name_query_opt(ex_name: &str, index: Option<&CardIndex>) -> Option<CardQuery> {
    if is_token_entity_name(&ex_name.to_ascii_lowercase()) {
        return None;
    }
    if let Some(idx) = index {
        if let Some(ex_id) = idx.lookup_card_id_by_name(ex_name) {
            return Some(CardQuery::NamedCard(ex_id));
        } else if let Some(sc) = idx.lookup_archetype_setcode(ex_name) {
            return Some(CardQuery::Archetype {
                name: ex_name.to_string(),
                setcode: Some(sc),
            });
        }
    }
    Some(CardQuery::Archetype {
        name: ex_name.to_string(),
        setcode: None,
    })
}

fn attach_bullet_intro_except_clause(
    base: CardQuery,
    sentence_prefix: &str,
    index: &CardIndex,
) -> CardQuery {
    if let Some((pos, _)) = find_bullet_marker_span(sentence_prefix) {
        attach_except_clause(base, &sentence_prefix[pos..], index)
    } else {
        base
    }
}

fn attach_except_clause(base: CardQuery, after_text: &str, index: &CardIndex) -> CardQuery {
    let tokens = tokenize_psct(after_text);
    attach_except_clause_with_tokens(base, &tokens, index)
}

fn attach_except_clause_with_tokens(
    base: CardQuery,
    tokens: &[SpannedToken<'_>],
    index: &CardIndex,
) -> CardQuery {
    for (idx, tok) in tokens.iter().enumerate() {
        if !tok.in_paren
            && matches!(
                tok.tok,
                Token::Period | Token::Semicolon | Token::Colon | Token::Conjunction(_)
            )
        {
            break;
        }
        if tok.tok == Token::Except {
            if is_prohibition_except(tokens, idx) {
                continue;
            }
            // Do not attach an unparenthesized `, except ...` across a comma that started a new
            // main clause with its own subject/object NP (e.g., `"While you control an 'Amorphage' monster,
            // any card sent to the GY is banished instead, except 'Amorphage' cards"`).
            let crossed_clause_predicate = !tok.in_paren
                && tokens[..idx].iter().enumerate().any(|(c_idx, ct)| {
                    !ct.in_paren
                        && ct.tok == Token::Comma
                        && c_idx + 1 < idx
                        && !matches!(tokens[c_idx + 1].tok, Token::Or | Token::And)
                        && tokens[c_idx + 1..idx]
                            .iter()
                            .any(|ht| !ht.in_paren && matches!(ht.tok, Token::HeadCategory(_)))
                        && tokens[c_idx + 1..idx].iter().any(|vt| {
                            !vt.in_paren
                                && (matches!(vt.tok, Token::ActionVerb(_))
                                    || vt.is_any_word(&[
                                        "is", "are", "cannot", "can", "must", "will",
                                    ]))
                        })
                });
            if crossed_clause_predicate {
                break;
            }
            let mut slice = &tokens[idx..];
            if let Ok(excluded_names) = parse_except_clause.parse_next(&mut slice) {
                let mut result = base.clone();
                let mut matched_any = false;
                for excluded_name in excluded_names {
                    if let Some(ex_q) = resolve_except_name_query(excluded_name, index) {
                        result = wrap_with_exclusion(result, ex_q);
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

// =============================================================================
// COMPILER LOCATION & CONTROLLER RESOLUTION (`ClauseLocationSemantics`)
// =============================================================================

/// Bounds the argument slice `[pos..next_pos]` of a verb in a multi-verb clause so that
/// subordinate conditions (`if`, `when`, `while`, `unless`, `so`) or new clause subjects
/// (`you`, `your opponent`, `each player`, `both players`) preceding the next verb do not
/// leak into the earlier verb's source/destination controller scan.
#[inline]
pub fn bound_verb_arg_end(tokens: &[SpannedToken<'_>], pos: usize, next_pos: usize) -> usize {
    crate::chunker::bound_verb_arg_end(tokens, pos, next_pos)
}

/// Returns `true` when the leading verb/subject of `tokens` uses a 3rd-person singular verb
/// (`"draws"`, `"discards"`, `"sends"`, `"banishes"`, `"shuffles"`, `"returns"`, `"adds"`,
/// `"tributes"`, `"chooses"`, `"takes"`, `"gains"`, `"loses"`) or anaphoric player subject
/// (`"they"`, `"that player"`, `"its owner"`), indicating subject ellipsis from the preceding
/// sub-clause's `ClauseActor::Opponent` or `ClauseActor::Both` (e.g. *Hand Destruction*:
/// `"Each player sends 2 cards from their hand to the GY, then draws 2 cards."`).
pub fn starts_with_third_person_verb(tokens: &[SpannedToken<'_>]) -> bool {
    let slice = crate::chunker::skip_leading_condition_clause(tokens);
    let mut non_paren = slice.iter().filter(|t| !t.in_paren);
    let Some(mut first) = non_paren.next() else {
        return false;
    };
    if first.is_any_word(&["randomly", "immediately", "also"]) {
        let Some(next_tok) = non_paren.next() else {
            return false;
        };
        first = next_tok;
    }
    first.is_any_word(&[
        "draws",
        "discards",
        "sends",
        "banishes",
        "shuffles",
        "returns",
        "adds",
        "tributes",
        "chooses",
        "selects",
        "reveals",
        "excavates",
        "looks",
        "gains",
        "loses",
        "takes",
        "places",
        "sets",
        "they",
    ]) || (first.is_any_word(&["that", "its", "their"])
        && slice
            .get(1)
            .is_some_and(|n| n.is_any_word(&["player", "owner", "controller"])))
}

pub(crate) fn is_span_in_subordinate_adjunct_tokens(
    tokens: &[SpannedToken<'_>],
    span: Span,
) -> bool {
    let Some(s_idx) = tokens.iter().position(|t| t.span.end > span.start) else {
        return false;
    };
    if is_in_conditional_antecedent(tokens, s_idx) {
        return true;
    }
    let e_idx = tokens
        .iter()
        .position(|t| t.span.start >= span.end)
        .unwrap_or(tokens.len());
    let followed_by_in_its_text = tokens
        .get(e_idx)
        .is_some_and(|nt| !nt.in_paren && nt.tok == Token::InItsText);

    for k in (0..s_idx).rev() {
        let t = &tokens[k];
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            break;
        }
        if matches!(
            t.tok,
            Token::ActionVerb(v)
                if v != ActionVerbToken::Discard || is_active_discard_verb_at(tokens, k)
        ) && !is_nominal_action_verb_at(tokens, k)
        {
            break;
        }
        let is_scalar_or_aux = (t.tok == Token::UpToKw
            && tokens.get(k + 1).is_some_and(|n| n.is_word("the"))
            && tokens.get(k + 2).is_some_and(|n| n.is_word("number")))
            || (t.is_word("equal") && tokens.get(k + 1).is_some_and(|n| n.is_word("to")))
            || (t.is_word("for")
                && tokens
                    .get(k + 1)
                    .is_some_and(|n| n.is_any_word(&["each", "every"])))
            || (t.is_word("than") && k > 0 && !tokens[k - 1].is_word("other"))
            || (t.is_word("as")
                && tokens[k.saturating_sub(5)..k]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_word("same")))
            || t.tok == Token::Using
            || (t.tok == Token::MentionsMarker
                && !t.slice.eq_ignore_ascii_case("named")
                && !followed_by_in_its_text)
            || t.is_any_word(&[
                "control",
                "controls",
                "controlled",
                "requires",
                "require",
                "whose",
            ])
            || (t.is_any_word(&["zone", "zones"])
                && k > 0
                && tokens[..k]
                    .iter()
                    .rev()
                    .take(3)
                    .any(|pt| !pt.in_paren && pt.is_any_word(&["to", "into", "in"])));
        if is_scalar_or_aux {
            return true;
        }
    }

    let mut p = e_idx;
    if tokens
        .get(p)
        .is_some_and(|t| !t.in_paren && t.is_word("currently"))
    {
        p += 1;
    }
    if let (Some(w0), Some(w1)) = (tokens.get(p), tokens.get(p + 1)) {
        if !w0.in_paren && !w1.in_paren {
            if w0.is_any_word(&["points", "point", "pointed"]) && w1.is_word("to") {
                return true;
            }
            if w0.tok == Token::MentionsMarker
                && w0.is_any_word(&["mentioned", "listed"])
                && w1.is_any_word(&["on", "in"])
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn is_requirement_span_bound_to_non_deck_or_adjunct_tokens(
    tokens: &[SpannedToken<'_>],
    span: Span,
) -> bool {
    is_requirement_span_bound_to_non_deck_or_adjunct_tokens_with_role(tokens, span, false)
}

pub(crate) fn is_requirement_span_bound_to_non_deck_or_adjunct_tokens_with_role(
    tokens: &[SpannedToken<'_>],
    span: Span,
    is_pre_semicolon_clause: bool,
) -> bool {
    if is_span_in_subordinate_adjunct_tokens(tokens, span) {
        return true;
    }
    let nps = scan_clause_nps_with_context(tokens, is_pre_semicolon_clause);
    if let Some(np) = nps
        .iter()
        .find(|np| np.span == span || (span.start >= np.span.start && span.end <= np.span.end))
    {
        return np.has_explicit_zone && np.zone_scope == DeckZoneScope::Any;
    }
    let Some(s_idx) = tokens.iter().position(|t| t.span.end > span.start) else {
        return false;
    };
    let e_idx = tokens
        .iter()
        .position(|t| t.span.start >= span.end)
        .unwrap_or(tokens.len());
    let bits = scan_post_np_zones(tokens, s_idx, e_idx);
    let c2h = is_np_pre_semicolon_cost_to_hand(
        tokens,
        s_idx,
        e_idx,
        bits.dest_bits,
        is_pre_semicolon_clause,
    );
    bits.source_bits != 0 && bits.to_scope(c2h) == DeckZoneScope::Any
}

/// Returns `true` when the requirement NP at `span` inside `raw_text` is syntactically bound
/// to an explicit non-deck zone (`control`, `GY`, `field`, `banished`) or a conditional/scalar/mentions adjunct
/// (`if`, `when`, `while`, `unless`, `up to the number of`, `equal to`, `for each`/`every`, `mentions`/`lists`).
pub fn is_requirement_span_bound_to_non_deck_or_adjunct(raw_text: &str, span: Span) -> bool {
    let tokens = tokenize_psct(raw_text);
    is_requirement_span_bound_to_non_deck_or_adjunct_tokens(&tokens, span)
}

pub fn is_requirement_span_bound_to_non_deck_or_adjunct_with_role(
    raw_text: &str,
    span: Span,
    is_pre_semicolon_clause: bool,
) -> bool {
    let tokens = tokenize_psct(raw_text);
    is_requirement_span_bound_to_non_deck_or_adjunct_tokens_with_role(
        &tokens,
        span,
        is_pre_semicolon_clause,
    )
}

/// Resolves the grammatical subject (`ClauseActor`) and whether the clause uses causative
/// `"make your opponent <verb>"` via Pass 2.5 (`crate::chunker`).
#[inline]
pub fn resolve_clause_actor(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
) -> (ClauseActor, bool) {
    crate::chunker::chunk_sub_clause_in_context(tokens, full_tokens).resolve_actor()
}

pub(crate) fn is_destination_to_transition(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let tok = &tokens[idx];
    if tok.is_any_word(&["into", "onto"]) {
        return true;
    }
    if !tok.is_word("to") {
        return false;
    }
    if idx > 0 {
        let prev = &tokens[idx - 1];
        if prev.tok == Token::UpToKw
            || prev.is_any_word(&[
                "up",
                "equal",
                "equals",
                "according",
                "prior",
                "due",
                "next",
                "adjacent",
                "points",
                "pointed",
                "attached",
                "equipped",
                "relocated",
                "addition",
                "response",
                "able",
                "unable",
                "compared",
                "immune",
                "unaffected",
            ])
        {
            return false;
        }
    }
    let Some(next) = tokens.get(idx + 1) else {
        return false;
    };
    if matches!(next.tok, Token::ActionVerb(_))
        || next.is_any_word(&[
            "activate",
            "summon",
            "destroy",
            "banish",
            "send",
            "add",
            "draw",
            "shuffle",
            "return",
            "target",
            "negate",
            "equip",
            "attach",
            "detach",
            "tribute",
            "discard",
            "pay",
            "make",
            "change",
            "increase",
            "decrease",
            "reduce",
            "double",
            "halve",
            "gain",
            "lose",
            "inflict",
            "take",
            "prevent",
            "attack",
            "declare",
            "reveal",
            "excavate",
            "look",
            "place",
            "set",
            "put",
            "move",
            "switch",
            "shift",
            "give",
            "choose",
            "select",
            "apply",
            "copy",
            "treat",
            "become",
            "be",
            "have",
            "use",
            "control",
            "see",
            "win",
            "skip",
            "end",
            "continue",
            "conduct",
            "perform",
            "proceed",
            "face-up",
            "face-down",
            "defense",
            "battle",
            "0",
        ])
    {
        return false;
    }
    if let Token::Number(n) = next.tok {
        if n == 0 {
            return false;
        }
        // Exclude `"to <N>"` when preceded within 3 tokens by Level/Rank/Scale/ATK/DEF
        let pre_start = idx.saturating_sub(3);
        if tokens[pre_start..idx].iter().any(|pt| {
            matches!(pt.tok, Token::LevelRankLinkKw(_) | Token::StatKw(_))
                || pt.is_any_word(&[
                    "level", "levels", "rank", "ranks", "scale", "scales", "atk", "def",
                ])
        }) {
            return false;
        }
    }
    true
}

/// Resolves phrase-scoped source controller, destination controller, grammatical actor,
/// owner-inheritance flag, and anaphoric object flag for a clause or verb slice via Pass 2.5 (`crate::chunker`).
#[inline]
pub fn resolve_clause_location_semantics(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    allow_source_default_field: bool,
) -> ClauseLocationSemantics {
    let chunk = crate::chunker::chunk_sub_clause_in_context(tokens, full_tokens);
    chunk.resolve_location_semantics(tokens, full_tokens, allow_source_default_field)
}

/// Resolves initial `(from_controller, to_controller, affected_controller)` for a `VisualStep`
/// during Pass 3B step construction (`into_visual_step`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn resolve_step_controllers(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    timing: StepTiming,
    action: ActionKind,
    move_reason: Option<MoveReason>,
    from_zones: &[DuelZone],
    targets_self: bool,
    is_extra_summon: bool,
) -> (TargetController, TargetController, TargetController) {
    resolve_step_controllers_with_chunk(
        tokens,
        full_tokens,
        None,
        timing,
        action,
        move_reason,
        from_zones,
        targets_self,
        is_extra_summon,
    )
}

/// Resolves initial `(from_controller, to_controller, affected_controller)` for a `VisualStep`,
/// reusing `pre_chunk` when `tokens` is not further truncated by a material boundary.
#[allow(clippy::too_many_arguments)]
pub fn resolve_step_controllers_with_chunk(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    pre_chunk: Option<&crate::chunker::ChunkedSubClause>,
    timing: StepTiming,
    action: ActionKind,
    move_reason: Option<MoveReason>,
    from_zones: &[DuelZone],
    targets_self: bool,
    is_extra_summon: bool,
) -> (TargetController, TargetController, TargetController) {
    let bounded_tokens = if move_reason == Some(MoveReason::SpecialSummon) || is_extra_summon {
        let mat_boundary = tokens
            .iter()
            .enumerate()
            .position(|(idx, t)| {
                !t.in_paren
                    && (t.tok == Token::Using
                        || t.is_word("including")
                        || (t.is_word("by")
                            && tokens.get(idx + 1).is_some_and(|n| {
                                n.is_any_word(&[
                                    "banishing",
                                    "shuffling",
                                    "returning",
                                    "sending",
                                    "tributing",
                                ])
                            })))
            })
            .unwrap_or(tokens.len());
        &tokens[..mat_boundary]
    } else {
        tokens
    };

    let allow_default_field = matches!(timing, StepTiming::Target)
        || matches!(
            move_reason,
            Some(
                MoveReason::Destroy
                    | MoveReason::Banish
                    | MoveReason::Return
                    | MoveReason::Send
                    | MoveReason::Tribute
                    | MoveReason::Attach
                    | MoveReason::Equip
            )
        )
        || matches!(
            action,
            ActionKind::Negate
                | ActionKind::ChangePosition
                | ActionKind::ChangeStat
                | ActionKind::ChangeLevelRankScale
                | ActionKind::CopyOrChangeProperty
        );

    let sem = match pre_chunk {
        Some(chunk) if bounded_tokens.len() == tokens.len() => {
            chunk.resolve_location_semantics(bounded_tokens, full_tokens, allow_default_field)
        }
        _ => resolve_clause_location_semantics(bounded_tokens, full_tokens, allow_default_field),
    };

    let from_controller = if targets_self {
        if sem.explicit_from_controller == TargetController::OpponentControl {
            TargetController::OpponentControl
        } else {
            TargetController::SelfControl
        }
    } else if sem.explicit_from_controller.is_specified() {
        if sem.explicit_from_controller == TargetController::SelfCard {
            TargetController::SelfControl
        } else {
            sem.explicit_from_controller
        }
    } else if timing == StepTiming::Cost {
        TargetController::SelfControl
    } else if timing == StepTiming::Target {
        if from_zones.iter().all(|z| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        }) {
            TargetController::AllOnField
        } else if from_zones.contains(&DuelZone::Banished) {
            TargetController::Either
        } else {
            TargetController::Any
        }
    } else if matches!(
        move_reason,
        Some(
            MoveReason::Draw
                | MoveReason::Discard
                | MoveReason::Excavate
                | MoveReason::NormalSummon
        )
    ) {
        sem.actor.default_controller()
    } else if move_reason == Some(MoveReason::Detach) {
        TargetController::SelfControl
    } else {
        TargetController::Any
    };

    let to_controller = if sem.explicit_to_controller.is_specified() {
        if sem.explicit_to_controller == TargetController::SelfCard {
            TargetController::SelfControl
        } else {
            sem.explicit_to_controller
        }
    } else {
        TargetController::Any
    };

    let affected_controller = match timing {
        StepTiming::Cost => {
            if from_controller == TargetController::OpponentControl {
                TargetController::OpponentControl
            } else if action == ActionKind::PayLP {
                if sem.actor == ClauseActor::Both
                    || from_controller.is_either_or_both()
                    || to_controller.is_either_or_both()
                {
                    TargetController::AllOnField
                } else if sem.actor == ClauseActor::Opponent
                    || to_controller == TargetController::OpponentControl
                {
                    TargetController::OpponentControl
                } else {
                    TargetController::SelfControl
                }
            } else {
                TargetController::Any
            }
        }
        StepTiming::Target => from_controller,
        StepTiming::Condition | StepTiming::Resolution => {
            if action == ActionKind::RecoverLP {
                if sem.actor == ClauseActor::Both || to_controller.is_either_or_both() {
                    TargetController::AllOnField
                } else if sem.actor == ClauseActor::Opponent
                    || to_controller == TargetController::OpponentControl
                {
                    TargetController::OpponentControl
                } else {
                    TargetController::Any
                }
            } else if action == ActionKind::DamageLP {
                if sem.actor == ClauseActor::Both || to_controller.is_either_or_both() {
                    TargetController::AllOnField
                } else if to_controller == TargetController::OpponentControl
                    || sem.actor == ClauseActor::Opponent
                {
                    TargetController::OpponentControl
                } else if to_controller == TargetController::SelfControl {
                    TargetController::SelfControl
                } else {
                    TargetController::Any
                }
            } else if move_reason == Some(MoveReason::AddToHand)
                && (to_controller == TargetController::OpponentControl
                    || (sem.actor == ClauseActor::Opponent
                        && to_controller != TargetController::SelfControl))
            {
                TargetController::OpponentControl
            } else {
                TargetController::Any
            }
        }
    };

    (from_controller, to_controller, affected_controller)
}

/// Finalizes `from_controller`, `to_controller`, and `affected_controller` on `step`
/// after cross-clause target and pool anaphora inheritance has completed.
pub fn finalize_step_controllers(
    step: &mut VisualStep,
    actor: ClauseActor,
    explicit_to_controller: TargetController,
    dest_inherits_source_owner: bool,
) {
    // 1. Finalize `step.from_controller`
    if !step.from_controller.is_specified() {
        if step.targets_self {
            step.from_controller = TargetController::SelfControl;
        } else if step.timing == StepTiming::Cost {
            step.from_controller = if step.affected_controller == TargetController::OpponentControl
            {
                TargetController::OpponentControl
            } else {
                TargetController::SelfControl
            };
        } else if step.action == ActionKind::ChangeControl {
            step.from_controller = match step.sub_detail {
                SubActionDetail::GiveControl => TargetController::SelfControl,
                SubActionDetail::SwitchControl => TargetController::Either,
                _ => TargetController::OpponentControl,
            };
        } else if step.affected_controller.is_specified()
            && !matches!(
                step.move_reason,
                Some(MoveReason::Draw | MoveReason::AddToHand | MoveReason::SpecialSummon)
            )
        {
            step.from_controller = if step.affected_controller == TargetController::SelfCard {
                TargetController::SelfControl
            } else {
                step.affected_controller
            };
        } else if step.is_board_wipe {
            step.from_controller = TargetController::AllOnField;
        } else if matches!(
            step.move_reason,
            Some(
                MoveReason::SpecialSummon
                    | MoveReason::NormalSummon
                    | MoveReason::Draw
                    | MoveReason::Discard
                    | MoveReason::Excavate
                    | MoveReason::AddToHand
            )
        ) {
            step.from_controller = actor.default_controller();
        } else if step.move_reason == Some(MoveReason::Detach) {
            step.from_controller = TargetController::SelfControl;
        } else if !step.from_zones.is_empty()
            && step
                .from_zones
                .iter()
                .all(|z| matches!(z, DuelZone::Hand | DuelZone::Deck | DuelZone::ExtraDeck))
        {
            step.from_controller = actor.default_controller();
        } else {
            step.from_controller = TargetController::SelfControl;
        }
    } else if step.from_controller == TargetController::SelfCard {
        step.from_controller = TargetController::SelfControl;
    } else if actor != ClauseActor::You
        && step.from_controller == TargetController::SelfControl
        && matches!(
            step.move_reason,
            Some(MoveReason::Draw | MoveReason::Discard | MoveReason::Excavate)
        )
    {
        step.from_controller = actor.default_controller();
    }

    // 2. Finalize `step.to_controller`
    if step.action == ActionKind::ChangeControl {
        step.to_controller = match step.sub_detail {
            SubActionDetail::GiveControl => TargetController::OpponentControl,
            SubActionDetail::SwitchControl => TargetController::Either,
            _ => TargetController::SelfControl,
        };
    } else if step.to_zone.is_none() {
        step.to_controller = TargetController::Any;
    } else if explicit_to_controller.is_specified() {
        step.to_controller = if explicit_to_controller == TargetController::SelfCard {
            TargetController::SelfControl
        } else {
            explicit_to_controller
        };
    } else if !step.to_controller.is_specified() {
        step.to_controller = match step.move_reason {
            Some(MoveReason::SpecialSummon | MoveReason::NormalSummon) => {
                actor.default_controller()
            }
            Some(MoveReason::Set) => {
                if step.from_controller.is_player() {
                    TargetController::SelfControl
                } else if step.from_zones.iter().all(|z| {
                    matches!(
                        z,
                        DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                    )
                }) {
                    step.from_controller
                } else {
                    actor.default_controller()
                }
            }
            Some(MoveReason::Attach | MoveReason::Equip) => TargetController::SelfControl,
            _ if step.to_zone == Some(DuelZone::XyzMaterial) => TargetController::SelfControl,
            Some(MoveReason::Draw | MoveReason::AddToHand) => {
                if step.affected_controller == TargetController::OpponentControl {
                    TargetController::OpponentControl
                } else if step.affected_controller.is_either_or_both() {
                    TargetController::Either
                } else {
                    actor.default_controller()
                }
            }
            Some(
                MoveReason::Destroy
                | MoveReason::Banish
                | MoveReason::Return
                | MoveReason::Tribute
                | MoveReason::Discard
                | MoveReason::Detach,
            ) => step.from_controller,
            Some(MoveReason::Send) => {
                if matches!(
                    step.to_zone,
                    Some(DuelZone::GY | DuelZone::Deck | DuelZone::ExtraDeck)
                ) || dest_inherits_source_owner
                    || step.is_removal
                {
                    step.from_controller
                } else {
                    actor.default_controller()
                }
            }
            _ => step.from_controller,
        };
    } else if step.to_controller == TargetController::SelfCard {
        step.to_controller = TargetController::SelfControl;
    }

    // 3. Synchronize `step.affected_controller` when unspecified
    if step.action == ActionKind::RecoverLP && !step.affected_controller.is_specified() {
        step.affected_controller = match actor {
            ClauseActor::Both => TargetController::AllOnField,
            ClauseActor::Opponent => TargetController::OpponentControl,
            ClauseActor::You => TargetController::SelfControl,
        };
    } else if step.affected_controller == TargetController::Any
        && !matches!(step.action, ActionKind::DamageLP | ActionKind::RecoverLP)
        && !matches!(
            step.move_reason,
            Some(MoveReason::Draw | MoveReason::AddToHand)
        )
    {
        if step.from_controller == TargetController::OpponentControl
            && (step.to_zone.is_none()
                || step.to_controller == TargetController::OpponentControl
                || step.move_reason == Some(MoveReason::Attach))
        {
            step.affected_controller = TargetController::OpponentControl;
        } else if step.from_controller.is_either_or_both()
            && (step.to_zone.is_none() || step.to_controller.is_either_or_both())
        {
            step.affected_controller = step.from_controller;
        }
    }
}
