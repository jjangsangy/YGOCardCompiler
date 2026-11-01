use crate::CardSummary;
use dioxus::prelude::*;
use ygo_psct_core::query::{CardCategoryFilter, CardSearchFilter, CorpusCategoryFilter};
use ygo_psct_core::types::{Attribute, CardType, Race};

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
    pub ability_mask: CardType,
    pub spell_sub_mask: u8,
    pub trap_sub_mask: u8,
    pub has_pendulum: bool,
    pub has_non_link_monster: bool,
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
            ability_mask: CardSearchFilter::ALL_MONSTER_ABILITIES,
            spell_sub_mask: 0x3F,
            trap_sub_mask: 0x07,
            has_pendulum: true,
            has_non_link_monster: true,
        }
    }

    pub fn from_summaries(cards: &[CardSummary]) -> Self {
        if cards.is_empty() {
            return Self::all();
        }
        let mut caps = Self {
            has_monsters: false,
            has_extra_deck: false,
            has_main_deck_monsters: false,
            has_spells: false,
            has_traps: false,
            attribute_mask: Attribute::empty(),
            race_mask: Race::empty(),
            frame_mask: CardType::empty(),
            ability_mask: CardType::empty(),
            spell_sub_mask: 0,
            trap_sub_mask: 0,
            has_pendulum: false,
            has_non_link_monster: false,
        };

        for c in cards {
            let ct = CardType::from_bits_truncate(c.card_type_bits);
            if ct.is_monster() {
                caps.has_monsters = true;
                if ct.is_extra_deck() {
                    caps.has_extra_deck = true;
                } else {
                    caps.has_main_deck_monsters = true;
                }
                caps.attribute_mask |= Attribute::from_bits_truncate(c.attribute_bits);
                caps.race_mask |= Race::from_bits_truncate(c.race_bits);
                caps.frame_mask |= ct & CardSearchFilter::ALL_MONSTER_FRAMES;
                caps.ability_mask |= ct & CardSearchFilter::ALL_MONSTER_ABILITIES;
                if ct.is_pendulum() {
                    caps.has_pendulum = true;
                }
                if !ct.contains(CardType::LINK) {
                    caps.has_non_link_monster = true;
                }
            }
            if ct.is_spell() {
                caps.has_spells = true;
                if !ct.intersects(
                    CardType::QUICKPLAY
                        | CardType::CONTINUOUS
                        | CardType::EQUIP
                        | CardType::FIELD
                        | CardType::RITUAL,
                ) {
                    caps.spell_sub_mask |= 1 << 0;
                }
                if ct.contains(CardType::QUICKPLAY) {
                    caps.spell_sub_mask |= 1 << 1;
                }
                if ct.contains(CardType::CONTINUOUS) {
                    caps.spell_sub_mask |= 1 << 2;
                }
                if ct.contains(CardType::EQUIP) {
                    caps.spell_sub_mask |= 1 << 3;
                }
                if ct.contains(CardType::FIELD) {
                    caps.spell_sub_mask |= 1 << 4;
                }
                if ct.contains(CardType::RITUAL) {
                    caps.spell_sub_mask |= 1 << 5;
                }
            }
            if ct.is_trap() {
                caps.has_traps = true;
                if !ct.intersects(CardType::CONTINUOUS | CardType::COUNTER) {
                    caps.trap_sub_mask |= 1 << 0;
                }
                if ct.contains(CardType::CONTINUOUS) {
                    caps.trap_sub_mask |= 1 << 1;
                }
                if ct.contains(CardType::COUNTER) {
                    caps.trap_sub_mask |= 1 << 2;
                }
            }
        }
        caps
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

/// Unified, single-click, context-aware Yu-Gi-Oh! card filter panel shared across
/// both the Top Bar Card Database Explorer and the Related & Searchable Cards sections.
#[component]
pub fn CardFilterPanelView(
    filter: CardSearchFilter,
    on_change: EventHandler<CardSearchFilter>,
    #[props(default)] section_idx: Option<usize>,
    #[props(default)] capabilities: PoolCapabilities,
) -> Element {
    let scope_key = match section_idx {
        Some(idx) => format!("drawer-{idx}"),
        None => "explorer".to_string(),
    };
    let sec_attr = section_idx.map(|idx| idx.to_string()).unwrap_or_default();
    let panel_id = if section_idx.is_none() {
        "explorer-facet-panel"
    } else {
        ""
    };
    let panel_cls = if section_idx.is_some() {
        "mdm-facet-panel drawer-facet-panel"
    } else {
        "mdm-facet-panel"
    };

    let show_category_group = capabilities.has_multiple_categories();
    let show_monster_facets = capabilities.has_monsters
        && (filter.shows_monster_facets() || capabilities.is_monster_only_pool());
    let show_spell_subtypes = capabilities.has_spells
        && (filter.shows_spell_subtypes() || capabilities.is_spell_only_pool());
    let show_trap_subtypes = capabilities.has_traps
        && (filter.shows_trap_subtypes() || capabilities.is_trap_only_pool());
    let show_primary_row =
        show_category_group || show_spell_subtypes || show_trap_subtypes || !show_monster_facets;

    let frame_options = filter.visible_monster_frame_options();
    let ability_options = filter.visible_monster_ability_options();
    let has_visible_abilities = ability_options.iter().any(|&(flag, _)| {
        capabilities.ability_mask.contains(flag) || filter.card_type_mask.contains(flag)
    });
    let show_scale = capabilities.has_pendulum && filter.shows_scale_input();
    let show_def = capabilities.has_non_link_monster && filter.shows_def_inputs();
    let (lv_min, lv_max) = filter.level_rank_link_bounds();
    let lv_label = filter.level_rank_link_label();
    let lv_placeholder = if lv_min == 1 && lv_max == 6 {
        "1–6"
    } else if lv_min == 1 && lv_max == 12 {
        "1–12"
    } else {
        "0–13"
    };

    let selected_attr_label = Attribute::ALL_ATTRIBUTES
        .iter()
        .find_map(|&(a, label)| filter.attribute_mask.contains(a).then_some(label))
        .unwrap_or("");
    let selected_frame_label = CardSearchFilter::MONSTER_FRAME_OPTIONS
        .iter()
        .find_map(|&(f, label)| filter.card_type_mask.contains(f).then_some(label))
        .unwrap_or("");
    let selected_ability_label = CardSearchFilter::MONSTER_ABILITY_OPTIONS
        .iter()
        .find_map(|&(a, label)| filter.card_type_mask.contains(a).then_some(label))
        .unwrap_or("");
    let selected_race_label = Race::ALL_RACES
        .iter()
        .find_map(|&(r, label)| filter.race_mask.contains(r).then_some(label))
        .unwrap_or("");

    let lv_val = filter
        .level_rank_link
        .map(|v| v.to_string())
        .unwrap_or_default();
    let scale_val = filter.scale.map(|v| v.to_string()).unwrap_or_default();
    let min_atk_val = filter.min_atk.map(|v| v.to_string()).unwrap_or_default();
    let max_atk_val = filter.max_atk.map(|v| v.to_string()).unwrap_or_default();
    let min_def_val = filter.min_def.map(|v| v.to_string()).unwrap_or_default();
    let max_def_val = filter.max_def.map(|v| v.to_string()).unwrap_or_default();
    let arch_val = filter.archetype.as_deref().unwrap_or_default();

    let attr_select_cls = if !filter.attribute_mask.is_empty() {
        "similar-search-input mdm-facet-select active-control"
    } else {
        "similar-search-input mdm-facet-select"
    };
    let frame_select_cls = if filter
        .card_type_mask
        .intersects(CardSearchFilter::ALL_MONSTER_FRAMES)
    {
        "similar-search-input mdm-facet-select active-control"
    } else {
        "similar-search-input mdm-facet-select"
    };
    let ability_select_cls = if filter
        .card_type_mask
        .intersects(CardSearchFilter::ALL_MONSTER_ABILITIES)
    {
        "similar-search-input mdm-facet-select active-control"
    } else {
        "similar-search-input mdm-facet-select"
    };
    let race_select_cls = if !filter.race_mask.is_empty() {
        "similar-search-input mdm-race-select active-control"
    } else {
        "similar-search-input mdm-race-select"
    };
    let lv_input_cls = if filter.level_rank_link.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let scale_input_cls = if filter.scale.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let min_atk_cls = if filter.min_atk.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let max_atk_cls = if filter.max_atk.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let min_def_cls = if filter.min_def.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let max_def_cls = if filter.max_def.is_some() {
        "similar-search-input mdm-stat-input active-control"
    } else {
        "similar-search-input mdm-stat-input"
    };
    let arch_input_cls = if !arch_val.trim().is_empty() {
        "similar-search-input mdm-archetype-input active-control"
    } else {
        "similar-search-input mdm-archetype-input"
    };

    let filter_for_attr = filter.clone();
    let filter_for_frame = filter.clone();
    let filter_for_ability = filter.clone();
    let filter_for_race = filter.clone();
    let filter_for_lv = filter.clone();
    let filter_for_scale = filter.clone();
    let filter_for_atk_min = filter.clone();
    let filter_for_atk_max = filter.clone();
    let filter_for_def_min = filter.clone();
    let filter_for_def_max = filter.clone();
    let filter_for_arch = filter.clone();
    let filter_for_arch_inline = filter.clone();

    rsx! {
        div {
            id: "{panel_id}",
            class: "{panel_cls}",
            "data-filter-panel": "{scope_key}",
            "data-section-facet-panel": "{sec_attr}",
            "data-active-category": "{filter.category.code()}",

            // Row 1: Primary Category pills + Spell/Trap subtypes (when Spells/Traps active) + Archetype
            if show_primary_row {
                div {
                    key: "{scope_key}-row-primary",
                    class: "mdm-facet-row mdm-facet-primary-row",
                    if show_category_group {
                        div {
                            key: "{scope_key}-group-category",
                            class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Category:" }
                            div { class: "mdm-facet-chips",
                                for &(cat_val, cat_label) in CardSearchFilter::CATEGORY_OPTIONS {
                                    if capabilities.supports_category(cat_val) || filter.category == cat_val {
                                        {
                                            let cat_code = cat_val.code();
                                            let is_on = filter.category == cat_val;
                                            let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                            let f_cat = filter.clone();
                                            rsx! {
                                                button {
                                                    key: "{scope_key}-cat-{cat_code}",
                                                    r#type: "button",
                                                    class: "{cls}",
                                                    "data-filter-category": "{cat_code}",
                                                    "data-drawer-category": "{cat_code}",
                                                    "data-section-idx": "{sec_attr}",
                                                    onclick: move |_| {
                                                        let mut next = f_cat.clone();
                                                        let next_cat = if next.category == cat_val && cat_val != CorpusCategoryFilter::All {
                                                            CorpusCategoryFilter::All
                                                        } else {
                                                            cat_val
                                                        };
                                                        next.sanitize_for_category(next_cat);
                                                        on_change.call(next);
                                                    },
                                                    "{cat_label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if show_spell_subtypes {
                        div {
                            key: "{scope_key}-group-spell-only",
                            class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Spell Subtype:" }
                            div { class: "mdm-facet-chips",
                                for &(sub_cat, label) in CardSearchFilter::SPELL_SUBTYPE_OPTIONS {
                                    if capabilities.supports_spell_subtype(sub_cat) || filter.has_sub_category(sub_cat) {
                                        {
                                            let is_on = filter.has_sub_category(sub_cat);
                                            let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                            let f_spell = filter.clone();
                                            rsx! {
                                                button {
                                                    key: "{scope_key}-spell-{label}",
                                                    r#type: "button",
                                                    class: "{cls}",
                                                    "data-filter-spell-subtype": "{label}",
                                                    "data-filter-spelltrap": "{label}",
                                                    "data-drawer-spelltrap": "{label}",
                                                    "data-section-idx": "{sec_attr}",
                                                    onclick: move |_| {
                                                        let mut next = f_spell.clone();
                                                        next.toggle_sub_category(sub_cat);
                                                        on_change.call(next);
                                                    },
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if show_trap_subtypes {
                        div {
                            key: "{scope_key}-group-trap-only",
                            class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Trap Subtype:" }
                            div { class: "mdm-facet-chips",
                                for &(sub_cat, label) in CardSearchFilter::TRAP_SUBTYPE_OPTIONS {
                                    if capabilities.supports_trap_subtype(sub_cat) || filter.has_sub_category(sub_cat) {
                                        {
                                            let is_on = filter.has_sub_category(sub_cat);
                                            let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                            let f_trap = filter.clone();
                                            rsx! {
                                                button {
                                                    key: "{scope_key}-trap-{label}",
                                                    r#type: "button",
                                                    class: "{cls}",
                                                    "data-filter-trap-subtype": "{label}",
                                                    "data-filter-spelltrap": "{label}",
                                                    "data-drawer-spelltrap": "{label}",
                                                    "data-section-idx": "{sec_attr}",
                                                    onclick: move |_| {
                                                        let mut next = f_trap.clone();
                                                        next.toggle_sub_category(sub_cat);
                                                        on_change.call(next);
                                                    },
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    div {
                        key: "{scope_key}-group-archetype",
                        class: "mdm-facet-select-wrap mdm-archetype-wrap",
                        span { class: "mdm-facet-label", "Archetype:" }
                        input {
                            r#type: "search",
                            id: if section_idx.is_none() { "explorer-archetype-input" } else { "" },
                            class: "{arch_input_cls}",
                            "data-filter-archetype": "true",
                            "data-drawer-archetype": "{sec_attr}",
                            "data-section-idx": "{sec_attr}",
                            list: "archetype-datalist",
                            placeholder: "e.g. Labrynth, Branded...",
                            value: "{arch_val}",
                            oninput: move |evt| {
                                let mut next = filter_for_arch.clone();
                                let val = evt.value();
                                next.archetype = if val.trim().is_empty() {
                                    None
                                } else {
                                    Some(val)
                                };
                                on_change.call(next);
                            },
                        }
                    }
                }
            }

            // Row 2: Consolidated Monster Selectors & Numeric Stats (disclosed when Monsters / Extra Deck is active)
            if show_monster_facets {
                div {
                    key: "{scope_key}-row-controls",
                    class: "mdm-facet-row mdm-facet-controls-row",

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "Attr:" }
                        select {
                            class: "{attr_select_cls}",
                            "data-filter-attribute": "true",
                            "data-drawer-attribute": "true",
                            "data-section-idx": "{sec_attr}",
                            value: "{selected_attr_label}",
                            onchange: move |evt| {
                                let mut next = filter_for_attr.clone();
                                let val = evt.value();
                                let matched = Attribute::ALL_ATTRIBUTES
                                    .iter()
                                    .find_map(|&(a, label)| (label == val).then_some(a));
                                next.set_attribute(matched);
                                on_change.call(next);
                            },
                            option { value: "", "All" }
                            for &(attr, label) in Attribute::ALL_ATTRIBUTES {
                                if capabilities.attribute_mask.contains(attr) || selected_attr_label == label {
                                    option {
                                        key: "{scope_key}-attr-opt-{label}",
                                        value: "{label}",
                                        selected: selected_attr_label == label,
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "Frame:" }
                        select {
                            class: "{frame_select_cls}",
                            "data-filter-frame": "true",
                            "data-filter-subtype": "true",
                            "data-drawer-subtype": "true",
                            "data-section-idx": "{sec_attr}",
                            value: "{selected_frame_label}",
                            onchange: move |evt| {
                                let mut next = filter_for_frame.clone();
                                let val = evt.value();
                                let matched = CardSearchFilter::MONSTER_FRAME_OPTIONS
                                    .iter()
                                    .find_map(|&(f, label)| (label == val).then_some(f));
                                next.set_frame(matched);
                                on_change.call(next);
                            },
                            option { value: "", "All Frames" }
                            for &(flag, label) in frame_options {
                                if capabilities.frame_mask.contains(flag) || selected_frame_label == label {
                                    option {
                                        key: "{scope_key}-frame-opt-{label}",
                                        value: "{label}",
                                        selected: selected_frame_label == label,
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }

                    if has_visible_abilities {
                        div { class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Ability:" }
                            select {
                                class: "{ability_select_cls}",
                                "data-filter-ability": "true",
                                "data-section-idx": "{sec_attr}",
                                value: "{selected_ability_label}",
                                onchange: move |evt| {
                                    let mut next = filter_for_ability.clone();
                                    let val = evt.value();
                                    let matched = CardSearchFilter::MONSTER_ABILITY_OPTIONS
                                        .iter()
                                        .find_map(|&(a, label)| (label == val).then_some(a));
                                    next.set_ability(matched);
                                    on_change.call(next);
                                },
                                option { value: "", "All Abilities" }
                                for &(flag, label) in ability_options {
                                    if capabilities.ability_mask.contains(flag) || selected_ability_label == label {
                                        option {
                                            key: "{scope_key}-ability-opt-{label}",
                                            value: "{label}",
                                            selected: selected_ability_label == label,
                                            "{label}"
                                        }
                                    }
                                }
                            }
                        }
                    }

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "Type:" }
                        select {
                            class: "{race_select_cls}",
                            "data-filter-race": "true",
                            "data-drawer-race": "true",
                            "data-section-idx": "{sec_attr}",
                            value: "{selected_race_label}",
                            onchange: move |evt| {
                                let mut next = filter_for_race.clone();
                                let val = evt.value();
                                let matched = Race::ALL_RACES
                                    .iter()
                                    .find_map(|&(r, label)| (label == val).then_some(r));
                                next.set_race(matched);
                                on_change.call(next);
                            },
                            option { value: "", "All Types" }
                            for &(race, label) in Race::ALL_RACES {
                                if capabilities.race_mask.contains(race) || selected_race_label == label {
                                    option {
                                        key: "{scope_key}-race-opt-{label}",
                                        value: "{label}",
                                        selected: selected_race_label == label,
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "{lv_label}" }
                        input {
                            r#type: "number",
                            min: "{lv_min}",
                            max: "{lv_max}",
                            class: "{lv_input_cls}",
                            "data-filter-level": "true",
                            "data-drawer-level": "true",
                            "data-section-idx": "{sec_attr}",
                            placeholder: "{lv_placeholder}",
                            value: "{lv_val}",
                            oninput: move |evt| {
                                let mut next = filter_for_lv.clone();
                                next.set_level_rank_link(evt.value().trim().parse::<u8>().ok());
                                on_change.call(next);
                            },
                        }
                    }

                    if show_scale {
                        div { class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Scale:" }
                            input {
                                r#type: "number",
                                min: "0",
                                max: "13",
                                class: "{scale_input_cls}",
                                "data-filter-scale": "true",
                                "data-section-idx": "{sec_attr}",
                                placeholder: "0–13",
                                value: "{scale_val}",
                                oninput: move |evt| {
                                    let mut next = filter_for_scale.clone();
                                    next.set_scale(evt.value().trim().parse::<u8>().ok());
                                    on_change.call(next);
                                },
                            }
                        }
                    }

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "ATK:" }
                        input {
                            r#type: "number",
                            min: "0",
                            step: "100",
                            class: "{min_atk_cls}",
                            "data-filter-atk-min": "true",
                            "data-section-idx": "{sec_attr}",
                            placeholder: "Min",
                            value: "{min_atk_val}",
                            oninput: move |evt| {
                                let mut next = filter_for_atk_min.clone();
                                next.set_min_atk(evt.value().trim().parse::<i32>().ok());
                                on_change.call(next);
                            },
                        }
                        span { class: "stat-range-sep", "–" }
                        input {
                            r#type: "number",
                            min: "0",
                            step: "100",
                            class: "{max_atk_cls}",
                            "data-filter-atk-max": "true",
                            "data-section-idx": "{sec_attr}",
                            placeholder: "Max",
                            value: "{max_atk_val}",
                            oninput: move |evt| {
                                let mut next = filter_for_atk_max.clone();
                                next.set_max_atk(evt.value().trim().parse::<i32>().ok());
                                on_change.call(next);
                            },
                        }
                    }

                    if show_def {
                        div { class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "DEF:" }
                            input {
                                r#type: "number",
                                min: "0",
                                step: "100",
                                class: "{min_def_cls}",
                                "data-filter-def-min": "true",
                                "data-section-idx": "{sec_attr}",
                                placeholder: "Min",
                                value: "{min_def_val}",
                                oninput: move |evt| {
                                    let mut next = filter_for_def_min.clone();
                                    next.set_min_def(evt.value().trim().parse::<i32>().ok());
                                    on_change.call(next);
                                },
                            }
                            span { class: "stat-range-sep", "–" }
                            input {
                                r#type: "number",
                                min: "0",
                                step: "100",
                                class: "{max_def_cls}",
                                "data-filter-def-max": "true",
                                "data-section-idx": "{sec_attr}",
                                placeholder: "Max",
                                value: "{max_def_val}",
                                oninput: move |evt| {
                                    let mut next = filter_for_def_max.clone();
                                    next.set_max_def(evt.value().trim().parse::<i32>().ok());
                                    on_change.call(next);
                                },
                            }
                        }
                    }

                    if !show_primary_row {
                        div {
                            key: "{scope_key}-group-archetype-inline",
                            class: "mdm-facet-select-wrap mdm-archetype-wrap",
                            span { class: "mdm-facet-label", "Archetype:" }
                            input {
                                r#type: "search",
                                class: "{arch_input_cls}",
                                "data-filter-archetype": "true",
                                "data-drawer-archetype": "{sec_attr}",
                                "data-section-idx": "{sec_attr}",
                                list: "archetype-datalist",
                                placeholder: "e.g. Labrynth, Branded...",
                                value: "{arch_val}",
                                oninput: move |evt| {
                                    let mut next = filter_for_arch_inline.clone();
                                    let val = evt.value();
                                    next.archetype = if val.trim().is_empty() {
                                        None
                                    } else {
                                        Some(val)
                                    };
                                    on_change.call(next);
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}
