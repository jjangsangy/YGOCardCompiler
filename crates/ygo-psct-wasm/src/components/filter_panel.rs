use crate::CardSummary;
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
pub use ygo_psct_core::pool_filter::{
    match_archetype_options, match_archetype_options_in_context, PoolCapabilities,
};
use ygo_psct_core::query::{CardSearchFilter, CorpusCategoryFilter};
use ygo_psct_core::types::{Attribute, Race};

const MAX_ARCHETYPE_DROPDOWN_OPTIONS: usize = usize::MAX;

fn focus_archetype_combobox(input_id: &str, combobox_id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let target_id = if crate::bridge::is_coarse_touch_environment() {
            combobox_id
        } else {
            input_id
        };
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(target_id))
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = el.focus();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (input_id, combobox_id);
}

fn is_focus_inside_element(id: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let (Some(container), Some(active)) =
                (doc.get_element_by_id(id), doc.active_element())
            {
                return container.contains(Some(&active));
            }
        }
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = id;
        false
    }
}

fn scroll_archetype_option_into_view(dropdown_id: &str, opt_idx: usize) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Some(dropdown_el) = doc.get_element_by_id(dropdown_id) else {
            return;
        };
        let Ok(Some(list_el)) = dropdown_el.query_selector(".mdm-archetype-options-list") else {
            return;
        };
        let selector = format!("[data-archetype-opt-idx=\"{opt_idx}\"]");
        let Ok(Some(opt_el)) = list_el.query_selector(&selector) else {
            return;
        };
        let Ok(opt_html) = opt_el.dyn_into::<web_sys::HtmlElement>() else {
            return;
        };
        let opt_top = opt_html.offset_top();
        let opt_height = opt_html.offset_height();
        let opt_bottom = opt_top + opt_height;
        let list_scroll_top = list_el.scroll_top();
        let list_client_height = list_el.client_height();
        if opt_idx == 0 || opt_top < list_scroll_top {
            list_el.set_scroll_top(opt_top.max(0));
        } else if opt_bottom > list_scroll_top + list_client_height {
            list_el.set_scroll_top((opt_bottom - list_client_height).max(0));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (dropdown_id, opt_idx);
    }
}

pub(crate) fn archetype_combobox_dom_ids(
    scope_key: &str,
    section_idx: Option<usize>,
) -> (String, String, String) {
    if scope_key.starts_with("archetype-") || scope_key.starts_with("modal-") {
        (
            format!("{scope_key}-archetype-combobox"),
            format!("{scope_key}-archetype-input"),
            format!("{scope_key}-archetype-dropdown"),
        )
    } else {
        let box_id = match section_idx {
            None => "explorer-archetype-combobox".to_string(),
            Some(0) => "req-archetype-combobox".to_string(),
            Some(idx) => format!("req-archetype-combobox-{idx}"),
        };
        let input_id = match section_idx {
            None => "explorer-archetype-input".to_string(),
            Some(0) => "req-archetype-input".to_string(),
            Some(idx) => format!("req-archetype-input-{idx}"),
        };
        let drop_id = match section_idx {
            None => "explorer-archetype-dropdown".to_string(),
            Some(0) => "req-archetype-dropdown".to_string(),
            Some(idx) => format!("req-archetype-dropdown-{idx}"),
        };
        (box_id, input_id, drop_id)
    }
}

