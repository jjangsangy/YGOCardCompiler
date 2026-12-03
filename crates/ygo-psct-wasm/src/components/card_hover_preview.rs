use crate::bridge::{
    clear_hover_target_tracking, compute_hover_placement_from_dom, HoverPlacement,
};
use crate::components::card_dossier::{format_pendulum_scale_note, pre_psct_warning_notice};
use crate::components::card_svg::CardSvgView;
use crate::components::master_duel_badges::{
    render_master_duel_format_badges, render_master_duel_overview_badge, MdRaritySurface,
};
use crate::components::{
    describe_frame_tag_and_slug, resolve_card_art_url_from_ptr, resolve_ui_orb_asset_url,
    resolve_ui_property_badge, ActiveRequirementQuery,
};
use dioxus::prelude::*;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::{BanlistStatus, CardIndex, CardMetaFlags};
use ygo_psct_core::gist::{extract_card_gist, CardGist, RulingCallout, TacticalCategory};
use ygo_psct_core::svg_card::ocg_circled_number;
use ygo_psct_core::types::{
    classify_release_era, format_release_date_iso, AnnotatedSpan, Block, CardData, CardDocument,
    CardType, ConjunctionKind, EntitySpan, ParsedSentence,
};
use ygo_psct_core::visualizer::VisualStep;
use ygo_psct_core::yugilife::yugilife_assets;

pub const HOVER_MARGIN_PX: f64 = 12.0;
pub const HOVER_GAP_PX: f64 = 14.0;
pub const HOVER_TARGET_WIDTH_PX: f64 = 920.0;
pub const HOVER_DENSE_MAX_WIDTH_PX: f64 = 980.0;
pub const HOVER_MIN_TARGET_WIDTH_PX: f64 = 700.0;
pub const HOVER_VIEWPORT_WIDTH_RATIO: f64 = 0.595;
pub const HOVER_COMPACT_LAYOUT_WIDTH_PX: f64 = 720.0;
pub const HOVER_MIN_SPLIT_WIDTH_PX: f64 = 560.0;
pub const HOVER_NARROW_RECIPES_WIDTH_PX: f64 = 520.0;
pub const HOVER_COMPACT_SPLIT_WIDTH_PX: f64 = 480.0;
pub const HOVER_MIN_CURSOR_FALLBACK_WIDTH_PX: f64 = 360.0;
pub const HOVER_DEFAULT_HEIGHT_PX: f64 = 380.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverArchetypeEntry {
    pub name: String,
    pub count: usize,
}

const MAX_TRACKED_HOVER_BLOCKS: usize = 12;
const MAX_TRACKED_HOVER_BULLETS: usize = 6;

