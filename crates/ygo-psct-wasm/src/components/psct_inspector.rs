use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, HoveredCardState,
};
use crate::components::duel_board::{
    apply_effect_entry_stop_to_signals, bump_selection_version, resolve_effect_entry_selection,
    CachedBoardMeta, PassiveBulletSelection,
};
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::svg_card::ocg_circled_number;
use ygo_psct_core::types::{
    AnnotatedSpan, Block, CardData, CardDocument, ConjunctionKind, EntitySpan, ParsedSentence,
    RestrictionKind, Span,
};
use ygo_psct_core::visualizer::{ScheduledPhaseSpec, VisualStep};

#[derive(Clone, PartialEq)]
pub struct IndexedSentence {
    pub sentence: ParsedSentence,
    pub cond_range: Option<(usize, usize)>,
    pub cost_range: Option<(usize, usize)>,
    pub sub_ranges: Vec<(usize, usize)>,
}

#[derive(Clone, PartialEq)]
pub struct IndexedBullet {
    pub step_start: usize,
    pub step_count: usize,
    pub indexed_sentence: IndexedSentence,
    pub indexed_trailing: Vec<IndexedSentence>,
}

#[derive(Clone, PartialEq)]
pub enum IndexedBlock {
    MaterialLine {
        block_idx: usize,
        leaves: Vec<AnnotatedSpan>,
        query: Option<CardQuery>,
    },
    SummonCondition {
        block_idx: usize,
        span: Span,
        has_self_lock: bool,
        leaves: Vec<AnnotatedSpan>,
    },
    InherentSummon {
        block_idx: usize,
        span: Span,
        step_start: usize,
        step_count: usize,
        leaves: Vec<AnnotatedSpan>,
    },
    NumberedEffect {
        block_idx: usize,
        effect_index: u8,
        span: Span,
        step_start: usize,
        step_count: usize,
        sentences: Vec<IndexedSentence>,
        bullets: Vec<IndexedBullet>,
        trailing_sentences: Vec<IndexedSentence>,
    },
    RestrictionBlock {
        block_idx: usize,
        kind: RestrictionKind,
        span: Span,
        is_self_lock: bool,
        step_start: usize,
        step_count: usize,
        leaves: Vec<AnnotatedSpan>,
    },
    FlavorOrReminder {
        block_idx: usize,
        leaves: Vec<AnnotatedSpan>,
    },
}

pub fn index_sentence_steps(sent: &ParsedSentence, cursor: &mut usize) -> IndexedSentence {
    let cond_range = sent.condition.as_ref().map(|cond| {
        let start = *cursor;
        let count = cond.visual_steps.len();
        *cursor += count;
        (start, count)
    });
    let cost_range = sent.cost_or_target.as_ref().map(|cost| {
        let start = *cursor;
        let count = cost.visual_steps.len();
        *cursor += count;
        (start, count)
    });
    let sub_ranges = sent
        .resolution
        .sub_clauses
        .iter()
        .map(|sub| {
            let start = *cursor;
            let count = sub.visual_steps.len();
            *cursor += count;
            (start, count)
        })
        .collect();

    IndexedSentence {
        sentence: sent.clone(),
        cond_range,
        cost_range,
        sub_ranges,
    }
}

pub fn index_blocks_with_offset(blocks: &[Block], cursor: &mut usize) -> Vec<IndexedBlock> {
    let mut out = Vec::new();
    for (block_idx, block) in blocks.iter().enumerate() {
        match block {
            Block::HeaderMarker { .. } | Block::TriviaGap { .. } => {}
            Block::MaterialLine { leaves, query, .. } => {
                out.push(IndexedBlock::MaterialLine {
                    block_idx,
                    leaves: leaves.clone(),
                    query: query.clone(),
                });
            }
            Block::SummonCondition {
                span,
                leaves,
                has_inherent_summon_proc,
                has_self_lock,
                visual_steps,
                ..
            } => {
                if *has_inherent_summon_proc && !visual_steps.is_empty() {
                    let step_start = *cursor;
                    let step_count = visual_steps.len();
                    *cursor += step_count;
                    out.push(IndexedBlock::InherentSummon {
                        block_idx,
                        span: *span,
                        step_start,
                        step_count,
                        leaves: leaves.clone(),
                    });
                } else {
                    *cursor += visual_steps.len();
                    out.push(IndexedBlock::SummonCondition {
                        block_idx,
                        span: *span,
                        has_self_lock: *has_self_lock,
                        leaves: leaves.clone(),
                    });
                }
            }
            Block::InherentSummon {
                span,
                leaves,
                visual_steps,
                ..
            } => {
                let step_start = *cursor;
                let step_count = visual_steps.len();
                *cursor += step_count;
                out.push(IndexedBlock::InherentSummon {
                    block_idx,
                    span: *span,
                    step_start,
                    step_count,
                    leaves: leaves.clone(),
                });
            }
            Block::NumberedEffect {
                index,
                span,
                sentences,
                bullets,
                trailing_sentences,
            } => {
                let step_start = *cursor;
                let indexed_sentences = sentences
                    .iter()
                    .map(|s| index_sentence_steps(s, cursor))
                    .collect();
                let indexed_bullets = bullets
                    .iter()
                    .map(|b| {
                        let b_start = *cursor;
                        let indexed_sentence = index_sentence_steps(&b.sentence, cursor);
                        let indexed_trailing = b
                            .trailing_sentences
                            .iter()
                            .map(|ts| index_sentence_steps(ts, cursor))
                            .collect();
                        let b_count = *cursor - b_start;
                        IndexedBullet {
                            step_start: b_start,
                            step_count: b_count,
                            indexed_sentence,
                            indexed_trailing,
                        }
                    })
                    .collect();
                let indexed_trailing = trailing_sentences
                    .iter()
                    .map(|s| index_sentence_steps(s, cursor))
                    .collect();
                let step_count = *cursor - step_start;
                out.push(IndexedBlock::NumberedEffect {
                    block_idx,
                    effect_index: *index,
                    span: *span,
                    step_start,
                    step_count,
                    sentences: indexed_sentences,
                    bullets: indexed_bullets,
                    trailing_sentences: indexed_trailing,
                });
            }
            Block::RestrictionBlock {
                span,
                kind,
                is_self_lock,
                leaves,
                visual_steps,
                ..
            } => {
                let step_start = *cursor;
                let step_count = visual_steps.len();
                *cursor += step_count;
                out.push(IndexedBlock::RestrictionBlock {
                    block_idx,
                    kind: *kind,
                    span: *span,
                    is_self_lock: *is_self_lock,
                    step_start,
                    step_count,
                    leaves: leaves.clone(),
                });
            }
            Block::FlavorOrReminder { leaves, .. } => {
                out.push(IndexedBlock::FlavorOrReminder {
                    block_idx,
                    leaves: leaves.clone(),
                });
            }
        }
    }
    out
}

pub(crate) fn is_step_range_active(
    visual_steps: &[VisualStep],
    active_step_idx: Option<usize>,
    active_step_range: (usize, usize),
    clause_start: usize,
    clause_count: usize,
) -> bool {
    let total_steps = visual_steps.len();
    if clause_count == 0 || total_steps == 0 {
        return false;
    }
    let clause_end = clause_start + clause_count;
    if let Some(step_idx) = active_step_idx {
        if step_idx < total_steps && step_idx >= clause_start && step_idx < clause_end {
            return true;
        }
    }
    let (range_start, range_count) = if active_step_range.1 > 0 && active_step_range.0 < total_steps
    {
        (
            active_step_range.0,
            active_step_range.1.min(total_steps - active_step_range.0),
        )
    } else if let Some(idx) = active_step_idx {
        if idx < total_steps {
            resolve_highlighted_step_range(visual_steps, idx, 1)
        } else {
            resolve_highlighted_step_range(visual_steps, 0, 1)
        }
    } else {
        resolve_highlighted_step_range(visual_steps, 0, 1)
    };
    if range_count > 0 {
        let range_end = range_start + range_count;
        return clause_start < range_end && range_start < clause_end;
    }
    false
}

/// Maps a structured `RestrictionKind` to its `(badge_label, css_class)` pair (`B4-13`).
pub(crate) const fn restriction_kind_badge(kind: RestrictionKind) -> (&'static str, &'static str) {
    match kind {
        RestrictionKind::HardOncePerTurnUse => ("HOPT (Use)", "psct-badge-opt"),
        RestrictionKind::HardOncePerTurnActivate => ("HOPT (Activate)", "psct-badge-opt"),
        RestrictionKind::OncePerDuel => ("1/Duel", "psct-badge-opd"),
        RestrictionKind::OncePerChain => ("1/Chain", "psct-badge-opc"),
        RestrictionKind::SoftOncePerTurn => ("Soft OPT", "psct-badge-opt"),
        RestrictionKind::OtherRestriction => ("Restriction", "psct-badge-restriction"),
    }
}

pub(crate) fn short_conjunction_ruling_tag(
    kind: ConjunctionKind,
    delayed: Option<ScheduledPhaseSpec>,
) -> std::borrow::Cow<'static, str> {
    if let Some(sched) = delayed {
        let tag = sched.short_tag();
        return std::borrow::Cow::Owned(match kind {
            ConjunctionKind::AndIfYouDo => format!("⏱ {tag} · A→B"),
            ConjunctionKind::Then => format!("⏱ {tag} · seq · A→B"),
            ConjunctionKind::Also => format!("⏱ {tag} · indep"),
            ConjunctionKind::AlsoAfterThat => format!("⏱ {tag} · seq · indep"),
            ConjunctionKind::And => format!("⏱ {tag} · both"),
        });
    }
    std::borrow::Cow::Borrowed(match kind {
        ConjunctionKind::AndIfYouDo => "same · A→B",
        ConjunctionKind::Then => "seq · A→B",
        ConjunctionKind::Also => "same · indep",
        ConjunctionKind::AlsoAfterThat => "seq · indep",
        ConjunctionKind::And => "same · both",
    })
}

const TIMING_GUIDE_ITEMS: &[(ConjunctionKind, &str, &str, &str)] = &[
    (
        ConjunctionKind::AndIfYouDo,
        "AndIfYouDo",
        "and if you do",
        "Happens at the same time. Part A must succeed for Part B to happen.",
    ),
    (
        ConjunctionKind::Then,
        "Then",
        "then",
        "Happens one after another. Part A must succeed for Part B to happen.",
    ),
    (
        ConjunctionKind::Also,
        "Also",
        "also",
        "Happens at the same time. Both parts happen independently.",
    ),
    (
        ConjunctionKind::AlsoAfterThat,
        "AlsoAfterThat",
        "also, after that",
        "Happens one after another. Part B still happens even if Part A didn't.",
    ),
    (
        ConjunctionKind::And,
        "And",
        "and",
        "Happens at the same time. Both Part A and Part B are required.",
    ),
];

#[inline]
fn is_activation_key(evt: &Event<KeyboardData>) -> bool {
    let mods = evt.modifiers();
    if mods.ctrl() || mods.meta() || mods.alt() {
        return false;
    }
    match evt.key() {
        Key::Enter => true,
        Key::Character(ref s) => s == " ",
        _ => false,
    }
}

#[inline]
fn leaves_contain_interactive_entity(
    raw_text: &str,
    leaves: &[AnnotatedSpan],
    card_id: u32,
    card_name: &str,
) -> bool {
    leaves.iter().any(|leaf| {
        !is_leaf_suppressed_ref(raw_text, leaf, card_id, card_name)
            && matches!(
                leaf.entity,
                EntitySpan::Card { .. }
                    | EntitySpan::Archetype { .. }
                    | EntitySpan::Requirement { .. }
            )
    })
}

/// Toggles the pinned timing conjunction from inside the open Timing Words Guide
/// without collapsing the disclosure accordion.
#[inline]
pub(crate) fn apply_conjunction_toggle(
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
    kind: ConjunctionKind,
) {
    if *active_conjunction.peek() == Some(kind) {
        active_conjunction.set(None);
    } else {
        active_conjunction.set(Some(kind));
    }
}

/// Toggles a timing conjunction chip inside card text. Pinning a conjunction opens the
/// Timing Words Guide; unpinning clears the pin without forcing the guide closed.
#[inline]
pub(crate) fn apply_conjunction_chip_toggle(
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
    timing_guide_open: Option<Signal<bool>>,
    kind: ConjunctionKind,
) {
    if *active_conjunction.peek() == Some(kind) {
        active_conjunction.set(None);
    } else {
        active_conjunction.set(Some(kind));
        if let Some(mut guide_open) = timing_guide_open {
            if !*guide_open.peek() {
                guide_open.set(true);
            }
        }
    }
}

/// Toggles the Timing Words Guide `<details>` open state from `<summary>` (or `T` shortcut)
/// and clears any pinned conjunction when collapsing.
#[inline]
pub(crate) fn apply_timing_guide_summary_toggle(
    mut timing_guide_open: Signal<bool>,
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
) {
    let next_open = !*timing_guide_open.peek();
    timing_guide_open.set(next_open);
    if !next_open && active_conjunction.peek().is_some() {
        active_conjunction.set(None);
    }
}

