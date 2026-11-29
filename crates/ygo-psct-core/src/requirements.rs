//! Requirement resolution, query extraction/deduplication, drawer expansion,
//! archetype membership grouping, and player-friendly heading/ruling-tip formatting.
//!
//! Pure-Rust compiler semantics consumed directly by UI/WASM renderers.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::archetype::{contains_word_bounded_ignore_ascii_case, packed_setcode_matches};
use crate::db::{
    is_negative_or_excluded_card_reference, is_restriction_self_reference, CardIndex, CardSummary,
};
use crate::query::{
    build_archetype_query, compare_sortable_cards, contains_ignore_ascii_case,
    decompose_composite_subtype_race_archetype, extract_queries_from_clause_with_scope_and_role,
    format_archetype_label, query_deck_origin_contradicts_scope, query_is_archetype_exclusion,
    select_bullet_intro_sentence, ArchetypeSpanResolution, CardCategoryFilter, CardQuery,
    CardSortField, PrecomputedArchetypeClauses, SortDirection,
};
use crate::types::{Block, CardData, CardDocument, CardType, EntitySpan};

/// Represents an active `CardQuery` selected by clicking an entity span, requirement badge,
/// visual step filter, or quick ruling preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveRequirementQuery {
    pub label: String,
    pub rule_note: String,
    pub query: CardQuery,
}

/// A resolved requirement group produced from a compiled card's PSCT AST against a `CardIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRequirementSet {
    pub label: String,
    pub rule_note: String,
    pub query: CardQuery,
    pub cards: Vec<CardSummary>,
}

/// Pure-Rust resolved archetype membership group for a card, including its default-sorted
/// member `CardSummary` pool and direct-membership classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedArchetypeGroup {
    pub name: String,
    pub primary_setcode: u16,
    pub setcodes: Vec<u16>,
    pub is_direct_member: bool,
    pub cards: Vec<CardSummary>,
}

/// Evaluates `query` against `index` sorted by `(CardSortField::Popularity, SortDirection::Desc)`
/// and caches the resulting `Vec<CardSummary>` for full-corpus queries.
pub fn evaluate_query_summaries_by_popularity(
    index: &CardIndex,
    query: &CardQuery,
) -> Vec<CardSummary> {
    if index.cards().len() >= 1000 {
        if let CardQuery::Except(base, excluded) = query {
            if let CardQuery::NamedCard(excluded_id) = excluded.as_ref() {
                let mut base_res = evaluate_query_summaries_by_popularity(index, base);
                base_res.retain(|c| {
                    c.id != *excluded_id
                        && index
                            .get_card(c.id)
                            .is_none_or(|cd| cd.alias != *excluded_id)
                });
                return base_res;
            }
        }
        type CacheKey = (usize, usize, u64, CardQuery);
        static SUMMARY_CACHE: OnceLock<Mutex<HashMap<CacheKey, Vec<CardSummary>>>> =
            OnceLock::new();
        let pop_sig = index.card_sort_metrics_with_rank(index.cards()[0].id).0;
        let key: CacheKey = (
            index.cards().as_ptr() as usize,
            index.cards().len(),
            pop_sig,
            query.clone(),
        );
        let cache = SUMMARY_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let cached = cache.lock().unwrap().get(&key).cloned();
        if let Some(hit) = cached {
            return hit;
        }
        let res: Vec<CardSummary> = index
            .evaluate_query_by_popularity(query)
            .into_iter()
            .map(CardSummary::from)
            .collect();
        cache.lock().unwrap().insert(key, res.clone());
        return res;
    }
    index
        .evaluate_query_by_popularity(query)
        .into_iter()
        .map(CardSummary::from)
        .collect()
}

/// Sorts a slice of `CardSummary` items in-place by the default `(CardSortField::Popularity, SortDirection::Desc)` order.
pub fn sort_card_summaries_default(cards: &mut [CardSummary], index: Option<&CardIndex>) {
    if cards.len() <= 1 {
        return;
    }
    cards.sort_unstable_by(|a, b| {
        compare_sortable_cards(
            &a.to_sortable(index),
            &b.to_sortable(index),
            CardSortField::Popularity,
            SortDirection::Desc,
        )
    });
}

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

    for scope_tag in [" (Main Deck)", " (Extra Deck)", " (Face-up Extra Deck)"] {
        if let Some(core) = stripped.strip_suffix(scope_tag) {
            let friendly_core = format_friendly_group_title(core);
            return format!("{friendly_core}{scope_tag}");
        }
    }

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

/// Returns an optional plain-English ruling tip when a group involves "mentions", archetype,
/// counter, or token rules.
pub fn friendly_ruling_tip(query: &CardQuery, raw_note: &str) -> Option<String> {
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

fn extract_text_fallback_name(query: &CardQuery) -> Option<&str> {
    match query {
        CardQuery::Archetype {
            name,
            setcode: None,
        } => Some(name.as_str()),
        CardQuery::And(children) => children.iter().find_map(extract_text_fallback_name),
        CardQuery::Except(base, _) => extract_text_fallback_name(base),
        _ => None,
    }
}

pub fn extract_archetype_name(q: &CardQuery) -> Option<&str> {
    match q {
        CardQuery::Archetype { name, .. } => Some(name.as_str()),
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().find_map(extract_archetype_name)
        }
        CardQuery::Except(base, _) => extract_archetype_name(base),
        _ => None,
    }
}

pub fn extract_primary_archetype_setcode(q: &CardQuery) -> Option<u16> {
    match q {
        CardQuery::Archetype { setcode, .. } => *setcode,
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().find_map(extract_primary_archetype_setcode)
        }
        CardQuery::Except(base, _) => extract_primary_archetype_setcode(base),
        _ => None,
    }
}

pub fn query_mentions_archetype_or_setcode(
    q: &CardQuery,
    arch_name: &str,
    target_setcode: Option<u16>,
) -> bool {
    match q {
        CardQuery::Archetype { name, setcode } => {
            name.eq_ignore_ascii_case(arch_name)
                || (target_setcode.is_some() && *setcode == target_setcode)
        }
        CardQuery::And(children) | CardQuery::Or(children) => children
            .iter()
            .any(|c| query_mentions_archetype_or_setcode(c, arch_name, target_setcode)),
        CardQuery::Except(base, _) => {
            query_mentions_archetype_or_setcode(base, arch_name, target_setcode)
        }
        _ => false,
    }
}

fn has_category_constraint(q: &CardQuery) -> bool {
    match q {
        CardQuery::Category(_) => true,
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().any(has_category_constraint)
        }
        CardQuery::Except(base, _) => has_category_constraint(base),
        _ => false,
    }
}

fn is_redundant_archetype_group(
    query: &CardQuery,
    matches: &[CardSummary],
    out: &[ResolvedRequirementSet],
) -> bool {
    let Some(cand_arch) = extract_archetype_name(query) else {
        return false;
    };
    out.iter().any(|existing| {
        let Some(ex_arch) = extract_archetype_name(&existing.query) else {
            return false;
        };
        let same_cards = same_card_ids(&existing.cards, matches);
        let one_is_bare_card =
            !has_category_constraint(query) || !has_category_constraint(&existing.query);
        same_cards
            && (!cand_arch.eq_ignore_ascii_case(ex_arch)
                || (one_is_bare_card && matches.len() >= 2))
    })
}

pub fn query_references_archetype(q: &CardQuery, target_name: &str) -> bool {
    match q {
        CardQuery::Archetype { name, .. } => name.eq_ignore_ascii_case(target_name),
        CardQuery::And(children) | CardQuery::Or(children) => children
            .iter()
            .any(|child| query_references_archetype(child, target_name)),
        CardQuery::Except(base, _) => query_references_archetype(base, target_name),
        _ => false,
    }
}

