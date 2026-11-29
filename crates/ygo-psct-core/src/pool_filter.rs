//! Context-aware card-pool capabilities, filter sanitization, archetype combobox ranking,
//! and faceted `CardSummary` pool filtering.
//!
//! Pure-Rust domain logic consumed directly by UI/WASM filter panels and drawers.

use std::cmp::Reverse;

use crate::archetype::{
    contains_word_bounded_ignore_ascii_case, starts_with_ignore_ascii_case, ArchetypeRegistry,
    PreparedArchetypeFilter, ResolvedArchetype,
};
use crate::db::{CardIndex, CardSummary};
use crate::fuzzy::{match_tier_name, MatchTier, PreparedQuery};
use crate::query::{
    compare_sortable_cards, contains_ignore_ascii_case, CardCategoryFilter, CardSearchFilter,
    CardSortField, CorpusCategoryFilter, SortableCard,
};
use crate::types::{Attribute, CardData, CardType, Race};

/// Ranks and filters `ResolvedArchetype` entries against a combobox search query,
/// excluding already-selected archetypes and returning `(total_matching, top_candidates)`
/// where each candidate is `(archetype_name, member_card_count)`.
pub fn match_archetype_options<'a>(
    registry: &'a ArchetypeRegistry,
    query: &str,
    filter: &CardSearchFilter,
    limit: usize,
) -> (usize, Vec<(&'a str, usize)>) {
    match_archetype_options_with_counter(registry, query, filter, limit, |arch| {
        arch.member_card_ids.len()
    })
}

#[inline]
fn count_sorted_intersection(a: &[u32], b: &[u32]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let (smaller, larger) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    smaller
        .iter()
        .filter(|id| larger.binary_search(id).is_ok())
        .count()
}

/// Context-aware archetype option matcher that scopes candidate archetypes and their card counts
/// to `pool_cards` (when inside a Requirement Drawer section) and any active non-archetype facets
/// on `filter` (excluding archetypes with 0 matching cards in the current context).
pub fn match_archetype_options_in_context<'a>(
    index: &'a CardIndex,
    pool_cards: Option<&[CardSummary]>,
    query: &str,
    filter: &CardSearchFilter,
    limit: usize,
) -> (usize, Vec<(&'a str, usize)>) {
    let non_arch_owned;
    let non_arch_filter = if filter.has_archetypes() {
        non_arch_owned = {
            let mut f = filter.clone();
            f.clear_archetypes();
            f
        };
        &non_arch_owned
    } else {
        filter
    };
    let has_non_arch_facets = !non_arch_filter.is_empty();

    if let Some(pool) = pool_cards {
        let mut has_custom_ids = false;
        let matching_pool: Vec<&CardSummary> = if has_non_arch_facets {
            pool.iter()
                .filter(|c| {
                    non_arch_filter.matches_full(
                        c.card_type_bits,
                        c.race_bits,
                        c.attribute_bits,
                        c.level,
                        c.scale,
                        c.atk,
                        c.def,
                    )
                })
                .inspect(|c| {
                    if c.id == 0 || c.id == 99999999 {
                        has_custom_ids = true;
                    }
                })
                .collect()
        } else {
            pool.iter()
                .inspect(|c| {
                    if c.id == 0 || c.id == 99999999 {
                        has_custom_ids = true;
                    }
                })
                .collect()
        };

        if !has_custom_ids {
            let mut matching_pool_ids: Vec<u32> = matching_pool.iter().map(|c| c.id).collect();
            matching_pool_ids.sort_unstable();
            matching_pool_ids.dedup();
            return match_archetype_options_with_counter(
                index.archetype_registry(),
                query,
                filter,
                limit,
                |arch| count_sorted_intersection(&arch.member_card_ids, &matching_pool_ids),
            );
        }

        return match_archetype_options_with_counter(
            index.archetype_registry(),
            query,
            filter,
            limit,
            |arch| {
                matching_pool
                    .iter()
                    .filter(|c| arch.matches_card_raw(c.id, &c.name, c.setcode))
                    .count()
            },
        );
    }

    if !has_non_arch_facets {
        return match_archetype_options(index.archetype_registry(), query, filter, limit);
    }

    match_archetype_options_with_counter(index.archetype_registry(), query, filter, limit, |arch| {
        arch.member_card_ids
            .iter()
            .filter(|&&cid| {
                index.get_card(cid).is_some_and(|card| {
                    non_arch_filter
                        .matches_card_with_prepared_archetype(card, &PreparedArchetypeFilter::None)
                })
            })
            .count()
    })
}

fn match_archetype_options_with_counter<'a, F>(
    registry: &'a ArchetypeRegistry,
    query: &str,
    filter: &CardSearchFilter,
    limit: usize,
    mut count_fn: F,
) -> (usize, Vec<(&'a str, usize)>)
where
    F: FnMut(&'a ResolvedArchetype) -> usize,
{
    let trimmed = query.trim();
    let resolved = registry.resolved_archetypes();

    if trimmed.is_empty() {
        let mut total = 0usize;
        let mut out = Vec::with_capacity(limit.min(resolved.len()));
        for arch in resolved {
            if arch.member_card_ids.is_empty() || filter.has_archetype(&arch.name) {
                continue;
            }
            let count = count_fn(arch);
            if count == 0 {
                continue;
            }
            total += 1;
            if out.len() < limit {
                out.push((arch.name.as_str(), count));
            }
        }
        return (total, out);
    }

    let mut ranked: Vec<(u8, Reverse<usize>, usize, &'a str, usize)> = Vec::new();
    for arch in resolved {
        if arch.member_card_ids.is_empty() || filter.has_archetype(&arch.name) {
            continue;
        }
        let tier = if arch.name.eq_ignore_ascii_case(trimmed) {
            0
        } else if starts_with_ignore_ascii_case(&arch.name, trimmed) {
            1
        } else if contains_word_bounded_ignore_ascii_case(&arch.name, trimmed) {
            2
        } else if contains_ignore_ascii_case(&arch.name, trimmed) {
            3
        } else {
            continue;
        };
        let count = count_fn(arch);
        if count == 0 {
            continue;
        }
        ranked.push((
            tier,
            Reverse(count),
            arch.name.len(),
            arch.name.as_str(),
            count,
        ));
    }

    let total = ranked.len();
    ranked.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(b.3))
    });
    let out = ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, _, name, count)| (name, count))
        .collect();
    (total, out)
}

