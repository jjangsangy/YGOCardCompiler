use crate::app::{CorpusCategoryFilter, Route, WorkspaceTab};
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::ActiveRequirementQuery;
use crate::requirements::matches_non_archetype_constraints;
use crate::{CardSummary, ResolvedRequirementSet};
use dioxus::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::fuzzy::{score_name, PreparedQuery};
use ygo_psct_core::query::{CardQuery, CardSearchFilter};
use ygo_psct_core::rate_limiter::{
    compute_section_page_size, paginate_items, MAX_DRAWER_TOTAL_CARDS,
};
use ygo_psct_core::types::{Attribute, CardType, Race};

/// Strips compiler/filter prefixes and converts requirement labels into natural Yu-Gi-Oh! player headings.
pub fn format_friendly_group_title(raw_label: &str) -> String {
    let stripped = raw_label
        .strip_prefix("Resolution Filter: ")
        .or_else(|| raw_label.strip_prefix("Cost/Target Filter: "))
        .or_else(|| raw_label.strip_prefix("Cost / Target Filter: "))
        .or_else(|| raw_label.strip_prefix("Condition Filter: "))
        .or_else(|| raw_label.strip_prefix("Material Filter: "))
        .or_else(|| raw_label.strip_prefix("Summon Filter: "))
        .or_else(|| raw_label.strip_prefix("Resolution Clause Filter: "))
        .or_else(|| raw_label.strip_prefix("Requirement Filter: "))
        .or_else(|| raw_label.strip_prefix("Step Filter: "))
        .unwrap_or(raw_label)
        .trim();

    if let Some((cat_head, rest)) = stripped.split_once(" that mentions ") {
        let plural_head = if cat_head == "Spell/Trap" {
            "Spells/Traps".to_string()
        } else if let Some(prefix) = cat_head.strip_suffix(" Spell/Trap") {
            format!("{prefix} Spells/Traps")
        } else if cat_head == "Monster" {
            "Monsters".to_string()
        } else if let Some(prefix) = cat_head.strip_suffix(" Monster") {
            format!("{prefix} Monsters")
        } else if cat_head == "Spell" {
            "Spells".to_string()
        } else if let Some(prefix) = cat_head.strip_suffix(" Spell") {
            format!("{prefix} Spells")
        } else if cat_head == "Trap" {
            "Traps".to_string()
        } else if let Some(prefix) = cat_head.strip_suffix(" Trap") {
            format!("{prefix} Traps")
        } else {
            format!("{cat_head}s")
        };
        return format!("{plural_head} that mention {rest}");
    }
    if let Some(rest) = stripped.strip_prefix("Cards mentioning ") {
        return format!("Cards that mention {rest}");
    }
    if let Some((head_part, stat_part)) = stripped.split_once(" with ") {
        let plural_head = format_friendly_group_title(head_part);
        if plural_head != head_part {
            return format!("{plural_head} with {stat_part}");
        }
    }
    if stripped == "monster" || stripped == "Monster" {
        return "Monsters".to_string();
    }
    if stripped == "Tuner" {
        return "Tuners".to_string();
    }
    if stripped == "non-Tuner" {
        return "non-Tuners".to_string();
    }
    if let Some(prefix) = stripped.strip_suffix(" monster") {
        return format!("{prefix} Monsters");
    }
    if let Some(prefix) = stripped.strip_suffix(" Monster") {
        return format!("{prefix} Monsters");
    }
    if let Some(prefix) = stripped.strip_suffix(" monsters") {
        return format!("{prefix} Monsters");
    }
    if let Some(prefix) = stripped.strip_suffix(" card") {
        return format!("{prefix} Cards");
    }
    if let Some(prefix) = stripped.strip_suffix(" cards") {
        return format!("{prefix} Cards");
    }
    if let Some(prefix) = stripped.strip_suffix(" Spell/Trap") {
        return format!("{prefix} Spells/Traps");
    }
    if let Some(prefix) = stripped.strip_suffix(" Spell") {
        return format!("{prefix} Spells");
    }
    if let Some(prefix) = stripped.strip_suffix(" Trap") {
        return format!("{prefix} Traps");
    }
    if let Some(prefix) = stripped.strip_suffix(" Tuner") {
        return format!("{prefix} Tuners");
    }
    if let Some(prefix) = stripped.strip_suffix(" non-Tuner") {
        return format!("{prefix} non-Tuners");
    }
    stripped.to_string()
}

/// Returns an optional plain-English ruling tip when a group involves "mentions", archetype, counter, or token rules.
fn friendly_ruling_tip(query: &CardQuery, raw_note: &str) -> Option<String> {
    if raw_note.starts_with("Ruling Tip:") {
        return Some(raw_note.to_string());
    }
    match query {
        CardQuery::MentionsCard(_) => Some(
            "Ruling Tip: Only includes cards that specifically write this card's exact name in their text. Cards that only refer to an archetype (such as '\"Dark Magician\" monster' on The Eye of Timaeus) are not included."
                .to_string(),
        ),
        CardQuery::And(children)
            if children
                .iter()
                .any(|c| matches!(c, CardQuery::MentionsCard(_))) =>
        {
            Some(
                "Ruling Tip: This effect only searches cards that specifically write the card's exact name in their text. Cards that only say '\"Dark Magician\" monster' (like The Eye of Timaeus) refer to the archetype instead and cannot be searched."
                    .to_string(),
            )
        }
        CardQuery::Archetype {
            name,
            setcode: Some(_),
        } => Some(format!(
            "Ruling Tip: Includes any card with \"{name}\" in its name (or always treated as an \"{name}\" card)."
        )),
        _ => None,
    }
}

