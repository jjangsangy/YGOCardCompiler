use crate::bridge::resolve_cached_artwork_url;
use crate::components::duel_board::{CachedBoardMeta, PassiveBulletSelection};
use crate::components::psct_inspector::{
    compute_default_passive_span, index_blocks_with_offset, PsctBlocksView,
};
use crate::components::{resolve_card_placeholder_url, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::svg_card::{
    compute_card_svg_layout, TITLE_FONT_SIZE_PX, TITLE_HORIZONTAL_SCALE,
};
use ygo_psct_core::types::{Block, CardData, CardDocument, ConjunctionKind, LinkMarkers, Span};
use ygo_psct_core::visualizer::VisualStep;

/// Maximum allowed font-size difference (in SVG `viewBox` px) between the Pendulum Effect box
/// and Monster Lore box on dual-box Pendulum cards so intra-card typography stays cohesive.
pub(crate) const MAX_PENDULUM_LORE_FONT_DELTA_PX: f32 = 1.5;

/// Clamps the larger lore box's font size within `MAX_PENDULUM_LORE_FONT_DELTA_PX` of the smaller box.
#[inline]
pub(crate) fn couple_pendulum_and_monster_lore_px(pend_px: f32, monster_px: f32) -> (f32, f32) {
    let lo = pend_px.min(monster_px);
    let cap = lo + MAX_PENDULUM_LORE_FONT_DELTA_PX;
    (pend_px.min(cap), monster_px.min(cap))
}

/// CSS letter-spacing applied to `.ygo-lore-box` (`-0.03em`) and `.ygo-normal-flavor-lore`
/// (`0.010em`), mirrored in line-fit estimates.
const LORE_LETTER_SPACING_EM: f32 = -0.03;
const FLAVOR_LETTER_SPACING_EM: f32 = 0.010;

/// Effective glyph advance in `em` units: Spectral 500 Normal advance plus `.ygo-lore-box`
/// letter-spacing.
#[inline]
#[allow(clippy::approx_constant)] // 0.318em is a measured glyph advance, not 1/π.
fn spectral_char_em(ch: char) -> f32 {
    let advance = match ch {
        'W' => 0.995,
        'M' => 0.968,
        'm' => 0.870,
        'H' | 'U' => 0.816,
        '@' => 0.812,
        'N' | 'O' | 'Q' => 0.803,
        'D' => 0.781,
        'G' => 0.765,
        '%' => 0.760,
        'A' => 0.756,
        'X' => 0.749,
        'V' => 0.746,
        'K' => 0.732,
        'Y' => 0.727,
        'C' => 0.722,
        '&' => 0.712,
        'T' => 0.680,
        'R' => 0.677,
        'B' => 0.669,
        'E' | 'Z' => 0.659,
        'P' => 0.649,
        'L' => 0.636,
        'F' => 0.618,
        'h' | 'n' => 0.590,
        'p' => 0.572,
        'k' => 0.569,
        'u' => 0.568,
        'b' | 'd' => 0.565,
        'q' => 0.563,
        'g' => 0.545,
        'o' => 0.542,
        'S' => 0.541,
        '0'..='9' | '#' | '$' | '+' | '<' | '=' | '>' | '^' | '~' => 0.514,
        'x' => 0.509,
        'a' => 0.495,
        'e' | 'z' => 0.487,
        'c' => 0.480,
        'v' | 'y' | '?' => 0.479,
        '"' => 0.450,
        's' => 0.433,
        'r' => 0.404,
        'J' => 0.400,
        'I' => 0.395,
        '-' => 0.374,
        't' => 0.362,
        '*' => 0.361,
        'f' => 0.349,
        'i' | 'j' => 0.318,
        'l' => 0.301,
        '`' => 0.270,
        '!' | ',' | '.' | ':' | ';' => 0.254,
        '(' | ')' | '[' | ']' | '{' | '}' => 0.253,
        ' ' | '\'' | '/' | '\\' | '|' => 0.250,
        '_' => 0.500,
        _ if ch.is_ascii() => 0.500,
        // OCG circled effect numbers ①..⑩, bullet marker ●, and non-ASCII symbols
        _ => 1.000,
    };
    advance + LORE_LETTER_SPACING_EM
}

/// Effective glyph advance in `em` units: Spectral 600 Italic advance plus
/// `.ygo-normal-flavor-lore` letter-spacing.
#[inline]
fn spectral_italic_char_em(ch: char) -> f32 {
    let advance = match ch {
        'W' => 0.950,
        'M' => 0.930,
        'm' => 0.803,
        '@' => 0.798,
        'H' | 'O' | 'Q' => 0.772,
        '&' => 0.771,
        'U' => 0.768,
        'N' => 0.765,
        '%' => 0.753,
        'D' => 0.743,
        'G' => 0.718,
        'A' => 0.717,
        'K' => 0.715,
        'X' => 0.710,
        'V' => 0.693,
        'Y' => 0.684,
        'w' => 0.673,
        'R' => 0.667,
        'C' => 0.666,
        'B' => 0.648,
        'T' => 0.641,
        'P' => 0.632,
        'E' => 0.622,
        'Z' => 0.613,
        'F' => 0.602,
        'L' => 0.586,
        'n' => 0.553,
        '0'..='9' | '#' | '$' | '+' | '<' | '=' | '>' | '^' | 'u' | '~' => 0.543,
        'h' => 0.541,
        'd' => 0.536,
        'a' => 0.531,
        'S' | 'p' => 0.525,
        'b' | 'o' => 0.508,
        'q' => 0.504,
        'k' => 0.502,
        '_' => 0.500,
        'x' => 0.474,
        'g' => 0.462,
        'y' => 0.460,
        'v' => 0.457,
        '"' => 0.441,
        'e' => 0.440,
        'c' => 0.436,
        'z' => 0.430,
        '?' => 0.399,
        'J' => 0.384,
        'I' => 0.374,
        's' => 0.373,
        'r' => 0.371,
        '*' => 0.365,
        '-' => 0.353,
        't' => 0.335,
        '\\' => 0.328,
        'f' => 0.327,
        'i' => 0.297,
        'j' => 0.291,
        '/' => 0.284,
        'l' => 0.279,
        '(' | ')' | '[' | ']' | '`' | '{' | '}' => 0.265,
        '!' => 0.253,
        '\'' | '|' => 0.250,
        ',' | '.' | ':' | ';' => 0.247,
        ' ' => 0.243,
        _ if ch.is_ascii() => 0.500,
        _ => 1.000,
    };
    advance + FLAVOR_LETTER_SPACING_EM
}

#[inline]
fn lore_line_height_for_px(px: f32) -> f32 {
    if px >= 22.0 {
        1.18
    } else if px >= 19.5 {
        1.15
    } else if px >= 17.0 {
        1.13
    } else if px >= 14.5 {
        1.10
    } else {
        1.08
    }
}

/// Zero-allocation greedy word-wrap line counter over borrowed slices of `raw_text`.
fn count_wrapped_lines_iter<'a, I>(
    segments: I,
    prefix_em: f32,
    max_line_px: f32,
    char_px_scale: f32,
    char_em_fn: fn(char) -> f32,
) -> f32
where
    I: IntoIterator<Item = &'a str>,
{
    let space_px = char_em_fn(' ') * char_px_scale;
    let mut line_px = prefix_em * char_px_scale;
    let mut has_word = line_px > 0.0;
    let mut total_lines = 0u32;
    let mut saw_any_text = false;

    for seg in segments {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        for (line_idx, phys_line) in trimmed.lines().enumerate() {
            let pl = phys_line.trim();
            if pl.is_empty() {
                continue;
            }
            if line_idx > 0 {
                total_lines += 1;
                line_px = 0.0;
                has_word = false;
            }
            saw_any_text = true;
            for word in pl.split_whitespace() {
                let word_px = word
                    .chars()
                    .map(|ch| char_em_fn(ch) * char_px_scale)
                    .sum::<f32>()
                    + 0.08;
                if has_word && line_px + space_px + word_px > max_line_px {
                    total_lines += 1;
                    line_px = word_px;
                } else {
                    if has_word {
                        line_px += space_px;
                    }
                    line_px += word_px;
                    has_word = true;
                }
                while line_px > max_line_px {
                    total_lines += 1;
                    line_px -= max_line_px;
                }
            }
        }
    }

    if saw_any_text {
        (total_lines + 1) as f32
    } else {
        0.0
    }
}