fn is_unconstrained_category_filter(cat: CardCategoryFilter) -> bool {
    !matches!(
        cat,
        CardCategoryFilter::MainDeckMonster
            | CardCategoryFilter::ExtraDeckMonster
            | CardCategoryFilter::MainDeckCard
    )
}

pub fn is_unconstrained_archetype_query(q: &CardQuery, target_name: &str) -> bool {
    match q {
        CardQuery::Archetype { name, .. } => name.eq_ignore_ascii_case(target_name),
        CardQuery::And(children) => {
            let has_arch = children.iter().any(|c| {
                matches!(c, CardQuery::Archetype { name, .. } if name.eq_ignore_ascii_case(target_name))
            });
            let only_arch_and_cat = children.iter().all(|c| match c {
                CardQuery::Archetype { .. } => true,
                CardQuery::Category(cat) => is_unconstrained_category_filter(*cat),
                CardQuery::Or(cats) => cats.iter().all(|inner| {
                    matches!(inner, CardQuery::Category(cat) if is_unconstrained_category_filter(*cat))
                }),
                _ => false,
            });
            has_arch && only_arch_and_cat
        }
        CardQuery::Except(base, excluded) => {
            matches!(excluded.as_ref(), CardQuery::NamedCard(_))
                && is_unconstrained_archetype_query(base, target_name)
        }
        _ => false,
    }
}

pub fn strip_deck_scope_suffix(s: &str) -> &str {
    s.strip_suffix(" (Main Deck)")
        .or_else(|| s.strip_suffix(" (Extra Deck)"))
        .or_else(|| s.strip_suffix(" (Face-up Extra Deck)"))
        .unwrap_or(s)
}

pub fn query_deck_scope_suffix(q: &CardQuery) -> &'static str {
    fn inner(q: &CardQuery) -> Option<&'static str> {
        match q {
            CardQuery::Category(
                CardCategoryFilter::MainDeckMonster | CardCategoryFilter::MainDeckCard,
            ) => Some(" (Main Deck)"),
            CardQuery::Category(
                CardCategoryFilter::ExtraDeckMonster
                | CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster,
            ) => Some(" (Extra Deck)"),
            CardQuery::And(children) => children.iter().find_map(inner),
            CardQuery::Or(children) if !children.is_empty() => {
                let first = inner(&children[0])?;
                children[1..]
                    .iter()
                    .all(|c| inner(c) == Some(first))
                    .then_some(first)
            }
            CardQuery::Except(base, _) => inner(base),
            _ => None,
        }
    }
    inner(q).unwrap_or("")
}

fn query_has_pendulum_category(q: &CardQuery) -> bool {
    match q {
        CardQuery::Category(CardCategoryFilter::PendulumMonster) => true,
        CardQuery::And(children) => children.iter().any(query_has_pendulum_category),
        CardQuery::Except(base, _) => query_has_pendulum_category(base),
        _ => false,
    }
}

#[inline]
pub fn same_card_ids(a: &[CardSummary], b: &[CardSummary]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.id == y.id)
}

pub fn same_card_ids_without_excluded(
    existing_cards: &[CardSummary],
    candidate_matches: &[CardSummary],
    exclude_card_id: u32,
    index: &CardIndex,
) -> bool {
    let mut it = candidate_matches.iter().filter(|m| {
        m.id != exclude_card_id
            && index
                .get_card(m.id)
                .is_none_or(|cd| cd.alias != exclude_card_id)
    });
    for ex in existing_cards {
        let Some(cand) = it.next() else {
            return false;
        };
        if ex.id != cand.id {
            return false;
        }
    }
    it.next().is_none()
}

fn upgrade_existing_scope_collision(
    base_friendly: &str,
    out: &mut [ResolvedRequirementSet],
    seen_labels: &mut HashSet<String>,
) {
    for existing in out.iter_mut() {
        let ex_friendly = format_friendly_group_title(&existing.label);
        if strip_deck_scope_suffix(&ex_friendly) != base_friendly {
            continue;
        }
        let mut ex_scope = query_deck_scope_suffix(&existing.query);
        if ex_scope.is_empty()
            && query_has_pendulum_category(&existing.query)
            && !contains_ignore_ascii_case(&existing.label, "pendulum")
        {
            ex_scope = " (Face-up Extra Deck)";
        }
        if !ex_scope.is_empty() && !existing.label.ends_with(ex_scope) {
            seen_labels.remove(&existing.label);
            seen_labels.remove(&ex_friendly);
            if let Some((_, raw_part)) = existing.label.split_once(": ") {
                seen_labels.remove(raw_part);
            }
            existing.label.push_str(ex_scope);
            let new_ex_friendly = format_friendly_group_title(&existing.label);
            seen_labels.insert(existing.label.clone());
            seen_labels.insert(new_ex_friendly);
            if let Some((_, raw_part)) = existing.label.split_once(": ") {
                seen_labels.insert(raw_part.to_string());
            }
        }
    }
}

pub fn matches_non_archetype_constraints(
    card: &CardData,
    query: &CardQuery,
    index: &CardIndex,
) -> bool {
    match query {
        CardQuery::Archetype { .. } => true,
        CardQuery::And(children) => children
            .iter()
            .all(|child| matches_non_archetype_constraints(card, child, index)),
        CardQuery::Except(base, excluded) => {
            matches_non_archetype_constraints(card, base, index) && !excluded.matches(card, index)
        }
        other => other.matches(card, index),
    }
}

#[inline]
pub fn query_has_specific_anchor(q: &CardQuery) -> bool {
    crate::query::query_has_specific_anchor(q)
}