/// Applies box-level click / keyboard effect, block, or bullet selection in `PsctBlocksView`,
/// matching the click-only selection contract of `CardDossierView` and `DuelBoardView`.
/// Returns `true` when the target was selectable and selection state was updated.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_clause_step_selection(
    steps: &[VisualStep],
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    mut active_step_idx: Signal<Option<usize>>,
    mut active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
) -> bool {
    let before = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
    );
    let changed = if count > 0 {
        if let Some(mut eff_sig) = active_effect_span {
            if *eff_sig.peek() != span_override {
                eff_sig.set(span_override);
            }
        }
        if active_conjunction.peek().is_some() {
            active_conjunction.set(None);
        }
        let range = resolve_highlighted_step_range(steps, start, 1);
        active_step_idx.set(Some(range.0));
        active_step_range.set(range);
        true
    } else if span_override.is_some() {
        if let Some(mut eff_sig) = active_effect_span {
            if *eff_sig.peek() != span_override {
                eff_sig.set(span_override);
            }
        }
        if active_conjunction.peek().is_some() {
            active_conjunction.set(None);
        }
        active_step_idx.set(None);
        active_step_range.set((0, 0));
        true
    } else {
        false
    };
    if !changed {
        return false;
    }
    let after = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
    );
    if after != before {
        bump_selection_version(selection_version);
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn select_clause_step_range(
    evt: &Event<MouseData>,
    steps: &[VisualStep],
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
) {
    if apply_clause_step_selection(
        steps,
        start,
        count,
        selection_version,
        active_step_idx,
        active_step_range,
        active_effect_span,
        span_override,
        active_conjunction,
    ) {
        evt.stop_propagation();
    }
}

#[allow(clippy::too_many_arguments)]
fn select_clause_step_range_key(
    evt: &Event<KeyboardData>,
    steps: &[VisualStep],
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
) {
    if !is_activation_key(evt) {
        return;
    }
    if apply_clause_step_selection(
        steps,
        start,
        count,
        selection_version,
        active_step_idx,
        active_step_range,
        active_effect_span,
        span_override,
        active_conjunction,
    ) {
        evt.prevent_default();
        evt.stop_propagation();
    }
}

/// Applies box-level click / keyboard selection for `IndexedBlock::NumberedEffect` in
/// `PsctBlocksView`, resolving the entry stop through `resolve_effect_entry_selection` when
/// `board_meta` is supplied so clicking an effect box or `①` trigger matches `CardDossierView`
/// and `DuelBoardView` 1:1 (always keeping all modal branches laid out visibly).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_numbered_effect_selection(
    steps: &[VisualStep],
    board_meta: Option<&CachedBoardMeta>,
    card_id: u32,
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
    branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    mut active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) -> bool {
    let Some(meta) = board_meta else {
        if let Some(ref mut psig) = active_passive_bullet {
            if psig.peek().is_some() {
                psig.set(None);
            }
        }
        return apply_clause_step_selection(
            steps,
            start,
            count,
            selection_version,
            active_step_idx,
            active_step_range,
            active_effect_span,
            span_override,
            active_conjunction,
        );
    };
    if count == 0 && span_override.is_none() {
        return false;
    }
    let before = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        branch_step_filter.as_ref().and_then(|s| s.peek().clone()),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    if let Some(mut eff_sig) = active_effect_span {
        if *eff_sig.peek() != span_override {
            eff_sig.set(span_override);
        }
    }
    if active_conjunction.peek().is_some() {
        active_conjunction.set(None);
    }
    let entry =
        resolve_effect_entry_selection(steps, &meta.modal_groups, span_override, start, count);
    let needs_filter = meta.actionable_tabs.len() >= 2;
    apply_effect_entry_stop_to_signals(
        entry,
        card_id,
        needs_filter,
        branch_step_filter,
        active_passive_bullet,
        active_step_idx,
        active_step_range,
    );
    let after = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        branch_step_filter.as_ref().and_then(|s| s.peek().clone()),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    if after != before {
        bump_selection_version(selection_version);
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn select_numbered_effect_range(
    evt: &Event<MouseData>,
    steps: &[VisualStep],
    board_meta: Option<&CachedBoardMeta>,
    card_id: u32,
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) {
    if apply_numbered_effect_selection(
        steps,
        board_meta,
        card_id,
        start,
        count,
        selection_version,
        active_step_idx,
        active_step_range,
        active_effect_span,
        span_override,
        active_conjunction,
        branch_step_filter,
        active_passive_bullet,
    ) {
        evt.stop_propagation();
    }
}

#[allow(clippy::too_many_arguments)]
fn select_numbered_effect_range_key(
    evt: &Event<KeyboardData>,
    steps: &[VisualStep],
    board_meta: Option<&CachedBoardMeta>,
    card_id: u32,
    start: usize,
    count: usize,
    selection_version: Option<Signal<u32>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) {
    if !is_activation_key(evt) {
        return;
    }
    if apply_numbered_effect_selection(
        steps,
        board_meta,
        card_id,
        start,
        count,
        selection_version,
        active_step_idx,
        active_step_range,
        active_effect_span,
        span_override,
        active_conjunction,
        branch_step_filter,
        active_passive_bullet,
    ) {
        evt.prevent_default();
        evt.stop_propagation();
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_passive_bullet_selection(
    card_id: u32,
    block_span: Span,
    bullet_idx: usize,
    selection_version: Option<Signal<u32>>,
    mut active_step_idx: Signal<Option<usize>>,
    mut active_step_range: Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    mut active_conjunction: Signal<Option<ConjunctionKind>>,
    mut active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) {
    let before = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    if active_conjunction.peek().is_some() {
        active_conjunction.set(None);
    }
    if let Some(mut eff_sig) = active_effect_span {
        if *eff_sig.peek() != Some(block_span) {
            eff_sig.set(Some(block_span));
        }
    }
    if let Some(ref mut psig) = active_passive_bullet {
        psig.set(Some((card_id, block_span, bullet_idx)));
    }
    active_step_idx.set(None);
    active_step_range.set((0, 0));
    let after = (
        active_effect_span.as_ref().and_then(|s| *s.peek()),
        *active_conjunction.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    if after != before {
        bump_selection_version(selection_version);
    }
}

/// Resolves the sole passive/self-lock block span to highlight by default on cards with zero
/// playable `VisualStep`s, keeping `PsctInspectorView` and `CardSvgView` active state in sync.
pub(crate) fn compute_default_passive_span(
    pend_indexed: &[IndexedBlock],
    monster_indexed: &[IndexedBlock],
    visual_steps: &[VisualStep],
) -> Option<Span> {
    if !visual_steps.is_empty() {
        return None;
    }
    let mut passive_candidates = pend_indexed
        .iter()
        .chain(monster_indexed.iter())
        .filter_map(|b| match b {
            IndexedBlock::NumberedEffect {
                span,
                step_count: 0,
                ..
            } => Some(*span),
            IndexedBlock::RestrictionBlock {
                span,
                is_self_lock: true,
                step_count: 0,
                ..
            } => Some(*span),
            IndexedBlock::SummonCondition {
                span,
                has_self_lock: true,
                ..
            } => Some(*span),
            _ => None,
        });
    match (passive_candidates.next(), passive_candidates.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

#[component]
pub fn PsctInspectorView(
    card: CardData,
    document: Rc<CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] selection_version: Option<Signal<u32>>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] timing_guide_open: Option<Signal<bool>>,
    #[props(default)] board_meta: Option<Rc<CachedBoardMeta>>,
    #[props(default)] branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    #[props(default)] active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) -> Element {
    let local_guide_open = use_signal(|| false);
    let guide_open = timing_guide_open.unwrap_or(local_guide_open);
    let mut step_cursor = 0usize;
    let pend_indexed = index_blocks_with_offset(&document.pendulum_blocks, &mut step_cursor);
    let monster_indexed = index_blocks_with_offset(&document.monster_blocks, &mut step_cursor);
    let has_pendulum = !pend_indexed.is_empty();
    let default_passive_span =
        compute_default_passive_span(&pend_indexed, &monster_indexed, &visual_steps);
    let _ = &card;

    // Clear any pinned conjunction whenever external panels (Card Dossier, Duel Board, or card
    // switching) change the active step/effect selection so stale conjunction pins never persist.
    let prev_selection_for_conj = use_hook(|| {
        Rc::new(std::cell::Cell::new((
            *active_step_idx.peek(),
            *active_step_range.peek(),
            active_effect_span.and_then(|s| *s.peek()),
        )))
    });
    let prev_sel_clone = Rc::clone(&prev_selection_for_conj);
    let mut conj_for_sync = active_conjunction;
    use_effect(move || {
        let cur = (
            active_step_idx(),
            active_step_range(),
            active_effect_span.and_then(|s| s()),
        );
        if prev_sel_clone.replace(cur) != cur && conj_for_sync.peek().is_some() {
            conj_for_sync.set(None);
        }
    });

    // Determine if the active step has a conjunction so the guide highlights automatically when clicked
    let pinned_conj = active_conjunction();
    let is_guide_open = guide_open();
    let step_conj = active_step_idx()
        .and_then(|idx| visual_steps.get(idx))
        .and_then(|st| st.conjunction);
    let highlighted_conj = pinned_conj.or(step_conj);

    rsx! {
        div {
            class: "psct-inspector-center panel-center",
            id: "psct-inspector-center",
            div { class: "panel-header",
                div {
                    h2 { "Effect Breakdown" }
                    span { class: "brand-sub",
                        "How this card's text is structured — click any highlighted card or group to see matching cards."
                    }
                }
            }

            div { class: "psct-legend",
                span { class: "legend-chip legend-cond",
                    strong { "Condition" }
                    " "
                    span { class: "legend-sub", "(When you can activate)" }
                }
                span { class: "legend-chip legend-cost",
                    strong { "Cost / Target" }
                    " "
                    span { class: "legend-sub", "(What you pay or target at activation)" }
                }
                span { class: "legend-chip legend-eff",
                    strong { "Effect" }
                    " "
                    span { class: "legend-sub", "(What happens when it resolves)" }
                }
            }

            if has_pendulum {
                div {
                    id: "pendulum-inspector-section",
                    class: "psct-inspector-section",
                    div { class: "section-tag",
                        "Pendulum Effect"
                    }
                    div {
                        id: "pendulum-inspector-body",
                        class: "psct-inspector-body",
                        PsctBlocksView {
                            raw_text: document.raw_text.clone(),
                            blocks: pend_indexed,
                            visual_steps: Rc::clone(&visual_steps),
                            show_clause_badges: true,
                            active_step_idx,
                            active_step_range,
                            active_conjunction,
                            timing_guide_open: Some(guide_open),
                            active_query,
                            selection_version,
                            active_effect_span,
                            default_passive_span,
                            board_meta: board_meta.clone(),
                            branch_step_filter,
                            active_passive_bullet,
                            card_id: card.id,
                            card_name: card.name.clone(),
                        }
                    }
                }
            } else {
                div {
                    id: "pendulum-inspector-section",
                    class: "psct-inspector-section hidden",
                    div { id: "pendulum-inspector-body", class: "psct-inspector-body" }
                }
            }

            div { class: "psct-inspector-section",
                div { class: "section-tag", id: "monster-section-tag",
                    if has_pendulum {
                        "Monster Effect"
                    } else {
                        "Card Effect"
                    }
                }
                div {
                    id: "monster-inspector-body",
                    class: "psct-inspector-body",
                    PsctBlocksView {
                        raw_text: document.raw_text.clone(),
                        blocks: monster_indexed,
                        visual_steps: Rc::clone(&visual_steps),
                        show_clause_badges: true,
                        active_step_idx,
                        active_step_range,
                        active_conjunction,
                        timing_guide_open: Some(guide_open),
                        active_query,
                        selection_version,
                        active_effect_span,
                        default_passive_span,
                        board_meta: board_meta.clone(),
                        branch_step_filter,
                        active_passive_bullet,
                        card_id: card.id,
                        card_name: card.name.clone(),
                    }
                }
            }

            details {
                class: "disclosure-card conjunction-matrix",
                open: is_guide_open,
                summary {
                    class: "disclosure-summary",
                    onclick: move |evt| {
                        evt.prevent_default();
                        apply_timing_guide_summary_toggle(guide_open, active_conjunction);
                    },
                    span { class: "disclosure-title",
                        "Timing Words Guide (\"and if you do\", \"then\", \"also\")"
                    }
                    span { class: "disclosure-hint",
                        "How timing words work ▾"
                    }
                }
                div { class: "disclosure-body",
                    div { class: "timing-guide-list",
                        for &(kind, row_attr, pill_label, desc_text) in TIMING_GUIDE_ITEMS {
                            {
                                let is_row_active = highlighted_conj == Some(kind);
                                let is_pinned = pinned_conj == Some(kind);
                                let row_cls = if is_row_active {
                                    "timing-guide-item conj-row-active"
                                } else {
                                    "timing-guide-item"
                                };
                                rsx! {
                                    button {
                                        key: "conj-guide-{row_attr}",
                                        r#type: "button",
                                        class: "{row_cls}",
                                        "data-conj-row": "{row_attr}",
                                        "aria-pressed": "{is_pinned}",
                                        onclick: move |_| apply_conjunction_toggle(active_conjunction, kind),
                                        code { class: "timing-word-pill", "{pill_label}" }
                                        span { class: "timing-word-desc", "{desc_text}" }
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

#[component]
pub fn PsctBlocksView(
    raw_text: String,
    blocks: Vec<IndexedBlock>,
    visual_steps: Rc<[VisualStep]>,
    show_clause_badges: bool,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    #[props(default)] timing_guide_open: Option<Signal<bool>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] selection_version: Option<Signal<u32>>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] default_passive_span: Option<Span>,
    #[props(default)] board_meta: Option<Rc<CachedBoardMeta>>,
    #[props(default)] branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    #[props(default)] active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
) -> Element {
    let raw_rc: Rc<str> = Rc::from(raw_text.as_str());
    let card_name_rc: Rc<str> = Rc::from(card_name.as_str());
    let cur_effect_span = active_effect_span.and_then(|s| s());
    let effective_active_span = cur_effect_span.or(default_passive_span);
    let cur_step_idx = active_step_idx();
    let cur_step_range = active_step_range();
    let cur_passive_bullet = active_passive_bullet.and_then(|s| s());
    let passive_span_selected =
        cur_effect_span.is_some() && cur_step_idx.is_none() && cur_step_range.1 == 0;

    rsx! {
        for block in blocks {
            match block {
                IndexedBlock::MaterialLine { block_idx, leaves, query } => {
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    let query_rc: Option<Rc<CardQuery>> = query.map(Rc::new);
                    let has_query = query_rc.is_some();
                    let has_nested_interactive = has_query
                        && leaves_contain_interactive_entity(&raw, &leaves, card_id, &cname);
                    let box_is_button = has_query && !has_nested_interactive;
                    let badge_is_button = has_query && has_nested_interactive && show_clause_badges;
                    let q_click = query_rc.clone();
                    let q_key = query_rc.clone();
                    let q_badge_click = query_rc.clone();
                    let q_badge_key = query_rc;
                    let mat_cls = if has_query {
                        "psct-block psct-material psct-block-selectable"
                    } else {
                        "psct-block psct-material"
                    };
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{mat_cls}",
                            "data-block-idx": "{block_idx}",
                            role: box_is_button.then_some("button"),
                            tabindex: box_is_button.then_some("0"),
                            onclick: move |_| {
                                if let Some(q) = &q_click {
                                    active_query.set(Some(ActiveRequirementQuery {
                                        label: "Summoning Materials".to_string(),
                                        rule_note: "Cards that match this monster's summoning material requirements.".to_string(),
                                        query: (**q).clone(),
                                    }));
                                }
                            },
                            onkeydown: move |evt| {
                                if box_is_button && is_activation_key(&evt) {
                                    if let Some(q) = &q_key {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        active_query.set(Some(ActiveRequirementQuery {
                                            label: "Summoning Materials".to_string(),
                                            rule_note: "Cards that match this monster's summoning material requirements.".to_string(),
                                            query: (**q).clone(),
                                        }));
                                    }
                                }
                            },
                            if show_clause_badges {
                                span {
                                    class: "psct-badge psct-badge-material",
                                    role: badge_is_button.then_some("button"),
                                    tabindex: badge_is_button.then_some("0"),
                                    title: badge_is_button.then_some("Click to view matching Summoning Materials"),
                                    onclick: move |evt| {
                                        if badge_is_button {
                                            if let Some(q) = &q_badge_click {
                                                evt.stop_propagation();
                                                active_query.set(Some(ActiveRequirementQuery {
                                                    label: "Summoning Materials".to_string(),
                                                    rule_note: "Cards that match this monster's summoning material requirements.".to_string(),
                                                    query: (**q).clone(),
                                                }));
                                            }
                                        }
                                    },
                                    onkeydown: move |evt| {
                                        if badge_is_button && is_activation_key(&evt) {
                                            if let Some(q) = &q_badge_key {
                                                evt.prevent_default();
                                                evt.stop_propagation();
                                                active_query.set(Some(ActiveRequirementQuery {
                                                    label: "Summoning Materials".to_string(),
                                                    rule_note: "Cards that match this monster's summoning material requirements.".to_string(),
                                                    query: (**q).clone(),
                                                }));
                                            }
                                        }
                                    },
                                    "Materials"
                                }
                                " "
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                        }
                    }
                }
                IndexedBlock::SummonCondition {
                    block_idx,
                    span,
                    has_self_lock,
                    leaves,
                } => {
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    let has_nested_interactive = has_self_lock
                        && leaves_contain_interactive_entity(&raw, &leaves, card_id, &cname);
                    let box_is_button = has_self_lock && !has_nested_interactive;
                    let badge_is_button =
                        has_self_lock && has_nested_interactive && show_clause_badges;
                    let steps_click = Rc::clone(&visual_steps);
                    let steps_key = Rc::clone(&visual_steps);
                    let steps_badge_click = Rc::clone(&visual_steps);
                    let steps_badge_key = Rc::clone(&visual_steps);
                    let is_span_active = has_self_lock
                        && effective_active_span.is_some_and(|sp| sp == span);
                    let blk_cls = match (has_self_lock, is_span_active) {
                        (true, true) => {
                            "psct-block psct-summon-cond psct-block-selectable clause-step-active"
                        }
                        (true, false) => "psct-block psct-summon-cond psct-block-selectable",
                        (false, _) => "psct-block psct-summon-cond",
                    };
                    let aria_pressed =
                        has_self_lock.then_some(if is_span_active { "true" } else { "false" });
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{blk_cls}",
                            "data-block-idx": "{block_idx}",
                            "data-block-span": "{span.start}..{span.end}",
                            role: box_is_button.then_some("button"),
                            tabindex: box_is_button.then_some("0"),
                            "aria-pressed": box_is_button.then_some(aria_pressed).flatten(),
                            onclick: move |evt| {
                                if has_self_lock {
                                    select_clause_step_range(
                                        &evt,
                                        &steps_click,
                                        0,
                                        0,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                    );
                                }
                            },
                            onkeydown: move |evt| {
                                if box_is_button {
                                    select_clause_step_range_key(
                                        &evt,
                                        &steps_key,
                                        0,
                                        0,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                    );
                                }
                            },
                            if show_clause_badges {
                                span {
                                    class: "psct-badge psct-badge-summon",
                                    role: badge_is_button.then_some("button"),
                                    tabindex: badge_is_button.then_some("0"),
                                    "aria-pressed": badge_is_button.then_some(aria_pressed).flatten(),
                                    onclick: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range(
                                                &evt,
                                                &steps_badge_click,
                                                0,
                                                0,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    onkeydown: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range_key(
                                                &evt,
                                                &steps_badge_key,
                                                0,
                                                0,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    "Summon Cond."
                                }
                                " "
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                        }
                    }
                }
                IndexedBlock::InherentSummon { block_idx, span, step_start, step_count, leaves } => {
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    let has_nested_interactive =
                        leaves_contain_interactive_entity(&raw, &leaves, card_id, &cname);
                    let box_is_button = !has_nested_interactive;
                    let badge_is_button = has_nested_interactive && show_clause_badges;
                    let steps_click = Rc::clone(&visual_steps);
                    let steps_key = Rc::clone(&visual_steps);
                    let steps_badge_click = Rc::clone(&visual_steps);
                    let steps_badge_key = Rc::clone(&visual_steps);
                    let is_span_active = cur_effect_span.is_some_and(|sp| sp == span);
                    let is_active = is_span_active
                        || (!passive_span_selected
                            && step_count > 0
                            && is_step_range_active(
                                &visual_steps,
                                cur_step_idx,
                                cur_step_range,
                                step_start,
                                step_count,
                            ));
                    let cls = if is_active {
                        "psct-block psct-inherent-summon psct-block-selectable clause-step-active"
                    } else {
                        "psct-block psct-inherent-summon psct-block-selectable"
                    };
                    let aria_pressed_str = if is_active { "true" } else { "false" };
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{cls}",
                            "data-block-idx": "{block_idx}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
                            role: box_is_button.then_some("button"),
                            tabindex: box_is_button.then_some("0"),
                            "aria-pressed": box_is_button.then_some(aria_pressed_str),
                            onclick: move |evt| {
                                select_clause_step_range(
                                    &evt,
                                    &steps_click,
                                    step_start,
                                    step_count,
                                    selection_version,
                                    active_step_idx,
                                    active_step_range,
                                    active_effect_span,
                                    Some(span),
                                    active_conjunction,
                                );
                            },
                            onkeydown: move |evt| {
                                if box_is_button {
                                    select_clause_step_range_key(
                                        &evt,
                                        &steps_key,
                                        step_start,
                                        step_count,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                    );
                                }
                            },
                            if show_clause_badges {
                                span {
                                    class: "psct-badge psct-badge-inherent",
                                    role: badge_is_button.then_some("button"),
                                    tabindex: badge_is_button.then_some("0"),
                                    "aria-pressed": badge_is_button.then_some(aria_pressed_str),
                                    onclick: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range(
                                                &evt,
                                                &steps_badge_click,
                                                step_start,
                                                step_count,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    onkeydown: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range_key(
                                                &evt,
                                                &steps_badge_key,
                                                step_start,
                                                step_count,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    "Inherent Summon"
                                }
                                " "
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                        }
                    }
                }
                IndexedBlock::NumberedEffect {
                    block_idx,
                    effect_index,
                    span,
                    step_start,
                    step_count,
                    sentences,
                    bullets,
                    trailing_sentences,
                } => {
                    let circled = ocg_circled_number(effect_index);
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    let is_effect_active = effective_active_span.is_some_and(|sp| sp == span)
                        || (cur_effect_span.is_none()
                            && step_count > 0
                            && is_step_range_active(
                                &visual_steps,
                                cur_step_idx,
                                cur_step_range,
                                step_start,
                                step_count,
                            ));
                    let is_bullets_only = sentences.is_empty() && !bullets.is_empty();
                    let eff_cls = match (is_effect_active, is_bullets_only) {
                        (true, true) => {
                            "psct-block psct-effect psct-block-selectable psct-effect-bullets-only clause-step-active"
                        }
                        (true, false) => {
                            "psct-block psct-effect psct-block-selectable clause-step-active"
                        }
                        (false, true) => {
                            "psct-block psct-effect psct-block-selectable psct-effect-bullets-only"
                        }
                        (false, false) => "psct-block psct-effect psct-block-selectable",
                    };
                    let steps_for_block_click = Rc::clone(&visual_steps);
                    let steps_for_num_click = Rc::clone(&visual_steps);
                    let steps_for_num_key = Rc::clone(&visual_steps);
                    let meta_for_block_click = board_meta.clone();
                    let meta_for_num_click = board_meta.clone();
                    let meta_for_num_key = board_meta.clone();
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{eff_cls}",
                            "data-block-idx": "{block_idx}",
                            "data-effect-index": "{effect_index}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
                            onclick: move |evt: Event<MouseData>| {
                                select_numbered_effect_range(
                                    &evt,
                                    &steps_for_block_click,
                                    meta_for_block_click.as_deref(),
                                    card_id,
                                    step_start,
                                    step_count,
                                    selection_version,
                                    active_step_idx,
                                    active_step_range,
                                    active_effect_span,
                                    Some(span),
                                    active_conjunction,
                                    branch_step_filter,
                                    active_passive_bullet,
                                );
                            },
                            span {
                                class: "psct-effect-num",
                                role: "button",
                                tabindex: "0",
                                "aria-pressed": "{is_effect_active}",
                                title: "Click to select Effect {circled}",
                                onclick: move |evt: Event<MouseData>| {
                                    select_numbered_effect_range(
                                        &evt,
                                        &steps_for_num_click,
                                        meta_for_num_click.as_deref(),
                                        card_id,
                                        step_start,
                                        step_count,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                        branch_step_filter,
                                        active_passive_bullet,
                                    );
                                },
                                onkeydown: move |evt: Event<KeyboardData>| {
                                    select_numbered_effect_range_key(
                                        &evt,
                                        &steps_for_num_key,
                                        meta_for_num_key.as_deref(),
                                        card_id,
                                        step_start,
                                        step_count,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                        branch_step_filter,
                                        active_passive_bullet,
                                    );
                                },
                                "{circled}"
                            }
                            div { class: "psct-effect-body",
                                for (s_idx , indexed_sent) in sentences.into_iter().enumerate() {
                                    span {
                                        key: "sent-{s_idx}",
                                        if s_idx > 0 {
                                            " "
                                        }
                                        PsctSentenceView {
                                            raw_text: Rc::clone(&raw),
                                            indexed_sent,
                                            visual_steps: Rc::clone(&visual_steps),
                                            show_clause_badges,
                                            active_step_idx,
                                            active_step_range,
                                            active_conjunction,
                                            timing_guide_open,
                                            active_query,
                                            active_effect_span,
                                            card_id,
                                            card_name: Rc::clone(&cname),
                                        }
                                    }
                                }
                                if !show_clause_badges {
                                    " "
                                }
                                if !bullets.is_empty() {
                                    ul { class: "psct-bullet-list",
                                        for (b_idx , bullet) in bullets.into_iter().enumerate() {
                                            {
                                                let b_start = bullet.step_start;
                                                let b_count = bullet.step_count;
                                                let is_passive_modal_bullet = b_count == 0
                                                    && board_meta.as_deref().is_some_and(|meta| {
                                                        meta.has_passive_modal_bullet(span, b_idx)
                                                    });
                                                let b_selectable =
                                                    b_count > 0 || is_passive_modal_bullet;
                                                let b_active = if b_count > 0 {
                                                    !passive_span_selected
                                                        && is_step_range_active(
                                                            &visual_steps,
                                                            cur_step_idx,
                                                            cur_step_range,
                                                            b_start,
                                                            b_count,
                                                        )
                                                } else if is_passive_modal_bullet {
                                                    cur_passive_bullet
                                                        == Some((card_id, span, b_idx))
                                                        && cur_step_idx.is_none()
                                                        && cur_step_range.1 == 0
                                                } else {
                                                    false
                                                };
                                                let b_cls = match (b_selectable, b_active) {
                                                    (true, true) => {
                                                        "psct-bullet-item psct-bullet-selectable clause-step-active"
                                                    }
                                                    (true, false) => {
                                                        "psct-bullet-item psct-bullet-selectable"
                                                    }
                                                    (false, true) => {
                                                        "psct-bullet-item clause-step-active"
                                                    }
                                                    (false, false) => "psct-bullet-item",
                                                };
                                                let b_aria_pressed = b_selectable.then_some(if b_active {
                                                    "true"
                                                } else {
                                                    "false"
                                                });
                                                let b_aria_label = b_selectable.then(|| {
                                                    format!("Select option {}", b_idx + 1)
                                                });
                                                let steps_b_click = Rc::clone(&visual_steps);
                                                let steps_b_marker_click = Rc::clone(&visual_steps);
                                                let steps_b_marker_key = Rc::clone(&visual_steps);
                                                let mut passive_b_click = active_passive_bullet;
                                                let mut passive_b_marker_click =
                                                    active_passive_bullet;
                                                let mut passive_b_marker_key =
                                                    active_passive_bullet;
                                                rsx! {
                                                    li {
                                                        key: "bullet-{b_idx}",
                                                        class: "{b_cls}",
                                                        "data-step-start": "{b_start}",
                                                        "data-step-count": "{b_count}",
                                                        "data-bullet-idx": "{b_idx}",
                                                        onclick: move |evt| {
                                                            if b_count > 0 {
                                                                if let Some(ref mut psig) = passive_b_click {
                                                                    psig.set(None);
                                                                }
                                                                select_clause_step_range(
                                                                    &evt,
                                                                    &steps_b_click,
                                                                    b_start,
                                                                    b_count,
                                                                    selection_version,
                                                                    active_step_idx,
                                                                    active_step_range,
                                                                    active_effect_span,
                                                                    Some(span),
                                                                    active_conjunction,
                                                                );
                                                            } else if is_passive_modal_bullet {
                                                                apply_passive_bullet_selection(
                                                                    card_id,
                                                                    span,
                                                                    b_idx,
                                                                    selection_version,
                                                                    active_step_idx,
                                                                    active_step_range,
                                                                    active_effect_span,
                                                                    active_conjunction,
                                                                    passive_b_click,
                                                                );
                                                                evt.stop_propagation();
                                                            }
                                                        },
                                                        span {
                                                            class: "psct-bullet-marker",
                                                            role: b_selectable.then_some("button"),
                                                            tabindex: b_selectable.then_some("0"),
                                                            "aria-pressed": b_aria_pressed,
                                                            "aria-label": b_aria_label,
                                                            onclick: move |evt| {
                                                                if b_count > 0 {
                                                                    if let Some(ref mut psig) = passive_b_marker_click {
                                                                        psig.set(None);
                                                                    }
                                                                    select_clause_step_range(
                                                                        &evt,
                                                                        &steps_b_marker_click,
                                                                        b_start,
                                                                        b_count,
                                                                        selection_version,
                                                                        active_step_idx,
                                                                        active_step_range,
                                                                        active_effect_span,
                                                                        Some(span),
                                                                        active_conjunction,
                                                                    );
                                                                } else if is_passive_modal_bullet {
                                                                    apply_passive_bullet_selection(
                                                                        card_id,
                                                                        span,
                                                                        b_idx,
                                                                        selection_version,
                                                                        active_step_idx,
                                                                        active_step_range,
                                                                        active_effect_span,
                                                                        active_conjunction,
                                                                        passive_b_marker_click,
                                                                    );
                                                                    evt.stop_propagation();
                                                                }
                                                            },
                                                            onkeydown: move |evt| {
                                                                if b_count > 0 {
                                                                    if is_activation_key(&evt) {
                                                                        if let Some(ref mut psig) = passive_b_marker_key {
                                                                            psig.set(None);
                                                                        }
                                                                    }
                                                                    select_clause_step_range_key(
                                                                        &evt,
                                                                        &steps_b_marker_key,
                                                                        b_start,
                                                                        b_count,
                                                                        selection_version,
                                                                        active_step_idx,
                                                                        active_step_range,
                                                                        active_effect_span,
                                                                        Some(span),
                                                                        active_conjunction,
                                                                    );
                                                                } else if is_passive_modal_bullet && is_activation_key(&evt) {
                                                                    apply_passive_bullet_selection(
                                                                        card_id,
                                                                        span,
                                                                        b_idx,
                                                                        selection_version,
                                                                        active_step_idx,
                                                                        active_step_range,
                                                                        active_effect_span,
                                                                        active_conjunction,
                                                                        passive_b_marker_key,
                                                                    );
                                                                    evt.prevent_default();
                                                                    evt.stop_propagation();
                                                                }
                                                            },
                                                            "●"
                                                        }
                                                        " "
                                                        PsctSentenceView {
                                                            raw_text: Rc::clone(&raw),
                                                            indexed_sent: bullet.indexed_sentence,
                                                            visual_steps: Rc::clone(&visual_steps),
                                                            show_clause_badges,
                                                            active_step_idx,
                                                            active_step_range,
                                                            active_conjunction,
                                                            timing_guide_open,
                                                            active_query,
                                                            active_effect_span,
                                                            card_id,
                                                            card_name: Rc::clone(&cname),
                                                        }
                                                        for (bts_idx, b_trail_sent) in bullet.indexed_trailing.into_iter().enumerate() {
                                                            span {
                                                                key: "bullet-trail-{bts_idx}",
                                                                " "
                                                                PsctSentenceView {
                                                                    raw_text: Rc::clone(&raw),
                                                                    indexed_sent: b_trail_sent,
                                                                    visual_steps: Rc::clone(&visual_steps),
                                                                    show_clause_badges,
                                                                    active_step_idx,
                                                                    active_step_range,
                                                                    active_conjunction,
                                                                    timing_guide_open,
                                                                    active_query,
                                                                    active_effect_span,
                                                                    card_id,
                                                                    card_name: Rc::clone(&cname),
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                for (ts_idx , indexed_sent) in trailing_sentences.into_iter().enumerate() {
                                    span {
                                        key: "trail-sent-{ts_idx}",
                                        " "
                                        PsctSentenceView {
                                            raw_text: Rc::clone(&raw),
                                            indexed_sent,
                                            visual_steps: Rc::clone(&visual_steps),
                                            show_clause_badges,
                                            active_step_idx,
                                            active_step_range,
                                            active_conjunction,
                                            timing_guide_open,
                                            active_query,
                                            active_effect_span,
                                            card_id,
                                            card_name: Rc::clone(&cname),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                IndexedBlock::RestrictionBlock {
                    block_idx,
                    kind,
                    span,
                    is_self_lock,
                    step_start,
                    step_count,
                    leaves,
                } => {
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    let (badge_label, badge_cls) = restriction_kind_badge(kind);
                    let selectable = step_count > 0 || is_self_lock;
                    let has_nested_interactive = selectable
                        && leaves_contain_interactive_entity(&raw, &leaves, card_id, &cname);
                    let box_is_button = selectable && !has_nested_interactive;
                    let badge_is_button =
                        selectable && has_nested_interactive && show_clause_badges;
                    let is_span_active =
                        selectable && effective_active_span.is_some_and(|sp| sp == span);
                    let is_active = is_span_active
                        || (!passive_span_selected
                            && step_count > 0
                            && is_step_range_active(
                                &visual_steps,
                                cur_step_idx,
                                cur_step_range,
                                step_start,
                                step_count,
                            ));
                    let blk_cls = match (selectable, is_active) {
                        (true, true) => {
                            "psct-block psct-restriction psct-block-selectable clause-step-active"
                        }
                        (true, false) => "psct-block psct-restriction psct-block-selectable",
                        (false, _) => "psct-block psct-restriction",
                    };
                    let aria_pressed =
                        selectable.then_some(if is_active { "true" } else { "false" });
                    let steps_click = Rc::clone(&visual_steps);
                    let steps_key = Rc::clone(&visual_steps);
                    let steps_badge_click = Rc::clone(&visual_steps);
                    let steps_badge_key = Rc::clone(&visual_steps);
                    rsx! {
                        div {
                            key: "blk-{block_idx}",
                            class: "{blk_cls}",
                            "data-restriction-kind": "{kind:?}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
                            role: box_is_button.then_some("button"),
                            tabindex: box_is_button.then_some("0"),
                            "aria-pressed": box_is_button.then_some(aria_pressed).flatten(),
                            onclick: move |evt| {
                                if selectable {
                                    select_clause_step_range(
                                        &evt,
                                        &steps_click,
                                        step_start,
                                        step_count,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                    );
                                }
                            },
                            onkeydown: move |evt| {
                                if box_is_button {
                                    select_clause_step_range_key(
                                        &evt,
                                        &steps_key,
                                        step_start,
                                        step_count,
                                        selection_version,
                                        active_step_idx,
                                        active_step_range,
                                        active_effect_span,
                                        Some(span),
                                        active_conjunction,
                                    );
                                }
                            },
                            if show_clause_badges {
                                span {
                                    class: "psct-badge {badge_cls}",
                                    role: badge_is_button.then_some("button"),
                                    tabindex: badge_is_button.then_some("0"),
                                    "aria-pressed": badge_is_button.then_some(aria_pressed).flatten(),
                                    onclick: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range(
                                                &evt,
                                                &steps_badge_click,
                                                step_start,
                                                step_count,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    onkeydown: move |evt| {
                                        if badge_is_button {
                                            select_clause_step_range_key(
                                                &evt,
                                                &steps_badge_key,
                                                step_start,
                                                step_count,
                                                selection_version,
                                                active_step_idx,
                                                active_step_range,
                                                active_effect_span,
                                                Some(span),
                                                active_conjunction,
                                            );
                                        }
                                    },
                                    "{badge_label}"
                                }
                                " "
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                        }
                    }
                }
                IndexedBlock::FlavorOrReminder { block_idx, leaves } => {
                    let raw = Rc::clone(&raw_rc);
                    let cname = Rc::clone(&card_name_rc);
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "psct-block psct-flavor",
                            "data-block-idx": "{block_idx}",
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                        }
                    }
                }
            }
        }
    }
}

#[inline]
pub(crate) fn cost_clause_badge_label(
    cost: &ygo_psct_core::types::CostOrTargetClause,
) -> &'static str {
    let has_cost_action = cost.pays_lp_for_cost
        || cost.reveals_for_cost
        || cost.removes_counter_for_cost
        || cost.declares_card_name
        || cost.banishes_self_from_gy
        || cost
            .visual_steps
            .iter()
            .any(|s| s.timing == ygo_psct_core::visualizer::StepTiming::Cost);
    match (has_cost_action, cost.targets) {
        (true, true) => "Cost/Target",
        (false, true) => "Target",
        (true, false) => "Cost",
        (false, false) => {
            if cost.is_modal_preamble {
                "Choose 1"
            } else if cost.is_sequential_bullet_preamble {
                "In Order"
            } else if cost.selected_zone_count > 0 || cost.activates_from_hand_self {
                "Cost"
            } else {
                "Activation"
            }
        }
    }
}

#[component]
fn PsctSentenceView(
    raw_text: Rc<str>,
    indexed_sent: IndexedSentence,
    visual_steps: Rc<[VisualStep]>,
    show_clause_badges: bool,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    #[props(default)] timing_guide_open: Option<Signal<bool>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] card_id: u32,
    card_name: Rc<str>,
) -> Element {
    let sent = &indexed_sent.sentence;
    let cur_step_idx = active_step_idx();
    let cur_step_range = active_step_range();
    let cur_conjunction = active_conjunction();
    let passive_span_selected = active_effect_span.is_some_and(|s| s().is_some())
        && cur_step_idx.is_none()
        && cur_step_range.1 == 0;

    rsx! {
        span { class: "psct-sentence",
            if let (Some(cond), Some((s_start, s_count))) = (&sent.condition, indexed_sent.cond_range) {
                {
                    let is_active = !passive_span_selected
                        && is_step_range_active(
                            &visual_steps,
                            cur_step_idx,
                            cur_step_range,
                            s_start,
                            s_count,
                        );
                    let cls = if is_active {
                        "psct-condition clause-step-active"
                    } else {
                        "psct-condition"
                    };
                    let raw = Rc::clone(&raw_text);
                    let cname = Rc::clone(&card_name);
                    let leaves = cond.leaves.clone();
                    rsx! {
                        span {
                            class: "{cls}",
                            "data-timing": "Condition",
                            "data-step-start": "{s_start}",
                            "data-step-count": "{s_count}",
                            if show_clause_badges {
                                span { class: "psct-clause-tag tag-cond", "Condition" }
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                            span { class: "psct-delimiter psct-colon", ":" }
                        }
                    }
                }
            }

            if let (Some(cost), Some((s_start, s_count))) = (&sent.cost_or_target, indexed_sent.cost_range) {
                {
                    let is_active = !passive_span_selected
                        && is_step_range_active(
                            &visual_steps,
                            cur_step_idx,
                            cur_step_range,
                            s_start,
                            s_count,
                        );
                    let cls = if is_active {
                        "psct-cost clause-step-active"
                    } else {
                        "psct-cost"
                    };
                    let raw = Rc::clone(&raw_text);
                    let cname = Rc::clone(&card_name);
                    let leaves = cost.leaves.clone();
                    let cost_badge_label = cost_clause_badge_label(cost);
                    rsx! {
                        span {
                            class: "{cls}",
                            "data-timing": "Cost",
                            "data-step-start": "{s_start}",
                            "data-step-count": "{s_count}",
                            if show_clause_badges {
                                span { class: "psct-clause-tag tag-cost", "{cost_badge_label}" }
                            }
                            PsctLeavesView {
                                raw_text: raw,
                                leaves,
                                active_query,
                                card_id,
                                card_name: cname,
                            }
                            span { class: "psct-delimiter psct-semicolon", ";" }
                        }
                    }
                }
            }

            span { class: "psct-resolution", "data-timing": "Resolution",
                for (sub_idx , sub) in sent.resolution.sub_clauses.iter().enumerate() {
                    span {
                        key: "sub-wrap-{sub_idx}",
                        if let Some(conj) = &sub.leading_conjunction {
                            {
                                let conj_kind = conj.kind;
                                let conj_text = conj.span.slice(&raw_text);
                                let is_conj_active = cur_conjunction == Some(conj_kind);
                                let conj_cls = if is_conj_active {
                                    "psct-conjunction conj-active"
                                } else {
                                    "psct-conjunction"
                                };
                                let sub_delayed = sub
                                    .visual_steps
                                    .first()
                                    .and_then(|st| st.phase_timing.delayed_execution)
                                    .filter(|&sched| {
                                        sub.visual_steps.iter().all(|st| {
                                            st.phase_timing.delayed_execution == Some(sched)
                                        })
                                    });
                                let ruling_tag =
                                    short_conjunction_ruling_tag(conj_kind, sub_delayed);
                                rsx! {
                                    span {
                                        class: "{conj_cls}",
                                        "data-conjunction": "{conj_kind:?}",
                                        "data-timeline": "{conj_kind.timeline():?}",
                                        "data-dependency": "{conj_kind.dependency():?}",
                                        role: "button",
                                        tabindex: "0",
                                        "aria-pressed": "{is_conj_active}",
                                        title: "Click to inspect \"{conj_text}\" timing rule",
                                        onclick: move |evt| {
                                            evt.stop_propagation();
                                            apply_conjunction_chip_toggle(
                                                active_conjunction,
                                                timing_guide_open,
                                                conj_kind,
                                            );
                                        },
                                        onkeydown: move |evt| {
                                            if is_activation_key(&evt) {
                                                evt.prevent_default();
                                                evt.stop_propagation();
                                                apply_conjunction_chip_toggle(
                                                    active_conjunction,
                                                    timing_guide_open,
                                                    conj_kind,
                                                );
                                            }
                                        },
                                        "{conj_text}"
                                        if show_clause_badges {
                                            span { class: "psct-conj-meta", "{ruling_tag}" }
                                        }
                                    }
                                }
                            }
                        }
                        {
                            let (s_start, s_count) = indexed_sent
                                .sub_ranges
                                .get(sub_idx)
                                .copied()
                                .unwrap_or((0, 0));
                            let is_active = !passive_span_selected
                                && is_step_range_active(
                                    &visual_steps,
                                    cur_step_idx,
                                    cur_step_range,
                                    s_start,
                                    s_count,
                                );
                            let cls = if is_active {
                                "psct-subclause clause-step-active"
                            } else {
                                "psct-subclause"
                            };
                            let raw = Rc::clone(&raw_text);
                            let cname = Rc::clone(&card_name);
                            let leaves = sub.leaves.clone();
                            rsx! {
                                span {
                                    class: "{cls}",
                                    "data-step-start": "{s_start}",
                                    "data-step-count": "{s_count}",
                                    if show_clause_badges && sub_idx == 0 && (sent.condition.is_some() || sent.cost_or_target.is_some()) {
                                        span { class: "psct-clause-tag tag-eff", "Effect" }
                                    }
                                    PsctLeavesView {
                                        raw_text: raw,
                                        leaves,
                                        active_query,
                                        card_id,
                                        card_name: cname,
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

pub use ygo_psct_core::entity_query::{
    active_query_for_entity, active_query_for_entity_in_text,
    active_query_for_entity_in_text_with_step_context,
    active_query_for_entity_in_text_with_step_context_and_cost, is_leaf_suppressed_ref,
    select_step_query_for_requirement,
};
pub use ygo_psct_core::visualizer::deck_zone_scope_for_visual_step;

#[component]
pub fn PsctLeavesView(
    raw_text: Rc<str>,
    leaves: Vec<AnnotatedSpan>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] card_id: u32,
    card_name: Rc<str>,
    #[props(default)] step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    #[props(default)] step_is_cost_to_hand: bool,
    #[props(default)] step_query: Option<CardQuery>,
) -> Element {
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let card_index_ctx = try_use_context::<crate::app::AppContext>().map(|ctx| ctx.card_index);
    let step_query_rc: Option<Rc<CardQuery>> = step_query.map(Rc::new);
    rsx! {
        for (leaf_idx , leaf) in leaves.into_iter().enumerate() {
            {
                let text = leaf.span.slice(&raw_text);
                let is_suppressed_ref =
                    is_leaf_suppressed_ref(&raw_text, &leaf, card_id, &card_name);
                if is_suppressed_ref {
                    rsx! {
                        span { key: "leaf-{leaf_idx}", "{text}" }
                    }
                } else {
                    let leaf_span = leaf.span;
                    match leaf.entity {
                    EntitySpan::PlainText => rsx! {
                        span { key: "leaf-{leaf_idx}", "{text}" }
                    },
                    EntitySpan::Card { id, name } => {
                        let entity_rc = Rc::new(EntitySpan::Card {
                            id,
                            name: name.clone(),
                        });
                        let entity_click = Rc::clone(&entity_rc);
                        let entity_key = entity_rc;
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-card",
                                "data-entity-type": "card",
                                "data-card-id": "{id}",
                                "data-card-name": "{name}",
                                role: "button",
                                tabindex: "0",
                                onmouseenter: move |evt| {
                                    if id > 0 && !crate::bridge::is_coarse_touch_environment() {
                                        if let Some(sig) = hovered_card {
                                            let coords = evt.client_coordinates();
                                            show_hover_card_signal(sig, id, coords.x, coords.y);
                                        }
                                    }
                                },
                                onclick: move |evt| {
                                    evt.stop_propagation();
                                    if let Some(sig) = hovered_card {
                                        clear_hover_card_signal(sig);
                                    }
                                    if let Some(q) = active_query_for_entity(&entity_click) {
                                        active_query.set(Some(q));
                                    }
                                },
                                onkeydown: move |evt| {
                                    if is_activation_key(&evt) {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        if let Some(sig) = hovered_card {
                                            clear_hover_card_signal(sig);
                                        }
                                        if let Some(q) = active_query_for_entity(&entity_key) {
                                            active_query.set(Some(q));
                                        }
                                    }
                                },
                                "{text}"
                            }
                        }
                    }
                    EntitySpan::Archetype {
                        name,
                        setcode,
                        category_suffix,
                    } => {
                        let code = setcode.unwrap_or(0);
                        let entity_rc = Rc::new(EntitySpan::Archetype {
                            name: name.clone(),
                            setcode,
                            category_suffix: category_suffix.clone(),
                        });
                        let entity_click = Rc::clone(&entity_rc);
                        let entity_key = entity_rc;
                        let raw_for_click = Rc::clone(&raw_text);
                        let raw_for_key = Rc::clone(&raw_text);
                        let step_q_for_click = step_query_rc.clone();
                        let step_q_for_key = step_query_rc.clone();
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-archetype",
                                "data-entity-type": "archetype",
                                "data-archetype": "{name}",
                                "data-setcode": "0x{code:04x}",
                                "data-category": "{category_suffix}",
                                role: "button",
                                tabindex: "0",
                                title: "Click to view all \"{name}\" {category_suffix}",
                                onclick: move |evt| {
                                    evt.stop_propagation();
                                    let idx_rc = card_index_ctx.map(|sig| sig());
                                    if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                        &entity_click,
                                        &raw_for_click,
                                        leaf_span,
                                        step_zone_scope,
                                        step_is_cost_to_hand,
                                        step_q_for_click.as_deref(),
                                        idx_rc.as_deref(),
                                    ) {
                                        active_query.set(Some(q));
                                    }
                                },
                                onkeydown: move |evt| {
                                    if is_activation_key(&evt) {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        let idx_rc = card_index_ctx.map(|sig| sig());
                                        if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                            &entity_key,
                                            &raw_for_key,
                                            leaf_span,
                                            step_zone_scope,
                                            step_is_cost_to_hand,
                                            step_q_for_key.as_deref(),
                                            idx_rc.as_deref(),
                                        ) {
                                            active_query.set(Some(q));
                                        }
                                    }
                                },
                                "{text}"
                            }
                        }
                    }
                    EntitySpan::Token { name } => {
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-token",
                                "data-entity-type": "token",
                                "data-token-name": "{name}",
                                title: "Token: \"{name}\"",
                                "{text}"
                            }
                        }
                    }
                    EntitySpan::Counter { name } => {
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-counter",
                                "data-entity-type": "counter",
                                "data-counter-name": "{name}",
                                title: "Counter: \"{name}\"",
                                "{text}"
                            }
                        }
                    }
                    EntitySpan::Requirement { label, query } => {
                        let entity_rc = Rc::new(EntitySpan::Requirement {
                            label: label.clone(),
                            query,
                        });
                        let entity_click = Rc::clone(&entity_rc);
                        let entity_key = entity_rc;
                        let raw_for_click = Rc::clone(&raw_text);
                        let raw_for_key = Rc::clone(&raw_text);
                        let step_q_for_click = step_query_rc.clone();
                        let step_q_for_key = step_query_rc.clone();
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-requirement",
                                "data-entity-type": "requirement",
                                "data-label": "{label}",
                                role: "button",
                                tabindex: "0",
                                onclick: move |evt| {
                                    evt.stop_propagation();
                                    let idx_rc = card_index_ctx.map(|sig| sig());
                                    if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                        &entity_click,
                                        &raw_for_click,
                                        leaf_span,
                                        step_zone_scope,
                                        step_is_cost_to_hand,
                                        step_q_for_click.as_deref(),
                                        idx_rc.as_deref(),
                                    ) {
                                        active_query.set(Some(q));
                                    }
                                },
                                onkeydown: move |evt| {
                                    if is_activation_key(&evt) {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        let idx_rc = card_index_ctx.map(|sig| sig());
                                        if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                            &entity_key,
                                            &raw_for_key,
                                            leaf_span,
                                            step_zone_scope,
                                            step_is_cost_to_hand,
                                            step_q_for_key.as_deref(),
                                            idx_rc.as_deref(),
                                        ) {
                                            active_query.set(Some(q));
                                        }
                                    }
                                },
                                "{text}"
                            }
                        }
                    }
                    EntitySpan::QuickEffectMarker => rsx! {
                        span {
                            key: "leaf-{leaf_idx}",
                            class: "psct-badge psct-badge-quick",
                            "{text}"
                        }
                    },
                }
                }
            }
        }
    }
}

/// Annotates `text` for a `VisualStep` subject slice (delegates to `ygo_psct_core::ner`).
pub use ygo_psct_core::ner::annotate_step_subject_leaves;

/// Renders an arbitrary card/clause text snippet with annotated selectable entity spans (`PsctLeavesView`).
#[component]
pub fn AnnotatedTextSliceView(
    text: String,
    card_index: Signal<Rc<CardIndex>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
    #[props(default)] step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    #[props(default)] step_is_cost_to_hand: bool,
    #[props(default)] step_query: Option<CardQuery>,
) -> Element {
    let idx_rc = card_index();
    let leaves = annotate_step_subject_leaves(&text, step_query.as_ref(), &idx_rc);
    let raw_rc: Rc<str> = Rc::from(text.as_str());
    let card_name_rc: Rc<str> = Rc::from(card_name.as_str());
    rsx! {
        PsctLeavesView {
            raw_text: raw_rc,
            leaves,
            active_query,
            card_id,
            card_name: card_name_rc,
            step_zone_scope,
            step_is_cost_to_hand,
            step_query,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::card_dossier::{apply_recipe_row_selection, CardDossierView};
    use crate::components::card_hover_preview::tests::TestDom;
    use crate::components::card_svg::CardSvgView;
    use crate::components::duel_board::{
        resolve_active_effect_tab_index, resolve_or_compute_board_meta_cached, BoardMetaCacheEntry,
        CachedBoardMeta,
    };
    use dioxus::dioxus_core::VirtualDom;
    use std::cell::RefCell;
    use ygo_psct_core::gist::{extract_card_gist, CardGist};
    use ygo_psct_core::types::{Attribute, CardType, PsctCohort, Race};

    const FORBIDDEN_HOVER_LISTENERS: &[&str] = &[
        "mouseenter",
        "mouseover",
        "pointerenter",
        "mouseleave",
        "mouseout",
        "pointerleave",
    ];

    fn make_modern_card(id: u32, name: &str, card_type: CardType, desc: &str) -> CardData {
        let mut card = CardData {
            id,
            name: name.to_string(),
            desc: desc.to_string(),
            card_type,
            atk: 2500,
            def: 2000,
            level: 8,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 1500,
        };
        card.set_psct_cohort(PsctCohort::ModernPsct);
        card
    }

    fn has_class(dom: &TestDom, id: usize, class_name: &str) -> bool {
        dom.attr(id, "class")
            .is_some_and(|cls| cls.split_whitespace().any(|c| c == class_name))
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct InspectorStateSnapshot {
        active_step_idx: Option<usize>,
        active_step_range: (usize, usize),
        active_effect_span: Option<Span>,
        active_conjunction: Option<ConjunctionKind>,
        timing_guide_open: bool,
        is_playing: bool,
        selection_version: u32,
        branch_step_filter: Option<Vec<usize>>,
        active_passive_bullet: Option<PassiveBulletSelection>,
    }

    enum InspectorAction {
        ClickBlock {
            start: usize,
            count: usize,
            span_override: Option<Span>,
        },
        ClickNumberedEffect {
            start: usize,
            count: usize,
            span_override: Option<Span>,
            with_board_meta: bool,
        },
        ClickPassiveBullet {
            block_span: Span,
            bullet_idx: usize,
        },
        ToggleConjunctionChip(ConjunctionKind),
        ToggleConjunctionGuideRow(ConjunctionKind),
        ToggleTimingGuideSummary,
        ExternalDossierRecipe(usize),
        ExternalBoardSelect {
            step_idx: Option<usize>,
            step_range: (usize, usize),
            effect_span: Option<Span>,
        },
    }

    type ActionRunner = Rc<RefCell<Option<Box<dyn FnMut(InspectorAction) -> bool>>>>;

    #[derive(Props, Clone)]
    struct InspectorSyncHarnessProps {
        card: CardData,
        document: Rc<CardDocument>,
        gist: Rc<CardGist>,
        visual_steps: Rc<[VisualStep]>,
        board_meta: Rc<CachedBoardMeta>,
        card_index: Rc<CardIndex>,
        include_svg: bool,
        include_dossier: bool,
        snapshot: Rc<RefCell<InspectorStateSnapshot>>,
        runner: ActionRunner,
    }

    impl PartialEq for InspectorSyncHarnessProps {
        fn eq(&self, other: &Self) -> bool {
            self.card.id == other.card.id
                && self.include_svg == other.include_svg
                && self.include_dossier == other.include_dossier
        }
    }

    #[component]
    fn InspectorSyncHarness(props: InspectorSyncHarnessProps) -> Element {
        let card_index = use_signal(|| Rc::clone(&props.card_index));
        let mut active_step_idx = use_signal(|| (!props.visual_steps.is_empty()).then_some(0usize));
        let mut active_step_range = use_signal(|| {
            if props.visual_steps.is_empty() {
                (0usize, 0usize)
            } else {
                (0usize, 1usize)
            }
        });
        let mut active_effect_span = use_signal(|| None::<Span>);
        let active_conjunction = use_signal(|| None::<ConjunctionKind>);
        let timing_guide_open = use_signal(|| false);
        let active_query = use_signal(|| None::<ActiveRequirementQuery>);
        let is_playing = use_signal(|| true);
        let selection_version = use_signal(|| 0u32);
        let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
        let mut active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);

        *props.snapshot.borrow_mut() = InspectorStateSnapshot {
            active_step_idx: active_step_idx(),
            active_step_range: active_step_range(),
            active_effect_span: active_effect_span(),
            active_conjunction: active_conjunction(),
            timing_guide_open: timing_guide_open(),
            is_playing: is_playing(),
            selection_version: selection_version(),
            branch_step_filter: branch_step_filter().map(|s| s.to_vec()),
            active_passive_bullet: active_passive_bullet(),
        };

        let steps_cb = Rc::clone(&props.visual_steps);
        let gist_cb = Rc::clone(&props.gist);
        let meta_cb = Rc::clone(&props.board_meta);
        let card_id = props.card.id;
        *props.runner.borrow_mut() = Some(Box::new(move |action: InspectorAction| match action {
            InspectorAction::ClickBlock {
                start,
                count,
                span_override,
            } => {
                active_passive_bullet.set(None);
                apply_clause_step_selection(
                    &steps_cb,
                    start,
                    count,
                    Some(selection_version),
                    active_step_idx,
                    active_step_range,
                    Some(active_effect_span),
                    span_override,
                    active_conjunction,
                )
            }
            InspectorAction::ClickNumberedEffect {
                start,
                count,
                span_override,
                with_board_meta,
            } => apply_numbered_effect_selection(
                &steps_cb,
                with_board_meta.then_some(meta_cb.as_ref()),
                card_id,
                start,
                count,
                Some(selection_version),
                active_step_idx,
                active_step_range,
                Some(active_effect_span),
                span_override,
                active_conjunction,
                Some(branch_step_filter),
                Some(active_passive_bullet),
            ),
            InspectorAction::ClickPassiveBullet {
                block_span,
                bullet_idx,
            } => {
                apply_passive_bullet_selection(
                    card_id,
                    block_span,
                    bullet_idx,
                    Some(selection_version),
                    active_step_idx,
                    active_step_range,
                    Some(active_effect_span),
                    active_conjunction,
                    Some(active_passive_bullet),
                );
                true
            }
            InspectorAction::ToggleConjunctionChip(kind) => {
                apply_conjunction_chip_toggle(active_conjunction, Some(timing_guide_open), kind);
                true
            }
            InspectorAction::ToggleConjunctionGuideRow(kind) => {
                apply_conjunction_toggle(active_conjunction, kind);
                true
            }
            InspectorAction::ToggleTimingGuideSummary => {
                apply_timing_guide_summary_toggle(timing_guide_open, active_conjunction);
                true
            }
            InspectorAction::ExternalDossierRecipe(recipe_idx) => {
                let recipe = &gist_cb.recipes[recipe_idx];
                apply_recipe_row_selection(
                    &steps_cb,
                    &meta_cb,
                    card_id,
                    recipe.block_span,
                    recipe.step_start,
                    recipe.step_count,
                    active_effect_span,
                    active_step_idx,
                    active_step_range,
                    Some(branch_step_filter),
                    Some(active_passive_bullet),
                    Some(selection_version),
                );
                true
            }
            InspectorAction::ExternalBoardSelect {
                step_idx,
                step_range,
                effect_span,
            } => {
                active_passive_bullet.set(None);
                active_effect_span.set(effect_span);
                active_step_idx.set(step_idx);
                active_step_range.set(step_range);
                true
            }
        }));

        rsx! {
            div { id: "inspector-test-root",
                PsctInspectorView {
                    card: props.card.clone(),
                    document: Rc::clone(&props.document),
                    visual_steps: Rc::clone(&props.visual_steps),
                    active_step_idx,
                    active_step_range,
                    active_conjunction,
                    timing_guide_open: Some(timing_guide_open),
                    active_query,
                    selection_version: Some(selection_version),
                    active_effect_span: Some(active_effect_span),
                    board_meta: Some(Rc::clone(&props.board_meta)),
                    branch_step_filter: Some(branch_step_filter),
                    active_passive_bullet: Some(active_passive_bullet),
                }
                if props.include_svg {
                    CardSvgView {
                        card: props.card.clone(),
                        document: Rc::clone(&props.document),
                        visual_steps: Rc::clone(&props.visual_steps),
                        art_url: None,
                        active_step_idx,
                        active_step_range,
                        active_conjunction,
                        timing_guide_open: Some(timing_guide_open),
                        active_query,
                        selection_version: Some(selection_version),
                        active_effect_span: Some(active_effect_span),
                        board_meta: Some(Rc::clone(&props.board_meta)),
                        branch_step_filter: Some(branch_step_filter),
                        active_passive_bullet: Some(active_passive_bullet),
                        on_toggle_link_marker: move |_| {},
                    }
                }
                if props.include_dossier {
                    CardDossierView {
                        card: props.card.clone(),
                        gist: Rc::clone(&props.gist),
                        visual_steps: Rc::clone(&props.visual_steps),
                        card_index,
                        archetype_sections: Rc::from(Vec::new()),
                        active_step_idx,
                        active_step_range,
                        active_effect_span,
                        active_query,
                        selection_version: Some(selection_version),
                        search_query: String::new(),
                        document: Some(Rc::clone(&props.document)),
                        board_meta: Some(Rc::clone(&props.board_meta)),
                        branch_step_filter: Some(branch_step_filter),
                        active_passive_bullet: Some(active_passive_bullet),
                    }
                }
            }
        }
    }

    struct InspectorFixture {
        card: CardData,
        doc: Rc<CardDocument>,
        gist: Rc<CardGist>,
        steps: Rc<[VisualStep]>,
        meta: Rc<CachedBoardMeta>,
        index: Rc<CardIndex>,
    }

    fn build_fixture(card: CardData) -> InspectorFixture {
        let index = Rc::new(CardIndex::from_cards_and_archetypes(
            vec![
                card.clone(),
                make_modern_card(
                    46986414,
                    "Dark Magician",
                    CardType::MONSTER | CardType::NORMAL,
                    "The ultimate wizard in terms of attack and defense.",
                ),
            ],
            Vec::new(),
        ));
        let doc = Rc::new(ygo_psct_core::compile_card(&card, Some(&index)));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = Rc::new(extract_card_gist(&card, &doc, &steps_vec));
        let steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let cache = RefCell::new(None::<BoardMetaCacheEntry>);
        let meta = resolve_or_compute_board_meta_cached(
            &cache,
            Some(&doc),
            Some(&gist),
            &steps,
            Some(card.card_type),
            None,
        );
        InspectorFixture {
            card,
            doc,
            gist,
            steps,
            meta,
            index,
        }
    }

    fn dispatch_action(
        vdom: &mut VirtualDom,
        dom: &mut TestDom,
        runner: &ActionRunner,
        action: InspectorAction,
    ) -> bool {
        let applied = vdom.in_scope(dioxus::dioxus_core::ScopeId::ROOT, || {
            runner
                .borrow_mut()
                .as_mut()
                .expect("harness runner initialized")(action)
        });
        vdom.render_immediate(dom);
        applied
    }

    fn is_interactive_aria_element(dom: &TestDom, id: usize) -> bool {
        let tag = dom.tag(id).unwrap_or("");
        if tag.eq_ignore_ascii_case("button")
            || tag.eq_ignore_ascii_case("summary")
            || tag.eq_ignore_ascii_case("a")
        {
            return true;
        }
        matches!(dom.attr(id, "role"), Some("button" | "tab"))
            || dom.attr(id, "tabindex") == Some("0")
    }

    fn assert_no_nested_interactive_controls(
        dom: &TestDom,
        node_id: usize,
        interactive_ancestor: Option<usize>,
        label: &str,
    ) {
        let is_interactive = is_interactive_aria_element(dom, node_id);
        if is_interactive {
            if let Some(anc_id) = interactive_ancestor {
                panic!(
                    "{label}: WCAG 4.1.2 violation — nested interactive element tag={:?} class={:?} role={:?} inside ancestor tag={:?} class={:?} role={:?}",
                    dom.tag(node_id),
                    dom.attr(node_id, "class"),
                    dom.attr(node_id, "role"),
                    dom.tag(anc_id),
                    dom.attr(anc_id, "class"),
                    dom.attr(anc_id, "role"),
                );
            }
        }
        let next_ancestor = if is_interactive {
            Some(node_id)
        } else {
            interactive_ancestor
        };
        for &child_id in dom.children(node_id) {
            assert_no_nested_interactive_controls(dom, child_id, next_ancestor, label);
        }
    }

    fn assert_strictly_click_based_subtree(dom: &TestDom, root: usize, label: &str) {
        assert_no_nested_interactive_controls(dom, root, None, label);

        for el_id in dom.all_element_ids(root) {
            let listeners = dom.listeners(el_id);
            let is_card_entity = has_class(dom, el_id, "psct-entity-card");
            for &forbidden in FORBIDDEN_HOVER_LISTENERS {
                if is_card_entity && forbidden == "mouseenter" {
                    // Card-reference pills share the global floating CardHoverPreview tooltip
                    // across all panels (.mdm-card-tile, .visual-steps-list, inspector, SVG),
                    // without mutating selection state.
                    continue;
                }
                assert!(
                    !listeners.contains(&forbidden),
                    "{label}: element class={:?} must NOT register hover listener '{forbidden}' (listeners={listeners:?})",
                    dom.attr(el_id, "class")
                );
            }
            if dom.attr(el_id, "role") == Some("button") {
                assert!(
                    listeners.contains(&"click"),
                    "{label}: role=button element class={:?} must register click listener",
                    dom.attr(el_id, "class")
                );
                assert!(
                    listeners.contains(&"keydown"),
                    "{label}: role=button element class={:?} must register keydown listener",
                    dom.attr(el_id, "class")
                );
                assert_eq!(
                    dom.attr(el_id, "tabindex"),
                    Some("0"),
                    "{label}: role=button element class={:?} must be keyboard focusable",
                    dom.attr(el_id, "class")
                );
            }
            // Inline clause spans must NEVER act as word-level role="button" click traps:
            // box-level selection lives on .psct-block / .psct-bullet-item so plain text clicks
            // bubble cleanly without colliding with inline entity/conjunction links.
            if has_class(dom, el_id, "psct-condition")
                || has_class(dom, el_id, "psct-cost")
                || has_class(dom, el_id, "psct-subclause")
            {
                assert_eq!(
                    dom.attr(el_id, "role"),
                    None,
                    "{label}: clause span class={:?} must not expose word-level role=button",
                    dom.attr(el_id, "class")
                );
                assert!(
                    !listeners.contains(&"click"),
                    "{label}: clause span class={:?} must let pointer clicks bubble to enclosing box",
                    dom.attr(el_id, "class")
                );
            }
            // Every NumberedEffect box (active or passive) must accept box-level clicks directly.
            if has_class(dom, el_id, "psct-effect") {
                assert!(
                    has_class(dom, el_id, "psct-block-selectable"),
                    "{label}: .psct-effect must carry .psct-block-selectable"
                );
                assert!(
                    listeners.contains(&"click"),
                    "{label}: .psct-effect box must register a box-level click listener"
                );
            }
        }
    }

    #[test]
    fn card_effect_panel_and_svg_lore_have_no_hover_selection_listeners_and_expose_click_and_keyboard_controls(
    ) {
        let cases = [
            (
                "Dragoon (material + passive + active + conjunction + card entity)",
                make_modern_card(
                    37818794,
                    "Red-Eyes Dark Dragoon",
                    CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                    "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.",
                ),
            ),
            (
                "Triple Tactics Talent (modal bullets + restriction)",
                make_modern_card(
                    25311006,
                    "Triple Tactics Talent",
                    CardType::SPELL,
                    "If your opponent has activated a monster effect during your Main Phase this turn: Activate 1 of these effects;\n● Draw 2 cards.\n● Take control of 1 monster your opponent controls until the End Phase.\n● Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.\nYou can only activate 1 \"Triple Tactics Talent\" per turn.",
                ),
            ),
            (
                "Inherent Summon + Summon Condition + Restriction",
                make_modern_card(
                    72989439,
                    "Black Luster Soldier - Envoy of the Beginning",
                    CardType::MONSTER | CardType::EFFECT,
                    "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by banishing 1 LIGHT and 1 DARK monster from your GY. Once per turn, you can activate 1 of these effects.\n● Target 1 monster on the field; banish it. This card cannot attack the turn this effect is activated.\n● If this attacking card destroys an opponent's monster by battle: It can make a second attack in a row.",
                ),
            ),
        ];

        for (label, card) in cases {
            let InspectorFixture {
                card,
                doc,
                gist,
                steps,
                meta,
                index,
            } = build_fixture(card);
            let snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
            let runner: ActionRunner = Rc::new(RefCell::new(None));
            let mut vdom = VirtualDom::new_with_props(
                InspectorSyncHarness,
                InspectorSyncHarnessProps {
                    card,
                    document: doc,
                    gist,
                    visual_steps: steps,
                    board_meta: meta,
                    card_index: index,
                    include_svg: true,
                    include_dossier: false,
                    snapshot: snap,
                    runner,
                },
            );
            let mut dom = TestDom::new();
            vdom.rebuild(&mut dom);

            let inspector_id = *dom
                .find_by_attr(0, "id", Some("psct-inspector-center"))
                .first()
                .expect("PsctInspectorView root must render");
            assert_strictly_click_based_subtree(&dom, inspector_id, label);

            let lore_boxes = dom.find_by_class(0, "ygo-lore-box");
            assert!(
                !lore_boxes.is_empty(),
                "{label}: CardSvgView must render .ygo-lore-box"
            );
            for lore_id in lore_boxes {
                assert_strictly_click_based_subtree(&dom, lore_id, label);
            }

            // Timing Words Guide rows must be semantic <button> controls without hover handlers.
            let guide_buttons = dom.find_by_tag(inspector_id, "button");
            let timing_items = dom.find_by_class(inspector_id, "timing-guide-item");
            assert_eq!(timing_items.len(), TIMING_GUIDE_ITEMS.len());
            for &btn_id in &timing_items {
                assert!(
                    guide_buttons.contains(&btn_id),
                    "{label}: .timing-guide-item must be a semantic <button> element"
                );
                assert!(dom.listeners(btn_id).contains(&"click"));
                assert!(dom.attr(btn_id, "aria-pressed").is_some());
            }
        }
    }

    #[test]
    fn click_selection_updates_active_clause_stops_playback_and_syncs_with_dossier_and_duel_board()
    {
        let dragoon = make_modern_card(
            37818794,
            "Red-Eyes Dark Dragoon",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.",
        );
        let InspectorFixture {
            card,
            doc,
            gist,
            steps,
            meta,
            index,
        } = build_fixture(dragoon);
        let snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card,
                document: Rc::clone(&doc),
                gist: Rc::clone(&gist),
                visual_steps: Rc::clone(&steps),
                board_meta: Rc::clone(&meta),
                card_index: index,
                include_svg: false,
                include_dossier: true,
                snapshot: Rc::clone(&snap),
                runner: Rc::clone(&runner),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let inspector_id = *dom
            .find_by_attr(0, "id", Some("psct-inspector-center"))
            .first()
            .expect("inspector root");
        let recipes_id = *dom
            .find_by_attr(0, "id", Some("dossier-effect-recipes"))
            .first()
            .expect("dossier recipes");

        let passive_recipe_idx = gist
            .recipes
            .iter()
            .position(|r| r.step_count == 0)
            .expect("passive protection recipe");
        let active_recipes: Vec<usize> = gist
            .recipes
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.step_count > 0).then_some(i))
            .collect();
        assert!(active_recipes.len() >= 2);
        let second_active_recipe = &gist.recipes[active_recipes[1]];

        // 1. Non-selectable target (0 steps, no span override) must be a no-op and keep playback untouched.
        let noop_applied = dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: 0,
                count: 0,
                span_override: None,
            },
        );
        assert!(!noop_applied);
        assert!(snap.borrow().is_playing);

        // 2. Pin a conjunction, then click the second active effect box (matching Card Dossier / Duel Board):
        //    must stop playback, clear pinned conjunction, select the effect's entry frame (not smear all steps),
        //    highlight the effect box + trigger aria-pressed="true", sync CardDossierView, and resolve Duel Board tab.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionChip(ConjunctionKind::Then),
        );
        assert_eq!(
            snap.borrow().active_conjunction,
            Some(ConjunctionKind::Then)
        );
        assert!(snap.borrow().timing_guide_open);

        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: second_active_recipe.step_start,
                count: second_active_recipe.step_count,
                span_override: Some(second_active_recipe.block_span),
            },
        ));
        {
            let st = snap.borrow();
            assert!(
                st.is_playing,
                "clicking an effect box must keep autoplay running instead of pausing"
            );
            assert!(
                st.selection_version >= 1,
                "clicking an effect box must notify playback to re-resolve stops for the new selection"
            );
            assert_eq!(
                st.active_conjunction, None,
                "clicking an effect box must clear any previously pinned conjunction"
            );
            assert!(
                st.timing_guide_open,
                "clicking an effect box must not force an open Timing Words Guide closed"
            );
            assert_eq!(st.active_effect_span, Some(second_active_recipe.block_span));
            assert_eq!(st.active_step_idx, Some(second_active_recipe.step_start));
            assert_eq!(
                st.active_step_range,
                resolve_highlighted_step_range(&steps, second_active_recipe.step_start, 1),
                "clicking an effect box must select its entry frame, matching Card Dossier and Duel Board"
            );

            let dossier_rows = dom.find_by_class(recipes_id, "dossier-recipe-row");
            assert!(
                has_class(&dom, dossier_rows[active_recipes[1]], "active"),
                "clicking Effect 2 box must sync the active Effect Recipe row in CardDossierView"
            );
            let board_tab_idx = resolve_active_effect_tab_index(
                &meta.actionable_tabs,
                st.active_effect_span,
                st.active_step_range,
                st.active_step_idx,
                steps.len(),
            );
            assert_eq!(
                board_tab_idx.map(|i| meta.actionable_tabs[i].block_span),
                Some(second_active_recipe.block_span),
                "clicking Effect 2 box must resolve to Effect 2's Duel Board tab"
            );
        }

        // 3. Re-clicking the already-selected effect box keeps selection stable (consistent with Dossier & Duel Board).
        let before_reclick = snap.borrow().clone();
        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: second_active_recipe.step_start,
                count: second_active_recipe.step_count,
                span_override: Some(second_active_recipe.block_span),
            },
        ));
        assert_eq!(*snap.borrow(), before_reclick);

        // 4. Clicking a 0-step passive effect box activates ONLY that passive block, sets accurate
        //    aria-pressed="true" on its trigger (with zero stale nested role="button" aria-pressed="false"),
        //    clears active step signals, and syncs CardDossierView.
        let passive_span = gist.recipes[passive_recipe_idx].block_span;
        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: 0,
                count: 0,
                span_override: Some(passive_span),
            },
        ));
        {
            let st = snap.borrow();
            assert_eq!(st.active_effect_span, Some(passive_span));
            assert_eq!(st.active_step_idx, None);
            assert_eq!(st.active_step_range, (0, 0));

            let active_clauses: Vec<usize> = dom
                .find_by_class(inspector_id, "clause-step-active")
                .into_iter()
                .filter(|&id| {
                    has_class(&dom, id, "psct-condition")
                        || has_class(&dom, id, "psct-cost")
                        || has_class(&dom, id, "psct-subclause")
                })
                .collect();
            assert!(
                active_clauses.is_empty(),
                "selecting a passive effect must not leave step-bearing clauses highlighted"
            );

            // Exactly one .psct-effect-num must report aria-pressed="true", and it must belong
            // to the selected passive effect block.
            let effect_nums = dom.find_by_class(inspector_id, "psct-effect-num");
            let pressed_nums: Vec<usize> = effect_nums
                .iter()
                .copied()
                .filter(|&id| dom.attr(id, "aria-pressed") == Some("true"))
                .collect();
            assert_eq!(
                pressed_nums.len(),
                1,
                "exactly one effect trigger must have aria-pressed=\"true\" when passive effect is selected"
            );
            let passive_blocks: Vec<usize> = dom
                .find_by_class(inspector_id, "psct-effect")
                .into_iter()
                .filter(|&id| {
                    dom.attr(id, "data-block-span")
                        == Some(format!("{}..{}", passive_span.start, passive_span.end).as_str())
                })
                .collect();
            assert_eq!(passive_blocks.len(), 1);
            assert!(has_class(&dom, passive_blocks[0], "clause-step-active"));
            let passive_inner_buttons: Vec<usize> = dom
                .all_element_ids(passive_blocks[0])
                .into_iter()
                .filter(|&id| dom.attr(id, "role") == Some("button"))
                .collect();
            assert!(
                passive_inner_buttons.contains(&pressed_nums[0]),
                "the selected passive effect's trigger must be the aria-pressed=\"true\" button"
            );
            for &btn_id in &passive_inner_buttons {
                if has_class(&dom, btn_id, "psct-effect-num") {
                    assert_eq!(dom.attr(btn_id, "aria-pressed"), Some("true"));
                }
            }

            let dossier_rows = dom.find_by_class(recipes_id, "dossier-recipe-row");
            assert!(has_class(&dom, dossier_rows[passive_recipe_idx], "active"));
        }

        // 5. Verify modal bullet box selection and accurate bullet marker aria-pressed on Triple Tactics Talent.
        let ttt = make_modern_card(
            25311006,
            "Triple Tactics Talent",
            CardType::SPELL,
            "If your opponent has activated a monster effect during your Main Phase this turn: Activate 1 of these effects;\n● Draw 2 cards.\n● Take control of 1 monster your opponent controls until the End Phase.\n● Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.\nYou can only activate 1 \"Triple Tactics Talent\" per turn.",
        );
        let ttt_fix = build_fixture(ttt);
        let ttt_snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let ttt_runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut ttt_vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card: ttt_fix.card,
                document: Rc::clone(&ttt_fix.doc),
                gist: Rc::clone(&ttt_fix.gist),
                visual_steps: Rc::clone(&ttt_fix.steps),
                board_meta: Rc::clone(&ttt_fix.meta),
                card_index: ttt_fix.index,
                include_svg: false,
                include_dossier: false,
                snapshot: Rc::clone(&ttt_snap),
                runner: Rc::clone(&ttt_runner),
            },
        );
        let mut ttt_dom = TestDom::new();
        ttt_vdom.rebuild(&mut ttt_dom);
        let ttt_insp = *ttt_dom
            .find_by_attr(0, "id", Some("psct-inspector-center"))
            .first()
            .expect("TTT inspector root");
        assert_strictly_click_based_subtree(&ttt_dom, ttt_insp, "Triple Tactics Talent");

        let bullets = ttt_dom.find_by_class(ttt_insp, "psct-bullet-item");
        assert_eq!(bullets.len(), 3);
        let b2_start: usize = ttt_dom
            .attr(bullets[1], "data-step-start")
            .unwrap()
            .parse()
            .unwrap();
        let b2_count: usize = ttt_dom
            .attr(bullets[1], "data-step-count")
            .unwrap()
            .parse()
            .unwrap();
        assert!(b2_count > 0);
        let ttt_eff_span = ttt_fix.gist.recipes[0].block_span;
        assert!(dispatch_action(
            &mut ttt_vdom,
            &mut ttt_dom,
            &ttt_runner,
            InspectorAction::ClickBlock {
                start: b2_start,
                count: b2_count,
                span_override: Some(ttt_eff_span),
            },
        ));
        let markers = ttt_dom.find_by_class(ttt_insp, "psct-bullet-marker");
        assert_eq!(markers.len(), 3);
        assert_eq!(ttt_dom.attr(markers[0], "aria-pressed"), Some("false"));
        assert_eq!(ttt_dom.attr(markers[1], "aria-pressed"), Some("true"));
        assert_eq!(ttt_dom.attr(markers[2], "aria-pressed"), Some("false"));
        let updated_bullets = ttt_dom.find_by_class(ttt_insp, "psct-bullet-item");
        assert!(has_class(
            &ttt_dom,
            updated_bullets[1],
            "clause-step-active"
        ));
    }

    #[test]
    fn conjunction_click_toggle_timing_guide_sync_and_external_selection_reset() {
        let card = make_modern_card(
            37818794,
            "Red-Eyes Dark Dragoon",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, then destroy that card.",
        );
        let InspectorFixture {
            card,
            doc,
            gist,
            steps,
            meta,
            index,
        } = build_fixture(card);
        let snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card,
                document: doc,
                gist: Rc::clone(&gist),
                visual_steps: steps,
                board_meta: meta,
                card_index: index,
                include_svg: false,
                include_dossier: true,
                snapshot: Rc::clone(&snap),
                runner: Rc::clone(&runner),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let inspector_id = *dom
            .find_by_attr(0, "id", Some("psct-inspector-center"))
            .first()
            .expect("inspector root");

        // Initially no pinned conjunction and Timing Words Guide disclosure is closed.
        let is_details_open =
            |dom: &TestDom, id: usize| dom.attr(id, "open").is_some_and(|v| v != "false");
        assert_eq!(snap.borrow().active_conjunction, None);
        assert!(!snap.borrow().timing_guide_open);
        let details_id = *dom
            .find_by_class(inspector_id, "conjunction-matrix")
            .first()
            .expect("Timing Words Guide <details>");
        assert!(!is_details_open(&dom, details_id));

        // 1. Regression for decoupled guide state: manually open via <summary>, pin a row ("Then"),
        //    then unpin that same row -> <details> MUST remain open under the user's cursor!
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleTimingGuideSummary,
        );
        assert!(is_details_open(&dom, details_id));
        assert_eq!(snap.borrow().active_conjunction, None);

        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionGuideRow(ConjunctionKind::Then),
        );
        assert!(is_details_open(&dom, details_id));
        assert_eq!(
            snap.borrow().active_conjunction,
            Some(ConjunctionKind::Then)
        );
        let guide_row_then = *dom
            .find_by_attr(inspector_id, "data-conj-row", Some("Then"))
            .first()
            .expect("Then timing guide row");
        assert_eq!(dom.attr(guide_row_then, "aria-pressed"), Some("true"));

        // Unpinning the row inside the guide MUST keep <details> open!
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionGuideRow(ConjunctionKind::Then),
        );
        assert_eq!(snap.borrow().active_conjunction, None);
        assert!(
            is_details_open(&dom, details_id),
            "unpinning a .timing-guide-item row must NOT collapse the open Timing Words Guide"
        );
        assert_eq!(dom.attr(guide_row_then, "aria-pressed"), Some("false"));

        // Closing via <summary> collapses the guide cleanly.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleTimingGuideSummary,
        );
        assert!(!is_details_open(&dom, details_id));

        // 2. Clicking a .psct-conjunction chip ("and if you do") in card text pins it, opens the
        //    Timing Words Guide, and highlights matching pills + guide row.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionChip(ConjunctionKind::AndIfYouDo),
        );
        assert_eq!(
            snap.borrow().active_conjunction,
            Some(ConjunctionKind::AndIfYouDo)
        );
        assert!(is_details_open(&dom, details_id));
        let active_pills = dom.find_by_class(inspector_id, "conj-active");
        assert!(
            !active_pills.is_empty()
                && active_pills
                    .iter()
                    .all(|&id| dom.attr(id, "data-conjunction") == Some("AndIfYouDo")),
            "clicking 'and if you do' must mark matching .psct-conjunction pills active"
        );
        let guide_row_aiyd = *dom
            .find_by_attr(inspector_id, "data-conj-row", Some("AndIfYouDo"))
            .first()
            .expect("AndIfYouDo timing guide row");
        assert!(has_class(&dom, guide_row_aiyd, "conj-row-active"));
        assert_eq!(dom.attr(guide_row_aiyd, "aria-pressed"), Some("true"));

        // 3. Clicking a different conjunction chip ("then") switches cleanly while keeping guide open.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionChip(ConjunctionKind::Then),
        );
        assert_eq!(
            snap.borrow().active_conjunction,
            Some(ConjunctionKind::Then)
        );
        assert!(is_details_open(&dom, details_id));
        assert_eq!(dom.attr(guide_row_aiyd, "aria-pressed"), Some("false"));

        // 4. Clicking <summary> while pinned closes the guide AND clears active_conjunction.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleTimingGuideSummary,
        );
        assert_eq!(snap.borrow().active_conjunction, None);
        assert!(!is_details_open(&dom, details_id));
        assert!(dom.find_by_class(inspector_id, "conj-active").is_empty());

        // 5. Pin a conjunction, then simulate an external selection from CardDossierView:
        //    PsctInspectorView's sync effect must clear the stale pinned conjunction automatically
        //    WITHOUT slamming the open Timing Words Guide shut.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionChip(ConjunctionKind::Also),
        );
        assert_eq!(
            snap.borrow().active_conjunction,
            Some(ConjunctionKind::Also)
        );
        assert!(is_details_open(&dom, details_id));

        let target_recipe_idx = gist.recipes.len().saturating_sub(1);
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ExternalDossierRecipe(target_recipe_idx),
        );
        vdom.render_immediate(&mut dom);
        assert_eq!(
            snap.borrow().active_conjunction,
            None,
            "selecting a different effect in CardDossierView must clear any pinned conjunction"
        );
        assert!(
            is_details_open(&dom, details_id),
            "external selection change must clear stale pin without forcing Timing Words Guide closed"
        );

        // 6. Pin a conjunction, then simulate an external Duel Board step change:
        //    must also clear the pinned conjunction while keeping the open guide stable.
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ToggleConjunctionGuideRow(ConjunctionKind::And),
        );
        assert_eq!(snap.borrow().active_conjunction, Some(ConjunctionKind::And));
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ExternalBoardSelect {
                step_idx: Some(0),
                step_range: (0, 1),
                effect_span: None,
            },
        );
        vdom.render_immediate(&mut dom);
        assert_eq!(
            snap.borrow().active_conjunction,
            None,
            "selecting a different step in DuelBoardView must clear any pinned conjunction"
        );
        assert!(is_details_open(&dom, details_id));
    }

    #[test]
    fn single_passive_effect_card_syncs_default_active_state_between_inspector_and_svg_lore() {
        // First of the Dragons: 0 playable VisualSteps and a single passive NumberedEffect.
        // Both PsctInspectorView and CardSvgView must highlight that passive block by default
        // with matching `clause-step-active` and `.psct-effect-num[aria-pressed="true"]`.
        let first_of_dragons = make_modern_card(
            10817524,
            "First of the Dragons",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "2 Normal Monsters\nMust be Fusion Summoned and cannot be Special Summoned by other ways. You can only control 1 \"First of the Dragons\". This card cannot be destroyed by battle, except by battle with a Normal Monster, and is unaffected by other monsters' effects.",
        );
        let InspectorFixture {
            card,
            doc,
            gist,
            steps,
            meta,
            index,
        } = build_fixture(first_of_dragons);
        assert!(
            steps.is_empty(),
            "First of the Dragons should have 0 playable visual steps"
        );

        let mut cursor = 0usize;
        let pend_idx = index_blocks_with_offset(&doc.pendulum_blocks, &mut cursor);
        let mon_idx = index_blocks_with_offset(&doc.monster_blocks, &mut cursor);
        let expected_span = compute_default_passive_span(&pend_idx, &mon_idx, &steps)
            .expect("single passive effect card must resolve a default_passive_span");
        let expected_span_attr = format!("{}..{}", expected_span.start, expected_span.end);

        let snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card,
                document: doc,
                gist,
                visual_steps: steps,
                board_meta: meta,
                card_index: index,
                include_svg: true,
                include_dossier: false,
                snapshot: snap,
                runner,
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let inspector_id = *dom
            .find_by_attr(0, "id", Some("psct-inspector-center"))
            .first()
            .expect("PsctInspectorView root must render");
        let lore_id = *dom
            .find_by_class(0, "ygo-lore-box")
            .first()
            .expect("CardSvgView .ygo-lore-box must render");

        for (panel_label, root_id) in [
            ("PsctInspectorView", inspector_id),
            ("CardSvgView .ygo-lore-box", lore_id),
        ] {
            let effects = dom.find_by_class(root_id, "psct-effect");
            assert_eq!(
                effects.len(),
                1,
                "{panel_label}: expected single passive .psct-effect block"
            );
            assert_eq!(
                dom.attr(effects[0], "data-block-span"),
                Some(expected_span_attr.as_str()),
                "{panel_label}: passive effect span must match compute_default_passive_span"
            );
            assert_eq!(
                dom.attr(effects[0], "data-step-count"),
                Some("0"),
                "{panel_label}: passive effect must carry data-step-count=\"0\""
            );
            assert!(
                has_class(&dom, effects[0], "clause-step-active"),
                "{panel_label}: single passive effect must render with .clause-step-active by default"
            );

            let nums = dom.find_by_class(effects[0], "psct-effect-num");
            assert_eq!(nums.len(), 1);
            assert_eq!(
                dom.attr(nums[0], "aria-pressed"),
                Some("true"),
                "{panel_label}: single passive effect trigger must render aria-pressed=\"true\" by default"
            );
        }
    }

    #[test]
    fn modal_numbered_effect_click_preserves_active_branch_parity_with_dossier_and_duel_board() {
        // Cyberdark Invasion (1157683): 0-step preamble modal effect where Effect ① starts at
        // step 0 (Bullet 1A's cost step) and Bullet 1B starts later. Clicking Effect ①'s box or
        // `①` trigger while Option 1B is active must preserve Option 1B and match CardDossierView
        // and DuelBoardView 1:1, whereas clicking Bullet 1A explicitly switches to Option 1A.
        let invasion = make_modern_card(
            1157683,
            "Cyberdark Invasion",
            CardType::TRAP | CardType::CONTINUOUS,
            "Once per turn: You can activate 1 of these effects;\n● Target 1 \"Cyberdark\" Effect Monster you control; equip 1 Dragon or Machine monster from either GY to it as an Equip Spell that gives it 1000 ATK.\n● Send 1 Equip Card you control equipped to a Machine monster to the GY; destroy 1 card your opponent controls.\nYou can only use each effect of \"Cyberdark Invasion\" once per turn.",
        );
        let InspectorFixture {
            card,
            doc,
            gist,
            steps,
            meta,
            index,
        } = build_fixture(invasion);

        let modal_group = meta
            .modal_groups
            .first()
            .expect("Cyberdark Invasion must detect a ModalBranchGroup");
        assert!(
            modal_group.branches.len() >= 2,
            "Cyberdark Invasion must have at least two modal branches (1A Equip, 1B Pop)"
        );

        let mut cursor = 0usize;
        let indexed = index_blocks_with_offset(&doc.monster_blocks, &mut cursor);
        let (eff_span, eff_start, eff_count, b0_start, b0_count, b1_start, b1_count) = indexed
            .iter()
            .find_map(|b| match b {
                IndexedBlock::NumberedEffect {
                    span,
                    step_start,
                    step_count,
                    bullets,
                    ..
                } if bullets.len() >= 2 => Some((
                    *span,
                    *step_start,
                    *step_count,
                    bullets[0].step_start,
                    bullets[0].step_count,
                    bullets[1].step_start,
                    bullets[1].step_count,
                )),
                _ => None,
            })
            .expect("Cyberdark Invasion must have a modal NumberedEffect with >= 2 bullets");
        assert_eq!(
            eff_start, b0_start,
            "Cyberdark Invasion preamble has 0 steps so Effect ① step_start equals Bullet 1A start"
        );
        assert!(
            b1_start > b0_start,
            "Bullet 1B must start strictly after Bullet 1A"
        );

        let snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card,
                document: Rc::clone(&doc),
                gist: Rc::clone(&gist),
                visual_steps: Rc::clone(&steps),
                board_meta: Rc::clone(&meta),
                card_index: index,
                include_svg: true,
                include_dossier: true,
                snapshot: Rc::clone(&snap),
                runner: Rc::clone(&runner),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        // 1. Clicking the Effect ① recipe row in CardDossierView and clicking Effect ① in
        //    PsctBlocksView resolve identical non-filtering state (branch_step_filter = None on
        //    single-effect modal cards so all laid-out branches play in sequence).
        let modal_recipe_idx = gist
            .recipes
            .iter()
            .position(|r| r.block_span == eff_span)
            .expect("Effect ① recipe row");
        dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ExternalDossierRecipe(modal_recipe_idx),
        );
        let dossier_state = snap.borrow().clone();
        assert_eq!(dossier_state.active_step_idx, Some(b0_start));
        assert_eq!(
            dossier_state.branch_step_filter, None,
            "Single-effect modal card must never write a single-branch filter"
        );

        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickNumberedEffect {
                start: eff_start,
                count: eff_count,
                span_override: Some(eff_span),
                with_board_meta: true,
            },
        ));
        let inspector_state = snap.borrow().clone();
        assert_eq!(
            inspector_state.active_step_idx, dossier_state.active_step_idx,
            "clicking modal NumberedEffect must match CardDossierView active_step_idx 1:1"
        );
        assert_eq!(
            inspector_state.active_step_range, dossier_state.active_step_range,
            "clicking modal NumberedEffect must match CardDossierView active_step_range 1:1"
        );
        assert_eq!(
            inspector_state.active_effect_span, dossier_state.active_effect_span,
            "clicking modal NumberedEffect must match CardDossierView active_effect_span 1:1"
        );
        assert_eq!(
            inspector_state.branch_step_filter, dossier_state.branch_step_filter,
            "clicking modal NumberedEffect must match CardDossierView branch_step_filter 1:1"
        );

        // 2. Clicking individual modal Bullet 1B explicitly highlights Bullet 1B in BOTH
        //    PsctInspectorView and CardSvgView .ygo-lore-box.
        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: b1_start,
                count: b1_count,
                span_override: Some(eff_span),
            },
        ));
        assert_eq!(snap.borrow().active_step_idx, Some(b1_start));

        let inspector_id = *dom
            .find_by_attr(0, "id", Some("psct-inspector-center"))
            .first()
            .expect("inspector root");
        let lore_id = *dom
            .find_by_class(0, "ygo-lore-box")
            .first()
            .expect("svg lore root");
        for (label, root_id) in [
            ("PsctInspectorView", inspector_id),
            ("CardSvgView .ygo-lore-box", lore_id),
        ] {
            let bullets = dom.find_by_class(root_id, "psct-bullet-item");
            assert_eq!(bullets.len(), 2, "{label}: expected 2 modal bullets");
            assert!(
                !has_class(&dom, bullets[0], "clause-step-active"),
                "{label}: Bullet 1A must remain inactive when Bullet 1B is clicked"
            );
            assert!(
                has_class(&dom, bullets[1], "clause-step-active"),
                "{label}: Bullet 1B must be active when Bullet 1B is clicked"
            );
            let m0 = dom.find_by_class(bullets[0], "psct-bullet-marker")[0];
            let m1 = dom.find_by_class(bullets[1], "psct-bullet-marker")[0];
            assert_eq!(dom.attr(m0, "aria-pressed"), Some("false"));
            assert_eq!(dom.attr(m1, "aria-pressed"), Some("true"));
        }

        // 3. Clicking individual modal Bullet 1A explicitly targets Bullet 1A.
        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickBlock {
                start: b0_start,
                count: b0_count,
                span_override: Some(eff_span),
            },
        ));
        assert_eq!(snap.borrow().active_step_idx, Some(b0_start));

        // 4. Mixed passive+active modal card (Crusadia Testament): 0-step passive bullet 0 must
        //    be selectable in PsctBlocksView and highlight via active_passive_bullet.
        let testament = make_modern_card(
            62957424,
            "Crusadia Testament",
            CardType::SPELL | CardType::QUICKPLAY,
            "Activate 1 of these effects.\n● Your opponent cannot activate cards or effects in response to the activation of your \"Crusadia\" monster effects this turn.\n● After damage calculation, if your \"Crusadia\" Link Monster destroys an opponent's monster by battle: Draw cards equal to your monster's Link Rating.\nYou can only activate 1 \"Crusadia Testament\" per turn.",
        );
        let t_fix = build_fixture(testament);
        let t_span = t_fix
            .meta
            .modal_groups
            .first()
            .and_then(|g| g.block_span)
            .expect("Crusadia Testament modal group block_span");
        let t_snap = Rc::new(RefCell::new(InspectorStateSnapshot::default()));
        let t_runner: ActionRunner = Rc::new(RefCell::new(None));
        let mut t_vdom = VirtualDom::new_with_props(
            InspectorSyncHarness,
            InspectorSyncHarnessProps {
                card: t_fix.card,
                document: Rc::clone(&t_fix.doc),
                gist: Rc::clone(&t_fix.gist),
                visual_steps: Rc::clone(&t_fix.steps),
                board_meta: Rc::clone(&t_fix.meta),
                card_index: t_fix.index,
                include_svg: false,
                include_dossier: false,
                snapshot: Rc::clone(&t_snap),
                runner: Rc::clone(&t_runner),
            },
        );
        let mut t_dom = TestDom::new();
        t_vdom.rebuild(&mut t_dom);
        let t_bullets = t_dom.find_by_class(0, "psct-bullet-item");
        assert_eq!(t_bullets.len(), 2);
        assert!(
            has_class(&t_dom, t_bullets[0], "psct-bullet-selectable"),
            "Crusadia Testament 0-step passive bullet 0 must be interactive/selectable in PsctBlocksView"
        );
        assert!(dispatch_action(
            &mut t_vdom,
            &mut t_dom,
            &t_runner,
            InspectorAction::ClickPassiveBullet {
                block_span: t_span,
                bullet_idx: 0,
            },
        ));
        assert_eq!(
            t_snap.borrow().active_passive_bullet,
            Some((62957424, t_span, 0))
        );
        assert_eq!(t_snap.borrow().active_step_idx, None);
        let t_bullets_after = t_dom.find_by_class(0, "psct-bullet-item");
        assert!(
            has_class(&t_dom, t_bullets_after[0], "clause-step-active"),
            "Clicking passive bullet 0 must highlight it as clause-step-active"
        );

        // 5. Fallback when `board_meta` is None resolves cleanly via resolve_highlighted_step_range.
        assert!(dispatch_action(
            &mut vdom,
            &mut dom,
            &runner,
            InspectorAction::ClickNumberedEffect {
                start: eff_start,
                count: eff_count,
                span_override: Some(eff_span),
                with_board_meta: false,
            },
        ));
        assert_eq!(
            snap.borrow().active_step_range,
            resolve_highlighted_step_range(&steps, eff_start, 1)
        );
    }
}
