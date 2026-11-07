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
            CorpusCategoryFilter::Spell => ct.is_spell(),
            CorpusCategoryFilter::Trap => ct.is_trap(),
            CorpusCategoryFilter::ExtraDeck => ct.is_extra_deck(),
            CorpusCategoryFilter::Pendulum => ct.is_pendulum(),
        }
    }
}

/// Supported card sort fields across the Card Database Explorer (`/browse`) and `RequirementDrawerView`.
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
        (CorpusCategoryFilter::Spell, "Spells"),
        (CorpusCategoryFilter::Trap, "Traps"),
        (CorpusCategoryFilter::ExtraDeck, "Extra Deck"),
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
            CorpusCategoryFilter::ExtraDeck => Self::EXTRA_DECK_FRAME_OPTIONS,
            _ => Self::MONSTER_FRAME_OPTIONS,
        }
    }

    #[inline]
    pub const fn allowed_abilities_for_frame(frame: CardType) -> CardType {
        match frame {
            CardType::LINK | CardType::XYZ => CardType::empty(),
            CardType::NORMAL | CardType::SYNCHRO | CardType::FUSION => CardType::TUNER,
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
            frame_allowed & CardType::TUNER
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
            if self.category == CorpusCategoryFilter::ExtraDeck
                && flag.intersects(CardType::NORMAL | CardType::EFFECT | CardType::RITUAL)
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
                if self.category == CorpusCategoryFilter::ExtraDeck
                    && valid_f.intersects(CardType::NORMAL | CardType::EFFECT | CardType::RITUAL)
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
                self.sanitize_intra_monster_facets();
            }
            CorpusCategoryFilter::ExtraDeck => {
                self.sub_categories.clear();
                self.card_type_mask
                    .remove(CardType::NORMAL | CardType::EFFECT | CardType::RITUAL);
                self.sanitize_intra_monster_facets();
            }
            CorpusCategoryFilter::Pendulum => {
                self.sub_categories.clear();
                self.card_type_mask.remove(CardType::LINK);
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
    let item = alt((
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
    })
}

impl<'a> ParsedRequirementNP<'a> {
    /// Returns true if this NP has at least one constraining filter (Level/Rank/Link, Attribute, Race, Stat,
    /// compound `Tuner`/`non-Tuner` + `SubType`, specific Monster/Spell/Trap SubType, or Quoted Archetype).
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
                        | NPItem::Quoted(..)
                )
            })
    }

    /// Returns true when an unquoted NP has a specific compound or level/stat/subtype constraint
    /// (excluding bare single-Race or single-Attribute generic monster filters like `1 Wyrm monster`).
    pub fn has_specific_disjunct_constraint(&self) -> bool {
        if !self.post_stats.is_empty() || self.head_cat == HeadCategory::Tuner {
            return true;
        }
        if self.items.iter().any(|item| {
            matches!(
                item,
                NPItem::Level(..)
                    | NPItem::Tuner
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

    /// Builds the `CardCategoryFilter` list for this NP's subtypes and head category.
    pub fn resolve_categories(&self) -> Vec<CardCategoryFilter> {
        let mut sub_cats = Vec::new();
        for item in &self.items {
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

        let cats = self.resolve_categories();
        let has_specific_cat = cats.iter().any(|c| {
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
        if filters.is_empty() && exclusions.is_empty() && !has_specific_cat {
            return None;
        }

        match cats.as_slice() {
            [single] => {
                if filters.is_empty() && has_specific_cat {
                    let parent_cat = match self.head_cat {
                        HeadCategory::Spell => CardCategoryFilter::Spell,
                        HeadCategory::Trap => CardCategoryFilter::Trap,
                        _ => CardCategoryFilter::Monster,
                    };
                    filters.push(CardQuery::Category(parent_cat));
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
                    many.iter().copied().map(CardQuery::Category).collect(),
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
            if let Some(ex_q) = resolve_except_name_query(ex_name, index) {
                final_query = wrap_with_exclusion(final_query, ex_q);
            }
        }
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
        let conjunctive_pre = if matches!(pre_slice.last(), Some(NPItem::Connector)) {
            &[][..]
        } else {
            pre_slice
        };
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
                    let seg_has_level = seg.iter().any(|item| matches!(item, NPItem::Level(..)));
                    if !conjunctive_pre.is_empty() && !seg_has_level {
                        let mut combined = Vec::with_capacity(conjunctive_pre.len() + seg.len());
                        combined.extend_from_slice(conjunctive_pre);
                        combined.extend_from_slice(seg);
                        if let Some(q) =
                            self.build_unquoted_query_from_slice(&combined, false, index)
                        {
                            out.push(q);
                        }
                    } else if let Some(q) = self.build_unquoted_query_from_slice(seg, false, index)
                    {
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
            if let Some(ex_q) = resolve_except_name_query(ex_name, index) {
                arch_query = wrap_with_exclusion(arch_query, ex_q);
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
        if !level_constraints.is_empty() {
            prefix_parts.push(format_level_constraints_label(&level_constraints));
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

/// Resolves the enclosing `ParsedRequirementNP`'s compound archetype label when the quoted
/// archetype at `span` in `raw_text` has compound modifiers (e.g., `Level 4 or lower "Appliancer" monster`
/// or `Level 4 "Springans" monsters`).
pub fn resolve_archetype_compound_label_in_text(
    raw_text: &str,
    span: Span,
    arch_name: &str,
    category_suffix: &str,
) -> Option<String> {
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
    let np = nps.iter().find(|np| {
        np.items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(_, sp) if *sp == rel_span))
    })?;
    let compound = np.format_compound_archetype_label(arch_name, category_suffix);
    if compound != format_archetype_label(arch_name, category_suffix) {
        Some(compound)
    } else {
        None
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

/// Scans `tokens` for all `ParsedRequirementNP` spans using `winnow`.
pub(crate) fn scan_clause_nps<'a>(tokens: &[SpannedToken<'a>]) -> Vec<ParsedRequirementNP<'a>> {
    let mut nps = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        // Also scan appositive parenthesized requirement lists like
        // `(1 Level 8 or higher Tuner and 1 non-Tuner Synchro Monster)` or `(1 Psychic-Type Tuner and 1 Psychic-Type non-Tuner)`
        if !tokens[i].in_paren && tokens[i].tok == Token::LParen {
            if let Some(rparen_rel) = tokens[i + 1..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::RParen)
            {
                let inner = &tokens[i + 1..i + 1 + rparen_rel];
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
                            | Token::Quoted
                    )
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
                    let unparen_inner: Vec<SpannedToken<'a>> = inner
                        .iter()
                        .copied()
                        .map(|mut t| {
                            t.in_paren = false;
                            t
                        })
                        .collect();
                    nps.extend(scan_clause_nps(&unparen_inner));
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
            nps.push(np);
            i += consumed.max(1);
        } else {
            i += 1;
        }
    }
    nps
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
            NPItem::Level(..) | NPItem::Attr(_) | NPItem::Race(_) | NPItem::SubType(_)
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
    extract_queries_from_clause_with_anchor_info_tokens(
        clause_text,
        tokens,
        quoted_regions,
        sentence_prefix,
        index,
    )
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
    extract_queries_from_clause_with_anchor_info_tokens(
        clause_text,
        &tokens,
        &quoted_regions,
        sentence_prefix,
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
    let mut results: Vec<(String, CardQuery, bool)> = Vec::new();

    // 1. Extract "that mentions \"X\"" / "that specifically lists [the card] \"X\"" requirements using `logos` + `winnow`
    let mut mention_results = Vec::new();
    extract_mentions_queries(
        tokens,
        clause_text,
        sentence_prefix,
        index,
        &mut mention_results,
    );
    for (lbl, q) in mention_results {
        results.push((lbl, q, true));
    }

    // Scan all compositional `CardRequirementNP` phrases in the token stream
    let mut nps = scan_clause_nps(tokens);
    if nps.is_empty() && contains_ignore_ascii_case(sentence_prefix, "following monsters") {
        if let Some(bullet_np) = parse_headless_monster_bullet_np(tokens) {
            nps.push(bullet_np);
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
                        let base_q = final_q.clone();
                        final_q = attach_except_clause_with_tokens(final_q, after_tokens, index);
                        if final_q == base_q && !sentence_prefix.is_empty() {
                            final_q =
                                attach_bullet_intro_except_clause(final_q, sentence_prefix, index);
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
                    let base_query = if is_in_its_text && setcode.is_none() {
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
                    let mut final_q =
                        attach_except_clause_with_tokens(base_query.clone(), after_tokens, index);
                    if final_q == base_query && !sentence_prefix.is_empty() {
                        final_q =
                            attach_bullet_intro_except_clause(final_q, sentence_prefix, index);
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
                    (lbl, final_q)
                }
            };
            if !results.iter().any(|(l, _, _)| l == &label) {
                results.push((label, final_query, true));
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
                        if !results.iter().any(|(l, _, _)| l == &label) {
                            results.push((label, final_query, true));
                        }
                    }
                }
            }
        }
    }

    // 3. Extract unquoted `CardRequirementNP` queries (Level/Rank/Link, Attribute, Race, ATK/DEF Stat, SubType, Except)
    //    and any unquoted disjunct branches inside mixed NPs (e.g., `1 "Elemental HERO", "Neo-Spacian", or Level 10 monster`
    //    or `"Red-Eyes Black Dragon" or 1 Dragon Effect Monster`)
    for np in &nps {
        if is_np_followed_by_mentions_clause(np, tokens)
            || is_np_prohibited_or_effect_reference(np, tokens)
        {
            continue;
        }
        let has_quoted = np
            .items
            .iter()
            .any(|item| matches!(item, NPItem::Quoted(..)));
        if !has_quoted && np.has_constraining_filter() {
            if let Some((label, q)) = np.build_unquoted_query(index) {
                let is_disjoined_with_anchor = np.has_specific_disjunct_constraint()
                    && is_np_disjoined_with_anchor(np, tokens);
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
            )
        });

    if let Some(after_idx) = tokens.iter().position(|t| t.span.start >= np.span.end) {
        if let Some(next_tok) = tokens.get(after_idx) {
            if !next_tok.in_paren && next_tok.slice.to_ascii_lowercase().starts_with("effect") {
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
                    || tokens[det_idx - 1].slice.eq_ignore_ascii_case("other"))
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
            if prev.slice.eq_ignore_ascii_case("unless") {
                break;
            }
            if prev.tok == Token::Except && idx - 1 < np_idx - 1 {
                let mut has_passive_cannot_be = false;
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
                    if (t.slice.eq_ignore_ascii_case("cannot")
                        || t.slice.eq_ignore_ascii_case("can't"))
                        && tokens
                            .get(k + 1)
                            .is_some_and(|next| next.slice.eq_ignore_ascii_case("be"))
                    {
                        has_passive_cannot_be = true;
                        break;
                    }
                }
                let is_except_by_or_with = tokens.get(idx).is_some_and(|next| {
                    next.slice.eq_ignore_ascii_case("by") || next.slice.eq_ignore_ascii_case("with")
                });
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
                    ) || t.slice.to_ascii_lowercase().contains("summon")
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
        0 => extract_queries_from_clause_with_tokens(line_text, tokens, quoted_regions, "", index)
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
    if !tokens
        .iter()
        .any(|t| matches!(t.tok, Token::InItsText | Token::MentionsMarker))
    {
        return;
    }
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
        let before_q_res = attach_except_clause(base_query.clone(), before_marker, index);
        if before_q_res != base_query || sentence_prefix.is_empty() {
            before_q_res
        } else {
            attach_bullet_intro_except_clause(base_query, sentence_prefix, index)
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

fn resolve_except_name_query(ex_name: &str, index: &CardIndex) -> Option<CardQuery> {
    if is_token_entity_name(&ex_name.to_ascii_lowercase()) {
        return None;
    }
    if let Some(ex_id) = index.lookup_card_id_by_name(ex_name) {
        Some(CardQuery::NamedCard(ex_id))
    } else if let Some(sc) = index.lookup_archetype_setcode(ex_name) {
        Some(CardQuery::Archetype {
            name: ex_name.to_string(),
            setcode: Some(sc),
        })
    } else {
        Some(CardQuery::Archetype {
            name: ex_name.to_string(),
            setcode: None,
        })
    }
}

fn attach_bullet_intro_except_clause(
    base: CardQuery,
    sentence_prefix: &str,
    index: &CardIndex,
) -> CardQuery {
    let bytes = sentence_prefix.as_bytes();
    let needle = b"following";
    if let Some(pos) = bytes
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
    {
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
pub fn bound_verb_arg_end(tokens: &[SpannedToken<'_>], pos: usize, next_pos: usize) -> usize {
    let raw_end = next_pos.min(tokens.len());
    if pos + 1 >= raw_end {
        return raw_end;
    }
    for idx in (pos + 1)..raw_end {
        let t = &tokens[idx];
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["if", "when", "while", "unless", "so"])
            && !tokens[idx - 1].is_any_word(&["even", "and"])
        {
            let mut end = idx;
            while end > pos + 1
                && !tokens[end - 1].in_paren
                && (tokens[end - 1].tok == Token::Comma
                    || matches!(tokens[end - 1].tok, Token::Or | Token::And | Token::AndOr))
            {
                end -= 1;
            }
            return end;
        }
        if matches!(t.tok, Token::Or | Token::And | Token::AndOr) {
            if let Some(nt) = tokens.get(idx + 1) {
                if !nt.in_paren
                    && (nt.is_any_word(&["you", "each", "both", "neither"])
                        || (nt.is_word("your")
                            && tokens
                                .get(idx + 2)
                                .is_some_and(|n2| n2.is_any_word(&["opponent", "opponent's"]))))
                {
                    let mut end = idx;
                    if end > pos + 1
                        && !tokens[end - 1].in_paren
                        && tokens[end - 1].tok == Token::Comma
                    {
                        end -= 1;
                    }
                    return end;
                }
            }
        }
    }
    raw_end
}

/// Returns `true` when the leading verb/subject of `tokens` uses a 3rd-person singular verb
/// (`"draws"`, `"discards"`, `"sends"`, `"banishes"`, `"shuffles"`, `"returns"`, `"adds"`,
/// `"tributes"`, `"chooses"`, `"takes"`, `"gains"`, `"loses"`) or anaphoric player subject
/// (`"they"`, `"that player"`, `"its owner"`), indicating subject ellipsis from the preceding
/// sub-clause's `ClauseActor::Opponent` or `ClauseActor::Both` (e.g. *Hand Destruction*:
/// `"Each player sends 2 cards from their hand to the GY, then draws 2 cards."`).
pub fn starts_with_third_person_verb(tokens: &[SpannedToken<'_>]) -> bool {
    let slice = crate::visualizer::skip_leading_condition_clause(tokens);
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

fn strip_leading_timing_and_condition<'a>(
    tokens: &'a [SpannedToken<'a>],
) -> &'a [SpannedToken<'a>] {
    let mut slice = crate::visualizer::skip_leading_condition_clause(tokens);
    if slice
        .first()
        .is_some_and(|t| !t.in_paren && t.is_any_word(&["during", "at", "once", "for"]))
    {
        let is_timing_or_for_each = !slice[0].is_word("for")
            || slice
                .get(1)
                .is_some_and(|n| n.is_any_word(&["each", "every"]));
        if is_timing_or_for_each {
            if let Some(comma_idx) = slice[..slice.len().min(14)]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::Comma)
            {
                if comma_idx + 1 < slice.len() {
                    slice =
                        crate::visualizer::skip_leading_condition_clause(&slice[comma_idx + 1..]);
                }
            }
        }
    }
    slice
}

fn is_actor_verb_follower(tok: &SpannedToken<'_>) -> bool {
    matches!(tok.tok, Token::ActionVerb(_))
        || tok.is_any_word(&[
            "can",
            "cannot",
            "can't",
            "may",
            "must",
            "will",
            "also",
            "then",
            "immediately",
            "draws",
            "draw",
            "discards",
            "discard",
            "sends",
            "send",
            "banishes",
            "banish",
            "shuffles",
            "shuffle",
            "returns",
            "return",
            "adds",
            "add",
            "tributes",
            "tribute",
            "chooses",
            "choose",
            "selects",
            "select",
            "reveals",
            "reveal",
            "excavates",
            "excavate",
            "looks",
            "look",
            "gains",
            "gain",
            "loses",
            "lose",
            "takes",
            "take",
            "places",
            "place",
            "sets",
            "set",
            "special",
            "normal",
            "inflicts",
            "inflict",
            "applies",
            "apply",
            "activates",
            "activate",
            "declares",
            "declare",
            "destroys",
            "destroy",
        ])
}

fn match_subject_np_before_verb(
    slice: &[SpannedToken<'_>],
    idx: usize,
) -> Option<(ClauseActor, usize)> {
    let t = slice.get(idx)?;
    if t.in_paren {
        return None;
    }
    if idx > 0 {
        let prev = &slice[idx - 1];
        if !prev.in_paren
            && prev.is_any_word(&[
                "to", "from", "of", "by", "with", "for", "against", "than", "as", "attack",
                "attacks", "damage", "inflict", "inflicts", "except", "in", "on", "into", "onto",
                "at",
            ])
        {
            return None;
        }
    }

    let (actor, mut cur) = if t.is_word("you") {
        (ClauseActor::You, idx + 1)
    } else {
        let n1 = slice.get(idx + 1).filter(|n| !n.in_paren)?;
        if t.is_any_word(&["each", "both", "either", "neither"])
            && n1.is_any_word(&["player", "players"])
        {
            (ClauseActor::Both, idx + 2)
        } else if (t.is_any_word(&["your", "the"]) && n1.is_word("opponent"))
            || (t.is_any_word(&["its", "their"]) && n1.is_any_word(&["owner", "controller"]))
            || (t.is_word("that") && n1.is_any_word(&["player", "owner", "controller"]))
        {
            (ClauseActor::Opponent, idx + 2)
        } else if t.is_word("that")
            && n1.is_any_word(&["card's", "monster's"])
            && slice
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["owner", "controller"]))
        {
            (ClauseActor::Opponent, idx + 3)
        } else if t.is_word("the")
            && n1.is_any_word(&["player", "owner", "controller"])
            && slice
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["who", "that"]))
        {
            (ClauseActor::Opponent, idx + 2)
        } else {
            return None;
        }
    };

    while cur < slice.len() {
        let ct = &slice[cur];
        if ct.in_paren {
            cur += 1;
            continue;
        }
        if ct.is_word("with")
            && slice.get(cur + 1).is_some_and(|n1| n1.is_word("a"))
            && slice.get(cur + 2).is_some_and(|n2| n2.is_word("hand"))
        {
            cur += 3;
            continue;
        }
        if ct.is_any_word(&["who", "that"]) {
            let mut rel = cur + 1;
            if rel < slice.len()
                && slice[rel].is_any_word(&[
                    "was", "were", "is", "are", "has", "have", "had", "did", "does", "can",
                    "could", "would", "special", "normal", "flip",
                ])
            {
                rel += 1;
            }
            if rel < slice.len() {
                rel += 1;
            }
            let limit = slice.len().min(rel + 6);
            for (k_off, tk) in slice[rel..limit].iter().enumerate() {
                if tk.in_paren {
                    continue;
                }
                if matches!(tk.tok, Token::Comma | Token::Semicolon | Token::Colon) {
                    break;
                }
                if is_actor_verb_follower(tk) {
                    return Some((actor, rel + k_off));
                }
            }
            return None;
        }
        if ct.is_any_word(&[
            "randomly",
            "immediately",
            "also",
            "then",
            "first",
            "currently",
        ]) {
            cur += 1;
            continue;
        }
        break;
    }

    if slice.get(cur).is_some_and(is_actor_verb_follower) {
        Some((actor, cur))
    } else {
        None
    }
}

/// Resolves the grammatical subject (`ClauseActor`) and whether the clause uses causative
/// `"make your opponent <verb>"`.
pub fn resolve_clause_actor(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
) -> (ClauseActor, bool) {
    let slice = strip_leading_timing_and_condition(tokens);

    // 1. Check causative `"make your opponent"` / `"make each player"` / `"make both players"`
    for idx in 0..slice.len().saturating_sub(2) {
        let t = &slice[idx];
        if t.in_paren || !t.is_any_word(&["make", "makes"]) {
            continue;
        }
        let n1 = &slice[idx + 1];
        let n2 = &slice[idx + 2];
        if n1.is_word("your") && n2.is_word("opponent") {
            return (ClauseActor::Opponent, true);
        }
        if (n1.is_word("each") && n2.is_word("player"))
            || (n1.is_word("both") && n2.is_word("players"))
        {
            return (ClauseActor::Both, false);
        }
    }

    // 2. Scan subject window before the main verb in `slice`
    let scan_limit = slice.len().min(12);
    for idx in 0..scan_limit {
        let t = &slice[idx];
        if t.in_paren {
            continue;
        }
        if let Some((actor, _)) = match_subject_np_before_verb(slice, idx) {
            return (actor, false);
        }
        if matches!(t.tok, Token::ActionVerb(_)) {
            break;
        }
    }

    // 3. If `tokens` is a sub-slice starting at an `ActionVerb` inside `full_tokens` (e.g. second verb
    //    in `"..., or your opponent can Special Summon..."`), check the tokens immediately preceding `tokens[0]`,
    //    stopping at any coordinating conjunction (`and`/`or`/`then`) or clause delimiter.
    if let Some(first_tok) = tokens.first() {
        if let Some(full_pos) = full_tokens
            .iter()
            .position(|ft| ft.span.start == first_tok.span.start)
        {
            if full_pos >= 2 {
                let min_start = full_pos.saturating_sub(6);
                let mut pre_start = full_pos;
                while pre_start > min_start {
                    let prev = &full_tokens[pre_start - 1];
                    if !prev.in_paren
                        && (matches!(
                            prev.tok,
                            Token::And
                                | Token::Or
                                | Token::AndOr
                                | Token::Comma
                                | Token::Semicolon
                                | Token::Colon
                        ) || prev.is_any_word(&["and", "or", "then", "also", "otherwise"]))
                    {
                        break;
                    }
                    pre_start -= 1;
                }
                for idx in pre_start..full_pos {
                    if let Some((actor, _)) = match_subject_np_before_verb(full_tokens, idx) {
                        if actor != ClauseActor::You {
                            return (actor, false);
                        }
                    }
                }
            }
        }
    }

    (ClauseActor::You, false)
}

#[derive(Debug, Clone, Copy, Default)]
struct PhraseControllerSignals {
    player: bool,
    opp: bool,
    either: bool,
    self_card: bool,
    generic_field: bool,
    inherits_owner: bool,
}

impl PhraseControllerSignals {
    #[inline]
    const fn resolve(self, allow_generic_field: bool) -> TargetController {
        if self.either || (self.player && self.opp) {
            TargetController::Either
        } else if self.opp {
            TargetController::OpponentControl
        } else if self.player {
            TargetController::SelfControl
        } else if self.self_card {
            TargetController::SelfCard
        } else if allow_generic_field && self.generic_field {
            TargetController::AllOnField
        } else {
            TargetController::Any
        }
    }
}

fn is_opponent_non_card_noun(tokens: &[SpannedToken<'_>], opp_idx: usize) -> bool {
    let Some(next) = tokens.get(opp_idx + 1) else {
        return false;
    };
    if next.is_word("attack")
        && tokens
            .get(opp_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["position", "positions"]))
    {
        return false;
    }
    if next.is_any_word(&[
        "turn",
        "lp",
        "life",
        "effect",
        "effects",
        "activation",
        "activations",
        "attack",
        "attacks",
        "direct",
    ]) {
        return true;
    }
    if next.is_any_word(&["card", "monster", "spell", "trap", "spell/trap"])
        && tokens
            .get(opp_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["effect", "effects", "activation"]))
    {
        return true;
    }
    false
}

fn clause_mentions_opponent_card_or_zone(full_tokens: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in full_tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_word("opponent") {
            let prev_is_non_zone = idx > 0
                && full_tokens[idx - 1].is_any_word(&["damage", "inflict", "attack", "attacks"]);
            if !prev_is_non_zone {
                return true;
            }
        } else if t.is_word("opponent's") && !is_opponent_non_card_noun(full_tokens, idx) {
            return true;
        }
    }
    false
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

fn bound_trailing_subordinate_clauses<'a>(
    tokens: &'a [SpannedToken<'a>],
) -> &'a [SpannedToken<'a>] {
    let has_later_from_or_to = |after_idx: usize| -> bool {
        tokens[after_idx..]
            .iter()
            .any(|ft| !ft.in_paren && ft.is_any_word(&["from", "to", "into", "onto"]))
    };
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren || idx == 0 {
            continue;
        }
        if (t.is_word("for") && tokens.get(idx + 1).is_some_and(|n| n.is_word("each")))
            || (t.is_word("equal") && tokens.get(idx + 1).is_some_and(|n| n.is_word("to")))
            || t.is_word("equals")
            || (t.tok == Token::UpToKw
                && tokens.get(idx + 1).is_some_and(|n| n.is_word("the"))
                && tokens.get(idx + 2).is_some_and(|n| n.is_word("number")))
            || t.is_any_word(&["until", "unless"])
            || (t.is_word("so")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["they", "that", "you", "each", "both"])))
            || (t.is_any_word(&["if", "when", "while"])
                && !tokens[idx - 1].is_any_word(&["even", "and"]))
            || (t.is_word("but")
                && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("not"))
                && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("more")))
            || (t.is_word("than") && !has_later_from_or_to(idx + 1))
            || (t.is_word("with")
                && !has_later_from_or_to(idx + 1)
                && tokens.get(idx + 1).is_some_and(|n1| {
                    (n1.is_word("the") && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("same")))
                        || n1.is_any_word(&[
                            "equal",
                            "lower",
                            "higher",
                            "less",
                            "greater",
                            "different",
                        ])
                        || (n1.is_any_word(&["a", "an"])
                            && tokens.get(idx + 2).is_some_and(|n2| {
                                n2.is_any_word(&[
                                    "equal",
                                    "lower",
                                    "higher",
                                    "less",
                                    "greater",
                                    "different",
                                ])
                            }))
                }))
        {
            return &tokens[..idx];
        }
    }
    tokens
}