/// Bitwise summary of card types, frames, abilities, attributes, races, and subtypes
/// present in a target card pool so dead categories and impossible facets are hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolCapabilities {
    pub has_monsters: bool,
    pub has_extra_deck: bool,
    pub has_main_deck_monsters: bool,
    pub has_spells: bool,
    pub has_traps: bool,
    pub attribute_mask: Attribute,
    pub race_mask: Race,
    pub frame_mask: CardType,
    pub tautological_frames: CardType,
    pub ability_mask: CardType,
    pub spell_sub_mask: u8,
    pub trap_sub_mask: u8,
    pub has_pendulum: bool,
    pub has_non_link_monster: bool,
    pub has_level_monster: bool,
    pub has_xyz_monster: bool,
    pub has_link_monster: bool,
}

impl Default for PoolCapabilities {
    fn default() -> Self {
        Self::all()
    }
}

impl PoolCapabilities {
    #[inline]
    pub const fn all() -> Self {
        Self {
            has_monsters: true,
            has_extra_deck: true,
            has_main_deck_monsters: true,
            has_spells: true,
            has_traps: true,
            attribute_mask: Attribute::all(),
            race_mask: Race::all(),
            frame_mask: CardSearchFilter::ALL_MONSTER_FRAMES,
            tautological_frames: CardType::empty(),
            ability_mask: CardSearchFilter::ALL_MONSTER_ABILITIES,
            spell_sub_mask: 0x3F,
            trap_sub_mask: 0x07,
            has_pendulum: true,
            has_non_link_monster: true,
            has_level_monster: true,
            has_xyz_monster: true,
            has_link_monster: true,
        }
    }

    #[inline]
    pub const fn empty() -> Self {
        Self {
            has_monsters: false,
            has_extra_deck: false,
            has_main_deck_monsters: false,
            has_spells: false,
            has_traps: false,
            attribute_mask: Attribute::empty(),
            race_mask: Race::empty(),
            frame_mask: CardType::empty(),
            tautological_frames: CardType::empty(),
            ability_mask: CardType::empty(),
            spell_sub_mask: 0,
            trap_sub_mask: 0,
            has_pendulum: false,
            has_non_link_monster: false,
            has_level_monster: false,
            has_xyz_monster: false,
            has_link_monster: false,
        }
    }

    #[inline]
    pub fn record_card_bits(&mut self, card_type_bits: u32, attribute_bits: u32, race_bits: u64) {
        self.record_card_bits_for_category(
            card_type_bits,
            attribute_bits,
            race_bits,
            CorpusCategoryFilter::All,
        );
    }

