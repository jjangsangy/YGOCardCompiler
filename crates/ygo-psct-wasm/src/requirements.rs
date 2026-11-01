use crate::components::requirement_drawer::format_friendly_group_title;
use serde::Serialize;
use std::collections::HashSet;
use ygo_psct_core::db::{
    is_negative_or_excluded_card_reference, is_restriction_self_reference, CardIndex,
};
use ygo_psct_core::query::{
    build_archetype_query, contains_ignore_ascii_case, decompose_composite_subtype_race_archetype,
    extract_queries_from_clause_with_anchor_info, format_archetype_label,
    is_archetype_span_constrained_or_disjunctive, CardCategoryFilter, CardQuery, CardSearchFilter,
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
    pub scale: Option<u8>,
    pub atk: i32,
    pub def: i32,
    pub setcode: u64,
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
            scale: if c.card_type.is_pendulum() {
                Some(c.left_scale())
            } else {
                None
            },
            atk: c.atk,
            def: c.def,
            setcode: c.setcode,
            art: c.art,
        }
    }
}

impl CardSummary {
    #[inline]
    pub fn has_setcode(&self, target: u16) -> bool {
        if target == 0 {
            return false;
        }
        let target_base = target & 0x0FFF;
        let target_sub = target & 0xF000;
        let mut raw = self.setcode;
        for _ in 0..4 {
            let part = (raw & 0xFFFF) as u16;
            if part != 0 {
                let part_base = part & 0x0FFF;
                let part_sub = part & 0xF000;
                if part_base == target_base && (part_sub & target_sub) == target_sub {
                    return true;
                }
            }
            raw >>= 16;
        }
        false
    }

