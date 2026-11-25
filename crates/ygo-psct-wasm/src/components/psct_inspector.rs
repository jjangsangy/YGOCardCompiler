use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, HoveredCardState,
};
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::ner::annotate_clause_span;
use ygo_psct_core::query::{
    build_archetype_query, format_archetype_label, resolve_archetype_scoped_in_text, CardQuery,
};
use ygo_psct_core::svg_card::ocg_circled_number;
use ygo_psct_core::types::{
    AnnotatedSpan, Block, CardData, CardDocument, ConjunctionKind, EntitySpan, ParsedSentence, Span,
};
use ygo_psct_core::visualizer::VisualStep;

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
            Block::RestrictionBlock { leaves, .. } => {
                out.push(IndexedBlock::RestrictionBlock {
                    block_idx,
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

fn short_conjunction_ruling_tag(kind: ConjunctionKind) -> &'static str {
    match kind {
        ConjunctionKind::AndIfYouDo => "Same time • A required",
        ConjunctionKind::Then => "Then • A required",
        ConjunctionKind::Also => "Same time • Independent",
        ConjunctionKind::AlsoAfterThat => "After that • Independent",
        ConjunctionKind::And => "Same time • Both",
    }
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
    if let Some(mut eff_sig) = active_effect_span {
        if eff_sig() != span_override {
            eff_sig.set(span_override);
        }
    }
    if count > 0 {
        evt.stop_propagation();
        is_playing.set(false);
        let range = resolve_highlighted_step_range(steps, start, count);
        active_step_idx.set(Some(range.0));
        active_step_range.set(range);
    } else if span_override.is_some() {
        evt.stop_propagation();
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
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
) -> Element {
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
                IndexedBlock::SummonCondition { block_idx, leaves } => {
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "psct-block psct-summon-cond",
                            "data-block-idx": "{block_idx}",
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
                    let is_span_active = active_effect_span
                        .and_then(|s| s())
                        .is_some_and(|sp| sp == span);
                    let is_active = is_span_active
                        || (step_count > 0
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
                    let is_span_active = active_effect_span
                        .and_then(|s| s())
                        .is_some_and(|sp| sp == span);
                    let is_bullets_only = sentences.is_empty() && !bullets.is_empty();
                    let eff_cls = match (is_span_active, is_bullets_only) {
                        (true, true) => {
                            "psct-block psct-effect psct-effect-bullets-only clause-step-active"
                        }
                        (true, false) => "psct-block psct-effect clause-step-active",
                        (false, true) => "psct-block psct-effect psct-effect-bullets-only",
                        (false, false) => "psct-block psct-effect",
                    };
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "{eff_cls}",
                            "data-block-idx": "{block_idx}",
                            "data-effect-index": "{effect_index}",
                            "data-block-span": "{span.start}..{span.end}",
                            "data-step-start": "{step_start}",
                            "data-step-count": "{step_count}",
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
                                                let b_active = is_step_range_active(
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
                                            card_id,
                                            card_name: cname.clone(),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                IndexedBlock::RestrictionBlock { block_idx, leaves } => {
                    let raw = raw_text.clone();
                    let cname = card_name.clone();
                    rsx! {
                        div {
                            key: "block-{block_idx}",
                            class: "psct-block psct-restriction",
                            "data-block-idx": "{block_idx}",
                            if show_clause_badges {
                                span { class: "psct-badge psct-badge-opt", "Once Per Turn" }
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
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
) -> Element {
    let sent = &indexed_sent.sentence;

    rsx! {
        span { class: "psct-sentence",
            if let (Some(cond), Some((s_start, s_count))) = (&sent.condition, indexed_sent.cond_range) {
                {
                    let is_active = is_step_range_active(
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
                                    None,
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
                                    None,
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
                    let is_active = is_step_range_active(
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
                                    None,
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
                                    None,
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
                                let ruling_tag = short_conjunction_ruling_tag(conj_kind);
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
                            let is_active = is_step_range_active(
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
                                            None,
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
                                            None,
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

pub use ygo_psct_core::visualizer::deck_zone_scope_for_visual_step;

pub(crate) fn select_step_query_for_archetype(
    sq: &CardQuery,
    arch_name: &str,
    target_setcode: Option<u16>,
) -> Option<CardQuery> {
    select_step_query_for_archetype_with_scope(
        sq,
        arch_name,
        target_setcode,
        ygo_psct_core::query::DeckZoneScope::Any,
        false,
    )
}

fn select_step_query_for_archetype_with_scope(
    sq: &CardQuery,
    arch_name: &str,
    target_setcode: Option<u16>,
    step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    step_is_cost_to_hand: bool,
) -> Option<CardQuery> {
    use ygo_psct_core::query::query_deck_origin_contradicts_scope;

    match sq {
        CardQuery::Or(branches) => branches
            .iter()
            .find(|b| {
                crate::components::requirement_drawer::query_mentions_archetype_or_setcode(
                    b,
                    arch_name,
                    target_setcode,
                ) && !query_deck_origin_contradicts_scope(b, step_zone_scope, step_is_cost_to_hand)
            })
            .cloned(),
        _ if crate::components::requirement_drawer::query_mentions_archetype_or_setcode(
            sq,
            arch_name,
            target_setcode,
        ) && !query_deck_origin_contradicts_scope(
            sq,
            step_zone_scope,
            step_is_cost_to_hand,
        ) =>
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
        if !ygo_psct_core::query::query_is_archetype_exclusion(ex) {
            return candidate_matches_requirement_leaf(base, scoped_leaf, leaf_query);
        }
    }
    false
}

pub(crate) fn select_step_query_for_requirement(
    sq: &CardQuery,
    leaf_query: &CardQuery,
    step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    step_is_cost_to_hand: bool,
    index: Option<&CardIndex>,
) -> Option<CardQuery> {
    use ygo_psct_core::query::{
        apply_zone_scope_and_dest_to_query, query_deck_origin_contradicts_scope,
    };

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

fn infer_generic_label_suffix_from_query(q: &CardQuery) -> Option<&'static str> {
    use ygo_psct_core::query::CardCategoryFilter;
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

fn extract_matching_archetype_setcode(q: &CardQuery, target_name: &str) -> Option<u16> {
    match q {
        CardQuery::Archetype { name, setcode } if name.eq_ignore_ascii_case(target_name) => {
            *setcode
        }
        CardQuery::And(children) | CardQuery::Or(children) => children
            .iter()
            .find_map(|c| extract_matching_archetype_setcode(c, target_name)),
        CardQuery::Except(base, _) => extract_matching_archetype_setcode(base, target_name),
        _ => None,
    }
}

/// Resolves the `ActiveRequirementQuery` for a selectable `EntitySpan` inside a `VisualStep`
/// (preserving `step_query` and `step_zone_scope` when `step.subject_label` stripped modifiers or zones).
pub fn active_query_for_entity_in_text_with_step_context(
    entity: &EntitySpan,
    raw_text: &str,
    span: Span,
    step_zone_scope: ygo_psct_core::query::DeckZoneScope,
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

pub fn active_query_for_entity_in_text_with_step_context_and_cost(
    entity: &EntitySpan,
    raw_text: &str,
    span: Span,
    step_zone_scope: ygo_psct_core::query::DeckZoneScope,
    step_is_cost_to_hand: bool,
    step_query: Option<&CardQuery>,
    index: Option<&CardIndex>,
) -> Option<ActiveRequirementQuery> {
    use ygo_psct_core::query::{apply_zone_scope_and_dest_to_query, DeckZoneScope};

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
            } else if step_query.is_none_or(|sq| {
                crate::components::requirement_drawer::query_mentions_archetype_or_setcode(
                    sq, name, *setcode,
                )
            })
                && !ygo_psct_core::query::is_requirement_span_bound_to_non_deck_or_adjunct_with_role(
                    raw_text,
                    span,
                    step_is_cost_to_hand,
                )
                && !ygo_psct_core::query::query_deck_origin_contradicts_scope(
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
                && !ygo_psct_core::query::is_requirement_span_bound_to_non_deck_or_adjunct_with_role(
                    raw_text,
                    span,
                    step_is_cost_to_hand,
                )
                && !ygo_psct_core::query::query_deck_origin_contradicts_scope(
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
pub(crate) fn is_leaf_suppressed_ref(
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
    ) && (ygo_psct_core::db::is_negative_or_excluded_card_reference(raw_text, leaf.span)
        || (is_self && ygo_psct_core::db::is_restriction_self_reference(raw_text, leaf.span)))
}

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

/// Annotates `text` for a `VisualStep` subject slice, upgrading `EntitySpan::Card` leaves
/// back to `EntitySpan::Archetype` when `step_query` compiled that quoted name as an archetype
/// (e.g., `"Code Talker"` shortened from `"1 \"Code Talker\" monster"`).
fn is_bare_extra_deck_monster_category_query(q: &CardQuery) -> bool {
    use ygo_psct_core::query::CardCategoryFilter;
    let is_specific_ed = |cat: &CardCategoryFilter| {
        matches!(
            cat,
            CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster
        )
    };
    match q {
        CardQuery::Category(cat) => is_specific_ed(cat),
        CardQuery::And(items) => {
            items
                .iter()
                .any(|it| matches!(it, CardQuery::Category(c) if is_specific_ed(c)))
                && items.iter().all(|it| {
                    matches!(
                        it,
                        CardQuery::Category(c)
                            if is_specific_ed(c)
                                || matches!(
                                    c,
                                    CardCategoryFilter::Monster
                                        | CardCategoryFilter::ExtraDeckMonster
                                )
                    )
                })
        }
        _ => false,
    }
}

pub fn annotate_step_subject_leaves(
    text: &str,
    step_query: Option<&CardQuery>,
    index: &CardIndex,
) -> Vec<AnnotatedSpan> {
    use ygo_psct_core::lexer::{tokenize_psct, ActionVerbToken, Token};

    let mut leaves = annotate_clause_span(text, Span::new(0, text.len()), index.ner(), Some(index));
    if let Some(sq) = step_query {
        for leaf in &mut leaves {
            if let EntitySpan::Card { ref name, .. } = leaf.entity {
                if let Some(matched_sq) = select_step_query_for_archetype(sq, name, None) {
                    let setcode = extract_matching_archetype_setcode(&matched_sq, name)
                        .or_else(|| index.lookup_archetype_setcode(name));
                    leaf.entity = EntitySpan::Archetype {
                        name: name.clone(),
                        setcode,
                        category_suffix: "card".to_string(),
                    };
                }
            }
        }
    } else {
        let mut cached_toks = None;
        for leaf in &mut leaves {
            let is_bare_extra_summon_cat = matches!(
                &leaf.entity,
                EntitySpan::Requirement { query, .. }
                    if is_bare_extra_deck_monster_category_query(query)
            );
            if is_bare_extra_summon_cat {
                let toks = cached_toks.get_or_insert_with(|| tokenize_psct(text));
                let cut = toks.partition_point(|t| t.span.end <= leaf.span.start);
                let mut pre = toks[..cut].iter().rev();
                let prev = loop {
                    match pre.next() {
                        Some(t)
                            if matches!(t.tok, Token::Number(_))
                                || t.is_any_word(&["a", "an", "the"]) =>
                        {
                            continue;
                        }
                        other => break other,
                    }
                };
                if prev.is_some_and(|t| t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon)) {
                    leaf.entity = EntitySpan::PlainText;
                }
            }
        }
    }
    leaves
}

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