    #[inline]
    pub fn record_card_bits_for_category(
        &mut self,
        card_type_bits: u32,
        attribute_bits: u32,
        race_bits: u64,
        active_cat: CorpusCategoryFilter,
    ) {
        let ct = CardType::from_bits_truncate(card_type_bits);
        if ct.is_monster() {
            self.has_monsters = true;
            if ct.is_extra_deck() {
                self.has_extra_deck = true;
            } else {
                self.has_main_deck_monsters = true;
            }
            let include_monster_facets = match active_cat {
                CorpusCategoryFilter::MainDeckMonster => ct.is_main_deck_monster(),
                CorpusCategoryFilter::ExtraDeck => ct.is_extra_deck(),
                CorpusCategoryFilter::Pendulum => ct.is_pendulum(),
                _ => true,
            };
            if include_monster_facets {
                self.attribute_mask |= Attribute::from_bits_truncate(attribute_bits);
                self.race_mask |= Race::from_bits_truncate(race_bits);
                let mut card_frames = ct & CardSearchFilter::ALL_MONSTER_FRAMES;
                if ct.is_extra_deck() {
                    card_frames.remove(CardType::RITUAL);
                }
                self.frame_mask |= card_frames;
                self.ability_mask |= ct & CardSearchFilter::ALL_MONSTER_ABILITIES;
                if ct.is_pendulum() {
                    self.has_pendulum = true;
                }
                if !ct.contains(CardType::LINK) {
                    self.has_non_link_monster = true;
                }
                if ct.contains(CardType::LINK) {
                    self.has_link_monster = true;
                } else if ct.contains(CardType::XYZ) {
                    self.has_xyz_monster = true;
                } else {
                    self.has_level_monster = true;
                }
            }
        }
        if ct.is_spell() {
            self.has_spells = true;
            if !ct.intersects(
                CardType::QUICKPLAY
                    | CardType::CONTINUOUS
                    | CardType::EQUIP
                    | CardType::FIELD
                    | CardType::RITUAL,
            ) {
                self.spell_sub_mask |= 1 << 0;
            }
            if ct.contains(CardType::QUICKPLAY) {
                self.spell_sub_mask |= 1 << 1;
            }
            if ct.contains(CardType::CONTINUOUS) {
                self.spell_sub_mask |= 1 << 2;
            }
            if ct.contains(CardType::EQUIP) {
                self.spell_sub_mask |= 1 << 3;
            }
            if ct.contains(CardType::FIELD) {
                self.spell_sub_mask |= 1 << 4;
            }
            if ct.contains(CardType::RITUAL) {
                self.spell_sub_mask |= 1 << 5;
            }
        }
        if ct.is_trap() {
            self.has_traps = true;
            if !ct.intersects(CardType::CONTINUOUS | CardType::COUNTER) {
                self.trap_sub_mask |= 1 << 0;
            }
            if ct.contains(CardType::CONTINUOUS) {
                self.trap_sub_mask |= 1 << 1;
            }
            if ct.contains(CardType::COUNTER) {
                self.trap_sub_mask |= 1 << 2;
            }
        }
    }

    pub fn from_summaries(cards: &[CardSummary]) -> Self {
        Self::from_summaries_for_category(cards, CorpusCategoryFilter::All)
    }

    pub fn from_summaries_for_category(
        cards: &[CardSummary],
        active_cat: CorpusCategoryFilter,
    ) -> Self {
        if cards.is_empty() {
            return Self::all().scoped_to_category_without_index(active_cat);
        }
        let mut caps = Self::empty();
        let mut universal_frames = CardSearchFilter::ALL_MONSTER_FRAMES;
        let mut any_in_active_cat = false;
        for c in cards {
            caps.record_card_bits_for_category(
                c.card_type_bits,
                c.attribute_bits,
                c.race_bits,
                active_cat,
            );
            if active_cat.matches(c.card_type_bits) {
                any_in_active_cat = true;
                let ct = CardType::from_bits_truncate(c.card_type_bits);
                let cf = if ct.is_monster() {
                    let mut f = ct & CardSearchFilter::ALL_MONSTER_FRAMES;
                    if ct.is_extra_deck() {
                        f.remove(CardType::RITUAL);
                    }
                    f
                } else {
                    CardType::empty()
                };
                universal_frames &= cf;
            }
        }
        if any_in_active_cat {
            caps.tautological_frames = universal_frames & caps.frame_mask;
        }
        caps
    }

    #[inline]
    pub fn visible_frame_mask(&self) -> CardType {
        self.frame_mask - self.tautological_frames
    }

    #[inline]
    pub fn effective_monster_frame_options(
        &self,
        filter: &CardSearchFilter,
    ) -> Vec<(CardType, &'static str)> {
        let base_opts = if filter.category == CorpusCategoryFilter::ExtraDeck
            || (self.has_extra_deck && !self.has_main_deck_monsters)
        {
            CardSearchFilter::EXTRA_DECK_FRAME_OPTIONS
        } else if filter.category == CorpusCategoryFilter::MainDeckMonster
            || (self.has_main_deck_monsters && !self.has_extra_deck)
        {
            CardSearchFilter::MAIN_DECK_FRAME_OPTIONS
        } else {
            filter.visible_monster_frame_options()
        };
        let visible_mask = self.visible_frame_mask();
        let selected_frames = filter.card_type_mask & CardSearchFilter::ALL_MONSTER_FRAMES;
        base_opts
            .iter()
            .copied()
            .filter(|&(flag, _)| visible_mask.contains(flag) || selected_frames.contains(flag))
            .collect()
    }