/// Estimates the rendered height (in SVG `viewBox` user units) of `blocks` at `(px, lh)`.
pub(crate) fn estimate_lore_blocks_height(
    blocks: &[Block],
    raw_text: &str,
    box_w: f32,
    px: f32,
    lh: f32,
) -> f32 {
    let usable_w = (box_w - 8.5).max(120.0);
    let bullet_usable_w = (usable_w - 8.0).max(100.0);
    let matrix_scale = px * 1.005;
    let italic_scale = px * 0.995;

    let mut total_lines = 0.0f32;
    let mut total_margins = 0.0f32;
    let mut rendered_blocks = 0u32;

    for block in blocks {
        match block {
            Block::HeaderMarker { .. } | Block::TriviaGap { .. } => continue,
            Block::FlavorOrReminder { span, .. } => {
                let lines = count_wrapped_lines_iter(
                    std::iter::once(span.slice(raw_text)),
                    0.0,
                    usable_w,
                    italic_scale,
                    spectral_italic_char_em,
                );
                if lines > 0.0 {
                    total_lines += lines;
                    rendered_blocks += 1;
                }
            }
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                rendered_blocks += 1;
                if bullets.is_empty() {
                    let segs = sentences
                        .iter()
                        .chain(trailing_sentences.iter())
                        .map(|s| s.span.slice(raw_text));
                    total_lines += count_wrapped_lines_iter(
                        segs,
                        1.25,
                        usable_w,
                        matrix_scale,
                        spectral_char_em,
                    )
                    .max(1.0);
                } else if sentences.is_empty() {
                    // `.psct-effect-bullets-only` keeps the first bullet inline immediately after `①`: `① ● ...`
                    for (b_idx, bullet) in bullets.iter().enumerate() {
                        let b_segs = std::iter::once(bullet.span.slice(raw_text)).chain(
                            bullet
                                .trailing_sentences
                                .iter()
                                .map(|s| s.span.slice(raw_text)),
                        );
                        if b_idx == 0 {
                            total_lines += count_wrapped_lines_iter(
                                b_segs,
                                2.40,
                                usable_w,
                                matrix_scale,
                                spectral_char_em,
                            )
                            .max(1.0);
                        } else {
                            total_lines += count_wrapped_lines_iter(
                                b_segs,
                                1.15,
                                bullet_usable_w,
                                matrix_scale,
                                spectral_char_em,
                            )
                            .max(1.0);
                            total_margins += 1.0;
                        }
                    }
                    if !trailing_sentences.is_empty() {
                        let trail_segs = trailing_sentences.iter().map(|s| s.span.slice(raw_text));
                        total_lines += count_wrapped_lines_iter(
                            trail_segs,
                            0.0,
                            usable_w,
                            matrix_scale,
                            spectral_char_em,
                        )
                        .max(1.0);
                    }
                } else {
                    let lead_segs = sentences.iter().map(|s| s.span.slice(raw_text));
                    total_lines += count_wrapped_lines_iter(
                        lead_segs,
                        1.25,
                        usable_w,
                        matrix_scale,
                        spectral_char_em,
                    )
                    .max(1.0);
                    total_margins += 2.0;
                    for (b_idx, bullet) in bullets.iter().enumerate() {
                        let b_segs = std::iter::once(bullet.span.slice(raw_text)).chain(
                            bullet
                                .trailing_sentences
                                .iter()
                                .map(|s| s.span.slice(raw_text)),
                        );
                        total_lines += count_wrapped_lines_iter(
                            b_segs,
                            1.15,
                            bullet_usable_w,
                            matrix_scale,
                            spectral_char_em,
                        )
                        .max(1.0);
                        if b_idx + 1 < bullets.len() {
                            total_margins += 1.0;
                        }
                    }
                    if !trailing_sentences.is_empty() {
                        let trail_segs = trailing_sentences.iter().map(|s| s.span.slice(raw_text));
                        total_lines += count_wrapped_lines_iter(
                            trail_segs,
                            0.0,
                            usable_w,
                            matrix_scale,
                            spectral_char_em,
                        )
                        .max(1.0);
                    }
                }
            }
            _ => {
                let lines = count_wrapped_lines_iter(
                    std::iter::once(block.span().slice(raw_text)),
                    0.0,
                    usable_w,
                    matrix_scale,
                    spectral_char_em,
                );
                if lines > 0.0 {
                    total_lines += lines;
                    rendered_blocks += 1;
                }
            }
        }
    }

    if rendered_blocks > 1 {
        total_margins += (rendered_blocks - 1) as f32 * 1.5;
    }

    total_lines * (px * lh) + total_margins
}

/// Computes uniform `(font_size_px, line_height)` so all blocks inside `box_w × box_h`
/// render at one identical prose font size and fit completely without clipping above `ATK/DEF`.
pub(crate) fn fit_lore_box_typography(
    blocks: &[Block],
    raw_text: &str,
    box_w: f32,
    box_h: f32,
    initial_px: f32,
    min_px: f32,
) -> (f32, f32) {
    let usable_h = (box_h - 4.0).max(36.0);
    let floor_px = min_px.max(9.5);
    let mut px = initial_px.max(floor_px);

    loop {
        let lh = lore_line_height_for_px(px);
        let est_h = estimate_lore_blocks_height(blocks, raw_text, box_w, px, lh);
        if est_h <= usable_h || px <= floor_px {
            return (px, lh);
        }
        px = (px - 0.25).max(floor_px);
    }
}

