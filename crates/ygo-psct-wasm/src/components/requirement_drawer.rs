use crate::app::{Route, WorkspaceTab};
use crate::components::card_hover_preview::{clear_hover_card_signal, HoveredCardState};
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::filter_panel::{CardFilterPanelView, PoolCapabilities};
use crate::components::ActiveRequirementQuery;
use crate::requirements::{matches_non_archetype_constraints, sort_card_summaries_default};
use crate::{CardSummary, ResolvedRequirementSet};
use dioxus::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::fuzzy::{score_name, PreparedQuery};
use ygo_psct_core::query::{
    cmp_card_names_ascii_insensitive, compare_sortable_cards, CardQuery, CardSearchFilter,
    CardSortField, CorpusCategoryFilter, SortableCard,
};
use ygo_psct_core::rate_limiter::{
    compute_section_page_size, paginate_items, MAX_DRAWER_TOTAL_CARDS,
};
use ygo_psct_core::types::{CardData, CardType};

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
                .any(|arch| ygo_psct_core::query::contains_ignore_ascii_case(&c.name, arch));
        }
        true
    };
    let (sort_field, sort_dir) = filter.effective_sort();
    if raw_query.trim().is_empty() {
        if filter.has_explicit_sort() || index.is_some() {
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
    let mut scored: Vec<(i32, SortableCard<'a>, &'a CardSummary)> = cards
        .iter()
        .filter(|c| matches_card_summary(c))
        .filter_map(|c| {
            let score = if let Some(idx) = index {
                idx.score_card_fuzzy(c.id, &c.name, &prepared)
            } else {
                score_name(&c.name, &prepared)
            };
            score.map(|s| (s, c.to_sortable(index), c))
        })
        .collect();
    if filter.has_explicit_sort() {
        scored.sort_unstable_by(|a, b| {
            compare_sortable_cards(&a.1, &b.1, sort_field, sort_dir).then_with(|| b.0.cmp(&a.0))
        });
    } else {
        scored.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.popularity_score.cmp(&a.1.popularity_score))
                .then_with(|| b.1.centrality_score.cmp(&a.1.centrality_score))
                .then_with(|| cmp_card_names_ascii_insensitive(a.1.name, a.1.id, b.1.name, b.1.id))
        });
    }
    scored.into_iter().map(|(_, _, c)| c).collect()
}