    #[inline]
    pub fn effective_monster_ability_options(
        &self,
        filter: &CardSearchFilter,
    ) -> Vec<(CardType, &'static str)> {
        let selected_abilities = filter.card_type_mask & CardSearchFilter::ALL_MONSTER_ABILITIES;
        filter
            .visible_monster_ability_options()
            .iter()
            .copied()
            .filter(|&(flag, _)| {
                self.ability_mask.contains(flag) || selected_abilities.contains(flag)
            })
            .collect()
    }

    #[inline]
    fn intersect_with(self, other: Self) -> Self {
        Self {
            has_monsters: self.has_monsters && other.has_monsters,
            has_extra_deck: self.has_extra_deck && other.has_extra_deck,
            has_main_deck_monsters: self.has_main_deck_monsters && other.has_main_deck_monsters,
            has_spells: self.has_spells && other.has_spells,
            has_traps: self.has_traps && other.has_traps,
            attribute_mask: self.attribute_mask & other.attribute_mask,
            race_mask: self.race_mask & other.race_mask,
            frame_mask: self.frame_mask & other.frame_mask,
            tautological_frames: (self.tautological_frames | other.tautological_frames)
                & (self.frame_mask & other.frame_mask),
            ability_mask: self.ability_mask & other.ability_mask,
            spell_sub_mask: self.spell_sub_mask & other.spell_sub_mask,
            trap_sub_mask: self.trap_sub_mask & other.trap_sub_mask,
            has_pendulum: self.has_pendulum && other.has_pendulum,
            has_non_link_monster: self.has_non_link_monster && other.has_non_link_monster,
            has_level_monster: self.has_level_monster && other.has_level_monster,
            has_xyz_monster: self.has_xyz_monster && other.has_xyz_monster,
            has_link_monster: self.has_link_monster && other.has_link_monster,
        }
    }

    pub(crate) fn compute_corpus_table(cards: &[CardData]) -> [Self; 7] {
        const ALL_CATS: [CorpusCategoryFilter; 7] = [
            CorpusCategoryFilter::All,
            CorpusCategoryFilter::Monster,
            CorpusCategoryFilter::MainDeckMonster,
            CorpusCategoryFilter::ExtraDeck,
            CorpusCategoryFilter::Pendulum,
            CorpusCategoryFilter::Spell,
            CorpusCategoryFilter::Trap,
        ];
        let mut table = [Self::empty(); 7];
        for c in cards {
            if c.card_type.contains(CardType::TOKEN) {
                continue;
            }
            let ct_bits = c.card_type.bits();
            let attr_bits = c.attribute.bits();
            let race_bits = c.race.bits();
            for (slot, &cat) in ALL_CATS.iter().enumerate() {
                table[slot].record_card_bits_for_category(ct_bits, attr_bits, race_bits, cat);
            }
        }
        table
    }

    pub fn corpus_capabilities_for_category(
        idx: &CardIndex,
        active_cat: CorpusCategoryFilter,
    ) -> Self {
        let cat_slot = match active_cat {
            CorpusCategoryFilter::All => 0,
            CorpusCategoryFilter::Monster => 1,
            CorpusCategoryFilter::MainDeckMonster => 2,
            CorpusCategoryFilter::ExtraDeck => 3,
            CorpusCategoryFilter::Pendulum => 4,
            CorpusCategoryFilter::Spell => 5,
            CorpusCategoryFilter::Trap => 6,
        };
        idx.corpus_capabilities()[cat_slot]
    }

    #[inline]
    pub fn effective_level_rank_link_bounds(&self, filter: &CardSearchFilter) -> (u8, u8) {
        if filter.category == CorpusCategoryFilter::MainDeckMonster {
            return (1, 12);
        }
        let selected_frames = filter.card_type_mask & CardSearchFilter::ALL_MONSTER_FRAMES;
        if !selected_frames.is_empty() {
            return filter.level_rank_link_bounds();
        }
        if self.has_monsters {
            if self.has_link_monster && !self.has_level_monster && !self.has_xyz_monster {
                return (1, 6);
            }
            if !self.has_xyz_monster && (self.has_level_monster || self.has_link_monster) {
                return (1, 12);
            }
        }
        filter.level_rank_link_bounds()
    }