#[derive(Debug, Clone, Copy, Default)]
pub struct HoverBlockMetric {
    pub main_chars: u16,
    pub trail_chars: u16,
    pub bullet_lens: [u16; MAX_TRACKED_HOVER_BULLETS],
    pub bullet_count: u8,
    pub inline_pills: u8,
    pub is_numbered: bool,
    pub is_pendulum_group: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HoverLayoutMetrics {
    pub is_dense: bool,
    pub has_pendulum_group: bool,
    pub has_monster_group: bool,
    pub has_pre_psct_warning: bool,
    pub block_count: u8,
    pub blocks: [HoverBlockMetric; MAX_TRACKED_HOVER_BLOCKS],
    pub arch_pill_px: f32,
    pub role_pill_px: f32,
    pub ruling_pill_px: f32,
    pub alias_note_chars: u8,
    pub cond_alias_note_chars: u8,
    pub alias_callout_chars: u8,
    pub cond_alias_callout_chars: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverDossierSection {
    Telemetry,
    Ledger,
    Roles,
    Rulings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoverDossierSplitPlan {
    left: [HoverDossierSection; 4],
    left_len: u8,
    right: [HoverDossierSection; 4],
    right_len: u8,
}

impl HoverDossierSplitPlan {
    #[inline]
    pub fn left(&self) -> &[HoverDossierSection] {
        &self.left[..usize::from(self.left_len)]
    }

    #[inline]
    pub fn right(&self) -> &[HoverDossierSection] {
        &self.right[..usize::from(self.right_len)]
    }
}

#[derive(Clone)]
pub struct HoverCardBundle {
    pub doc: Rc<CardDocument>,
    pub visual_steps: Rc<[VisualStep]>,
    pub gist: Rc<CardGist>,
    pub archetypes: Rc<[HoverArchetypeEntry]>,
    pub type_line: Rc<str>,
    pub stat_line: Option<Rc<str>>,
    pub scale_badge: Option<Rc<str>>,
    pub pendulum_note: Option<Rc<str>>,
    pub release_iso: Option<Rc<str>>,
    pub metrics: HoverLayoutMetrics,
}

type HoverCacheKey = (u32, usize, u32, usize, u32);

thread_local! {
    static HOVER_COMPILED_CACHE: RefCell<HashMap<HoverCacheKey, HoverCardBundle>> =
        RefCell::new(HashMap::with_capacity(64));
    static HOVER_ACTIVE_INDEX: RefCell<Option<Rc<CardIndex>>> = const { RefCell::new(None) };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoveredCardState {
    pub card_id: u32,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub viewport_height: f64,
    pub placement: &'static str,
    pub vertical_align: &'static str,
}

/// Computes viewport-clamped floating preview placement relative to an anchor bounding box
/// `(anchor_left, anchor_top, anchor_right, anchor_bottom)` and viewport `(vw, vh)`,
/// using `HOVER_DEFAULT_HEIGHT_PX` when rendered popover height has not yet been measured.
pub fn compute_viewport_hover_box(
    anchor_left: f64,
    anchor_top: f64,
    anchor_right: f64,
    anchor_bottom: f64,
    vw: f64,
    vh: f64,
    client_x: f64,
) -> Option<HoverPlacement> {
    compute_viewport_hover_box_with_height(
        anchor_left,
        anchor_top,
        anchor_right,
        anchor_bottom,
        vw,
        vh,
        client_x,
        None,
    )
}

/// Computes viewport-clamped floating preview placement for the two-column split popover,
/// adapting vertical sizing to `content_height` when available while clamping strictly
/// within `[12.0, vw - 12.0]` and `[12.0, vh - 12.0]`.
#[allow(clippy::too_many_arguments)]
pub fn compute_viewport_hover_box_with_height(
    anchor_left: f64,
    anchor_top: f64,
    anchor_right: f64,
    anchor_bottom: f64,
    vw: f64,
    vh: f64,
    client_x: f64,
    content_height: Option<f64>,
) -> Option<HoverPlacement> {
    compute_viewport_hover_box_at_point(
        anchor_left,
        anchor_top,
        anchor_right,
        anchor_bottom,
        vw,
        vh,
        client_x,
        0.0,
        content_height,
    )
}

/// Computes target floating preview `(width, height)` for a viewport `(vw, vh)`,
/// scaling smoothly from `700px` on narrower desktops up to `920px` on wide viewports
/// (or up to `980px` when `allow_dense_expand` is enabled for multi-effect Pendulum/boss cards)
/// while clamping strictly within `[1.0, vw - 24.0]` and `[1.0, vh - 24.0]`.
pub fn compute_hover_preview_dimensions_ext(
    vw: f64,
    vh: f64,
    content_height: Option<f64>,
    allow_dense_expand: bool,
) -> (f64, f64) {
    let max_avail_w = (vw - HOVER_MARGIN_PX * 2.0).max(1.0);
    let target_w = if allow_dense_expand {
        HOVER_DENSE_MAX_WIDTH_PX
    } else {
        (vw * HOVER_VIEWPORT_WIDTH_RATIO)
            .round()
            .clamp(HOVER_MIN_TARGET_WIDTH_PX, HOVER_TARGET_WIDTH_PX)
    };
    let pw = max_avail_w.min(target_w).round();

    let max_avail_h = (vh - HOVER_MARGIN_PX * 2.0).max(1.0);
    let requested_h = content_height
        .filter(|&h| h > 0.0)
        .map(f64::round)
        .unwrap_or(HOVER_DEFAULT_HEIGHT_PX);
    let ph = requested_h.clamp(1.0, max_avail_h);
    (pw, ph)
}

pub fn compute_hover_preview_dimensions(
    vw: f64,
    vh: f64,
    content_height: Option<f64>,
) -> (f64, f64) {
    compute_hover_preview_dimensions_ext(vw, vh, content_height, false)
}

/// Computes viewport-clamped floating preview placement relative to an anchor box and pointer
/// coordinates `(client_x, client_y)`.
#[allow(clippy::too_many_arguments)]
pub fn compute_viewport_hover_box_at_point(
    anchor_left: f64,
    anchor_top: f64,
    anchor_right: f64,
    anchor_bottom: f64,
    vw: f64,
    vh: f64,
    client_x: f64,
    client_y: f64,
    content_height: Option<f64>,
) -> Option<HoverPlacement> {
    compute_viewport_hover_box_at_point_ext(
        anchor_left,
        anchor_top,
        anchor_right,
        anchor_bottom,
        vw,
        vh,
        client_x,
        client_y,
        content_height,
        false,
    )
}

/// Extended placement solver supporting `allow_dense_expand` for ultra-dense multi-effect / Pendulum
/// cards when unobstructed horizontal viewport space is available.
#[allow(clippy::too_many_arguments)]
pub fn compute_viewport_hover_box_at_point_ext(
    anchor_left: f64,
    anchor_top: f64,
    anchor_right: f64,
    anchor_bottom: f64,
    vw: f64,
    vh: f64,
    client_x: f64,
    client_y: f64,
    content_height: Option<f64>,
    allow_dense_expand: bool,
) -> Option<HoverPlacement> {
    let rect_w = anchor_right - anchor_left;
    let rect_h = anchor_bottom - anchor_top;
    if rect_w <= 0.0 || rect_h <= 0.0 || vw <= 0.0 || vh <= 0.0 {
        return None;
    }

    let margin = HOVER_MARGIN_PX;
    let gap = HOVER_GAP_PX;

    let max_avail_w = (vw - margin * 2.0).max(1.0);
    let max_avail_h = (vh - margin * 2.0).max(1.0);
    let (base_pw, ph) =
        compute_hover_preview_dimensions_ext(vw, vh, content_height, allow_dense_expand);
    let mut pw = base_pw;
    let prefers_wide_for_overflow =
        allow_dense_expand || content_height.is_some_and(|h| h > max_avail_h);

    let min_top = margin;
    let max_top = (vh - margin - ph).max(margin);

    let space_right = vw - anchor_right - gap - margin;
    let space_left = anchor_left - gap - margin;
    let max_side_space = space_right.max(space_left);

    let place_beside_anchor = |side_pw: f64| -> HoverPlacement {
        let clamped_pw = side_pw.min(max_avail_w);
        let max_left = (vw - margin - clamped_pw).max(margin);
        let (placement, raw_left) = if space_right >= clamped_pw
            && (space_right >= space_left || space_left < clamped_pw)
        {
            ("right", (anchor_right + gap).round())
        } else {
            ("left", (anchor_left - gap - clamped_pw).round())
        };
        let left = raw_left.clamp(margin, max_left);

        let ideal_top = anchor_top + (rect_h - ph) * 0.5;
        let (top, vertical_align) = if ideal_top <= min_top + 4.0 {
            (min_top, "top")
        } else if ideal_top >= max_top - 4.0 {
            (max_top, "bottom")
        } else {
            (ideal_top.round().clamp(min_top, max_top), "center")
        };

        HoverPlacement {
            left,
            top,
            width: clamped_pw,
            height: ph,
            viewport_height: vh,
            placement,
            vertical_align,
        }
    };

    if space_right >= pw || space_left >= pw {
        return Some(place_beside_anchor(pw));
    }

    if (!prefers_wide_for_overflow && max_side_space >= HOVER_MIN_SPLIT_WIDTH_PX)
        || (prefers_wide_for_overflow && max_side_space >= HOVER_COMPACT_LAYOUT_WIDTH_PX)
    {
        return Some(place_beside_anchor(max_side_space.floor()));
    }

    let max_left = (vw - margin - pw).max(margin);
    let centered_left = (anchor_left + (rect_w - pw) * 0.5)
        .round()
        .clamp(margin, max_left);

    let space_below = vh - anchor_bottom - gap - margin;
    let space_above = anchor_top - gap - margin;
    if space_below >= ph || space_above >= ph {
        let (placement, top, vertical_align) =
            if space_below >= ph && (space_below >= space_above || space_above < ph) {
                (
                    "below",
                    (anchor_bottom + gap).round().clamp(min_top, max_top),
                    "bottom",
                )
            } else {
                (
                    "above",
                    (anchor_top - gap - ph).round().clamp(min_top, max_top),
                    "top",
                )
            };
        return Some(HoverPlacement {
            left: centered_left,
            top,
            width: pw,
            height: ph,
            viewport_height: vh,
            placement,
            vertical_align,
        });
    }

    if max_side_space >= HOVER_COMPACT_SPLIT_WIDTH_PX {
        return Some(place_beside_anchor(max_side_space.floor()));
    }

    let ref_y = if client_y > 0.0 {
        client_y
    } else {
        (anchor_top + rect_h * 0.5).round()
    };
    let cursor_below = vh - ref_y - 18.0 - margin;
    let cursor_above = ref_y - 18.0 - margin;

    if cursor_below >= ph || cursor_above >= ph {
        let (placement, top, vertical_align) =
            if cursor_below >= ph && (cursor_below >= cursor_above || cursor_above < ph) {
                let raw_top = max_top.min((anchor_bottom + gap).max(ref_y + 18.0));
                ("below", raw_top.round().clamp(min_top, max_top), "bottom")
            } else {
                let raw_top = min_top.max((anchor_top - gap - ph).min(ref_y - 18.0 - ph));
                ("above", raw_top.round().clamp(min_top, max_top), "top")
            };
        return Some(HoverPlacement {
            left: centered_left,
            top,
            width: pw,
            height: ph,
            viewport_height: vh,
            placement,
            vertical_align,
        });
    }

    let ref_x = if client_x > 0.0 {
        client_x
    } else {
        (anchor_left + rect_w * 0.5).round()
    };
    let cursor_right = vw - ref_x - 18.0 - margin;
    let cursor_left = ref_x - 18.0 - margin;
    let max_cursor_side = cursor_right.max(cursor_left).floor();

    if base_pw >= HOVER_MIN_TARGET_WIDTH_PX
        && max_cursor_side >= HOVER_MIN_CURSOR_FALLBACK_WIDTH_PX
        && max_cursor_side < pw
    {
        pw = max_cursor_side.min(max_avail_w);
    }
    let max_left = (vw - margin - pw).max(margin);
    let (placement, left) = if cursor_right >= cursor_left {
        ("right", (ref_x + 18.0).clamp(margin, max_left).round())
    } else {
        ("left", (ref_x - 18.0 - pw).clamp(margin, max_left).round())
    };

    let ideal_top = anchor_top + (rect_h - ph) * 0.5;
    let (top, vertical_align) = if ideal_top <= min_top + 4.0 {
        (min_top, "top")
    } else if ideal_top >= max_top - 4.0 {
        (max_top, "bottom")
    } else {
        (ideal_top.round().clamp(min_top, max_top), "center")
    };

    Some(HoverPlacement {
        left: left.clamp(margin, max_left),
        top,
        width: pw,
        height: ph,
        viewport_height: vh,
        placement,
        vertical_align,
    })
}

pub fn show_hover_card_signal(
    mut hovered_card: Signal<Option<HoveredCardState>>,
    card_id: u32,
    client_x: f64,
    client_y: f64,
) {
    if card_id == 0 || card_id == 99999999 {
        return;
    }
    let is_dense = HOVER_ACTIVE_INDEX
        .with(|slot| {
            let borrow = slot.borrow();
            let idx = borrow.as_ref()?;
            let card = idx.get_card(card_id)?;
            Some(resolve_cached_hover_bundle(card, idx).metrics.is_dense)
        })
        .unwrap_or(false);
    let Some(placement) = compute_hover_placement_from_dom(card_id, client_x, client_y, is_dense)
    else {
        return;
    };
    let next = HoveredCardState {
        card_id,
        left: placement.left,
        top: placement.top,
        width: placement.width,
        height: placement.height,
        viewport_height: placement.viewport_height,
        placement: placement.placement,
        vertical_align: placement.vertical_align,
    };
    if let Some(cur) = *hovered_card.peek() {
        if cur.card_id == next.card_id
            && cur.placement == next.placement
            && (cur.left - next.left).abs() < 1.0
            && (cur.top - next.top).abs() < 1.0
            && (cur.width - next.width).abs() < 1.0
            && (cur.viewport_height - next.viewport_height).abs() < 1.0
        {
            return;
        }
    }
    hovered_card.set(Some(next));
}

pub fn clear_hover_card_signal(mut hovered_card: Signal<Option<HoveredCardState>>) {
    clear_hover_target_tracking();
    if hovered_card.peek().is_some() {
        hovered_card.set(None);
    }
}

fn count_leaves_pills(leaves: &[AnnotatedSpan]) -> usize {
    leaves
        .iter()
        .filter(|l| !matches!(l.entity, EntitySpan::PlainText))
        .count()
}

fn count_sentence_pills(sent: &ParsedSentence) -> usize {
    let mut n = 0usize;
    if let Some(cond) = &sent.condition {
        n += 1 + count_leaves_pills(&cond.leaves);
    }
    if let Some(cost) = &sent.cost_or_target {
        n += 1 + count_leaves_pills(&cost.leaves);
    }
    for sub in &sent.resolution.sub_clauses {
        if sub.leading_conjunction.is_some() {
            n += 1;
        }
        n += count_leaves_pills(&sub.leaves);
    }
    n
}

fn push_hover_block_metrics(
    blocks: &[Block],
    is_pendulum_group: bool,
    out: &mut [HoverBlockMetric; MAX_TRACKED_HOVER_BLOCKS],
    out_len: &mut usize,
) -> usize {
    let mut group_blocks = 0usize;
    for block in blocks {
        let metric = match block {
            Block::HeaderMarker { .. } | Block::TriviaGap { .. } => continue,
            Block::MaterialLine { span, leaves, .. }
            | Block::SummonCondition { span, leaves, .. }
            | Block::InherentSummon { span, leaves, .. }
            | Block::RestrictionBlock { span, leaves, .. }
            | Block::FlavorOrReminder { span, leaves, .. } => HoverBlockMetric {
                main_chars: span.len().min(u16::MAX as usize) as u16,
                trail_chars: 0,
                bullet_lens: [0; MAX_TRACKED_HOVER_BULLETS],
                bullet_count: 0,
                inline_pills: count_leaves_pills(leaves).min(u8::MAX as usize) as u8,
                is_numbered: false,
                is_pendulum_group,
            },
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                let main_sum: usize = sentences
                    .iter()
                    .map(|s| s.span.len())
                    .sum::<usize>()
                    .saturating_add(sentences.len().saturating_sub(1));
                let trail_sum: usize = trailing_sentences
                    .iter()
                    .map(|s| s.span.len())
                    .sum::<usize>()
                    .saturating_add(trailing_sentences.len());
                let pills_sum: usize = sentences
                    .iter()
                    .chain(trailing_sentences.iter())
                    .map(count_sentence_pills)
                    .sum();
                let mut bullet_lens = [0u16; MAX_TRACKED_HOVER_BULLETS];
                let mut b_count = 0usize;
                for bullet in bullets {
                    let b_pills = count_sentence_pills(&bullet.sentence)
                        + bullet
                            .trailing_sentences
                            .iter()
                            .map(count_sentence_pills)
                            .sum::<usize>();
                    let b_len = bullet
                        .sentence
                        .span
                        .len()
                        .saturating_add(
                            bullet
                                .trailing_sentences
                                .iter()
                                .map(|s| s.span.len() + 1)
                                .sum::<usize>(),
                        )
                        .saturating_add(b_pills)
                        .min(u16::MAX as usize) as u16;
                    if b_count < MAX_TRACKED_HOVER_BULLETS {
                        bullet_lens[b_count] = b_len;
                        b_count += 1;
                    } else {
                        bullet_lens[MAX_TRACKED_HOVER_BULLETS - 1] =
                            bullet_lens[MAX_TRACKED_HOVER_BULLETS - 1].saturating_add(b_len);
                    }
                }
                HoverBlockMetric {
                    main_chars: main_sum.min(u16::MAX as usize) as u16,
                    trail_chars: trail_sum.min(u16::MAX as usize) as u16,
                    bullet_lens,
                    bullet_count: b_count as u8,
                    inline_pills: pills_sum.min(u8::MAX as usize) as u8,
                    is_numbered: true,
                    is_pendulum_group,
                }
            }
        };
        group_blocks += 1;
        if *out_len < MAX_TRACKED_HOVER_BLOCKS {
            out[*out_len] = metric;
            *out_len += 1;
        } else {
            let last = &mut out[MAX_TRACKED_HOVER_BLOCKS - 1];
            last.main_chars = last
                .main_chars
                .saturating_add(metric.main_chars)
                .saturating_add(metric.trail_chars);
            last.inline_pills = last.inline_pills.saturating_add(metric.inline_pills);
        }
    }
    group_blocks
}

fn build_hover_layout_metrics(
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
    archetypes: &[HoverArchetypeEntry],
    index: &CardIndex,
) -> HoverLayoutMetrics {
    let mut blocks = [HoverBlockMetric::default(); MAX_TRACKED_HOVER_BLOCKS];
    let mut tracked_len = 0usize;
    let pend_block_count =
        push_hover_block_metrics(&doc.pendulum_blocks, true, &mut blocks, &mut tracked_len);
    let mon_block_count =
        push_hover_block_metrics(&doc.monster_blocks, false, &mut blocks, &mut tracked_len);
    let total_block_count = pend_block_count + mon_block_count;
    let has_pend = pend_block_count > 0;
    let is_dense = doc.raw_text.len() >= 560
        || (has_pend && (doc.raw_text.len() >= 360 || total_block_count >= 5))
        || total_block_count >= 6
        || gist.recipes.len() >= 4;

    let arch_pill_px: f32 = archetypes
        .iter()
        .map(|a| (a.name.len() as f32) * 6.4 + 38.0)
        .sum();
    let role_pill_px: f32 = gist
        .role_mask
        .iter()
        .filter(|&t| crate::components::card_dossier::is_role_tag_visible_in_ui(gist.role_mask, t))
        .map(|t| (t.label().len() as f32) * 6.1 + 16.0)
        .sum();
    let has_always_alias = card.alias != 0 && card.alias != card.id;
    let has_cond_alias = card
        .conditional_alias
        .is_some_and(|id| id != 0 && id != card.id);
    let ruling_pill_px: f32 = gist
        .callouts
        .iter()
        .copied()
        .filter(|&c| {
            crate::components::card_dossier::is_callout_visible_in_ui(
                c,
                has_always_alias,
                has_cond_alias,
            )
        })
        .map(|c| (compact_hover_badge_label(c.badge_label()).len() as f32) * 6.1 + 16.0)
        .sum();

    let (alias_note_chars, alias_callout_chars) = if card.alias != 0 && card.alias != card.id {
        let name_len = index.get_card(card.alias).map_or(9, |c| c.name.len());
        (
            (20 + name_len).min(u8::MAX as usize) as u8,
            (9 + name_len).min(u8::MAX as usize) as u8,
        )
    } else {
        (0, 0)
    };
    let (cond_alias_note_chars, cond_alias_callout_chars) = card
        .conditional_alias
        .filter(|&id| id != 0 && id != card.id)
        .map(|tid| {
            let name_len = index.get_card(tid).map_or(9, |c| c.name.len());
            (
                (25 + name_len).min(u8::MAX as usize) as u8,
                (11 + name_len).min(u8::MAX as usize) as u8,
            )
        })
        .unwrap_or((0, 0));

    HoverLayoutMetrics {
        is_dense,
        has_pendulum_group: has_pend,
        has_monster_group: mon_block_count > 0,
        has_pre_psct_warning: pre_psct_warning_notice(card).is_some(),
        block_count: tracked_len as u8,
        blocks,
        arch_pill_px,
        role_pill_px,
        ruling_pill_px,
        alias_note_chars,
        cond_alias_note_chars,
        alias_callout_chars,
        cond_alias_callout_chars,
    }
}

#[derive(Default)]
struct FlexWrapSim {
    avail_w: f64,
    gap_x: f64,
    cur_row_w: f64,
    total_lines: usize,
}

impl FlexWrapSim {
    #[inline]
    fn new(avail_w: f64, gap_x: f64) -> Self {
        Self {
            avail_w: avail_w.max(64.0),
            gap_x,
            cur_row_w: 0.0,
            total_lines: 0,
        }
    }

    #[inline]
    fn push_pill(&mut self, pill_w: f64) {
        if pill_w > self.avail_w {
            if self.cur_row_w > 0.0 {
                self.cur_row_w = 0.0;
            }
            let inner_wrap_w = (self.avail_w - 10.0).max(52.0);
            let lines = (pill_w / inner_wrap_w).ceil() as usize;
            self.total_lines += lines.max(1);
        } else if self.cur_row_w == 0.0 {
            self.total_lines += 1;
            self.cur_row_w = pill_w;
        } else if self.cur_row_w + self.gap_x + pill_w <= self.avail_w {
            self.cur_row_w += self.gap_x + pill_w;
        } else {
            self.total_lines += 1;
            self.cur_row_w = pill_w;
        }
    }

    #[inline]
    fn height(&self, sec_chrome_h: f64, pill_row_h: f64) -> f64 {
        sec_chrome_h + (self.total_lines.max(1) as f64) * pill_row_h
    }
}

/// Pure $O(1)$, zero-allocation column-height balancer that chooses how many ordered movable
/// Dossier sections (`[Telemetry, Ledger, Roles, Rulings]`) flow beneath `CardSvgView` in
/// `.hover-preview-card-col` versus remaining in `.hover-preview-info-col`, while guaranteeing
/// that `Effect Recipes` is **always** anchored in `.hover-preview-info-col`.
pub fn compute_hover_dossier_split(
    card: &CardData,
    bundle: &HoverCardBundle,
    preview_width: f64,
    viewport_height: f64,
) -> HoverDossierSplitPlan {
    let m = &bundle.metrics;
    let gist = &bundle.gist;
    let vh = if viewport_height > 0.0 {
        viewport_height
    } else {
        1080.0
    };
    let has_always_alias = card.alias != 0 && card.alias != card.id;
    let has_cond_alias = card
        .conditional_alias
        .is_some_and(|id| id != 0 && id != card.id);
    let has_pendulum_note = bundle.pendulum_note.is_some();
    let has_ledger =
        !bundle.archetypes.is_empty() || has_always_alias || has_cond_alias || has_pendulum_note;
    let has_roles = !gist.role_mask.is_empty();
    let has_rulings = gist.callouts.iter().copied().any(|c| {
        crate::components::card_dossier::is_callout_visible_in_ui(
            c,
            has_always_alias,
            has_cond_alias,
        )
    });

    let mut present = [HoverDossierSection::Telemetry; 4];
    let mut n = 1usize;
    if has_ledger {
        present[n] = HoverDossierSection::Ledger;
        n += 1;
    }
    if has_roles {
        present[n] = HoverDossierSection::Roles;
        n += 1;
    }
    if has_rulings {
        present[n] = HoverDossierSection::Rulings;
        n += 1;
    }

    let build_plan = |split_k: usize| -> HoverDossierSplitPlan {
        let mut left = [HoverDossierSection::Telemetry; 4];
        let mut right = [HoverDossierSection::Telemetry; 4];
        left[..split_k].copy_from_slice(&present[..split_k]);
        let r_len = n - split_k;
        right[..r_len].copy_from_slice(&present[split_k..n]);
        HoverDossierSplitPlan {
            left,
            left_len: split_k as u8,
            right,
            right_len: r_len as u8,
        }
    };

    if preview_width < HOVER_COMPACT_SPLIT_WIDTH_PX {
        return build_plan(0);
    }

    let is_compact_w = preview_width < HOVER_COMPACT_LAYOUT_WIDTH_PX;
    let is_dense_short_vp = m.is_dense && vh <= 780.0;
    let is_short_or_narrow_vp = vh <= 820.0 || preview_width <= 800.0;

    let (stage_pad_x, col_gap, card_col_w) = if is_compact_w {
        let pad_x = if is_dense_short_vp {
            22.0
        } else if m.is_dense {
            28.0
        } else {
            22.0
        };
        let gap_x = if is_dense_short_vp {
            10.9
        } else if m.is_dense {
            13.1
        } else {
            9.9
        };
        let inner = (preview_width - pad_x).max(320.0);
        (pad_x, gap_x, (inner * 0.30).clamp(176.0, 210.0))
    } else if is_dense_short_vp {
        let inner = (preview_width - 22.0).max(400.0);
        (22.0, 10.9, (inner * 0.265).clamp(204.0, 252.0))
    } else if m.is_dense {
        let inner = (preview_width - 28.0).max(400.0);
        (28.0, 13.1, (inner * 0.325).clamp(232.0, 296.0))
    } else if is_short_or_narrow_vp {
        let inner = (preview_width - 26.0).max(400.0);
        (26.0, 12.8, (inner * 0.325).clamp(232.0, 296.0))
    } else {
        let inner = (preview_width - 32.0).max(400.0);
        (32.0, 15.2, (inner * 0.325).clamp(232.0, 296.0))
    };
    let stage_inner_w = (preview_width - stage_pad_x).max(320.0);
    let info_col_w = (stage_inner_w - card_col_w - col_gap).max(200.0);
    let left_base_h = card_col_w * (1185.0 / 813.0);

    let (font_px, line_h, group_chrome, block_pad, block_gap, col_item_gap) = if is_dense_short_vp {
        (13.28, 18.33, 26.5, 8.4, 2.9, 3.5)
    } else if is_compact_w && !m.is_dense {
        (14.08, 20.28, 29.0, 10.3, 4.5, 4.8)
    } else if m.is_dense {
        (14.56, 21.26, 29.8, 10.9, 4.2, 5.4)
    } else if is_short_or_narrow_vp {
        (14.4, 21.02, 31.0, 12.2, 4.5, 5.4)
    } else {
        (15.44, 23.47, 35.2, 14.8, 6.1, 7.0)
    };
    let glyph_px = font_px * 0.468;
    let plain_cpl = (((info_col_w - 38.0).max(130.0) / glyph_px).floor() as usize).max(20);
    let eff_cpl = (((info_col_w - 60.0).max(115.0) / glyph_px).floor() as usize).max(18);
    let bullet_cpl = (((info_col_w - 74.0).max(105.0) / glyph_px).floor() as usize).max(16);

    let mut breakdown_h = 0.0;
    let group_count = u8::from(m.has_pendulum_group) + u8::from(m.has_monster_group);
    if group_count > 0 {
        breakdown_h += f64::from(group_count) * group_chrome;
        if group_count > 1 {
            breakdown_h += col_item_gap;
        }
        let mut pend_seen = 0u8;
        let mut mon_seen = 0u8;
        for b in &m.blocks[..usize::from(m.block_count)] {
            let seen = if b.is_pendulum_group {
                &mut pend_seen
            } else {
                &mut mon_seen
            };
            if *seen > 0 {
                breakdown_h += block_gap;
            }
            *seen += 1;
            breakdown_h += block_pad;
            let pill_equiv_chars = usize::from(b.inline_pills);
            if b.is_numbered {
                if b.bullet_count == 0 {
                    let chars = usize::from(b.main_chars)
                        .saturating_add(usize::from(b.trail_chars))
                        .saturating_add(pill_equiv_chars);
                    let lines = chars.max(1).div_ceil(eff_cpl);
                    breakdown_h += (lines as f64) * line_h;
                } else {
                    if b.main_chars > 0 {
                        let chars = usize::from(b.main_chars).saturating_add(pill_equiv_chars / 2);
                        let lines = chars.div_ceil(eff_cpl);
                        breakdown_h += (lines as f64) * line_h + 2.5;
                    }
                    for &blen in &b.bullet_lens[..usize::from(b.bullet_count)] {
                        let blines = usize::from(blen).max(1).div_ceil(bullet_cpl);
                        breakdown_h += (blines as f64) * line_h + 2.4;
                    }
                    if b.trail_chars > 0 {
                        let tlines = usize::from(b.trail_chars).div_ceil(eff_cpl);
                        breakdown_h += (tlines as f64) * line_h;
                    }
                }
            } else {
                let chars = usize::from(b.main_chars).saturating_add(pill_equiv_chars);
                let lines = chars.max(1).div_ceil(plain_cpl);
                breakdown_h += (lines as f64) * line_h;
            }
        }
    }

    let recipes = &gist.recipes;
    let recipes_h = if recipes.is_empty() {
        0.0
    } else {
        let is_two_col_recipes = preview_width >= HOVER_NARROW_RECIPES_WIDTH_PX
            && (recipes.len() >= 4 || (m.is_dense && recipes.len() >= 2));
        let (header_and_pad, row_line_h, row_pad, row_gap, recipe_char_px) = if is_dense_short_vp {
            (22.5, 13.5, 5.8, 2.2, 5.4)
        } else if m.is_dense || is_compact_w || is_short_or_narrow_vp {
            (24.5, 14.5, 6.2, 2.6, 5.55)
        } else {
            (27.5, 15.4, 7.2, 3.2, 5.75)
        };
        let recipe_prefix_chars = |r: &ygo_psct_core::gist::EffectRecipe| -> usize {
            let mut c = 3usize;
            if let Some((w_lbl, _)) = r.primary_window_badge() {
                c += compact_hover_badge_label(w_lbl).len() + 3;
            }
            if let Some((l_lbl, _)) = r.location_badge() {
                c += l_lbl.len() + 3;
            }
            c
        };
        if is_two_col_recipes {
            let cell_w = ((info_col_w - 24.0) * 0.5).max(104.0);
            let rcpl = (((cell_w - 14.0) / recipe_char_px).floor() as usize).max(16);
            let mut rows_h = 0.0;
            let mut idx = 0;
            while idx < recipes.len() {
                if idx > 0 {
                    rows_h += row_gap;
                }
                let l1 = (recipe_prefix_chars(&recipes[idx]) + recipes[idx].summary.len())
                    .div_ceil(rcpl);
                let l2 = recipes.get(idx + 1).map_or(1, |r2| {
                    (recipe_prefix_chars(r2) + r2.summary.len()).div_ceil(rcpl)
                });
                rows_h += (l1.max(l2) as f64) * row_line_h + row_pad;
                idx += 2;
            }
            header_and_pad + rows_h
        } else {
            let rcpl = (((info_col_w - 28.0) / recipe_char_px).floor() as usize).max(20);
            let mut rows_h = 0.0;
            for (idx, r) in recipes.iter().enumerate() {
                if idx > 0 {
                    rows_h += row_gap;
                }
                let lines = (recipe_prefix_chars(r) + r.summary.len()).div_ceil(rcpl);
                rows_h += (lines as f64) * row_line_h + row_pad;
            }
            header_and_pad + rows_h
        }
    };

    let dossier_gap = if is_dense_short_vp {
        2.9
    } else if m.is_dense || is_compact_w || is_short_or_narrow_vp {
        3.5
    } else {
        4.5
    };
    let left_col_dossier_top_gap = if is_dense_short_vp {
        3.5
    } else if is_compact_w {
        4.8
    } else if m.is_dense || is_short_or_narrow_vp {
        5.4
    } else {
        6.7
    };

    let warn_left = if m.has_pre_psct_warning { 46.0 } else { 0.0 };
    let warn_right = if m.has_pre_psct_warning { 24.0 } else { 0.0 };
    let telemetry_left_h = (if is_compact_w || is_dense_short_vp {
        84.0
    } else if m.is_dense || is_short_or_narrow_vp {
        76.0
    } else {
        81.0
    }) + warn_left;
    let telemetry_right_h = if is_compact_w {
        74.0 + warn_right
    } else if is_dense_short_vp {
        46.0 + warn_right
    } else if m.is_dense || is_short_or_narrow_vp {
        49.0 + warn_right
    } else {
        54.0 + warn_right
    };

    let pill_font_scale = if is_dense_short_vp || is_short_or_narrow_vp {
        0.955
    } else {
        1.0
    };
    let pill_gap_x = if is_short_or_narrow_vp { 2.9 } else { 3.5 };
    let pill_row_h = if is_dense_short_vp {
        18.2
    } else if m.is_dense || is_compact_w || is_short_or_narrow_vp {
        19.2
    } else {
        20.6
    };
    let sec_chrome_h = if is_dense_short_vp {
        22.5
    } else if m.is_dense || is_compact_w || is_short_or_narrow_vp {
        24.8
    } else {
        27.5
    };
    let left_inner_w = (card_col_w - 16.0).max(116.0);
    let right_inner_w = (info_col_w - 18.0).max(170.0);
    let right_dual_inner_w = ((info_col_w - 26.0) * 0.5).max(105.0);

    let sim_ledger_h = |avail_w: f64| -> f64 {
        let mut sim = FlexWrapSim::new(avail_w, pill_gap_x);
        for arch in bundle.archetypes.iter() {
            sim.push_pill(((arch.name.len() as f64) * 6.3 + 38.0) * pill_font_scale);
        }
        if m.alias_note_chars > 0 {
            sim.push_pill(((f64::from(m.alias_note_chars)) * 6.0 + 16.0) * pill_font_scale);
        }
        if m.cond_alias_note_chars > 0 {
            sim.push_pill(((f64::from(m.cond_alias_note_chars)) * 6.0 + 16.0) * pill_font_scale);
        }
        if let Some(p_note) = bundle.pendulum_note.as_deref() {
            sim.push_pill(((p_note.len() as f64) * 5.95 + 16.0) * pill_font_scale);
        }
        sim.height(sec_chrome_h, pill_row_h)
    };

    let sim_roles_h = |avail_w: f64| -> f64 {
        let mut sim = FlexWrapSim::new(avail_w, pill_gap_x);
        for tag in gist.role_mask.iter().filter(|&t| {
            crate::components::card_dossier::is_role_tag_visible_in_ui(gist.role_mask, t)
        }) {
            sim.push_pill(((tag.label().len() as f64) * 6.0 + 16.0) * pill_font_scale);
        }
        sim.height(sec_chrome_h, pill_row_h)
    };

    let sim_rulings_h = |avail_w: f64| -> f64 {
        let mut sim = FlexWrapSim::new(avail_w, pill_gap_x);
        for c in gist.callouts.iter().copied().filter(|&c| {
            crate::components::card_dossier::is_callout_visible_in_ui(
                c,
                has_always_alias,
                has_cond_alias,
            )
        }) {
            let chars = match c {
                RulingCallout::AlwaysTreatedAs { target_id }
                    if target_id != 0 && m.alias_callout_chars > 0 =>
                {
                    usize::from(m.alias_callout_chars)
                }
                RulingCallout::ConditionalAlias { target_id }
                    if target_id != 0 && m.cond_alias_callout_chars > 0 =>
                {
                    usize::from(m.cond_alias_callout_chars)
                }
                _ => compact_hover_badge_label(c.badge_label()).len(),
            };
            sim.push_pill(((chars as f64) * 6.0 + 16.0) * pill_font_scale);
        }
        sim.height(sec_chrome_h, pill_row_h)
    };

    let ledger_left_h = sim_ledger_h(left_inner_w);
    let ledger_right_h = sim_ledger_h(right_inner_w);

    let roles_left_h = sim_roles_h(left_inner_w);
    let roles_right_solo_h = sim_roles_h(right_inner_w);
    let roles_right_dual_h = sim_roles_h(right_dual_inner_w);

    let rulings_left_h = sim_rulings_h(left_inner_w);
    let rulings_right_solo_h = sim_rulings_h(right_inner_w);
    let rulings_right_dual_h = sim_rulings_h(right_dual_inner_w);

    let max_k = if recipes.is_empty() {
        n.saturating_sub(1)
    } else {
        n
    };

    let mut best_k = 0usize;
    let mut best_score = f64::INFINITY;

    for k in 0..=max_k {
        let mut left_h = left_base_h;
        if k > 0 {
            left_h += left_col_dossier_top_gap;
            for (i, &sec) in present[..k].iter().enumerate() {
                if i > 0 {
                    left_h += dossier_gap;
                }
                left_h += match sec {
                    HoverDossierSection::Telemetry => telemetry_left_h,
                    HoverDossierSection::Ledger => ledger_left_h,
                    HoverDossierSection::Roles => roles_left_h,
                    HoverDossierSection::Rulings => rulings_left_h,
                };
            }
        }

        let right_slice = &present[k..n];
        let mut has_r_roles = false;
        let mut has_r_rulings = false;
        for &sec in right_slice {
            if sec == HoverDossierSection::Roles {
                has_r_roles = true;
            } else if sec == HoverDossierSection::Rulings {
                has_r_rulings = true;
            }
        }
        let both_roles_and_rulings_right = has_r_roles && has_r_rulings;

        let mut right_dossier_h = 0.0;
        let mut right_dossier_items = 0usize;
        for &sec in right_slice {
            match sec {
                HoverDossierSection::Telemetry => {
                    if right_dossier_items > 0 {
                        right_dossier_h += dossier_gap;
                    }
                    right_dossier_h += telemetry_right_h;
                    right_dossier_items += 1;
                }
                HoverDossierSection::Ledger => {
                    if right_dossier_items > 0 {
                        right_dossier_h += dossier_gap;
                    }
                    right_dossier_h += ledger_right_h;
                    right_dossier_items += 1;
                }
                HoverDossierSection::Roles => {
                    if right_dossier_items > 0 {
                        right_dossier_h += dossier_gap;
                    }
                    if both_roles_and_rulings_right {
                        right_dossier_h += roles_right_dual_h.max(rulings_right_dual_h);
                    } else {
                        right_dossier_h += roles_right_solo_h;
                    }
                    right_dossier_items += 1;
                }
                HoverDossierSection::Rulings => {
                    if !both_roles_and_rulings_right {
                        if right_dossier_items > 0 {
                            right_dossier_h += dossier_gap;
                        }
                        right_dossier_h += rulings_right_solo_h;
                        right_dossier_items += 1;
                    }
                }
            }
        }
        if recipes_h > 0.0 {
            if right_dossier_items > 0 {
                right_dossier_h += dossier_gap;
            }
            right_dossier_h += recipes_h;
            right_dossier_items += 1;
        }

        let mut right_h = breakdown_h;
        if right_dossier_items > 0 {
            if breakdown_h > 0.0 {
                right_h += col_item_gap + 2.2;
            }
            right_h += right_dossier_h;
        }

        let peak = left_h.max(right_h);
        let under = (right_h - left_h).max(0.0);
        let over = (left_h - right_h).max(0.0);
        if k > 0 && over > 56.0 {
            continue;
        }
        let score = peak + 0.22 * under + 0.90 * over;
        if score + 0.5 < best_score {
            best_score = score;
            best_k = k;
        }
    }

    build_plan(best_k)
}

/// Resolves or compiles the cached `HoverCardBundle` (`CardDocument`, `VisualStep`s, `CardGist`,
/// lightweight archetype `(name, count)` pairs, and precomputed header/layout metrics) without
/// allocating full `CardSummary` slices or triggering extra artwork network requests.
pub fn resolve_cached_hover_bundle(card: &CardData, index: &CardIndex) -> HoverCardBundle {
    let key = (
        card.id,
        index.cards().len(),
        card.card_type.bits(),
        card.desc.len(),
        card.level,
    );
    HOVER_COMPILED_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(bundle) = map.get(&key) {
            return bundle.clone();
        }
        if map.len() >= 96 {
            map.clear();
        }
        let doc = Rc::new(compile_card(card, Some(index)));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = Rc::new(extract_card_gist(card, &doc, &steps_vec));
        let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);

        let resolved_archs = index.archetypes_for_card(card);
        let mut arch_entries = Vec::with_capacity(resolved_archs.len());
        for arch in resolved_archs {
            let count = index.count_cards_for_resolved_archetype(arch);
            if count > 0 {
                arch_entries.push(HoverArchetypeEntry {
                    name: arch.name.clone(),
                    count,
                });
            }
        }
        let metrics = build_hover_layout_metrics(card, &doc, &gist, &arch_entries, index);
        let archetypes: Rc<[HoverArchetypeEntry]> = Rc::from(arch_entries);
        let type_line: Rc<str> = Rc::from(format_hover_type_line(card));
        let stat_line: Option<Rc<str>> = format_hover_monster_stats(card).map(Rc::from);
        let scale_badge: Option<Rc<str>> = if card.card_type.is_pendulum() {
            let ls = card.left_scale();
            let rs = card.right_scale();
            if ls == rs {
                Some(Rc::from(format!("◇ Scale {ls}")))
            } else {
                Some(Rc::from(format!("◇ Scale {ls}/{rs}")))
            }
        } else {
            None
        };
        let pendulum_note: Option<Rc<str>> = if card.card_type.is_pendulum() {
            Some(Rc::from(format_pendulum_scale_note(
                card.left_scale(),
                card.right_scale(),
            )))
        } else {
            None
        };
        let eff_days = card.effective_release_date().unwrap_or(0);
        let release_iso: Option<Rc<str>> = format_release_date_iso(eff_days).map(Rc::from);

        let bundle = HoverCardBundle {
            doc,
            visual_steps,
            gist,
            archetypes,
            type_line,
            stat_line,
            scale_badge,
            pendulum_note,
            release_iso,
            metrics,
        };
        map.insert(key, bundle.clone());
        bundle
    })
}