/// Pre-filters `CardSummary` items by bitwise `CardSearchFilter` facets before running fuzzy name scoring.
pub fn filter_similar_cards_with_facets(
    cards: &[CardSummary],
    raw_query: &str,
    filter: &CardSearchFilter,
    index: Option<&CardIndex>,
) -> Vec<CardSummary> {
    if raw_query.trim().is_empty()
        && filter.is_empty()
        && !filter.has_explicit_sort()
        && index.is_none()
    {
        return cards.to_vec();
    }
    filter_similar_cards_refs(cards, raw_query, filter, index)
        .into_iter()
        .cloned()
        .collect()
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

            sort_card_summaries_default(&mut matches, Some(idx_rc));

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
    is_visible: bool,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_pages = use_signal(HashMap::<usize, usize>::new);
    let mut section_searches = use_signal(HashMap::<usize, String>::new);
    let mut section_filters = use_signal(HashMap::<usize, CardSearchFilter>::new);
    let mut section_filter_open = use_signal(HashMap::<usize, bool>::new);
    let mut section_reset_epochs = use_signal(HashMap::<usize, usize>::new);
    let mut last_card_id = use_signal(|| current_card_id);
    let mut last_active_label = use_signal(|| None::<String>);

    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let active_req = active_query();
    let active_label = active_req.as_ref().map(|r| r.label.clone());

    if last_card_id() != current_card_id || last_active_label() != active_label {
        last_card_id.set(current_card_id);
        last_active_label.set(active_label);
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
        section_pages.set(HashMap::new());
        section_searches.set(HashMap::new());
        section_filters.set(HashMap::new());
        section_filter_open.set(HashMap::new());
        section_reset_epochs.set(HashMap::new());
    }

    let idx_rc = card_index();
    let expanded_requirements = if active_req.is_some() {
        expand_requirements_for_drawer(
            current_card_id,
            &card_requirements,
            active_req.as_ref(),
            &idx_rc,
        )
    } else {
        card_requirements
    };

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
                            let entry_facet_count = entry_filter.total_active_filter_count();
                            let has_entry_facets = entry_facet_count > 0;
                            let has_entry_sort = entry_filter.has_explicit_sort();
                            let (sec_sort_field, sec_sort_dir) = entry_filter.effective_sort();
                            let is_filter_open = section_filter_open()
                                .get(&set_idx)
                                .copied()
                                .unwrap_or(false);

                            let requested_page = section_pages().get(&set_idx).copied().unwrap_or(0);
                            let (
                                match_count,
                                current_page,
                                total_pages,
                                has_prev,
                                has_next,
                                range_start,
                                range_end,
                                visible_cards,
                            ) = if search_val.trim().is_empty()
                                && !has_entry_facets
                                && !has_entry_sort
                            {
                                let page_slice =
                                    paginate_items(&set.cards, requested_page, section_page_size);
                                (
                                    set.cards.len(),
                                    page_slice.page,
                                    page_slice.total_pages,
                                    page_slice.has_prev,
                                    page_slice.has_next,
                                    page_slice.display_start,
                                    page_slice.display_end,
                                    page_slice.items.to_vec(),
                                )
                            } else {
                                let filtered_refs = filter_similar_cards_refs(
                                    &set.cards,
                                    &search_val,
                                    &entry_filter,
                                    Some(&idx_rc),
                                );
                                let count = filtered_refs.len();
                                let page_slice = paginate_items(
                                    &filtered_refs,
                                    requested_page,
                                    section_page_size,
                                );
                                (
                                    count,
                                    page_slice.page,
                                    page_slice.total_pages,
                                    page_slice.has_prev,
                                    page_slice.has_next,
                                    page_slice.display_start,
                                    page_slice.display_end,
                                    page_slice.items.into_iter().cloned().collect(),
                                )
                            };
                            let count_word = if match_count == 1 { "card" } else { "cards" };
                            let total_count_word = if total_unfiltered == 1 { "card" } else { "cards" };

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

                                    // Per-section search, sort, filter toggle & pagination toolbar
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
                                            div { class: "mdm-sort-controls-wrap",
                                                select {
                                                    class: "mdm-facet-select mdm-sort-select",
                                                    "data-similar-sort": "{set_idx}",
                                                    "data-sort-select": "section-{set_idx}",
                                                    "aria-label": "Sort {friendly_title} cards by",
                                                    value: "{sec_sort_field.code()}",
                                                    onchange: move |evt| {
                                                        if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                                            let mut next_f = section_filters().get(&set_idx).cloned().unwrap_or_default();
                                                            next_f.set_sort_field(next_field);
                                                            section_filters.write().insert(set_idx, next_f);
                                                            section_pages.write().insert(set_idx, 0);
                                                        }
                                                    },
                                                    for &field_opt in CardSortField::ALL {
                                                        option {
                                                            value: "{field_opt.code()}",
                                                            selected: sec_sort_field == field_opt,
                                                            "Sort: {field_opt.label()}"
                                                        }
                                                    }
                                                }
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn mdm-sort-dir-btn",
                                                    "data-similar-sort-dir": "{set_idx}",
                                                    "data-sort-dir-toggle": "section-{set_idx}",
                                                    "data-sort-dir": "{sec_sort_dir.code()}",
                                                    title: "Toggle ascending / descending sort order",
                                                    onclick: move |_| {
                                                        let mut next_f = section_filters().get(&set_idx).cloned().unwrap_or_default();
                                                        next_f.toggle_sort_direction();
                                                        section_filters.write().insert(set_idx, next_f);
                                                        section_pages.write().insert(set_idx, 0);
                                                    },
                                                    "{sec_sort_dir.button_label()}"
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
                                            if has_entry_facets || has_entry_sort {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip mdm-reset-chip",
                                                    "data-section-filter-reset": "{set_idx}",
                                                    onclick: move |_| {
                                                        section_filters.write().remove(&set_idx);
                                                        let next_ep = section_reset_epochs().get(&set_idx).copied().unwrap_or(0) + 1;
                                                        section_reset_epochs.write().insert(set_idx, next_ep);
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

                                    // Unified Single-Click Multi-Faceted Filter Panel
                                    if is_filter_open {
                                        {
                                            let pool_caps = PoolCapabilities::from_summaries(&set.cards);
                                            let sec_reset_ep = section_reset_epochs().get(&set_idx).copied().unwrap_or(0);
                                            let section_pool_cards: Rc<[CardSummary]> = Rc::from(set.cards.as_slice());
                                            rsx! {
                                                CardFilterPanelView {
                                                    filter: entry_filter.clone(),
                                                    section_idx: Some(set_idx),
                                                    capabilities: pool_caps,
                                                    card_index: Some(card_index),
                                                    pool_cards: Some(section_pool_cards),
                                                    reset_epoch: sec_reset_ep,
                                                    on_change: move |next_filter: CardSearchFilter| {
                                                        if next_filter.is_empty() && !next_filter.has_explicit_sort() {
                                                            section_filters.write().remove(&set_idx);
                                                        } else {
                                                            section_filters.write().insert(set_idx, next_filter);
                                                        }
                                                        section_pages.write().insert(set_idx, 0);
                                                    },
                                                }
                                            }
                                        }
                                    }

                                    if let Some(tip) = tip_opt {
                                        div { class: "ruling-tip-banner",
                                            "{tip}"
                                        }
                                    }

                                    div {
                                        class: "requirement-pills",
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
                                                                tab: WorkspaceTab::Matches,
                                                                q: q_for_pill,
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

/// Precomputed archetype membership section with cached `Rc<[CardSummary]>` and `PoolCapabilities`
/// so rendering, filtering, and paginating archetype members require zero full-slice clones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedArchetypeSection {
    pub name: String,
    pub primary_setcode: u16,
    pub setcodes: Vec<u16>,
    pub is_direct_member: bool,
    pub cards: Rc<[CardSummary]>,
    pub capabilities: PoolCapabilities,
}

/// Resolves all archetypes that `card` belongs to and precomputes their `CardSummary` pools and
/// `PoolCapabilities` for the `WorkspaceTab::Archetype` view.
pub fn build_resolved_archetype_sections(
    card: &CardData,
    idx: &CardIndex,
) -> Vec<ResolvedArchetypeSection> {
    let resolved_archs = idx.archetypes_for_card(card);
    let mut sections = Vec::with_capacity(resolved_archs.len());
    for arch in resolved_archs {
        let mut member_cards: Vec<CardSummary> = idx
            .cards_for_resolved_archetype(arch)
            .into_iter()
            .map(CardSummary::from)
            .collect();
        if member_cards.is_empty() {
            continue;
        }
        sort_card_summaries_default(&mut member_cards, Some(idx));
        let capabilities = PoolCapabilities::from_summaries(&member_cards);
        let is_direct_member = arch.setcodes.iter().any(|&sc| {
            sc != 0 && ygo_psct_core::archetype::packed_setcode_matches(card.setcode, sc)
        }) || arch.anchor_card_ids.binary_search(&card.id).is_ok()
            || arch.extra_mechanical_ids.binary_search(&card.id).is_ok()
            || ygo_psct_core::archetype::contains_word_bounded_ignore_ascii_case(
                &card.name, &arch.name,
            );
        sections.push(ResolvedArchetypeSection {
            name: arch.name.clone(),
            primary_setcode: arch.primary_setcode,
            setcodes: arch.setcodes.clone(),
            is_direct_member,
            cards: Rc::from(member_cards),
            capabilities,
        });
    }
    sections
}

#[component]
pub fn ArchetypeMembershipView(
    current_card_id: u32,
    current_card_name: String,
    card_index: Signal<Rc<CardIndex>>,
    archetype_sections: Vec<ResolvedArchetypeSection>,
    search_query: String,
    is_visible: bool,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_pages = use_signal(HashMap::<usize, usize>::new);
    let mut section_searches = use_signal(HashMap::<usize, String>::new);
    let mut section_filters = use_signal(HashMap::<usize, CardSearchFilter>::new);
    let mut section_filter_open = use_signal(HashMap::<usize, bool>::new);
    let mut section_reset_epochs = use_signal(HashMap::<usize, usize>::new);
    let mut focused_archetype = use_signal(|| None::<usize>);
    let mut last_card_id = use_signal(|| current_card_id);
    let mut last_card_name = use_signal(|| current_card_name.clone());

    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();

    if last_card_id() != current_card_id || last_card_name() != current_card_name {
        last_card_id.set(current_card_id);
        last_card_name.set(current_card_name.clone());
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
        focused_archetype.set(None);
        section_pages.set(HashMap::new());
        section_searches.set(HashMap::new());
        section_filters.set(HashMap::new());
        section_filter_open.set(HashMap::new());
        section_reset_epochs.set(HashMap::new());
    }

    let idx_rc = card_index();
    let total_archetypes = archetype_sections.len();
    let active_focus = focused_archetype().filter(|&idx| idx < total_archetypes);
    let visible_group_count = if active_focus.is_some() {
        1
    } else {
        total_archetypes.max(1)
    };
    let section_page_size = compute_section_page_size(visible_group_count, MAX_DRAWER_TOTAL_CARDS);

    let subtitle_text = if total_archetypes == 0 {
        "Generic card — does not belong to a specific archetype or series.".to_string()
    } else if total_archetypes == 1 {
        let first = &archetype_sections[0];
        let c_word = if first.cards.len() == 1 {
            "card"
        } else {
            "cards"
        };
        format!(
            "Belongs to the \"{}\" archetype ({} {}, {} per page).",
            first.name,
            first.cards.len(),
            c_word,
            section_page_size
        )
    } else if let Some(f_idx) = active_focus {
        let focused = &archetype_sections[f_idx];
        format!(
            "Viewing \"{}\" ({} of {} archetypes, {} per page).",
            focused.name,
            f_idx + 1,
            total_archetypes,
            section_page_size
        )
    } else {
        format!("Belongs to {total_archetypes} archetypes ({section_page_size} per page).")
    };

    rsx! {
        div {
            id: "archetype-membership-drawer",
            class: "requirement-drawer archetype-membership-drawer",
            div { class: "drawer-header",
                div { class: "drawer-title-row",
                    div {
                        h3 { "Archetype Membership" }
                        span {
                            class: "drawer-subtitle",
                            id: "archetype-drawer-subtitle",
                            "{subtitle_text}"
                        }
                    }
                    if active_focus.is_some() && total_archetypes > 1 {
                        button {
                            r#type: "button",
                            class: "filter-chip",
                            id: "show-all-archetypes-btn",
                            onclick: move |_| {
                                focused_archetype.set(None);
                            },
                            "Show all {total_archetypes} archetypes"
                        }
                    }
                }

                if !archetype_sections.is_empty() {
                    div {
                        class: "archetype-summary-chips",
                        id: "archetype-summary-chips",
                        role: "toolbar",
                        "aria-label": "Matched Archetypes",
                        if total_archetypes > 1 {
                            button {
                                r#type: "button",
                                class: if active_focus.is_none() {
                                    "filter-chip archetype-summary-chip active"
                                } else {
                                    "filter-chip archetype-summary-chip"
                                },
                                "data-archetype-chip": "all",
                                onclick: move |_| {
                                    focused_archetype.set(None);
                                },
                                span { class: "archetype-chip-name", "All Archetypes" }
                                span { class: "archetype-chip-count", "{total_archetypes}" }
                            }
                        }
                        for (chip_idx , arch_sec) in archetype_sections.iter().enumerate() {
                            {
                                let is_chip_active = if total_archetypes == 1 {
                                    true
                                } else {
                                    active_focus == Some(chip_idx)
                                };
                                let chip_cls = if is_chip_active {
                                    "filter-chip archetype-summary-chip active"
                                } else {
                                    "filter-chip archetype-summary-chip"
                                };
                                let arch_name = arch_sec.name.clone();
                                let setcode_attr = if arch_sec.primary_setcode != 0 {
                                    format!("0x{:04x}", arch_sec.primary_setcode)
                                } else {
                                    String::new()
                                };
                                let card_cnt = arch_sec.cards.len();
                                rsx! {
                                    button {
                                        key: "arch-chip-{chip_idx}-{arch_name}",
                                        r#type: "button",
                                        class: "{chip_cls}",
                                        "data-archetype-chip": "{chip_idx}",
                                        "data-archetype-name": "{arch_name}",
                                        "data-setcode": "{setcode_attr}",
                                        onclick: move |_| {
                                            if total_archetypes > 1 {
                                                if focused_archetype() == Some(chip_idx) {
                                                    focused_archetype.set(None);
                                                } else {
                                                    focused_archetype.set(Some(chip_idx));
                                                }
                                            }
                                        },
                                        span { class: "archetype-chip-name", "{arch_name}" }
                                        span { class: "archetype-chip-count", "{card_cnt}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div {
                id: "archetype-sections-container",
                class: "requirement-sets-container archetype-sections-container",
                if archetype_sections.is_empty() {
                    div {
                        id: "archetype-empty-state",
                        class: "requirement-set-box archetype-empty-state",
                        div { class: "requirement-rule-note",
                            "This card is generic and does not belong to a specific archetype or series."
                        }
                    }
                } else {
                    for (sec_idx , arch_sec) in archetype_sections
                        .into_iter()
                        .enumerate()
                        .filter(|(idx, _)| active_focus.is_none_or(|f| f == *idx))
                    {
                        {
                            let arch_title = format!("\"{}\" Archetype", arch_sec.name);
                            let arch_raw_name = arch_sec.name.clone();
                            let setcode_attr = if arch_sec.primary_setcode != 0 {
                                format!("0x{:04x}", arch_sec.primary_setcode)
                            } else {
                                String::new()
                            };
                            let kind_badge = if arch_sec.primary_setcode != 0 {
                                "Official Archetype"
                            } else {
                                "Card Series"
                            };
                            let role_badge = if arch_sec.is_direct_member {
                                "Direct Member"
                            } else {
                                "Support Card"
                            };
                            let total_unfiltered = arch_sec.cards.len();
                            let search_val = section_searches()
                                .get(&sec_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_filter = section_filters()
                                .get(&sec_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_facet_count = entry_filter.total_active_filter_count();
                            let has_entry_facets = entry_facet_count > 0;
                            let has_entry_sort = entry_filter.has_explicit_sort();
                            let (sec_sort_field, sec_sort_dir) = entry_filter.effective_sort();
                            let is_filter_open = section_filter_open()
                                .get(&sec_idx)
                                .copied()
                                .unwrap_or(false);

                            let requested_page = section_pages().get(&sec_idx).copied().unwrap_or(0);
                            let (
                                match_count,
                                current_page,
                                total_pages,
                                has_prev,
                                has_next,
                                range_start,
                                range_end,
                                visible_cards,
                            ) = if search_val.trim().is_empty()
                                && !has_entry_facets
                                && !has_entry_sort
                            {
                                let page_slice = paginate_items(
                                    &arch_sec.cards,
                                    requested_page,
                                    section_page_size,
                                );
                                (
                                    arch_sec.cards.len(),
                                    page_slice.page,
                                    page_slice.total_pages,
                                    page_slice.has_prev,
                                    page_slice.has_next,
                                    page_slice.display_start,
                                    page_slice.display_end,
                                    page_slice.items.to_vec(),
                                )
                            } else {
                                let filtered_refs = filter_similar_cards_refs(
                                    &arch_sec.cards,
                                    &search_val,
                                    &entry_filter,
                                    Some(&idx_rc),
                                );
                                let count = filtered_refs.len();
                                let page_slice = paginate_items(
                                    &filtered_refs,
                                    requested_page,
                                    section_page_size,
                                );
                                (
                                    count,
                                    page_slice.page,
                                    page_slice.total_pages,
                                    page_slice.has_prev,
                                    page_slice.has_next,
                                    page_slice.display_start,
                                    page_slice.display_end,
                                    page_slice.items.into_iter().cloned().collect(),
                                )
                            };
                            let count_word = if match_count == 1 { "card" } else { "cards" };
                            let total_count_word = if total_unfiltered == 1 { "card" } else { "cards" };

                            rsx! {
                                div {
                                    key: "arch-sec-{sec_idx}-{arch_raw_name}",
                                    id: "archetype-section-{sec_idx}",
                                    class: "requirement-set-box archetype-section-box",
                                    "data-archetype-section": "{sec_idx}",
                                    "data-archetype-name": "{arch_raw_name}",
                                    "data-setcode": "{setcode_attr}",
                                    div { class: "requirement-set-header",
                                        div { class: "requirement-set-title",
                                            "{arch_title} "
                                            span { class: "req-match-count",
                                                if search_val.trim().is_empty() && !has_entry_facets {
                                                    "({match_count} {count_word})"
                                                } else {
                                                    "({match_count} of {total_unfiltered} {total_count_word})"
                                                }
                                            }
                                        }
                                        div { class: "archetype-section-badges",
                                            span { class: "archetype-role-badge", "{role_badge}" }
                                            span { class: "archetype-code-badge", "{kind_badge}" }
                                        }
                                    }

                                    // Per-section search, sort, filter toggle & pagination toolbar
                                    div {
                                        class: "similar-cards-toolbar",
                                        "data-archetype-toolbar": "{sec_idx}",
                                        div { class: "similar-search-wrap",
                                            input {
                                                r#type: "search",
                                                class: "similar-search-input",
                                                "data-archetype-search": "{sec_idx}",
                                                placeholder: "Filter {arch_raw_name} cards by name...",
                                                value: "{search_val}",
                                                oninput: move |evt| {
                                                    let val = evt.value();
                                                    section_searches.write().insert(sec_idx, val);
                                                    section_pages.write().insert(sec_idx, 0);
                                                },
                                            }
                                            if !search_val.is_empty() {
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn similar-search-clear",
                                                    onclick: move |_| {
                                                        section_searches.write().remove(&sec_idx);
                                                        section_pages.write().insert(sec_idx, 0);
                                                    },
                                                    "Clear"
                                                }
                                            }
                                            div { class: "mdm-sort-controls-wrap",
                                                select {
                                                    class: "mdm-facet-select mdm-sort-select",
                                                    "data-archetype-sort": "{sec_idx}",
                                                    "data-sort-select": "archetype-{sec_idx}",
                                                    "aria-label": "Sort {arch_raw_name} cards by",
                                                    value: "{sec_sort_field.code()}",
                                                    onchange: move |evt| {
                                                        if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                                            let mut next_f = section_filters().get(&sec_idx).cloned().unwrap_or_default();
                                                            next_f.set_sort_field(next_field);
                                                            section_filters.write().insert(sec_idx, next_f);
                                                            section_pages.write().insert(sec_idx, 0);
                                                        }
                                                    },
                                                    for &field_opt in CardSortField::ALL {
                                                        option {
                                                            value: "{field_opt.code()}",
                                                            selected: sec_sort_field == field_opt,
                                                            "Sort: {field_opt.label()}"
                                                        }
                                                    }
                                                }
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn mdm-sort-dir-btn",
                                                    "data-archetype-sort-dir": "{sec_idx}",
                                                    "data-sort-dir-toggle": "archetype-{sec_idx}",
                                                    "data-sort-dir": "{sec_sort_dir.code()}",
                                                    title: "Toggle ascending / descending sort order",
                                                    onclick: move |_| {
                                                        let mut next_f = section_filters().get(&sec_idx).cloned().unwrap_or_default();
                                                        next_f.toggle_sort_direction();
                                                        section_filters.write().insert(sec_idx, next_f);
                                                        section_pages.write().insert(sec_idx, 0);
                                                    },
                                                    "{sec_sort_dir.button_label()}"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: if is_filter_open || has_entry_facets {
                                                    "filter-chip mdm-filter-toggle-btn active"
                                                } else {
                                                    "filter-chip mdm-filter-toggle-btn"
                                                },
                                                "data-archetype-filter-toggle": "{sec_idx}",
                                                "aria-expanded": "{is_filter_open}",
                                                onclick: move |_| {
                                                    section_filter_open.write().insert(sec_idx, !is_filter_open);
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
                                            if has_entry_facets || has_entry_sort {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip mdm-reset-chip",
                                                    "data-archetype-filter-reset": "{sec_idx}",
                                                    onclick: move |_| {
                                                        section_filters.write().remove(&sec_idx);
                                                        let next_ep = section_reset_epochs().get(&sec_idx).copied().unwrap_or(0) + 1;
                                                        section_reset_epochs.write().insert(sec_idx, next_ep);
                                                        section_pages.write().insert(sec_idx, 0);
                                                    },
                                                "✕ Reset"
                                                }
                                            }
                                        }
                                        div {
                                            class: "similar-pagination-controls",
                                            "data-archetype-pagination": "{sec_idx}",
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-prev",
                                                "data-page-action": "prev",
                                                disabled: !has_prev,
                                                onclick: move |_| {
                                                    if current_page > 0 {
                                                        section_pages.write().insert(sec_idx, current_page - 1);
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
                                                        section_pages.write().insert(sec_idx, current_page + 1);
                                                    }
                                                },
                                                "Next ›"
                                            }
                                        }
                                    }

                                    // Unified Single-Click Multi-Faceted Filter Panel
                                    if is_filter_open {
                                        {
                                            let sec_reset_ep = section_reset_epochs().get(&sec_idx).copied().unwrap_or(0);
                                            rsx! {
                                                CardFilterPanelView {
                                                    filter: entry_filter.clone(),
                                                    section_idx: Some(sec_idx),
                                                    scope_prefix: Some("archetype"),
                                                    capabilities: arch_sec.capabilities,
                                                    card_index: Some(card_index),
                                                    pool_cards: Some(arch_sec.cards.clone()),
                                                    reset_epoch: sec_reset_ep,
                                                    on_change: move |next_filter: CardSearchFilter| {
                                                        if next_filter.is_empty() && !next_filter.has_explicit_sort() {
                                                            section_filters.write().remove(&sec_idx);
                                                        } else {
                                                            section_filters.write().insert(sec_idx, next_filter);
                                                        }
                                                        section_pages.write().insert(sec_idx, 0);
                                                    },
                                                }
                                            }
                                        }
                                    }

                                    div {
                                        class: "requirement-pills",
                                        if visible_cards.is_empty() {
                                            span { class: "req-empty-note", "No matching cards found for this filter." }
                                        } else {
                                            for c in visible_cards {
                                                {
                                                    let cid = c.id;
                                                    let q_for_pill = search_query.clone();
                                                    rsx! {
                                                        CardTileView {
                                                            key: "arch-pill-{sec_idx}-{cid}",
                                                            card: c,
                                                            variant: CardTileVariant::Drawer,
                                                            load_artwork: is_visible,
                                                            to: Route::CardTab {
                                                                card_id: cid,
                                                                tab: WorkspaceTab::Archetype,
                                                                q: q_for_pill,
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
    use ygo_psct_core::types::{Attribute, Race};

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

    #[test]
    fn unified_filter_categories_frames_abilities_subtypes_scale_and_atk_def_work() {
        let index = CardIndex::builtin_demo_index();
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // 1. Primary Trap Category filter works in both Explorer (CardIndex) and Related Cards (CardSummary)
        let mut trap_filter = CardSearchFilter::default();
        trap_filter.sanitize_for_category(CorpusCategoryFilter::Trap);
        assert_eq!(trap_filter.total_active_filter_count(), 1);
        let (exp_trap_cnt, exp_traps) = index.filter_cards("", &trap_filter, 100);
        let drawer_traps =
            filter_similar_cards_with_facets(&all_summaries, "", &trap_filter, Some(&index));
        assert!(exp_trap_cnt > 0);
        assert_eq!(exp_trap_cnt, drawer_traps.len());
        assert!(exp_traps.iter().all(|c| c.card_type.is_trap()));
        assert!(drawer_traps
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_trap()));

        // 2. Monster Frame options and Monster Ability options are disjoint
        for &(frame_flag, _) in CardSearchFilter::MONSTER_FRAME_OPTIONS {
            assert!(
                !CardSearchFilter::MONSTER_ABILITY_OPTIONS
                    .iter()
                    .any(|&(ab_flag, _)| ab_flag == frame_flag),
                "Monster Frame {:?} must not overlap with Monster Ability options",
                frame_flag
            );
        }
        assert!(CardSearchFilter::MONSTER_ABILITY_OPTIONS
            .iter()
            .any(|&(f, _)| f == CardType::TUNER));
        assert!(CardSearchFilter::MONSTER_ABILITY_OPTIONS
            .iter()
            .any(|&(f, _)| f == CardType::SPSUMMON));

        // 3. Pendulum Scale filter (Astrograph Sorcerer has Scale 1, Odd-Eyes Pendulum Dragon has Scale 4)
        let scale_4_filter = CardSearchFilter {
            scale: Some(4),
            ..Default::default()
        };
        let (scale_cnt, scale_cards) = index.filter_cards("", &scale_4_filter, 100);
        let drawer_scale =
            filter_similar_cards_with_facets(&all_summaries, "", &scale_4_filter, Some(&index));
        assert!(scale_cnt > 0);
        assert_eq!(scale_cnt, drawer_scale.len());
        assert!(scale_cards
            .iter()
            .any(|c| c.name == "Odd-Eyes Pendulum Dragon"));

        // 4. ATK / DEF range filter (Dark Magician has 2500 ATK / 2100 DEF)
        let atk_def_filter = CardSearchFilter {
            min_atk: Some(2500),
            max_atk: Some(2500),
            min_def: Some(2100),
            max_def: Some(2100),
            ..Default::default()
        };
        let (stat_cnt, stat_cards) = index.filter_cards("", &atk_def_filter, 100);
        let drawer_stat =
            filter_similar_cards_with_facets(&all_summaries, "", &atk_def_filter, Some(&index));
        assert!(stat_cnt > 0);
        assert_eq!(stat_cnt, drawer_stat.len());
        assert!(stat_cards.iter().any(|c| c.name == "Dark Magician"));

        // 5. Multi-archetype OR union and combobox option ranking work in both Explorer and Drawer
        let mut multi_arch_filter = CardSearchFilter::default();
        multi_arch_filter.add_archetype("Dark Magician");
        let (dm_cnt, _) = index.filter_cards("", &multi_arch_filter, 100);
        let drawer_dm =
            filter_similar_cards_with_facets(&all_summaries, "", &multi_arch_filter, Some(&index));
        assert!(dm_cnt > 0);
        assert_eq!(dm_cnt, drawer_dm.len());

        multi_arch_filter.add_archetype("Blue-Eyes");
        let (dm_be_cnt, dm_be_cards) = index.filter_cards("", &multi_arch_filter, 100);
        let drawer_dm_be =
            filter_similar_cards_with_facets(&all_summaries, "", &multi_arch_filter, Some(&index));
        assert!(dm_be_cnt > dm_cnt);
        assert_eq!(dm_be_cnt, drawer_dm_be.len());
        assert!(dm_be_cards.iter().any(|c| c.name == "Dark Magician"));
        assert!(dm_be_cards
            .iter()
            .any(|c| c.name == "Blue-Eyes White Dragon"));

        // Combobox option matching excludes already-selected archetypes and ranks matches cleanly
        let (_, opts_after_select) = crate::components::filter_panel::match_archetype_options(
            index.archetype_registry(),
            "Dark Magician",
            &multi_arch_filter,
            20,
        );
        assert!(
            !opts_after_select
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("Dark Magician")),
            "Already-selected archetype 'Dark Magician' should be excluded from dropdown options"
        );
    }

    #[test]
    fn build_resolved_archetype_sections_and_pagination_budget_work_for_single_multi_and_generic_cards(
    ) {
        let index = CardIndex::builtin_demo_index();

        // Single-archetype card: Dark Magician
        let dm = index.get_card(46986414).expect("Dark Magician");
        let dm_sections = build_resolved_archetype_sections(dm, &index);
        assert_eq!(dm_sections.len(), 1);
        assert_eq!(dm_sections[0].name, "Dark Magician");
        assert!(dm_sections[0].is_direct_member);
        assert!(!dm_sections[0].cards.is_empty());

        // Multi-archetype card: Toon Dark Magician Girl
        let tdmg = index.get_card(90960358).expect("Toon Dark Magician Girl");
        let tdmg_sections = build_resolved_archetype_sections(tdmg, &index);
        assert!(tdmg_sections.len() >= 4);
        assert_eq!(tdmg_sections[0].name, "Dark Magician Girl");
        let page_size = compute_section_page_size(tdmg_sections.len(), MAX_DRAWER_TOTAL_CARDS);
        assert!(tdmg_sections.len() * page_size <= MAX_DRAWER_TOTAL_CARDS);

        // Generic card: Twin Twisters
        let twin = index.get_card(43898403).expect("Twin Twisters");
        let twin_sections = build_resolved_archetype_sections(twin, &index);
        assert!(twin_sections.is_empty());
    }

    #[test]
    fn requirement_drawer_supports_all_eight_sort_fields_and_popularity_tie_breaking() {
        use ygo_psct_core::query::SortDirection;
        let mut index = CardIndex::builtin_demo_index();
        index.set_popularity_ranks(&[(29301450, 1), (14558127, 2), (92714517, 3)]);
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // 1. Default empty query with Some(&index) sorts by Popularity Desc (S:P Little Knight #1, Ash Blossom #2, Big Welcome #3)
        let default_sorted = filter_similar_cards_refs(
            &all_summaries,
            "",
            &CardSearchFilter::default(),
            Some(&index),
        );
        assert_eq!(default_sorted[0].id, 29301450);
        assert_eq!(default_sorted[1].id, 14558127);
        assert_eq!(default_sorted[2].id, 92714517);

        // 2. Verify all 8 sort fields in both Desc and Asc on CardSummary slices
        for &field in CardSortField::ALL {
            let mut f = CardSearchFilter::default();
            f.set_sort_field(field);
            assert_eq!(f.effective_sort(), (field, field.default_direction()));
            let default_dir_res =
                filter_similar_cards_with_facets(&all_summaries, "", &f, Some(&index));
            assert_eq!(default_dir_res.len(), all_summaries.len());

            f.toggle_sort_direction();
            assert_eq!(
                f.effective_sort(),
                (field, field.default_direction().toggle())
            );
            let toggled_dir_res =
                filter_similar_cards_with_facets(&all_summaries, "", &f, Some(&index));
            assert_eq!(toggled_dir_res.len(), all_summaries.len());
            assert_ne!(
                default_dir_res[0].id, toggled_dir_res[0].id,
                "Toggling sort direction for {field:?} must change top card"
            );

            // Verify Spells/Traps never appear at the top of ATK, DEF, LevelRankLink, or Scale sorts in either direction
            if matches!(
                field,
                CardSortField::Atk
                    | CardSortField::Def
                    | CardSortField::LevelRankLink
                    | CardSortField::Scale
            ) {
                for res in [&default_dir_res, &toggled_dir_res] {
                    let top_ct = CardType::from_bits_truncate(res[0].card_type_bits);
                    assert!(
                        top_ct.is_monster(),
                        "Top card for {field:?} must be a monster, got {}",
                        res[0].name
                    );
                    if field == CardSortField::Def {
                        assert!(
                            !top_ct.contains(CardType::LINK),
                            "Top card for DEF sort must not be a Link monster"
                        );
                    }
                    if field == CardSortField::Scale {
                        assert!(
                            top_ct.is_pendulum(),
                            "Top card for Scale sort must be a Pendulum monster"
                        );
                    }
                }
            }
        }

        // 3. Explicit Release Date sort (Newest vs Oldest)
        let mut rel_f = CardSearchFilter::default();
        rel_f.set_sort_field(CardSortField::ReleaseDate);
        let newest = filter_similar_cards_with_facets(&all_summaries, "", &rel_f, Some(&index));
        rel_f.sort_dir = Some(SortDirection::Asc);
        let oldest = filter_similar_cards_with_facets(&all_summaries, "", &rel_f, Some(&index));
        assert!(newest[0].release_date > oldest[0].release_date);
        assert_eq!(oldest[0].name, "Dark Magician");
    }

    #[test]
    fn full_corpus_related_cards_and_archetype_submenus_populate_and_sort_across_all_fields() {
        use crate::build_resolved_requirements;
        use std::path::PathBuf;
        use ygo_psct_core::compile_card;
        use ygo_psct_core::query::SortDirection;

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let root = manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let index_path = root.join("web/public/data/cards-index.bin");
        let bytes = std::fs::read(&index_path).expect("read web/public/data/cards-index.bin");
        let mut index =
            CardIndex::from_bincode_bytes(&bytes).expect("deserialize full cards-index.bin");
        assert!(
            index.cards().len() >= 14000,
            "Expected >= 14000 cards in cards-index.bin, got {}",
            index.cards().len()
        );

        let pop_path = root.join("web/public/data/popularity.bin");
        if pop_path.exists() {
            let pop_bytes = std::fs::read(&pop_path).expect("read popularity.bin");
            let ranked = index
                .apply_popularity_sidecar_bytes(&pop_bytes)
                .expect("apply popularity.bin");
            assert!(ranked > 2000);
        }

        // Verify Related Cards (RequirementDrawerView) and Archetype Membership (ArchetypeMembershipView)
        // for representative staple/archetype cards across the full 14,139-card corpus
        type CorpusDrawerCase<'a> = (u32, usize, &'a [(&'a str, usize)]);
        let cases: &[CorpusDrawerCase<'_>] = &[
            // Big Welcome Labrynth: 3 requirement groups, "Welcome Labrynth" (>=4) & "Labrynth" (>=14) archetypes
            (92714517, 3, &[("Welcome Labrynth", 4), ("Labrynth", 14)]),
            // Toon Dark Magician Girl: 2 requirement groups, 4 archetypes
            (
                90960358,
                2,
                &[
                    ("Dark Magician Girl", 20),
                    ("Dark Magician", 60),
                    ("Magician Girl", 25),
                    ("Toon", 35),
                ],
            ),
            // Dark Magician: "Dark Magician" archetype (>=60 cards)
            (46986414, 0, &[("Dark Magician", 60)]),
            // Blue-Eyes White Dragon: "Blue-Eyes" archetype (>=50 cards)
            (89631139, 0, &[("Blue-Eyes", 50)]),
            // Branded Fusion: >= 2 requirement groups, "Branded" (>=45) & "Fallen of Albaz" (>=45)
            (
                44362883,
                2,
                &[("Branded", 45), ("Fusion", 150), ("Fallen of Albaz", 45)],
            ),
            // Elemental HERO Stratos: >= 1 requirement group (150+ HERO monsters), "Elemental HERO" (>=140) & "HERO" (>=250)
            (40044918, 1, &[("Elemental HERO", 140), ("HERO", 250)]),
            // Cyber Dragon: "Cyber Dragon" (>=30) & "Cyber" (>=110) archetypes
            (70095154, 0, &[("Cyber Dragon", 30), ("Cyber", 110)]),
            // Soul Servant: >= 4 requirement groups, 3 archetypes
            (
                23020408,
                4,
                &[
                    ("Dark Magician", 60),
                    ("Dark Magician Girl", 20),
                    ("Palladium", 3),
                ],
            ),
            // Magician's Rod: >= 3 requirement groups, "Dark Magician" archetype (>=60)
            (7084129, 3, &[("Dark Magician", 60)]),
        ];

        for &(card_id, min_req_groups, expected_archs) in cases {
            let card = index.get_card(card_id).expect("card exists in full corpus");
            let doc = compile_card(card, Some(&index));
            let reqs = build_resolved_requirements(card, &doc, &index);
            let expanded = expand_requirements_for_drawer(card.id, &reqs, None, &index);
            assert!(
                expanded.len() >= min_req_groups,
                "Card {} ({}) expected >= {min_req_groups} requirement groups, got {}",
                card.id,
                card.name,
                expanded.len()
            );

            for group in &expanded {
                assert!(
                    !group.cards.is_empty(),
                    "Requirement group '{}' on {} must not be empty",
                    group.label,
                    card.name
                );
                if group.label != "Specifically Named Cards" {
                    let default_sorted_ids: Vec<u32> = filter_similar_cards_refs(
                        &group.cards,
                        "",
                        &CardSearchFilter::default(),
                        Some(&index),
                    )
                    .into_iter()
                    .map(|c| c.id)
                    .collect();
                    let raw_ids: Vec<u32> = group.cards.iter().map(|c| c.id).collect();
                    assert_eq!(
                        raw_ids, default_sorted_ids,
                        "Requirement group '{}' on {} must be pre-sorted by default Popularity Desc for O(1) pagination",
                        group.label, card.name
                    );
                }
                for &field in CardSortField::ALL {
                    for dir in [SortDirection::Desc, SortDirection::Asc] {
                        let filter = CardSearchFilter {
                            sort_by: Some(field),
                            sort_dir: Some(dir),
                            ..Default::default()
                        };
                        let sorted_refs =
                            filter_similar_cards_refs(&group.cards, "", &filter, Some(&index));
                        assert_eq!(
                            sorted_refs.len(),
                            group.cards.len(),
                            "Sorting group '{}' on {} by ({field:?}, {dir:?}) dropped cards",
                            group.label,
                            card.name
                        );
                    }
                }
            }

            let arch_sections = build_resolved_archetype_sections(card, &index);
            assert!(
                arch_sections.len() >= expected_archs.len(),
                "Card {} ({}) expected >= {} archetype sections, got {}",
                card.id,
                card.name,
                expected_archs.len(),
                arch_sections.len()
            );

            for &(exp_name, min_cards) in expected_archs {
                let sec = arch_sections
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(exp_name))
                    .unwrap_or_else(|| {
                        panic!(
                            "Card {} ({}) missing expected archetype section '{}'",
                            card.id, card.name, exp_name
                        )
                    });
                assert!(
                    sec.cards.len() >= min_cards,
                    "Archetype section '{}' on {} expected >= {min_cards} cards, got {}",
                    sec.name,
                    card.name,
                    sec.cards.len()
                );
                let default_arch_sorted_ids: Vec<u32> = filter_similar_cards_refs(
                    &sec.cards,
                    "",
                    &CardSearchFilter::default(),
                    Some(&index),
                )
                .into_iter()
                .map(|c| c.id)
                .collect();
                let raw_arch_ids: Vec<u32> = sec.cards.iter().map(|c| c.id).collect();
                assert_eq!(
                    raw_arch_ids, default_arch_sorted_ids,
                    "Archetype section '{}' on {} must be pre-sorted by default Popularity Desc for O(1) pagination",
                    sec.name, card.name
                );

                for &field in CardSortField::ALL {
                    for dir in [SortDirection::Desc, SortDirection::Asc] {
                        let filter = CardSearchFilter {
                            sort_by: Some(field),
                            sort_dir: Some(dir),
                            ..Default::default()
                        };
                        let sorted_refs =
                            filter_similar_cards_refs(&sec.cards, "", &filter, Some(&index));
                        assert_eq!(
                            sorted_refs.len(),
                            sec.cards.len(),
                            "Sorting archetype '{}' on {} by ({field:?}, {dir:?}) dropped cards",
                            sec.name,
                            card.name
                        );
                    }
                }
            }
        }
    }
}
