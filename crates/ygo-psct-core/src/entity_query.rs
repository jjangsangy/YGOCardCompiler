//! Entity-to-query binding, step-to-query matching, generic label-suffix inference,
//! and annotated-leaf suppression semantics.
//!
//! Pure-Rust compiler semantics consumed directly by UI/WASM renderers.

use crate::db::{is_negative_or_excluded_card_reference, is_restriction_self_reference, CardIndex};
use crate::query::{
    apply_zone_scope_and_dest_to_query, build_archetype_query, format_archetype_label,
    is_requirement_span_bound_to_non_deck_or_adjunct_with_role,
    query_deck_origin_contradicts_scope, query_is_archetype_exclusion,
    resolve_archetype_scoped_in_text, CardCategoryFilter, CardQuery, DeckZoneScope,
};
use crate::requirements::{query_mentions_archetype_or_setcode, ActiveRequirementQuery};
use crate::types::{AnnotatedSpan, EntitySpan, Span};

/// Builds the `ActiveRequirementQuery` corresponding to a selectable `EntitySpan`.
pub fn active_query_for_entity(entity: &EntitySpan) -> Option<ActiveRequirementQuery> {
    match entity {
        EntitySpan::PlainText | EntitySpan::QuickEffectMarker => None,
        EntitySpan::Card { id, name } => {
            if *id > 0 {
                Some(ActiveRequirementQuery {
                    label: format!("\"{}\"", name),
                    rule_note: format!(
                        "Specifically named card referenced in this card's text: \"{name}\"."
                    ),
                    query: CardQuery::NamedCard(*id),
                })
            } else {
                Some(ActiveRequirementQuery {
                    label: format!("\"{}\"", name),
                    rule_note: format!(
                        "Specifically named card referenced in this card's text: \"{name}\"."
                    ),
                    query: CardQuery::Archetype {
                        name: name.clone(),
                        setcode: None,
                    },
                })
            }
        }
        EntitySpan::Archetype {
            name,
            setcode,
            category_suffix,
        } => {
            let query = build_archetype_query(name, *setcode, category_suffix);
            let label = format_archetype_label(name, category_suffix);
            let rule_note = if setcode.is_some() {
                format!(
                    "Ruling Tip: Matches any card with \"{name}\" in its name (or treated as an \"{name}\" card). Saying '\"{name}\" monster' does not count as specifically mentioning the card \"{name}\"."
                )
            } else {
                format!("Cards matching \"{name}\" ({category_suffix}).")
            };
            Some(ActiveRequirementQuery {
                label,
                rule_note,
                query,
            })
        }
        EntitySpan::Token { .. } | EntitySpan::Counter { .. } => None,
        EntitySpan::Requirement { label, query } => Some(ActiveRequirementQuery {
            label: label.clone(),
            rule_note: "Cards that match this requirement.".to_string(),
            query: query.clone(),
        }),
    }
}

fn select_step_query_for_archetype_with_scope(
    sq: &CardQuery,
    arch_name: &str,
    target_setcode: Option<u16>,
    step_zone_scope: DeckZoneScope,
    step_is_cost_to_hand: bool,
) -> Option<CardQuery> {
    match sq {
        CardQuery::Or(branches) => branches
            .iter()
            .find(|b| {
                query_mentions_archetype_or_setcode(b, arch_name, target_setcode)
                    && !query_deck_origin_contradicts_scope(
                        b,
                        step_zone_scope,
                        step_is_cost_to_hand,
                    )
            })
            .cloned(),
        _ if query_mentions_archetype_or_setcode(sq, arch_name, target_setcode)
            && !query_deck_origin_contradicts_scope(sq, step_zone_scope, step_is_cost_to_hand) =>
        {
            Some(sq.clone())
        }
        _ => None,
    }
}

fn candidate_matches_requirement_leaf(
    b: &CardQuery,
    scoped_leaf: &CardQuery,
    leaf_query: &CardQuery,
) -> bool {
    if b == scoped_leaf || b == leaf_query {
        return true;
    }
    if let CardQuery::Except(base, ex) = b {
        if !query_is_archetype_exclusion(ex) {
            return candidate_matches_requirement_leaf(base, scoped_leaf, leaf_query);
        }
    }
    false
}

