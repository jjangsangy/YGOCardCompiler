use serde::Serialize;
use std::collections::HashSet;
use ygo_psct_core::db::{is_restriction_self_reference, CardIndex};
use ygo_psct_core::query::{
    build_archetype_query, extract_queries_from_clause, format_archetype_label, CardQuery,
};
use ygo_psct_core::types::{ArtPointer, Block, CardData, CardDocument, EntitySpan};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedRequirementSet {
    pub label: String,
    pub rule_note: String,
    pub query: CardQuery,
    pub cards: Vec<CardSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardSummary {
    pub id: u32,
    pub name: String,
    pub card_type_bits: u32,
    pub attribute_bits: u32,
    pub race_bits: u64,
    pub level: u8,
    pub atk: i32,
    pub def: i32,
    pub art: Option<ArtPointer>,
}

impl From<&CardData> for CardSummary {
    fn from(c: &CardData) -> Self {
        Self {
            id: c.id,
            name: c.name.clone(),
            card_type_bits: c.card_type.bits(),
            attribute_bits: c.attribute.bits(),
            race_bits: c.race.bits(),
            level: c.level_or_rank(),
            atk: c.atk,
            def: c.def,
            art: c.art,
        }
    }
}

fn collect_query_mentioned_ids(query: &CardQuery, out: &mut HashSet<u32>) {
    match query {
        CardQuery::MentionsCard(id) => {
            out.insert(*id);
        }
        CardQuery::And(items) | CardQuery::Or(items) => {
            for item in items {
                collect_query_mentioned_ids(item, out);
            }
        }
        CardQuery::Except(base, _) => {
            collect_query_mentioned_ids(base, out);
        }
        _ => {}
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

#[allow(clippy::too_many_arguments)]
fn record_clause_queries(
    clause_text: &str,
    prefix: &str,
    rule_note: &str,
    exclude_card_id: u32,
    index: &CardIndex,
    seen_labels: &mut HashSet<String>,
    seen_queries: &mut Vec<CardQuery>,
    clause_mentioned_ids: &mut HashSet<u32>,
    out: &mut Vec<ResolvedRequirementSet>,
) {
    for (label, query) in extract_queries_from_clause(clause_text, index) {
        let full_label = format!("{prefix}: {label}");
        if !seen_queries.contains(&query)
            && !seen_labels.contains(&label)
            && seen_labels.insert(full_label.clone())
        {
            seen_labels.insert(label);
            collect_query_mentioned_ids(&query, clause_mentioned_ids);
            seen_queries.push(query.clone());
            if let CardQuery::Except(base, _) = &query {
                seen_queries.push((**base).clone());
            }
            let mut matches: Vec<CardSummary> = index
                .evaluate_query(&query)
                .into_iter()
                .map(CardSummary::from)
                .collect();
            if matches.is_empty() {
                if let Some(name) = extract_text_fallback_name(&query) {
                    matches = index
                        .find_cards_with_desc_substring(name, exclude_card_id)
                        .into_iter()
                        .map(CardSummary::from)
                        .collect();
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
    let mut clause_mentioned_ids = HashSet::new();
    let own_canonical_id = card.canonical_id();

    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
        if let Block::NumberedEffect {
            sentences, bullets, ..
        } = block
        {
            for sent in sentences.iter().chain(bullets.iter().map(|b| &b.sentence)) {
                if let Some(cost) = &sent.cost_or_target {
                    record_clause_queries(
                        cost.span.slice(&doc.raw_text),
                        "Cost/Target Filter",
                        "Evaluated via composable CardQuery AST on Cost/Target clause (`;`).",
                        card.id,
                        index,
                        &mut seen_labels,
                        &mut seen_queries,
                        &mut clause_mentioned_ids,
                        &mut out,
                    );
                }
                for sub in &sent.resolution.sub_clauses {
                    record_clause_queries(
                        sub.span.slice(&doc.raw_text),
                        "Resolution Filter",
                        "Evaluated via composable CardQuery AST on Resolution sub-clause (enforces category, stat, MentionsCard, and Except rules).",
                        card.id,
                        index,
                        &mut seen_labels,
                        &mut seen_queries,
                        &mut clause_mentioned_ids,
                        &mut out,
                    );
                }
            }
        }
    }

    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
        if matches!(block, Block::RestrictionBlock { .. }) {
            continue;
        }
        let mut block_entities = Vec::new();
        block.collect_entities(&mut block_entities);
        for ann in block_entities {
            match &ann.entity {
                EntitySpan::Card { id, name } => {
                    if (*id == own_canonical_id || name.eq_ignore_ascii_case(&card.name))
                        && is_restriction_self_reference(&doc.raw_text, ann.span)
                    {
                        continue;
                    }
                    if *id != 0 {
                        if clause_mentioned_ids.contains(id) {
                            continue;
                        }
                        let label = format!("Cards mentioning \"{}\"", name);
                        let query = CardQuery::MentionsCard(*id);
                        if !seen_queries.contains(&query) && seen_labels.insert(label.clone()) {
                            seen_queries.push(query.clone());
                            let matches: Vec<CardSummary> = index
                                .evaluate_query(&query)
                                .into_iter()
                                .map(CardSummary::from)
                                .collect();
                            out.push(ResolvedRequirementSet {
                                label,
                                rule_note: format!(
                                    "Matches cards with EntitySpan::Card({id}). Excludes archetype-only references like '\"{name}\" monster' (The Eye of Timaeus ruling)."
                                ),
                                query,
                                cards: matches,
                            });
                        }
                    } else {
                        let label = format!("Cards mentioning \"{}\"", name);
                        let query = CardQuery::Archetype {
                            name: name.clone(),
                            setcode: None,
                        };
                        if !seen_queries.contains(&query) && seen_labels.insert(label.clone()) {
                            seen_queries.push(query.clone());
                            let mut matches: Vec<CardSummary> = index
                                .evaluate_query(&query)
                                .into_iter()
                                .map(CardSummary::from)
                                .collect();
                            if matches.is_empty() {
                                matches = index
                                    .find_cards_with_desc_substring(name, card.id)
                                    .into_iter()
                                    .map(CardSummary::from)
                                    .collect();
                            }
                            out.push(ResolvedRequirementSet {
                                label,
                                rule_note: format!(
                                    "Ruling Tip: Matches cards whose name or effect text mentions \"{name}\"."
                                ),
                                query,
                                cards: matches,
                            });
                        }
                    }
                }
                EntitySpan::Archetype {
                    name,
                    setcode,
                    category_suffix,
                } => {
                    let label = format_archetype_label(name, category_suffix);
                    let query = build_archetype_query(name, *setcode, category_suffix);
                    if !seen_queries.contains(&query) && seen_labels.insert(label.clone()) {
                        seen_queries.push(query.clone());
                        let mut matches: Vec<CardSummary> = index
                            .evaluate_query(&query)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                        if matches.is_empty() && setcode.is_none() {
                            matches = index
                                .find_cards_with_desc_substring(name, card.id)
                                .into_iter()
                                .map(CardSummary::from)
                                .collect();
                        }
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
                EntitySpan::Counter { name } => {
                    let label = format!("Cards that use \"{}\"", name);
                    if seen_labels.insert(label.clone()) {
                        let matches: Vec<CardSummary> = index
                            .find_cards_with_desc_substring(name, card.id)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                        out.push(ResolvedRequirementSet {
                            label,
                            rule_note: format!(
                                "Ruling Tip: \"{name}\" is placed on face-up cards on the field. Below are cards whose effect text uses \"{name}\"."
                            ),
                            query: CardQuery::Archetype {
                                name: name.clone(),
                                setcode: None,
                            },
                            cards: matches,
                        });
                    }
                }
                EntitySpan::Token { name } => {
                    let label = format!("Cards that summon \"{}\"", name);
                    if seen_labels.insert(label.clone()) {
                        let matches: Vec<CardSummary> = index
                            .find_cards_with_desc_substring(name, card.id)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                        out.push(ResolvedRequirementSet {
                            label,
                            rule_note: format!(
                                "Ruling Tip: Tokens are Special Summoned onto the field by card effects and do not go in the Main or Extra Deck. Below are cards whose effect text mentions \"{name}\"."
                            ),
                            query: CardQuery::Archetype {
                                name: name.clone(),
                                setcode: None,
                            },
                            cards: matches,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    out
}
