use crate::app::{CorpusCategoryFilter, RequirementPresetKey, Route, WorkspaceTab};
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::ActiveRequirementQuery;
use crate::{CardSummary, ResolvedRequirementSet};
use dioxus::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::fuzzy::{score_name, PreparedQuery};
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::rate_limiter::{
    compute_section_page_size, paginate_items, MAX_DRAWER_TOTAL_CARDS,
};

pub const MAX_DISPLAYED_GROUPS: usize = 16;

/// Strips compiler/filter prefixes and converts requirement labels into natural Yu-Gi-Oh! player headings.
pub fn format_friendly_group_title(raw_label: &str) -> String {
    let stripped = raw_label
        .strip_prefix("Resolution Filter: ")
        .or_else(|| raw_label.strip_prefix("Cost/Target Filter: "))
        .or_else(|| raw_label.strip_prefix("Cost / Target Filter: "))
        .or_else(|| raw_label.strip_prefix("Resolution Clause Filter: "))
        .or_else(|| raw_label.strip_prefix("Requirement Filter: "))
        .or_else(|| raw_label.strip_prefix("Step Filter: "))
        .unwrap_or(raw_label)
        .trim();

    if let Some(rest) = stripped.strip_prefix("Spell/Trap that mentions ") {
        return format!("Spells/Traps that mention {rest}");
    }
    if let Some(rest) = stripped.strip_prefix("Cards mentioning ") {
        return format!("Cards that mention {rest}");
    }
    if let Some(prefix) = stripped.strip_suffix(" monster") {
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
        CardQuery::Archetype { name, .. } => Some(format!(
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

/// Expands and orders the requirement sets displayed in the Related Cards drawer.
/// When `active_req` is `Some`, its resolved group(s) are placed first at index 0.
pub fn expand_requirements_for_drawer(
    current_card_id: u32,
    card_requirements: &[ResolvedRequirementSet],
    active_req: Option<&ActiveRequirementQuery>,
    idx_rc: &CardIndex,
) -> Vec<ResolvedRequirementSet> {
    let mut expanded_requirements: Vec<ResolvedRequirementSet> = Vec::new();
    let mut seen_named_cards: HashSet<u32> = HashSet::new();

    let base_sets: Vec<ResolvedRequirementSet> = if let Some(req) = active_req {
        let mut matches: Vec<CardSummary> = if req.label.starts_with("Cards that use ")
            || req.label.starts_with("Cards that summon ")
        {
            if let CardQuery::Archetype { name, .. } = &req.query {
                idx_rc
                    .find_cards_with_desc_substring(name, current_card_id)
                    .into_iter()
                    .map(CardSummary::from)
                    .collect()
            } else {
                Vec::new()
            }
        } else {
            idx_rc
                .evaluate_query(&req.query)
                .into_iter()
                .map(CardSummary::from)
                .collect()
        };

        if matches.is_empty() {
            match &req.query {
                CardQuery::Archetype {
                    name,
                    setcode: None,
                } => {
                    matches = idx_rc
                        .find_cards_with_desc_substring(name, current_card_id)
                        .into_iter()
                        .map(CardSummary::from)
                        .collect();
                }
                CardQuery::And(children) => {
                    if let Some(CardQuery::Archetype {
                        name,
                        setcode: None,
                    }) = children.first()
                    {
                        matches = idx_rc
                            .find_cards_with_desc_substring(name, current_card_id)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                    }
                }
                _ => {}
            }
        }

        let mut combined = vec![ResolvedRequirementSet {
            label: req.label.clone(),
            rule_note: req.rule_note.clone(),
            query: req.query.clone(),
            cards: matches,
        }];
        let req_friendly = format_friendly_group_title(&req.label);
        for existing in card_requirements {
            if existing.label != req.label
                && existing.query != req.query
                && format_friendly_group_title(&existing.label) != req_friendly
            {
                combined.push(existing.clone());
            }
        }
        combined
    } else {
        card_requirements.to_vec()
    };

    let mut primary_active_sets: Vec<ResolvedRequirementSet> = Vec::new();
    let mut named_cards: Vec<CardSummary> = Vec::new();
    let mut other_sets: Vec<ResolvedRequirementSet> = Vec::new();

    for (idx, set) in base_sets.into_iter().enumerate() {
        let is_active_first = active_req.is_some() && idx == 0;
        if let CardQuery::MentionsCard(target_id) = set.query {
            if (target_id != current_card_id || is_active_first)
                && seen_named_cards.insert(target_id)
            {
                if let Some(target_card) = idx_rc.get_card(target_id) {
                    if is_active_first {
                        primary_active_sets.push(ResolvedRequirementSet {
                            label: format!("\"{}\"", target_card.name),
                            rule_note: String::new(),
                            query: CardQuery::NamedCard(target_id),
                            cards: vec![CardSummary::from(target_card)],
                        });
                    } else {
                        named_cards.push(CardSummary::from(target_card));
                    }
                }
            }
            let other_mentions: Vec<CardSummary> = set
                .cards
                .into_iter()
                .filter(|c| c.id != current_card_id)
                .collect();
            if !other_mentions.is_empty() {
                let mention_entry = ResolvedRequirementSet {
                    label: set.label,
                    rule_note: set.rule_note,
                    query: set.query,
                    cards: other_mentions,
                };
                if is_active_first {
                    primary_active_sets.push(mention_entry);
                } else {
                    other_sets.push(mention_entry);
                }
            }
        } else if is_active_first {
            primary_active_sets.push(set);
        } else {
            other_sets.push(set);
        }
    }

    expanded_requirements.extend(primary_active_sets);
    if !named_cards.is_empty() {
        let label = if named_cards.len() == 1 {
            format!("\"{}\"", named_cards[0].name)
        } else {
            "Specifically Named Cards".to_string()
        };
        let query = if named_cards.len() == 1 {
            CardQuery::NamedCard(named_cards[0].id)
        } else {
            CardQuery::Or(
                named_cards
                    .iter()
                    .map(|c| CardQuery::NamedCard(c.id))
                    .collect(),
            )
        };
        expanded_requirements.push(ResolvedRequirementSet {
            label,
            rule_note: String::new(),
            query,
            cards: named_cards,
        });
    }
    expanded_requirements.extend(other_sets);
    if expanded_requirements.len() > MAX_DISPLAYED_GROUPS {
        expanded_requirements.truncate(MAX_DISPLAYED_GROUPS);
    }

    expanded_requirements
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
    let section_page_size = compute_section_page_size(group_count, MAX_DRAWER_TOTAL_CARDS);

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
}