#[component]
pub fn CardSvgView(
    card: CardData,
    document: Rc<CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    art_url: Option<String>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    on_toggle_link_marker: EventHandler<LinkMarkers>,
    #[props(default)] active_effect_span: Option<Signal<Option<Span>>>,
    #[props(default)] timing_guide_open: Option<Signal<bool>>,
    #[props(default)] board_meta: Option<Rc<CachedBoardMeta>>,
    #[props(default)] branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    #[props(default)] active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
    #[props(default = "")] svg_id_prefix: &'static str,
    #[props(default = false)] is_hover_preview: bool,
) -> Element {
    let layout = compute_card_svg_layout(&card);
    let style = layout.frame;
    let art = layout.artwork;
    let lb = layout.lore_box;

    let clip_id = format!("{svg_id_prefix}art-clip-{}", card.id);
    let clip_url = format!("url(#{svg_id_prefix}art-clip-{})", card.id);
    let title_clip_id = format!("{svg_id_prefix}title-clip-{}", card.id);
    let title_clip_url = format!("url(#{svg_id_prefix}title-clip-{})", card.id);
    let shimmer_grad_id = format!("{svg_id_prefix}art-shimmer-grad-{}", card.id);
    let shimmer_grad_url = format!("url(#{svg_id_prefix}art-shimmer-grad-{})", card.id);
    let frame_grad_id = format!(
        "{svg_id_prefix}frame-fallback-grad-{}-{}",
        style.frame_variant, card.id
    );
    let frame_grad_url = format!("url(#{frame_grad_id})");

    let (pend_indexed, monster_indexed) = if is_hover_preview {
        (Vec::new(), Vec::new())
    } else {
        let mut step_cursor = 0usize;
        let p = index_blocks_with_offset(&document.pendulum_blocks, &mut step_cursor);
        let m = index_blocks_with_offset(&document.monster_blocks, &mut step_cursor);
        (p, m)
    };
    let default_passive_span = if is_hover_preview {
        None
    } else {
        compute_default_passive_span(&pend_indexed, &monster_indexed, &visual_steps)
    };

    let title_scale_x = TITLE_HORIZONTAL_SCALE * layout.title_scale_x;
    let title_transform = format!("translate(60 0) scale({title_scale_x:.4} 1) translate(-60 0)");

    let resolved_art_url = art_url.filter(|_| card.id > 0 && card.id != 99999999);
    let data_art_url = resolved_art_url.as_deref().unwrap_or("");
    let placeholder_url = resolve_card_placeholder_url(card.id, card.card_type.bits());
    let cached_art_url = resolve_cached_artwork_url(data_art_url);
    let (initial_art_href, loaded_art_url, loaded_card_id, initial_art_state) =
        if let Some(cached) = cached_art_url {
            (cached, data_art_url, format!("{}", card.id), "loaded")
        } else if data_art_url.is_empty() {
            (placeholder_url.clone(), "", String::new(), "placeholder")
        } else {
            (placeholder_url.clone(), "", String::new(), "loading")
        };

    let art_loading_cx = art.x + art.width / 2;
    let art_loading_cy = if style.is_pendulum {
        art.y + 262
    } else {
        art.center_y
    };
    // In alixsep/yugilife Series-10 color-presets.json, only non-pendulum Xyz has a black bottom frame
    // requiring white footer text; all other frames have light/medium bottom borders with dark ink.
    let footer_text_hex = if style.is_xyz && !style.is_pendulum {
        "#F1F5F9"
    } else {
        "#140E12"
    };

    // Lore box foreignObject coordinates (matching yugilife Series-10 template.json,
    // with clean vertical margins below [Race/Type] header at y=912 and above ATK/DEF line at y=1078)
    let lore_fo_y = if layout.monster_type_line.is_some() {
        917
    } else {
        892
    };
    let lore_fo_h = if layout.footer_stat_line.is_some() {
        158
    } else if layout.monster_type_line.is_some() {
        192
    } else {
        218
    };
    let lore_div_cls = if style.is_normal_monster {
        "ygo-lore-box ygo-normal-flavor-lore"
    } else {
        "ygo-lore-box"
    };
    // Authentic Series-10 lore typography inside the 689px SVG lore box (`813x1185` viewBox):
    // short Normal/Effect texts sit cleanly below the 23.5px `[Race/Type]` header at 22.5px–24.0px,
    // while medium and dense multi-effect cards scale smoothly down to fit 100% of their text
    // above the `ATK/DEF` footer line (`scrollHeight <= clientHeight`) with uniform intra-box prose size.
    let _ = lb;
    let max_lore_px = if style.is_normal_monster { 24.5 } else { 22.5 };
    let lore_min_px = 11.0;
    let (raw_mon_px, _) = fit_lore_box_typography(
        &document.monster_blocks,
        &document.raw_text,
        689.0,
        lore_fo_h as f32,
        max_lore_px,
        lore_min_px,
    );
    let max_pend_px = 21.0;
    let pend_min_px = 10.5;
    let (raw_pend_px, _) = fit_lore_box_typography(
        &document.pendulum_blocks,
        &document.raw_text,
        563.0,
        115.0,
        max_pend_px,
        pend_min_px,
    );
    let (pend_px, formatted_px) = if style.is_pendulum
        && !document.pendulum_blocks.is_empty()
        && !document.monster_blocks.is_empty()
    {
        couple_pendulum_and_monster_lore_px(raw_pend_px, raw_mon_px)
    } else {
        (raw_pend_px, raw_mon_px)
    };
    let formatted_lh = lore_line_height_for_px(formatted_px);
    let pend_lh = lore_line_height_for_px(pend_px);
    let lore_inline_style = format!(
        "font-size: {:.2}px; line-height: {:.2};",
        formatted_px, formatted_lh
    );
    let pend_inline_style = format!("font-size: {:.2}px; line-height: {:.2};", pend_px, pend_lh);
    let art_preserve_aspect_ratio = if style.is_pendulum {
        "xMidYMin slice"
    } else {
        "xMidYMid slice"
    };
    let svg_cls = if is_hover_preview {
        "ygo-svg-card ygo-hover-svg-card"
    } else {
        "ygo-svg-card"
    };
    let art_priority = if is_hover_preview { "hover" } else { "hero" };

    rsx! {
        svg {
            xmlns: "http://www.w3.org/2000/svg",
            view_box: "0 0 813 1185",
            width: "100%",
            height: "100%",
            class: "{svg_cls}",
            "data-card-id": "{card.id}",
            "data-passcode": "{layout.passcode_str}",
            "data-frame-generator": "yugilife-series-10",
            "data-frame-variant": "{style.frame_variant}",
            "data-yugilife-preset": "{style.yugilife_frame_preset}",
            "data-artwork-state": "{initial_art_state}",

            defs {
                clipPath {
                    id: "{clip_id}",
                    if style.is_pendulum {
                        rect {
                            x: "{art.x}",
                            y: "{art.y}",
                            width: "{art.width}",
                            height: "525",
                        }
                        rect {
                            x: "121",
                            y: "746",
                            width: "571",
                            height: "119",
                        }
                    } else {
                        rect {
                            x: "{art.x}",
                            y: "{art.y}",
                            width: "{art.width}",
                            height: "{art.height}",
                        }
                    }
                }
                clipPath {
                    id: "{title_clip_id}",
                    rect {
                        x: "54",
                        y: "48",
                        width: "618",
                        height: "86",
                    }
                }
                linearGradient {
                    id: "{shimmer_grad_id}",
                    x1: "0%",
                    y1: "0%",
                    x2: "100%",
                    y2: "22%",
                    stop {
                        offset: "0%",
                        "stop-color": "#0F172A",
                        "stop-opacity": "0.0",
                    }
                    stop {
                        offset: "36%",
                        "stop-color": "#94A3B8",
                        "stop-opacity": "0.16",
                    }
                    stop {
                        offset: "50%",
                        "stop-color": "#F8FAFC",
                        "stop-opacity": "0.38",
                    }
                    stop {
                        offset: "64%",
                        "stop-color": "#94A3B8",
                        "stop-opacity": "0.16",
                    }
                    stop {
                        offset: "100%",
                        "stop-color": "#0F172A",
                        "stop-opacity": "0.0",
                    }
                }
                linearGradient {
                    id: "{frame_grad_id}",
                    x1: "0%",
                    y1: "0%",
                    x2: "0%",
                    y2: "100%",
                    if style.is_pendulum {
                        stop {
                            offset: "0%",
                            "stop-color": "{style.primary_hex}",
                        }
                        stop {
                            offset: "52%",
                            "stop-color": "{style.primary_hex}",
                        }
                        stop {
                            offset: "64%",
                            "stop-color": "{style.secondary_hex}",
                        }
                        stop {
                            offset: "100%",
                            "stop-color": "{style.secondary_hex}",
                        }
                    } else {
                        stop {
                            offset: "0%",
                            "stop-color": "{style.marble_highlight_hex}",
                        }
                        stop {
                            offset: "45%",
                            "stop-color": "{style.primary_hex}",
                        }
                        stop {
                            offset: "100%",
                            "stop-color": "{style.secondary_hex}",
                        }
                    }
                }
            }

            // 1. Instant Series-10 vector frame backdrop behind the WebP template so cold loads
            //    and first-visit frame switches never expose a transparent void or unreadable ink.
            g {
                class: "ygo-frame-fallback",
                "aria-hidden": "true",
                rect {
                    x: "0",
                    y: "0",
                    width: "813",
                    height: "1185",
                    fill: "{style.border_hex}",
                }
                rect {
                    x: "28",
                    y: "28",
                    width: "757",
                    height: "1129",
                    fill: "{frame_grad_url}",
                }
                rect {
                    x: "44",
                    y: "46",
                    width: "725",
                    height: "94",
                    rx: "4",
                    fill: "{style.primary_hex}",
                    stroke: "rgba(0, 0, 0, 0.32)",
                    "stroke-width": "3",
                }
                rect {
                    x: "{art.x - 6}",
                    y: "{art.y - 6}",
                    width: "{art.width + 12}",
                    height: "{art.height + 12}",
                    fill: "#141824",
                }
                rect {
                    x: "48",
                    y: "878",
                    width: "717",
                    height: "236",
                    fill: "{style.lore_bg_hex}",
                    stroke: "{style.marble_shadow_hex}",
                    "stroke-width": "3",
                }
            }

            // 1b. Authentic alixsep/yugilife Series-10 Card Frame Template (`813x1185`), keyed by
            //     asset URL so switching frame types remounts `<image>` instead of retaining the
            //     previous card's decoded frame bitmap while the new WebP downloads.
            for frame_href in [style.frame_asset_url] {
                image {
                    key: "frame-{frame_href}",
                    class: "ygo-frame-template-image",
                    href: "{frame_href}",
                    x: "0",
                    y: "0",
                    width: "813",
                    height: "1185",
                    "preserveAspectRatio": "none",
                }
            }

            // 2. Authentic Series-10 Attribute / Spell / Trap Sphere Orb (`x=678, y=55, width=76, height=76`)
            for orb_href in [layout.orb.orb_asset_url] {
                image {
                    key: "orb-{orb_href}",
                    class: "ygo-attribute-orb-image",
                    "data-attribute": "{layout.orb.label}",
                    href: "{orb_href}",
                    x: "678",
                    y: "55",
                    width: "76",
                    height: "76",
                }
            }

            // 3. Series-10 Small Caps Title Typography (`x=60..664, y=54..133`)
            g {
                "clip-path": "{title_clip_url}",
                text {
                    class: "ygo-card-title-text",
                    x: "60",
                    y: "115.5",
                    "transform": "{title_transform}",
                    "font-family": "'YGOCardTitle', 'Noto Serif', 'Palatino', 'Palatino Linotype', Georgia, serif",
                    "font-size": "{TITLE_FONT_SIZE_PX}",
                    "font-weight": "500",
                    fill: "{style.title_hex}",
                    stroke: "none",
                    "stroke-width": "0",
                    "paint-order": "stroke",
                    "{card.name}"
                }
            }

            // 4. Sub-Header: Authentic `[Spell Card]` / `[Trap Card   ]` Outlined Bracket + Property Icon OR Level/Rank Stars
            if let Some(bracket) = layout.spell_trap_bracket {
                {
                    let prop_name = bracket.property_name.unwrap_or("Normal");
                    rsx! {
                        g {
                            class: "ygo-spell-trap-bracket",
                            "data-property": "{layout.spell_trap_property.unwrap_or(\"\")}",
                            "data-property-name": "{prop_name}",
                            for bracket_href in [bracket.bracket_asset_url] {
                                image {
                                    key: "bracket-{bracket_href}",
                                    class: "ygo-bracket-strip-image",
                                    href: "{bracket_href}",
                                    x: "400",
                                    y: "140",
                                    width: "348",
                                    height: "56",
                                }
                            }
                            if let Some(icon_url) = bracket.property_icon_asset_url {
                                for icon_href in [icon_url] {
                                    image {
                                        key: "prop-icon-{icon_href}",
                                        class: "ygo-property-badge",
                                        "data-property-name": "{prop_name}",
                                        href: "{icon_href}",
                                        x: "667",
                                        y: "148",
                                        width: "44",
                                        height: "44",
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                for star in layout.stars {
                    image {
                        key: "star-{star.star_asset_url}-{star.index}",
                        class: "ygo-star-orb-image",
                        "data-star-index": "{star.index}",
                        href: "{star.star_asset_url}",
                        x: "{star.cx - 22}",
                        y: "{star.cy - 22}",
                        width: "44",
                        height: "44",
                    }
                }
            }

            // 5. Cropped Card Artwork from images.ygoprodeck.com inside 3D Metallic Bevel Frame
            for art_card_id in [card.id] {
                image {
                    key: "art-img-{art_card_id}",
                    class: "ygo-card-artwork-image",
                    href: "{initial_art_href}",
                    "data-artwork-url": "{data_art_url}",
                    "data-fallback-src": "{placeholder_url}",
                    "data-card-id": "{card.id}",
                    "data-loaded-artwork-url": "{loaded_art_url}",
                    "data-loaded-card-id": "{loaded_card_id}",
                    "data-artwork-state": "{initial_art_state}",
                    "data-priority": "{art_priority}",
                    x: "{art.x}",
                    y: "{art.y}",
                    width: "{art.width}",
                    height: "{art.height}",
                    opacity: "1.0",
                    "preserveAspectRatio": "{art_preserve_aspect_ratio}",
                    "clip-path": "{clip_url}",
                }
            }
            g {
                class: "ygo-card-artwork-loading-overlay",
                "clip-path": "{clip_url}",
                "pointer-events": "none",
                "aria-hidden": "true",
                rect {
                    class: "ygo-art-skeleton-backdrop",
                    x: "{art.x}",
                    y: "{art.y}",
                    width: "{art.width}",
                    height: "{art.height}",
                    fill: "#090D16",
                    "fill-opacity": "0.32",
                }
                rect {
                    class: "ygo-art-skeleton-shimmer",
                    x: "{art.x}",
                    y: "{art.y}",
                    width: "{art.width}",
                    height: "{art.height}",
                    fill: "{shimmer_grad_url}",
                }
                circle {
                    class: "ygo-art-skeleton-pulse-ring",
                    cx: "{art_loading_cx}",
                    cy: "{art_loading_cy}",
                    r: "68",
                    fill: "none",
                    stroke: "#93C5FD",
                    "stroke-opacity": "0.58",
                    "stroke-width": "5",
                    "stroke-dasharray": "96 48",
                }
                circle {
                    class: "ygo-art-skeleton-pulse-core",
                    cx: "{art_loading_cx}",
                    cy: "{art_loading_cy}",
                    r: "42",
                    fill: "none",
                    stroke: "#FDE68A",
                    "stroke-opacity": "0.48",
                    "stroke-width": "3",
                    "stroke-dasharray": "44 28",
                }
            }
            if style.is_pendulum {
                rect {
                    class: "ygo-pendulum-effect-frost",
                    x: "121",
                    y: "746",
                    width: "571",
                    height: "119",
                    fill: "{style.lore_bg_hex}",
                    "fill-opacity": "0.80",
                    "pointer-events": "none",
                }
            }

            // 6. 8 Directional Link Arrow Sprites (Active + Inactive) & Interactive Hit Polygons for Link Monsters
            for arrow in layout.link_arrows {
                {
                    let marker = arrow.marker;
                    let arrow_href = if arrow.active {
                        arrow.sprite_url
                    } else {
                        arrow.inactive_sprite_url
                    };
                    rsx! {
                        g {
                            key: "link-arrow-{arrow.symbol}",
                            class: "ygo-link-arrow",
                            "data-active": "{arrow.active}",
                            style: if is_hover_preview { "" } else { "cursor: pointer;" },
                            onclick: move |_| on_toggle_link_marker.call(marker),
                            for arrow_sprite_href in [arrow_href] {
                                image {
                                    key: "arrow-sprite-{arrow_sprite_href}",
                                    class: "ygo-link-arrow-sprite",
                                    href: "{arrow_sprite_href}",
                                    x: "{arrow.img_x}",
                                    y: "{arrow.img_y}",
                                    width: "{arrow.img_w}",
                                    height: "{arrow.img_h}",
                                }
                            }
                            polygon {
                                points: "{arrow.points}",
                                fill: "transparent",
                                stroke: "none",
                            }
                        }
                    }
                }
            }

            // 7. Pendulum Dual-Box Scales & Pendulum Effect Box
            if style.is_pendulum {
                text {
                    x: "85",
                    y: "849",
                    "text-anchor": "middle",
                    "font-family": "'Spectral SC', 'Palatino', Georgia, serif",
                    "font-size": "42",
                    "font-weight": "700",
                    fill: "#0E0A08",
                    "{layout.left_scale}"
                }
                text {
                    x: "730",
                    y: "849",
                    "text-anchor": "middle",
                    "font-family": "'Spectral SC', 'Palatino', Georgia, serif",
                    "font-size": "42",
                    "font-weight": "700",
                    fill: "#0E0A08",
                    "{layout.right_scale}"
                }
                foreignObject {
                    x: "125",
                    y: "748",
                    width: "563",
                    height: "115",
                    for card_id in [card.id] {
                        div {
                            key: "pend-lore-box-{card_id}",
                            "data-card-id": "{card_id}",
                            "data-base-font-px": "{pend_px:.2}",
                            "data-max-font-px": "{max_pend_px:.2}",
                            "data-base-line-height": "{pend_lh:.2}",
                            class: "ygo-lore-box ygo-pendulum-lore ygo-pendulum-lore-box",
                            style: "{pend_inline_style}",
                            if is_hover_preview {
                                {crate::components::card_hover_preview::render_static_psct_blocks(
                                    &document.raw_text,
                                    &document.pendulum_blocks,
                                    card.id,
                                    &card.name,
                                )}
                            } else {
                                PsctBlocksView {
                                    raw_text: document.raw_text.clone(),
                                    blocks: pend_indexed.clone(),
                                    visual_steps: Rc::clone(&visual_steps),
                                    show_clause_badges: false,
                                    active_step_idx,
                                    active_step_range,
                                    active_conjunction,
                                    timing_guide_open,
                                    active_query,
                                    is_playing,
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
                    }
                }
            }

            // 8. Monster Type Header `[Psychic/Effect]`, `[Warrior/Synchro/Effect]`, etc.
            if let Some(type_line) = layout.monster_type_line {
                text {
                    class: "ygo-type-line",
                    x: "62",
                    y: "912",
                    "font-family": "'Spectral SC', 'Palatino', serif",
                    "font-size": "25",
                    "font-weight": "700",
                    "letter-spacing": "0.2",
                    fill: "#0E0A08",
                    stroke: "#0E0A08",
                    "stroke-width": "0.28",
                    "paint-order": "stroke",
                    "{type_line}"
                }
            }

            // 9. Formatted, High-Legibility PSCT Card Text inside Lore Box
            foreignObject {
                x: "62",
                y: "{lore_fo_y}",
                width: "689",
                height: "{lore_fo_h}",
                for card_id in [card.id] {
                    div {
                        key: "lore-box-{card_id}",
                        "data-card-id": "{card_id}",
                        "data-base-font-px": "{formatted_px:.2}",
                        "data-max-font-px": "{max_lore_px:.2}",
                        "data-base-line-height": "{formatted_lh:.2}",
                        class: "{lore_div_cls}",
                        style: "{lore_inline_style}",
                        if is_hover_preview {
                            {crate::components::card_hover_preview::render_static_psct_blocks(
                                &document.raw_text,
                                &document.monster_blocks,
                                card.id,
                                &card.name,
                            )}
                        } else {
                            PsctBlocksView {
                                raw_text: document.raw_text.clone(),
                                blocks: monster_indexed.clone(),
                                visual_steps: Rc::clone(&visual_steps),
                                show_clause_badges: false,
                                active_step_idx,
                                active_step_range,
                                active_conjunction,
                                timing_guide_open,
                                active_query,
                                is_playing,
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
                }
            }

            // 10. Monster ATK / DEF or LINK-N Footer inside Lore Box
            if let Some(footer_stat) = layout.footer_stat_line {
                line {
                    x1: "63",
                    y1: "1078",
                    x2: "750",
                    y2: "1078",
                    stroke: "#140E12",
                    "stroke-width": "2.2",
                }
                text {
                    class: "ygo-atk-def-text",
                    x: "749",
                    y: "1105",
                    "text-anchor": "end",
                    transform: "translate(749 0) scale(0.97 1) translate(-749 0)",
                    "font-family": "'Spectral SC', 'Palatino', Georgia, serif",
                    "font-size": "23",
                    "font-weight": "700",
                    "letter-spacing": "0.6",
                    fill: "#0E0A08",
                    stroke: "#0E0A08",
                    "stroke-width": "0.5",
                    "paint-order": "stroke",
                    "{footer_stat}"
                }
            }

            // 11. Series 10 Footer Typography (`alixsep/yugilife` coordinates: serialCode x=36,y=1148; edition x=156,y=1148)
            text {
                class: "ygo-serial-code-text",
                x: "36",
                y: "1148",
                "font-family": "'Spectral', 'Noto Serif', 'Palatino', Georgia, serif",
                "font-size": "18.2",
                "font-weight": "600",
                fill: "{footer_text_hex}",
                "{layout.passcode_str}"
            }
            text {
                class: "ygo-edition-text",
                x: "156",
                y: "1148",
                "font-family": "'Spectral', 'Noto Serif', 'Palatino', Georgia, serif",
                "font-size": "17.6",
                "font-weight": "700",
                fill: "{footer_text_hex}",
                "1st Edition"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::compile_card;
    use ygo_psct_core::db::CardIndex;

    #[test]
    fn fit_lore_box_typography_fits_all_card_archetypes_within_series_10_bounds() {
        use ygo_psct_core::types::{Attribute, CardType, Race};

        let index = CardIndex::cached_corpus_index();

        let make_card = |id: u32, name: &str, card_type: CardType, desc: &str| CardData {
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

        // 1. Dark Magician (Normal Monster, short flavor text)
        let dm = index.get_card(46986414).expect("Dark Magician");
        let dm_doc = compile_card(dm, Some(index));
        let (dm_px, dm_lh) = fit_lore_box_typography(
            &dm_doc.monster_blocks,
            &dm_doc.raw_text,
            689.0,
            158.0,
            24.5,
            11.0,
        );
        assert!(
            (24.25..=24.5).contains(&dm_px),
            "Dark Magician flavor text should use crisp ~24.5px Series-10 ceiling, got {dm_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &dm_doc.monster_blocks,
                &dm_doc.raw_text,
                689.0,
                dm_px,
                dm_lh
            ) <= 154.0
        );

        // 2. Relinquished Anima (Link-1 with material line + effect + HOPT)
        let anima = make_card(
            94259633,
            "Relinquished Anima",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "1 Level 1 monster, except a Token\nYou can target 1 face-up monster this card points to; equip that face-up monster to this card (max. 1). You can only use this effect of \"Relinquished Anima\" once per turn. This card gains ATK equal to that equipped monster's.",
        );
        let anima_doc = compile_card(&anima, Some(index));
        assert!(anima_doc
            .monster_blocks
            .iter()
            .any(|b| matches!(b, Block::MaterialLine { .. })));
        let (anima_px, anima_lh) = fit_lore_box_typography(
            &anima_doc.monster_blocks,
            &anima_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (18.5..=22.5).contains(&anima_px),
            "unexpected Anima px={anima_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &anima_doc.monster_blocks,
                &anima_doc.raw_text,
                689.0,
                anima_px,
                anima_lh
            ) <= 154.0
        );

        // 3. Witchcrafter Vice-Madame (Fusion with material line + Quick Effect + 3 bullets)
        let vice = make_card(
            9603252,
            "Witchcrafter Vice-Madame",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "1 \"Witchcrafter\" monster + 1 Spellcaster monster\nWhen a Spell Card or effect, or a non-Fusion Spellcaster monster effect, is activated (Quick Effect): You can activate 1 of these effects (but you can only use each effect of \"Witchcrafter Vice-Madame\" once per turn).\n● Destroy 1 card on the field.\n● Special Summon 1 Level 6 or lower \"Witchcrafter\" monster from your hand or Deck.\n● Add 1 \"Witchcrafter\" Spell/Trap from your GY to your hand.",
        );
        let vice_doc = compile_card(&vice, Some(index));
        assert!(vice_doc
            .monster_blocks
            .iter()
            .any(|b| matches!(b, Block::MaterialLine { .. })));
        let (vice_px, vice_lh) = fit_lore_box_typography(
            &vice_doc.monster_blocks,
            &vice_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (15.5..=20.0).contains(&vice_px),
            "Witchcrafter Vice-Madame must scale down to fit all 3 bullets without clipping, got {vice_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &vice_doc.monster_blocks,
                &vice_doc.raw_text,
                689.0,
                vice_px,
                vice_lh
            ) <= 154.0
        );

        // 4. Hyperinvoked Aeon / Chorozom (Fusion with material line + 2 effects + HOPT restriction)
        let chorozom = make_card(
            33166263,
            "Hyperinvoked Aeon",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "2+ Fusion Monsters with different Attributes\nIf this card is Fusion Summoned: You can banish cards from the field and/or GYs, up to the number of monsters used as material, then if you used 3 or more materials, you can look at your opponent's Extra Deck and banish up to 3 cards from it. (Quick Effect): You can declare 1 Attribute; all other monsters on the field become that Attribute until the end of this turn. You can only use 1 \"Hyperinvoked Aeon\" effect per turn, and only once that turn.",
        );
        let chorozom_doc = compile_card(&chorozom, Some(index));
        assert!(chorozom_doc
            .monster_blocks
            .iter()
            .any(|b| matches!(b, Block::MaterialLine { .. })));
        assert!(chorozom_doc
            .monster_blocks
            .iter()
            .any(|b| matches!(b, Block::RestrictionBlock { .. })));
        let (chorozom_px, chorozom_lh) = fit_lore_box_typography(
            &chorozom_doc.monster_blocks,
            &chorozom_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (15.0..=19.0).contains(&chorozom_px),
            "Hyperinvoked Aeon (Chorozom) must scale down below 19px to fit above ATK/DEF without clipping, got {chorozom_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &chorozom_doc.monster_blocks,
                &chorozom_doc.raw_text,
                689.0,
                chorozom_px,
                chorozom_lh,
            ) <= 154.0
        );

        // 5. Accesscode Talker (Link-4) & Pot of Prosperity (Spell in 218px box)
        let access = index.get_card(86066372).expect("Accesscode Talker");
        let access_doc = compile_card(access, Some(index));
        let (access_px, access_lh) = fit_lore_box_typography(
            &access_doc.monster_blocks,
            &access_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            estimate_lore_blocks_height(
                &access_doc.monster_blocks,
                &access_doc.raw_text,
                689.0,
                access_px,
                access_lh
            ) <= 154.0
        );

        let prosperity = make_card(
            84211599,
            "Pot of Prosperity",
            CardType::SPELL,
            "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.",
        );
        let prosperity_doc = compile_card(&prosperity, Some(index));
        let (prosperity_px, prosperity_lh) = fit_lore_box_typography(
            &prosperity_doc.monster_blocks,
            &prosperity_doc.raw_text,
            689.0,
            218.0,
            22.5,
            11.0,
        );
        assert!(
            prosperity_px > chorozom_px,
            "Spell lore box (218px height, no ATK/DEF strip) should allow larger text ({prosperity_px}) than 496-char monster ({chorozom_px})"
        );
        assert!(
            estimate_lore_blocks_height(
                &prosperity_doc.monster_blocks,
                &prosperity_doc.raw_text,
                689.0,
                prosperity_px,
                prosperity_lh,
            ) <= 214.0
        );

        // 6. Dense multi-effect & Pendulum boss monsters (Red-Eyes Dark Dragoon, Nirvana High Paladin, Endymion)
        let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
        let dragoon_doc = compile_card(dragoon, Some(index));
        let (dragoon_px, dragoon_lh) = fit_lore_box_typography(
            &dragoon_doc.monster_blocks,
            &dragoon_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (13.0..=18.0).contains(&dragoon_px),
            "unexpected Dragoon px={dragoon_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &dragoon_doc.monster_blocks,
                &dragoon_doc.raw_text,
                689.0,
                dragoon_px,
                dragoon_lh
            ) <= 154.0
        );

        let nirvana = make_card(
            80896940,
            "Nirvana High Paladin",
            CardType::MONSTER | CardType::SYNCHRO | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nIf a Pendulum Monster you control attacks, for that battle, it cannot be destroyed by battle, also you take no battle damage. At the end of the Damage Step, if a Pendulum Monster you control attacked: All monsters your opponent currently controls lose ATK equal to that attacking monster's ATK, until the end of this turn.\n----------------------------------------\n[ Monster Effect ]\n1 Tuner + 1+ non-Tuner Synchro Monsters\nFor this card's Synchro Summon, you can treat 1 Pendulum Summoned Pendulum Monster you control as a Tuner. If this card is Synchro Summoned using a Pendulum Summoned Pendulum Monster Tuner: You can target 1 card in your GY; add it to your hand. When this card destroys an opponent's monster by battle: You can halve your opponent's LP. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone.",
        );
        let nirvana_doc = compile_card(&nirvana, Some(index));
        let (nirv_pend_px, nirv_pend_lh) = fit_lore_box_typography(
            &nirvana_doc.pendulum_blocks,
            &nirvana_doc.raw_text,
            563.0,
            115.0,
            21.0,
            10.5,
        );
        let (nirv_mon_px, nirv_mon_lh) = fit_lore_box_typography(
            &nirvana_doc.monster_blocks,
            &nirvana_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            estimate_lore_blocks_height(
                &nirvana_doc.pendulum_blocks,
                &nirvana_doc.raw_text,
                563.0,
                nirv_pend_px,
                nirv_pend_lh
            ) <= 111.0
        );
        assert!(
            estimate_lore_blocks_height(
                &nirvana_doc.monster_blocks,
                &nirvana_doc.raw_text,
                689.0,
                nirv_mon_px,
                nirv_mon_lh
            ) <= 154.0
        );

        let endymion = make_card(
            3611830,
            "Endymion, the Mighty Master of Magic",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nYou can remove 6 Spell Counters from your field; Special Summon this card from the Pendulum Zone, then count the number of cards you control that can have a Spell Counter, destroy up to that many cards on the field, and if you do, place Spell Counters on this card equal to the number of cards destroyed. You can only use this effect of \"Endymion, the Mighty Master of Magic\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nOnce per turn, when a Spell/Trap Card or effect is activated (Quick Effect): You can return 1 card you control with a Spell Counter to the hand, and if you do, negate the activation, and if you do that, destroy it. Then, you can place the same number of Spell Counters on this card that the returned card had. While this card has a Spell Counter, your opponent cannot target it with card effects, also it cannot be destroyed by your opponent's card effects. When this card with a Spell Counter is destroyed by battle: You can add 1 Normal Spell from your Deck to your hand.",
        );
        let endy_doc = compile_card(&endymion, Some(index));
        let (endy_pend_px, endy_pend_lh) = fit_lore_box_typography(
            &endy_doc.pendulum_blocks,
            &endy_doc.raw_text,
            563.0,
            115.0,
            21.0,
            10.5,
        );
        let (endy_mon_px, endy_mon_lh) = fit_lore_box_typography(
            &endy_doc.monster_blocks,
            &endy_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            endy_pend_px >= 15.5 && endy_mon_px >= 15.5,
            "Endymion pendulum/monster lore px dropped below floor: {endy_pend_px} / {endy_mon_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &endy_doc.pendulum_blocks,
                &endy_doc.raw_text,
                563.0,
                endy_pend_px,
                endy_pend_lh
            ) <= 111.0
        );
        assert!(
            estimate_lore_blocks_height(
                &endy_doc.monster_blocks,
                &endy_doc.raw_text,
                689.0,
                endy_mon_px,
                endy_mon_lh
            ) <= 154.0
        );

        // Monotonic scale progression from short flavor -> short/medium effect -> dense multi-effect
        assert!(dm_px > anima_px);
        assert!(anima_px > chorozom_px);
        assert!(chorozom_px >= dragoon_px);

        // 7. Calibrated Spectral 500 Normal & Italic advances (no systematic under-sizing)
        assert!(spectral_char_em('W') > spectral_char_em('M'));
        assert!(spectral_char_em('M') > spectral_char_em('m'));
        assert!(spectral_char_em('m') > spectral_char_em('w'));
        assert!(spectral_char_em('A') > spectral_char_em('w'));
        assert!(spectral_char_em('A') > spectral_char_em('0'));
        assert!(spectral_char_em('0') > spectral_char_em('a'));
        assert!(
            (spectral_char_em('1') - spectral_char_em('2')).abs() < 1e-6,
            "Spectral uses tabular digits (~0.5em each)"
        );
        assert!(
            spectral_char_em(' ') <= 0.26,
            "space in Spectral (~0.25em) must not be inflated"
        );

        let ash = make_card(
            14558127,
            "Ash Blossom & Joyous Spring",
            CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card from the Deck to the hand.\n● Special Summon from the Deck.\n● Send a card from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.",
        );
        let ash_doc = compile_card(&ash, Some(index));
        let (ash_px, ash_lh) = fit_lore_box_typography(
            &ash_doc.monster_blocks,
            &ash_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (20.0..=22.0).contains(&ash_px),
            "Ash Blossom must fill 158px box near ~21px instead of under-sizing, got {ash_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &ash_doc.monster_blocks,
                &ash_doc.raw_text,
                689.0,
                ash_px,
                ash_lh
            ) <= 154.0
        );

        let shari = make_card(
            24639891,
            "Gunkan Suship Shari",
            CardType::MONSTER | CardType::NORMAL,
            "Finally got to visit that harbor specializing in Gunkan Suships that I've been curious about for a while! The premium \"Shari\" here is limited to 2000 Suships a year, and uses specially developed smooth aged rice, giving it extra boldness not found anywhere else. The classy atmosphere made my heart sing, too. The Gunkan Suship served had a perfect balance of vinegar, nigiri, shine, and shape, demonstrating exquisite artisanship. The owner told me, \"We are introducing rich yet mellow scented EDO-FRONT red vinegar in the near future,\" which I'm really looking forward to. However, I was disappointed the surrounding seas were a little noisy... so, giving it 4 stars with hope for improvements in the future.",
        );
        let shari_doc = compile_card(&shari, Some(index));
        let (shari_px, shari_lh) = fit_lore_box_typography(
            &shari_doc.monster_blocks,
            &shari_doc.raw_text,
            689.0,
            158.0,
            24.5,
            11.0,
        );
        assert!(
            (16.5..=17.75).contains(&shari_px),
            "Gunkan Suship Shari flavor text must fit near ~17.0px instead of 15.5px, got {shari_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &shari_doc.monster_blocks,
                &shari_doc.raw_text,
                689.0,
                shari_px,
                shari_lh
            ) <= 154.0
        );

        // 8. Bullets-only NumberedEffects (`① ● ...` inline on line 1, zero orphaned `①\n` blank line)
        let short_bullet_only = make_card(
            99900001,
            "Bullet Inline Probe",
            CardType::MONSTER | CardType::EFFECT,
            "You can only use each of the following effects of \"Bullet Inline Probe\" once per turn.\n● Draw 1 card.",
        );
        let short_bullet_doc = compile_card(&short_bullet_only, Some(index));
        let bullet_only_eff = short_bullet_doc
            .monster_blocks
            .iter()
            .find(|b| {
                matches!(
                    b,
                    Block::NumberedEffect {
                        sentences,
                        bullets,
                        ..
                    } if sentences.is_empty() && !bullets.is_empty()
                )
            })
            .expect("bullets-only NumberedEffect");
        let single_bullet_h = estimate_lore_blocks_height(
            std::slice::from_ref(bullet_only_eff),
            &short_bullet_doc.raw_text,
            689.0,
            20.0,
            1.15,
        );
        assert!(
            (single_bullet_h - 20.0 * 1.15).abs() < 0.5,
            "short bullets-only effect `① ● Draw 1 card.` must occupy exactly 1 line (23px), never 2 lines, got {single_bullet_h}"
        );

        let pend_dim = make_card(
            84274024,
            "Pendulum Dimension",
            CardType::TRAP | CardType::CONTINUOUS,
            "If you Special Summon any of these monsters using a Pendulum Monster(s) as material, while this card is already face-up in your Spell & Trap Zone: You can activate the appropriate effect. You cannot apply that same effect of \"Pendulum Dimension\" for the rest of this turn (even if this card leaves the field).\n● Fusion: Special Summon 1 monster from your Deck with the same original Level as that Fusion Monster, in Defense Position, but negate its effects.\n● Synchro: Add 1 \"Polymerization\" from your Deck to your hand.\n● Xyz: Take 1 Tuner from your Deck with an equal or lower Level than that Xyz Monster's Rank, and add it to your hand or Special Summon it.",
        );
        let pend_dim_doc = compile_card(&pend_dim, Some(index));
        let (pend_dim_px, pend_dim_lh) = fit_lore_box_typography(
            &pend_dim_doc.monster_blocks,
            &pend_dim_doc.raw_text,
            689.0,
            218.0,
            22.5,
            11.0,
        );
        assert!(
            (17.25..=19.0).contains(&pend_dim_px),
            "Pendulum Dimension with inline `② ●` must fit cleanly around ~18px in 218px box, got {pend_dim_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &pend_dim_doc.monster_blocks,
                &pend_dim_doc.raw_text,
                689.0,
                pend_dim_px,
                pend_dim_lh
            ) <= 214.0
        );

        let raviel = make_card(
            28651380,
            "Raviel, Lord of Phantasms - Shimmering Scraper",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by Tributing 3 monsters. You can only use each of the following effects of \"Raviel, Lord of Phantasms - Shimmering Scraper\" once per turn.\n● (Quick Effect): You can discard this card and target 1 \"Raviel, Lord of Phantasms\" you control; for the rest of this turn, its ATK becomes double its current ATK, also it can attack all monsters your opponent controls once each.\n● If this card is in your GY: You can Tribute 1 monster; add this card to your hand.",
        );
        let raviel_doc = compile_card(&raviel, Some(index));
        let (raviel_px, raviel_lh) = fit_lore_box_typography(
            &raviel_doc.monster_blocks,
            &raviel_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (15.0..=17.5).contains(&raviel_px),
            "Raviel - Shimmering Scraper must recover wasted standalone `①/②` lines (>15px vs old 12.75px) without clipping, got {raviel_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &raviel_doc.monster_blocks,
                &raviel_doc.raw_text,
                689.0,
                raviel_px,
                raviel_lh
            ) <= 154.0
        );

        let prima_donna = make_card(
            50793215,
            "Deep Sea Prima Donna",
            CardType::MONSTER | CardType::SYNCHRO | CardType::TUNER | CardType::EFFECT,
            "1 Tuner + 1+ non-Tuner monsters\nYour opponent cannot target a Synchro Monster that used this card as material with monster effects. You can only use each of the following effects of \"Deep Sea Prima Donna\" once per turn.\n● You can target 1 of your opponent's banished cards; add to your hand, or Special Summon, 1 Level 4 or lower WATER monster from your Deck, and if you do, add that target to their hand.\n● If this card is sent to the GY: You can target 1 banished card; shuffle it into the Deck.",
        );
        let prima_doc = compile_card(&prima_donna, Some(index));
        let (prima_px, prima_lh) = fit_lore_box_typography(
            &prima_doc.monster_blocks,
            &prima_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            (15.75..=18.25).contains(&prima_px),
            "Deep Sea Prima Donna must recover wasted standalone `②/③` lines without clipping, got {prima_px}"
        );
        assert!(
            estimate_lore_blocks_height(
                &prima_doc.monster_blocks,
                &prima_doc.raw_text,
                689.0,
                prima_px,
                prima_lh
            ) <= 154.0
        );

        // 9. Dual-box Pendulum coupling (`|pend_px - mon_px| <= 1.5px`) in both directions
        let camelump = make_card(
            44481227,
            "Performapal Camelump",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nOnce per turn, during your Main Phase 1: You can target 1 face-up monster you control; the monsters your opponent currently controls lose 800 DEF until the end of this turn, and if they do, if the targeted monster attacks a Defense Position monster this turn, inflict piercing battle damage to your opponent. (These effects remain even if this card leaves the field.)\n----------------------------------------\n[ Monster Effect ]\nIf this card is destroyed by battle: You can make the monster that destroyed this card lose 800 ATK.",
        );
        let camelump_doc = compile_card(&camelump, Some(index));
        let (cam_raw_pend, _) = fit_lore_box_typography(
            &camelump_doc.pendulum_blocks,
            &camelump_doc.raw_text,
            563.0,
            115.0,
            21.0,
            10.5,
        );
        let (cam_raw_mon, _) = fit_lore_box_typography(
            &camelump_doc.monster_blocks,
            &camelump_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!(
            cam_raw_mon - cam_raw_pend >= 4.0,
            "uncoupled Camelump boxes diverge sharply ({cam_raw_pend} vs {cam_raw_mon})"
        );
        let (cam_pend, cam_mon) = couple_pendulum_and_monster_lore_px(cam_raw_pend, cam_raw_mon);
        assert!(
            (cam_pend - cam_mon).abs() <= MAX_PENDULUM_LORE_FONT_DELTA_PX + 1e-5,
            "coupled Camelump boxes must stay within 1.5px, got {cam_pend} vs {cam_mon}"
        );

        let (chaos_pend, chaos_mon) = couple_pendulum_and_monster_lore_px(19.25, 15.25);
        assert!((chaos_pend - 16.75).abs() < 1e-5 && (chaos_mon - 15.25).abs() < 1e-5);

        // Structural uniformity contract: child PSCT block/sentence/leaf components must never emit inline `font-size:`
        let inspector_src = include_str!("psct_inspector.rs");
        assert_eq!(
            inspector_src.matches("font-size:").count(),
            0,
            "psct_inspector.rs must never hardcode inline font-size overrides on blocks or inline tokens"
        );
        assert!(
            inspector_src.matches("psct-effect-bullets-only").count() >= 2,
            "PsctBlocksView must emit .psct-effect-bullets-only modifier when sentences.is_empty() && !bullets.is_empty()"
        );
        let card_svg_src = include_str!("card_svg.rs");
        assert!(
            card_svg_src.matches("class: \"ygo-type-line\"").count() >= 1
                && card_svg_src
                    .matches("class: \"ygo-lore-box ygo-pendulum-lore ygo-pendulum-lore-box\"")
                    .count()
                    >= 1
                && card_svg_src.matches("\"data-max-font-px\"").count() >= 2,
            "CardSvgView must emit canonical .ygo-type-line, .ygo-pendulum-lore-box, and data-max-font-px attributes"
        );
    }

    #[test]
    fn title_compression_tracks_proportional_glyph_width_without_stretching_narrow_names() {
        use ygo_psct_core::svg_card::{compute_title_width_and_scale, title_char_advance};

        // YGOCardTitle metrics at TITLE_FONT_SIZE_PX=60, horizontally condensed 0.82,
        // calibrated against the Series-10 title advance grid plus Noto Serif Greek fallback
        assert!((title_char_advance('@') - 46.51).abs() < 1e-2);
        assert!((title_char_advance('*') - 33.47).abs() < 1e-2);
        assert!((title_char_advance('{') - 33.04).abs() < 1e-2);
        assert!((title_char_advance('}') - 67.37).abs() < 1e-2);
        assert!((title_char_advance('$') - 22.79).abs() < 1e-2);
        assert!((title_char_advance('\\') - 17.77).abs() < 1e-2);
        assert!((title_char_advance('~') - 20.93).abs() < 1e-2);
        assert!((title_char_advance('α') - 31.44).abs() < 1e-2);
        assert!((title_char_advance('β') - 28.04).abs() < 1e-2);
        assert!((title_char_advance('Ω') - 37.05).abs() < 1e-2);
        assert!((title_char_advance('★') - 57.07).abs() < 1e-2);
        assert!((title_char_advance('☆') - 57.07).abs() < 1e-2);

        // Short titles whose natural width is < 604 must NEVER be stretched
        for narrow_name in [
            "Azamina Ilia Silvia",
            "Level Limit - Area B",
            "Lyrilusc - Bird Call",
            "Shinobird Salvation",
            "Pot of Prosperity",
            "Achichi @Ignister",
            "PSY-Framelord Ω",
            "Dark Magician",
        ] {
            let (target_w, scale_x) = compute_title_width_and_scale(narrow_name);
            assert!(
                target_w < 604.0,
                "{narrow_name} has natural width < 604 and must not trigger textLength=\"604\" stretching (got target_w={target_w})"
            );
            assert!(
                (scale_x - 1.0).abs() < 1e-6,
                "{narrow_name} must preserve 1.0x natural horizontal glyph proportions, got scale_x={scale_x}"
            );
        }

        // Wide titles (including @Ignister boundary names and wide symbol names) exceeding 604 must compress cleanly to 604
        for wide_name in [
            "Kurikurinku @Ignister",
            "Dark Infant @Ignister",
            "Big Welcome Labrynth",
            "Tearlaments Kitkallos",
            "Yummyusment☆Mignon",
            "Ash Blossom & Joyous Spring",
            "Divine Arsenal AA-ZEUS - Sky Thunder",
        ] {
            let (target_w, scale_x) = compute_title_width_and_scale(wide_name);
            assert!(
                target_w >= 604.0,
                "{wide_name} exceeds 604 natural width and must trigger textLength=\"604\" compression (got target_w={target_w})"
            );
            assert!(
                (0.28..1.0).contains(&scale_x),
                "{wide_name} must condense (< 1.0x) without over-squishing, got scale_x={scale_x}"
            );
        }

        // Very long official titles must still fit inside the 604px title clip.
        for long_name in [
            "Black Luster Soldier - Soldier of Light and Darkness",
            "Calamity of the Sacred Beasts - Hamon, Lord of Striking Thunder",
        ] {
            let (target_w, scale_x) = compute_title_width_and_scale(long_name);
            let natural_w: f32 = long_name.chars().map(title_char_advance).sum();
            assert!(
                target_w >= 604.0,
                "{long_name} must be treated as a wide title"
            );
            assert!(
                natural_w * scale_x <= 604.5,
                "{long_name} must fit the title clip after condensation (width={}, scale_x={scale_x})",
                natural_w * scale_x
            );
        }

        // Code invariant: CardSvgView must drive compress_title from proportional title_target_width, never raw char count
        let card_svg_src = include_str!("card_svg.rs");
        let prod_src = card_svg_src
            .split("#[cfg(test)]")
            .next()
            .expect("production section of card_svg.rs");
        assert_eq!(
            prod_src.matches("chars().count()").count(),
            0,
            "CardSvgView must not gate title compression on raw character count"
        );
    }

    #[test]
    fn frame_tag_and_slug_and_placeholder_urls_preserve_distinct_card_identities() {
        use crate::components::{describe_frame_tag_and_slug, resolve_card_placeholder_url};
        use ygo_psct_core::types::CardType;

        assert_eq!(
            describe_frame_tag_and_slug(CardType::SPELL.bits()),
            ("SPELL", "spell")
        );
        assert_eq!(
            describe_frame_tag_and_slug(CardType::TRAP.bits()),
            ("TRAP", "trap")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT).bits()
            ),
            ("PENDULUM", "pendulum")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::LINK | CardType::EFFECT).bits()
            ),
            ("LINK", "link")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::XYZ | CardType::EFFECT).bits()
            ),
            ("XYZ", "xyz")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT).bits()
            ),
            ("SYNCHRO", "synchro")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::FUSION | CardType::EFFECT).bits()
            ),
            ("FUSION", "fusion")
        );
        assert_eq!(
            describe_frame_tag_and_slug(
                (CardType::MONSTER | CardType::RITUAL | CardType::EFFECT).bits()
            ),
            ("RITUAL", "ritual")
        );
        assert_eq!(
            describe_frame_tag_and_slug((CardType::MONSTER | CardType::TOKEN).bits()),
            ("TOKEN", "token")
        );
        assert_eq!(
            describe_frame_tag_and_slug((CardType::MONSTER | CardType::EFFECT).bits()),
            ("EFFECT", "effect")
        );
        assert_eq!(
            describe_frame_tag_and_slug((CardType::MONSTER | CardType::NORMAL).bits()),
            ("NORMAL", "normal")
        );

        // Two cards whose IDs share the same `id % 360` and frame type must still produce distinct placeholder URLs
        let p1 = resolve_card_placeholder_url(1000, CardType::SPELL.bits());
        let p2 = resolve_card_placeholder_url(1360, CardType::SPELL.bits());
        assert_ne!(p1, p2);
        assert!(p1.split("data-card-id='1000'").nth(1).is_some());
        assert!(p2.split("data-card-id='1360'").nth(1).is_some());

        // Hover preview mode uses the same uniform Series-10 fitting curve so dense effects fit without scrollbars
        let index = CardIndex::cached_corpus_index();
        let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
        let dragoon_doc = compile_card(dragoon, Some(index));
        let (hover_px, hover_lh) = fit_lore_box_typography(
            &dragoon_doc.monster_blocks,
            &dragoon_doc.raw_text,
            689.0,
            158.0,
            22.5,
            11.0,
        );
        assert!((11.0..22.5).contains(&hover_px));
        assert!((1.08..=1.18).contains(&hover_lh));
    }

    #[test]
    fn artwork_loading_animations_stay_live_and_render_in_hero_and_hover_svg() {
        use crate::components::card_hover_preview::tests::TestDom;
        use crate::components::requirement_drawer::tests::{
            find_rule_prop, parse_css_blocks_in_scope, strip_css_comments, ParsedCssRule,
        };
        use dioxus::dioxus_core::VirtualDom;

        let css_raw = include_str!("../../../../web/styles.css");
        let css_clean = strip_css_comments(css_raw);
        let mut rules: Vec<ParsedCssRule<'_>> = Vec::new();
        parse_css_blocks_in_scope(&css_clean, None, &mut rules);

        let reduced_media = Some("(prefers-reduced-motion: reduce)");
        for sel in [
            ".mdm-tile-art-wrap::before",
            ".mdm-tile-art-wrap::after",
            ".card-list-loading-spinner",
            ".ygo-art-skeleton-shimmer",
            ".ygo-art-skeleton-pulse-ring",
            ".ygo-art-skeleton-pulse-core",
        ] {
            for forbidden_prop in [
                "animation",
                "animation-duration",
                "animation-play-state",
                "transform",
            ] {
                assert_eq!(
                    find_rule_prop(&rules, reduced_media, sel, forbidden_prop),
                    None,
                    "{sel} must not override `{forbidden_prop}` under prefers-reduced-motion: reduce"
                );
            }
        }

        // Verify CardSvgView renders the loading overlay & prefixed shimmer gradient for both hero and hover preview.
        #[derive(Props, Clone, PartialEq)]
        struct CardSvgLoadingHarnessProps {
            card: CardData,
            doc: Rc<CardDocument>,
            svg_id_prefix: &'static str,
            is_hover_preview: bool,
        }

        #[component]
        fn CardSvgLoadingHarness(props: CardSvgLoadingHarnessProps) -> Element {
            let active_step_idx = use_signal(|| None::<usize>);
            let active_step_range = use_signal(|| (0usize, 0usize));
            let active_conjunction = use_signal(|| None::<ConjunctionKind>);
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let is_playing = use_signal(|| false);
            let empty_steps: Rc<[VisualStep]> = Rc::from([]);
            rsx! {
                CardSvgView {
                    card: props.card.clone(),
                    document: Rc::clone(&props.doc),
                    visual_steps: empty_steps,
                    art_url: Some(format!(
                        "https://images.ygoprodeck.com/images/cards_cropped/{}.jpg",
                        props.card.id
                    )),
                    active_step_idx,
                    active_step_range,
                    active_conjunction,
                    active_query,
                    is_playing,
                    on_toggle_link_marker: move |_| {},
                    svg_id_prefix: props.svg_id_prefix,
                    is_hover_preview: props.is_hover_preview,
                }
            }
        }

        let index = CardIndex::cached_corpus_index();
        let dm = index.get_card(46986414).expect("Dark Magician");
        let dm_doc = Rc::new(compile_card(dm, Some(index)));

        for (prefix, is_hover) in [("", false), ("hover-", true)] {
            let mut vdom = VirtualDom::new_with_props(
                CardSvgLoadingHarness,
                CardSvgLoadingHarnessProps {
                    card: dm.clone(),
                    doc: Rc::clone(&dm_doc),
                    svg_id_prefix: prefix,
                    is_hover_preview: is_hover,
                },
            );
            let mut dom = TestDom::new();
            vdom.rebuild(&mut dom);

            assert_eq!(
                dom.find_by_class(0, "ygo-card-artwork-loading-overlay")
                    .len(),
                1,
                "CardSvgView (is_hover_preview={is_hover}) must render .ygo-card-artwork-loading-overlay"
            );
            assert_eq!(
                dom.find_by_class(0, "ygo-art-skeleton-shimmer").len(),
                1,
                "CardSvgView (is_hover_preview={is_hover}) must render .ygo-art-skeleton-shimmer"
            );
            assert_eq!(
                dom.find_by_class(0, "ygo-art-skeleton-pulse-ring").len(),
                1,
                "CardSvgView (is_hover_preview={is_hover}) must render .ygo-art-skeleton-pulse-ring"
            );
            assert_eq!(
                dom.find_by_class(0, "ygo-art-skeleton-pulse-core").len(),
                1,
                "CardSvgView (is_hover_preview={is_hover}) must render .ygo-art-skeleton-pulse-core"
            );
            let expected_grad_id = format!("{prefix}art-shimmer-grad-{}", dm.id);
            assert_eq!(
                dom.find_by_attr(0, "id", Some(&expected_grad_id)).len(),
                1,
                "CardSvgView (is_hover_preview={is_hover}) must define shimmer gradient #{expected_grad_id}"
            );
            let expected_priority = if is_hover { "hover" } else { "hero" };
            let art_img = dom.find_by_class(0, "ygo-card-artwork-image");
            assert_eq!(art_img.len(), 1);
            assert_eq!(
                dom.attr(art_img[0], "data-priority"),
                Some(expected_priority),
                "CardSvgView (is_hover_preview={is_hover}) must emit data-priority=\"{expected_priority}\""
            );
        }
    }

    #[test]
    fn switching_card_frame_and_orb_remounts_svg_image_nodes_and_renders_vector_fallback() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::{ScopeId, VirtualDom};
        use std::cell::RefCell;

        type CardSwitcher = Rc<RefCell<Option<Signal<usize>>>>;

        #[derive(Props, Clone)]
        struct CardSwitchHarnessProps {
            cards: Vec<(CardData, Rc<CardDocument>)>,
            switcher: CardSwitcher,
        }

        impl PartialEq for CardSwitchHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                self.cards == other.cards && Rc::ptr_eq(&self.switcher, &other.switcher)
            }
        }

        #[component]
        fn CardSwitchHarness(props: CardSwitchHarnessProps) -> Element {
            let active_idx = use_signal(|| 0usize);
            *props.switcher.borrow_mut() = Some(active_idx);
            let active_step_idx = use_signal(|| None::<usize>);
            let active_step_range = use_signal(|| (0usize, 0usize));
            let active_conjunction = use_signal(|| None::<ConjunctionKind>);
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let is_playing = use_signal(|| false);
            let empty_steps: Rc<[VisualStep]> = Rc::from([]);
            let (card, doc) = &props.cards[active_idx()];
            rsx! {
                CardSvgView {
                    card: card.clone(),
                    document: Rc::clone(doc),
                    visual_steps: empty_steps,
                    art_url: Some(format!(
                        "https://images.ygoprodeck.com/images/cards_cropped/{}.jpg",
                        card.id
                    )),
                    active_step_idx,
                    active_step_range,
                    active_conjunction,
                    active_query,
                    is_playing,
                    on_toggle_link_marker: move |_| {},
                }
            }
        }

        let index = CardIndex::cached_corpus_index();
        let imperm = index
            .get_card(10045474)
            .expect("Infinite Impermanence")
            .clone();
        let bewd = index
            .get_card(89631139)
            .expect("Blue-Eyes White Dragon")
            .clone();
        let dm = index.get_card(46986414).expect("Dark Magician").clone();
        let cards = vec![
            (imperm.clone(), Rc::new(compile_card(&imperm, Some(index)))),
            (bewd.clone(), Rc::new(compile_card(&bewd, Some(index)))),
            (dm.clone(), Rc::new(compile_card(&dm, Some(index)))),
        ];
        let switcher: CardSwitcher = Rc::new(RefCell::new(None));

        let mut vdom = VirtualDom::new_with_props(
            CardSwitchHarness,
            CardSwitchHarnessProps {
                cards,
                switcher: Rc::clone(&switcher),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        assert_eq!(
            dom.find_by_class(0, "ygo-frame-fallback").len(),
            1,
            "CardSvgView must render .ygo-frame-fallback behind the WebP frame template"
        );
        let trap_frame_node = dom.find_by_class(0, "ygo-frame-template-image")[0];
        let trap_orb_node = dom.find_by_class(0, "ygo-attribute-orb-image")[0];
        let trap_art_node = dom.find_by_class(0, "ygo-card-artwork-image")[0];

        let switch_to = |vdom: &mut VirtualDom, dom: &mut TestDom, next_idx: usize| {
            vdom.in_scope(ScopeId::ROOT, || {
                if let Some(mut sig) = *switcher.borrow() {
                    sig.set(next_idx);
                }
            });
            vdom.render_immediate(dom);
        };

        // Switch from Trap (Infinite Impermanence) -> Normal LIGHT (Blue-Eyes White Dragon).
        // All three `<image>` nodes must remount with fresh element IDs so the browser never
        // keeps painting the Trap frame or Trap orb while Normal/LIGHT assets download.
        switch_to(&mut vdom, &mut dom, 1);

        let normal_frame_node = dom.find_by_class(0, "ygo-frame-template-image")[0];
        let normal_orb_node = dom.find_by_class(0, "ygo-attribute-orb-image")[0];
        let normal_art_node = dom.find_by_class(0, "ygo-card-artwork-image")[0];
        assert_ne!(
            trap_frame_node, normal_frame_node,
            "switching from Trap to Normal must remount .ygo-frame-template-image"
        );
        assert_ne!(
            trap_orb_node, normal_orb_node,
            "switching from Trap orb to LIGHT orb must remount .ygo-attribute-orb-image"
        );
        assert_ne!(
            trap_art_node, normal_art_node,
            "switching card IDs must remount .ygo-card-artwork-image"
        );

        // Switch from Normal LIGHT (Blue-Eyes) -> Normal DARK (Dark Magician).
        // Frame type is unchanged (Normal -> Normal), so the frame `<image>` stays mounted
        // without unnecessary churn, while the orb (LIGHT -> DARK) and artwork remount.
        switch_to(&mut vdom, &mut dom, 2);

        let dm_frame_node = dom.find_by_class(0, "ygo-frame-template-image")[0];
        let dm_orb_node = dom.find_by_class(0, "ygo-attribute-orb-image")[0];
        let dm_art_node = dom.find_by_class(0, "ygo-card-artwork-image")[0];
        assert_eq!(
            normal_frame_node, dm_frame_node,
            "switching between two Normal monsters keeps the same frame <image> mounted"
        );
        assert_ne!(
            normal_orb_node, dm_orb_node,
            "switching from LIGHT orb to DARK orb must remount .ygo-attribute-orb-image"
        );
        assert_ne!(
            normal_art_node, dm_art_node,
            "switching card IDs must remount .ygo-card-artwork-image"
        );
    }
}
