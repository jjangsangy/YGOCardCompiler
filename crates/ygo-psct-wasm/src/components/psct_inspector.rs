use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, HoveredCardState,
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
        RestrictionKind::OncePerDuel => ("Once Per Duel", "psct-badge-opd"),
        RestrictionKind::OncePerChain => ("Once Per Chain", "psct-badge-opc"),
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
            ConjunctionKind::AndIfYouDo | ConjunctionKind::Then => {
                format!("Delayed ({tag}) • A required")
            }
            ConjunctionKind::Also | ConjunctionKind::AlsoAfterThat => {
                format!("Delayed ({tag}) • Independent")
            }
            ConjunctionKind::And => format!("Delayed ({tag}) • Both"),
        });
    }
    std::borrow::Cow::Borrowed(match kind {
        ConjunctionKind::AndIfYouDo => "Same time • A required",
        ConjunctionKind::Then => "Then • A required",
        ConjunctionKind::Also => "Same time • Independent",
        ConjunctionKind::AlsoAfterThat => "After that • Independent",
        ConjunctionKind::And => "Same time • Both",
    })
}

#[allow(clippy::too_many_arguments)]
fn select_clause_step_range(
    evt: &Event<MouseData>,
    steps: &[VisualStep],
    start: usize,
    count: usize,
    is_playing: &mut Signal<bool>,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
) {
    if count > 0 {
        evt.stop_propagation();
        if let Some(mut eff_sig) = active_effect_span {
            if eff_sig() != span_override {
                eff_sig.set(span_override);
            }
        }
        is_playing.set(false);
        let range = resolve_highlighted_step_range(steps, start, count);
        active_step_idx.set(Some(range.0));
        active_step_range.set(range);
    } else if span_override.is_some() {
        evt.stop_propagation();
        if let Some(mut eff_sig) = active_effect_span {
            if eff_sig() != span_override {
                eff_sig.set(span_override);
            }
        }
        is_playing.set(false);
        active_step_idx.set(None);
        active_step_range.set((0, 0));
    }
}