/// Selects the branch of a step's `CardQuery` matching `leaf_query` under `step_zone_scope`.
pub fn select_step_query_for_requirement(
    sq: &CardQuery,
    leaf_query: &CardQuery,
    step_zone_scope: DeckZoneScope,
    step_is_cost_to_hand: bool,
    index: Option<&CardIndex>,
) -> Option<CardQuery> {
    let scoped_leaf = apply_zone_scope_and_dest_to_query(
        leaf_query.clone(),
        step_zone_scope,
        step_is_cost_to_hand,
        index,
    );
    if !query_deck_origin_contradicts_scope(sq, step_zone_scope, step_is_cost_to_hand)
        && candidate_matches_requirement_leaf(sq, &scoped_leaf, leaf_query)
    {
        return Some(sq.clone());
    }
    match sq {
        CardQuery::Or(branches) => branches
            .iter()
            .find(|b| {
                !query_deck_origin_contradicts_scope(b, step_zone_scope, step_is_cost_to_hand)
                    && candidate_matches_requirement_leaf(b, &scoped_leaf, leaf_query)
            })
            .cloned(),
        _ => None,
    }
}

/// Infers a generic card-category suffix (`"monster"`, `"Spell"`, `"Trap"`, `"Spell/Trap"`)
/// from a `CardQuery`'s constraints when an archetype leaf only carried a bare `"card"` suffix.
pub fn infer_generic_label_suffix_from_query(q: &CardQuery) -> Option<&'static str> {
    match q {
        CardQuery::Category(cat) => match cat {
            CardCategoryFilter::MainDeckCard => None,
            CardCategoryFilter::SpellOrTrap => Some("Spell/Trap"),
            CardCategoryFilter::Spell
            | CardCategoryFilter::NormalSpell
            | CardCategoryFilter::QuickPlaySpell
            | CardCategoryFilter::ContinuousSpell
            | CardCategoryFilter::EquipSpell
            | CardCategoryFilter::FieldSpell
            | CardCategoryFilter::RitualSpell => Some("Spell"),
            CardCategoryFilter::Trap
            | CardCategoryFilter::NormalTrap
            | CardCategoryFilter::ContinuousTrap
            | CardCategoryFilter::CounterTrap => Some("Trap"),
            _ => Some("monster"),
        },
        CardQuery::LevelRankLink { .. }
        | CardQuery::Attribute(_)
        | CardQuery::Race(_)
        | CardQuery::Stat { .. } => Some("monster"),
        CardQuery::And(children) => children
            .iter()
            .find_map(infer_generic_label_suffix_from_query),
        CardQuery::Or(children) if !children.is_empty() => {
            let first = infer_generic_label_suffix_from_query(&children[0])?;
            children[1..]
                .iter()
                .all(|c| infer_generic_label_suffix_from_query(c) == Some(first))
                .then_some(first)
        }
        CardQuery::Except(base, _) => infer_generic_label_suffix_from_query(base),
        _ => None,
    }
}

/// Resolves the `ActiveRequirementQuery` for a selectable `EntitySpan` inside a `VisualStep`
/// (preserving `step_query` and `step_zone_scope` when `step.subject_label` stripped modifiers or zones).
pub fn active_query_for_entity_in_text_with_step_context(
    entity: &EntitySpan,
    raw_text: &str,
    span: Span,
    step_zone_scope: DeckZoneScope,
    step_query: Option<&CardQuery>,
    index: Option<&CardIndex>,
) -> Option<ActiveRequirementQuery> {
    active_query_for_entity_in_text_with_step_context_and_cost(
        entity,
        raw_text,
        span,
        step_zone_scope,
        false,
        step_query,
        index,
    )
}