#[allow(clippy::too_many_arguments)]
fn record_clause_queries(
    clause_text: &str,
    sentence_prefix: &str,
    prefix: &str,
    rule_note: &str,
    exclude_card_id: u32,
    allow_generic: bool,
    is_cost_clause: bool,
    index: &CardIndex,
    seen_named_card_ids: &HashSet<u32>,
    seen_labels: &mut HashSet<String>,
    seen_queries: &mut Vec<CardQuery>,
    out: &mut Vec<ResolvedRequirementSet>,
) {
    for (mut label, query, is_anchored, scope) in extract_queries_from_clause_with_scope_and_role(
        clause_text,
        sentence_prefix,
        is_cost_clause,
        index,
    ) {
        if query_deck_origin_contradicts_scope(&query, scope, is_cost_clause) {
            continue;
        }
        if matches!(query, CardQuery::Category(_)) && !is_anchored {
            continue;
        }
        if matches!(
            &query,
            CardQuery::Except(_, ex) if query_is_archetype_exclusion(ex)
        ) && !query_has_specific_anchor(&query)
        {
            continue;
        }
        if !allow_generic && !is_anchored && !query_has_specific_anchor(&query) {
            continue;
        }
        let mut friendly = format_friendly_group_title(&label);
        if let CardQuery::Except(base, excluded) = &query {
            let is_self_excl = matches!(
                excluded.as_ref(),
                CardQuery::NamedCard(id) if *id == exclude_card_id
            );
            let can_upgrade = match excluded.as_ref() {
                CardQuery::NamedCard(id) => *id == exclude_card_id,
                _ => true,
            };
            if can_upgrade {
                let target_base_friendly = strip_deck_scope_suffix(&friendly);
                if let Some(existing) = out.iter_mut().find(|r| {
                    r.query == **base
                        && strip_deck_scope_suffix(&format_friendly_group_title(&r.label))
                            == target_base_friendly
                }) {
                    if !matches!(existing.query, CardQuery::Except(..)) {
                        let refined_matches = evaluate_query_summaries_by_popularity(index, &query);
                        if !refined_matches.is_empty() {
                            existing.query = query.clone();
                            existing.cards = refined_matches;
                            seen_queries.push(query);
                        }
                        continue;
                    }
                }
                if is_self_excl {
                    for r in out.iter_mut() {
                        if strip_deck_scope_suffix(&format_friendly_group_title(&r.label))
                            == target_base_friendly
                            && !matches!(r.query, CardQuery::Except(..))
                            && r.cards.iter().any(|c| c.id == exclude_card_id)
                        {
                            let upgraded_q = CardQuery::Except(
                                Box::new(r.query.clone()),
                                Box::new(CardQuery::NamedCard(exclude_card_id)),
                            );
                            let refined_matches =
                                evaluate_query_summaries_by_popularity(index, &upgraded_q);
                            if !refined_matches.is_empty() {
                                r.query = upgraded_q.clone();
                                r.cards = refined_matches;
                                seen_queries.push(upgraded_q);
                            }
                        }
                    }
                }
            }
        }
        if seen_queries.contains(&query) {
            continue;
        }

        let mut matches = evaluate_query_summaries_by_popularity(index, &query);
        if matches.is_empty() {
            if let Some(name) = extract_text_fallback_name(&query) {
                if index.lookup_card_id_by_name(name).is_none() {
                    matches = index
                        .find_cards_with_desc_substring(name, exclude_card_id)
                        .into_iter()
                        .filter(|c| matches_non_archetype_constraints(c, &query, index))
                        .map(CardSummary::from)
                        .collect();
                    sort_card_summaries_default(&mut matches, Some(index));
                }
            }
        }
        if extract_text_fallback_name(&query).is_some()
            && !matches.is_empty()
            && matches.iter().all(|m| seen_named_card_ids.contains(&m.id))
        {
            continue;
        }
        if matches.is_empty() {
            continue;
        }
        if is_redundant_archetype_group(&query, &matches, out) {
            seen_queries.push(query);
            continue;
        }

        let base_friendly = strip_deck_scope_suffix(&friendly).to_string();
        if out.iter().any(|existing| {
            strip_deck_scope_suffix(&format_friendly_group_title(&existing.label)) == base_friendly
                && (same_card_ids(&existing.cards, &matches)
                    || (!matches!(query, CardQuery::Except(..))
                        && matches!(
                            &existing.query,
                            CardQuery::Except(_, ex)
                                if matches!(ex.as_ref(), CardQuery::NamedCard(id) if *id == exclude_card_id)
                        )
                        && same_card_ids_without_excluded(
                            &existing.cards,
                            &matches,
                            exclude_card_id,
                            index,
                        )))
        }) {
            seen_queries.push(query);
            continue;
        }

        let mut full_label = format!("{prefix}: {label}");
        let has_label_collision = seen_labels.contains(&label)
            || seen_labels.contains(&friendly)
            || seen_labels.contains(&full_label);
        if has_label_collision {
            upgrade_existing_scope_collision(&base_friendly, out, seen_labels);
            let mut cand_scope = query_deck_scope_suffix(&query);
            if cand_scope.is_empty()
                && query_has_pendulum_category(&query)
                && !contains_ignore_ascii_case(&label, "pendulum")
            {
                cand_scope = " (Face-up Extra Deck)";
            }
            if !cand_scope.is_empty() && !label.ends_with(cand_scope) {
                label.push_str(cand_scope);
                full_label = format!("{prefix}: {label}");
                friendly = format_friendly_group_title(&label);
            }
        }

        if !seen_labels.contains(&label)
            && !seen_labels.contains(&friendly)
            && seen_labels.insert(full_label.clone())
        {
            seen_labels.insert(label);
            seen_labels.insert(friendly);
            seen_queries.push(query.clone());
            if let CardQuery::Except(base, excluded) = &query {
                if matches!(excluded.as_ref(), CardQuery::NamedCard(_)) {
                    seen_queries.push((**base).clone());
                }
            }
            out.push(ResolvedRequirementSet {
                label: full_label,
                rule_note: rule_note.to_string(),
                query,
                cards: matches,
            });
        }
    }
}