    #[inline]
    pub fn matches_filter(&self, filter: &CardSearchFilter, index: Option<&CardIndex>) -> bool {
        if !filter.matches_full(
            self.card_type_bits,
            self.race_bits,
            self.attribute_bits,
            self.level,
            self.scale,
            self.atk,
            self.def,
        ) {
            return false;
        }
        if let Some(ref arch_raw) = filter.archetype {
            let arch = arch_raw.trim();
            if !arch.is_empty() {
                if let Some(idx) = index {
                    let alt_codes = idx.lookup_all_archetype_setcodes(arch);
                    if alt_codes.iter().any(|&c| c != 0) {
                        return alt_codes.iter().any(|&c| c != 0 && self.has_setcode(c));
                    }
                    if let Some(code) = idx.lookup_archetype_setcode(arch) {
                        if code != 0 {
                            return self.has_setcode(code);
                        }
                    }
                }
                return contains_ignore_ascii_case(&self.name, arch);
            }
        }
        true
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

pub fn is_unconstrained_archetype_query(q: &CardQuery, target_name: &str) -> bool {
    match q {
        CardQuery::Archetype { name, .. } => name.eq_ignore_ascii_case(target_name),
        CardQuery::And(children) => {
            let has_arch = children.iter().any(|c| {
                matches!(c, CardQuery::Archetype { name, .. } if name.eq_ignore_ascii_case(target_name))
            });
            let only_arch_and_cat = children.iter().all(|c| {
                matches!(c, CardQuery::Archetype { .. } | CardQuery::Category(_))
                    || matches!(c, CardQuery::Or(cats) if cats.iter().all(|inner| matches!(inner, CardQuery::Category(_))))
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

pub fn query_has_specific_anchor(q: &CardQuery) -> bool {
    match q {
        CardQuery::Archetype { .. }
        | CardQuery::MentionsCard(_)
        | CardQuery::NamedCard(_)
        | CardQuery::LevelRankLink { .. }
        | CardQuery::Attribute(_)
        | CardQuery::Race(_)
        | CardQuery::Stat { .. } => true,
        CardQuery::Category(cat) => matches!(
            cat,
            CardCategoryFilter::RitualMonster
                | CardCategoryFilter::PendulumMonster
                | CardCategoryFilter::NormalMonster
                | CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster
                | CardCategoryFilter::Tuner
                | CardCategoryFilter::GeminiMonster
                | CardCategoryFilter::SpiritMonster
                | CardCategoryFilter::UnionMonster
                | CardCategoryFilter::FlipMonster
                | CardCategoryFilter::ToonMonster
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
            children.iter().any(query_has_specific_anchor)
        }
        CardQuery::Except(base, excluded) => {
            query_has_specific_anchor(base)
                || (!matches!(
                    excluded.as_ref(),
                    CardQuery::Category(CardCategoryFilter::Tuner)
                ) && (query_has_specific_anchor(excluded)
                    || matches!(
                        excluded.as_ref(),
                        CardQuery::Category(CardCategoryFilter::EffectMonster)
                    )))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn record_clause_queries(
    clause_text: &str,
    sentence_prefix: &str,
    prefix: &str,
    rule_note: &str,
    exclude_card_id: u32,
    allow_generic: bool,
    index: &CardIndex,
    seen_named_card_ids: &HashSet<u32>,
    seen_labels: &mut HashSet<String>,
    seen_queries: &mut Vec<CardQuery>,
    out: &mut Vec<ResolvedRequirementSet>,
) {
    for (label, query, is_anchored) in
        extract_queries_from_clause_with_anchor_info(clause_text, sentence_prefix, index)
    {
        if !allow_generic && !is_anchored && !query_has_specific_anchor(&query) {
            continue;
        }
        let full_label = format!("{prefix}: {label}");
        let friendly = format_friendly_group_title(&label);
        if let CardQuery::Except(base, excluded) = &query {
            let can_upgrade = match excluded.as_ref() {
                CardQuery::NamedCard(id) => *id == exclude_card_id,
                _ => true,
            };
            if can_upgrade {
                if let Some(existing) = out.iter_mut().find(|r| {
                    r.query == **base && format_friendly_group_title(&r.label) == friendly
                }) {
                    if !matches!(existing.query, CardQuery::Except(..)) {
                        let refined_matches: Vec<CardSummary> = index
                            .evaluate_query(&query)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                        if !refined_matches.is_empty() {
                            existing.query = query.clone();
                            existing.cards = refined_matches;
                            seen_queries.push(query);
                        }
                        continue;
                    }
                }
            }
        }
        if !seen_queries.contains(&query)
            && !seen_labels.contains(&label)
            && !seen_labels.contains(&friendly)
            && seen_labels.insert(full_label.clone())
        {
            let mut matches: Vec<CardSummary> = index
                .evaluate_query(&query)
                .into_iter()
                .map(CardSummary::from)
                .collect();
            if matches.is_empty() {
                if let Some(name) = extract_text_fallback_name(&query) {
                    if index.lookup_card_id_by_name(name).is_none() {
                        matches = index
                            .find_cards_with_desc_substring(name, exclude_card_id)
                            .into_iter()
                            .filter(|c| matches_non_archetype_constraints(c, &query, index))
                            .map(CardSummary::from)
                            .collect();
                    }
                }
            }
            if extract_text_fallback_name(&query).is_some()
                && !matches.is_empty()
                && matches.iter().all(|m| seen_named_card_ids.contains(&m.id))
            {
                seen_labels.remove(&full_label);
                continue;
            }
            if matches.is_empty() {
                seen_labels.remove(&full_label);
                continue;
            }
            if is_redundant_archetype_group(&query, &matches, out) {
                seen_labels.remove(&full_label);
                seen_queries.push(query);
                continue;
            }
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

    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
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
                        if cid != card.id {
                            let arch_matches = index.evaluate_query(&CardQuery::Archetype {
                                name: name.clone(),
                                setcode: None,
                            });
                            if arch_matches.len() == 1 && arch_matches[0].id == cid {
                                if let Some(target_card) = index.get_card(cid) {
                                    if seen_named_card_ids.insert(target_card.id) {
                                        named_cards.push(CardSummary::from(target_card));
                                    }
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
    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
        if let Block::NumberedEffect {
            sentences, bullets, ..
        } = block
        {
            let bullet_intro_prefix = sentences
                .last()
                .map(|s| s.span.slice(&doc.raw_text))
                .unwrap_or("");
            for (is_bullet, sent) in sentences
                .iter()
                .map(|s| (false, s))
                .chain(bullets.iter().map(|b| (true, &b.sentence)))
            {
                let intro_ctx = if is_bullet { bullet_intro_prefix } else { "" };
                if let Some(cost) = &sent.cost_or_target {
                    record_clause_queries(
                        cost.span.slice(&doc.raw_text),
                        intro_ctx,
                        "Cost/Target Filter",
                        "Evaluated via composable CardQuery AST on Cost/Target clause (`;`).",
                        card.id,
                        false,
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
                        "Evaluated via composable CardQuery AST on Resolution sub-clause (enforces category, stat, MentionsCard, and Except rules).",
                        card.id,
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
    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
        match block {
            Block::NumberedEffect {
                sentences, bullets, ..
            } => {
                for sent in sentences.iter().chain(bullets.iter().map(|b| &b.sentence)) {
                    if let Some(cond) = &sent.condition {
                        record_clause_queries(
                            cond.span.slice(&doc.raw_text),
                            "",
                            "Condition Filter",
                            "Evaluated via composable CardQuery AST on Condition clause (`:`).",
                            card.id,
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
                    "Evaluated via composable CardQuery AST on Extra Deck material line.",
                    card.id,
                    true,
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
                    "Evaluated via composable CardQuery AST on Summon Condition / Procedure.",
                    card.id,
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
                    "Evaluated via composable CardQuery AST on Condition / Restriction clause.",
                    card.id,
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

    // 4. Collect remaining Archetype entity groups
    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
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
                                let comp_matches: Vec<CardSummary> = index
                                    .evaluate_query(&comp_query)
                                    .into_iter()
                                    .map(CardSummary::from)
                                    .collect();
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

                let label = format_archetype_label(name, category_suffix);
                let friendly = format_friendly_group_title(&label);
                let query = build_archetype_query(name, *setcode, category_suffix);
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
                if is_archetype_span_constrained_or_disjunctive(
                    &doc.raw_text,
                    ann.span,
                    name,
                    category_suffix,
                    index,
                ) && seen_queries
                    .iter()
                    .any(|q| query_references_archetype(q, name))
                {
                    emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
                    continue;
                }
                if !seen_queries.contains(&query)
                    && !seen_labels.contains(&label)
                    && !seen_labels.contains(&friendly)
                {
                    let mut matches: Vec<CardSummary> = index
                        .evaluate_query(&query)
                        .into_iter()
                        .map(CardSummary::from)
                        .collect();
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
                emit_composite_subtype_race(&mut out, &mut seen_labels, &mut seen_queries);
            }
        }
    }

    // 5. Ensure any remaining `EntitySpan::Requirement` spans annotated in the card text are present
    for block in doc.pendulum_blocks.iter().chain(doc.monster_blocks.iter()) {
        let mut block_entities = Vec::new();
        block.collect_entities(&mut block_entities);
        for ann in block_entities {
            if let EntitySpan::Requirement { label, query } = &ann.entity {
                if matches!(query, CardQuery::Category(_)) || !query_has_specific_anchor(query) {
                    continue;
                }
                let friendly = format_friendly_group_title(label);
                let full_label = format!("Requirement Filter: {label}");
                if !seen_queries.contains(query)
                    && !seen_labels.contains(label)
                    && !seen_labels.contains(&friendly)
                    && !seen_labels.contains(&full_label)
                {
                    let matches: Vec<CardSummary> = index
                        .evaluate_query(query)
                        .into_iter()
                        .map(CardSummary::from)
                        .collect();
                    if !matches.is_empty() {
                        seen_labels.insert(label.clone());
                        seen_labels.insert(friendly);
                        seen_labels.insert(full_label.clone());
                        seen_queries.push(query.clone());
                        out.push(ResolvedRequirementSet {
                            label: full_label,
                            rule_note:
                                "Evaluated via composable CardQuery AST on card text requirement."
                                    .to_string(),
                            query: query.clone(),
                            cards: matches,
                        });
                    }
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
    use ygo_psct_core::query::CorpusCategoryFilter;
    use ygo_psct_core::types::{Attribute, CardType, Race};

    #[test]
    fn card_summary_filter_state_transitions_prevent_invalid_combinations() {
        let index = CardIndex::builtin_demo_index();
        let summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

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
            .filter(|c| c.matches_filter(&filter, Some(&index)))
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
            .filter(|c| c.matches_filter(&filter, Some(&index)))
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
            .filter(|c| c.matches_filter(&st_transition, Some(&index)))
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