/// Resolves phrase-scoped source controller, destination controller, grammatical actor,
/// owner-inheritance flag, and anaphoric object flag for a clause or verb slice.
pub fn resolve_clause_location_semantics(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    allow_source_default_field: bool,
) -> ClauseLocationSemantics {
    let (actor, has_causative_make_opponent) = resolve_clause_actor(tokens, full_tokens);
    let clause_mentions_opponent = clause_mentions_opponent_card_or_zone(full_tokens);

    let stripped = strip_leading_timing_and_condition(tokens);
    let scan_tokens = bound_trailing_subordinate_clauses(stripped);

    let mut src_signals = PhraseControllerSignals::default();
    let mut dst_signals = PhraseControllerSignals::default();
    let mut in_dest_prep = false;

    // 1. Scan `(from ...)` parentheticals in `tokens` (e.g. `(from your hand)`, `(from your Extra Deck)`)
    let mut in_paren_from = false;
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren {
            if t.is_word("from") {
                in_paren_from = true;
            } else if in_paren_from {
                if t.is_word("either") {
                    src_signals.either = true;
                } else if t.is_any_word(&["opponent", "opponent's"]) {
                    src_signals.opp = true;
                } else if t.is_word("your")
                    && !tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.is_any_word(&["opponent", "opponent's"]))
                {
                    src_signals.player = true;
                }
            }
        } else {
            in_paren_from = false;
        }
    }

    // Check if `scan_tokens` has any explicit `"to"` / `"into"` / `"onto"` / `"on top/bottom of"`
    let has_later_to_prep = |from_idx: usize| -> bool {
        (from_idx..scan_tokens.len()).any(|k| {
            !scan_tokens[k].in_paren
                && (is_destination_to_transition(scan_tokens, k)
                    || (scan_tokens[k].is_word("on")
                        && scan_tokens
                            .get(k + 1)
                            .is_some_and(|n| n.is_any_word(&["top", "bottom"]))
                        && scan_tokens.get(k + 2).is_some_and(|n| n.is_word("of"))))
        })
    };

    // 2. Scan top-level tokens in `scan_tokens`
    let mut is_anaphoric_object = false;
    for (idx, t) in scan_tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }

        // Preposition state transitions
        if is_destination_to_transition(scan_tokens, idx)
            || (t.is_word("on")
                && scan_tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["top", "bottom"]))
                && scan_tokens.get(idx + 2).is_some_and(|n| n.is_word("of")))
        {
            in_dest_prep = true;
        } else if t.is_any_word(&["from", "at"]) {
            in_dest_prep = false;
        } else if t.is_any_word(&["in", "on"]) {
            let is_position_phrase = scan_tokens.get(idx + 1).is_some_and(|n| {
                n.is_any_word(&["face-up", "face-down", "attack", "defense", "battle"])
            });
            if !is_position_phrase {
                let preceded_by_place_verb = scan_tokens[..idx].iter().any(|pt| {
                    !pt.in_paren
                        && (matches!(
                            pt.tok,
                            Token::ActionVerb(ActionVerbToken::Place | ActionVerbToken::Set)
                        ) || pt.is_any_word(&[
                            "place",
                            "places",
                            "placed",
                            "put",
                            "puts",
                            "set",
                            "sets",
                            "activate",
                            "activates",
                        ]))
                });
                let followed_by_field_or_st_zone = scan_tokens
                    [idx + 1..scan_tokens.len().min(idx + 6)]
                    .iter()
                    .any(|nt| {
                        matches!(
                            nt.tok,
                            Token::Zone(
                                DuelZone::Field | DuelZone::SpellTrapZone | DuelZone::MonsterZone
                            )
                        ) || nt.is_any_word(&["pendulum", "zone", "zones", "field"])
                    });
                if preceded_by_place_verb
                    && followed_by_field_or_st_zone
                    && !has_later_to_prep(idx + 1)
                {
                    in_dest_prep = true;
                }
            }
        }

        // Detect anaphoric object references
        if !in_dest_prep
            && (t.is_any_word(&["it", "them", "both", "revealed", "excavated"])
                || (t.tok == Token::That
                    && scan_tokens.get(idx + 1).is_some_and(|n| {
                        n.is_any_word(&[
                            "target",
                            "targeted",
                            "monster",
                            "card",
                            "chosen",
                            "destroyed",
                        ])
                    }))
                || (t.is_word("those")
                    && scan_tokens.get(idx + 1).is_some_and(|n| {
                        n.is_any_word(&["targets", "targeted", "monsters", "cards"])
                    }))
                || (t.is_word("the")
                    && scan_tokens.get(idx + 1).is_some_and(|n| {
                        n.is_any_word(&["targeted", "chosen", "rest", "remaining", "other"])
                    }))
                || (t.is_word("by")
                    && scan_tokens.get(idx + 1).is_some_and(|n| n.is_word("this"))
                    && scan_tokens
                        .get(idx + 2)
                        .is_some_and(|n| n.is_word("effect")))
                || (matches!(t.tok, Token::Number(1))
                    && scan_tokens.get(idx + 1).is_some_and(|n| n.is_word("of"))
                    && scan_tokens
                        .get(idx + 2)
                        .is_some_and(|n| n.is_any_word(&["them", "those"]))))
        {
            is_anaphoric_object = true;
        }

        let sig = if in_dest_prep {
            &mut dst_signals
        } else {
            &mut src_signals
        };

        // `Either` / `Both` signals
        if (t.is_word("either")
            && !(idx > 0 && scan_tokens[idx - 1].is_word("during"))
            && scan_tokens.get(idx + 1).is_some_and(|n| {
                matches!(n.tok, Token::Zone(_))
                    || n.is_any_word(&[
                        "field",
                        "side",
                        "gy",
                        "graveyard",
                        "hand",
                        "deck",
                        "extra",
                        "player's",
                        "banished",
                        "monster",
                        "spell",
                    ])
            }))
            || (t.is_word("both")
                && scan_tokens.get(idx + 1).is_some_and(|n| {
                    n.is_any_word(&[
                        "players'",
                        "fields",
                        "gys",
                        "graveyards",
                        "hands",
                        "decks",
                        "sides",
                    ])
                }))
            || (t.is_word("each")
                && !(idx > 0 && scan_tokens[idx - 1].is_word("for"))
                && scan_tokens.get(idx + 1).is_some_and(|n| {
                    n.is_any_word(&["player's", "gy", "graveyard", "field", "side"])
                }))
            || (t.is_word("the")
                && scan_tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["gys", "graveyards", "fields"])))
        {
            sig.either = true;
        }

        // `Opponent` signals
        if (t.is_word("opponent")
            && (scan_tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_word("controls"))
                || (scan_tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_word("currently"))
                    && scan_tokens
                        .get(idx + 2)
                        .is_some_and(|n| n.is_word("controls")))))
            || (t.is_word("opponent's") && !is_opponent_non_card_noun(scan_tokens, idx))
            || (t.is_word("attacking")
                && scan_tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["monster", "monsters"]))
                && !(idx > 0 && scan_tokens[idx - 1].is_word("your")))
        {
            sig.opp = true;
        } else if t.is_word("they")
            && scan_tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_any_word(&["control", "controlled"]))
        {
            if actor == ClauseActor::Both {
                sig.either = true;
            } else if actor == ClauseActor::Opponent || clause_mentions_opponent {
                sig.opp = true;
            }
        } else if t.is_word("their")
            && (1..=3).any(|offset| {
                let Some(cand) = scan_tokens.get(idx + offset) else {
                    return false;
                };
                if cand.in_paren {
                    return false;
                }
                let intervening_ok = (1..offset).all(|k| {
                    let m = &scan_tokens[idx + k];
                    !m.in_paren
                        && !matches!(
                            m.tok,
                            Token::Comma
                                | Token::Semicolon
                                | Token::Colon
                                | Token::ActionVerb(_)
                                | Token::And
                                | Token::Or
                                | Token::AndOr
                        )
                        && !m.is_any_word(&[
                            "effect",
                            "effects",
                            "activation",
                            "turn",
                            "turns",
                            "phase",
                            "lp",
                            "life",
                            "atk",
                            "def",
                            "level",
                            "rank",
                            "damage",
                            "battle",
                            "to",
                            "from",
                            "in",
                            "on",
                            "of",
                            "by",
                            "with",
                            "is",
                            "are",
                            "was",
                            "were",
                        ])
                });
                intervening_ok
                    && (matches!(cand.tok, Token::Zone(_) | Token::HeadCategory(_))
                        || cand.is_any_word(&[
                            "hand",
                            "deck",
                            "extra",
                            "gy",
                            "graveyard",
                            "field",
                            "monster",
                            "monsters",
                            "card",
                            "cards",
                            "spell",
                            "trap",
                            "banished",
                            "side",
                            "possession",
                        ]))
            })
        {
            if actor == ClauseActor::Both {
                sig.either = true;
            } else if actor == ClauseActor::Opponent
                || (clause_mentions_opponent && !sig.player && !in_dest_prep)
                || (clause_mentions_opponent && in_dest_prep)
            {
                sig.opp = true;
            }
        }

        // `Player` signals
        if t.is_word("you")
            && (scan_tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_any_word(&["control", "controlled", "drew"]))
                || (scan_tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_word("currently"))
                    && scan_tokens
                        .get(idx + 2)
                        .is_some_and(|n| n.is_word("control"))))
        {
            sig.player = true;
        } else if t.is_word("your") {
            let next_opt = scan_tokens.get(idx + 1);
            let is_opp = next_opt.is_some_and(|n| n.is_any_word(&["opponent", "opponent's"]));
            let is_non_zone = next_opt.is_some_and(|n| {
                n.is_any_word(&[
                    "turn",
                    "lp",
                    "life",
                    "effect",
                    "effects",
                    "activation",
                    "phase",
                    "normal",
                ])
            }) || scan_tokens
                .get(idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["phase", "phases"]));
            if !is_opp && !is_non_zone {
                sig.player = true;
            }
        } else if t.is_word("this")
            && scan_tokens.get(idx + 1).is_some_and(|n| {
                n.is_any_word(&[
                    "card", "monster", "spell", "trap", "card's", "synchro", "xyz", "fusion",
                    "link", "ritual", "pendulum", "tuner",
                ])
            })
        {
            let preceded_by_modifier = idx > 0
                && scan_tokens[idx - 1].is_any_word(&["except", "other", "than", "in", "by"]);
            let followed_by_points_to = scan_tokens
                .get(idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["points", "pointed"]));
            if !preceded_by_modifier && !followed_by_points_to {
                if in_dest_prep {
                    sig.player = true;
                } else {
                    sig.self_card = true;
                    if scan_tokens
                        .get(idx + 2)
                        .is_some_and(|n2| n2.tok == Token::And)
                        || (idx > 0 && scan_tokens[idx - 1].is_word("both"))
                    {
                        sig.player = true;
                    }
                }
            }
        }

        // Unqualified `"on the field"` / `"from the field"` in source phrase
        if !in_dest_prep
            && t.is_any_word(&["on", "from"])
            && scan_tokens.get(idx + 1).is_some_and(|n| n.is_word("the"))
            && scan_tokens.get(idx + 2).is_some_and(|n| n.is_word("field"))
        {
            let is_self_on_field = idx >= 2
                && (scan_tokens[idx - 1].is_word("card's")
                    || (scan_tokens[idx - 1].is_word("is")
                        && scan_tokens[idx - 2].is_any_word(&["card", "monster"])));
            if !is_self_on_field {
                sig.generic_field = true;
            }
        }

        // Destination owner-inheriting definite articles (`"to the hand/Deck/Extra Deck/GY"`, `"to its owner's ..."`)
        if in_dest_prep
            && (t.is_any_word(&["owner's", "owners'"])
                || (t.is_word("the")
                    && scan_tokens.get(idx + 1).is_some_and(|n| {
                        matches!(
                            n.tok,
                            Token::Zone(
                                DuelZone::Hand
                                    | DuelZone::Deck
                                    | DuelZone::ExtraDeck
                                    | DuelZone::GY
                            )
                        ) || n.is_any_word(&["hand", "deck", "extra", "gy", "graveyard"])
                    })))
        {
            sig.inherits_owner = true;
        }
    }

    ClauseLocationSemantics {
        actor,
        has_causative_make_opponent,
        explicit_from_controller: src_signals.resolve(allow_source_default_field),
        explicit_to_controller: dst_signals.resolve(false),
        dest_inherits_source_owner: dst_signals.inherits_owner,
        is_anaphoric_object,
    }
}

/// Resolves initial `(from_controller, to_controller, affected_controller)` for a `VisualStep`
/// during Pass 3B step construction (`into_visual_step`).
#[allow(clippy::too_many_arguments)]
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
        );

    let sem = resolve_clause_location_semantics(bounded_tokens, full_tokens, allow_default_field);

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
            } else {
                TargetController::Any
            }
        }
        StepTiming::Target => from_controller,
        StepTiming::Condition | StepTiming::Resolution => {
            if action == ActionKind::RecoverLP {
                match sem.actor {
                    ClauseActor::Both => TargetController::AllOnField,
                    ClauseActor::Opponent => TargetController::OpponentControl,
                    ClauseActor::You => TargetController::Any,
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
            && !matches!(step.action, ActionKind::DamageLP | ActionKind::RecoverLP)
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