/// Resolves the `ActiveRequirementQuery` for a selectable `EntitySpan` inside a `VisualStep`
/// with explicit cost-to-hand role context.
pub fn active_query_for_entity_in_text_with_step_context_and_cost(
    entity: &EntitySpan,
    raw_text: &str,
    span: Span,
    step_zone_scope: DeckZoneScope,
    step_is_cost_to_hand: bool,
    step_query: Option<&CardQuery>,
    index: Option<&CardIndex>,
) -> Option<ActiveRequirementQuery> {
    if step_zone_scope == DeckZoneScope::Any && !step_is_cost_to_hand && step_query.is_none() {
        return active_query_for_entity_in_text(entity, raw_text, span, index);
    }

    match entity {
        EntitySpan::Card { name, .. } => {
            if let Some(matched_sq) = step_query.and_then(|sq| {
                select_step_query_for_archetype_with_scope(
                    sq,
                    name,
                    None,
                    step_zone_scope,
                    step_is_cost_to_hand,
                )
            }) {
                let scoped_q = apply_zone_scope_and_dest_to_query(
                    matched_sq,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                );
                let suffix = infer_generic_label_suffix_from_query(&scoped_q).unwrap_or("card");
                return Some(ActiveRequirementQuery {
                    label: format_archetype_label(name, suffix),
                    rule_note: format!(
                        "Archetype match. Does NOT count as specifically mentioning the card \"{name}\"."
                    ),
                    query: scoped_q,
                });
            }
            active_query_for_entity_in_text(entity, raw_text, span, index)
        }
        EntitySpan::Archetype {
            name,
            setcode,
            category_suffix,
        } => {
            let is_generic_suffix = category_suffix.is_empty()
                || category_suffix.eq_ignore_ascii_case("card")
                || category_suffix.eq_ignore_ascii_case("cards");
            let mut active = active_query_for_entity(entity)?;
            if let Some((scoped_lbl, scoped_q)) = resolve_archetype_scoped_in_text(
                raw_text,
                span,
                name,
                *setcode,
                category_suffix,
                index,
            ) {
                active.label = scoped_lbl;
                active.query = scoped_q;
            }
            if let Some(matched_sq) = step_query.and_then(|sq| {
                select_step_query_for_archetype_with_scope(
                    sq,
                    name,
                    *setcode,
                    step_zone_scope,
                    step_is_cost_to_hand,
                )
            }) {
                active.query = apply_zone_scope_and_dest_to_query(
                    matched_sq,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                );
            } else if step_query
                .is_none_or(|sq| query_mentions_archetype_or_setcode(sq, name, *setcode))
                && !is_requirement_span_bound_to_non_deck_or_adjunct_with_role(
                    raw_text,
                    span,
                    step_is_cost_to_hand,
                )
                && !query_deck_origin_contradicts_scope(
                    &active.query,
                    step_zone_scope,
                    step_is_cost_to_hand,
                )
            {
                active.query = apply_zone_scope_and_dest_to_query(
                    active.query,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                );
            }
            if is_generic_suffix && active.label == format_archetype_label(name, category_suffix) {
                if let Some(inferred_suffix) = infer_generic_label_suffix_from_query(&active.query)
                {
                    active.label = format_archetype_label(name, inferred_suffix);
                }
            }
            Some(active)
        }
        EntitySpan::Requirement { .. } => {
            let mut active = active_query_for_entity(entity)?;
            if let Some(matched_sq) = step_query.and_then(|sq| {
                select_step_query_for_requirement(
                    sq,
                    &active.query,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                )
            }) {
                active.query = apply_zone_scope_and_dest_to_query(
                    matched_sq,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                );
            } else if step_query.is_none()
                && !is_requirement_span_bound_to_non_deck_or_adjunct_with_role(
                    raw_text,
                    span,
                    step_is_cost_to_hand,
                )
                && !query_deck_origin_contradicts_scope(
                    &active.query,
                    step_zone_scope,
                    step_is_cost_to_hand,
                )
            {
                active.query = apply_zone_scope_and_dest_to_query(
                    active.query,
                    step_zone_scope,
                    step_is_cost_to_hand,
                    index,
                );
            }
            Some(active)
        }
        _ => active_query_for_entity_in_text(entity, raw_text, span, index),
    }
}

/// Resolves the `ActiveRequirementQuery` for a selectable `EntitySpan` at `span` in `raw_text`,
/// preserving compound modifiers, `DeckZoneScope` (`MainDeckMonster` / `ExtraDeckMonster`), and
/// same-card scope disambiguation suffixes (`" (Main Deck)"` / `" (Extra Deck)"`).
pub fn active_query_for_entity_in_text(
    entity: &EntitySpan,
    raw_text: &str,
    span: Span,
    index: Option<&CardIndex>,
) -> Option<ActiveRequirementQuery> {
    let mut active = active_query_for_entity(entity)?;
    if let EntitySpan::Archetype {
        name,
        setcode,
        category_suffix,
    } = entity
    {
        if let Some((scoped_label, scoped_query)) =
            resolve_archetype_scoped_in_text(raw_text, span, name, *setcode, category_suffix, index)
        {
            active.label = scoped_label;
            active.query = scoped_query;
        }
    }
    Some(active)
}

/// Determines whether an annotated card/archetype leaf should be rendered as plain text
/// rather than an interactive entity pill (e.g. excluded references or restriction self-references).
pub fn is_leaf_suppressed_ref(
    raw_text: &str,
    leaf: &AnnotatedSpan,
    card_id: u32,
    card_name: &str,
) -> bool {
    let is_self = match &leaf.entity {
        EntitySpan::Card { id, name } => {
            (card_id != 0 && *id == card_id)
                || (!card_name.is_empty() && name.eq_ignore_ascii_case(card_name))
                || (card_id == 0 && card_name.is_empty())
        }
        EntitySpan::Archetype { name, .. } => {
            (!card_name.is_empty() && name.eq_ignore_ascii_case(card_name))
                || (card_id == 0 && card_name.is_empty())
        }
        _ => false,
    };
    matches!(
        leaf.entity,
        EntitySpan::Card { .. } | EntitySpan::Archetype { .. }
    ) && (is_negative_or_excluded_card_reference(raw_text, leaf.span)
        || (is_self && is_restriction_self_reference(raw_text, leaf.span)))
}