/// Formats `[ Race / Frame / Subtypes ]` for Monsters or `[ Spell Card / Property ]` for Spells/Traps.
pub fn format_hover_type_line(card: &CardData) -> String {
    let ct = card.card_type;
    if ct.is_spell() || ct.is_trap() {
        let kind = if ct.is_spell() {
            "Spell Card"
        } else {
            "Trap Card"
        };
        if let Some((prop_name, _, _)) = resolve_ui_property_badge(ct.bits()) {
            return format!("[ {kind} / {prop_name} ]");
        }
        return format!("[ {kind} / Normal ]");
    }

    let mut out = String::with_capacity(40);
    out.push_str("[ ");
    let mut first = true;
    let mut push_part = |part: &str| {
        if !first {
            out.push_str(" / ");
        }
        out.push_str(part);
        first = false;
    };

    let race_str = card.race.display_name();
    if !race_str.is_empty() {
        push_part(race_str);
    }
    for (flag, label) in [
        (CardType::FUSION, "Fusion"),
        (CardType::SYNCHRO, "Synchro"),
        (CardType::XYZ, "Xyz"),
        (CardType::LINK, "Link"),
        (CardType::RITUAL, "Ritual"),
        (CardType::PENDULUM, "Pendulum"),
        (CardType::TOKEN, "Token"),
        (CardType::TUNER, "Tuner"),
        (CardType::TOON, "Toon"),
        (CardType::SPIRIT, "Spirit"),
        (CardType::UNION, "Union"),
        (CardType::GEMINI, "Gemini"),
        (CardType::FLIP, "Flip"),
    ] {
        if ct.contains(flag) {
            push_part(label);
        }
    }
    if ct.contains(CardType::EFFECT) {
        push_part("Effect");
    } else if ct.contains(CardType::NORMAL) && !ct.contains(CardType::TOKEN) {
        push_part("Normal");
    }
    out.push_str(" ]");
    out
}

/// Formats monster `ATK / DEF` or `ATK / LINK-N` stat text without intermediate `String` allocations per stat.
pub fn format_hover_monster_stats(card: &CardData) -> Option<String> {
    let ct = card.card_type;
    if ct.is_spell() || ct.is_trap() {
        return None;
    }
    let mut out = String::with_capacity(24);
    out.push_str("ATK ");
    if card.atk < 0 {
        out.push('?');
    } else {
        let _ = write!(out, "{}", card.atk);
    }
    if ct.contains(CardType::LINK) {
        let _ = write!(out, " / LINK-{}", card.level_or_rank());
    } else {
        out.push_str(" / DEF ");
        if card.def < 0 {
            out.push('?');
        } else {
            let _ = write!(out, "{}", card.def);
        }
    }
    Some(out)
}

#[inline]
fn has_renderable_blocks(blocks: &[Block]) -> bool {
    blocks
        .iter()
        .any(|b| !matches!(b, Block::HeaderMarker { .. } | Block::TriviaGap { .. }))
}

fn render_hover_card_header(
    card: &CardData,
    bundle: &HoverCardBundle,
    meta_flags: CardMetaFlags,
) -> Element {
    let ct = card.card_type;
    let is_spell_or_trap = ct.is_spell() || ct.is_trap();
    let orb_url = resolve_ui_orb_asset_url(ct.bits(), card.attribute.bits());
    let prop_badge = resolve_ui_property_badge(ct.bits());
    let attr_or_kind_label = if ct.is_spell() {
        "SPELL"
    } else if ct.is_trap() {
        "TRAP"
    } else {
        card.attribute.display_name()
    };
    let lv = card.level_or_rank();
    let assets = yugilife_assets();
    let type_line = bundle.type_line.as_ref();
    let stat_line = bundle.stat_line.as_deref();
    let scale_badge = bundle.scale_badge.as_deref();

    rsx! {
        div {
            class: "hover-card-header",
            div {
                class: "hover-card-header-left",
                div {
                    class: "hover-card-title",
                    "{card.name}"
                }
                div {
                    class: "hover-card-header-sub",
                    span {
                        class: "hover-type-line",
                        "{type_line}"
                    }
                }
            }
            div {
                class: "hover-card-meta-badges hero-overview-badges",
                {render_master_duel_overview_badge(card.id, meta_flags, MdRaritySurface::Hover)}
                span {
                    class: "hover-attr-badge",
                    img {
                        class: "ui-attribute-orb-badge hover-meta-icon",
                        src: "{orb_url}",
                        alt: "",
                        width: "15",
                        height: "15",
                    }
                    span { "{attr_or_kind_label}" }
                }
                if is_spell_or_trap {
                    if let Some((prop_name, _prop_sym, prop_icon_url)) = prop_badge {
                        span {
                            class: "hover-prop-badge",
                            img {
                                class: "ui-property-icon-badge hover-meta-icon",
                                src: "{prop_icon_url}",
                                alt: "",
                                width: "15",
                                height: "15",
                            }
                            span { "{prop_name}" }
                        }
                    } else {
                        span {
                            class: "hover-prop-badge",
                            "Normal"
                        }
                    }
                } else {
                    if ct.contains(CardType::LINK) {
                        span {
                            class: "hover-level-badge hover-link-badge",
                            "LINK-{lv}"
                        }
                    } else if ct.contains(CardType::XYZ) {
                        span {
                            class: "hover-level-badge hover-rank-badge",
                            img {
                                class: "hover-star-icon",
                                src: "{assets.star_rank}",
                                alt: "",
                                width: "13",
                                height: "13",
                            }
                            span { "Rank {lv}" }
                        }
                    } else if lv > 0 {
                        span {
                            class: "hover-level-badge",
                            img {
                                class: "hover-star-icon",
                                src: "{assets.star_level}",
                                alt: "",
                                width: "13",
                                height: "13",
                            }
                            span { "Lv {lv}" }
                        }
                    }
                    if let Some(s_badge) = scale_badge {
                        span {
                            class: "hover-scale-badge",
                            "{s_badge}"
                        }
                    }
                }
                if let Some(stats) = stat_line {
                    span {
                        class: "hover-stat-line",
                        "{stats}"
                    }
                }
            }
        }
    }
}

fn render_hover_effect_breakdown(card: &CardData, doc: &CardDocument) -> Element {
    let has_pendulum = has_renderable_blocks(&doc.pendulum_blocks);
    let has_monster = has_renderable_blocks(&doc.monster_blocks);
    if !has_pendulum && !has_monster {
        return rsx! {};
    }

    let is_flavor_only_monster = !card.card_type.is_spell()
        && !card.card_type.is_trap()
        && ((card.card_type.contains(CardType::NORMAL)
            && !card.card_type.contains(CardType::EFFECT))
            || doc
                .monster_blocks
                .iter()
                .filter(|b| !matches!(b, Block::HeaderMarker { .. } | Block::TriviaGap { .. }))
                .all(|b| matches!(b, Block::FlavorOrReminder { .. })));

    let (monster_section_label, single_section_label, main_title_cls) = if is_flavor_only_monster {
        (
            "Flavor Text",
            "Flavor Text",
            "hover-section-title hover-title-flavor",
        )
    } else {
        (
            "Monster Effect",
            "Card Effect",
            "hover-section-title hover-title-effect",
        )
    };

    rsx! {
        div {
            class: "hover-effect-breakdown",
            if has_pendulum {
                div {
                    class: "hover-section-card hover-breakdown-group hover-pendulum-group",
                    div {
                        class: "hover-section-header",
                        span {
                            class: "hover-section-title hover-title-pendulum",
                            "Pendulum Effect"
                        }
                    }
                    div {
                        class: "hover-section-body hover-breakdown-blocks",
                        {render_static_psct_blocks(&doc.raw_text, &doc.pendulum_blocks, card.id, &card.name)}
                    }
                }
                if has_monster {
                    div {
                        class: "hover-section-card hover-breakdown-group hover-monster-group",
                        div {
                            class: "hover-section-header",
                            span {
                                class: "{main_title_cls}",
                                "{monster_section_label}"
                            }
                        }
                        div {
                            class: "hover-section-body hover-breakdown-blocks",
                            {render_static_psct_blocks(&doc.raw_text, &doc.monster_blocks, card.id, &card.name)}
                        }
                    }
                }
            } else if has_monster {
                div {
                    class: "hover-section-card hover-breakdown-group hover-card-effect-group",
                    div {
                        class: "hover-section-header",
                        span {
                            class: "{main_title_cls}",
                            "{single_section_label}"
                        }
                    }
                    div {
                        class: "hover-section-body hover-breakdown-blocks",
                        {render_static_psct_blocks(&doc.raw_text, &doc.monster_blocks, card.id, &card.name)}
                    }
                }
            }
        }
    }
}