#[allow(clippy::too_many_arguments)]
fn hover_clause_step_range(
    steps: &[VisualStep],
    start: usize,
    count: usize,
    is_playing: Signal<bool>,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
    active_effect_span: Option<Signal<Option<Span>>>,
    span_override: Option<Span>,
) {
    if crate::bridge::is_coarse_touch_environment() {
        return;
    }
    if !is_playing() {
        if count > 0 {
            if let Some(mut eff_sig) = active_effect_span {
                if eff_sig() != span_override {
                    eff_sig.set(span_override);
                }
            }
            let range = resolve_highlighted_step_range(steps, start, count);
            active_step_idx.set(Some(range.0));
            active_step_range.set(range);
        } else if span_override.is_some() {
            if let Some(mut eff_sig) = active_effect_span {
                if eff_sig() != span_override {
                    eff_sig.set(span_override);
                }
            }
            active_step_idx.set(None);
            active_step_range.set((0, 0));
        }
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
    is_playing: Signal<bool>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
) -> Element {
    let mut step_cursor = 0usize;
    let pend_indexed = index_blocks_with_offset(&document.pendulum_blocks, &mut step_cursor);
    let monster_indexed = index_blocks_with_offset(&document.monster_blocks, &mut step_cursor);
    let has_pendulum = !pend_indexed.is_empty();
    let default_passive_span: Option<Span> = if visual_steps.is_empty() {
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
    } else {
        None
    };
    let _ = &card;

    // Determine if the active step has a conjunction so the guide highlights automatically when clicked
    let step_conj = active_step_idx()
        .and_then(|idx| visual_steps.get(idx))
        .and_then(|st| st.conjunction);
    let highlighted_conj = active_conjunction().or(step_conj);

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
                            active_query,
                            is_playing,
                            active_effect_span,
                            default_passive_span,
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
                        active_query,
                        is_playing,
                        active_effect_span,
                        default_passive_span,
                        card_id: card.id,
                        card_name: card.name.clone(),
                    }
                }
            }

            details {
                class: "disclosure-card conjunction-matrix",
                open: active_conjunction().is_some(),
                summary { class: "disclosure-summary",
                    span { class: "disclosure-title",
                        "Timing Words Guide (\"and if you do\", \"then\", \"also\")"
                    }
                    span { class: "disclosure-hint",
                        "How timing words work ▾"
                    }
                }
                div { class: "disclosure-body",
                    div { class: "timing-guide-list",
                        div {
                            class: if highlighted_conj == Some(ConjunctionKind::AndIfYouDo) { "timing-guide-item conj-row-active" } else { "timing-guide-item" },
                            "data-conj-row": "AndIfYouDo",
                            onclick: move |_| active_conjunction.set(Some(ConjunctionKind::AndIfYouDo)),
                            code { class: "timing-word-pill", "and if you do" }
                            span { class: "timing-word-desc",
                                "Happens at the same time. Part A must succeed for Part B to happen."
                            }
                        }
                        div {
                            class: if highlighted_conj == Some(ConjunctionKind::Then) { "timing-guide-item conj-row-active" } else { "timing-guide-item" },
                            "data-conj-row": "Then",
                            onclick: move |_| active_conjunction.set(Some(ConjunctionKind::Then)),
                            code { class: "timing-word-pill", "then" }
                            span { class: "timing-word-desc",
                                "Happens one after another. Part A must succeed for Part B to happen."
                            }
                        }
                        div {
                            class: if highlighted_conj == Some(ConjunctionKind::Also) { "timing-guide-item conj-row-active" } else { "timing-guide-item" },
                            "data-conj-row": "Also",
                            onclick: move |_| active_conjunction.set(Some(ConjunctionKind::Also)),
                            code { class: "timing-word-pill", "also" }
                            span { class: "timing-word-desc",
                                "Happens at the same time. Both parts happen independently."
                            }
                        }
                        div {
                            class: if highlighted_conj == Some(ConjunctionKind::AlsoAfterThat) { "timing-guide-item conj-row-active" } else { "timing-guide-item" },
                            "data-conj-row": "AlsoAfterThat",
                            onclick: move |_| active_conjunction.set(Some(ConjunctionKind::AlsoAfterThat)),
                            code { class: "timing-word-pill", "also, after that" }
                            span { class: "timing-word-desc",
                                "Happens one after another. Part B still happens even if Part A didn't."
                            }
                        }
                        div {
                            class: if highlighted_conj == Some(ConjunctionKind::And) { "timing-guide-item conj-row-active" } else { "timing-guide-item" },
                            "data-conj-row": "And",
                            onclick: move |_| active_conjunction.set(Some(ConjunctionKind::And)),
                            code { class: "timing-word-pill", "and" }
                            span { class: "timing-word-desc",
                                "Happens at the same time. Both Part A and Part B are required."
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
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] default_passive_span: Option<Span>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
) -> Element {
    let effective_active_span = active_effect_span
        .and_then(|s| s())
        .or(default_passive_span);
    rsx! {
        for block in blocks {
            match block {
                IndexedBlock::MaterialLine { block_idx, leaves, query } => {
                    let raw = raw_text.clone();
                    let q_clone = query.clone();
                    let cname = card_name.clone();
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "psct-block psct-material",
                            "data-block-idx": "{block_idx}",
                            onclick: move |_| {
                                if let Some(q) = &q_clone {
                                    active_query.set(Some(ActiveRequirementQuery {
                                        label: "Summoning Materials".to_string(),
                                        rule_note: "Cards that match this monster's summoning material requirements.".to_string(),
                                        query: q.clone(),
                                    }));
                                }
                            },
                            if show_clause_badges {
                                span { class: "psct-badge psct-badge-material", "Materials" }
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
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let steps_click = visual_steps.clone();
                    let steps_hover = visual_steps.clone();
                    let is_span_active = has_self_lock
                        && effective_active_span.is_some_and(|sp| sp == span);
                    let blk_cls = if is_span_active {
                        "psct-block psct-summon-cond clause-step-active"
                    } else {
                        "psct-block psct-summon-cond"
                    };
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{blk_cls}",
                            "data-block-idx": "{block_idx}",
                            "data-block-span": "{span.start}..{span.end}",
                            onclick: move |evt| {
                                if has_self_lock {
                                    select_clause_step_range(
                                        &evt,
                                        &steps_click,
                                        0,
                                        0,
                                        &mut is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            onmouseenter: move |_| {
                                if has_self_lock {
                                    hover_clause_step_range(
                                        &steps_hover,
                                        0,
                                        0,
                                        is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            if show_clause_badges {
                                span { class: "psct-badge psct-badge-summon", "Summon Condition" }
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
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let steps_click = visual_steps.clone();
                    let steps_hover = visual_steps.clone();
                    let passive_span_selected = active_effect_span
                        .is_some_and(|s| s().is_some())
                        && active_step_idx().is_none()
                        && active_step_range().1 == 0;
                    let is_span_active = active_effect_span
                        .and_then(|s| s())
                        .is_some_and(|sp| sp == span);
                    let is_active = is_span_active
                        || (!passive_span_selected
                            && step_count > 0
                            && is_step_range_active(
                                &visual_steps,
                                active_step_idx(),
                                active_step_range(),
                                step_start,
                                step_count,
                            ));
                    let cls = if is_active {
                        "psct-block psct-inherent-summon clause-step-active"
                    } else {
                        "psct-block psct-inherent-summon"
                    };
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{cls}",
                            "data-block-idx": "{block_idx}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
                            onclick: move |evt| {
                                select_clause_step_range(
                                    &evt,
                                    &steps_click,
                                    step_start,
                                    step_count,
                                    &mut is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    Some(span),
                                );
                            },
                            onmouseenter: move |_| {
                                hover_clause_step_range(
                                    &steps_hover,
                                    step_start,
                                    step_count,
                                    is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    Some(span),
                                );
                            },
                            if show_clause_badges {
                                span { class: "psct-badge psct-badge-inherent", "Summon Procedure" }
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
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let steps_for_effect = visual_steps.clone();
                    let is_span_active = effective_active_span.is_some_and(|sp| sp == span);
                    let is_bullets_only = sentences.is_empty() && !bullets.is_empty();
                    let eff_cls = match (is_span_active, is_bullets_only) {
                        (true, true) => {
                            "psct-block psct-effect psct-effect-bullets-only clause-step-active"
                        }
                        (true, false) => "psct-block psct-effect clause-step-active",
                        (false, true) => "psct-block psct-effect psct-effect-bullets-only",
                        (false, false) => "psct-block psct-effect",
                    };
                    let passive_span_override = (step_count == 0).then_some(span);
                    let steps_for_block_click = visual_steps.clone();
                    let steps_for_block_hover = visual_steps.clone();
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
                                if step_count == 0 {
                                    select_clause_step_range(
                                        &evt,
                                        &steps_for_block_click,
                                        step_start,
                                        step_count,
                                        &mut is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            onmouseenter: move |_| {
                                if step_count == 0 {
                                    hover_clause_step_range(
                                        &steps_for_block_hover,
                                        step_start,
                                        step_count,
                                        is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            span {
                                class: "psct-effect-num",
                                title: "Click to highlight Effect {circled}",
                                onclick: {
                                    let steps_all = steps_for_effect.clone();
                                    move |evt: Event<MouseData>| {
                                        select_clause_step_range(
                                            &evt,
                                            &steps_all,
                                            step_start,
                                            step_count,
                                            &mut is_playing,
                                            &mut active_step_idx,
                                            &mut active_step_range,
                                            active_effect_span,
                                            Some(span),
                                        );
                                    }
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
                                            raw_text: raw.clone(),
                                            indexed_sent,
                                            visual_steps: visual_steps.clone(),
                                            show_clause_badges,
                                            active_step_idx,
                                            active_step_range,
                                            active_conjunction,
                                            active_query,
                                            is_playing,
                                            active_effect_span,
                                            effect_span_override: passive_span_override,
                                            card_id,
                                            card_name: cname.clone(),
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
                                                let passive_span_selected = active_effect_span
                                                    .is_some_and(|s| s().is_some())
                                                    && active_step_idx().is_none()
                                                    && active_step_range().1 == 0;
                                                let b_active = !passive_span_selected
                                                    && is_step_range_active(
                                                        &visual_steps,
                                                        active_step_idx(),
                                                        active_step_range(),
                                                        b_start,
                                                        b_count,
                                                    );
                                                let b_cls = if b_active {
                                                    "psct-bullet-item clause-step-active"
                                                } else {
                                                    "psct-bullet-item"
                                                };
                                                let steps_b_click = visual_steps.clone();
                                                let steps_b_hover = visual_steps.clone();
                                                let b_cname = cname.clone();
                                                rsx! {
                                                    li {
                                                        key: "bullet-{b_idx}",
                                                        class: "{b_cls}",
                                                        "data-step-start": "{b_start}",
                                                        "data-step-count": "{b_count}",
                                                        onclick: move |evt| {
                                                            select_clause_step_range(
                                                                &evt,
                                                                &steps_b_click,
                                                                b_start,
                                                                b_count,
                                                                &mut is_playing,
                                                                &mut active_step_idx,
                                                                &mut active_step_range,
                                                                active_effect_span,
                                                                None,
                                                            );
                                                        },
                                                        onmouseenter: move |_| {
                                                            hover_clause_step_range(
                                                                &steps_b_hover,
                                                                b_start,
                                                                b_count,
                                                                is_playing,
                                                                &mut active_step_idx,
                                                                &mut active_step_range,
                                                                active_effect_span,
                                                                None,
                                                            );
                                                        },
                                                        span { class: "psct-bullet-marker", "●" }
                                                        " "
                                                        PsctSentenceView {
                                                            raw_text: raw.clone(),
                                                            indexed_sent: bullet.indexed_sentence,
                                                            visual_steps: visual_steps.clone(),
                                                            show_clause_badges,
                                                            active_step_idx,
                                                            active_step_range,
                                                            active_conjunction,
                                                            active_query,
                                                            is_playing,
                                                            active_effect_span,
                                                            effect_span_override: passive_span_override,
                                                            card_id,
                                                            card_name: b_cname.clone(),
                                                        }
                                                        for (bts_idx, b_trail_sent) in bullet.indexed_trailing.into_iter().enumerate() {
                                                            span {
                                                                key: "bullet-trail-{bts_idx}",
                                                                " "
                                                                PsctSentenceView {
                                                                    raw_text: raw.clone(),
                                                                    indexed_sent: b_trail_sent,
                                                                    visual_steps: visual_steps.clone(),
                                                                    show_clause_badges,
                                                                    active_step_idx,
                                                                    active_step_range,
                                                                    active_conjunction,
                                                                    active_query,
                                                                    is_playing,
                                                                    active_effect_span,
                                                                    effect_span_override: passive_span_override,
                                                                    card_id,
                                                                    card_name: b_cname.clone(),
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
                                            raw_text: raw.clone(),
                                            indexed_sent,
                                            visual_steps: visual_steps.clone(),
                                            show_clause_badges,
                                            active_step_idx,
                                            active_step_range,
                                            active_conjunction,
                                            active_query,
                                            is_playing,
                                            active_effect_span,
                                            effect_span_override: passive_span_override,
                                            card_id,
                                            card_name: cname.clone(),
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
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let (badge_label, badge_cls) = restriction_kind_badge(kind);
                    let selectable = step_count > 0 || is_self_lock;
                    let passive_span_selected = active_effect_span
                        .is_some_and(|s| s().is_some())
                        && active_step_idx().is_none()
                        && active_step_range().1 == 0;
                    let is_span_active =
                        selectable && effective_active_span.is_some_and(|sp| sp == span);
                    let is_active = is_span_active
                        || (!passive_span_selected
                            && step_count > 0
                            && is_step_range_active(
                                &visual_steps,
                                active_step_idx(),
                                active_step_range(),
                                step_start,
                                step_count,
                            ));
                    let blk_cls = if is_active {
                        "psct-block psct-restriction clause-step-active"
                    } else {
                        "psct-block psct-restriction"
                    };
                    let steps_click = visual_steps.clone();
                    let steps_hover = visual_steps.clone();
                    rsx! {
                        div {
                            key: "blk-{block_idx}",
                            class: "{blk_cls}",
                            "data-restriction-kind": "{kind:?}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
                            onclick: move |evt| {
                                if selectable {
                                    select_clause_step_range(
                                        &evt,
                                        &steps_click,
                                        step_start,
                                        step_count,
                                        &mut is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            onmouseenter: move |_| {
                                if selectable {
                                    hover_clause_step_range(
                                        &steps_hover,
                                        step_start,
                                        step_count,
                                        is_playing,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                        active_effect_span,
                                        Some(span),
                                    );
                                }
                            },
                            if show_clause_badges {
                                span { class: "psct-badge {badge_cls}", "{badge_label}" }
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
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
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

#[component]
pub fn PsctSentenceView(
    raw_text: String,
    indexed_sent: IndexedSentence,
    visual_steps: Rc<[VisualStep]>,
    show_clause_badges: bool,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] effect_span_override: Option<Span>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
) -> Element {
    let sent = &indexed_sent.sentence;
    let passive_span_selected = active_effect_span.is_some_and(|s| s().is_some())
        && active_step_idx().is_none()
        && active_step_range().1 == 0;

    rsx! {
        span { class: "psct-sentence",
            if let (Some(cond), Some((s_start, s_count))) = (&sent.condition, indexed_sent.cond_range) {
                {
                    let is_active = !passive_span_selected
                        && is_step_range_active(
                            &visual_steps,
                            active_step_idx(),
                            active_step_range(),
                            s_start,
                            s_count,
                        );
                    let cls = if is_active {
                        "psct-condition clause-step-active"
                    } else {
                        "psct-condition"
                    };
                    let steps_click = visual_steps.clone();
                    let steps_hover = visual_steps.clone();
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let leaves = cond.leaves.clone();
                    rsx! {
                        span {
                            class: "{cls}",
                            "data-timing": "Condition",
                            "data-step-start": "{s_start}",
                            "data-step-count": "{s_count}",
                            onclick: move |evt| {
                                select_clause_step_range(
                                    &evt,
                                    &steps_click,
                                    s_start,
                                    s_count,
                                    &mut is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    effect_span_override,
                                );
                            },
                            onmouseenter: move |_| {
                                hover_clause_step_range(
                                    &steps_hover,
                                    s_start,
                                    s_count,
                                    is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    effect_span_override,
                                );
                            },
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
                            active_step_idx(),
                            active_step_range(),
                            s_start,
                            s_count,
                        );
                    let cls = if is_active {
                        "psct-cost clause-step-active"
                    } else {
                        "psct-cost"
                    };
                    let steps_click = visual_steps.clone();
                    let steps_hover = visual_steps.clone();
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    let leaves = cost.leaves.clone();
                    rsx! {
                        span {
                            class: "{cls}",
                            "data-timing": "Cost",
                            "data-step-start": "{s_start}",
                            "data-step-count": "{s_count}",
                            onclick: move |evt| {
                                select_clause_step_range(
                                    &evt,
                                    &steps_click,
                                    s_start,
                                    s_count,
                                    &mut is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    effect_span_override,
                                );
                            },
                            onmouseenter: move |_| {
                                hover_clause_step_range(
                                    &steps_hover,
                                    s_start,
                                    s_count,
                                    is_playing,
                                    &mut active_step_idx,
                                    &mut active_step_range,
                                    active_effect_span,
                                    effect_span_override,
                                );
                            },
                            if show_clause_badges {
                                span { class: "psct-clause-tag tag-cost", "Cost / Target" }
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
                                let conj_text = conj.span.slice(&raw_text).to_string();
                                let timeline_str = format!("{:?}", conj_kind.timeline());
                                let dep_str = format!("{:?}", conj_kind.dependency());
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
                                        class: "psct-conjunction",
                                        "data-conjunction": "{conj_kind:?}",
                                        "data-timeline": "{timeline_str}",
                                        "data-dependency": "{dep_str}",
                                        onclick: move |evt| {
                                            evt.stop_propagation();
                                            active_conjunction.set(Some(conj_kind));
                                        },
                                        onmouseenter: move |_| {
                                            if !crate::bridge::is_coarse_touch_environment() {
                                                active_conjunction.set(Some(conj_kind));
                                            }
                                        },
                                        onmouseleave: move |_| {
                                            if !crate::bridge::is_coarse_touch_environment() {
                                                active_conjunction.set(None);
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
                                    active_step_idx(),
                                    active_step_range(),
                                    s_start,
                                    s_count,
                                );
                            let cls = if is_active {
                                "psct-subclause clause-step-active"
                            } else {
                                "psct-subclause"
                            };
                            let steps_click = visual_steps.clone();
                            let steps_hover = visual_steps.clone();
                            let raw = raw_text.clone();
                            let cname = card_name.clone();
                            let leaves = sub.leaves.clone();
                            rsx! {
                                span {
                                    class: "{cls}",
                                    "data-step-start": "{s_start}",
                                    "data-step-count": "{s_count}",
                                    onclick: move |evt| {
                                        select_clause_step_range(
                                            &evt,
                                            &steps_click,
                                            s_start,
                                            s_count,
                                            &mut is_playing,
                                            &mut active_step_idx,
                                            &mut active_step_range,
                                            active_effect_span,
                                            effect_span_override,
                                        );
                                    },
                                    onmouseenter: move |_| {
                                        hover_clause_step_range(
                                            &steps_hover,
                                            s_start,
                                            s_count,
                                            is_playing,
                                            &mut active_step_idx,
                                            &mut active_step_range,
                                            active_effect_span,
                                            effect_span_override,
                                        );
                                    },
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
    raw_text: String,
    leaves: Vec<AnnotatedSpan>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
    #[props(default)] step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    #[props(default)] step_is_cost_to_hand: bool,
    #[props(default)] step_query: Option<CardQuery>,
) -> Element {
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let card_index_ctx = try_use_context::<crate::app::AppContext>().map(|ctx| ctx.card_index);
    let raw_rc: Rc<str> = Rc::from(raw_text.as_str());
    let step_query_rc: Option<Rc<CardQuery>> = step_query.map(Rc::new);
    rsx! {
        for (leaf_idx , leaf) in leaves.into_iter().enumerate() {
            {
                let text = leaf.span.slice(&raw_text).to_string();
                let entity_for_click = leaf.entity.clone();
                let is_suppressed_ref =
                    is_leaf_suppressed_ref(&raw_text, &leaf, card_id, &card_name);
                if is_suppressed_ref {
                    rsx! {
                        span { key: "leaf-{leaf_idx}", "{text}" }
                    }
                } else {
                    match leaf.entity {
                    EntitySpan::PlainText => rsx! {
                        span { key: "leaf-{leaf_idx}", "{text}" }
                    },
                    EntitySpan::Card { id, name } => {
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-card",
                                "data-entity-type": "card",
                                "data-card-id": "{id}",
                                "data-card-name": "{name}",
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
                                    if let Some(q) = active_query_for_entity(&entity_for_click) {
                                        active_query.set(Some(q));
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
                        let code_hex = format!("0x{code:04x}");
                        let raw_for_click = Rc::clone(&raw_rc);
                        let step_q_for_click = step_query_rc.clone();
                        let leaf_span = leaf.span;
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-archetype",
                                "data-entity-type": "archetype",
                                "data-archetype": "{name}",
                                "data-setcode": "{code_hex}",
                                "data-category": "{category_suffix}",
                                title: "Click to view all \"{name}\" {category_suffix}",
                                onclick: move |evt| {
                                    evt.stop_propagation();
                                    let idx_rc = card_index_ctx.map(|sig| sig());
                                    if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                        &entity_for_click,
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
                    EntitySpan::Requirement { label, .. } => {
                        let raw_for_click = Rc::clone(&raw_rc);
                        let step_q_for_click = step_query_rc.clone();
                        let leaf_span = leaf.span;
                        rsx! {
                            span {
                                key: "leaf-{leaf_idx}",
                                class: "psct-entity psct-entity-requirement",
                                "data-entity-type": "requirement",
                                "data-label": "{label}",
                                onclick: move |evt| {
                                    evt.stop_propagation();
                                    let idx_rc = card_index_ctx.map(|sig| sig());
                                    if let Some(q) = active_query_for_entity_in_text_with_step_context_and_cost(
                                        &entity_for_click,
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
    rsx! {
        PsctLeavesView {
            raw_text: text,
            leaves,
            active_query,
            card_id,
            card_name,
            step_zone_scope,
            step_is_cost_to_hand,
            step_query,
        }
    }
}

/// Renders an inert, non-interactive clone of `AnnotatedTextSliceView` for hidden CSS Grid
/// ghost sizers. Mirrors exact inline entity pill typography, padding, and border metrics
/// without emitting `.psct-entity*`, `data-card-id`, hover/click handlers, or focusable nodes.
pub(crate) fn render_inert_annotated_text_slice_ghost(
    text: &str,
    step_query: Option<&CardQuery>,
    card_index: &CardIndex,
    card_id: u32,
    card_name: &str,
) -> Element {
    let leaves = annotate_step_subject_leaves(text, step_query, card_index);
    rsx! {
        for (leaf_idx , leaf) in leaves.iter().enumerate() {
            {
                let slice = leaf.span.slice(text);
                if is_leaf_suppressed_ref(text, leaf, card_id, card_name)
                    || matches!(leaf.entity, EntitySpan::PlainText)
                {
                    rsx! {
                        span { key: "gleaf-{leaf_idx}", "{slice}" }
                    }
                } else if matches!(leaf.entity, EntitySpan::QuickEffectMarker) {
                    rsx! {
                        span { key: "gleaf-{leaf_idx}", class: "hud-ghost-badge-quick", "{slice}" }
                    }
                } else {
                    rsx! {
                        span { key: "gleaf-{leaf_idx}", class: "hud-ghost-entity", "{slice}" }
                    }
                }
            }
        }
    }
}
