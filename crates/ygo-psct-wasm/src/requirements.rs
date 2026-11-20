use crate::components::requirement_drawer::format_friendly_group_title;
use serde::Serialize;
use std::collections::HashSet;
pub use ygo_psct_core::db::CardSummary;
use ygo_psct_core::db::{
    is_negative_or_excluded_card_reference, is_restriction_self_reference, CardIndex,
};
use ygo_psct_core::query::{
    build_archetype_query, compare_sortable_cards, contains_ignore_ascii_case,
    decompose_composite_subtype_race_archetype, format_archetype_label, ArchetypeSpanResolution,
    CardCategoryFilter, CardQuery, CardSortField, PrecomputedArchetypeClauses, SortDirection,
};
use ygo_psct_core::types::{Block, CardData, CardDocument, EntitySpan};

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
        static SUMMARY_CACHE: std::sync::OnceLock<
            std::sync::Mutex<std::collections::HashMap<CacheKey, Vec<CardSummary>>>,
        > = std::sync::OnceLock::new();
        let pop_sig = index.card_sort_metrics_with_rank(index.cards()[0].id).0;
        let key: CacheKey = (
            index.cards().as_ptr() as usize,
            index.cards().len(),
            pop_sig,
            query.clone(),
        );
        let cache =
            SUMMARY_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRequirementSet {
    pub label: String,
    pub rule_note: String,
    pub query: CardQuery,
    pub cards: Vec<CardSummary>,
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
        let same_cards = existing.cards.len() == matches.len()
            && existing
                .cards
                .iter()
                .zip(matches.iter())
                .all(|(a, b)| a.id == b.id);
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
pub(crate) fn same_card_ids(a: &[CardSummary], b: &[CardSummary]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.id == y.id)
}