/// Renders compiled `Block` slices as pure static, non-interactive markup (`div`/`span`/`ul`/`li`)
/// with all timing/explanatory chrome omitted and zero intermediate `IndexedBlock` allocations.
pub(crate) fn render_static_psct_blocks(
    raw_text: &str,
    blocks: &[Block],
    card_id: u32,
    card_name: &str,
) -> Element {
    rsx! {
        for (block_idx, block) in blocks.iter().enumerate() {
            match block {
                Block::HeaderMarker { .. } | Block::TriviaGap { .. } => rsx! {},
                Block::MaterialLine { leaves, .. } => rsx! {
                    div {
                        key: "hblock-{block_idx}",
                        class: "psct-block psct-material",
                        "data-block-idx": "{block_idx}",
                        {render_static_psct_leaves(raw_text, leaves, card_id, card_name)}
                    }
                },
                Block::SummonCondition {
                    leaves,
                    has_inherent_summon_proc,
                    visual_steps,
                    ..
                } => {
                    let cls = if *has_inherent_summon_proc && !visual_steps.is_empty() {
                        "psct-block psct-inherent-summon"
                    } else {
                        "psct-block psct-summon-cond"
                    };
                    rsx! {
                        div {
                            key: "hblock-{block_idx}",
                            class: "{cls}",
                            "data-block-idx": "{block_idx}",
                            {render_static_psct_leaves(raw_text, leaves, card_id, card_name)}
                        }
                    }
                }
                Block::InherentSummon { leaves, .. } => rsx! {
                    div {
                        key: "hblock-{block_idx}",
                        class: "psct-block psct-inherent-summon",
                        "data-block-idx": "{block_idx}",
                        {render_static_psct_leaves(raw_text, leaves, card_id, card_name)}
                    }
                },
                Block::NumberedEffect {
                    index,
                    sentences,
                    bullets,
                    trailing_sentences,
                    ..
                } => {
                    let circled = ocg_circled_number(*index);
                    let is_bullets_only = sentences.is_empty() && !bullets.is_empty();
                    let eff_cls = if is_bullets_only {
                        "psct-block psct-effect psct-effect-bullets-only"
                    } else {
                        "psct-block psct-effect"
                    };
                    rsx! {
                        div {
                            key: "hblock-{block_idx}",
                            class: "{eff_cls}",
                            "data-block-idx": "{block_idx}",
                            "data-effect-index": "{index}",
                            span {
                                class: "psct-effect-num",
                                "{circled}"
                            }
                            div {
                                class: "psct-effect-body",
                                for (s_idx, sent) in sentences.iter().enumerate() {
                                    span {
                                        key: "hsent-{s_idx}",
                                        if s_idx > 0 {
                                            " "
                                        }
                                        {render_static_psct_sentence(raw_text, sent, card_id, card_name)}
                                    }
                                }
                                if !sentences.is_empty() && !bullets.is_empty() {
                                    " "
                                }
                                if !bullets.is_empty() {
                                    ul {
                                        class: "psct-bullet-list",
                                        for (b_idx, bullet) in bullets.iter().enumerate() {
                                            li {
                                                key: "hbullet-{b_idx}",
                                                class: "psct-bullet-item",
                                                span { class: "psct-bullet-marker", "●" }
                                                " "
                                                {render_static_psct_sentence(raw_text, &bullet.sentence, card_id, card_name)}
                                                for (bts_idx, b_trail) in bullet.trailing_sentences.iter().enumerate() {
                                                    span {
                                                        key: "hbtrail-{bts_idx}",
                                                        " "
                                                        {render_static_psct_sentence(raw_text, b_trail, card_id, card_name)}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                for (ts_idx, t_sent) in trailing_sentences.iter().enumerate() {
                                    span {
                                        key: "htrail-{ts_idx}",
                                        " "
                                        {render_static_psct_sentence(raw_text, t_sent, card_id, card_name)}
                                    }
                                }
                            }
                        }
                    }
                }
                Block::RestrictionBlock { leaves, .. } => rsx! {
                    div {
                        key: "hblock-{block_idx}",
                        class: "psct-block psct-restriction",
                        "data-block-idx": "{block_idx}",
                        {render_static_psct_leaves(raw_text, leaves, card_id, card_name)}
                    }
                },
                Block::FlavorOrReminder { leaves, .. } => rsx! {
                    div {
                        key: "hblock-{block_idx}",
                        class: "psct-block psct-flavor",
                        "data-block-idx": "{block_idx}",
                        {render_static_psct_leaves(raw_text, leaves, card_id, card_name)}
                    }
                },
            }
        }
    }
}

fn render_static_psct_sentence(
    raw_text: &str,
    sent: &ParsedSentence,
    card_id: u32,
    card_name: &str,
) -> Element {
    rsx! {
        span {
            class: "psct-sentence",
            if let Some(cond) = &sent.condition {
                span {
                    class: "psct-condition",
                    "data-timing": "Condition",
                    {render_static_psct_leaves(raw_text, &cond.leaves, card_id, card_name)}
                    span { class: "psct-delimiter psct-colon", ":" }
                }
            }
            if let Some(cost) = &sent.cost_or_target {
                span {
                    class: "psct-cost",
                    "data-timing": "Cost",
                    {render_static_psct_leaves(raw_text, &cost.leaves, card_id, card_name)}
                    span { class: "psct-delimiter psct-semicolon", ";" }
                }
            }
            span {
                class: "psct-resolution",
                "data-timing": "Resolution",
                for (sub_idx, sub) in sent.resolution.sub_clauses.iter().enumerate() {
                    span {
                        key: "hsub-{sub_idx}",
                        if let Some(conj) = &sub.leading_conjunction {
                            {
                                let conj_text = conj.span.slice(raw_text);
                                let conj_kind = conj.kind;
                                rsx! {
                                    span {
                                        class: "psct-conjunction",
                                        "data-conjunction": "{conj_kind:?}",
                                        "{conj_text}"
                                    }
                                }
                            }
                        }
                        span {
                            class: "psct-subclause",
                            {render_static_psct_leaves(raw_text, &sub.leaves, card_id, card_name)}
                        }
                    }
                }
            }
        }
    }
}

fn render_static_psct_leaves(
    raw_text: &str,
    leaves: &[AnnotatedSpan],
    card_id: u32,
    card_name: &str,
) -> Element {
    rsx! {
        for (leaf_idx, leaf) in leaves.iter().enumerate() {
            {
                let text = leaf.span.slice(raw_text);
                let is_suppressed_ref = ygo_psct_core::entity_query::is_leaf_suppressed_ref(
                    raw_text, leaf, card_id, card_name,
                );

                if is_suppressed_ref {
                    rsx! {
                        span { key: "hleaf-{leaf_idx}", "{text}" }
                    }
                } else {
                    match &leaf.entity {
                        EntitySpan::PlainText => rsx! {
                            span { key: "hleaf-{leaf_idx}", "{text}" }
                        },
                        EntitySpan::Card { id, name } => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
                                class: "psct-entity psct-entity-card",
                                "data-entity-type": "card",
                                "data-card-id": "{id}",
                                "data-card-name": "{name}",
                                "{text}"
                            }
                        },
                        EntitySpan::Archetype {
                            name,
                            category_suffix,
                            ..
                        } => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
                                class: "psct-entity psct-entity-archetype",
                                "data-entity-type": "archetype",
                                "data-archetype": "{name}",
                                "data-category": "{category_suffix}",
                                "{text}"
                            }
                        },
                        EntitySpan::Token { name } => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
                                class: "psct-entity psct-entity-token",
                                "data-entity-type": "token",
                                "data-token-name": "{name}",
                                "{text}"
                            }
                        },
                        EntitySpan::Counter { name } => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
                                class: "psct-entity psct-entity-counter",
                                "data-entity-type": "counter",
                                "data-counter-name": "{name}",
                                "{text}"
                            }
                        },
                        EntitySpan::Requirement { label, .. } => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
                                class: "psct-entity psct-entity-requirement",
                                "data-entity-type": "requirement",
                                "data-label": "{label}",
                                "{text}"
                            }
                        },
                        EntitySpan::QuickEffectMarker => rsx! {
                            span {
                                key: "hleaf-{leaf_idx}",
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

#[inline]
pub(crate) fn compact_hover_badge_label(label: &str) -> &str {
    if label.eq_ignore_ascii_case("Quick Effect") {
        "Quick"
    } else {
        label
    }
}

struct HoverDossierContext<'a> {
    card: &'a CardData,
    bundle: &'a HoverCardBundle,
    index: &'a CardIndex,
    alias_target_name: Option<Cow<'a, str>>,
    cond_alias_target_name: Option<Cow<'a, str>>,
    ledger_title: &'static str,
}

impl<'a> HoverDossierContext<'a> {
    fn new(card: &'a CardData, bundle: &'a HoverCardBundle, index: &'a CardIndex) -> Self {
        let alias_target_name: Option<Cow<'a, str>> = if card.alias != 0 && card.alias != card.id {
            Some(
                index
                    .get_card(card.alias)
                    .map(|c| Cow::Borrowed(c.name.as_str()))
                    .unwrap_or_else(|| Cow::Owned(format!("#{:08}", card.alias))),
            )
        } else {
            None
        };

        let cond_alias_target_name: Option<Cow<'a, str>> = card
            .conditional_alias
            .filter(|&id| id != 0 && id != card.id)
            .map(|target_id| {
                index
                    .get_card(target_id)
                    .map(|c| Cow::Borrowed(c.name.as_str()))
                    .unwrap_or_else(|| Cow::Owned(format!("#{:08}", target_id)))
            });

        let has_identity_notes = alias_target_name.is_some()
            || cond_alias_target_name.is_some()
            || bundle.pendulum_note.is_some();
        let has_archetypes = !bundle.archetypes.is_empty();
        let ledger_title = match (has_archetypes, has_identity_notes) {
            (true, true) => "Archetype & Identity",
            (true, false) => "Archetypes",
            (false, _) => "Card Identity",
        };

        Self {
            card,
            bundle,
            index,
            alias_target_name,
            cond_alias_target_name,
            ledger_title,
        }
    }
}

fn render_hover_telemetry_section(ctx: &HoverDossierContext<'_>) -> Element {
    let card = ctx.card;
    let eff_days = card.effective_release_date().unwrap_or(0);
    let release_iso = ctx.bundle.release_iso.as_deref();
    let release_era = classify_release_era(eff_days);

    let meta_flags = ctx.index.card_meta_flags(card.id);
    let tcg_ban = meta_flags.tcg_ban();
    let ocg_ban = meta_flags.ocg_ban();
    let is_staple = meta_flags.is_staple();
    let pop_rank = ctx.index.card_pop_rank(card.id);
    let mentions_count = ctx.index.incoming_mentions_count(card.id);
    let mentions_word = if mentions_count == 1 {
        "Mention"
    } else {
        "Mentions"
    };
    let pre_psct_warning = pre_psct_warning_notice(card);

    rsx! {
        div {
            class: "hover-section-card hover-telemetry-section",
            div {
                class: "hover-section-header",
                span {
                    class: "hover-section-title hover-title-telemetry",
                    "Format & Telemetry"
                }
            }
            div {
                class: "hover-telemetry-grid",
                div {
                    class: "hover-telemetry-cell",
                    span { class: "hover-telemetry-label", "RELEASE" }
                    div {
                        class: "hover-telemetry-value",
                        if let Some(iso) = release_iso {
                            span {
                                class: "hover-release-date",
                                "data-release-date": "{iso}",
                                "{iso}"
                            }
                        } else {
                            span {
                                class: "hover-release-date muted",
                                "Unreleased"
                            }
                        }
                        if let Some(era) = release_era {
                            span {
                                class: "hover-era-badge dossier-era-badge era-{era.css_slug()}",
                                "data-era": "{era.css_slug()}",
                                "{era.label()}"
                            }
                        }
                    }
                }
                div {
                    class: "hover-telemetry-cell",
                    span { class: "hover-telemetry-label", "FORMAT" }
                    div {
                        class: "hover-telemetry-value",
                        span {
                            class: "hover-ban-badge dossier-ban-badge ban-{tcg_ban.css_slug()}",
                            "data-banlist-tcg": "{tcg_ban.css_slug()}",
                            span { class: "ban-status-dot" }
                            "{tcg_ban.tcg_badge_label()}"
                        }
                        if ocg_ban != BanlistStatus::Unlimited && ocg_ban != tcg_ban {
                            span {
                                class: "hover-ban-badge dossier-ban-badge ban-{ocg_ban.css_slug()}",
                                "data-banlist-ocg": "{ocg_ban.css_slug()}",
                                "{ocg_ban.ocg_badge_label()}"
                            }
                        }
                        {render_master_duel_format_badges(card.id, meta_flags, true)}
                        if is_staple {
                            span {
                                class: "hover-staple-badge dossier-staple-badge",
                                "data-staple": "true",
                                "★ Staple"
                            }
                        }
                    }
                }
                div {
                    class: "hover-telemetry-cell",
                    span { class: "hover-telemetry-label", "POPULARITY" }
                    div {
                        class: "hover-telemetry-value",
                        if let Some(rank) = pop_rank {
                            span {
                                class: "hover-pop-badge dossier-pop-badge",
                                "data-pop-rank": "{rank}",
                                "#{rank}"
                            }
                        } else {
                            span {
                                class: "hover-pop-badge dossier-pop-badge unranked",
                                "Unranked"
                            }
                        }
                    }
                }
                div {
                    class: "hover-telemetry-cell",
                    span { class: "hover-telemetry-label", "MENTIONS" }
                    div {
                        class: "hover-telemetry-value",
                        if mentions_count > 0 {
                            span {
                                class: "hover-mentions-badge",
                                "data-mentions-count": "{mentions_count}",
                                "{mentions_count} {mentions_word}"
                            }
                        } else {
                            span {
                                class: "hover-mentions-badge muted",
                                "data-mentions-count": "0",
                                "0 Mentions"
                            }
                        }
                    }
                }
            }
            if let Some(warning) = pre_psct_warning {
                div {
                    class: "hover-pre-psct-notice",
                    "data-psct-cohort": "{warning.cohort_slug}",
                    span { class: "hover-pre-psct-icon", "aria-hidden": "true", "⚠" }
                    span { class: "hover-pre-psct-title", "{warning.title}" }
                    span {
                        class: "hover-pre-psct-sub",
                        "— Older text format; breakdown & rulings may contain mistakes."
                    }
                }
            }
        }
    }
}

fn render_hover_ledger_section(ctx: &HoverDossierContext<'_>) -> Element {
    let ledger_title = ctx.ledger_title;
    let alias_target_name = ctx.alias_target_name.as_deref();
    let cond_alias_target_name = ctx.cond_alias_target_name.as_deref();
    let pendulum_note = ctx.bundle.pendulum_note.as_deref();

    rsx! {
        div {
            class: "hover-section-card hover-ledger-section",
            div {
                class: "hover-section-header",
                span {
                    class: "hover-section-title hover-title-ledger",
                    "{ledger_title}"
                }
            }
            div {
                class: "hover-section-body hover-dossier-ledger",
                for arch in ctx.bundle.archetypes.iter() {
                    span {
                        key: "harch-{arch.name}",
                        class: "hover-archetype-pill",
                        "data-archetype-pill": "{arch.name}",
                        span { class: "hover-arch-name", "{arch.name}" }
                        span { class: "hover-arch-count", "{arch.count}" }
                    }
                }
                if let Some(alias_name) = alias_target_name {
                    span {
                        class: "hover-identity-note identity-always-alias",
                        "Alias: \"{alias_name}\" (Always)"
                    }
                }
                if let Some(cond_name) = cond_alias_target_name {
                    span {
                        class: "hover-identity-note identity-cond-alias",
                        "Alias: \"{cond_name}\" (Field/GY)"
                    }
                }
                if let Some(p_note) = pendulum_note {
                    span {
                        class: "hover-identity-note identity-pendulum-scale",
                        "{p_note}"
                    }
                }
            }
        }
    }
}

fn render_hover_roles_section(gist: &CardGist) -> Element {
    rsx! {
        div {
            class: "hover-section-card hover-roles-section",
            div {
                class: "hover-section-header",
                span {
                    class: "hover-section-title hover-title-roles",
                    "Tactical Roles"
                }
            }
            div {
                class: "hover-section-body hover-role-tags",
                for cat in TacticalCategory::ALL {
                    for tag in gist.role_mask.iter_category(cat).filter(|&t| {
                        crate::components::card_dossier::is_role_tag_visible_in_ui(
                            gist.role_mask,
                            t,
                        )
                    }) {
                        {
                            let cat_slug = cat.css_slug();
                            let tag_label = tag.label();
                            rsx! {
                                span {
                                    key: "hrole-{tag:?}",
                                    class: "hover-role-tag dossier-role-tag role-cat-{cat_slug}",
                                    "data-role-tag": "{tag:?}",
                                    "data-role-category": "{cat_slug}",
                                    "{tag_label}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_hover_rulings_section(
    gist: &CardGist,
    index: &CardIndex,
    has_always_alias: bool,
    has_cond_alias: bool,
) -> Element {
    let visible_callouts: Vec<RulingCallout> = gist
        .callouts
        .iter()
        .copied()
        .filter(|&c| {
            crate::components::card_dossier::is_callout_visible_in_ui(
                c,
                has_always_alias,
                has_cond_alias,
            )
        })
        .collect();
    if visible_callouts.is_empty() {
        return rsx! {};
    }
    rsx! {
        div {
            class: "hover-section-card hover-rulings-section",
            div {
                class: "hover-section-header",
                span {
                    class: "hover-section-title hover-title-rulings",
                    "Rulings"
                }
            }
            div {
                class: "hover-section-body hover-ruling-badges",
                for (c_idx, callout) in visible_callouts.into_iter().enumerate() {
                    {
                        let slug = callout.css_slug();
                        let badge_label: Cow<'_, str> = match callout {
                            RulingCallout::AlwaysTreatedAs { target_id } if target_id != 0 => {
                                if let Some(t_card) = index.get_card(target_id) {
                                    Cow::Owned(format!("Always \"{}\"", t_card.name))
                                } else {
                                    Cow::Borrowed(compact_hover_badge_label(callout.badge_label()))
                                }
                            }
                            RulingCallout::ConditionalAlias { target_id } if target_id != 0 => {
                                if let Some(t_card) = index.get_card(target_id) {
                                    Cow::Owned(format!("Field/GY \"{}\"", t_card.name))
                                } else {
                                    Cow::Borrowed(compact_hover_badge_label(callout.badge_label()))
                                }
                            }
                            _ => Cow::Borrowed(compact_hover_badge_label(callout.badge_label())),
                        };
                        rsx! {
                            span {
                                key: "hcallout-{c_idx}-{slug}",
                                class: "hover-ruling-badge dossier-ruling-badge ruling-{slug}",
                                "data-ruling-callout": "{slug}",
                                "{badge_label}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_hover_dossier_subset(
    ctx: &HoverDossierContext<'_>,
    sections: &[HoverDossierSection],
    allow_dual_split_row: bool,
) -> Element {
    let mut has_telemetry = false;
    let mut has_ledger = false;
    let mut has_roles = false;
    let mut has_rulings = false;
    for &sec in sections {
        match sec {
            HoverDossierSection::Telemetry => has_telemetry = true,
            HoverDossierSection::Ledger => has_ledger = true,
            HoverDossierSection::Roles => has_roles = true,
            HoverDossierSection::Rulings => has_rulings = true,
        }
    }
    let has_always_alias = ctx.alias_target_name.is_some();
    let has_cond_alias = ctx.cond_alias_target_name.is_some();
    let has_visible_rulings = has_rulings
        && ctx.bundle.gist.callouts.iter().copied().any(|c| {
            crate::components::card_dossier::is_callout_visible_in_ui(
                c,
                has_always_alias,
                has_cond_alias,
            )
        });
    let split_row_cls = if allow_dual_split_row && has_roles && has_visible_rulings {
        "hover-dossier-split-row is-dual"
    } else {
        "hover-dossier-split-row"
    };

    rsx! {
        if has_telemetry {
            {render_hover_telemetry_section(ctx)}
        }
        if has_ledger {
            {render_hover_ledger_section(ctx)}
        }
        if has_roles || has_visible_rulings {
            div {
                class: "{split_row_cls}",
                if has_roles {
                    {render_hover_roles_section(&ctx.bundle.gist)}
                }
                if has_visible_rulings {
                    {render_hover_rulings_section(
                        &ctx.bundle.gist,
                        ctx.index,
                        has_always_alias,
                        has_cond_alias,
                    )}
                }
            }
        }
    }
}

fn render_hover_effect_recipes_section(gist: &CardGist) -> Element {
    if gist.recipes.is_empty() {
        return rsx! {};
    }
    let recipes_cls = if gist.recipes.len() >= 4 {
        "hover-section-body hover-effect-recipes hover-effect-recipes-multi hover-effect-recipes-compact-grid"
    } else if gist.recipes.len() >= 2 {
        "hover-section-body hover-effect-recipes hover-effect-recipes-multi"
    } else {
        "hover-section-body hover-effect-recipes"
    };
    rsx! {
        div {
            class: "hover-section-card hover-recipes-section",
            div {
                class: "hover-section-header",
                span {
                    class: "hover-section-title hover-title-recipes",
                    "Effect Recipes"
                }
            }
            div {
                class: "{recipes_cls}",
                for (r_idx, recipe) in gist.recipes.iter().enumerate() {
                    {
                        let win_slug = recipe.window.css_slug();
                        let loc_slug = recipe.location.css_slug();
                        let primary_win = recipe
                            .primary_window_badge()
                            .map(|(w_lbl, w_slug)| (compact_hover_badge_label(w_lbl), w_slug));
                        let loc_badge = recipe.location_badge();
                        let num_badge: Option<Cow<'static, str>> =
                            match (recipe.is_pendulum, recipe.effect_index) {
                                (true, Some(n)) => {
                                    Some(Cow::Owned(format!("P{}", ocg_circled_number(n))))
                                }
                                (false, Some(n)) => Some(Cow::Borrowed(ocg_circled_number(n))),
                                (true, None) => Some(Cow::Borrowed("P")),
                                (false, None) => None,
                            };
                        let summary_text = recipe.summary.as_str();
                        let split_formula = summary_text.split_once(" -> ");
                        rsx! {
                            div {
                                key: "hrecipe-{r_idx}-{recipe.block_span.start}",
                                class: "hover-recipe-row",
                                "data-recipe-index": "{r_idx}",
                                "data-recipe-window": "{win_slug}",
                                "data-recipe-location": "{loc_slug}",
                                if let Some(badge) = num_badge {
                                    span { class: "hover-recipe-num", "{badge}" }
                                }
                                if let Some((w_lbl, w_slug)) = primary_win {
                                    span {
                                        class: "hover-recipe-badge hover-recipe-window window-{w_slug}",
                                        "{w_lbl}"
                                    }
                                }
                                if let Some((l_lbl, l_slug)) = loc_badge {
                                    span {
                                        class: "hover-recipe-badge hover-recipe-loc loc-{l_slug}",
                                        "{l_lbl}"
                                    }
                                }
                                span {
                                    class: "hover-recipe-formula",
                                    if let Some((cost_part, outcome_part)) = split_formula {
                                        span { class: "hover-recipe-cost", "{cost_part}" }
                                        span { class: "hover-recipe-arrow", " → " }
                                        span { class: "hover-recipe-outcome", "{outcome_part}" }
                                    } else {
                                        span { class: "hover-recipe-outcome", "{summary_text}" }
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
pub fn CardHoverPreviewView(
    card_index: Signal<Rc<CardIndex>>,
    hovered_card: Signal<Option<HoveredCardState>>,
) -> Element {
    let hover_step_idx = use_signal(|| None::<usize>);
    let hover_step_range = use_signal(|| (0usize, 0usize));
    let hover_conjunction = use_signal(|| None::<ConjunctionKind>);
    let hover_query = use_signal(|| None::<ActiveRequirementQuery>);
    let hover_playing = use_signal(|| false);
    let empty_visual_steps = use_hook(|| Rc::<[VisualStep]>::from([]));

    let active_hover = hovered_card();
    let idx_rc = card_index();
    HOVER_ACTIVE_INDEX.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(&idx_rc));
    });

    if let Some(state) = active_hover {
        if let Some(card) = idx_rc.get_card(state.card_id) {
            let bundle = resolve_cached_hover_bundle(card, &idx_rc);
            let hover_art_url = resolve_card_art_url_from_ptr(card.id, card.art);
            let (_frame_tag, frame_slug) = describe_frame_tag_and_slug(card.card_type.bits());
            let is_dense = bundle.metrics.is_dense;
            let dense_flag = if is_dense { "true" } else { "false" };
            let compact_w_flag = if state.width < HOVER_COMPACT_LAYOUT_WIDTH_PX {
                "true"
            } else {
                "false"
            };
            let narrow_recipes_flag = if state.width < HOVER_NARROW_RECIPES_WIDTH_PX {
                "true"
            } else {
                "false"
            };
            let split_plan =
                compute_hover_dossier_split(card, &bundle, state.width, state.viewport_height);
            let left_sections = split_plan.left();
            let right_sections = split_plan.right();
            let has_right_dossier = !right_sections.is_empty() || !bundle.gist.recipes.is_empty();
            let left_dossier_count = left_sections.len();
            let solved_width_attr = format!("{:.1}", state.width);
            let dossier_ctx = HoverDossierContext::new(card, &bundle, &idx_rc);
            let meta_flags = idx_rc.card_meta_flags(card.id);

            let mut pos_style = String::with_capacity(56);
            let _ = write!(
                pos_style,
                "left: {:.1}px; top: {:.1}px; width: {:.1}px;",
                state.left, state.top, state.width
            );

            let active_key = "hover-active";
            return rsx! {
                div {
                    key: "{active_key}",
                    id: "card-hover-preview",
                    class: "card-hover-preview visible",
                    role: "tooltip",
                    "aria-hidden": "false",
                    "data-hover-visible": "true",
                    "data-hover-card-id": "{card.id}",
                    "data-solved-width": "{solved_width_attr}",
                    "data-frame-theme": "{frame_slug}",
                    "data-placement": "{state.placement}",
                    "data-vertical-align": "{state.vertical_align}",
                    "data-hover-dense": "{dense_flag}",
                    "data-compact-width": "{compact_w_flag}",
                    "data-narrow-recipes": "{narrow_recipes_flag}",
                    "data-left-dossier-count": "{left_dossier_count}",
                    style: "{pos_style}",
                    div {
                        class: "card-hover-preview-stage",
                        "data-frame-theme": "{frame_slug}",
                        {render_hover_card_header(card, &bundle, meta_flags)}
                        div {
                            class: "hover-preview-card-col",
                            div {
                                class: "card-hover-svg-container",
                                CardSvgView {
                                    card: card.clone(),
                                    document: Rc::clone(&bundle.doc),
                                    visual_steps: Rc::clone(&empty_visual_steps),
                                    art_url: hover_art_url,
                                    active_step_idx: hover_step_idx,
                                    active_step_range: hover_step_range,
                                    active_conjunction: hover_conjunction,
                                    active_query: hover_query,
                                    is_playing: hover_playing,
                                    on_toggle_link_marker: move |_| {},
                                    svg_id_prefix: "hover-",
                                    is_hover_preview: true,
                                }
                            }
                            if !left_sections.is_empty() {
                                div {
                                    class: "hover-card-col-dossier",
                                    {render_hover_dossier_subset(&dossier_ctx, left_sections, false)}
                                }
                            }
                        }
                        div {
                            class: "hover-preview-info-col",
                            {render_hover_effect_breakdown(card, &bundle.doc)}
                            if has_right_dossier {
                                div {
                                    class: "hover-card-dossier",
                                    {render_hover_dossier_subset(&dossier_ctx, right_sections, true)}
                                    {render_hover_effect_recipes_section(&bundle.gist)}
                                }
                            }
                        }
                    }
                }
            };
        }
    }

    let idle_key = "hover-idle";
    rsx! {
        div {
            key: "{idle_key}",
            id: "card-hover-preview",
            class: "card-hover-preview",
            role: "tooltip",
            "aria-hidden": "true",
            "data-hover-visible": "false",
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dioxus::dioxus_core::{
        AttributeValue, ElementId, Template, TemplateAttribute, TemplateNode, VirtualDom,
        WriteMutations,
    };
    use ygo_psct_core::types::{Attribute, PsctCohort, Race};

    #[derive(Clone, Debug)]
    enum TestNode {
        Element {
            tag: String,
            attrs: Vec<(String, String)>,
            listeners: Vec<&'static str>,
            children: Vec<usize>,
        },
        Text(String),
        Placeholder,
    }

    pub(crate) struct TestDom {
        nodes: Vec<TestNode>,
        stack: Vec<usize>,
        id_map: HashMap<ElementId, usize>,
    }

    impl TestDom {
        pub(crate) fn new() -> Self {
            Self {
                nodes: vec![TestNode::Element {
                    tag: "root".to_string(),
                    attrs: Vec::new(),
                    listeners: Vec::new(),
                    children: Vec::new(),
                }],
                stack: Vec::new(),
                id_map: HashMap::from([(ElementId(0), 0)]),
            }
        }

        fn instantiate_template_node(&mut self, tnode: &TemplateNode) -> usize {
            match tnode {
                TemplateNode::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => {
                    let mut out_attrs = Vec::new();
                    for attr in *attrs {
                        if let TemplateAttribute::Static { name, value, .. } = attr {
                            out_attrs.push(((*name).to_string(), (*value).to_string()));
                        }
                    }
                    let mut child_ids = Vec::with_capacity(children.len());
                    for ch in *children {
                        child_ids.push(self.instantiate_template_node(ch));
                    }
                    let idx = self.nodes.len();
                    self.nodes.push(TestNode::Element {
                        tag: (*tag).to_string(),
                        attrs: out_attrs,
                        listeners: Vec::new(),
                        children: child_ids,
                    });
                    idx
                }
                TemplateNode::Text { text } => {
                    let idx = self.nodes.len();
                    self.nodes.push(TestNode::Text((*text).to_string()));
                    idx
                }
                TemplateNode::Dynamic { .. } => {
                    let idx = self.nodes.len();
                    self.nodes.push(TestNode::Placeholder);
                    idx
                }
            }
        }

        fn resolve_path(&self, mut cur: usize, path: &[u8]) -> usize {
            for &step in path {
                if let TestNode::Element { children, .. } = &self.nodes[cur] {
                    cur = children[step as usize];
                }
            }
            cur
        }

        fn replace_child_in_tree(&mut self, target: usize, replacement: &[usize]) {
            for node in &mut self.nodes {
                if let TestNode::Element { children, .. } = node {
                    if let Some(pos) = children.iter().position(|&c| c == target) {
                        children.splice(pos..=pos, replacement.iter().copied());
                        return;
                    }
                }
            }
        }

        fn has_class(attrs: &[(String, String)], target_cls: &str) -> bool {
            attrs
                .iter()
                .find(|(k, _)| k == "class")
                .is_some_and(|(_, v)| v.split_whitespace().any(|tok| tok == target_cls))
        }

        fn attr_value<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
            attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        }

        fn collect_subtree_ids(&self, root: usize, out: &mut Vec<usize>) {
            out.push(root);
            if let TestNode::Element { children, .. } = &self.nodes[root] {
                for &ch in children {
                    self.collect_subtree_ids(ch, out);
                }
            }
        }

        pub(crate) fn all_element_ids(&self, root: usize) -> Vec<usize> {
            let mut all = Vec::new();
            self.collect_subtree_ids(root, &mut all);
            all.into_iter()
                .filter(|&id| matches!(&self.nodes[id], TestNode::Element { .. }))
                .collect()
        }

        pub(crate) fn find_by_class(&self, root: usize, cls: &str) -> Vec<usize> {
            let mut all = Vec::new();
            self.collect_subtree_ids(root, &mut all);
            all.into_iter()
                .filter(|&id| {
                    matches!(
                        &self.nodes[id],
                        TestNode::Element { attrs, .. } if Self::has_class(attrs, cls)
                    )
                })
                .collect()
        }

        pub(crate) fn find_by_tag(&self, root: usize, target_tag: &str) -> Vec<usize> {
            let mut all = Vec::new();
            self.collect_subtree_ids(root, &mut all);
            all.into_iter()
                .filter(|&id| {
                    matches!(
                        &self.nodes[id],
                        TestNode::Element { tag, .. } if tag.eq_ignore_ascii_case(target_tag)
                    )
                })
                .collect()
        }

        pub(crate) fn find_by_attr(&self, root: usize, key: &str, val: Option<&str>) -> Vec<usize> {
            let mut all = Vec::new();
            self.collect_subtree_ids(root, &mut all);
            all.into_iter()
                .filter(|&id| {
                    if let TestNode::Element { attrs, .. } = &self.nodes[id] {
                        match (Self::attr_value(attrs, key), val) {
                            (Some(_), None) => true,
                            (Some(actual), Some(expected)) => actual == expected,
                            _ => false,
                        }
                    } else {
                        false
                    }
                })
                .collect()
        }

        pub(crate) fn tag(&self, id: usize) -> Option<&str> {
            if let TestNode::Element { tag, .. } = &self.nodes[id] {
                Some(tag.as_str())
            } else {
                None
            }
        }

        pub(crate) fn children(&self, id: usize) -> &[usize] {
            if let TestNode::Element { children, .. } = &self.nodes[id] {
                children.as_slice()
            } else {
                &[]
            }
        }

        pub(crate) fn attr(&self, id: usize, key: &str) -> Option<&str> {
            if let TestNode::Element { attrs, .. } = &self.nodes[id] {
                Self::attr_value(attrs, key)
            } else {
                None
            }
        }

        pub(crate) fn listeners(&self, id: usize) -> &[&'static str] {
            if let TestNode::Element { listeners, .. } = &self.nodes[id] {
                listeners.as_slice()
            } else {
                &[]
            }
        }

        pub(crate) fn node_text(&self, id: usize) -> String {
            let mut out = String::new();
            self.write_node_text(id, &mut out);
            out
        }

        fn write_node_text(&self, id: usize, out: &mut String) {
            match &self.nodes[id] {
                TestNode::Text(t) => out.push_str(t),
                TestNode::Element { children, .. } => {
                    for &ch in children {
                        self.write_node_text(ch, out);
                    }
                }
                TestNode::Placeholder => {}
            }
        }
    }

    impl WriteMutations for TestDom {
        fn append_children(&mut self, id: ElementId, m: usize) {
            let parent = self.id_map[&id];
            let start = self.stack.len() - m;
            let added: Vec<usize> = self.stack.drain(start..).collect();
            if let TestNode::Element { children, .. } = &mut self.nodes[parent] {
                children.extend(added);
            }
        }

        fn assign_node_id(&mut self, path: &'static [u8], id: ElementId) {
            let top = *self.stack.last().expect("stack non-empty");
            let target = self.resolve_path(top, path);
            self.id_map.insert(id, target);
        }

        fn create_placeholder(&mut self, id: ElementId) {
            let idx = self.nodes.len();
            self.nodes.push(TestNode::Placeholder);
            self.id_map.insert(id, idx);
            self.stack.push(idx);
        }

        fn create_text_node(&mut self, value: &str, id: ElementId) {
            let idx = self.nodes.len();
            self.nodes.push(TestNode::Text(value.to_string()));
            self.id_map.insert(id, idx);
            self.stack.push(idx);
        }

        fn load_template(&mut self, template: Template, index: usize, id: ElementId) {
            let root_t = &template.roots[index];
            let node_idx = self.instantiate_template_node(root_t);
            self.id_map.insert(id, node_idx);
            self.stack.push(node_idx);
        }

        fn replace_node_with(&mut self, id: ElementId, m: usize) {
            let target = self.id_map[&id];
            let start = self.stack.len() - m;
            let rep: Vec<usize> = self.stack.drain(start..).collect();
            self.replace_child_in_tree(target, &rep);
        }

        fn replace_placeholder_with_nodes(&mut self, path: &'static [u8], m: usize) {
            let start = self.stack.len() - m;
            let rep: Vec<usize> = self.stack.drain(start..).collect();
            let top = *self.stack.last().expect("template root on stack");
            let target = self.resolve_path(top, path);
            self.replace_child_in_tree(target, &rep);
        }

        fn insert_nodes_after(&mut self, id: ElementId, m: usize) {
            let target = self.id_map[&id];
            let start = self.stack.len() - m;
            let added: Vec<usize> = self.stack.drain(start..).collect();
            for node in &mut self.nodes {
                if let TestNode::Element { children, .. } = node {
                    if let Some(pos) = children.iter().position(|&c| c == target) {
                        children.splice(pos + 1..pos + 1, added);
                        return;
                    }
                }
            }
        }

        fn insert_nodes_before(&mut self, id: ElementId, m: usize) {
            let target = self.id_map[&id];
            let start = self.stack.len() - m;
            let added: Vec<usize> = self.stack.drain(start..).collect();
            for node in &mut self.nodes {
                if let TestNode::Element { children, .. } = node {
                    if let Some(pos) = children.iter().position(|&c| c == target) {
                        children.splice(pos..pos, added);
                        return;
                    }
                }
            }
        }

        fn set_attribute(
            &mut self,
            name: &'static str,
            _ns: Option<&'static str>,
            value: &AttributeValue,
            id: ElementId,
        ) {
            let target = self.id_map[&id];
            let rendered = match value {
                AttributeValue::Text(s) => Some(s.clone()),
                AttributeValue::Float(f) => Some(f.to_string()),
                AttributeValue::Int(i) => Some(i.to_string()),
                AttributeValue::Bool(b) => b.then(|| "true".to_string()),
                AttributeValue::None => None,
                _ => None,
            };
            if let TestNode::Element { attrs, .. } = &mut self.nodes[target] {
                attrs.retain(|(k, _)| k != name);
                if let Some(val) = rendered {
                    attrs.push((name.to_string(), val));
                }
            }
        }

        fn set_node_text(&mut self, value: &str, id: ElementId) {
            let target = self.id_map[&id];
            self.nodes[target] = TestNode::Text(value.to_string());
        }

        fn create_event_listener(&mut self, name: &'static str, id: ElementId) {
            if let Some(&target) = self.id_map.get(&id) {
                if let TestNode::Element { listeners, .. } = &mut self.nodes[target] {
                    if !listeners.contains(&name) {
                        listeners.push(name);
                    }
                }
            }
        }
        fn remove_event_listener(&mut self, name: &'static str, id: ElementId) {
            if let Some(&target) = self.id_map.get(&id) {
                if let TestNode::Element { listeners, .. } = &mut self.nodes[target] {
                    listeners.retain(|&l| l != name);
                }
            }
        }
        fn remove_node(&mut self, id: ElementId) {
            let target = self.id_map[&id];
            self.replace_child_in_tree(target, &[]);
        }
        fn push_root(&mut self, id: ElementId) {
            let idx = self.id_map[&id];
            self.stack.push(idx);
        }
    }

    #[derive(Props, Clone)]
    struct HoverTestHarnessProps {
        index: Rc<CardIndex>,
        state: Option<HoveredCardState>,
    }

    impl PartialEq for HoverTestHarnessProps {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.index, &other.index) && self.state == other.state
        }
    }

    #[component]
    fn HoverTestHarness(props: HoverTestHarnessProps) -> Element {
        let idx_sig = use_signal(|| Rc::clone(&props.index));
        let hover_sig = use_signal(|| props.state);
        rsx! {
            CardHoverPreviewView {
                card_index: idx_sig,
                hovered_card: hover_sig,
            }
        }
    }

    fn render_hover_dom_with_viewport(
        index: Rc<CardIndex>,
        card_id: Option<u32>,
        width: f64,
        viewport_height: f64,
    ) -> TestDom {
        let state = card_id.map(|cid| HoveredCardState {
            card_id: cid,
            left: 440.0,
            top: 120.0,
            width,
            height: 380.0,
            viewport_height,
            placement: "right",
            vertical_align: "center",
        });
        let mut vdom =
            VirtualDom::new_with_props(HoverTestHarness, HoverTestHarnessProps { index, state });
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        dom
    }

    fn render_hover_dom_with_width(
        index: Rc<CardIndex>,
        card_id: Option<u32>,
        width: f64,
    ) -> TestDom {
        render_hover_dom_with_viewport(index, card_id, width, 1080.0)
    }

    pub(crate) fn render_hover_dom(index: Rc<CardIndex>, card_id: Option<u32>) -> TestDom {
        render_hover_dom_with_width(index, card_id, 920.0)
    }

    #[test]
    fn compute_viewport_hover_box_flips_and_clamps_across_desktop_viewports_and_adaptive_heights() {
        for &(vw, vh, expected_target_w) in &[
            (1280.0, 720.0, 762.0),
            (1440.0, 900.0, 857.0),
            (1920.0, 1080.0, 920.0),
            (2560.0, 1440.0, 920.0),
        ] {
            // 1. Left-side tile -> places spacious split preview on the right
            let left_tile = compute_viewport_hover_box(40.0, 220.0, 220.0, 420.0, vw, vh, 120.0)
                .expect("valid placement");
            assert_eq!(left_tile.width, expected_target_w);
            assert_eq!(left_tile.placement, "right");
            assert!(left_tile.left >= 220.0 + HOVER_GAP_PX);
            assert!(left_tile.left + left_tile.width <= vw - HOVER_MARGIN_PX);
            assert!(left_tile.top >= HOVER_MARGIN_PX);
            assert!(left_tile.top + left_tile.height <= vh - HOVER_MARGIN_PX);

            // 2. Right-edge tile -> flips preview to the left so it never clips off-screen
            let right_tile =
                compute_viewport_hover_box(vw - 240.0, 220.0, vw - 50.0, 420.0, vw, vh, vw - 120.0)
                    .expect("valid placement");
            assert_eq!(right_tile.width, expected_target_w);
            assert_eq!(right_tile.placement, "left");
            assert!(right_tile.left >= HOVER_MARGIN_PX);
            assert!(right_tile.left + right_tile.width <= vw - 240.0 - HOVER_GAP_PX);

            // 3. Short card (content_height = 210px) -> preserves compact height without forcing tall box
            let short_card = compute_viewport_hover_box_with_height(
                280.0,
                vh - 140.0,
                440.0,
                vh - 20.0,
                vw,
                vh,
                340.0,
                Some(210.0),
            )
            .expect("short card placement");
            assert_eq!(short_card.height, 210.0);
            assert_eq!(short_card.vertical_align, "bottom");
            assert_eq!(short_card.top + short_card.height, vh - HOVER_MARGIN_PX);

            // 4. Dense Pendulum boss exceeding viewport -> clamps height to vh - 24 and top to 12
            let tall_card = compute_viewport_hover_box_with_height(
                280.0,
                vh - 180.0,
                440.0,
                vh - 30.0,
                vw,
                vh,
                340.0,
                Some(vh + 160.0),
            )
            .expect("tall card placement");
            assert_eq!(tall_card.height, vh - HOVER_MARGIN_PX * 2.0);
            assert_eq!(tall_card.top, HOVER_MARGIN_PX);
            assert_eq!(tall_card.top + tall_card.height, vh - HOVER_MARGIN_PX);
        }

        // 5. Top-edge tile -> clamps to top margin (12px)
        let top_tile = compute_viewport_hover_box(300.0, 8.0, 480.0, 140.0, 1280.0, 800.0, 390.0)
            .expect("top placement");
        assert_eq!(top_tile.vertical_align, "top");
        assert_eq!(top_tile.top, HOVER_MARGIN_PX);

        // 6a. Center-column card tile at 1280x720 (Column 4: [561, 719], cursor at [640, 200]):
        // For normal-height cards (ph = 380 <= space_below 404), prefers placing the full 762px
        // popover cleanly below the tile rather than squeezing width!
        let center_col_normal = compute_viewport_hover_box_at_point(
            561.0, 120.0, 719.0, 290.0, 1280.0, 720.0, 640.0, 200.0, None,
        )
        .expect("center column normal placement");
        assert_eq!(center_col_normal.width, 762.0);
        assert_eq!(center_col_normal.placement, "below");
        assert!(center_col_normal.top >= 290.0 + HOVER_GAP_PX);
        assert!(center_col_normal.top + center_col_normal.height <= 720.0 - HOVER_MARGIN_PX);

        // 6b. Tall multi-effect card (ph = 520 > space_below 404) on Column 4 at 1280x720 ->
        // shrinks pw adaptively to floor(535) = 535px (>= 480px) beside the tile with 0% overlap
        let center_col_tall = compute_viewport_hover_box_at_point(
            561.0,
            120.0,
            719.0,
            290.0,
            1280.0,
            720.0,
            640.0,
            200.0,
            Some(520.0),
        )
        .expect("center column tall placement");
        assert_eq!(center_col_tall.width, 535.0);
        assert_eq!(center_col_tall.placement, "right");
        assert_eq!(center_col_tall.left, 733.0);
        assert_eq!(
            center_col_tall.left + center_col_tall.width,
            1280.0 - HOVER_MARGIN_PX
        );
        assert!(
            center_col_tall.left >= 719.0 + HOVER_GAP_PX,
            "popover must not overlap hovered tile or cursor"
        );

        // Center-right tile where space_left (542.6) > space_right (527.4) for tall card -> shrinks to 542px on left
        let center_left_flip = compute_viewport_hover_box_at_point(
            568.6,
            120.0,
            726.6,
            290.0,
            1280.0,
            720.0,
            648.0,
            200.0,
            Some(520.0),
        )
        .expect("center left flip placement");
        assert_eq!(center_left_flip.width, 542.0);
        assert_eq!(center_left_flip.placement, "left");
        assert!(center_left_flip.left >= HOVER_MARGIN_PX);
        assert!(center_left_flip.left + center_left_flip.width <= 568.6 - HOVER_GAP_PX + 0.5);

        // 7. Narrower desktop/tablet widths (861px..1080px) where max(space_right, space_left) < 560px ->
        // places 700px popover above or below rect when vertical space allows with 0% overlap
        let tablet_below = compute_viewport_hover_box_at_point(
            410.0,
            130.0,
            550.0,
            290.0,
            960.0,
            900.0,
            480.0,
            210.0,
            Some(360.0),
        )
        .expect("tablet below placement");
        assert_eq!(tablet_below.placement, "below");
        assert_eq!(tablet_below.width, 700.0);
        assert!(tablet_below.top >= 290.0 + HOVER_GAP_PX);
        assert!(tablet_below.top + tablet_below.height <= 900.0 - HOVER_MARGIN_PX);

        let tablet_above = compute_viewport_hover_box_at_point(
            420.0,
            490.0,
            560.0,
            650.0,
            1024.0,
            768.0,
            490.0,
            570.0,
            Some(320.0),
        )
        .expect("tablet above placement");
        assert_eq!(tablet_above.placement, "above");
        assert_eq!(tablet_above.width, 700.0);
        assert!(tablet_above.top >= HOVER_MARGIN_PX);
        assert!(tablet_above.top + tablet_above.height <= 490.0 - HOVER_GAP_PX);

        let tablet_mid_cursor_clear = compute_viewport_hover_box_at_point(
            424.0,
            305.0,
            600.0,
            465.0,
            1024.0,
            768.0,
            512.0,
            350.0,
            Some(340.0),
        )
        .expect("tablet mid-row cursor-clear placement");
        assert_eq!(tablet_mid_cursor_clear.placement, "below");
        assert!(
            tablet_mid_cursor_clear.top > 350.0,
            "mid-row fallback must not cover pointer y=350"
        );

        // Tall multi-effect / Pendulum cards (content_height = 504px) on 960x900 and 1024x768
        // center-column Row 1 and Row 2 tiles: shrinks pw to fit max(cursor_right, cursor_left)
        // when neither space_below/space_above nor cursor_below/cursor_above fits ph, guaranteeing
        // zero cursor overlap.
        let center_row_cases = [
            // (vw, vh, left, top, right, bottom, cx, cy, expected_max_pw)
            (
                1024.0, 768.0, 424.0, 186.0, 600.0, 371.0, 512.0, 279.0, 482.0,
            ),
            (
                1024.0, 768.0, 424.0, 385.0, 600.0, 569.0, 512.0, 477.0, 482.0,
            ),
            (
                1024.0, 768.0, 424.0, 385.0, 600.0, 569.0, 516.0, 477.0, 486.0,
            ),
            (
                960.0, 900.0, 398.0, 186.0, 562.0, 371.0, 480.0, 279.0, 700.0,
            ),
            (
                960.0, 900.0, 398.0, 385.0, 562.0, 569.0, 480.0, 477.0, 450.0,
            ),
            (
                960.0, 900.0, 398.0, 385.0, 562.0, 569.0, 485.0, 477.0, 455.0,
            ),
        ];
        for (vw, vh, l, t, r, b, cx, cy, expected_pw) in center_row_cases {
            let solved =
                compute_viewport_hover_box_at_point(l, t, r, b, vw, vh, cx, cy, Some(504.0))
                    .expect("valid center-row placement");
            assert_eq!(
                solved.width, expected_pw,
                "unexpected width on {vw}x{vh} at cursor ({cx}, {cy})"
            );
            assert!(solved.left >= HOVER_MARGIN_PX);
            assert!(solved.left + solved.width <= vw - HOVER_MARGIN_PX);
            assert!(solved.top >= HOVER_MARGIN_PX);
            assert!(solved.top + solved.height <= vh - HOVER_MARGIN_PX);
            let covers_cursor = cx >= solved.left
                && cx <= solved.left + solved.width
                && cy >= solved.top
                && cy <= solved.top + solved.height;
            assert!(
                !covers_cursor,
                "hover popover {:?} covered cursor ({cx}, {cy}) on {vw}x{vh}",
                solved
            );
        }

        // 8. Narrow viewport (< 664px) -> clamps width to vw - 24 and stays strictly within [12, vw - 12]
        let narrow = compute_viewport_hover_box(60.0, 80.0, 200.0, 220.0, 560.0, 440.0, 130.0)
            .expect("narrow placement");
        assert_eq!(narrow.width, 560.0 - 24.0);
        assert!(narrow.left >= HOVER_MARGIN_PX);
        assert!(narrow.left + narrow.width <= 560.0 - HOVER_MARGIN_PX);
        assert!(narrow.top >= HOVER_MARGIN_PX);
        assert!(narrow.top + narrow.height <= 440.0 - HOVER_MARGIN_PX);

        // 9. Dense multi-effect/Pendulum expansion (`allow_dense_expand = true`) uses unobstructed
        // horizontal side space up to 980px so dense cards wrap onto fewer lines on 1280x720 / 1920x1080
        let dense_1280 = compute_viewport_hover_box_at_point_ext(
            43.0,
            108.0,
            201.0,
            293.0,
            1280.0,
            720.0,
            122.0,
            200.0,
            Some(640.0),
            true,
        )
        .expect("dense 1280 placement");
        assert_eq!(dense_1280.width, 980.0);
        assert_eq!(dense_1280.placement, "right");
        assert!(dense_1280.left + dense_1280.width <= 1280.0 - HOVER_MARGIN_PX);

        // 10. Dense/overflowing center-column placement avoids narrow 534px-611px side crushing:
        // (a) When vertical space below/above clears the tile/cursor (e.g. 1440x900 col 3 top row, ph = 540),
        // places full 980px popover cleanly below instead of squeezing to 611px.
        let dense_col3_below = compute_viewport_hover_box_at_point_ext(
            631.0,
            120.0,
            803.0,
            305.0,
            1440.0,
            900.0,
            717.0,
            212.0,
            Some(540.0),
            true,
        )
        .expect("dense 1440 col 3 below placement");
        assert_eq!(dense_col3_below.width, 980.0);
        assert_eq!(dense_col3_below.placement, "below");
        assert!(dense_col3_below.top > 212.0);

        // (b) When content_height exceeds vertical space on interior columns with unobstructed
        // side space >= 480px (e.g. 1440x900 col 3 [631, 803], 1280x720 col 3 [528, 722],
        // 1024x768 4-col col 2 [280, 480]), places cleanly beside the anchor with ZERO tile or cursor overlap.
        for (vw, vh, l, t, r, b, expected_w) in [
            (1440.0, 900.0, 631.0, 280.0, 803.0, 465.0, 611.0),
            (1280.0, 720.0, 528.0, 220.0, 722.0, 404.0, 532.0),
            (1024.0, 768.0, 280.0, 220.0, 480.0, 404.0, 518.0),
        ] {
            for frac in [0.15, 0.5, 0.9] {
                let cx = l + (r - l) * frac;
                let cy = (t + b) * 0.5;
                let side = compute_viewport_hover_box_at_point_ext(
                    l,
                    t,
                    r,
                    b,
                    vw,
                    vh,
                    cx,
                    cy,
                    Some(960.0),
                    true,
                )
                .expect("interior-column dense side placement");
                assert_eq!(side.width, expected_w);
                assert_eq!(side.placement, "right");
                assert!(
                    side.left >= r + HOVER_GAP_PX - 0.5,
                    "popover {:?} overlapped hovered tile [{l}, {r}] on {vw}x{vh}",
                    side
                );
                assert!(
                    !(cx >= side.left && cx <= side.left + side.width),
                    "popover {:?} covered cursor x={cx} inside tile [{l}, {r}] on {vw}x{vh}",
                    side
                );
            }
        }
    }

    #[test]
    fn hover_card_bundle_cache_reuses_compiled_rc_handles_and_archetype_counts() {
        let index = CardIndex::cached_corpus_index();
        let card = index.get_card(46986414).expect("Dark Magician");
        let b1 = resolve_cached_hover_bundle(card, index);
        let b2 = resolve_cached_hover_bundle(card, index);
        assert!(Rc::ptr_eq(&b1.doc, &b2.doc));
        assert!(Rc::ptr_eq(&b1.visual_steps, &b2.visual_steps));
        assert!(Rc::ptr_eq(&b1.gist, &b2.gist));
        assert!(Rc::ptr_eq(&b1.archetypes, &b2.archetypes));
        assert!(Rc::ptr_eq(&b1.type_line, &b2.type_line));
    }

    #[test]
    fn hover_preview_ssr_renders_two_column_headers_blocks_all_dossier_pillars_and_zero_interactive_or_timing_bloat(
    ) {
        let mut cards: Vec<CardData> = CardIndex::cached_corpus_index()
            .cards()
            .iter()
            .take(16)
            .cloned()
            .collect();

        // Rich test corpus covering Effect Monster, Xyz, Link, Pendulum, Normal Monster, Spell, Trap, and LegacyPrePsct
        let base_dark_magician = CardData {
            id: 46986414,
            name: "Dark Magician".to_string(),
            desc: "The ultimate wizard in terms of attack and defense.".to_string(),
            card_type: CardType::MONSTER | CardType::NORMAL,
            atk: 2500,
            def: 2100,
            level: 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x10a2,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 11800,
        };
        let xyz_card = CardData {
            id: 90000101,
            name: "Arcane Magician Xyz".to_string(),
            desc: "2 Level 7 Spellcaster monsters\nMust first be Xyz Summoned. Once per turn (Quick Effect): You can detach 1 material from this card, then target 1 card your opponent controls; banish it, and if you do, place 1 Spell Counter on this card.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
            atk: 2800,
            def: 2400,
            level: 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x10a2,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 18500,
        };
        let link_card = CardData {
            id: 90000102,
            name: "Arcane Conduit Link".to_string(),
            desc: "2+ Effect Monsters, including a \"Dark Magician\" monster\nIf this card is Link Summoned: You can activate 1 of these effects;\n● Special Summon 1 \"Dark Magician Token\" (Spellcaster/DARK/Level 7/ATK 2500/DEF 2100).\n● Add 1 \"Dark Magician\" from your Deck to your hand.\nYou can only use this effect of \"Arcane Conduit Link\" once per turn.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::LINK,
            atk: 2300,
            def: 0b0000_0101,
            level: 2,
            race: Race::SPELLCASTER,
            attribute: Attribute::LIGHT,
            setcode: 0x10a2,
            alias: 0,
            conditional_alias: Some(46986414),
            art: None,
            release_date: 19200,
        };
        let pendulum_card = CardData {
            id: 90000103,
            name: "Sovereign Magister of Endymion".to_string(),
            desc: "[ Pendulum Effect ]\nYou can remove 6 Spell Counters from your field; Special Summon this card from your Pendulum Zone, then destroy cards on the field up to the number of cards you control that you can place a Spell Counter on.\n[ Monster Effect ]\nOnce per turn, when a Spell/Trap Card or effect is activated (Quick Effect): You can return 1 card you control with a Spell Counter to the hand; negate the activation, and if you do, destroy that card. You can only Special Summon \"Sovereign Magister of Endymion(s)\" once per turn.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            atk: 2800,
            def: 1700,
            level: (8 << 24) | (8 << 16) | 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x12a,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 18000,
        };
        let spell_card = CardData {
            id: 90000104,
            name: "Arcane Circle Renewal".to_string(),
            desc: "Discard 1 card; draw 2 cards. You can only activate 1 \"Arcane Circle Renewal\" per turn.".to_string(),
            card_type: CardType::SPELL | CardType::QUICKPLAY,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 19000,
        };
        let trap_card = CardData {
            id: 90000105,
            name: "Arcane Barrier Counter".to_string(),
            desc: "When a Spell/Trap Card, or monster effect, is activated: Pay 1500 LP; negate the activation, and if you do, destroy that card.".to_string(),
            card_type: CardType::TRAP | CardType::COUNTER,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            alias: 46986414,
            conditional_alias: None,
            art: None,
            release_date: 17500,
        };
        let mut legacy_card = CardData {
            id: 90000106,
            name: "Ancient Spirit Bird".to_string(),
            desc: "This card cannot be Special Summoned. When this card inflicts Battle Damage to your opponent's Life Points, your opponent skips their next Draw Phase.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::SPIRIT,
            atk: 200,
            def: 100,
            level: 4,
            race: Race::WINGEDBEAST,
            attribute: Attribute::WIND,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 12200,
        };
        legacy_card.set_psct_cohort(PsctCohort::LegacyPrePsct);

        let dense_boss_pendulum = CardData {
            id: 90000107,
            name: "Supreme Overlord of Convergence".to_string(),
            desc: "[ Pendulum Effect ]\nOnce per turn: You can pay 1000 LP; add 1 Spellcaster monster from your Deck to your hand. If a Pendulum Monster you control is destroyed: You can Special Summon this card from your Pendulum Zone.\n[ Monster Effect ]\n● While in Attack Position: Once per turn: You can target 1 card your opponent controls; destroy it.\n● While in Defense Position: Once per turn (Quick Effect): You can target 1 monster in your GY; Special Summon it.\nIf this card is destroyed by battle or card effect: You can place this card in your Pendulum Zone.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::FUSION | CardType::PENDULUM,
            atk: 4000,
            def: 4000,
            level: (1 << 24) | (1 << 16) | 12,
            race: Race::DRAGON,
            attribute: Attribute::DARK,
            setcode: 0x12a,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 19400,
        };

        let normal_pendulum = CardData {
            id: 90000108,
            name: "Odd-Eyes Arc Pendulum Dragon".to_string(),
            desc: "[ Pendulum Effect ]\nIf an \"Odd-Eyes\" card(s) you control is destroyed by battle or card effect: You can Special Summon 1 \"Odd-Eyes\" monster from your hand, Deck, or GY. You can only use this effect of \"Odd-Eyes Arc Pendulum Dragon\" once per turn.\n[ Flavor Text ]\nMade from miracles, this valiant and beautiful dragon has gleaming eyes that reflect an arc drawn in the sky.".to_string(),
            card_type: CardType::MONSTER | CardType::NORMAL | CardType::PENDULUM,
            atk: 2700,
            def: 2000,
            level: (8 << 24) | (8 << 16) | 7,
            race: Race::DRAGON,
            attribute: Attribute::DARK,
            setcode: 0x99,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 17520,
        };
        let empty_lore_card = CardData {
            id: 90000109,
            name: "Blank Relic Monster".to_string(),
            desc: String::new(),
            card_type: CardType::MONSTER,
            atk: 1800,
            def: 1500,
            level: 4,
            race: Race::WARRIOR,
            attribute: Attribute::EARTH,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 14000,
        };
        let hand_quick_gy_monster = CardData {
            id: 90000110,
            name: "Blossom Phoenix of the Grave".to_string(),
            desc: "When a card or effect is activated that includes an effect that adds a card from the Deck to the hand (Quick Effect): You can discard this card; negate that effect. If a monster(s) is Special Summoned to your opponent's field, while this card is in your GY (except during the Damage Step): You can target 1 monster you control and 1 monster your opponent controls; destroy them, and if you do, Special Summon this card. If this card is in your GY (Quick Effect): You can banish 7 other cards from your hand, field, and/or GY; Special Summon this card.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
            atk: 0,
            def: 1800,
            level: 3,
            race: Race::ZOMBIE,
            attribute: Attribute::FIRE,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 19600,
        };
        let gy_counter_trap = CardData {
            id: 90000111,
            name: "Sanctified Retribution Barrier".to_string(),
            desc: "When a Spell/Trap Card, or monster effect, is activated: Pay 1500 LP; negate the activation, and if you do, destroy that card. You can banish this card from your GY, then target 1 \"Dark Magician\" Spell/Trap in your GY; add it to your hand.".to_string(),
            card_type: CardType::TRAP | CardType::COUNTER,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 19650,
        };

        cards.retain(|c| c.id != 46986414);
        cards.extend([
            base_dark_magician,
            xyz_card,
            link_card,
            pendulum_card,
            spell_card,
            trap_card,
            legacy_card,
            dense_boss_pendulum,
            normal_pendulum,
            empty_lore_card,
            hand_quick_gy_monster,
            gy_counter_trap,
        ]);
        let index = Rc::new(CardIndex::from_cards_and_archetypes(
            cards,
            vec![
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x10a2,
                    name: "Dark Magician".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x12a,
                    name: "Endymion".to_string(),
                },
            ],
        ));

        // Hidden state contract
        let hidden_dom = render_hover_dom(Rc::clone(&index), None);
        assert_eq!(
            hidden_dom
                .find_by_attr(0, "data-hover-visible", Some("false"))
                .len(),
            1
        );
        assert!(hidden_dom
            .find_by_class(0, "hover-preview-info-col")
            .is_empty());

        let expected_cases: &[(u32, &str, Option<&str>, bool)] = &[
            (
                46986414,
                "[ Spellcaster / Normal ]",
                Some("ATK 2500 / DEF 2100"),
                false,
            ),
            (
                90000101,
                "[ Spellcaster / Xyz / Effect ]",
                Some("ATK 2800 / DEF 2400"),
                false,
            ),
            (
                90000102,
                "[ Spellcaster / Link / Effect ]",
                Some("ATK 2300 / LINK-2"),
                false,
            ),
            (
                90000103,
                "[ Spellcaster / Pendulum / Effect ]",
                Some("ATK 2800 / DEF 1700"),
                true,
            ),
            (90000104, "[ Spell Card / Quick-Play ]", None, false),
            (90000105, "[ Trap Card / Counter ]", None, false),
            (
                90000106,
                "[ Winged Beast / Spirit / Effect ]",
                Some("ATK 200 / DEF 100"),
                false,
            ),
        ];

        for &(cid, expected_type_line, expected_stats, is_pendulum) in expected_cases {
            let dom = render_hover_dom(Rc::clone(&index), Some(cid));

            // 1. Full-width top header + Two-column split stage structure
            let stage_nodes = dom.find_by_class(0, "card-hover-preview-stage");
            assert_eq!(stage_nodes.len(), 1, "missing stage on {cid}");
            let stage_root = stage_nodes[0];

            let header_nodes = dom.find_by_class(stage_root, "hover-card-header");
            let left_col = dom.find_by_class(stage_root, "hover-preview-card-col");
            let right_col = dom.find_by_class(stage_root, "hover-preview-info-col");
            assert_eq!(header_nodes.len(), 1, "missing top card header on {cid}");
            assert_eq!(left_col.len(), 1, "missing left card column on {cid}");
            assert_eq!(right_col.len(), 1, "missing right info column on {cid}");

            let header_root = header_nodes[0];
            let left_root = left_col[0];
            let info_root = right_col[0];

            // Header must sit above both columns as direct child 0 of .card-hover-preview-stage
            assert!(
                dom.find_by_class(left_root, "hover-card-header").is_empty()
                    && dom.find_by_class(info_root, "hover-card-header").is_empty(),
                ".hover-card-header must span above both columns rather than inside a single column on {cid}"
            );
            if let TestNode::Element { children, .. } = &dom.nodes[stage_root] {
                let elem_children: Vec<usize> = children
                    .iter()
                    .copied()
                    .filter(|&id| matches!(dom.nodes[id], TestNode::Element { .. }))
                    .collect();
                assert_eq!(
                    elem_children,
                    vec![header_root, left_root, info_root],
                    ".card-hover-preview-stage must order [header, left_col, right_col] on {cid}"
                );
            } else {
                panic!("stage_root must be an element");
            }

            assert_eq!(dom.find_by_class(left_root, "ygo-hover-svg-card").len(), 1);
            assert_eq!(
                dom.find_by_class(info_root, "hover-effect-breakdown").len(),
                1
            );
            assert_eq!(dom.find_by_class(info_root, "hover-card-dossier").len(), 1);
            assert!(
                dom.find_by_class(left_root, "hover-effect-recipes")
                    .is_empty(),
                ".hover-effect-recipes must never be placed in .hover-preview-card-col on {cid}"
            );

            // 2. Strictly non-interactive markup across the ENTIRE hover tooltip
            for forbidden_tag in ["a", "button", "details", "summary"] {
                assert!(
                    dom.find_by_tag(0, forbidden_tag).is_empty(),
                    "hover tooltip must not render interactive <{forbidden_tag}> on card {cid}"
                );
            }
            assert!(
                dom.find_by_attr(0, "tabindex", None).is_empty(),
                "hover tooltip must not set tabindex on card {cid}"
            );

            // 3. Zero stripped timing / workspace chrome classes anywhere in hover tooltip
            for stripped_cls in [
                "psct-legend",
                "conjunction-matrix",
                "psct-conj-meta",
                "psct-clause-tag",
                "dossier-recipe-window",
                "recipe-window-badge",
                "recipe-step-pill",
                "ruling-info-icon",
                "arch-pill-arrow",
            ] {
                assert!(
                    dom.find_by_class(0, stripped_cls).is_empty(),
                    "hover tooltip must omit .{stripped_cls} on card {cid}"
                );
            }

            // 4. Zero artwork elements outside CardSvgView (preserving rate limiter budget)
            assert!(
                dom.find_by_attr(header_root, "data-artwork-url", None)
                    .is_empty()
                    && dom
                        .find_by_attr(info_root, "data-artwork-url", None)
                        .is_empty(),
                "hover header and info column must emit zero card artwork requests on card {cid}"
            );
            assert_eq!(
                dom.find_by_attr(0, "data-artwork-url", None).len(),
                1,
                "only the single left-column CardSvgView may carry data-artwork-url on card {cid}"
            );

            // 5. Header spec verification (inside full-width top .hover-card-header)
            let type_nodes = dom.find_by_class(header_root, "hover-type-line");
            assert_eq!(type_nodes.len(), 1);
            assert_eq!(dom.node_text(type_nodes[0]), expected_type_line);

            let stat_nodes = dom.find_by_class(header_root, "hover-stat-line");
            if let Some(exp_st) = expected_stats {
                assert_eq!(stat_nodes.len(), 1);
                assert_eq!(dom.node_text(stat_nodes[0]), exp_st);
            } else {
                assert!(stat_nodes.is_empty());
            }

            // 6. Every rendered section card across the stage carries an explicit .hover-section-header + .hover-section-title
            let section_cards = dom.find_by_class(stage_root, "hover-section-card");
            assert!(
                !section_cards.is_empty(),
                "expected titled .hover-section-card containers on card {cid}"
            );
            for &sec_card in &section_cards {
                let headers = dom.find_by_class(sec_card, "hover-section-header");
                let titles = dom.find_by_class(sec_card, "hover-section-title");
                assert_eq!(
                    headers.len(),
                    1,
                    "each .hover-section-card must render 1 .hover-section-header on card {cid}"
                );
                assert_eq!(
                    titles.len(),
                    1,
                    "each .hover-section-card must render 1 .hover-section-title on card {cid}"
                );
                assert!(
                    !dom.node_text(titles[0]).trim().is_empty(),
                    "section title must never be empty on card {cid}"
                );
            }

            let breakdown_root = dom.find_by_class(info_root, "hover-effect-breakdown")[0];
            let breakdown_titles: Vec<String> = dom
                .find_by_class(breakdown_root, "hover-section-title")
                .into_iter()
                .map(|id| dom.node_text(id))
                .collect();
            if is_pendulum {
                assert_eq!(
                    breakdown_titles,
                    vec!["Pendulum Effect", "Monster Effect"],
                    "Effect Pendulum must title both Pendulum Effect and Monster Effect sections on {cid}"
                );
            } else if cid == 46986414 {
                assert_eq!(
                    breakdown_titles,
                    vec!["Flavor Text"],
                    "Normal Monster must title its lore section Flavor Text on {cid}"
                );
            } else {
                assert_eq!(
                    breakdown_titles,
                    vec!["Card Effect"],
                    "Non-Pendulum Effect/Spell/Trap must title its effect breakdown Card Effect on {cid}"
                );
            }

            let mut all_dossier_titles: Vec<String> = Vec::new();
            for left_dos in dom.find_by_class(left_root, "hover-card-col-dossier") {
                all_dossier_titles.extend(
                    dom.find_by_class(left_dos, "hover-section-title")
                        .into_iter()
                        .map(|id| dom.node_text(id)),
                );
            }
            let dossier_root = dom.find_by_class(info_root, "hover-card-dossier")[0];
            all_dossier_titles.extend(
                dom.find_by_class(dossier_root, "hover-section-title")
                    .into_iter()
                    .map(|id| dom.node_text(id)),
            );
            assert_eq!(
                all_dossier_titles.first().map(String::as_str),
                Some("Format & Telemetry"),
                "first dossier section across [left_col_dossier, right_col_dossier] must always be Format & Telemetry on {cid}"
            );

            // 7. Telemetry grid always renders 4 cells
            assert_eq!(
                dom.find_by_class(stage_root, "hover-telemetry-cell").len(),
                4
            );
        }

        // Detailed block & entity assertions on Link / Xyz / Normal / Pendulum / Legacy fixtures:
        let normal_dom = render_hover_dom(Rc::clone(&index), Some(46986414));
        assert!(!normal_dom.find_by_class(0, "psct-flavor").is_empty());
        // Dark Magician is mentioned by Arcane Conduit Link -> mentions count >= 1
        let dm_mentions = normal_dom.find_by_class(0, "hover-mentions-badge");
        assert_eq!(dm_mentions.len(), 1);
        assert_ne!(dm_mentions[0], 0);

        let xyz_dom = render_hover_dom(Rc::clone(&index), Some(90000101));
        let xyz_header = xyz_dom.find_by_class(0, "hover-card-header")[0];
        let xyz_info = xyz_dom.find_by_class(0, "hover-preview-info-col")[0];
        assert_eq!(
            xyz_dom.find_by_class(xyz_header, "hover-rank-badge").len(),
            1
        );
        assert!(!xyz_dom.find_by_class(xyz_info, "psct-material").is_empty());
        assert!(!xyz_dom
            .find_by_class(xyz_info, "psct-summon-cond")
            .is_empty());
        assert!(!xyz_dom.find_by_class(xyz_info, "psct-effect").is_empty());
        assert!(!xyz_dom.find_by_class(xyz_info, "psct-condition").is_empty());
        assert!(!xyz_dom.find_by_class(xyz_info, "psct-cost").is_empty());
        assert!(!xyz_dom
            .find_by_class(xyz_info, "psct-conjunction")
            .is_empty());
        assert!(!xyz_dom
            .find_by_class(xyz_info, "psct-entity-counter")
            .is_empty());
        assert!(!xyz_dom.find_by_class(0, "hover-role-tags").is_empty());
        assert!(!xyz_dom.find_by_class(0, "hover-ruling-badges").is_empty());
        assert!(!xyz_dom
            .find_by_class(xyz_info, "hover-effect-recipes")
            .is_empty());
        assert_eq!(xyz_dom.find_by_class(0, "hover-dossier-split-row").len(), 1);
        let xyz_titles: Vec<String> = xyz_dom
            .find_by_class(xyz_info, "hover-section-title")
            .into_iter()
            .map(|id| xyz_dom.node_text(id))
            .collect();
        assert_eq!(
            xyz_titles,
            vec![
                "Card Effect",
                "Format & Telemetry",
                "Archetypes",
                "Tactical Roles",
                "Rulings",
                "Effect Recipes",
            ]
        );

        let link_dom = render_hover_dom(Rc::clone(&index), Some(90000102));
        let link_header = link_dom.find_by_class(0, "hover-card-header")[0];
        let link_info = link_dom.find_by_class(0, "hover-preview-info-col")[0];
        assert_eq!(
            link_dom
                .find_by_class(link_header, "hover-link-badge")
                .len(),
            1
        );
        assert!(!link_dom
            .find_by_class(link_info, "psct-bullet-item")
            .is_empty());
        assert!(!link_dom
            .find_by_class(link_info, "psct-restriction")
            .is_empty());
        assert!(!link_dom
            .find_by_class(link_info, "psct-entity-card")
            .is_empty());
        assert!(!link_dom
            .find_by_class(link_info, "psct-entity-archetype")
            .is_empty());
        assert!(!link_dom
            .find_by_class(link_info, "psct-entity-token")
            .is_empty());
        assert!(!link_dom.find_by_class(0, "hover-archetype-pill").is_empty());
        assert!(!link_dom.find_by_class(0, "identity-cond-alias").is_empty());

        let pend_dom = render_hover_dom(Rc::clone(&index), Some(90000103));
        let pend_header = pend_dom.find_by_class(0, "hover-card-header")[0];
        let pend_info = pend_dom.find_by_class(0, "hover-preview-info-col")[0];
        assert_eq!(
            pend_dom
                .find_by_class(pend_header, "hover-scale-badge")
                .len(),
            1
        );
        assert_eq!(
            pend_dom.find_by_class(0, "identity-pendulum-scale").len(),
            1
        );
        let recipe_nums: Vec<String> = pend_dom
            .find_by_class(pend_info, "hover-recipe-num")
            .into_iter()
            .map(|id| pend_dom.node_text(id))
            .collect();
        assert!(
            recipe_nums.iter().any(|b| b.starts_with('P')),
            "expected Pendulum recipe prefix P① in {recipe_nums:?}"
        );

        let trap_dom = render_hover_dom(Rc::clone(&index), Some(90000105));
        assert_eq!(trap_dom.find_by_class(0, "identity-always-alias").len(), 1);
        let trap_ledger_title = trap_dom.find_by_class(0, "hover-title-ledger")[0];
        assert_eq!(
            trap_dom.node_text(trap_ledger_title),
            "Archetype & Identity",
            "card always treated as Dark Magician inherits Dark Magician archetype + alias note -> Archetype & Identity"
        );
        let pend_ledger_title = pend_dom.find_by_class(0, "hover-title-ledger")[0];
        assert_eq!(
            pend_dom.node_text(pend_ledger_title),
            "Archetype & Identity",
            "card with both archetypes and scale/alias notes must label ledger section Archetype & Identity"
        );

        let legacy_dom = render_hover_dom(Rc::clone(&index), Some(90000106));
        assert_eq!(
            legacy_dom
                .find_by_attr(0, "data-psct-cohort", Some("legacy-pre-psct"))
                .len(),
            1
        );

        let spell_dom = render_hover_dom(Rc::clone(&index), Some(90000104));
        let spell_info = spell_dom.find_by_class(0, "hover-preview-info-col")[0];
        let boss_dom = render_hover_dom(Rc::clone(&index), Some(90000107));
        let boss_info = boss_dom.find_by_class(0, "hover-preview-info-col")[0];
        assert!(
            spell_dom
                .find_by_class(spell_info, "hover-effect-recipes-compact-grid")
                .is_empty(),
            "single-recipe cards keep single-column .hover-effect-recipes"
        );
        assert!(
            pend_dom
                .find_by_class(pend_info, "hover-effect-recipes-compact-grid")
                .is_empty(),
            "2..=3 recipe cards keep single-column .hover-effect-recipes so window/location pills and formulas read cleanly without cramped wrapping"
        );
        assert_eq!(
            boss_dom
                .find_by_class(boss_info, "hover-effect-recipes-compact-grid")
                .len(),
            1,
            "cards with 4+ recipes render 2-column .hover-effect-recipes-compact-grid"
        );

        // Verify compact Quick, Hand, and Graveyard (GY) badges inside .hover-effect-recipes and .hover-ruling-badges,
        // while preserving verbatim `(Quick Effect)` text inside .hover-effect-breakdown:
        assert_eq!(compact_hover_badge_label("Quick Effect"), "Quick");
        assert_eq!(compact_hover_badge_label("quick effect"), "Quick");
        assert_eq!(compact_hover_badge_label("Targets"), "Targets");
        assert_eq!(compact_hover_badge_label("HOPT (Use)"), "HOPT (Use)");

        let xyz_recipe_badges: Vec<String> = xyz_dom
            .find_by_class(xyz_info, "hover-recipe-badge")
            .into_iter()
            .map(|id| xyz_dom.node_text(id))
            .collect();
        assert_eq!(
            xyz_recipe_badges,
            vec!["Quick"],
            "monster (Quick Effect) must render compact Quick badge in hover Effect Recipes"
        );
        let xyz_verbatim_quick_markers: Vec<String> = xyz_dom
            .find_by_class(
                xyz_dom.find_by_class(xyz_info, "hover-effect-breakdown")[0],
                "psct-badge-quick",
            )
            .into_iter()
            .map(|id| xyz_dom.node_text(id))
            .collect();
        assert_eq!(
            xyz_verbatim_quick_markers,
            vec!["(Quick Effect)"],
            "verbatim card PSCT text inside .hover-effect-breakdown must preserve `(Quick Effect)`"
        );

        let pend_recipe_badges: Vec<String> = pend_dom
            .find_by_class(pend_info, "hover-recipe-badge")
            .into_iter()
            .map(|id| pend_dom.node_text(id))
            .collect();
        assert_eq!(
            pend_recipe_badges,
            vec!["Ignition", "Quick"],
            "Pendulum monster with Quick Effect must render compact Quick badge (not Quick Effect) in hover Effect Recipes"
        );

        let spell_recipe_badges: Vec<String> = spell_dom
            .find_by_class(spell_info, "hover-recipe-badge")
            .into_iter()
            .map(|id| spell_dom.node_text(id))
            .collect();
        assert_eq!(
            spell_recipe_badges,
            vec!["Quick"],
            "Quick-Play Spell must render compact Quick badge in hover Effect Recipes"
        );

        let link_recipe_badges: Vec<String> = link_dom
            .find_by_class(link_info, "hover-recipe-badge")
            .into_iter()
            .map(|id| link_dom.node_text(id))
            .collect();
        assert_eq!(
            link_recipe_badges,
            vec!["On Summon"],
            "Link Summon trigger must render On Summon badge in hover Effect Recipes"
        );

        // Archetype count pills inside .hover-dossier-ledger must stay compact numeric counts (no verbose "cards" suffix)
        for (dom_ref, cid) in [
            (&xyz_dom, 90000101u32),
            (&link_dom, 90000102u32),
            (&pend_dom, 90000103u32),
        ] {
            let counts: Vec<String> = dom_ref
                .find_by_class(0, "hover-arch-count")
                .into_iter()
                .map(|id| dom_ref.node_text(id))
                .collect();
            assert!(!counts.is_empty(), "expected .hover-arch-count on {cid}");
            for c_txt in &counts {
                assert!(
                    c_txt.chars().all(|ch| ch.is_ascii_digit()),
                    ".hover-arch-count `{c_txt}` on {cid} must be a compact integer without 'card'/'cards'"
                );
            }
        }

        let qgy_dom = render_hover_dom(Rc::clone(&index), Some(90000110));
        let qgy_info = qgy_dom.find_by_class(0, "hover-preview-info-col")[0];
        let qgy_rows = qgy_dom.find_by_class(qgy_info, "hover-recipe-row");
        assert_eq!(
            qgy_rows.len(),
            3,
            "expected 3 recipes on hand/GY/quick monster"
        );
        assert!(
            qgy_dom
                .find_by_class(qgy_info, "hover-effect-recipes-compact-grid")
                .is_empty(),
            "3-recipe non-dense monster must keep single-column .hover-effect-recipes"
        );
        let row_badges = |dom_ref: &TestDom, row_id: usize| -> Vec<String> {
            dom_ref
                .find_by_class(row_id, "hover-recipe-badge")
                .into_iter()
                .map(|id| dom_ref.node_text(id))
                .collect()
        };
        assert_eq!(
            row_badges(&qgy_dom, qgy_rows[0]),
            vec!["Quick", "Hand"],
            "Effect ① (hand trap Quick Effect) must display compact Quick and Hand badges"
        );
        assert_eq!(
            row_badges(&qgy_dom, qgy_rows[1]),
            vec!["GY"],
            "Effect ② (trigger while this card is in your GY) must display GY badge (not On Summon)"
        );
        assert_eq!(
            row_badges(&qgy_dom, qgy_rows[2]),
            vec!["Quick", "GY"],
            "Effect ③ (Quick Effect in GY) must display compact Quick and GY badges"
        );
        for forbidden_tag in ["a", "button", "details", "summary"] {
            assert!(qgy_dom.find_by_tag(0, forbidden_tag).is_empty());
        }
        assert!(
            qgy_dom.find_by_class(0, "recipes-header-hint").is_empty()
                && qgy_dom.find_by_class(0, "recipe-step-pill").is_empty(),
            "hover Effect Recipes must omit Click to highlight and step-count pills"
        );

        let gy_trap_dom = render_hover_dom(Rc::clone(&index), Some(90000111));
        let gy_trap_info = gy_trap_dom.find_by_class(0, "hover-preview-info-col")[0];
        let gy_trap_rows = gy_trap_dom.find_by_class(gy_trap_info, "hover-recipe-row");
        assert_eq!(gy_trap_rows.len(), 2);
        assert_eq!(
            row_badges(&gy_trap_dom, gy_trap_rows[0]),
            vec!["Quick"],
            "Trap field activation must render Quick badge"
        );
        assert_eq!(
            row_badges(&gy_trap_dom, gy_trap_rows[1]),
            vec!["Quick", "GY"],
            "Trap GY banish effect must render both Quick and GY badges"
        );

        // Neither .hover-effect-recipes nor .hover-ruling-badges may render verbose "Quick Effect" on any card
        for (dom_ref, cid) in [
            (&xyz_dom, 90000101u32),
            (&link_dom, 90000102u32),
            (&pend_dom, 90000103u32),
            (&spell_dom, 90000104u32),
            (&trap_dom, 90000105u32),
            (&boss_dom, 90000107u32),
            (&qgy_dom, 90000110u32),
            (&gy_trap_dom, 90000111u32),
        ] {
            for cls in ["hover-recipe-badge", "hover-ruling-badge"] {
                for node_id in dom_ref.find_by_class(0, cls) {
                    let badge_txt = dom_ref.node_text(node_id);
                    assert!(
                        !badge_txt.eq_ignore_ascii_case("Quick Effect"),
                        ".{cls} on card {cid} must render compact 'Quick' rather than verbose '{badge_txt}'"
                    );
                }
            }
        }
        assert!(
            !boss_dom
                .find_by_class(boss_info, "psct-effect-bullets-only")
                .is_empty(),
            "bullets-only numbered effect must render inside .hover-effect-breakdown"
        );

        let norm_pend_dom = render_hover_dom(Rc::clone(&index), Some(90000108));
        let norm_pend_header = norm_pend_dom.find_by_class(0, "hover-card-header")[0];
        let norm_pend_info = norm_pend_dom.find_by_class(0, "hover-preview-info-col")[0];
        let norm_pend_type = norm_pend_dom.find_by_class(norm_pend_header, "hover-type-line")[0];
        assert_eq!(
            norm_pend_dom.node_text(norm_pend_type),
            "[ Dragon / Pendulum / Normal ]"
        );
        let norm_pend_ledger_title = norm_pend_dom.find_by_class(0, "hover-title-ledger")[0];
        assert_eq!(
            norm_pend_dom.node_text(norm_pend_ledger_title),
            "Card Identity",
            "scale-only non-archetype card must label ledger section Card Identity"
        );
        let norm_pend_labels: Vec<String> = norm_pend_dom
            .find_by_class(
                norm_pend_dom.find_by_class(norm_pend_info, "hover-effect-breakdown")[0],
                "hover-section-title",
            )
            .into_iter()
            .map(|id| norm_pend_dom.node_text(id))
            .collect();
        assert_eq!(
            norm_pend_labels,
            vec!["Pendulum Effect", "Flavor Text"],
            "Normal Pendulum Monster must label its flavor block Flavor Text rather than Monster Effect"
        );

        let empty_dom = render_hover_dom(Rc::clone(&index), Some(90000109));
        let empty_info = empty_dom.find_by_class(0, "hover-preview-info-col")[0];
        assert!(
            empty_dom
                .find_by_class(empty_info, "hover-effect-breakdown")
                .is_empty(),
            "cards with zero renderable pendulum/monster blocks must omit empty .hover-effect-breakdown"
        );

        // Compact-width (< 720px) vs narrow-recipes (< 520px) & broadened Pendulum density flags
        for (w, expected_compact, expected_narrow) in [
            (920.0, "false", "false"),
            (720.0, "false", "false"),
            (707.0, "true", "false"),
            (611.0, "true", "false"),
            (520.0, "true", "false"),
            (482.0, "true", "true"),
        ] {
            let w_dom = render_hover_dom_with_width(Rc::clone(&index), Some(90000104), w);
            assert_eq!(
                w_dom
                    .find_by_attr(0, "data-compact-width", Some(expected_compact))
                    .len(),
                1,
                "expected data-compact-width={expected_compact} at width={w}"
            );
            assert_eq!(
                w_dom
                    .find_by_attr(0, "data-narrow-recipes", Some(expected_narrow))
                    .len(),
                1,
                "expected data-narrow-recipes={expected_narrow} at width={w}"
            );
        }

        // Pendulum card with 360..419 bytes of PSCT text sets data-hover-dense="true"
        let mid_pend = CardData {
            id: 90000112,
            name: "Compact Scale Magister".to_string(),
            desc: "[ Pendulum Effect ]\nYou cannot Pendulum Summon monsters, except Spellcaster monsters. This effect cannot be negated. Once per turn: You can reduce this card's Pendulum Scale by 2.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Normal or Special Summoned: You can add 1 Spellcaster Pendulum Monster from your Deck to your hand, except \"Compact Scale Magister\".".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            atk: 1500,
            def: 1000,
            level: (4 << 24) | (4 << 16) | 4,
            race: Race::SPELLCASTER,
            attribute: Attribute::LIGHT,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 18200,
        };
        assert!(
            (360..420).contains(&mid_pend.desc.len()),
            "fixture desc len {} must fall in 360..420",
            mid_pend.desc.len()
        );
        let mut ext_cards = index.cards().to_vec();
        ext_cards.push(mid_pend);
        let ext_index = Rc::new(CardIndex::from_cards_and_archetypes(ext_cards, Vec::new()));
        let mid_pend_dom = render_hover_dom(ext_index, Some(90000112));
        assert_eq!(
            mid_pend_dom
                .find_by_attr(0, "data-hover-dense", Some("true"))
                .len(),
            1,
            "Pendulum cards with >= 360 chars must set data-hover-dense=true"
        );
    }

    #[test]
    fn hover_preview_balances_column_heights_with_top_header_and_right_anchored_recipes() {
        let pot_of_greed = CardData {
            id: 55144522,
            name: "Pot of Greed".to_string(),
            desc: "Draw 2 cards.".to_string(),
            card_type: CardType::SPELL,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 11750,
        };
        let dark_magician = CardData {
            id: 46986414,
            name: "Dark Magician".to_string(),
            desc: "The ultimate wizard in terms of attack and defense.".to_string(),
            card_type: CardType::MONSTER | CardType::NORMAL,
            atk: 2500,
            def: 2100,
            level: 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x10a2,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 11800,
        };
        let junora = CardData {
            id: 5914858,
            name: "Junora the Power Patron of Tuning".to_string(),
            desc: "1 Tuner + 2 non-Tuners\nFor this card's Synchro Summon, you can treat 1 monster in your center Main Monster Zone as a Tuner. If this card is Synchro Summoned: You can negate the effects of all face-up cards your opponent controls. (Quick Effect): You can activate this effect; monsters your opponent controls in the same column as the \"Elfnote\" monster(s) you control cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon, until the end of this turn. You can only use this effect of \"Junora the Power Patron of Tuning\" once per turn.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
            atk: 3100,
            def: 3800,
            level: 10,
            race: Race::FIEND,
            attribute: Attribute::FIRE,
            setcode: 0x1c6,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 20490,
        };
        let endymion_mighty_master = CardData {
            id: 3611830,
            name: "Endymion, the Mighty Master of Magic".to_string(),
            desc: "[ Pendulum Effect ]\nYou can remove 6 Spell Counters from your field; Special Summon this card from the Pendulum Zone, then count the number of cards you control that can have a Spell Counter, destroy up to that many cards on the field, and if you do, place Spell Counters on this card equal to the number of cards destroyed. You can only use this effect of \"Endymion, the Mighty Master of Magic\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nOnce per turn, when a Spell/Trap Card or effect is activated (Quick Effect): You can return 1 card you control with a Spell Counter to the hand, and if you do, negate the activation, and if you do that, destroy it. Then, you can place the same number of Spell Counters on this card that the returned card had. While this card has a Spell Counter, your opponent cannot target it with card effects, also it cannot be destroyed by your opponent's card effects. When this card with a Spell Counter is destroyed by battle: You can add 1 Normal Spell from your Deck to your hand.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            atk: 2800,
            def: 1700,
            level: (8 << 24) | (8 << 16) | 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x12a,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 18000,
        };
        let ultra_dense_pendulum = CardData {
            id: 90000999,
            name: "Celestial Sovereign of Sixfold Resonance".to_string(),
            desc: "[ Pendulum Effect ]\nOnce per turn: You can target 1 \"Endymion\" card in your GY; add it to your hand, then place 1 Spell Counter on this card. If a Spell/Trap Card or effect is activated while you control another Pendulum Monster: You can Special Summon this card from your Pendulum Zone, and if you do, place 2 Spell Counters on it.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Special Summoned: You can target up to 2 cards your opponent controls; return them to the hand. Once per turn (Quick Effect): You can remove 2 Spell Counters from your field; negate the activation of an opponent's monster effect, and if you do, banish that monster. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone, then draw 1 card. You can only use each effect of \"Celestial Sovereign of Sixfold Resonance\" once per turn.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO | CardType::PENDULUM,
            atk: 3500,
            def: 3000,
            level: (8 << 24) | (8 << 16) | 10,
            race: Race::SPELLCASTER,
            attribute: Attribute::LIGHT,
            setcode: 0x12a,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 20100,
        };

        let index = Rc::new(CardIndex::from_cards_and_archetypes(
            vec![
                pot_of_greed,
                dark_magician,
                junora,
                endymion_mighty_master,
                ultra_dense_pendulum,
            ],
            vec![
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x10a2,
                    name: "Dark Magician".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x1c6,
                    name: "Power Patron".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x12a,
                    name: "Endymion".to_string(),
                },
            ],
        ));

        let titles_in = |dom: &TestDom, root: usize| -> Vec<String> {
            dom.find_by_class(root, "hover-section-title")
                .into_iter()
                .map(|id| dom.node_text(id))
                .collect()
        };

        for width in [920.0, 857.0, 762.0] {
            // 1. Short 1-sentence cards (Pot of Greed 55144522, Dark Magician 46986414):
            // Dossier sections stay in .hover-preview-info-col so the right column is never left empty.
            for short_id in [55144522u32, 46986414u32] {
                let dom = render_hover_dom_with_width(Rc::clone(&index), Some(short_id), width);
                let left_col = dom.find_by_class(0, "hover-preview-card-col")[0];
                let right_col = dom.find_by_class(0, "hover-preview-info-col")[0];

                assert!(
                    dom.find_by_class(left_col, "hover-card-col-dossier")
                        .is_empty(),
                    "short card {short_id} at width {width} must keep all Dossier sections in .hover-preview-info-col"
                );
                assert!(
                    dom.find_by_class(left_col, "hover-effect-recipes")
                        .is_empty(),
                    ".hover-effect-recipes must never appear in .hover-preview-card-col on {short_id}"
                );
                let right_titles = titles_in(&dom, right_col);
                assert!(
                    right_titles.iter().any(|t| t == "Format & Telemetry"),
                    "Format & Telemetry must remain in .hover-preview-info-col on short card {short_id}"
                );
                if short_id == 55144522 {
                    assert_eq!(
                        dom.find_by_class(right_col, "hover-effect-recipes").len(),
                        1,
                        "Pot of Greed must render .hover-effect-recipes in .hover-preview-info-col"
                    );
                }
            }

            // 2. Junora the Power Patron of Tuning (5914858):
            // Full-width top header above both columns; Format & Telemetry + Archetypes flow beneath
            // CardSvgView inside .hover-preview-card-col; Effect Recipes stays strictly in .hover-preview-info-col.
            let junora_dom = render_hover_dom_with_width(Rc::clone(&index), Some(5914858), width);
            let junora_stage = junora_dom.find_by_class(0, "card-hover-preview-stage")[0];
            let junora_header = junora_dom.find_by_class(junora_stage, "hover-card-header")[0];
            let junora_left = junora_dom.find_by_class(junora_stage, "hover-preview-card-col")[0];
            let junora_right = junora_dom.find_by_class(junora_stage, "hover-preview-info-col")[0];

            assert_eq!(
                junora_dom
                    .node_text(junora_dom.find_by_class(junora_header, "hover-card-title")[0]),
                "Junora the Power Patron of Tuning"
            );
            assert_eq!(
                junora_dom.node_text(junora_dom.find_by_class(junora_header, "hover-type-line")[0]),
                "[ Fiend / Synchro / Effect ]"
            );
            assert_eq!(
                junora_dom.node_text(junora_dom.find_by_class(junora_header, "hover-stat-line")[0]),
                "ATK 3100 / DEF 3800"
            );

            let junora_left_dossiers =
                junora_dom.find_by_class(junora_left, "hover-card-col-dossier");
            assert_eq!(
                junora_left_dossiers.len(),
                1,
                "Junora at width {width} must render .hover-card-col-dossier beneath CardSvgView"
            );
            if let TestNode::Element { children, .. } = &junora_dom.nodes[junora_left] {
                let left_elem_children: Vec<usize> = children
                    .iter()
                    .copied()
                    .filter(|&id| matches!(junora_dom.nodes[id], TestNode::Element { .. }))
                    .collect();
                let svg_wrap = junora_dom.find_by_class(junora_left, "card-hover-svg-container")[0];
                assert_eq!(
                    left_elem_children,
                    vec![svg_wrap, junora_left_dossiers[0]],
                    ".hover-card-col-dossier must render directly beneath .card-hover-svg-container on Junora"
                );
            }
            let junora_left_titles = titles_in(&junora_dom, junora_left_dossiers[0]);
            assert!(
                junora_left_titles.iter().any(|t| t == "Format & Telemetry")
                    && junora_left_titles.iter().any(|t| t == "Archetypes"),
                "Junora left column at width {width} must receive Format & Telemetry and Archetypes, got {junora_left_titles:?}"
            );
            assert!(
                junora_dom
                    .find_by_class(junora_left, "hover-effect-recipes")
                    .is_empty(),
                "Junora .hover-effect-recipes must NEVER render in .hover-preview-card-col"
            );
            assert_eq!(
                junora_dom
                    .find_by_class(junora_right, "hover-effect-recipes")
                    .len(),
                1,
                "Junora .hover-effect-recipes must render in .hover-preview-info-col"
            );

            // 3. Dense Pendulums (Endymion 3611830 & ultra-dense 90000999):
            // Flow Telemetry, Archetype & Identity, and Tactical Roles / Rulings under CardSvgView,
            // while keeping Effect Recipes strictly in .hover-preview-info-col.
            for dense_id in [3611830u32, 90000999u32] {
                let d_dom = render_hover_dom_with_width(Rc::clone(&index), Some(dense_id), width);
                let d_left = d_dom.find_by_class(0, "hover-preview-card-col")[0];
                let d_right = d_dom.find_by_class(0, "hover-preview-info-col")[0];
                let d_left_dos = d_dom.find_by_class(d_left, "hover-card-col-dossier");
                assert_eq!(
                    d_left_dos.len(),
                    1,
                    "dense Pendulum {dense_id} at width {width} must flow Dossier sections under CardSvgView"
                );
                let d_left_titles = titles_in(&d_dom, d_left_dos[0]);
                assert!(
                    d_left_titles.len() >= 2
                        && d_left_titles.iter().any(|t| t == "Format & Telemetry")
                        && d_left_titles.iter().any(|t| t == "Archetype & Identity"),
                    "dense Pendulum {dense_id} at width {width} must flow Telemetry and Archetype & Identity under CardSvgView, got {d_left_titles:?}"
                );
                assert!(
                    d_dom.find_by_class(d_left, "hover-effect-recipes").is_empty(),
                    "dense Pendulum {dense_id} must NEVER place .hover-effect-recipes in .hover-preview-card-col"
                );
                assert_eq!(
                    d_dom.find_by_class(d_right, "hover-effect-recipes").len(),
                    1,
                    "dense Pendulum {dense_id} must always keep .hover-effect-recipes in .hover-preview-info-col"
                );
            }
        }

        // 4. Narrow two-column splits (`480px <= width < 560px`, Defect 2) and short-viewport / LegacyPrePsct
        // overshoot protection (`vh = 720.0`, Defect 3):
        let artmage_patron = CardData {
            id: 23829452,
            name: "Artmage Power Patron".to_string(),
            desc: "If this card is Normal or Special Summoned: You can add 1 \"Artmage\" Spell/Trap from your Deck to your hand. During your opponent's Main Phase (Quick Effect): You can Fusion Summon 1 \"Artmage\" Fusion Monster from your Extra Deck, using monsters from your hand or field as material. If this card is sent to the GY as Fusion Material: You can target 1 face-up card your opponent controls; negate its effects until the end of this turn. You can only use each effect of \"Artmage Power Patron\" once per turn.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 1800,
            def: 1500,
            level: 4,
            race: Race::SPELLCASTER,
            attribute: Attribute::LIGHT,
            setcode: 0x1c6,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 20200,
        };
        let arcray = CardData {
            id: 6218704,
            name: "Odd-Eyes Arcray Dragon".to_string(),
            desc: "[ Pendulum Effect ]\nIf you have 2 cards in your Pendulum Zones: You can Special Summon this card, then you can apply this effect.\n● Shuffle 1 card from your Pendulum Zone into the Deck, then if it was added to your Extra Deck, you can Special Summon it, ignoring its Summoning conditions. You can only use this effect of \"Odd-Eyes Arcray Dragon\" once per turn.\n----------------------------------------\n[ Monster Effect ]\n4 Dragon monsters (1 Fusion, 1 Synchro, 1 Xyz, and 1 Pendulum)\n(This card is always treated as \"Supreme King Z-ARC\".)\nThis face-down card in the Extra Deck must first be either Fusion Summoned, or Special Summoned by Tributing 1 Level 12 DARK \"Supreme King Z-ARC\". If this card is Special Summoned from the Extra Deck: You can place 1 Pendulum Monster from your Deck in your Pendulum Zone. If this card in the Monster Zone is destroyed: You can place this card in your Pendulum Zone.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::FUSION | CardType::PENDULUM,
            atk: 4000,
            def: 4000,
            level: (13 << 24) | (13 << 16) | 12,
            race: Race::DRAGON,
            attribute: Attribute::LIGHT,
            setcode: (0xf8 << 16) | 0x99,
            alias: 13331639,
            conditional_alias: None,
            art: None,
            release_date: 19600,
        };
        let zarc = CardData {
            id: 13331639,
            name: "Supreme King Z-ARC".to_string(),
            desc: "[ Pendulum Effect ]\nFusion, Synchro, and Xyz Monsters your opponent controls cannot activate their effects. Once per turn, when a card(s) is added from the Main Deck to your opponent's hand (except during the Draw Phase or the Damage Step): You can destroy that card(s).\n----------------------------------------\n[ Monster Effect ]\n4 Dragon monsters (1 Fusion, 1 Synchro, 1 Xyz, and 1 Pendulum)\nMust be Fusion Summoned. If this card is Special Summoned: Destroy all cards your opponent controls. Cannot be destroyed by your opponent's card effects. Your opponent cannot target this card with card effects. When this card destroys an opponent's monster by battle: You can Special Summon 1 \"Supreme King Dragon\" monster from your Deck or Extra Deck. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone.".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::FUSION | CardType::PENDULUM,
            atk: 4000,
            def: 4000,
            level: (1 << 24) | (1 << 16) | 12,
            race: Race::DRAGON,
            attribute: Attribute::DARK,
            setcode: 0xf8,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 17180,
        };
        let mut pitch_dark = CardData {
            id: 47415292,
            name: "Pitch-Dark Dragon".to_string(),
            desc: "Once per turn, during your Main Phase, if you control this card on the field, you can equip it to your \"Dark Blade\" as an Equip Spell Card, OR unequip the Union equipment and Special Summon this card in face-up Attack Position. While equipped to a monster by this card's effect, increase the ATK/DEF of the equipped monster by 400 points. When it attacks with an ATK that is higher than the DEF of a Defense Position monster, inflict the difference as Battle Damage to your opponent's Life Points. (1 monster can only be equipped with 1 Union Monster at a time. If the equipped monster is destroyed as a result of battle, destroy this card instead.)".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT | CardType::UNION,
            atk: 900,
            def: 600,
            level: 3,
            race: Race::DRAGON,
            attribute: Attribute::DARK,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 12350,
        };
        pitch_dark.set_psct_cohort(PsctCohort::LegacyPrePsct);

        let mut ext_cards = index.cards().to_vec();
        ext_cards.extend([artmage_patron, arcray, zarc, pitch_dark]);
        let ext_index = Rc::new(CardIndex::from_cards_and_archetypes(
            ext_cards,
            vec![
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x1c6,
                    name: "Power Patron".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x99,
                    name: "Odd-Eyes".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0xf8,
                    name: "Supreme King".to_string(),
                },
            ],
        ));

        for narrow_w in [482.0, 531.0, 535.0] {
            for cid in [5914858u32, 23829452u32] {
                let n_dom = render_hover_dom_with_viewport(
                    Rc::clone(&ext_index),
                    Some(cid),
                    narrow_w,
                    720.0,
                );
                let n_left = n_dom.find_by_class(0, "hover-preview-card-col")[0];
                let n_right = n_dom.find_by_class(0, "hover-preview-info-col")[0];
                assert_eq!(
                    n_dom.find_by_class(n_left, "hover-card-col-dossier").len(),
                    1,
                    "narrow two-column split ({narrow_w}px) on card {cid} must flow Dossier sections beneath CardSvgView instead of leaving k=0 dead space"
                );
                assert!(
                    n_dom.find_by_class(n_left, "hover-effect-recipes").is_empty()
                        && n_dom.find_by_class(n_right, "hover-effect-recipes").len() == 1,
                    "narrow two-column split ({narrow_w}px) on card {cid} must keep .hover-effect-recipes anchored on the right"
                );
            }
        }

        // At 1280x720 (vh = 720, solved dense width 838px/980px), Odd-Eyes Arcray Dragon (6218704) and Z-ARC (13331639)
        // must NOT dump all 4 Dossier sections into .hover-preview-card-col, keeping right-side Dossier balance intact.
        for (cid, w, vh, max_left_secs) in [
            (6218704u32, 838.0, 720.0, 2usize),
            (13331639u32, 838.0, 720.0, 3usize),
            (47415292u32, 980.0, 1080.0, 1usize),
            (47415292u32, 980.0, 720.0, 1usize),
        ] {
            let card = ext_index.get_card(cid).expect("fixture card");
            let bundle = resolve_cached_hover_bundle(card, &ext_index);
            let plan = compute_hover_dossier_split(card, &bundle, w, vh);
            assert!(
                plan.left().len() <= max_left_secs,
                "card {cid} at {w}x(vh={vh}) over-transferred k={} > {max_left_secs} Dossier sections to left rail: {:?}",
                plan.left().len(),
                plan.left()
            );
        }
    }

    fn parse_top_level_css_rules(css: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let bytes = css.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
            let header_start = i;
            while i < bytes.len() && bytes[i] != b'{' {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let header = css[header_start..i].trim().to_string();
            i += 1;
            let body_start = i;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                        i += 1;
                    }
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if bytes[i] == b'{' {
                    depth += 1;
                } else if bytes[i] == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let body = css[body_start..i].trim().to_string();
            if i < bytes.len() {
                i += 1;
            }
            out.push((header, body));
        }
        out
    }

    #[test]
    fn hover_preview_css_preserves_opaque_backdrop_pointer_isolation_and_mobile_suppression() {
        let css = include_str!("../../../../web/styles.css");
        let rules = parse_top_level_css_rules(css);

        let root_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".card-hover-preview")
            .expect(".card-hover-preview rule must exist");
        assert!(
            root_rule
                .1
                .lines()
                .any(|l| l.trim() == "width: min(920px, calc(100vw - 24px));"),
            ".card-hover-preview must use spacious min(920px, calc(100vw - 24px)) target desktop width"
        );

        let stage_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".card-hover-preview-stage")
            .expect(".card-hover-preview-stage rule must exist");
        assert!(
            stage_rule
                .1
                .lines()
                .any(|l| l.trim() == "background-color: rgba(7, 10, 18, 0.985);"),
            ".card-hover-preview-stage must keep an opaque dark base background-color"
        );
        assert!(
            stage_rule.1.lines().any(|l| l.trim() == "display: grid;")
                && stage_rule
                    .1
                    .lines()
                    .any(|l| l.trim() == "grid-template-columns: var(--hover-card-col-w) minmax(0, 1fr);")
                && stage_rule
                    .1
                    .lines()
                    .any(|l| l.trim() == "align-items: start;")
                && stage_rule
                    .1
                    .lines()
                    .any(|l| l.trim() == "--hover-card-col-w: clamp(232px, 32.5%, 296px);"),
            ".card-hover-preview-stage must use 2-column CSS Grid with adaptive --hover-card-col-w and align-items: start"
        );

        let header_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".hover-card-header")
            .expect(".hover-card-header rule must exist");
        assert!(
            header_rule
                .1
                .lines()
                .any(|l| l.trim() == "grid-column: 1 / -1;"),
            ".hover-card-header must span full stage width via grid-column: 1 / -1"
        );

        let card_col_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".hover-preview-card-col")
            .expect(".hover-preview-card-col rule must exist");
        assert!(
            card_col_rule
                .1
                .lines()
                .any(|l| l.trim() == "display: flex;")
                && card_col_rule
                    .1
                    .lines()
                    .any(|l| l.trim() == "flex-direction: column;"),
            ".hover-preview-card-col must stack CardSvgView and .hover-card-col-dossier vertically"
        );

        let left_telemetry_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".hover-preview-card-col .hover-telemetry-grid")
            .expect(".hover-preview-card-col .hover-telemetry-grid rule must exist");
        assert!(
            left_telemetry_rule
                .1
                .lines()
                .any(|l| l.trim() == "grid-template-columns: minmax(0, 0.82fr) minmax(0, 1.18fr);"),
            "left-rail .hover-telemetry-grid must allocate asymmetric wider track to FORMAT"
        );
        for span_sel in [
            ".card-hover-preview[data-compact-width=\"true\"] .hover-preview-card-col .hover-telemetry-cell:nth-child(2)",
            ".card-hover-preview[data-hover-fit=\"tight\"] .hover-preview-card-col .hover-telemetry-cell:nth-child(2)",
            ".card-hover-preview[data-hover-fit=\"ultra\"] .hover-preview-card-col .hover-telemetry-cell:nth-child(2)",
        ] {
            let has_full_span = rules
                .iter()
                .filter(|(sel, _)| !sel.starts_with("@media"))
                .any(|(sel, decls)| {
                    sel.split(',')
                        .any(|s| s.split_whitespace().eq(span_sel.split_whitespace()))
                        && decls.lines().any(|l| l.trim() == "grid-column: 1 / -1;")
                });
            assert!(
                has_full_span,
                "{span_sel} must span full left-rail width (grid-column: 1 / -1) so FORMAT never clips"
            );
        }

        let left_split_row_rule = rules
            .iter()
            .find(|(sel, _)| {
                sel.split(',').any(|s| {
                    s.split_whitespace()
                        .eq(".hover-preview-card-col .hover-dossier-split-row.is-dual"
                            .split_whitespace())
                })
            })
            .expect("left-rail .hover-dossier-split-row 1-column rule must exist");
        assert!(
            left_split_row_rule
                .1
                .lines()
                .any(|l| l.trim() == "grid-template-columns: minmax(0, 1fr);"),
            "left-rail .hover-dossier-split-row must stack 1-column inside the card column"
        );

        let compact_stage_rule = rules
            .iter()
            .find(|(sel, _)| {
                sel.split_whitespace().eq(
                    ".card-hover-preview[data-compact-width=\"true\"] .card-hover-preview-stage"
                        .split_whitespace(),
                )
            })
            .expect("compact-width .card-hover-preview-stage rule must exist");
        assert!(
            compact_stage_rule
                .1
                .lines()
                .any(|l| l.trim() == "--hover-card-col-w: clamp(176px, 30%, 210px);"),
            "compact-width fallback must keep --hover-card-col-w >= 176px (never shrinking to a tiny stamp)"
        );

        // 3-tier proportional typography hierarchy invariants:
        // Card Title (~18.5px) > Primary Effect Breakdown (~15.4px) >> Secondary Dossier Metadata (~10.7px-11.2px)
        let parse_rem_font_size = |rule_list: &[(String, String)], target_sel: &str| -> f64 {
            let body = rule_list
                .iter()
                .find(|(sel, _)| {
                    sel.split(',')
                        .any(|s| s.split_whitespace().eq(target_sel.split_whitespace()))
                })
                .unwrap_or_else(|| panic!("missing CSS rule for {target_sel}"))
                .1
                .as_str();
            let decl = body
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with("font-size:"))
                .unwrap_or_else(|| panic!("{target_sel} must declare font-size"));
            let val = decl
                .trim_start_matches("font-size:")
                .trim()
                .trim_end_matches(';')
                .trim_end_matches("rem")
                .trim();
            val.parse::<f64>()
                .unwrap_or_else(|e| panic!("invalid rem font-size `{decl}` in {target_sel}: {e}"))
        };

        let title_rem = parse_rem_font_size(&rules, ".hover-card-title");
        let effect_rem = parse_rem_font_size(&rules, ".hover-effect-breakdown");
        let sec_title_rem = parse_rem_font_size(&rules, ".hover-section-title");
        let telemetry_val_rem = parse_rem_font_size(&rules, ".hover-telemetry-value");
        let arch_pill_rem = parse_rem_font_size(&rules, ".hover-archetype-pill");
        let role_pill_rem = parse_rem_font_size(&rules, ".card-hover-preview .hover-role-tag");
        let recipe_rem = parse_rem_font_size(&rules, ".hover-recipe-row");
        let recipe_badge_rem = parse_rem_font_size(&rules, ".hover-recipe-badge");

        assert!(
            (1.14..=1.20).contains(&title_rem),
            "desktop .hover-card-title ({title_rem}rem) must be in 1.14rem..=1.20rem"
        );
        assert!(
            (0.95..=1.00).contains(&effect_rem),
            "desktop .hover-effect-breakdown ({effect_rem}rem) must be in 0.95rem..=1.00rem"
        );
        assert!(
            (0.60..=0.66).contains(&sec_title_rem),
            "desktop .hover-section-title ({sec_title_rem}rem) must be compact 0.60rem..=0.66rem"
        );
        assert!(
            (0.65..=0.71).contains(&telemetry_val_rem),
            "desktop .hover-telemetry-value ({telemetry_val_rem}rem) must be subordinate 0.65rem..=0.71rem"
        );
        assert!(
            (0.65..=0.70).contains(&arch_pill_rem),
            "desktop .hover-archetype-pill ({arch_pill_rem}rem) must be subordinate 0.65rem..=0.70rem"
        );
        assert!(
            (0.65..=0.70).contains(&role_pill_rem),
            "desktop .hover-role-tag ({role_pill_rem}rem) must be subordinate 0.65rem..=0.70rem"
        );
        assert!(
            (0.68..=0.73).contains(&recipe_rem),
            "desktop .hover-recipe-row ({recipe_rem}rem) must be subordinate 0.68rem..=0.73rem"
        );
        assert!(
            (0.60..=0.66).contains(&recipe_badge_rem) && recipe_badge_rem < recipe_rem,
            "desktop .hover-recipe-badge ({recipe_badge_rem}rem) must sit cleanly inside .hover-recipe-row ({recipe_rem}rem)"
        );
        assert!(
            title_rem >= effect_rem * 1.18,
            "card title ({title_rem}rem) must clearly anchor above effect text ({effect_rem}rem)"
        );
        assert!(
            effect_rem >= recipe_rem * 1.34
                && effect_rem >= role_pill_rem * 1.38
                && effect_rem >= arch_pill_rem * 1.38
                && effect_rem >= telemetry_val_rem * 1.38,
            "effect breakdown ({effect_rem}rem) must maintain >= 1.34x-1.38x proportional scale above dossier metadata (recipe={recipe_rem}rem, role={role_pill_rem}rem, arch={arch_pill_rem}rem, telemetry={telemetry_val_rem}rem)"
        );

        let wildcard_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".card-hover-preview *")
            .expect(".card-hover-preview * rule must exist");
        assert!(
            wildcard_rule
                .1
                .lines()
                .any(|l| l.trim() == "pointer-events: none;"),
            "all descendants of .card-hover-preview must enforce pointer-events: none"
        );

        // Every .card-hover-preview bullets-only selector must be scoped to .ygo-lore-box
        let hover_bullets_selectors: Vec<&str> = rules
            .iter()
            .filter(|(sel, _)| !sel.starts_with("@media"))
            .flat_map(|(sel, _)| sel.split(',').map(str::trim))
            .filter(|s| {
                s.starts_with(".card-hover-preview")
                    && s.split_whitespace()
                        .any(|tok| tok.starts_with(".psct-effect-bullets-only"))
            })
            .collect();
        assert!(
            !hover_bullets_selectors.is_empty(),
            "expected .card-hover-preview .ygo-lore-box .psct-effect-bullets-only rules"
        );
        for sel in hover_bullets_selectors {
            assert!(
                sel.split_whitespace().any(|tok| tok == ".ygo-lore-box"),
                "SVG-miniature bullets-only rule `{sel}` must be scoped to .ygo-lore-box so it never misaligns .hover-effect-breakdown bullets"
            );
        }

        // Telemetry grid uses proportional tracks (giving RELEASE & FORMAT more room than POPULARITY & MENTIONS)
        // and atomic badges enforce white-space: nowrap so pills never wrap mid-label.
        let telemetry_grid_rule = rules
            .iter()
            .find(|(sel, _)| sel == ".hover-telemetry-grid")
            .expect(".hover-telemetry-grid rule must exist");
        let normalized_grid_cols: String = telemetry_grid_rule
            .1
            .split(';')
            .find(|decl| decl.trim_start().starts_with("grid-template-columns:"))
            .expect(".hover-telemetry-grid must declare grid-template-columns")
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        assert_eq!(
            normalized_grid_cols,
            "grid-template-columns:minmax(0,0.93fr)minmax(0,1.32fr)minmax(0,0.84fr)minmax(0,0.91fr)",
            ".hover-telemetry-grid must allocate wider proportional tracks to RELEASE and FORMAT"
        );
        for nowrap_badge in [
            ".card-hover-preview .hover-era-badge",
            ".card-hover-preview .hover-ban-badge",
            ".card-hover-preview .hover-staple-badge",
            ".card-hover-preview .hover-pop-badge",
            ".hover-recipe-badge",
        ] {
            let has_nowrap = rules
                .iter()
                .filter(|(sel, _)| !sel.starts_with("@media"))
                .any(|(sel, decls)| {
                    sel.split(',')
                        .any(|s| s.split_whitespace().eq(nowrap_badge.split_whitespace()))
                        && decls.lines().any(|l| l.trim() == "white-space: nowrap;")
                });
            assert!(
                has_nowrap,
                "{nowrap_badge} must declare white-space: nowrap"
            );
        }

        // Compact hover density media query (@media (max-height: 820px), (max-width: 1120px))
        let short_vh_media = rules
            .iter()
            .find(|(sel, _)| {
                sel.split_whitespace()
                    .eq("@media (max-height: 820px), (max-width: 1120px)".split_whitespace())
            })
            .expect("@media (max-height: 820px), (max-width: 1120px) density block must exist");
        let short_vh_inner = parse_top_level_css_rules(&short_vh_media.1);
        for required_sel in [
            ".card-hover-preview-stage",
            ".hover-preview-info-col",
            ".hover-effect-breakdown",
            ".hover-effect-breakdown .psct-block",
            ".hover-card-dossier",
            ".hover-recipe-row",
        ] {
            assert!(
                short_vh_inner
                    .iter()
                    .any(|(sel, _)| sel.split_whitespace().eq(required_sel.split_whitespace())),
                "@media (max-height: 820px), (max-width: 1120px) must tighten {required_sel}"
            );
        }

        let short_effect_rem = parse_rem_font_size(&short_vh_inner, ".hover-effect-breakdown");
        let short_recipe_rem = parse_rem_font_size(&short_vh_inner, ".hover-recipe-row");
        let short_pill_rem =
            parse_rem_font_size(&short_vh_inner, ".card-hover-preview .hover-role-tag");
        assert!(
            short_effect_rem >= 0.88,
            "short/narrow desktop .hover-effect-breakdown ({short_effect_rem}rem) must stay >= 0.88rem"
        );
        assert!(
            short_recipe_rem <= 0.70 && short_pill_rem <= 0.68,
            "short/narrow desktop dossier metadata must remain compact (recipe={short_recipe_rem}rem, pill={short_pill_rem}rem)"
        );
        assert!(
            short_effect_rem >= short_recipe_rem * 1.30
                && short_effect_rem >= short_pill_rem * 1.35,
            "short/narrow desktop .hover-effect-breakdown ({short_effect_rem}rem) must stay substantially larger than dossier metadata (recipe={short_recipe_rem}rem, pill={short_pill_rem}rem)"
        );

        let narrow_card_col = rules
            .iter()
            .filter(|(sel, _)| {
                sel.split_whitespace()
                    .eq("@media (max-width: 1120px)".split_whitespace())
            })
            .any(|(_, body)| {
                parse_top_level_css_rules(body).iter().any(|(sel, decls)| {
                    sel == ".card-hover-preview-stage"
                        && decls
                            .lines()
                            .any(|l| l.trim() == "--hover-card-col-w: clamp(185px, 29%, 235px);")
                })
            });
        assert!(
            narrow_card_col,
            "@media (max-width: 1120px) must scale --hover-card-col-w via clamp(185px, 29%, 235px)"
        );

        // Overflow-fit density tiers (`data-hover-fit="tight"` / `"ultra"` + `--hover-fit-scale`) & Extra/GY badge styling
        for required_top_sel in [
            ".card-hover-preview[data-hover-fit=\"tight\"] .hover-effect-breakdown",
            ".card-hover-preview[data-hover-fit=\"ultra\"] .hover-effect-breakdown",
            ".card-hover-preview[data-hover-fit=\"ultra\"] .card-hover-preview-stage",
            ".card-hover-preview[data-hover-fit=\"ultra\"] .hover-preview-card-col",
            ".hover-recipe-loc.loc-extra-gy",
        ] {
            let found_sel = rules
                .iter()
                .filter(|(sel, _)| !sel.starts_with("@media"))
                .any(|(sel, _)| {
                    sel.split(',')
                        .any(|s| s.split_whitespace().eq(required_top_sel.split_whitespace()))
                });
            assert!(
                found_sel,
                "styles.css must declare {required_top_sel} for overflow-free hover fitting and Extra/GY badges"
            );
        }

        // Mobile/compact suppression must remain intact
        let mobile_hide = rules
            .iter()
            .filter(|(sel, _)| sel.starts_with("@media"))
            .any(|(_, body)| {
                parse_top_level_css_rules(body).iter().any(|(sel, decls)| {
                    sel.split(',')
                        .any(|s| s.trim() == ".card-hover-preview.visible")
                        && decls
                            .lines()
                            .any(|l| l.trim() == "display: none !important;")
                })
            });
        assert!(
            mobile_hide,
            "mobile/compact media queries must suppress .card-hover-preview.visible"
        );
    }

    #[test]
    fn hover_preview_deduplicates_alias_callout_already_shown_in_identity_row() {
        use std::sync::OnceLock;
        static CARD_INDEX: OnceLock<CardIndex> = OnceLock::new();
        let index = CARD_INDEX.get_or_init(|| {
            let bin_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../web/public/data/cards-index.bin");
            let bytes = std::fs::read(&bin_path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", bin_path.display()));
            CardIndex::from_bincode_bytes(&bytes).expect("valid cards-index.bin")
        });
        // Cyber Dragon Core (#23893227) has conditional_alias = Cyber Dragon (#70095154)
        let core_card = index
            .get_card(23893227)
            .expect("Cyber Dragon Core (#23893227) in cards-index.bin");
        let bundle = resolve_cached_hover_bundle(core_card, index);
        assert!(
            bundle
                .gist
                .callouts
                .iter()
                .any(|c| matches!(c, RulingCallout::ConditionalAlias { target_id } if *target_id != 0)),
            "Cyber Dragon Core raw gist.callouts must retain ConditionalAlias for oracle/API integrity"
        );

        let ctx = HoverDossierContext::new(core_card, &bundle, index);
        assert!(
            ctx.cond_alias_target_name.is_some(),
            "Cyber Dragon Core must display its Field/GY alias in the Identity section"
        );
        let visible_callouts: Vec<RulingCallout> = bundle
            .gist
            .callouts
            .iter()
            .copied()
            .filter(|&c| {
                crate::components::card_dossier::is_callout_visible_in_ui(
                    c,
                    ctx.alias_target_name.is_some(),
                    ctx.cond_alias_target_name.is_some(),
                )
            })
            .collect();
        assert!(
            !visible_callouts
                .iter()
                .any(|c| matches!(c, RulingCallout::ConditionalAlias { .. })),
            "Hover preview Rulings section must not duplicate Cyber Dragon Core's Field/GY alias callout: {visible_callouts:?}"
        );

        // VDOM render verification: Identity note appears, Rulings does not duplicate conditional-alias
        #[derive(Props, Clone)]
        struct HoverAliasHarnessProps {
            card: CardData,
            index: &'static CardIndex,
        }
        impl PartialEq for HoverAliasHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                self.card.id == other.card.id
            }
        }
        #[component]
        fn HoverAliasHarness(props: HoverAliasHarnessProps) -> Element {
            let bundle = resolve_cached_hover_bundle(&props.card, props.index);
            let ctx = HoverDossierContext::new(&props.card, &bundle, props.index);
            let secs = [
                HoverDossierSection::Ledger,
                HoverDossierSection::Roles,
                HoverDossierSection::Rulings,
            ];
            render_hover_dossier_subset(&ctx, &secs, true)
        }
        let mut vdom = VirtualDom::new_with_props(
            HoverAliasHarness,
            HoverAliasHarnessProps {
                card: core_card.clone(),
                index,
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        assert!(
            !dom.find_by_class(0, "identity-cond-alias").is_empty(),
            "Cyber Dragon Core hover preview must render .identity-cond-alias in Identity"
        );
        assert!(
            dom.find_by_attr(0, "data-ruling-callout", Some("conditional-alias"))
                .is_empty(),
            "Cyber Dragon Core hover preview must not duplicate conditional-alias in Rulings"
        );
    }
}
