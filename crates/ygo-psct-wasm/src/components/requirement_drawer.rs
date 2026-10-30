use crate::app::{CorpusCategoryFilter, RequirementPresetKey, Route, WorkspaceTab};
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::ActiveRequirementQuery;
use crate::requirements::{matches_non_archetype_constraints, query_references_archetype};
use crate::{CardSummary, ResolvedRequirementSet};
use dioxus::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::fuzzy::{score_name, PreparedQuery};
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::rate_limiter::{
    compute_section_page_size, paginate_items, MAX_DRAWER_TOTAL_CARDS,
};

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
    if raw_query.trim().is_empty() {
        return cards.to_vec();
    }
    let prepared = PreparedQuery::new(raw_query);
    let mut scored: Vec<(i32, &CardSummary)> = cards
        .iter()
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
                !existing.cards.is_empty()
                    && (existing.query == req.query
                        || existing.label == req.label
                        || format_friendly_group_title(&existing.label) == req_friendly)
            })
            .or_else(|| {
                let target_arch = extract_primary_archetype_name(&req.query)?;
                card_requirements.iter().find(|existing| {
                    !existing.cards.is_empty()
                        && query_references_archetype(&existing.query, target_arch)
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

            ResolvedRequirementSet {
                label: req.label.clone(),
                rule_note: req.rule_note.clone(),
                query: req.query.clone(),
                cards: matches,
            }
        };

        let first_friendly = format_friendly_group_title(&first_group.label);
        let mut combined = vec![first_group.clone()];
        for existing in card_requirements {
            if existing.label != req.label
                && existing.query != req.query
                && format_friendly_group_title(&existing.label) != req_friendly
                && existing.label != first_group.label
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
    active_preset: Option<RequirementPresetKey>,
    search_query: String,
    category_filter: CorpusCategoryFilter,
    is_visible: bool,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_pages = use_signal(HashMap::<usize, usize>::new);
    let mut section_searches = use_signal(HashMap::<usize, String>::new);
    let mut last_card_id = use_signal(|| current_card_id);
    let mut last_active_label = use_signal(|| None::<String>);

    let active_req = active_query();
    let active_label = active_req.as_ref().map(|r| r.label.clone());

    if last_card_id() != current_card_id || last_active_label() != active_label {
        last_card_id.set(current_card_id);
        last_active_label.set(active_label);
        section_pages.set(HashMap::new());
        section_searches.set(HashMap::new());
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

            div { class: "drawer-quick-queries",
                span { class: "preset-label", "Popular Searches:" }
                for preset_key in [
                    RequirementPresetKey::MentionsDm,
                    RequirementPresetKey::ArchetypeDm,
                    RequirementPresetKey::RodSpellTrap,
                    RequirementPresetKey::Lv4DarkSpellcaster,
                ] {
                    {
                        let p_code = preset_key.to_string();
                        let p_label = preset_key.button_label();
                        let is_preset_active = active_preset == Some(preset_key);
                        let chip_cls = if is_preset_active {
                            "filter-chip active"
                        } else {
                            "filter-chip"
                        };
                        rsx! {
                            Link {
                                key: "req-preset-{p_code}",
                                to: Route::CardMatchesPreset {
                                    card_id: current_card_id,
                                    preset: preset_key,
                                    q: search_query.clone(),
                                    cat: category_filter,
                                },
                                class: "{chip_cls}",
                                "data-query-preset": "{p_code}",
                                onclick: move |_| {
                                    section_pages.set(HashMap::new());
                                    active_query.set(Some(preset_key.to_active_query()));
                                },
                                "{p_label}"
                            }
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
                            let filtered_cards = filter_similar_cards(&set.cards, &search_val);
                            let match_count = filtered_cards.len();
                            let count_word = if match_count == 1 { "card" } else { "cards" };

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
                                                if search_val.trim().is_empty() {
                                                    "({match_count} {count_word})"
                                                } else {
                                                    "({match_count} of {total_unfiltered} {count_word})"
                                                }
                                            }
                                        }
                                    }

                                    // Per-section search & pagination toolbar so users can search and pan through similar cards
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
}