pub(crate) fn same_card_ids_without_excluded(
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
    ygo_psct_core::query::query_has_specific_anchor(q)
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
    for (mut label, query, is_anchored, scope) in
        ygo_psct_core::query::extract_queries_from_clause_with_scope_and_role(
            clause_text,
            sentence_prefix,
            is_cost_clause,
            index,
        )
    {
        if ygo_psct_core::query::query_deck_origin_contradicts_scope(&query, scope, is_cost_clause)
        {
            continue;
        }
        if matches!(query, CardQuery::Category(_)) && !is_anchored {
            continue;
        }
        if matches!(
            &query,
            CardQuery::Except(_, ex) if ygo_psct_core::query::query_is_archetype_exclusion(ex)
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
            let bullet_intro_prefix = ygo_psct_core::query::select_bullet_intro_sentence(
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
                    CardQuery::Except(base, ex)
                        if !ygo_psct_core::query::query_is_archetype_exclusion(ex) =>
                    {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::query::{CardSearchFilter, CorpusCategoryFilter};
    use ygo_psct_core::types::{Attribute, CardType, Race};

    #[test]
    fn card_summary_filter_state_transitions_prevent_invalid_combinations() {
        let index = CardIndex::cached_corpus_index();
        const SAMPLE_IDS: &[u32] = &[
            46986414, // Dark Magician (Normal Monster, DARK)
            38033121, // Dark Magician Girl (Effect Monster, DARK)
            23020408, // Soul Servant (Quick-Play Spell)
            43898403, // Twin Twisters (Quick-Play Spell)
            47222536, // Dark Magical Circle (Continuous Spell)
            1784686,  // The Eye of Timaeus (Normal Spell)
            92714517, // Big Welcome Labrynth (Normal Trap)
            41420027, // Solemn Judgment (Counter Trap)
            84013237, // Number 39: Utopia (Xyz)
            76794549, // Astrograph Sorcerer (Pendulum)
            86066372, // Accesscode Talker (Link)
            44508094, // Stardust Dragon (Synchro)
            37818794, // Red-Eyes Dark Dragoon (Fusion)
            14558127, // Ash Blossom (Tuner)
        ];
        let summaries: Vec<CardSummary> = SAMPLE_IDS
            .iter()
            .filter_map(|&id| index.get_card(id))
            .map(CardSummary::from)
            .collect();

        // 1. Selecting Spells clears Trap subtypes and Monster-only facets
        let mut filter = CardSearchFilter::default();
        filter.toggle_attribute(Attribute::DARK);
        filter.set_race(Some(Race::SPELLCASTER));
        filter.toggle_card_type(CardType::SYNCHRO);
        filter.set_level_rank_link(Some(7));
        filter.set_scale(Some(4));
        filter.set_min_atk(Some(2000));
        filter.set_max_atk(Some(3000));
        filter.set_min_def(Some(1500));
        filter.set_max_def(Some(2500));
        filter
            .sub_categories
            .push(CardCategoryFilter::ContinuousTrap);
        filter
            .sub_categories
            .push(CardCategoryFilter::QuickPlaySpell);
        filter.sanitize_for_category(CorpusCategoryFilter::Spell);

        assert_eq!(filter.category, CorpusCategoryFilter::Spell);
        assert!(!filter.has_monster_facets());
        assert_eq!(
            filter.sub_categories,
            vec![CardCategoryFilter::QuickPlaySpell]
        );
        let spell_matches: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&filter, Some(index)))
            .collect();
        assert!(!spell_matches.is_empty());
        assert!(spell_matches
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_spell()));

        // 2. Selecting Traps clears Spell subtypes and Monster-only facets
        filter.toggle_attribute(Attribute::DARK);
        filter.sub_categories.push(CardCategoryFilter::NormalSpell);
        filter.sub_categories.push(CardCategoryFilter::CounterTrap);
        filter.sanitize_for_category(CorpusCategoryFilter::Trap);

        assert_eq!(filter.category, CorpusCategoryFilter::Trap);
        assert!(!filter.has_monster_facets());
        assert_eq!(filter.sub_categories, vec![CardCategoryFilter::CounterTrap]);
        let trap_matches: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&filter, Some(index)))
            .collect();
        assert!(!trap_matches.is_empty());
        assert!(trap_matches
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_trap()));

        // 3. Selecting a Spell subtype transitions category to Spells and clears Trap/Monster facets
        let mut st_transition = CardSearchFilter::default();
        st_transition.toggle_attribute(Attribute::DARK);
        st_transition.toggle_sub_category(CardCategoryFilter::NormalSpell);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Spell);
        assert!(!st_transition.has_monster_facets());
        assert_eq!(
            st_transition.sub_categories,
            vec![CardCategoryFilter::NormalSpell]
        );

        // 4. Selecting a Trap subtype transitions category to Traps and clears Spell/Monster facets
        st_transition.toggle_sub_category(CardCategoryFilter::ContinuousTrap);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Trap);
        assert!(!st_transition.has_monster_facets());
        assert_eq!(
            st_transition.sub_categories,
            vec![CardCategoryFilter::ContinuousTrap]
        );

        // 5. Selecting any Monster-only facet clears Spell/Trap subtypes and transitions category to Monsters
        st_transition.toggle_attribute(Attribute::DARK);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Monster);
        assert!(st_transition.sub_categories.is_empty());
        let dark_monsters: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&st_transition, Some(index)))
            .collect();
        assert!(!dark_monsters.is_empty());
        assert!(dark_monsters.iter().all(|c| {
            CardType::from_bits_truncate(c.card_type_bits).is_monster()
                && Attribute::from_bits_truncate(c.attribute_bits).contains(Attribute::DARK)
        }));

        // 6. PoolCapabilities scopes drawer sections so dead categories and impossible facets are hidden
        let spell_trap_only: Vec<CardSummary> = summaries
            .iter()
            .filter(|c| !CardType::from_bits_truncate(c.card_type_bits).is_monster())
            .cloned()
            .collect();
        let st_caps =
            crate::components::filter_panel::PoolCapabilities::from_summaries(&spell_trap_only);
        assert!(!st_caps.has_monsters);
        assert!(!st_caps.has_extra_deck);
        assert!(!st_caps.supports_category(CorpusCategoryFilter::Monster));
        assert!(!st_caps.supports_category(CorpusCategoryFilter::ExtraDeck));
        assert!(st_caps.supports_category(CorpusCategoryFilter::Spell));
        assert!(st_caps.supports_category(CorpusCategoryFilter::Trap));

        let single_normal_monster: Vec<CardSummary> = summaries
            .iter()
            .filter(|c| c.name == "Dark Magician")
            .cloned()
            .collect();
        let dm_caps = crate::components::filter_panel::PoolCapabilities::from_summaries(
            &single_normal_monster,
        );
        assert!(dm_caps.is_monster_only_pool());
        assert!(!dm_caps.has_multiple_categories());
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::Spell));
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::Trap));
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::ExtraDeck));
    }
}
