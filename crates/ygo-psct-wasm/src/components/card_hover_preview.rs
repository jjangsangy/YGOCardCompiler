use crate::bridge::{
    clear_hover_target_tracking, compute_hover_placement_from_dom, HoverPlacement,
};
use crate::components::card_svg::CardSvgView;
use crate::components::{
    describe_frame_tag_and_slug, resolve_card_art_url_from_ptr, ActiveRequirementQuery,
};
use dioxus::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::types::{CardData, CardDocument, ConjunctionKind};

thread_local! {
    static HOVER_COMPILED_CACHE: RefCell<HashMap<(u32, usize), Rc<CardDocument>>> =
        RefCell::new(HashMap::with_capacity(64));
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoveredCardState {
    pub card_id: u32,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub placement: &'static str,
    pub vertical_align: &'static str,
}

/// Computes viewport-clamped floating preview placement relative to an anchor bounding box
/// `(anchor_left, anchor_top, anchor_right, anchor_bottom)` and viewport `(vw, vh)`.
pub fn compute_viewport_hover_box(
    anchor_left: f64,
    anchor_top: f64,
    anchor_right: f64,
    anchor_bottom: f64,
    vw: f64,
    vh: f64,
    client_x: f64,
) -> Option<HoverPlacement> {
    let rect_w = anchor_right - anchor_left;
    let rect_h = anchor_bottom - anchor_top;
    if rect_w <= 0.0 || rect_h <= 0.0 || vw <= 0.0 || vh <= 0.0 {
        return None;
    }

    let margin = 12.0;
    let gap = 14.0;
    let stage_pad = 12.0;
    let card_aspect = 813.0 / 1185.0;

    let max_avail_h = (vh - margin * 2.0).max(200.0);
    let target_h = max_avail_h.min(484.0);
    let mut svg_h = (target_h - stage_pad).max(160.0);
    let mut svg_w = (svg_h * card_aspect).round();
    let mut pw = svg_w + stage_pad;
    let mut ph = svg_h + stage_pad;

    if pw > vw - margin * 2.0 {
        pw = (vw - margin * 2.0).max(150.0);
        svg_w = (pw - stage_pad).max(138.0);
        svg_h = (svg_w / card_aspect).round();
        ph = svg_h + stage_pad;
    }

    let space_right = vw - anchor_right - gap - margin;
    let space_left = anchor_left - gap - margin;
    let (placement, raw_left) = if space_right >= pw {
        ("right", (anchor_right + gap).round())
    } else if space_left >= pw {
        ("left", (anchor_left - gap - pw).round())
    } else {
        let ref_x = if client_x > 0.0 {
            client_x
        } else {
            (anchor_left + rect_w * 0.5).round()
        };
        let cursor_right = vw - ref_x - 18.0 - margin;
        let cursor_left = ref_x - 18.0 - margin;
        if cursor_right >= cursor_left {
            (
                "right",
                (ref_x + 18.0)
                    .clamp(margin, (vw - margin - pw).max(margin))
                    .round(),
            )
        } else {
            (
                "left",
                (ref_x - 18.0 - pw)
                    .clamp(margin, (vw - margin - pw).max(margin))
                    .round(),
            )
        }
    };

    let max_left = (vw - margin - pw).max(margin);
    let left = raw_left.clamp(margin, max_left);

    let ideal_top = anchor_top + (rect_h - ph) * 0.5;
    let min_top = margin;
    let max_top = (vh - margin - ph).max(margin);
    let (top, vertical_align) = if ideal_top <= min_top + 4.0 {
        (min_top, "top")
    } else if ideal_top >= max_top - 4.0 {
        (max_top, "bottom")
    } else {
        (ideal_top.round().clamp(min_top, max_top), "center")
    };

    Some(HoverPlacement {
        left,
        top,
        width: pw,
        height: ph,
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
    let Some(placement) = compute_hover_placement_from_dom(card_id, client_x, client_y) else {
        return;
    };
    let next = HoveredCardState {
        card_id,
        left: placement.left,
        top: placement.top,
        width: placement.width,
        height: placement.height,
        placement: placement.placement,
        vertical_align: placement.vertical_align,
    };
    if let Some(cur) = *hovered_card.peek() {
        if cur.card_id == next.card_id
            && cur.placement == next.placement
            && (cur.left - next.left).abs() < 1.0
            && (cur.top - next.top).abs() < 1.0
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

fn resolve_cached_hover_document(card: &CardData, index: &CardIndex) -> Rc<CardDocument> {
    let key = (card.id, index.cards().len());
    HOVER_COMPILED_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(doc) = map.get(&key) {
            return Rc::clone(doc);
        }
        if map.len() >= 96 {
            map.clear();
        }
        let compiled = Rc::new(compile_card(card, Some(index)));
        map.insert(key, Rc::clone(&compiled));
        compiled
    })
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

    let active_hover = hovered_card();
    let idx_rc = card_index();

    if let Some(state) = active_hover {
        if let Some(card) = idx_rc.get_card(state.card_id) {
            let compiled_doc = resolve_cached_hover_document(card, &idx_rc);
            let hover_art_url = resolve_card_art_url_from_ptr(card.id, card.art);
            let (_frame_tag, frame_slug) = describe_frame_tag_and_slug(card.card_type.bits());
            let pos_style = format!(
                "left: {:.1}px; top: {:.1}px; width: {:.1}px; height: {:.1}px;",
                state.left, state.top, state.width, state.height
            );

            return rsx! {
                div {
                    id: "card-hover-preview",
                    class: "card-hover-preview visible",
                    role: "tooltip",
                    "aria-hidden": "false",
                    "data-hover-visible": "true",
                    "data-hover-card-id": "{card.id}",
                    "data-frame-theme": "{frame_slug}",
                    "data-placement": "{state.placement}",
                    "data-vertical-align": "{state.vertical_align}",
                    style: "{pos_style}",
                    div {
                        class: "card-hover-preview-stage",
                        "data-frame-theme": "{frame_slug}",
                        div {
                            class: "card-hover-svg-container",
                            CardSvgView {
                                card: card.clone(),
                                document: compiled_doc,
                                visual_steps: Rc::from([]),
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
                    }
                }
            };
        }
    }

    rsx! {
        div {
            id: "card-hover-preview",
            class: "card-hover-preview",
            role: "tooltip",
            "aria-hidden": "true",
            "data-hover-visible": "false",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_viewport_hover_box_flips_and_clamps_within_all_viewport_edges() {
        let vw = 1280.0;
        let vh = 800.0;

        // 1. Left-side tile -> places preview on the right
        let left_tile = compute_viewport_hover_box(40.0, 220.0, 220.0, 420.0, vw, vh, 120.0)
            .expect("valid placement");
        assert_eq!(left_tile.placement, "right");
        assert!(left_tile.left >= 220.0 + 14.0);
        assert!(left_tile.left + left_tile.width <= vw - 12.0);
        assert!(left_tile.top >= 12.0);
        assert!(left_tile.top + left_tile.height <= vh - 12.0);

        // 2. Right-edge tile -> flips preview to the left so it never clips off-screen
        let right_tile = compute_viewport_hover_box(1040.0, 220.0, 1230.0, 420.0, vw, vh, 1120.0)
            .expect("valid placement");
        assert_eq!(right_tile.placement, "left");
        assert!(right_tile.left >= 12.0);
        assert!(right_tile.left + right_tile.width <= 1040.0 - 14.0);

        // 3. Top-edge tile -> clamps to top margin (12px)
        let top_tile = compute_viewport_hover_box(300.0, 8.0, 480.0, 160.0, vw, vh, 390.0)
            .expect("valid placement");
        assert_eq!(top_tile.vertical_align, "top");
        assert_eq!(top_tile.top, 12.0);
        assert!(top_tile.top + top_tile.height <= vh - 12.0);

        // 4. Bottom-edge tile -> clamps to bottom margin (vh - 12px - height)
        let bottom_tile = compute_viewport_hover_box(300.0, 660.0, 480.0, 790.0, vw, vh, 390.0)
            .expect("valid placement");
        assert_eq!(bottom_tile.vertical_align, "bottom");
        assert!((bottom_tile.top + bottom_tile.height - (vh - 12.0)).abs() <= 1.0);
        assert!(bottom_tile.top >= 12.0);

        // 5. Short viewport (vh = 420) -> scales down proportionally while preserving card aspect ratio
        let short_vp = compute_viewport_hover_box(80.0, 60.0, 240.0, 220.0, 900.0, 420.0, 150.0)
            .expect("valid placement");
        assert!(short_vp.top >= 12.0);
        assert!(short_vp.top + short_vp.height <= 420.0 - 12.0);
        let svg_ratio = (short_vp.width - 12.0) / (short_vp.height - 12.0);
        assert!((svg_ratio - (813.0 / 1185.0)).abs() < 0.02);
    }
}