    #[inline]
    pub fn effective_level_rank_link_label(&self, filter: &CardSearchFilter) -> &'static str {
        if filter.category == CorpusCategoryFilter::MainDeckMonster {
            return "Level:";
        }
        let selected_frames = filter.card_type_mask & CardSearchFilter::ALL_MONSTER_FRAMES;
        if !selected_frames.is_empty() {
            return filter.level_rank_link_label();
        }
        if self.has_monsters {
            match (
                self.has_level_monster,
                self.has_xyz_monster,
                self.has_link_monster,
            ) {
                (true, false, false) => return "Level:",
                (false, true, false) => return "Rank:",
                (false, false, true) => return "Link:",
                _ => {}
            }
        }
        filter.level_rank_link_label()
    }

    #[inline]
    pub fn set_level_rank_link(&self, filter: &mut CardSearchFilter, lv: Option<u8>) {
        let (eff_min, eff_max) = self.effective_level_rank_link_bounds(filter);
        filter.set_level_rank_link(lv.filter(|&v| v >= eff_min && v <= eff_max));
        if !self.supports_category(filter.category) {
            filter.category = CorpusCategoryFilter::All;
        }
    }

    /// Computes effective `PoolCapabilities` scoped to `pool_cards` (when `Some`),
    /// `filter.category`, and any archetypes currently selected on `filter`.
    pub fn for_filter_context(
        index: Option<&CardIndex>,
        pool_cards: Option<&[CardSummary]>,
        filter: &CardSearchFilter,
        base_caps: Self,
    ) -> Self {
        let caps = Self::for_filter_context_with_category(
            index,
            pool_cards,
            filter,
            filter.category,
            base_caps,
        );
        if filter.category != CorpusCategoryFilter::All && !caps.supports_category(filter.category)
        {
            return Self::for_filter_context_with_category(
                index,
                pool_cards,
                filter,
                CorpusCategoryFilter::All,
                base_caps,
            );
        }
        caps
    }

    #[inline]
    fn scoped_to_category_without_index(mut self, active_cat: CorpusCategoryFilter) -> Self {
        if active_cat == CorpusCategoryFilter::MainDeckMonster {
            self.frame_mask
                .remove(CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK);
            self.has_xyz_monster = false;
            self.has_link_monster = false;
        } else if active_cat == CorpusCategoryFilter::ExtraDeck {
            self.frame_mask.remove(CardType::NORMAL | CardType::RITUAL);
            self.ability_mask &= CardType::TUNER | CardType::TOON;
        }
        self.tautological_frames &= self.frame_mask;
        self
    }

    fn base_capabilities_for_category(
        index: Option<&CardIndex>,
        pool_cards: Option<&[CardSummary]>,
        active_cat: CorpusCategoryFilter,
        base_caps: Self,
    ) -> Self {
        match pool_cards {
            Some(pool) if !pool.is_empty() => Self::from_summaries_for_category(pool, active_cat),
            _ => {
                if let Some(idx) = index {
                    let corpus_caps = Self::corpus_capabilities_for_category(idx, active_cat);
                    return if base_caps == Self::all() {
                        corpus_caps
                    } else {
                        corpus_caps.intersect_with(base_caps)
                    };
                }
                base_caps.scoped_to_category_without_index(active_cat)
            }
        }
    }

    fn for_filter_context_with_category(
        index: Option<&CardIndex>,
        pool_cards: Option<&[CardSummary]>,
        filter: &CardSearchFilter,
        active_cat: CorpusCategoryFilter,
        base_caps: Self,
    ) -> Self {
        if !filter.has_archetypes() {
            return Self::base_capabilities_for_category(index, pool_cards, active_cat, base_caps);
        }

        let fallback_caps =
            || Self::base_capabilities_for_category(index, pool_cards, active_cat, base_caps);

        let prepared = index.map(|idx| filter.prepare_archetype_filter(idx.archetype_registry()));
        let mut caps = Self::empty();
        let mut matched_any = false;
        let mut universal_frames = CardSearchFilter::ALL_MONSTER_FRAMES;
        let mut any_in_active_cat = false;
        let mut observe_card = |ct_bits: u32, attr_bits: u32, race_bits: u64| {
            matched_any = true;
            caps.record_card_bits_for_category(ct_bits, attr_bits, race_bits, active_cat);
            if active_cat.matches(ct_bits) {
                any_in_active_cat = true;
                let ct = CardType::from_bits_truncate(ct_bits);
                let cf = if ct.is_monster() {
                    let mut f = ct & CardSearchFilter::ALL_MONSTER_FRAMES;
                    if ct.is_extra_deck() {
                        f.remove(CardType::RITUAL);
                    }
                    f
                } else {
                    CardType::empty()
                };
                universal_frames &= cf;
            }
        };

        if let Some(pool) = pool_cards {
            for c in pool {
                let matches_arch = if let Some(ref prep) = prepared {
                    prep.matches_raw(c.id, &c.name, c.setcode)
                } else {
                    filter
                        .archetypes
                        .iter()
                        .map(String::as_str)
                        .chain(filter.archetype.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .any(|arch| contains_ignore_ascii_case(&c.name, arch))
                };
                if matches_arch {
                    observe_card(c.card_type_bits, c.attribute_bits, c.race_bits);
                }
            }
            if any_in_active_cat {
                caps.tautological_frames = universal_frames & caps.frame_mask;
            }
            return if matched_any { caps } else { fallback_caps() };
        }

        if let (Some(idx), Some(prep)) = (index, prepared) {
            match prep {
                PreparedArchetypeFilter::None => return fallback_caps(),
                PreparedArchetypeFilter::Single(arch) => {
                    for &cid in &arch.member_card_ids {
                        if let Some(c) = idx.get_card(cid) {
                            observe_card(c.card_type.bits(), c.attribute.bits(), c.race.bits());
                        }
                    }
                }
                PreparedArchetypeFilter::Multi(archs) => {
                    for arch in archs {
                        for &cid in &arch.member_card_ids {
                            if let Some(c) = idx.get_card(cid) {
                                observe_card(c.card_type.bits(), c.attribute.bits(), c.race.bits());
                            }
                        }
                    }
                }
                PreparedArchetypeFilter::Fallback(_) | PreparedArchetypeFilter::Mixed { .. } => {
                    for c in idx.cards() {
                        if !c.card_type.contains(CardType::TOKEN) && prep.matches_card(c) {
                            observe_card(c.card_type.bits(), c.attribute.bits(), c.race.bits());
                        }
                    }
                }
            }
            if any_in_active_cat {
                caps.tautological_frames = universal_frames & caps.frame_mask;
            }
            return if matched_any { caps } else { fallback_caps() };
        }

        fallback_caps()
    }

    /// Sanitizes `filter`'s non-archetype facets against `self` (`PoolCapabilities`) and verifies
    /// that at least one card in the target archetype pool satisfies the remaining facets,
    /// resetting incompatible facets so the user is never stranded on a 0-card view.
    pub fn sanitize_filter(
        &self,
        filter: &mut CardSearchFilter,
        index: Option<&CardIndex>,
        pool_cards: Option<&[CardSummary]>,
    ) {
        let mut eff_caps = *self;
        if !eff_caps.supports_category(filter.category) {
            filter.category = CorpusCategoryFilter::All;
            if eff_caps.has_monsters && eff_caps.attribute_mask.is_empty() {
                eff_caps = Self::for_filter_context_with_category(
                    index,
                    pool_cards,
                    filter,
                    CorpusCategoryFilter::All,
                    Self::all(),
                );
            }
        }
        filter.sub_categories.retain(|&sub_cat| {
            if CardSearchFilter::is_spell_sub_category(sub_cat) {
                eff_caps.has_spells && eff_caps.supports_spell_subtype(sub_cat)
            } else if CardSearchFilter::is_trap_sub_category(sub_cat) {
                eff_caps.has_traps && eff_caps.supports_trap_subtype(sub_cat)
            } else {
                false
            }
        });
        if !eff_caps.has_monsters {
            filter.clear_monster_facets();
        } else {
            filter
                .card_type_mask
                .remove(CardSearchFilter::ALL_MONSTER_FRAMES - eff_caps.frame_mask);
            filter
                .card_type_mask
                .remove(CardSearchFilter::ALL_MONSTER_ABILITIES - eff_caps.ability_mask);
            filter.attribute_mask &= eff_caps.attribute_mask;
            filter.race_mask &= eff_caps.race_mask;
            if !eff_caps.has_pendulum {
                filter.scale = None;
            }
            if !eff_caps.has_non_link_monster {
                filter.min_def = None;
                filter.max_def = None;
            }
            if matches!(
                filter.category,
                CorpusCategoryFilter::Spell | CorpusCategoryFilter::Trap
            ) {
                filter.clear_monster_facets();
            } else if matches!(
                filter.category,
                CorpusCategoryFilter::MainDeckMonster | CorpusCategoryFilter::ExtraDeck
            ) {
                let cat = filter.category;
                filter.sanitize_for_category(cat);
            }
            let (eff_min, eff_max) = eff_caps.effective_level_rank_link_bounds(filter);
            if filter
                .level_rank_link
                .is_some_and(|lv| lv < eff_min || lv > eff_max)
            {
                filter.level_rank_link = None;
            }
        }

        if filter.category == CorpusCategoryFilter::All {
            if filter.has_monster_facets()
                && eff_caps.supports_category(CorpusCategoryFilter::Monster)
            {
                filter.category = CorpusCategoryFilter::Monster;
            } else if filter
                .sub_categories
                .iter()
                .any(|&c| CardSearchFilter::is_spell_sub_category(c))
                && eff_caps.supports_category(CorpusCategoryFilter::Spell)
            {
                filter.category = CorpusCategoryFilter::Spell;
            } else if filter
                .sub_categories
                .iter()
                .any(|&c| CardSearchFilter::is_trap_sub_category(c))
                && eff_caps.supports_category(CorpusCategoryFilter::Trap)
            {
                filter.category = CorpusCategoryFilter::Trap;
            }
        }

        let has_non_arch = filter.category != CorpusCategoryFilter::All
            || filter.has_monster_facets()
            || !filter.sub_categories.is_empty();
        if !has_non_arch {
            return;
        }

        let matches_context = |cand: &CardSearchFilter| -> bool {
            if let Some(pool) = pool_cards {
                let prep = index.map(|idx| cand.prepare_archetype_filter(idx.archetype_registry()));
                pool.iter().any(|c| {
                    cand.matches_full(
                        c.card_type_bits,
                        c.race_bits,
                        c.attribute_bits,
                        c.level,
                        c.scale,
                        c.atk,
                        c.def,
                    ) && prep
                        .as_ref()
                        .is_none_or(|p| p.matches_raw(c.id, &c.name, c.setcode))
                })
            } else if let Some(idx) = index {
                let (cnt, _) = idx.filter_cards("", cand, 1);
                cnt > 0
            } else {
                true
            }
        };

        if !matches_context(filter) {
            if filter.category != CorpusCategoryFilter::All
                && self.supports_category(filter.category)
                && (filter.has_monster_facets() || !filter.sub_categories.is_empty())
            {
                filter.clear_monster_facets();
                filter.sub_categories.clear();
                if matches_context(filter) {
                    return;
                }
            }
            filter.sanitize_for_category(CorpusCategoryFilter::All);
        }
    }

    #[inline]
    pub const fn is_monster_only_pool(&self) -> bool {
        self.has_monsters && !self.has_spells && !self.has_traps
    }

    #[inline]
    pub const fn is_spell_only_pool(&self) -> bool {
        self.has_spells && !self.has_monsters && !self.has_traps
    }

    #[inline]
    pub const fn is_trap_only_pool(&self) -> bool {
        self.has_traps && !self.has_monsters && !self.has_spells
    }

    #[inline]
    pub const fn supports_category(&self, cat: CorpusCategoryFilter) -> bool {
        match cat {
            CorpusCategoryFilter::All => true,
            CorpusCategoryFilter::Monster => {
                self.has_monsters && (self.has_spells || self.has_traps)
            }
            CorpusCategoryFilter::MainDeckMonster => {
                self.has_main_deck_monsters
                    && (self.has_extra_deck || self.has_spells || self.has_traps)
            }
            CorpusCategoryFilter::Spell => self.has_spells && (self.has_monsters || self.has_traps),
            CorpusCategoryFilter::Trap => self.has_traps && (self.has_monsters || self.has_spells),
            CorpusCategoryFilter::ExtraDeck => {
                self.has_extra_deck
                    && (self.has_main_deck_monsters || self.has_spells || self.has_traps)
            }
            CorpusCategoryFilter::Pendulum => self.has_pendulum,
        }
    }

    #[inline]
    pub const fn has_multiple_categories(&self) -> bool {
        let mut count = 0u8;
        if self.supports_category(CorpusCategoryFilter::Monster) {
            count += 1;
        }
        if self.supports_category(CorpusCategoryFilter::MainDeckMonster) {
            count += 1;
        }
        if self.supports_category(CorpusCategoryFilter::Spell) {
            count += 1;
        }
        if self.supports_category(CorpusCategoryFilter::Trap) {
            count += 1;
        }
        if self.supports_category(CorpusCategoryFilter::ExtraDeck) {
            count += 1;
        }
        count > 0
    }

    #[inline]
    pub const fn supports_spell_subtype(&self, sub_cat: CardCategoryFilter) -> bool {
        let bit = match sub_cat {
            CardCategoryFilter::NormalSpell => 0,
            CardCategoryFilter::QuickPlaySpell => 1,
            CardCategoryFilter::ContinuousSpell => 2,
            CardCategoryFilter::EquipSpell => 3,
            CardCategoryFilter::FieldSpell => 4,
            CardCategoryFilter::RitualSpell => 5,
            _ => return false,
        };
        (self.spell_sub_mask & (1 << bit)) != 0
    }

    #[inline]
    pub const fn supports_trap_subtype(&self, sub_cat: CardCategoryFilter) -> bool {
        let bit = match sub_cat {
            CardCategoryFilter::NormalTrap => 0,
            CardCategoryFilter::ContinuousTrap => 1,
            CardCategoryFilter::CounterTrap => 2,
            _ => return false,
        };
        (self.trap_sub_mask & (1 << bit)) != 0
    }
}