/// Filters and ranks a list of `CardSummary` items by fuzzy card-name matching.
pub fn filter_similar_cards(cards: &[CardSummary], raw_query: &str) -> Vec<CardSummary> {
    filter_similar_cards_with_facets(cards, raw_query, &CardSearchFilter::default(), None)
}

/// Pre-filters `CardSummary` items by bitwise `CardSearchFilter` facets before running fuzzy name scoring.
pub fn filter_similar_cards_with_facets(
    cards: &[CardSummary],
    raw_query: &str,
    filter: &CardSearchFilter,
    index: Option<&CardIndex>,
) -> Vec<CardSummary> {
    let is_spell_trap_only = !cards.is_empty()
        && cards
            .iter()
            .all(|c| !CardType::from_bits_truncate(c.card_type_bits).is_monster());
    let mut effective_filter;
    let active_filter = if is_spell_trap_only
        && filter.category == CorpusCategoryFilter::All
        && filter
            .card_type_mask
            .intersects(CardType::NORMAL | CardType::RITUAL)
    {
        effective_filter = filter.clone();
        if effective_filter.card_type_mask.contains(CardType::NORMAL) {
            effective_filter.card_type_mask.remove(CardType::NORMAL);
            for cat in [
                ygo_psct_core::query::CardCategoryFilter::NormalSpell,
                ygo_psct_core::query::CardCategoryFilter::NormalTrap,
            ] {
                if !effective_filter.sub_categories.contains(&cat) {
                    effective_filter.sub_categories.push(cat);
                }
            }
        }
        if effective_filter.card_type_mask.contains(CardType::RITUAL) {
            effective_filter.card_type_mask.remove(CardType::RITUAL);
            let cat = ygo_psct_core::query::CardCategoryFilter::RitualSpell;
            if !effective_filter.sub_categories.contains(&cat) {
                effective_filter.sub_categories.push(cat);
            }
        }
        &effective_filter
    } else {
        filter
    };
    let has_facets = !active_filter.is_empty();
    if raw_query.trim().is_empty() {
        if !has_facets {
            return cards.to_vec();
        }
        return cards
            .iter()
            .filter(|c| c.matches_filter(active_filter, index))
            .cloned()
            .collect();
    }
    let prepared = PreparedQuery::new(raw_query);
    let mut scored: Vec<(i32, &CardSummary)> = cards
        .iter()
        .filter(|c| !has_facets || c.matches_filter(active_filter, index))
        .filter_map(|c| score_name(&c.name, &prepared).map(|s| (s, c)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    scored.into_iter().map(|(_, c)| c.clone()).collect()
}

fn extract_primary_archetype_name(q: &CardQuery) -> Option<&str> {
    match q {
        CardQuery::Archetype { name, .. } => Some(name.as_str()),
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().find_map(extract_primary_archetype_name)
        }
        CardQuery::Except(base, _) => extract_primary_archetype_name(base),
        _ => None,
    }
}

/// Expands and orders the requirement sets displayed in the Related Cards drawer.
/// When `active_req` is `Some`, its resolved group(s) are placed first at index 0.
pub fn expand_requirements_for_drawer(
    current_card_id: u32,
    card_requirements: &[ResolvedRequirementSet],
    active_req: Option<&ActiveRequirementQuery>,
    idx_rc: &CardIndex,
) -> Vec<ResolvedRequirementSet> {
    if let Some(req) = active_req {
        let req_friendly = format_friendly_group_title(&req.label);
        let first_group = if let Some(existing) = card_requirements
            .iter()
            .find(|existing| {
                if existing.cards.is_empty() {
                    return false;
                }
                let ex_friendly = format_friendly_group_title(&existing.label);
                existing.label == req.label
                    || ex_friendly == req_friendly
                    || ex_friendly
                        .strip_prefix(&req_friendly)
                        .is_some_and(|rest| rest.starts_with(" (except "))
            })
            .or_else(|| {
                let req_or_friendly = format!("{req_friendly} or ");
                let req_or_raw = format!("{} or ", req.label);
                card_requirements.iter().find(|existing| {
                    if existing.cards.is_empty() {
                        return false;
                    }
                    let ex_friendly = format_friendly_group_title(&existing.label);
                    ex_friendly.starts_with(&req_or_friendly)
                        || ex_friendly.starts_with(&req_or_raw)
                        || existing.label.contains(&req_or_raw)
                        || existing.label.contains(&req.label)
                })
            })
            .or_else(|| {
                card_requirements.iter().find(|existing| {
                    !existing.cards.is_empty()
                        && (existing.query == req.query
                            || matches!(
                                &req.query,
                                CardQuery::NamedCard(id)
                                    if (existing.label == "Specifically Named Cards"
                                        && existing.cards.iter().any(|c| c.id == *id))
                                        || matches!(
                                            &existing.query,
                                            CardQuery::And(children)
                                                if children.contains(&CardQuery::NamedCard(*id))
                                        )
                            ))
                })
            }) {
            existing.clone()
        } else {
            let mut matches: Vec<CardSummary> = idx_rc
                .evaluate_query(&req.query)
                .into_iter()
                .map(CardSummary::from)
                .collect();

            if matches.is_empty() {
                match &req.query {
                    CardQuery::NamedCard(target_id) => {
                        if let Some(c) = idx_rc.get_card(*target_id) {
                            matches.push(CardSummary::from(c));
                        }
                    }
                    CardQuery::Archetype {
                        name,
                        setcode: None,
                    } => {
                        matches = idx_rc
                            .find_cards_with_desc_substring(name, current_card_id)
                            .into_iter()
                            .filter(|c| matches_non_archetype_constraints(c, &req.query, idx_rc))
                            .map(CardSummary::from)
                            .collect();
                        if matches.is_empty() {
                            matches = idx_rc
                                .find_cards_with_desc_substring(name, 0)
                                .into_iter()
                                .filter(|c| {
                                    matches_non_archetype_constraints(c, &req.query, idx_rc)
                                })
                                .map(CardSummary::from)
                                .collect();
                        }
                    }
                    CardQuery::And(children) => {
                        if let Some(CardQuery::Archetype {
                            name,
                            setcode: None,
                        }) = children
                            .iter()
                            .find(|c| matches!(c, CardQuery::Archetype { setcode: None, .. }))
                        {
                            matches = idx_rc
                                .find_cards_with_desc_substring(name, current_card_id)
                                .into_iter()
                                .filter(|c| {
                                    matches_non_archetype_constraints(c, &req.query, idx_rc)
                                })
                                .map(CardSummary::from)
                                .collect();
                            if matches.is_empty() {
                                matches = idx_rc
                                    .find_cards_with_desc_substring(name, 0)
                                    .into_iter()
                                    .filter(|c| {
                                        matches_non_archetype_constraints(c, &req.query, idx_rc)
                                    })
                                    .map(CardSummary::from)
                                    .collect();
                            }
                        }
                    }
                    _ => {}
                }
            }

            if extract_primary_archetype_name(&req.query).is_some() && !matches.is_empty() {
                if let Some(existing_same_cards) = card_requirements.iter().find(|existing| {
                    extract_primary_archetype_name(&existing.query).is_some()
                        && existing.cards.len() == matches.len()
                        && existing
                            .cards
                            .iter()
                            .zip(matches.iter())
                            .all(|(a, b)| a.id == b.id)
                }) {
                    existing_same_cards.clone()
                } else {
                    ResolvedRequirementSet {
                        label: req.label.clone(),
                        rule_note: req.rule_note.clone(),
                        query: req.query.clone(),
                        cards: matches,
                    }
                }
            } else {
                ResolvedRequirementSet {
                    label: req.label.clone(),
                    rule_note: req.rule_note.clone(),
                    query: req.query.clone(),
                    cards: matches,
                }
            }
        };

        let first_friendly = format_friendly_group_title(&first_group.label);
        let mut combined = vec![first_group.clone()];
        for existing in card_requirements {
            if existing.label != first_group.label
                && existing.query != first_group.query
                && format_friendly_group_title(&existing.label) != first_friendly
            {
                combined.push(existing.clone());
            }
        }
        combined
    } else {
        card_requirements.to_vec()
    }
}

#[component]
pub fn RequirementDrawerView(
    current_card_id: u32,
    card_index: Signal<Rc<CardIndex>>,
    card_requirements: Vec<ResolvedRequirementSet>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    search_query: String,
    category_filter: CorpusCategoryFilter,
    is_visible: bool,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_pages = use_signal(HashMap::<usize, usize>::new);
    let mut section_searches = use_signal(HashMap::<usize, String>::new);
    let mut section_filters = use_signal(HashMap::<usize, CardSearchFilter>::new);
    let mut section_filter_open = use_signal(HashMap::<usize, bool>::new);
    let mut section_more_facets = use_signal(HashMap::<usize, bool>::new);
    let mut last_card_id = use_signal(|| current_card_id);
    let mut last_active_label = use_signal(|| None::<String>);
    let mut last_req_signature = use_signal(Vec::<(String, Vec<u32>)>::new);

    let active_req = active_query();
    let active_label = active_req.as_ref().map(|r| r.label.clone());
    let req_signature: Vec<(String, Vec<u32>)> = card_requirements
        .iter()
        .map(|r| (r.label.clone(), r.cards.iter().map(|c| c.id).collect()))
        .collect();

    if last_card_id() != current_card_id
        || last_active_label() != active_label
        || last_req_signature() != req_signature
    {
        last_card_id.set(current_card_id);
        last_active_label.set(active_label);
        last_req_signature.set(req_signature);
        section_pages.set(HashMap::new());
        section_searches.set(HashMap::new());
        section_filters.set(HashMap::new());
        section_filter_open.set(HashMap::new());
        section_more_facets.set(HashMap::new());
    }

    let idx_rc = card_index();
    let expanded_requirements = expand_requirements_for_drawer(
        current_card_id,
        &card_requirements,
        active_req.as_ref(),
        &idx_rc,
    );

    let group_count = expanded_requirements.len().max(1);
    let section_page_size = compute_section_page_size(group_count, MAX_DRAWER_TOTAL_CARDS).max(6);

    rsx! {
        div { class: "requirement-drawer",
            div { class: "drawer-header",
                div { class: "drawer-title-row",
                    div {
                        h3 { "Related & Searchable Cards" }
                        span { class: "drawer-subtitle", id: "drawer-subtitle",
                            "Cards that work with or can be searched by this effect ({section_page_size} per page)."
                        }
                    }
                    if active_req.is_some() {
                        Link {
                            to: Route::CardTab {
                                card_id: current_card_id,
                                tab: WorkspaceTab::Matches,
                                q: search_query.clone(),
                                cat: category_filter,
                            },
                            class: "filter-chip",
                            id: "show-all-effect-cards-link",
                            onclick: move |_| {
                                active_query.set(None);
                                section_pages.set(HashMap::new());
                            },
                            "Show all cards for this effect"
                        }
                    }
                }
            }

            div {
                id: "requirement-sets-container",
                class: "requirement-sets-container",
                if expanded_requirements.is_empty() {
                    div { class: "requirement-set-box",
                        div { class: "requirement-rule-note",
                            "This card has a general effect and does not require a specific card name or archetype."
                        }
                    }
                } else {
                    for (set_idx , set) in expanded_requirements.into_iter().enumerate() {
                        {
                            let friendly_title = format_friendly_group_title(&set.label);
                            let tip_opt = friendly_ruling_tip(&set.query, &set.rule_note);
                            let total_unfiltered = set.cards.len();
                            let search_val = section_searches()
                                .get(&set_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_filter = section_filters()
                                .get(&set_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_facet_count = entry_filter.active_facet_count()
                                + usize::from(entry_filter.category != CorpusCategoryFilter::All);
                            let has_entry_facets = entry_facet_count > 0;
                            let is_filter_open = section_filter_open()
                                .get(&set_idx)
                                .copied()
                                .unwrap_or(false);
                            let is_more_facets_open = section_more_facets()
                                .get(&set_idx)
                                .copied()
                                .unwrap_or(false);
                            let entry_arch_val = entry_filter.archetype.clone().unwrap_or_default();
                            let entry_level_val = entry_filter
                                .level_rank_link
                                .map(|v| v.to_string())
                                .unwrap_or_default();
                            let selected_entry_race_bits = entry_filter.race_mask.bits();
                            let has_monsters = set
                                .cards
                                .iter()
                                .any(|c| CorpusCategoryFilter::Monster.matches(c.card_type_bits));
                            let has_spells = set
                                .cards
                                .iter()
                                .any(|c| CorpusCategoryFilter::Spell.matches(c.card_type_bits));
                            let has_traps = set
                                .cards
                                .iter()
                                .any(|c| CorpusCategoryFilter::Trap.matches(c.card_type_bits));
                            let has_extra_deck = set
                                .cards
                                .iter()
                                .any(|c| CorpusCategoryFilter::ExtraDeck.matches(c.card_type_bits));
                            let has_pendulum = set
                                .cards
                                .iter()
                                .any(|c| CorpusCategoryFilter::Pendulum.matches(c.card_type_bits));
                            let mut available_non_all_categories = Vec::with_capacity(5);
                            if has_monsters {
                                available_non_all_categories.push(CorpusCategoryFilter::Monster);
                            }
                            if has_spells {
                                available_non_all_categories.push(CorpusCategoryFilter::Spell);
                            }
                            if has_traps {
                                available_non_all_categories.push(CorpusCategoryFilter::Trap);
                            }
                            if has_extra_deck {
                                available_non_all_categories.push(CorpusCategoryFilter::ExtraDeck);
                            }
                            if has_pendulum {
                                available_non_all_categories.push(CorpusCategoryFilter::Pendulum);
                            }
                            let show_category_pills = available_non_all_categories.len() > 1;
                            let is_monster_only_section = has_monsters && !has_spells && !has_traps;
                            let is_spell_trap_section =
                                !set.cards.is_empty() && !has_monsters && (has_spells || has_traps);
                            let show_spell_trap_primary = is_spell_trap_section
                                || matches!(
                                    entry_filter.category,
                                    CorpusCategoryFilter::Spell | CorpusCategoryFilter::Trap
                                );
                            let spell_trap_options =
                                if entry_filter.category == CorpusCategoryFilter::Spell
                                    || (has_spells && !has_traps)
                                {
                                    CardSearchFilter::SPELL_SUBTYPE_OPTIONS
                                } else if entry_filter.category == CorpusCategoryFilter::Trap
                                    || (has_traps && !has_spells)
                                {
                                    CardSearchFilter::TRAP_SUBTYPE_OPTIONS
                                } else {
                                    CardSearchFilter::SPELL_TRAP_SUBTYPE_OPTIONS
                                };
                            let show_more_spell_trap_subtypes = !is_monster_only_section
                                && (has_spells || has_traps)
                                && !matches!(
                                    entry_filter.category,
                                    CorpusCategoryFilter::Monster
                                        | CorpusCategoryFilter::ExtraDeck
                                        | CorpusCategoryFilter::Pendulum
                                );

                            let filtered_cards = filter_similar_cards_with_facets(
                                &set.cards,
                                &search_val,
                                &entry_filter,
                                Some(&idx_rc),
                            );
                            let match_count = filtered_cards.len();
                            let count_word = if match_count == 1 { "card" } else { "cards" };
                            let total_count_word = if total_unfiltered == 1 { "card" } else { "cards" };

                            let requested_page = section_pages().get(&set_idx).copied().unwrap_or(0);
                            let page_slice = paginate_items(&filtered_cards, requested_page, section_page_size);
                            let current_page = page_slice.page;
                            let total_pages = page_slice.total_pages;
                            let has_prev = page_slice.has_prev;
                            let has_next = page_slice.has_next;
                            let range_start = page_slice.display_start;
                            let range_end = page_slice.display_end;
                            let visible_cards = page_slice.items;

                            rsx! {
                                div {
                                    key: "req-set-{set_idx}-{friendly_title}",
                                    class: "requirement-set-box",
                                    "data-similar-section": "{set_idx}",
                                    div { class: "requirement-set-header",
                                        div { class: "requirement-set-title",
                                            "{friendly_title} "
                                            span { class: "req-match-count",
                                                if search_val.trim().is_empty() && !has_entry_facets {
                                                    "({match_count} {count_word})"
                                                } else {
                                                    "({match_count} of {total_unfiltered} {total_count_word})"
                                                }
                                            }
                                        }
                                    }

                                    // Per-section search, filter toggle & pagination toolbar
                                    div {
                                        class: "similar-cards-toolbar",
                                        "data-section-toolbar": "{set_idx}",
                                        div { class: "similar-search-wrap",
                                            input {
                                                r#type: "search",
                                                class: "similar-search-input",
                                                "data-similar-search": "{set_idx}",
                                                placeholder: "Filter {friendly_title} by name...",
                                                value: "{search_val}",
                                                oninput: move |evt| {
                                                    let val = evt.value();
                                                    section_searches.write().insert(set_idx, val);
                                                    section_pages.write().insert(set_idx, 0);
                                                },
                                            }
                                            if !search_val.is_empty() {
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn similar-search-clear",
                                                    onclick: move |_| {
                                                        section_searches.write().remove(&set_idx);
                                                        section_pages.write().insert(set_idx, 0);
                                                    },
                                                    "Clear"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: if is_filter_open || has_entry_facets {
                                                    "filter-chip mdm-filter-toggle-btn active"
                                                } else {
                                                    "filter-chip mdm-filter-toggle-btn"
                                                },
                                                "data-section-filter-toggle": "{set_idx}",
                                                "aria-expanded": "{is_filter_open}",
                                                onclick: move |_| {
                                                    section_filter_open.write().insert(set_idx, !is_filter_open);
                                                },
                                                if is_filter_open {
                                                    if entry_facet_count > 0 {
                                                        "Hide Filters ({entry_facet_count}) ▴"
                                                    } else {
                                                        "Hide Filters ▴"
                                                    }
                                                } else if entry_facet_count > 0 {
                                                    "Filters ({entry_facet_count}) ▾"
                                                } else {
                                                    "Filters ▾"
                                                }
                                            }
                                            if has_entry_facets {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip mdm-reset-chip",
                                                    "data-section-filter-reset": "{set_idx}",
                                                    onclick: move |_| {
                                                        section_filters.write().remove(&set_idx);
                                                        section_pages.write().insert(set_idx, 0);
                                                    },
                                                    "✕ Reset"
                                                }
                                            }
                                        }
                                        div {
                                            class: "similar-pagination-controls",
                                            "data-similar-pagination": "{set_idx}",
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-prev",
                                                "data-page-action": "prev",
                                                disabled: !has_prev,
                                                onclick: move |_| {
                                                    if current_page > 0 {
                                                        section_pages.write().insert(set_idx, current_page - 1);
                                                    }
                                                },
                                                "‹ Prev"
                                            }
                                            span {
                                                class: "pagination-info",
                                                "data-page-current": "{current_page + 1}",
                                                "data-page-total": "{total_pages}",
                                                "Page {current_page + 1} / {total_pages} ({range_start}–{range_end} of {match_count})"
                                            }
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-next",
                                                "data-page-action": "next",
                                                disabled: !has_next,
                                                onclick: move |_| {
                                                    if has_next {
                                                        section_pages.write().insert(set_idx, current_page + 1);
                                                    }
                                                },
                                                "Next ›"
                                            }
                                        }
                                    }

                                    // Per-entry collapsible Master Duel Meta–style facet filter panel (hidden by default)
                                    if is_filter_open {
                                        div {
                                            class: "mdm-facet-panel drawer-facet-panel",
                                            "data-section-facet-panel": "{set_idx}",
                                            div { class: "mdm-facet-top-row",
                                                if show_category_pills {
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label", "Category:" }
                                                        for cat_val in std::iter::once(CorpusCategoryFilter::All)
                                                            .chain(available_non_all_categories.iter().copied())
                                                        {
                                                            {
                                                                let cat_code = cat_val.code();
                                                                let cat_label = cat_val.label();
                                                                let is_on = entry_filter.category == cat_val;
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-cat-{set_idx}-{cat_code}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-category": "{cat_code}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            let mut map = section_filters.write();
                                                                            let f = map.entry(set_idx).or_default();
                                                                            let next_cat = if f.category == cat_val {
                                                                                CorpusCategoryFilter::All
                                                                            } else {
                                                                                cat_val
                                                                            };
                                                                            f.sanitize_for_category(next_cat);
                                                                            drop(map);
                                                                            section_pages.write().insert(set_idx, 0);
                                                                        },
                                                                        "{cat_label}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                if show_spell_trap_primary {
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label", "Spell / Trap Subtypes:" }
                                                        for &(sub_cat, label) in spell_trap_options {
                                                            {
                                                                let is_on = entry_filter.has_sub_category(sub_cat);
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-st-primary-{set_idx}-{label}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-spelltrap": "{label}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            section_filters.write().entry(set_idx).or_default().toggle_sub_category(sub_cat);
                                                                            section_pages.write().insert(set_idx, 0);
                                                                        },
                                                                        "{label}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label", "Card Type:" }
                                                        for &(flag, label) in &[
                                                            (CardType::NORMAL, "Normal"),
                                                            (CardType::EFFECT, "Effect"),
                                                            (CardType::RITUAL, "Ritual"),
                                                            (CardType::FUSION, "Fusion"),
                                                            (CardType::SYNCHRO, "Synchro"),
                                                            (CardType::XYZ, "Xyz"),
                                                            (CardType::PENDULUM, "Pendulum"),
                                                            (CardType::LINK, "Link"),
                                                            (CardType::TUNER, "Tuner"),
                                                        ] {
                                                            {
                                                                let is_on = entry_filter.card_type_mask.contains(flag);
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-ct-{set_idx}-{label}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-subtype": "{label}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            section_filters.write().entry(set_idx).or_default().toggle_card_type(flag);
                                                                            section_pages.write().insert(set_idx, 0);
                                                                        },
                                                                        "{label}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label", "Attribute:" }
                                                        for &(attr, label) in Attribute::ALL_ATTRIBUTES {
                                                            {
                                                                let is_on = entry_filter.attribute_mask.contains(attr);
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-attr-{set_idx}-{label}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-attribute": "{label}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            section_filters.write().entry(set_idx).or_default().toggle_attribute(attr);
                                                                            section_pages.write().insert(set_idx, 0);
                                                                        },
                                                                        "{label}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }

                                            div { class: "mdm-facet-controls-row",
                                                if !show_spell_trap_primary {
                                                    div { class: "mdm-facet-select-wrap",
                                                        span { class: "preset-label", "Monster Type:" }
                                                        select {
                                                            class: "mdm-facet-select",
                                                            "data-drawer-race-select": "{set_idx}",
                                                            value: "{selected_entry_race_bits}",
                                                            onchange: move |evt| {
                                                                let val = evt.value().parse::<u64>().unwrap_or(0);
                                                                section_filters.write().entry(set_idx).or_default().race_mask =
                                                                    Race::from_bits_truncate(val);
                                                                section_pages.write().insert(set_idx, 0);
                                                            },
                                                            option { value: "0", "All 26 Monster Types" }
                                                            for &(race, label) in Race::ALL_RACES {
                                                                option {
                                                                    key: "drawer-race-opt-{set_idx}-{label}",
                                                                    value: "{race.bits()}",
                                                                    selected: selected_entry_race_bits == race.bits(),
                                                                    "{label}"
                                                                }
                                                            }
                                                        }
                                                    }

                                                    div { class: "mdm-facet-select-wrap",
                                                        span { class: "preset-label", "Lv / Rk / Link:" }
                                                        select {
                                                            class: "mdm-facet-select",
                                                            "data-drawer-level-select": "{set_idx}",
                                                            value: "{entry_level_val}",
                                                            onchange: move |evt| {
                                                                let lv_opt = evt.value().parse::<u8>().ok();
                                                                section_filters.write().entry(set_idx).or_default().level_rank_link = lv_opt;
                                                                section_pages.write().insert(set_idx, 0);
                                                            },
                                                            option { value: "", "Any" }
                                                            for lv in 1u8..=13u8 {
                                                                option {
                                                                    key: "drawer-lv-opt-{set_idx}-{lv}",
                                                                    value: "{lv}",
                                                                    selected: entry_filter.level_rank_link == Some(lv),
                                                                    "Lv/Rk/Link {lv}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }

                                                div { class: "mdm-facet-select-wrap mdm-archetype-wrap",
                                                    span { class: "preset-label", "Archetype:" }
                                                    input {
                                                        r#type: "search",
                                                        class: "similar-search-input mdm-archetype-input",
                                                        "data-drawer-archetype": "{set_idx}",
                                                        list: "archetype-datalist",
                                                        placeholder: "Archetype (e.g. Rokket, Xyz Dragon)...",
                                                        value: "{entry_arch_val}",
                                                        oninput: move |evt| {
                                                            let val = evt.value();
                                                            section_filters.write().entry(set_idx).or_default().archetype =
                                                                if val.trim().is_empty() {
                                                                    None
                                                                } else {
                                                                    Some(val)
                                                                };
                                                            section_pages.write().insert(set_idx, 0);
                                                        },
                                                    }
                                                }

                                                if !show_spell_trap_primary {
                                                    button {
                                                        r#type: "button",
                                                        class: if is_more_facets_open { "filter-chip active" } else { "filter-chip" },
                                                        "data-section-more-facets": "{set_idx}",
                                                        onclick: move |_| {
                                                            section_more_facets.write().insert(set_idx, !is_more_facets_open);
                                                        },
                                                        if is_more_facets_open {
                                                            "Fewer Filters ▴"
                                                        } else {
                                                            "More Filters (All 26 Types / Subtypes) ▾"
                                                        }
                                                    }
                                                }

                                                if has_entry_facets {
                                                    button {
                                                        r#type: "button",
                                                        class: "filter-chip mdm-reset-chip",
                                                        "data-section-panel-reset": "{set_idx}",
                                                        onclick: move |_| {
                                                            section_filters.write().remove(&set_idx);
                                                            section_pages.write().insert(set_idx, 0);
                                                        },
                                                        "✕ Reset Filters"
                                                    }
                                                }
                                            }

                                            if is_more_facets_open && !show_spell_trap_primary {
                                                div { class: "mdm-facet-expanded-box",
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label",
                                                            if show_more_spell_trap_subtypes {
                                                                "Abilities & Spell/Trap:"
                                                            } else {
                                                                "Monster Abilities:"
                                                            }
                                                        }
                                                        for &(flag, label) in &[
                                                            (CardType::FLIP, "Flip"),
                                                            (CardType::SPIRIT, "Spirit"),
                                                            (CardType::UNION, "Union"),
                                                            (CardType::GEMINI, "Gemini"),
                                                            (CardType::TOON, "Toon"),
                                                        ] {
                                                            {
                                                                let is_on = entry_filter.card_type_mask.contains(flag);
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-ab-{set_idx}-{label}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-subtype": "{label}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            section_filters.write().entry(set_idx).or_default().toggle_card_type(flag);
                                                                            section_pages.write().insert(set_idx, 0);
                                                                        },
                                                                        "{label}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        if show_more_spell_trap_subtypes {
                                                            for &(sub_cat, label) in spell_trap_options {
                                                                {
                                                                    let is_on = entry_filter.has_sub_category(sub_cat);
                                                                    let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                    rsx! {
                                                                        button {
                                                                            key: "drawer-st-{set_idx}-{label}",
                                                                            r#type: "button",
                                                                            class: "{cls}",
                                                                            "data-drawer-spelltrap": "{label}",
                                                                            "data-section-idx": "{set_idx}",
                                                                            onclick: move |_| {
                                                                                section_filters.write().entry(set_idx).or_default().toggle_sub_category(sub_cat);
                                                                                section_pages.write().insert(set_idx, 0);
                                                                            },
                                                                            "{label}"
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    div { class: "mdm-facet-group",
                                                        span { class: "preset-label", "All 26 Monster Types:" }
                                                        for &(race, label) in Race::ALL_RACES {
                                                            {
                                                                let is_on = entry_filter.race_mask.contains(race);
                                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                                rsx! {
                                                                    button {
                                                                        key: "drawer-race-pill-{set_idx}-{label}",
                                                                        r#type: "button",
                                                                        class: "{cls}",
                                                                        "data-drawer-race": "{label}",
                                                                        "data-section-idx": "{set_idx}",
                                                                        onclick: move |_| {
                                                                            section_filters.write().entry(set_idx).or_default().toggle_race(race);
                                                                            section_pages.write().insert(set_idx, 0);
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
                                    }

                                    if let Some(tip) = tip_opt {
                                        div { class: "ruling-tip-banner",
                                            "{tip}"
                                        }
                                    }

                                    div { class: "requirement-pills",
                                        if visible_cards.is_empty() {
                                            span { class: "req-empty-note", "No matching cards found for this filter." }
                                        } else {
                                            for c in visible_cards {
                                                {
                                                    let cid = c.id;
                                                    let q_for_pill = search_query.clone();
                                                    rsx! {
                                                        CardTileView {
                                                            key: "req-pill-{cid}",
                                                            card: c,
                                                            variant: CardTileVariant::RequirementPill,
                                                            load_artwork: is_visible,
                                                            to: Route::CardTab {
                                                                card_id: cid,
                                                                tab: WorkspaceTab::Psct,
                                                                q: q_for_pill,
                                                                cat: category_filter,
                                                            },
                                                            on_select: move |id| {
                                                                if let Some(handler) = &on_select_card {
                                                                    handler.call(id);
                                                                }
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
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::db::CardIndex;

    #[test]
    fn filter_similar_cards_fuzzy_matches_and_ranks_by_name_only() {
        let index = CardIndex::builtin_demo_index();
        let summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // Empty query preserves original slice
        let all = filter_similar_cards(&summaries, "   ");
        assert_eq!(all.len(), summaries.len());

        // Exact & ambiguous base ranking ("dark magician" ranks "Dark Magician" #1 ahead of "Dark Magician Girl")
        let dm = filter_similar_cards(&summaries, "dark magician");
        assert!(!dm.is_empty());
        assert_eq!(dm[0].name, "Dark Magician");

        // Missing punctuation ("sp little knight" -> "S:P Little Knight", "aa zeus" -> "Divine Arsenal AA-ZEUS - Sky Thunder", "magicians rod" -> "Magician's Rod")
        let sp = filter_similar_cards(&summaries, "sp little knight");
        assert_eq!(sp[0].name, "S:P Little Knight");

        let zeus = filter_similar_cards(&summaries, "aa zeus");
        assert_eq!(zeus[0].name, "Divine Arsenal AA-ZEUS - Sky Thunder");

        let rod = filter_similar_cards(&summaries, "magicians rod");
        assert_eq!(rod[0].name, "Magician's Rod");

        let souls = filter_similar_cards(&summaries, "magician's souls");
        assert_eq!(souls[0].name, "Magicians' Souls");

        // Typo tolerance & transposition ("barone de fluer" -> "Baronne de Fleur", "solem judgement" -> "Solemn Judgment")
        let baronne = filter_similar_cards(&summaries, "barone de fluer");
        assert_eq!(baronne[0].name, "Baronne de Fleur");

        let solemn = filter_similar_cards(&summaries, "solem judgement");
        assert_eq!(solemn[0].name, "Solemn Judgment");

        // Initialism ("dmg" -> "Dark Magician Girl")
        let dmg = filter_similar_cards(&summaries, "dmg");
        assert_eq!(dmg[0].name, "Dark Magician Girl");

        // Description-only words ("excavate") must NOT match
        let desc_only = filter_similar_cards(&summaries, "excavate");
        assert!(desc_only.is_empty());

        // Faceted pre-filtering via CardSearchFilter (Xyz + Dragon, Level 7 + DARK + Dragon, Archetype)
        let xyz_dragon_facet = CardSearchFilter {
            card_type_mask: CardType::XYZ,
            race_mask: Race::DRAGON,
            ..Default::default()
        };
        let xyz_dragons =
            filter_similar_cards_with_facets(&summaries, "", &xyz_dragon_facet, Some(&index));
        assert_eq!(xyz_dragons.len(), 1);
        assert_eq!(xyz_dragons[0].name, "Dark Rebellion Xyz Dragon");

        let lv7_dark_dragon_facet = CardSearchFilter {
            level_rank_link: Some(7),
            attribute_mask: Attribute::DARK,
            race_mask: Race::DRAGON,
            ..Default::default()
        };
        let lv7_dark_dragons =
            filter_similar_cards_with_facets(&summaries, "", &lv7_dark_dragon_facet, Some(&index));
        let lv7_names: Vec<&str> = lv7_dark_dragons.iter().map(|c| c.name.as_str()).collect();
        assert!(lv7_names.contains(&"Red-Eyes Black Dragon"));
        assert!(lv7_names.contains(&"Odd-Eyes Pendulum Dragon"));
    }

    #[test]
    fn expand_requirements_for_drawer_preserves_all_groups_beyond_16() {
        let index = CardIndex::builtin_demo_index();
        let summaries: Vec<CardSummary> = index
            .cards()
            .iter()
            .take(2)
            .map(CardSummary::from)
            .collect();

        let groups: Vec<ResolvedRequirementSet> = (0..20)
            .map(|i| ResolvedRequirementSet {
                label: format!("Requirement Group #{i}"),
                rule_note: format!("Note #{i}"),
                query: CardQuery::NamedCard(1000 + i as u32),
                cards: summaries.clone(),
            })
            .collect();

        // When active_req is None, all 20 groups are returned without truncation
        let expanded_none = expand_requirements_for_drawer(46986414, &groups, None, &index);
        assert_eq!(expanded_none.len(), 20);
        for (i, group) in expanded_none.iter().enumerate() {
            assert_eq!(group.label, format!("Requirement Group #{i}"));
        }

        // When active_req matches an existing group (e.g. group #18), it moves to index 0 and all 20 groups are preserved
        let active_existing = ActiveRequirementQuery {
            label: "Requirement Group #18".to_string(),
            rule_note: "Note #18".to_string(),
            query: CardQuery::NamedCard(1018),
        };
        let expanded_some =
            expand_requirements_for_drawer(46986414, &groups, Some(&active_existing), &index);
        assert_eq!(expanded_some.len(), 20);
        assert_eq!(expanded_some[0].label, "Requirement Group #18");

        // When active_req is a distinct query not in `groups`, all 20 existing groups plus the active group (21 total) are returned
        let active_new = ActiveRequirementQuery {
            label: "Distinct Extra Group".to_string(),
            rule_note: "Extra Note".to_string(),
            query: CardQuery::NamedCard(46986414),
        };
        let expanded_extra =
            expand_requirements_for_drawer(46986414, &groups, Some(&active_new), &index);
        assert_eq!(expanded_extra.len(), 21);
        assert_eq!(expanded_extra[0].label, "Distinct Extra Group");
    }

    #[test]
    fn expand_requirements_for_drawer_does_not_generate_popular_search_subgroups() {
        let index = CardIndex::builtin_demo_index();
        let summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        let single_group = vec![ResolvedRequirementSet {
            label: "Resolution Filter: \"Dark Magician\" card".to_string(),
            rule_note: String::new(),
            query: CardQuery::Archetype {
                name: "Dark Magician".to_string(),
                setcode: Some(0x10a2),
            },
            cards: summaries,
        }];

        let expanded = expand_requirements_for_drawer(46986414, &single_group, None, &index);
        assert_eq!(expanded.len(), 1);
        assert!(
            !expanded.iter().any(|g| {
                g.label.contains("Level 1–4")
                    || g.label.contains("Level 5+")
                    || g.label.contains("Spells & Traps")
                    || g.label.contains("Popular")
            }),
            "Synthetic Popular Searches subgroups must not be generated"
        );
    }

    #[test]
    fn per_entry_filtering_isolates_facet_and_name_filters_between_sections() {
        let index = CardIndex::builtin_demo_index();
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // Simulate two independent requirement entries (Entry 0 and Entry 1)
        let entry_a_cards = all_summaries.clone();
        let entry_b_cards = all_summaries.clone();

        let mut section_filters: HashMap<usize, CardSearchFilter> = HashMap::new();
        let mut section_searches: HashMap<usize, String> = HashMap::new();

        // Apply DARK + Level 7 + Dragon facet filter ONLY to Entry 0
        let mut filter_a = CardSearchFilter::default();
        assert_eq!(filter_a.active_facet_count(), 0);
        filter_a.toggle_attribute(Attribute::DARK);
        filter_a.toggle_race(Race::DRAGON);
        filter_a.level_rank_link = Some(7);
        assert_eq!(filter_a.active_facet_count(), 3);
        section_filters.insert(0, filter_a);
        section_searches.insert(0, "red-eyes".to_string());

        let resolved_filter_a = section_filters.get(&0).cloned().unwrap_or_default();
        let resolved_search_a = section_searches.get(&0).cloned().unwrap_or_default();
        let resolved_filter_b = section_filters.get(&1).cloned().unwrap_or_default();
        let resolved_search_b = section_searches.get(&1).cloned().unwrap_or_default();

        let filtered_a = filter_similar_cards_with_facets(
            &entry_a_cards,
            &resolved_search_a,
            &resolved_filter_a,
            Some(&index),
        );
        let filtered_b = filter_similar_cards_with_facets(
            &entry_b_cards,
            &resolved_search_b,
            &resolved_filter_b,
            Some(&index),
        );

        // Entry 0 is narrowed to Red-Eyes Black Dragon, while Entry 1 remains completely untouched
        assert_eq!(filtered_a.len(), 1);
        assert_eq!(filtered_a[0].name, "Red-Eyes Black Dragon");
        assert_eq!(resolved_filter_b.active_facet_count(), 0);
        assert_eq!(filtered_b.len(), entry_b_cards.len());
    }
}