#[component]
fn ArchetypeComboboxView(
    scope_key: String,
    section_idx: Option<usize>,
    filter: CardSearchFilter,
    base_capabilities: PoolCapabilities,
    card_index: Option<Signal<Rc<CardIndex>>>,
    pool_cards: Option<Rc<[CardSummary]>>,
    reset_epoch: usize,
    on_change: EventHandler<CardSearchFilter>,
) -> Element {
    let mut query_text = use_signal(String::new);
    let mut is_open = use_signal(|| false);
    let mut highlighted_idx = use_signal(|| 0usize);
    let mut last_filter = use_signal(|| filter.clone());
    let mut last_reset_epoch = use_signal(|| reset_epoch);

    if *last_reset_epoch.peek() != reset_epoch || *last_filter.peek() != filter {
        let epoch_changed = *last_reset_epoch.peek() != reset_epoch;
        last_reset_epoch.set(reset_epoch);
        last_filter.set(filter.clone());
        if epoch_changed || filter.is_empty() || !filter.has_archetypes() {
            query_text.set(String::new());
            highlighted_idx.set(0);
            is_open.set(false);
        }
    }

    let sec_attr = section_idx.map(|idx| idx.to_string()).unwrap_or_default();
    let (combobox_id, arch_input_id, dropdown_id) =
        archetype_combobox_dom_ids(&scope_key, section_idx);

    let selected_archetypes = filter.selected_archetypes();
    let has_selections = !selected_archetypes.is_empty();
    let query_val = query_text();

    let (total_matching, options_owned): (usize, Rc<[(String, usize)]>) =
        if !is_open() && query_val.trim().is_empty() {
            (0, Rc::from(&[][..]))
        } else if let Some(sig) = card_index {
            let idx = sig();
            let (tot, opts) = match_archetype_options_in_context(
                &idx,
                pool_cards.as_deref(),
                &query_val,
                &filter,
                MAX_ARCHETYPE_DROPDOWN_OPTIONS,
            );
            let owned: Vec<(String, usize)> = opts
                .into_iter()
                .map(|(name, cnt)| (name.to_string(), cnt))
                .collect();
            (tot, Rc::from(owned))
        } else {
            (0, Rc::from(&[][..]))
        };
    let active_hi = if options_owned.is_empty() {
        0
    } else {
        highlighted_idx().min(options_owned.len() - 1)
    };

    let field_cls = match (is_open(), has_selections) {
        (true, true) => "mdm-archetype-combobox-field is-open has-selections",
        (true, false) => "mdm-archetype-combobox-field is-open",
        (false, true) => "mdm-archetype-combobox-field has-selections",
        (false, false) => "mdm-archetype-combobox-field",
    };
    let arch_input_cls = if has_selections {
        "similar-search-input mdm-archetype-input active-control"
    } else {
        "similar-search-input mdm-archetype-input"
    };
    let placeholder_text = if has_selections {
        "Add another archetype (OR)..."
    } else {
        "Search & select archetype(s)..."
    };

    let combobox_id_for_field = combobox_id.clone();
    let combobox_id_for_blur = combobox_id.clone();
    let arch_input_id_for_field = arch_input_id.clone();
    let dropdown_id_for_key = dropdown_id.clone();
    let filter_for_key = filter.clone();
    let pool_for_key = pool_cards.clone();
    let options_for_key = options_owned.clone();
    let selected_for_key = selected_archetypes.clone();
    let filter_for_clear = filter.clone();
    let pool_for_clear = pool_cards.clone();

    rsx! {
        div {
            class: "mdm-facet-select-wrap mdm-archetype-wrap",
            span { class: "mdm-facet-label", "Archetype:" }
            div {
                id: "{combobox_id}",
                class: "mdm-archetype-combobox",
                "data-archetype-combobox": "{scope_key}",
                tabindex: "-1",
                onblur: move |_| {
                    if !is_focus_inside_element(&combobox_id_for_blur) {
                        query_text.set(String::new());
                        highlighted_idx.set(0);
                        is_open.set(false);
                    }
                },
                div {
                    class: "{field_cls}",
                    onclick: move |_| {
                        is_open.set(true);
                        focus_archetype_combobox(&arch_input_id_for_field, &combobox_id_for_field);
                    },
                    for (chip_idx, arch_name) in selected_archetypes.iter().enumerate() {
                        if chip_idx > 0 {
                            span {
                                key: "{scope_key}-arch-or-{chip_idx}",
                                class: "mdm-archetype-or-badge",
                                "OR"
                            }
                        }
                        {
                            let chip_name = arch_name.clone();
                            let filter_for_chip = filter.clone();
                            let pool_for_chip = pool_cards.clone();
                            rsx! {
                                span {
                                    key: "{scope_key}-arch-chip-{chip_name}",
                                    class: "mdm-archetype-chip",
                                    "data-archetype-chip": "{chip_name}",
                                    span { class: "mdm-archetype-chip-label", "{chip_name}" }
                                    button {
                                        r#type: "button",
                                        class: "mdm-archetype-chip-remove",
                                        "data-remove-archetype": "{chip_name}",
                                        aria_label: "Remove {chip_name}",
                                        title: "Remove {chip_name}",
                                        onmousedown: move |evt| evt.prevent_default(),
                                        onclick: move |evt| {
                                            evt.stop_propagation();
                                            let mut next = filter_for_chip.clone();
                                            next.remove_archetype(&chip_name);
                                            let idx_rc = card_index.map(|sig| sig());
                                            let next_caps = PoolCapabilities::for_filter_context(
                                                idx_rc.as_deref(),
                                                pool_for_chip.as_deref(),
                                                &next,
                                                base_capabilities,
                                            );
                                            next_caps.sanitize_filter(
                                                &mut next,
                                                idx_rc.as_deref(),
                                                pool_for_chip.as_deref(),
                                            );
                                            on_change.call(next);
                                        },
                                        "×"
                                    }
                                }
                            }
                        }
                    }

                    input {
                        r#type: "text",
                        id: "{arch_input_id}",
                        class: "{arch_input_cls}",
                        "data-filter-archetype": "true",
                        "data-drawer-archetype": "{sec_attr}",
                        "data-section-idx": "{sec_attr}",
                        autocomplete: "off",
                        autocorrect: "off",
                        autocapitalize: "off",
                        spellcheck: "false",
                        role: "combobox",
                        "aria-expanded": "{is_open()}",
                        "aria-autocomplete": "list",
                        placeholder: "{placeholder_text}",
                        value: "{query_val}",
                        onfocus: move |_| {
                            is_open.set(true);
                        },
                        onclick: move |evt| {
                            evt.stop_propagation();
                            is_open.set(true);
                        },
                        onblur: move |_| {
                            query_text.set(String::new());
                            highlighted_idx.set(0);
                            is_open.set(false);
                        },
                        oninput: move |evt| {
                            query_text.set(evt.value());
                            is_open.set(true);
                            highlighted_idx.set(0);
                        },
                        onkeydown: move |evt| {
                            match evt.key() {
                                Key::ArrowDown => {
                                    evt.prevent_default();
                                    if !is_open() {
                                        is_open.set(true);
                                        highlighted_idx.set(0);
                                        scroll_archetype_option_into_view(&dropdown_id_for_key, 0);
                                    } else if !options_for_key.is_empty() {
                                        let next_idx = (highlighted_idx() + 1) % options_for_key.len();
                                        highlighted_idx.set(next_idx);
                                        scroll_archetype_option_into_view(&dropdown_id_for_key, next_idx);
                                    }
                                }
                                Key::ArrowUp => {
                                    evt.prevent_default();
                                    if !is_open() {
                                        is_open.set(true);
                                        highlighted_idx.set(0);
                                        scroll_archetype_option_into_view(&dropdown_id_for_key, 0);
                                    } else if !options_for_key.is_empty() {
                                        let cur = highlighted_idx().min(options_for_key.len() - 1);
                                        let next_idx = if cur == 0 {
                                            options_for_key.len() - 1
                                        } else {
                                            cur - 1
                                        };
                                        highlighted_idx.set(next_idx);
                                        scroll_archetype_option_into_view(&dropdown_id_for_key, next_idx);
                                    }
                                }
                                Key::Enter => {
                                    evt.prevent_default();
                                    if !options_for_key.is_empty() && (is_open() || !query_text().trim().is_empty()) {
                                        let idx = highlighted_idx().min(options_for_key.len() - 1);
                                        let (chosen_name, _) = &options_for_key[idx];
                                        let mut next = filter_for_key.clone();
                                        next.add_archetype(chosen_name.clone());
                                        let idx_rc = card_index.map(|sig| sig());
                                        let next_caps = PoolCapabilities::for_filter_context(
                                            idx_rc.as_deref(),
                                            pool_for_key.as_deref(),
                                            &next,
                                            base_capabilities,
                                        );
                                        next_caps.sanitize_filter(
                                            &mut next,
                                            idx_rc.as_deref(),
                                            pool_for_key.as_deref(),
                                        );
                                        query_text.set(String::new());
                                        highlighted_idx.set(0);
                                        is_open.set(false);
                                        on_change.call(next);
                                    }
                                }
                                Key::Escape => {
                                    if is_open() || !query_text().is_empty() {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        query_text.set(String::new());
                                        highlighted_idx.set(0);
                                        is_open.set(false);
                                    }
                                }
                                Key::Backspace
                                    if query_text().is_empty() && !selected_for_key.is_empty() =>
                                {
                                    if let Some(last_arch) = selected_for_key.last() {
                                        let mut next = filter_for_key.clone();
                                        next.remove_archetype(last_arch);
                                        let idx_rc = card_index.map(|sig| sig());
                                        let next_caps = PoolCapabilities::for_filter_context(
                                            idx_rc.as_deref(),
                                            pool_for_key.as_deref(),
                                            &next,
                                            base_capabilities,
                                        );
                                        next_caps.sanitize_filter(
                                            &mut next,
                                            idx_rc.as_deref(),
                                            pool_for_key.as_deref(),
                                        );
                                        on_change.call(next);
                                    }
                                }
                                _ => {}
                            }
                        },
                    }

                    if has_selections || !query_val.is_empty() {
                        button {
                            r#type: "button",
                            class: "mdm-archetype-clear-btn",
                            "data-clear-archetypes": "true",
                            title: "Clear archetypes",
                            aria_label: "Clear archetypes",
                            onmousedown: move |evt| evt.prevent_default(),
                            onclick: move |evt| {
                                evt.stop_propagation();
                                query_text.set(String::new());
                                highlighted_idx.set(0);
                                is_open.set(false);
                                if filter_for_clear.has_archetypes() {
                                    let mut next = filter_for_clear.clone();
                                    next.clear_archetypes();
                                    let idx_rc = card_index.map(|sig| sig());
                                    let next_caps = PoolCapabilities::for_filter_context(
                                        idx_rc.as_deref(),
                                        pool_for_clear.as_deref(),
                                        &next,
                                        base_capabilities,
                                    );
                                    next_caps.sanitize_filter(
                                        &mut next,
                                        idx_rc.as_deref(),
                                        pool_for_clear.as_deref(),
                                    );
                                    on_change.call(next);
                                }
                            },
                            "✕"
                        }
                    }
                }

                if is_open() {
                    div {
                        id: "{dropdown_id}",
                        class: "mdm-archetype-dropdown",
                        "data-archetype-dropdown": "{scope_key}",
                        role: "listbox",
                        onmousedown: move |evt| evt.prevent_default(),
                        div {
                            class: "mdm-archetype-dropdown-header",
                            span {
                                class: "mdm-archetype-dropdown-hint",
                                if has_selections {
                                    "Select to combine with OR"
                                } else {
                                    "Select archetype to filter"
                                }
                            }
                            span {
                                class: "mdm-archetype-dropdown-total",
                                "{total_matching} matching"
                            }
                        }
                        div {
                            class: "mdm-archetype-options-list",
                            if options_owned.is_empty() {
                                div {
                                    class: "mdm-archetype-empty",
                                    "No matching archetypes found"
                                }
                            } else {
                                for (opt_idx, (opt_name, opt_count)) in options_owned.iter().enumerate() {
                                    {
                                        let is_hi = opt_idx == active_hi;
                                        let opt_cls = if is_hi {
                                            "mdm-archetype-option highlighted"
                                        } else {
                                            "mdm-archetype-option"
                                        };
                                        let opt_name_for_click = opt_name.clone();
                                        let filter_for_opt = filter.clone();
                                        let pool_for_opt = pool_cards.clone();
                                        let count_label = if *opt_count == 1 {
                                            "1 card".to_string()
                                        } else {
                                            format!("{opt_count} cards")
                                        };
                                        rsx! {
                                            button {
                                                key: "{scope_key}-arch-opt-{opt_name}",
                                                r#type: "button",
                                                role: "option",
                                                "aria-selected": "{is_hi}",
                                                class: "{opt_cls}",
                                                "data-archetype-opt-idx": "{opt_idx}",
                                                "data-archetype-option": "{opt_name}",
                                                "data-archetype-count": "{opt_count}",
                                                onmousedown: move |evt| evt.prevent_default(),
                                                onmouseenter: move |_| {
                                                    if !crate::bridge::is_coarse_touch_environment() {
                                                        highlighted_idx.set(opt_idx);
                                                    }
                                                },
                                                onclick: move |evt| {
                                                    evt.stop_propagation();
                                                    let mut next = filter_for_opt.clone();
                                                    next.add_archetype(opt_name_for_click.clone());
                                                    let idx_rc = card_index.map(|sig| sig());
                                                    let next_caps = PoolCapabilities::for_filter_context(
                                                        idx_rc.as_deref(),
                                                        pool_for_opt.as_deref(),
                                                        &next,
                                                        base_capabilities,
                                                    );
                                                    next_caps.sanitize_filter(
                                                        &mut next,
                                                        idx_rc.as_deref(),
                                                        pool_for_opt.as_deref(),
                                                    );
                                                    query_text.set(String::new());
                                                    highlighted_idx.set(0);
                                                    is_open.set(false);
                                                    on_change.call(next);
                                                },
                                                span { class: "mdm-archetype-option-name", "{opt_name}" }
                                                span { class: "mdm-archetype-option-count", "{count_label}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Unified, single-click, context-aware Yu-Gi-Oh! card filter panel shared across
/// both the Top Bar Card Browser and the Related & Searchable Cards sections.
#[component]
pub fn CardFilterPanelView(
    filter: CardSearchFilter,
    on_change: EventHandler<CardSearchFilter>,
    #[props(default)] section_idx: Option<usize>,
    #[props(default)] scope_prefix: Option<&'static str>,
    #[props(default)] panel_id_override: Option<&'static str>,
    #[props(default)] modal_mode: bool,
    #[props(default)] capabilities: PoolCapabilities,
    #[props(default)] card_index: Option<Signal<Rc<CardIndex>>>,
    #[props(default)] pool_cards: Option<Rc<[CardSummary]>>,
    #[props(default)] reset_epoch: usize,
) -> Element {
    let prefix = scope_prefix.unwrap_or("drawer");
    let scope_key = match section_idx {
        Some(idx) => format!("{prefix}-{idx}"),
        None => "explorer".to_string(),
    };
    let sec_attr = section_idx.map(|idx| idx.to_string()).unwrap_or_default();
    let panel_id = panel_id_override.unwrap_or(if section_idx.is_none() {
        "explorer-facet-panel"
    } else {
        ""
    });
    let panel_cls = if section_idx.is_some() && !modal_mode {
        "mdm-facet-panel drawer-facet-panel"
    } else {
        "mdm-facet-panel"
    };

    let idx_rc_opt = card_index.map(|sig| sig());
    let effective_caps = PoolCapabilities::for_filter_context(
        idx_rc_opt.as_deref(),
        pool_cards.as_deref(),
        &filter,
        capabilities,
    );

    let show_category_group = effective_caps.has_multiple_categories();
    let show_monster_facets = effective_caps.has_monsters
        && (filter.shows_monster_facets() || effective_caps.is_monster_only_pool());
    let show_spell_subtypes = effective_caps.has_spells
        && (filter.shows_spell_subtypes() || effective_caps.is_spell_only_pool());
    let show_trap_subtypes = effective_caps.has_traps
        && (filter.shows_trap_subtypes() || effective_caps.is_trap_only_pool());
    let show_secondary_facets = show_monster_facets || show_spell_subtypes || show_trap_subtypes;

    let frame_options = effective_caps.effective_monster_frame_options(&filter);
    let has_visible_frames = !frame_options.is_empty();
    let ability_options = effective_caps.effective_monster_ability_options(&filter);
    let has_visible_abilities = !ability_options.is_empty();
    let show_scale = effective_caps.has_pendulum && filter.shows_scale_input();
    let show_def = effective_caps.has_non_link_monster && filter.shows_def_inputs();
    let (lv_min, lv_max) = effective_caps.effective_level_rank_link_bounds(&filter);
    let lv_label = effective_caps.effective_level_rank_link_label(&filter);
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
    let pool_for_arch = pool_cards;

    rsx! {
        div {
            id: "{panel_id}",
            class: "{panel_cls}",
            "data-filter-panel": "{scope_key}",
            "data-section-facet-panel": "{sec_attr}",
            "data-active-category": "{filter.category.code()}",

            // Row 1: Primary Category pills + dedicated Archetype combobox slot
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
                                if effective_caps.supports_category(cat_val) || filter.category == cat_val {
                                    {
                                        let cat_code = cat_val.code();
                                        let is_on = filter.category == cat_val;
                                        let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                        let f_cat = filter.clone();
                                        let idx_for_cat = idx_rc_opt.clone();
                                        let pool_for_cat = pool_for_arch.clone();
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
                                                    if next_cat != CorpusCategoryFilter::All {
                                                        let next_caps = PoolCapabilities::for_filter_context(
                                                            idx_for_cat.as_deref(),
                                                            pool_for_cat.as_deref(),
                                                            &next,
                                                            capabilities,
                                                        );
                                                        next_caps.sanitize_filter(
                                                            &mut next,
                                                            idx_for_cat.as_deref(),
                                                            pool_for_cat.as_deref(),
                                                        );
                                                    }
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

                ArchetypeComboboxView {
                    key: "{scope_key}-group-archetype",
                    scope_key: scope_key.clone(),
                    section_idx,
                    filter: filter_for_arch,
                    base_capabilities: capabilities,
                    card_index,
                    pool_cards: pool_for_arch,
                    reset_epoch,
                    on_change: move |next| on_change.call(next),
                }
            }

            // Row 2: Expanded Category-Specific Facets (Spell subtypes, Trap subtypes, or Monster selectors & stats)
            if show_secondary_facets {
                div {
                    key: "{scope_key}-row-controls",
                    class: "mdm-facet-row mdm-facet-controls-row",

                    if show_spell_subtypes {
                        div {
                            key: "{scope_key}-group-spell-only",
                            class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Spell Subtype:" }
                            div { class: "mdm-facet-chips",
                                for &(sub_cat, label) in CardSearchFilter::SPELL_SUBTYPE_OPTIONS {
                                    if effective_caps.supports_spell_subtype(sub_cat) || filter.has_sub_category(sub_cat) {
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
                                                        if !effective_caps.supports_category(next.category) {
                                                            next.category = CorpusCategoryFilter::All;
                                                        }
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
                                    if effective_caps.supports_trap_subtype(sub_cat) || filter.has_sub_category(sub_cat) {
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
                                                        if !effective_caps.supports_category(next.category) {
                                                            next.category = CorpusCategoryFilter::All;
                                                        }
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

                    if show_monster_facets {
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
                                if !effective_caps.supports_category(next.category) {
                                    next.category = CorpusCategoryFilter::All;
                                }
                                on_change.call(next);
                            },
                            option { value: "", "All" }
                            for &(attr, label) in Attribute::ALL_ATTRIBUTES {
                                if effective_caps.attribute_mask.contains(attr) || selected_attr_label == label {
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

                    if has_visible_frames {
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
                                    if !effective_caps.supports_category(next.category) {
                                        next.category = CorpusCategoryFilter::All;
                                    }
                                    on_change.call(next);
                                },
                                option { value: "", "All Frames" }
                                for (_, label) in &frame_options {
                                    option {
                                        key: "{scope_key}-frame-opt-{label}",
                                        value: "{label}",
                                        selected: selected_frame_label == *label,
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
                                    if !effective_caps.supports_category(next.category) {
                                        next.category = CorpusCategoryFilter::All;
                                    }
                                    on_change.call(next);
                                },
                                option { value: "", "All Abilities" }
                                for (_, label) in &ability_options {
                                    option {
                                        key: "{scope_key}-ability-opt-{label}",
                                        value: "{label}",
                                        selected: selected_ability_label == *label,
                                        "{label}"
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
                                if !effective_caps.supports_category(next.category) {
                                    next.category = CorpusCategoryFilter::All;
                                }
                                on_change.call(next);
                            },
                            option { value: "", "All Types" }
                            for &(race, label) in Race::ALL_RACES {
                                if effective_caps.race_mask.contains(race) || selected_race_label == label {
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
                            inputmode: "numeric",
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
                                effective_caps.set_level_rank_link(
                                    &mut next,
                                    evt.value().trim().parse::<u8>().ok(),
                                );
                                on_change.call(next);
                            },
                        }
                    }

                    if show_scale {
                        div { class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "Scale:" }
                            input {
                                r#type: "number",
                                inputmode: "numeric",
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
                                    if !effective_caps.supports_category(next.category) {
                                        next.category = CorpusCategoryFilter::All;
                                    }
                                    on_change.call(next);
                                },
                            }
                        }
                    }

                    div { class: "mdm-facet-select-wrap",
                        span { class: "mdm-facet-label", "ATK:" }
                        input {
                            r#type: "number",
                            inputmode: "numeric",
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
                                if !effective_caps.supports_category(next.category) {
                                    next.category = CorpusCategoryFilter::All;
                                }
                                on_change.call(next);
                            },
                        }
                        span { class: "stat-range-sep", "–" }
                        input {
                            r#type: "number",
                            inputmode: "numeric",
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
                                if !effective_caps.supports_category(next.category) {
                                    next.category = CorpusCategoryFilter::All;
                                }
                                on_change.call(next);
                            },
                        }
                    }

                    if show_def {
                        div { class: "mdm-facet-select-wrap",
                            span { class: "mdm-facet-label", "DEF:" }
                            input {
                                r#type: "number",
                                inputmode: "numeric",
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
                                    if !effective_caps.supports_category(next.category) {
                                        next.category = CorpusCategoryFilter::All;
                                    }
                                    on_change.call(next);
                                },
                            }
                            span { class: "stat-range-sep", "–" }
                            input {
                                r#type: "number",
                                inputmode: "numeric",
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
                                    if !effective_caps.supports_category(next.category) {
                                        next.category = CorpusCategoryFilter::All;
                                    }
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
}

#[cfg(test)]
mod tests {
    use super::archetype_combobox_dom_ids;
    use std::collections::HashSet;

    #[test]
    fn modal_and_inline_archetype_combobox_dom_ids_never_collide() {
        let mut seen_ids = HashSet::new();
        let cases: &[(&str, Option<usize>)] = &[
            ("explorer", None),
            ("drawer-0", Some(0)),
            ("drawer-1", Some(1)),
            ("drawer-2", Some(2)),
            ("archetype-0", Some(0)),
            ("archetype-1", Some(1)),
            ("archetype-2", Some(2)),
            ("modal-drawer-0", Some(0)),
            ("modal-drawer-1", Some(1)),
            ("modal-drawer-2", Some(2)),
            ("modal-archetype-0", Some(0)),
            ("modal-archetype-1", Some(1)),
            ("modal-archetype-2", Some(2)),
        ];

        for &(scope_key, sec_idx) in cases {
            let (box_id, input_id, drop_id) = archetype_combobox_dom_ids(scope_key, sec_idx);
            if scope_key.starts_with("modal-") || scope_key.starts_with("archetype-") {
                assert_eq!(box_id, format!("{scope_key}-archetype-combobox"));
                assert_eq!(input_id, format!("{scope_key}-archetype-input"));
                assert_eq!(drop_id, format!("{scope_key}-archetype-dropdown"));
            }
            assert!(
                seen_ids.insert(box_id.clone()),
                "duplicate combobox DOM id `{box_id}` for scope `{scope_key}`"
            );
            assert!(
                seen_ids.insert(input_id.clone()),
                "duplicate input DOM id `{input_id}` for scope `{scope_key}`"
            );
            assert!(
                seen_ids.insert(drop_id.clone()),
                "duplicate dropdown DOM id `{drop_id}` for scope `{scope_key}`"
            );
        }

        // Preserve existing non-modal Explorer and Related Cards inline IDs
        assert_eq!(
            archetype_combobox_dom_ids("explorer", None),
            (
                "explorer-archetype-combobox".to_string(),
                "explorer-archetype-input".to_string(),
                "explorer-archetype-dropdown".to_string(),
            )
        );
        assert_eq!(
            archetype_combobox_dom_ids("drawer-0", Some(0)),
            (
                "req-archetype-combobox".to_string(),
                "req-archetype-input".to_string(),
                "req-archetype-dropdown".to_string(),
            )
        );
        assert_eq!(
            archetype_combobox_dom_ids("drawer-2", Some(2)),
            (
                "req-archetype-combobox-2".to_string(),
                "req-archetype-input-2".to_string(),
                "req-archetype-dropdown-2".to_string(),
            )
        );
    }
}