/// Filters and ranks a list of `CardSummary` items by fuzzy card-name matching.
pub fn filter_similar_cards(cards: &[CardSummary], raw_query: &str) -> Vec<CardSummary> {
    filter_similar_cards_with_facets(cards, raw_query, &CardSearchFilter::default(), None)
}

/// Pre-filters `CardSummary` items by bitwise `CardSearchFilter` facets before running fuzzy name scoring,
/// returning borrowed `&CardSummary` references to avoid cloning full card lists prior to pagination.
pub fn filter_similar_cards_refs<'a>(
    cards: &'a [CardSummary],
    raw_query: &str,
    filter: &CardSearchFilter,
    index: Option<&CardIndex>,
) -> Vec<&'a CardSummary> {
    let is_spell_trap_only = !cards.is_empty()
        && cards
            .iter()
            .all(|c| !CardType::from_bits_truncate(c.card_type_bits).is_monster());
    let has_strict_monster_only_stat = !filter.race_mask.is_empty()
        || !filter.attribute_mask.is_empty()
        || filter.level_rank_link.is_some()
        || filter.scale.is_some()
        || filter.min_atk.is_some()
        || filter.max_atk.is_some()
        || filter.min_def.is_some()
        || filter.max_def.is_some()
        || !(filter.card_type_mask - (CardType::NORMAL | CardType::RITUAL)).is_empty();
    let mut effective_filter;
    let active_filter = if is_spell_trap_only
        && matches!(
            filter.category,
            CorpusCategoryFilter::All | CorpusCategoryFilter::Monster
        )
        && !has_strict_monster_only_stat
        && filter
            .card_type_mask
            .intersects(CardType::NORMAL | CardType::RITUAL)
    {
        effective_filter = filter.clone();
        effective_filter.category = CorpusCategoryFilter::All;
        if effective_filter.card_type_mask.contains(CardType::NORMAL) {
            effective_filter.card_type_mask.remove(CardType::NORMAL);
            for cat in [
                CardCategoryFilter::NormalSpell,
                CardCategoryFilter::NormalTrap,
            ] {
                if !effective_filter.sub_categories.contains(&cat) {
                    effective_filter.sub_categories.push(cat);
                }
            }
        }
        if effective_filter.card_type_mask.contains(CardType::RITUAL) {
            effective_filter.card_type_mask.remove(CardType::RITUAL);
            let cat = CardCategoryFilter::RitualSpell;
            if !effective_filter.sub_categories.contains(&cat) {
                effective_filter.sub_categories.push(cat);
            }
        }
        &effective_filter
    } else {
        filter
    };
    let has_facets = !active_filter.is_empty();
    let prepared_arch =
        index.map(|idx| active_filter.prepare_archetype_filter(idx.archetype_registry()));
    let matches_card_summary = |c: &CardSummary| -> bool {
        if !has_facets {
            return true;
        }
        if !active_filter.matches_full(
            c.card_type_bits,
            c.race_bits,
            c.attribute_bits,
            c.level,
            c.scale,
            c.atk,
            c.def,
        ) {
            return false;
        }
        if let Some(ref prep) = prepared_arch {
            return prep.matches_raw(c.id, &c.name, c.setcode);
        }
        if active_filter.has_archetypes() {
            return active_filter
                .archetypes
                .iter()
                .map(String::as_str)
                .chain(active_filter.archetype.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|arch| contains_ignore_ascii_case(&c.name, arch));
        }
        true
    };
    let (sort_field, sort_dir) = filter.effective_sort();
    if raw_query.trim().is_empty() {
        if filter.has_non_default_sort() || index.is_some() {
            let mut sortable_matched: Vec<(SortableCard<'a>, &'a CardSummary)> = cards
                .iter()
                .filter(|c| matches_card_summary(c))
                .map(|c| (c.to_sortable(index), c))
                .collect();
            sortable_matched
                .sort_unstable_by(|a, b| compare_sortable_cards(&a.0, &b.0, sort_field, sort_dir));
            return sortable_matched.into_iter().map(|(_, c)| c).collect();
        }
        return cards.iter().filter(|c| matches_card_summary(c)).collect();
    }
    let prepared = PreparedQuery::new(raw_query);
    let mut matched: Vec<(MatchTier, SortableCard<'a>, &'a CardSummary)> = cards
        .iter()
        .filter(|c| matches_card_summary(c))
        .filter_map(|c| {
            let tier = if let Some(idx) = index {
                idx.match_card_tier(c.id, &c.name, &prepared)
            } else {
                match_tier_name(&c.name, &prepared)
            };
            tier.map(|t| (t, c.to_sortable(index), c))
        })
        .collect();
    if sort_field == CardSortField::Popularity {
        matched.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| compare_sortable_cards(&a.1, &b.1, sort_field, sort_dir))
        });
    } else {
        matched.sort_unstable_by(|a, b| compare_sortable_cards(&a.1, &b.1, sort_field, sort_dir));
    }
    matched.into_iter().map(|(_, _, c)| c).collect()
}

/// Pre-filters `CardSummary` items by bitwise `CardSearchFilter` facets before running fuzzy name matching.
pub fn filter_similar_cards_with_facets(
    cards: &[CardSummary],
    raw_query: &str,
    filter: &CardSearchFilter,
    index: Option<&CardIndex>,
) -> Vec<CardSummary> {
    if raw_query.trim().is_empty()
        && filter.is_empty()
        && !filter.has_non_default_sort()
        && index.is_none()
    {
        return cards.to_vec();
    }
    filter_similar_cards_refs(cards, raw_query, filter, index)
        .into_iter()
        .cloned()
        .collect()
}