/// Resolves all related-card requirement groups for `card` from its compiled `CardDocument`
/// against `index`.
pub fn build_resolved_requirements(
    card: &CardData,
    doc: &CardDocument,
    index: &CardIndex,
) -> Vec<ResolvedRequirementSet> {
    let mut out = Vec::new();
    let mut seen_labels = HashSet::new();
    let mut seen_queries: Vec<CardQuery> = Vec::new();

    // 1. Collect all non-self `EntitySpan::Card` references across pendulum and monster blocks
    //    into a single `"Specifically Named Cards"` group (never fabricating transitive MentionsCard groups).
    let mut named_cards: Vec<CardSummary> = Vec::new();
    let mut seen_named_card_ids: HashSet<u32> = HashSet::new();

    for block in doc.all_blocks() {
        let mut block_entities = Vec::new();
        block.collect_entities(&mut block_entities);
        for ann in block_entities {
            match &ann.entity {
                EntitySpan::Card { id, name } => {
                    let is_self = *id == card.id || name.eq_ignore_ascii_case(&card.name);
                    if is_negative_or_excluded_card_reference(&doc.raw_text, ann.span)
                        || ((is_self || card.id == 0)
                            && is_restriction_self_reference(&doc.raw_text, ann.span))
                    {
                        continue;
                    }
                    let target_card_opt = if *id != 0 {
                        index.get_card(*id)
                    } else {
                        index
                            .lookup_card_id_by_name(name)
                            .and_then(|cid| index.get_card(cid))
                    };
                    if let Some(target_card) = target_card_opt {
                        if seen_named_card_ids.insert(target_card.id) {
                            named_cards.push(CardSummary::from(target_card));
                        }
                    }
                }
                EntitySpan::Archetype {
                    name,
                    setcode: None,
                    ..
                } => {
                    if name.eq_ignore_ascii_case(&card.name)
                        || is_negative_or_excluded_card_reference(&doc.raw_text, ann.span)
                        || is_restriction_self_reference(&doc.raw_text, ann.span)
                    {
                        continue;
                    }
                    if let Some(cid) = index.lookup_card_id_by_name(name) {
                        if cid != card.id
                            && index.query_is_unique_match(
                                &CardQuery::Archetype {
                                    name: name.clone(),
                                    setcode: None,
                                },
                                cid,
                            )
                        {
                            if let Some(target_card) = index.get_card(cid) {
                                if seen_named_card_ids.insert(target_card.id) {
                                    named_cards.push(CardSummary::from(target_card));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if !named_cards.is_empty() {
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
        seen_queries.push(query.clone());
        for nc in &named_cards {
            seen_queries.push(CardQuery::NamedCard(nc.id));
        }
        seen_labels.insert("Specifically Named Cards".to_string());
        out.push(ResolvedRequirementSet {
            label: "Specifically Named Cards".to_string(),
            rule_note: "Cards specifically named in this card's text.".to_string(),
            query,
            cards: named_cards,
        });
    }

    // 2. Collect Cost/Target and Resolution queries from NumberedEffect sentences and bullets
    for block in doc.all_blocks() {
        if let Block::NumberedEffect {
            sentences,
            bullets,
            trailing_sentences,
            ..
        } = block
        {
            let bullet_intro_prefix = select_bullet_intro_sentence(
                &doc.raw_text,
                sentences,
                bullets.first().map(|b| b.span.start),
            );
            for (is_bullet, sent) in sentences
                .iter()
                .map(|s| (false, s))
                .chain(
                    bullets
                        .iter()
                        .flat_map(|b| b.all_sentences())
                        .map(|s| (true, s)),
                )
                .chain(trailing_sentences.iter().map(|s| (false, s)))
            {
                if let Some(cost) = &sent.cost_or_target {
                    let cost_prefix_end =
                        cost.span.start.clamp(sent.span.start, doc.raw_text.len());
                    let cost_local_prefix = &doc.raw_text[sent.span.start..cost_prefix_end];
                    let cost_combined_prefix = if is_bullet && !bullet_intro_prefix.is_empty() {
                        format!("{bullet_intro_prefix} {cost_local_prefix}")
                    } else {
                        cost_local_prefix.to_string()
                    };
                    record_clause_queries(
                        cost.span.slice(&doc.raw_text),
                        &cost_combined_prefix,
                        "Cost/Target Filter",
                        "Cards matching this effect's cost or target requirement.",
                        card.id,
                        false,
                        true,
                        index,
                        &seen_named_card_ids,
                        &mut seen_labels,
                        &mut seen_queries,
                        &mut out,
                    );
                }
                for sub in &sent.resolution.sub_clauses {
                    let prefix_end = sub.span.start.clamp(sent.span.start, doc.raw_text.len());
                    let local_prefix = &doc.raw_text[sent.span.start..prefix_end];
                    let combined_prefix = if is_bullet && !bullet_intro_prefix.is_empty() {
                        format!("{bullet_intro_prefix} {local_prefix}")
                    } else {
                        local_prefix.to_string()
                    };
                    record_clause_queries(
                        sub.span.slice(&doc.raw_text),
                        &combined_prefix,
                        "Resolution Filter",
                        "Cards matching this effect's resolution requirement.",
                        card.id,
                        false,
                        false,
                        index,
                        &seen_named_card_ids,
                        &mut seen_labels,
                        &mut seen_queries,
                        &mut out,
                    );
                }
            }
        }
    }

    // 3. Collect Condition, Extra Deck MaterialLine, SummonCondition, and InherentSummon queries
    for block in doc.all_blocks() {
        match block {
            Block::NumberedEffect { .. } => {
                for sent in block.all_sentences() {
                    if let Some(cond) = &sent.condition {
                        record_clause_queries(
                            cond.span.slice(&doc.raw_text),
                            "",
                            "Condition Filter",
                            "Cards matching this effect's activation condition.",
                            card.id,
                            false,
                            false,
                            index,
                            &seen_named_card_ids,
                            &mut seen_labels,
                            &mut seen_queries,
                            &mut out,
                        );
                    }
                }
            }
            Block::MaterialLine { span, .. } => {
                record_clause_queries(
                    span.slice(&doc.raw_text),
                    "",
                    "Material Filter",
                    "Cards matching this monster's summoning material requirement.",
                    card.id,
                    true,
                    false,
                    index,
                    &seen_named_card_ids,
                    &mut seen_labels,
                    &mut seen_queries,
                    &mut out,
                );
            }
            Block::SummonCondition { span, .. } | Block::InherentSummon { span, .. } => {
                record_clause_queries(
                    span.slice(&doc.raw_text),
                    "",
                    "Summon Filter",
                    "Cards matching this monster's summoning condition or procedure.",
                    card.id,
                    false,
                    false,
                    index,
                    &seen_named_card_ids,
                    &mut seen_labels,
                    &mut seen_queries,
                    &mut out,
                );
            }
            Block::RestrictionBlock { span, .. } => {
                record_clause_queries(
                    span.slice(&doc.raw_text),
                    "",
                    "Condition Filter",
                    "Cards matching this card's condition or restriction.",
                    card.id,
                    false,
                    false,
                    index,
                    &seen_named_card_ids,
                    &mut seen_labels,
                    &mut seen_queries,
                    &mut out,
                );
            }
            _ => {}
        }
    }

    // 4. Collect remaining Archetype entity groups (deferring prohibited/self-treatment
    //    references until after requirement spans so they never collide with valid groups)
    let mut deferred_prohibited_archetypes: Vec<(String, Option<u16>, String)> = Vec::new();
    let precomputed_arch_clauses: std::cell::OnceCell<PrecomputedArchetypeClauses<'_>> =
        std::cell::OnceCell::new();
    for block in doc.all_blocks() {
        let mut block_entities = Vec::new();
        block.collect_entities(&mut block_entities);
        for ann in block_entities {
            if let EntitySpan::Archetype {
                name,
                setcode,
                category_suffix,
            } = &ann.entity
            {
                if name.eq_ignore_ascii_case(&card.name)
                    || is_restriction_self_reference(&doc.raw_text, ann.span)
                    || is_negative_or_excluded_card_reference(&doc.raw_text, ann.span)
                {
                    continue;
                }

                // For composite `<SubType> <Race>` archetypes (e.g., "Pendulum Dragon", "Xyz Dragon",
                // "Synchro Dragon", "Fusion Dragon" on Astrograph Sorcerer), also expose the full
                // Subtype + Race monster set alongside the quoted archetype match.
                let emit_composite_subtype_race =
                    |out: &mut Vec<ResolvedRequirementSet>,
                     seen_labels: &mut HashSet<String>,
                     seen_queries: &mut Vec<CardQuery>| {
                        if let Some((st, cat, race)) =
                            decompose_composite_subtype_race_archetype(name)
                        {
                            let comp_label =
                                format!("{} + {} Monster", st.display_name(), race.display_name());
                            let comp_friendly = format_friendly_group_title(&comp_label);
                            let comp_query = CardQuery::And(vec![
                                CardQuery::Category(cat),
                                CardQuery::Race(race.bits()),
                            ]);
                            if !seen_queries.contains(&comp_query)
                                && !seen_labels.contains(&comp_label)
                                && !seen_labels.contains(&comp_friendly)
                            {
                                let comp_matches =
                                    evaluate_query_summaries_by_popularity(index, &comp_query);
                                if !comp_matches.is_empty() {
                                    seen_labels.insert(comp_label.clone());
                                    seen_labels.insert(comp_friendly);
                                    seen_queries.push(comp_query.clone());
                                    out.push(ResolvedRequirementSet {
                                        label: comp_label,
                                        rule_note: format!(
                                            "Ruling Tip: All {} {}-Type {} Monsters (Card Type: {} + Monster Type: {}). Contrast with the quoted \"{}\" archetype group, which only matches cards with \"{}\" in their name.",
                                            comp_matches.len(),
                                            race.display_name(),
                                            st.display_name(),
                                            st.display_name(),
                                            race.display_name(),
                                            name,
                                            name
                                        ),
                                        query: comp_query,
                                        cards: comp_matches,
                                    });
                                }
                            }
                        }
                    };

                let pre_arch = precomputed_arch_clauses.get_or_init(|| {
                    PrecomputedArchetypeClauses::new_with_index(&doc.raw_text, Some(index))
                });
                let (label, mut query) =
                    match pre_arch.resolve_span(ann.span, name, *setcode, category_suffix, index) {
                        ArchetypeSpanResolution::ProhibitedOrEffectRef => {
                            emit_composite_subtype_race(
                                &mut out,
                                &mut seen_labels,
                                &mut seen_queries,
                            );
                            if !seen_queries
                                .iter()
                                .any(|q| query_references_archetype(q, name))
                            {
                                deferred_prohibited_archetypes.push((
                                    name.clone(),
                                    *setcode,
                                    category_suffix.clone(),
                                ));
                            }
                            continue;
                        }
                        ArchetypeSpanResolution::Constrained(cs) => {
                            let span_scope = cs
                                .effective_scope_suffix()
                                .unwrap_or_else(|| query_deck_scope_suffix(&cs.query));
                            let raw_scope = cs.raw_scope_suffix();
                            let label_lacks_pendulum =
                                !contains_ignore_ascii_case(cs.base_label(), "pendulum");
                            if seen_queries.iter().any(|q| {
                                let mut q_scope = query_deck_scope_suffix(q);
                                if q_scope.is_empty()
                                    && label_lacks_pendulum
                                    && query_has_pendulum_category(q)
                                {
                                    q_scope = " (Face-up Extra Deck)";
                                }
                                query_references_archetype(q, name)
                                    && (q_scope == span_scope || q_scope == raw_scope)
                            }) {
                                emit_composite_subtype_race(
                                    &mut out,
                                    &mut seen_labels,
                                    &mut seen_queries,
                                );
                                continue;
                            }
                            cs.into_label_and_query_with_precomputed(pre_arch, ann.span, name)
                        }
                        ArchetypeSpanResolution::Unconstrained => (
                            format_archetype_label(name, category_suffix),
                            build_archetype_query(name, *setcode, category_suffix),
                        ),
                    };
                let friendly = format_friendly_group_title(&label);
                let base_friendly_for_self = strip_deck_scope_suffix(&friendly);
                if !matches!(query, CardQuery::Except(..)) && out.iter().any(|r| {
                    strip_deck_scope_suffix(&format_friendly_group_title(&r.label))
                        == base_friendly_for_self
                        && matches!(
                            &r.query,
                            CardQuery::Except(_, ex)
                                if matches!(ex.as_ref(), CardQuery::NamedCard(id) if *id == card.id)
                        )
                }) {
                    query =
                        CardQuery::Except(Box::new(query), Box::new(CardQuery::NamedCard(card.id)));
                }
                if seen_queries.iter().any(|q| {
                    *q == query
                        || matches!(
                            q,
                            CardQuery::Except(base, excluded)
                                if **base == query && matches!(excluded.as_ref(), CardQuery::NamedCard(_))
                        )
                }) {
                    emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
                    continue;
                }
                if !seen_queries.contains(&query) {
                    let mut matches = evaluate_query_summaries_by_popularity(index, &query);
                    if matches.is_empty()
                        && setcode.is_none()
                        && index.lookup_card_id_by_name(name).is_none()
                    {
                        matches = index
                            .find_cards_with_desc_substring(name, card.id)
                            .into_iter()
                            .filter(|c| matches_non_archetype_constraints(c, &query, index))
                            .map(CardSummary::from)
                            .collect();
                        sort_card_summaries_default(&mut matches, Some(index));
                    }
                    if setcode.is_none()
                        && !matches.is_empty()
                        && matches.iter().all(|m| seen_named_card_ids.contains(&m.id))
                    {
                        continue;
                    }
                    if matches.is_empty() {
                        continue;
                    }
                    if is_redundant_archetype_group(&query, &matches, &out) {
                        seen_queries.push(query);
                        emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
                        continue;
                    }
                    let base_friendly = strip_deck_scope_suffix(&friendly).to_string();
                    if out.iter().any(|existing| {
                        strip_deck_scope_suffix(&format_friendly_group_title(&existing.label))
                            == base_friendly
                            && same_card_ids(&existing.cards, &matches)
                    }) {
                        seen_queries.push(query);
                        emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
                        continue;
                    }
                    if seen_labels.contains(&label) || seen_labels.contains(&friendly) {
                        upgrade_existing_scope_collision(
                            &base_friendly,
                            &mut out,
                            &mut seen_labels,
                        );
                    }
                    if !seen_labels.contains(&label) && !seen_labels.contains(&friendly) {
                        seen_labels.insert(label.clone());
                        seen_labels.insert(friendly);
                        seen_queries.push(query.clone());
                        out.push(ResolvedRequirementSet {
                            label,
                            rule_note: format!(
                                "Archetype match (setcode: {}). Does NOT count as specifically mentioning the card \"{}\".",
                                setcode
                                    .map(|s| format!("0x{s:04x}"))
                                    .unwrap_or_else(|| "name-match".to_string()),
                                name
                            ),
                            query,
                            cards: matches,
                        });
                    }
                }
                emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
            }
        }
    }
    for (name, setcode, category_suffix) in deferred_prohibited_archetypes {
        if seen_queries
            .iter()
            .any(|q| query_references_archetype(q, &name))
        {
            continue;
        }
        let label = format_archetype_label(&name, &category_suffix);
        let friendly = format_friendly_group_title(&label);
        let query = build_archetype_query(&name, setcode, &category_suffix);
        if seen_queries.contains(&query)
            || seen_labels.contains(&label)
            || seen_labels.contains(&friendly)
        {
            continue;
        }
        let mut matches = evaluate_query_summaries_by_popularity(index, &query);
        if matches.is_empty() && setcode.is_none() && index.lookup_card_id_by_name(&name).is_none()
        {
            matches = index
                .find_cards_with_desc_substring(&name, card.id)
                .into_iter()
                .filter(|c| matches_non_archetype_constraints(c, &query, index))
                .map(CardSummary::from)
                .collect();
            sort_card_summaries_default(&mut matches, Some(index));
        }
        if matches.is_empty()
            || (setcode.is_none() && matches.iter().all(|m| seen_named_card_ids.contains(&m.id)))
            || is_redundant_archetype_group(&query, &matches, &out)
        {
            continue;
        }
        seen_labels.insert(label.clone());
        seen_labels.insert(friendly);
        seen_queries.push(query.clone());
        out.push(ResolvedRequirementSet {
            label,
            rule_note: format!(
                "Archetype match (setcode: {}). Does NOT count as specifically mentioning the card \"{}\".",
                setcode
                    .map(|s| format!("0x{s:04x}"))
                    .unwrap_or_else(|| "name-match".to_string()),
                name
            ),
            query,
            cards: matches,
        });
    }

    // 5. Ensure any remaining `EntitySpan::Requirement` spans annotated in the card text are present
    for block in doc.all_blocks() {
        let mut block_entities = Vec::new();
        block.collect_entities(&mut block_entities);
        for ann in block_entities {
            if let EntitySpan::Requirement { label, query } = &ann.entity {
                let base_q = match query {
                    CardQuery::Except(base, ex) if !query_is_archetype_exclusion(ex) => {
                        base.as_ref()
                    }
                    other => other,
                };
                let is_explicit_deck_cat = matches!(
                    base_q,
                    CardQuery::Category(
                        CardCategoryFilter::MainDeckMonster
                            | CardCategoryFilter::ExtraDeckMonster
                            | CardCategoryFilter::MainDeckCard
                    )
                );
                if (matches!(query, CardQuery::Category(_)) && !is_explicit_deck_cat)
                    || (!is_explicit_deck_cat && !query_has_specific_anchor(query))
                    || seen_queries.contains(query)
                {
                    continue;
                }
                let matches = evaluate_query_summaries_by_popularity(index, query);
                if matches.is_empty() {
                    continue;
                }
                let mut cand_label = label.clone();
                let mut friendly = format_friendly_group_title(&cand_label);
                let base_friendly = strip_deck_scope_suffix(&friendly).to_string();
                if out.iter().any(|existing| {
                    strip_deck_scope_suffix(&format_friendly_group_title(&existing.label))
                        == base_friendly
                        && same_card_ids(&existing.cards, &matches)
                }) {
                    seen_queries.push(query.clone());
                    continue;
                }
                let mut full_label = format!("Requirement Filter: {cand_label}");
                let has_label_collision = seen_labels.contains(&cand_label)
                    || seen_labels.contains(&friendly)
                    || seen_labels.contains(&full_label);
                if has_label_collision {
                    upgrade_existing_scope_collision(&base_friendly, &mut out, &mut seen_labels);
                    let mut cand_scope = query_deck_scope_suffix(query);
                    if cand_scope.is_empty()
                        && query_has_pendulum_category(query)
                        && !contains_ignore_ascii_case(&cand_label, "pendulum")
                    {
                        cand_scope = " (Face-up Extra Deck)";
                    }
                    if !cand_scope.is_empty() && !cand_label.ends_with(cand_scope) {
                        cand_label.push_str(cand_scope);
                        full_label = format!("Requirement Filter: {cand_label}");
                        friendly = format_friendly_group_title(&cand_label);
                    }
                }
                if !seen_labels.contains(&cand_label)
                    && !seen_labels.contains(&friendly)
                    && seen_labels.insert(full_label.clone())
                {
                    seen_labels.insert(cand_label);
                    seen_labels.insert(friendly);
                    seen_queries.push(query.clone());
                    out.push(ResolvedRequirementSet {
                        label: full_label,
                        rule_note: "Cards matching this card text requirement.".to_string(),
                        query: query.clone(),
                        cards: matches,
                    });
                }
            }
        }
    }

    out
}

fn is_bare_or_zone_scoped_archetype_query(q: &CardQuery, target_name: &str) -> bool {
    match q {
        CardQuery::Archetype { name, .. } => name.eq_ignore_ascii_case(target_name),
        CardQuery::And(children) => {
            let has_arch = children.iter().any(|c| {
                matches!(c, CardQuery::Archetype { name, .. } if name.eq_ignore_ascii_case(target_name))
            });
            let only_arch_and_broad_cat = children.iter().all(|c| match c {
                CardQuery::Archetype { .. } => true,
                CardQuery::Category(cat) => matches!(
                    cat,
                    CardCategoryFilter::Monster
                        | CardCategoryFilter::MainDeckMonster
                        | CardCategoryFilter::ExtraDeckMonster
                        | CardCategoryFilter::MainDeckCard
                        | CardCategoryFilter::PendulumMonster
                        | CardCategoryFilter::Spell
                        | CardCategoryFilter::Trap
                        | CardCategoryFilter::SpellOrTrap
                ),
                _ => false,
            });
            has_arch && only_arch_and_broad_cat
        }
        _ => false,
    }
}

fn is_bare_card_or_main_deck_card_query(q: &CardQuery) -> bool {
    match q {
        CardQuery::Archetype { .. } => true,
        CardQuery::And(children) => children.iter().all(|c| {
            matches!(
                c,
                CardQuery::Archetype { .. } | CardQuery::Category(CardCategoryFilter::MainDeckCard)
            )
        }),
        _ => false,
    }
}

fn query_is_monster_scoped(q: &CardQuery) -> bool {
    match q {
        CardQuery::Category(cat) => !matches!(
            cat,
            CardCategoryFilter::MainDeckCard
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
        ),
        CardQuery::And(children) | CardQuery::Or(children) => {
            children.iter().any(query_is_monster_scoped)
        }
        CardQuery::Except(base, _) => query_is_monster_scoped(base),
        _ => false,
    }
}

fn query_is_race_subset_of(
    sub_q: &CardQuery,
    super_q: &CardQuery,
    current_card_id: u32,
    allow_unscoped_to_scoped_monster: bool,
) -> bool {
    if let CardQuery::Except(super_base, ex) = super_q {
        if matches!(ex.as_ref(), CardQuery::NamedCard(id) if *id == current_card_id) {
            return query_is_race_subset_of(
                sub_q,
                super_base,
                current_card_id,
                allow_unscoped_to_scoped_monster,
            );
        }
    }
    match (sub_q, super_q) {
        (CardQuery::Race(sub_b), CardQuery::Race(sup_b)) => {
            *sub_b != 0 && (*sub_b & *sup_b) == *sub_b
        }
        (CardQuery::And(sub_items), CardQuery::And(sup_items))
            if sub_items.len() == sup_items.len() =>
        {
            let Some(sub_b) = sub_items.iter().find_map(|i| match i {
                CardQuery::Race(b) => Some(*b),
                _ => None,
            }) else {
                return false;
            };
            let Some(sup_b) = sup_items.iter().find_map(|i| match i {
                CardQuery::Race(b) => Some(*b),
                _ => None,
            }) else {
                return false;
            };
            if sub_b == 0 || (sub_b & sup_b) != sub_b {
                return false;
            }
            sub_items.iter().all(|si| match si {
                CardQuery::Race(_) => true,
                CardQuery::Category(CardCategoryFilter::Monster)
                    if allow_unscoped_to_scoped_monster =>
                {
                    sup_items.iter().any(|pi| {
                        matches!(
                            pi,
                            CardQuery::Category(
                                CardCategoryFilter::Monster
                                    | CardCategoryFilter::MainDeckMonster
                                    | CardCategoryFilter::ExtraDeckMonster
                                    | CardCategoryFilter::PendulumMonster
                            )
                        )
                    })
                }
                other => sup_items.contains(other),
            })
        }
        _ => false,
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
        let req_base_friendly = strip_deck_scope_suffix(&req_friendly);
        let req_scope = query_deck_scope_suffix(&req.query);
        let req_matches_cache: std::cell::OnceCell<Vec<CardSummary>> = std::cell::OnceCell::new();
        let get_req_matches = || -> &[CardSummary] {
            req_matches_cache
                .get_or_init(|| evaluate_query_summaries_by_popularity(idx_rc, &req.query))
                .as_slice()
        };
        let existing_violates_req_exclusion = |existing: &ResolvedRequirementSet| -> bool {
            let CardQuery::Except(_, excluded) = &req.query else {
                return false;
            };
            match excluded.as_ref() {
                CardQuery::NamedCard(ex_id) => existing.cards.iter().any(|c| {
                    c.id == *ex_id || idx_rc.get_card(c.id).is_some_and(|cd| cd.alias == *ex_id)
                }),
                other_ex => existing.cards.iter().any(|c| {
                    idx_rc
                        .get_card(c.id)
                        .is_some_and(|cd| other_ex.matches(cd, idx_rc))
                }),
            }
        };
        let query_matches_existing = |existing: &ResolvedRequirementSet,
                                      allow_pool_equiv: bool|
         -> bool {
            if existing_violates_req_exclusion(existing) {
                return false;
            }
            if existing.query == req.query {
                return true;
            }
            if (matches!(&req.query, CardQuery::Except(..)) || allow_pool_equiv)
                && same_card_ids(&existing.cards, get_req_matches())
            {
                return true;
            }
            if let CardQuery::Except(base, excluded) = &existing.query {
                if matches!(
                    excluded.as_ref(),
                    CardQuery::NamedCard(id) if *id == current_card_id
                ) {
                    if **base == req.query && query_deck_scope_suffix(&existing.query) == req_scope
                    {
                        return true;
                    }
                    if !matches!(req.query, CardQuery::Except(..))
                        && same_card_ids_without_excluded(
                            &existing.cards,
                            get_req_matches(),
                            current_card_id,
                            idx_rc,
                        )
                    {
                        return true;
                    }
                }
            }
            false
        };
        let has_compound_label_override = extract_archetype_name(&req.query).is_some_and(|arch| {
            is_unconstrained_archetype_query(&req.query, arch)
                && ["Monster", "Spell", "Trap", "Spell/Trap", "Card"]
                    .into_iter()
                    .all(|suf| {
                        format_friendly_group_title(&format_archetype_label(arch, suf))
                            != req_base_friendly
                    })
        });
        let first_group = if let Some(existing) = card_requirements
            .iter()
            .find(|existing| {
                if existing.cards.is_empty() {
                    return false;
                }
                let ex_friendly = format_friendly_group_title(&existing.label);
                let ex_base = strip_deck_scope_suffix(&ex_friendly);
                let same_base = ex_base == req_base_friendly
                    || ex_base
                        .strip_prefix(req_base_friendly)
                        .is_some_and(|rest| rest.starts_with(" (except "));
                same_base && query_matches_existing(existing, true)
            })
            .or_else(|| {
                (!has_compound_label_override).then(|| {
                    card_requirements.iter().find(|existing| {
                        !existing.cards.is_empty() && query_matches_existing(existing, false)
                    })
                })?
            })
            .or_else(|| {
                card_requirements.iter().find(|existing| {
                    if existing.cards.is_empty() || existing_violates_req_exclusion(existing) {
                        return false;
                    }
                    let ex_friendly = format_friendly_group_title(&existing.label);
                    let ex_base = strip_deck_scope_suffix(&ex_friendly);
                    let ex_scope = query_deck_scope_suffix(&existing.query);
                    let scope_compatible = ex_scope == req_scope
                        || (req_scope.is_empty() && ex_friendly == req_friendly);
                    if !scope_compatible {
                        return false;
                    }
                    existing.label == req.label
                        || ex_friendly == req_friendly
                        || ex_friendly
                            .strip_prefix(&req_friendly)
                            .is_some_and(|rest| rest.starts_with(" (except "))
                        || (!req_scope.is_empty()
                            && (ex_base == req_base_friendly
                                || ex_base
                                    .strip_prefix(req_base_friendly)
                                    .is_some_and(|rest| rest.starts_with(" (except "))))
                })
            })
            .or_else(|| {
                let req_or_friendly = format!("{req_friendly} or ");
                let req_or_raw = format!("{} or ", req.label);
                let or_req_friendly = format!(" or {req_friendly}");
                let or_req_raw = format!(" or {}", req.label);
                let allow_unscoped_or_disjunct = req_scope.is_empty()
                    && extract_archetype_name(&req.query).is_some_and(|arch| {
                        is_unconstrained_archetype_query(&req.query, arch)
                            && !card_requirements.iter().any(|r| {
                                query_references_archetype(&r.query, arch)
                                    && query_deck_scope_suffix(&r.query).is_empty()
                                    && query_is_monster_scoped(&r.query)
                                        == query_is_monster_scoped(&req.query)
                            })
                    });
                card_requirements.iter().find(|existing| {
                    if existing.cards.is_empty() || existing_violates_req_exclusion(existing) {
                        return false;
                    }
                    let ex_scope = query_deck_scope_suffix(&existing.query);
                    if ex_scope != req_scope && !allow_unscoped_or_disjunct {
                        return false;
                    }
                    let ex_friendly = format_friendly_group_title(&existing.label);
                    let ex_base = strip_deck_scope_suffix(&ex_friendly);
                    matches!(
                        &existing.query,
                        CardQuery::Or(branches)
                            if existing.label != "Specifically Named Cards"
                                && branches.iter().any(|b| b == &req.query)
                    ) || ex_friendly.starts_with(&req_or_friendly)
                        || ex_friendly.starts_with(&req_or_raw)
                        || existing.label.contains(&req_or_raw)
                        || ex_base.ends_with(&or_req_friendly)
                        || ex_base.ends_with(&or_req_raw)
                })
            })
            .or_else(|| {
                card_requirements.iter().find(|existing| {
                    !existing.cards.is_empty()
                        && matches!(
                            &req.query,
                            CardQuery::NamedCard(id)
                                if (existing.label == "Specifically Named Cards"
                                    && existing.cards.iter().any(|c| c.id == *id))
                                    || matches!(
                                        &existing.query,
                                        CardQuery::And(children)
                                            if children.contains(&CardQuery::NamedCard(*id))
                                    )
                        )
                })
            }) {
            existing.clone()
        } else {
            let mut matches: Vec<CardSummary> =
                evaluate_query_summaries_by_popularity(idx_rc, &req.query);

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

            let matches_existing_pool_or_self_excluded =
                |existing: &ResolvedRequirementSet| -> bool {
                    let ex_friendly = format_friendly_group_title(&existing.label);
                    let ex_base = strip_deck_scope_suffix(&ex_friendly);
                    let same_base_title = ex_base == req_base_friendly
                        || ex_base
                            .strip_prefix(req_base_friendly)
                            .is_some_and(|rest| rest.starts_with(" (except "));
                    if same_base_title && same_card_ids(&existing.cards, &matches) {
                        return true;
                    }
                    let is_self_exclusion = matches!(
                        &existing.query,
                        CardQuery::Except(_, ex)
                            if matches!(ex.as_ref(), CardQuery::NamedCard(id) if *id == current_card_id)
                    );
                    same_base_title
                        && is_self_exclusion
                        && existing.cards.iter().map(|c| c.id).eq(matches
                            .iter()
                            .filter(|c| c.id != current_card_id)
                            .map(|c| c.id))
                };

            let query_requires_specific_ed_frame = |q: &CardQuery| -> Option<CardType> {
                fn find_frame(q: &CardQuery) -> Option<CardType> {
                    match q {
                        CardQuery::Category(CardCategoryFilter::FusionMonster) => {
                            Some(CardType::FUSION)
                        }
                        CardQuery::Category(CardCategoryFilter::SynchroMonster) => {
                            Some(CardType::SYNCHRO)
                        }
                        CardQuery::Category(CardCategoryFilter::XyzMonster) => Some(CardType::XYZ),
                        CardQuery::Category(CardCategoryFilter::LinkMonster) => {
                            Some(CardType::LINK)
                        }
                        CardQuery::Category(CardCategoryFilter::ExtraDeckMonster) => Some(
                            CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK,
                        ),
                        CardQuery::And(items) => items.iter().find_map(find_frame),
                        CardQuery::Except(base, _) => find_frame(base),
                        _ => None,
                    }
                }
                find_frame(q)
            };
            let fallback_scope_compatible = |existing: &ResolvedRequirementSet| -> bool {
                if existing.cards.is_empty() {
                    return false;
                }
                let ex_scope = query_deck_scope_suffix(&existing.query);
                if req_scope == " (Extra Deck)" {
                    if ex_scope == " (Main Deck)" {
                        return false;
                    }
                    if let Some(frame_mask) = query_requires_specific_ed_frame(&req.query) {
                        existing.cards.iter().all(|c| {
                            CardType::from_bits_truncate(c.card_type_bits).intersects(frame_mask)
                        })
                    } else {
                        existing.cards.iter().all(|c| {
                            let ct = CardType::from_bits_truncate(c.card_type_bits);
                            ct.is_extra_deck() || ct.is_pendulum()
                        })
                    }
                } else if req_scope == " (Main Deck)" {
                    ex_scope != " (Extra Deck)"
                        && existing.cards.iter().all(|c| {
                            !CardType::from_bits_truncate(c.card_type_bits).is_extra_deck()
                        })
                } else {
                    true
                }
            };

            if !matches.is_empty() {
                if let Some(existing_same) = card_requirements
                    .iter()
                    .find(|existing| matches_existing_pool_or_self_excluded(existing))
                {
                    existing_same.clone()
                } else if let Some(arch_name) = extract_archetype_name(&req.query) {
                    let is_unconstrained_req =
                        is_unconstrained_archetype_query(&req.query, arch_name);
                    let is_bare_or_scoped_req = is_unconstrained_req
                        || is_bare_or_zone_scoped_archetype_query(&req.query, arch_name);
                    if let Some(existing_same_cards) = card_requirements
                        .iter()
                        .find(|existing| {
                            extract_archetype_name(&existing.query).is_some()
                                && same_card_ids(&existing.cards, &matches)
                        })
                        .or_else(|| {
                            if !is_bare_or_scoped_req {
                                return None;
                            }
                            let req_sc = extract_primary_archetype_setcode(&req.query);
                            let req_monster = query_is_monster_scoped(&req.query);
                            let req_bare_card = is_bare_card_or_main_deck_card_query(&req.query);
                            let same_arch = |existing: &ResolvedRequirementSet| {
                                !existing.cards.is_empty()
                                    && !existing_violates_req_exclusion(existing)
                                    && query_mentions_archetype_or_setcode(
                                        &existing.query,
                                        arch_name,
                                        req_sc,
                                    )
                            };
                            let cat_compat = |existing: &ResolvedRequirementSet| {
                                req_bare_card
                                    || query_is_monster_scoped(&existing.query) == req_monster
                            };
                            card_requirements
                                .iter()
                                .find(|existing| {
                                    same_arch(existing)
                                        && cat_compat(existing)
                                        && query_deck_scope_suffix(&existing.query) == req_scope
                                        && fallback_scope_compatible(existing)
                                })
                                .or_else(|| {
                                    if req_scope.is_empty() {
                                        return None;
                                    }
                                    card_requirements
                                        .iter()
                                        .find(|existing| {
                                            if !same_arch(existing) || !cat_compat(existing) {
                                                return false;
                                            }
                                            if req_scope == " (Extra Deck)" {
                                                existing.cards.iter().all(|c| {
                                                    CardType::from_bits_truncate(c.card_type_bits)
                                                        .is_extra_deck()
                                                }) && fallback_scope_compatible(existing)
                                            } else if req_scope == " (Main Deck)" {
                                                existing.cards.iter().all(|c| {
                                                    !CardType::from_bits_truncate(c.card_type_bits)
                                                        .is_extra_deck()
                                                })
                                            } else {
                                                false
                                            }
                                        })
                                        .or_else(|| {
                                            if req_scope == " (Extra Deck)" {
                                                card_requirements
                                                    .iter()
                                                    .find(|existing| {
                                                        same_arch(existing)
                                                            && cat_compat(existing)
                                                            && fallback_scope_compatible(existing)
                                                            && existing.cards.iter().all(|c| {
                                                                CardType::from_bits_truncate(
                                                                    c.card_type_bits,
                                                                )
                                                                .is_pendulum()
                                                            })
                                                    })
                                                    .or_else(|| {
                                                        card_requirements.iter().find(|existing| {
                                                            same_arch(existing)
                                                                && cat_compat(existing)
                                                                && query_deck_scope_suffix(
                                                                    &existing.query,
                                                                )
                                                                .is_empty()
                                                                && fallback_scope_compatible(
                                                                    existing,
                                                                )
                                                        })
                                                    })
                                            } else if req_scope == " (Main Deck)" {
                                                card_requirements.iter().find(|existing| {
                                                    same_arch(existing)
                                                        && cat_compat(existing)
                                                        && query_deck_scope_suffix(&existing.query)
                                                            .is_empty()
                                                        && existing.cards.iter().all(|c| {
                                                            !CardType::from_bits_truncate(
                                                                c.card_type_bits,
                                                            )
                                                            .is_extra_deck()
                                                        })
                                                })
                                            } else {
                                                None
                                            }
                                        })
                                })
                                .or_else(|| {
                                    if matches!(req.query, CardQuery::Except(..)) {
                                        return None;
                                    }
                                    card_requirements
                                        .iter()
                                        .find(|existing| {
                                            same_arch(existing)
                                                && fallback_scope_compatible(existing)
                                                && query_is_monster_scoped(&existing.query)
                                                    == req_monster
                                        })
                                        .or_else(|| {
                                            card_requirements.iter().find(|existing| {
                                                same_arch(existing)
                                                    && fallback_scope_compatible(existing)
                                                    && (!(!req_scope.is_empty() && req_monster)
                                                        || existing.cards.iter().all(|c| {
                                                            CardType::from_bits_truncate(
                                                                c.card_type_bits,
                                                            )
                                                            .is_monster()
                                                        }))
                                            })
                                        })
                                })
                        })
                    {
                        existing_same_cards.clone()
                    } else {
                        ResolvedRequirementSet {
                            label: req.label.clone(),
                            rule_note: req.rule_note.clone(),
                            query: req.query.clone(),
                            cards: matches,
                        }
                    }
                } else if let Some(existing_superset_race) = card_requirements
                    .iter()
                    .find(|existing| {
                        !existing.cards.is_empty()
                            && !existing_violates_req_exclusion(existing)
                            && query_deck_scope_suffix(&existing.query) == req_scope
                            && query_is_race_subset_of(
                                &req.query,
                                &existing.query,
                                current_card_id,
                                false,
                            )
                    })
                    .or_else(|| {
                        if !req_scope.is_empty() {
                            return None;
                        }
                        card_requirements.iter().find(|existing| {
                            !existing.cards.is_empty()
                                && !existing_violates_req_exclusion(existing)
                                && query_is_race_subset_of(
                                    &req.query,
                                    &existing.query,
                                    current_card_id,
                                    true,
                                )
                        })
                    })
                {
                    existing_superset_race.clone()
                } else {
                    ResolvedRequirementSet {
                        label: req.label.clone(),
                        rule_note: req.rule_note.clone(),
                        query: req.query.clone(),
                        cards: matches,
                    }
                }
            } else if let Some(existing_arch_fallback) = extract_archetype_name(&req.query)
                .and_then(|arch_name| {
                    let req_sc = extract_primary_archetype_setcode(&req.query);
                    let req_monster = query_is_monster_scoped(&req.query);
                    let same_arch = |existing: &ResolvedRequirementSet| {
                        !existing.cards.is_empty()
                            && !existing_violates_req_exclusion(existing)
                            && fallback_scope_compatible(existing)
                            && query_mentions_archetype_or_setcode(
                                &existing.query,
                                arch_name,
                                req_sc,
                            )
                    };
                    card_requirements
                        .iter()
                        .find(|existing| {
                            same_arch(existing)
                                && query_is_monster_scoped(&existing.query) == req_monster
                        })
                        .or_else(|| {
                            card_requirements
                                .iter()
                                .find(|existing| same_arch(existing))
                        })
                })
            {
                existing_arch_fallback.clone()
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

/// Resolves all archetypes that `card` belongs to and computes their default-sorted `CardSummary`
/// pools and direct-membership flags.
pub fn build_resolved_archetype_groups(
    card: &CardData,
    idx: &CardIndex,
) -> Vec<ResolvedArchetypeGroup> {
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
        let is_direct_member = arch
            .setcodes
            .iter()
            .any(|&sc| sc != 0 && packed_setcode_matches(card.setcode, sc))
            || arch.anchor_card_ids.binary_search(&card.id).is_ok()
            || arch.extra_mechanical_ids.binary_search(&card.id).is_ok()
            || contains_word_bounded_ignore_ascii_case(&card.name, &arch.name);
        sections.push(ResolvedArchetypeGroup {
            name: arch.name.clone(),
            primary_setcode: arch.primary_setcode,
            setcodes: arch.setcodes.clone(),
            is_direct_member,
            cards: member_cards,
        });
    }
    sections
}
