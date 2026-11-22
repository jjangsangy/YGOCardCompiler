use crate::CardSummary;
use dioxus::prelude::*;
use std::cmp::Reverse;
use std::rc::Rc;
use ygo_psct_core::archetype::{
    contains_word_bounded_ignore_ascii_case, starts_with_ignore_ascii_case, ArchetypeRegistry,
};
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::{
    contains_ignore_ascii_case, CardCategoryFilter, CardSearchFilter, CorpusCategoryFilter,
};
use ygo_psct_core::types::{Attribute, CardType, Race};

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
    let mut non_arch_filter = filter.clone();
    non_arch_filter.clear_archetypes();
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
                    non_arch_filter.matches_card_with_prepared_archetype(
                        card,
                        &ygo_psct_core::archetype::PreparedArchetypeFilter::None,
                    )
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
    F: FnMut(&'a ygo_psct_core::archetype::ResolvedArchetype) -> usize,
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

    fn corpus_capabilities_for_category(idx: &CardIndex, active_cat: CorpusCategoryFilter) -> Self {
        const ALL_CATS: [CorpusCategoryFilter; 7] = [
            CorpusCategoryFilter::All,
            CorpusCategoryFilter::Monster,
            CorpusCategoryFilter::MainDeckMonster,
            CorpusCategoryFilter::ExtraDeck,
            CorpusCategoryFilter::Pendulum,
            CorpusCategoryFilter::Spell,
            CorpusCategoryFilter::Trap,
        ];
        let cat_slot = match active_cat {
            CorpusCategoryFilter::All => 0,
            CorpusCategoryFilter::Monster => 1,
            CorpusCategoryFilter::MainDeckMonster => 2,
            CorpusCategoryFilter::ExtraDeck => 3,
            CorpusCategoryFilter::Pendulum => 4,
            CorpusCategoryFilter::Spell => 5,
            CorpusCategoryFilter::Trap => 6,
        };
        thread_local! {
            static CORPUS_CAPS_CACHE: std::cell::RefCell<Option<(usize, usize, [PoolCapabilities; 7])>> =
                const { std::cell::RefCell::new(None) };
        }
        let cards = idx.cards();
        let key_ptr = cards.as_ptr() as usize;
        let key_len = cards.len();
        CORPUS_CAPS_CACHE.with(|cell| {
            if let Some((p, l, ref table)) = *cell.borrow() {
                if p == key_ptr && l == key_len {
                    return table[cat_slot];
                }
            }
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
            let res = table[cat_slot];
            *cell.borrow_mut() = Some((key_ptr, key_len, table));
            res
        })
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
                ygo_psct_core::archetype::PreparedArchetypeFilter::None => return fallback_caps(),
                ygo_psct_core::archetype::PreparedArchetypeFilter::Single(arch) => {
                    for &cid in &arch.member_card_ids {
                        if let Some(c) = idx.get_card(cid) {
                            observe_card(c.card_type.bits(), c.attribute.bits(), c.race.bits());
                        }
                    }
                }
                ygo_psct_core::archetype::PreparedArchetypeFilter::Multi(archs) => {
                    for arch in archs {
                        for &cid in &arch.member_card_ids {
                            if let Some(c) = idx.get_card(cid) {
                                observe_card(c.card_type.bits(), c.attribute.bits(), c.race.bits());
                            }
                        }
                    }
                }
                ygo_psct_core::archetype::PreparedArchetypeFilter::Fallback(_)
                | ygo_psct_core::archetype::PreparedArchetypeFilter::Mixed { .. } => {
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
