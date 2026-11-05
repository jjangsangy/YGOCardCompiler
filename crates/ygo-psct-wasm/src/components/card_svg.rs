use crate::bridge::resolve_cached_artwork_url;
use crate::components::psct_inspector::{index_blocks_with_offset, PsctBlocksView};
use crate::components::{resolve_card_placeholder_url, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::svg_card::compute_card_svg_layout;
use ygo_psct_core::types::{Block, CardData, CardDocument, ConjunctionKind, LinkMarkers, Span};
use ygo_psct_core::visualizer::VisualStep;

/// Computes `(font_size_px, line_height)` so short and medium PSCT/flavor blocks fit cleanly
/// inside `box_w × box_h` without clipping, while dense multi-effect cards clamp to a readable
/// floor (`min_px`) and scroll vertically via `.ygo-lore-box` (`overflow-y: auto`).
pub(crate) fn fit_lore_box_typography(
    blocks: &[Block],
    raw_text: &str,
    box_w: f32,
    box_h: f32,
    initial_px: f32,
    min_px: f32,
) -> (f32, f32) {
    let usable_w = (box_w - 11.0).max(120.0);
    let usable_h = (box_h - 8.0).max(40.0);
    let mut px = initial_px.max(min_px);

    let is_hover_fit = min_px < 24.0;
    let glyph_factor = if is_hover_fit { 0.53 } else { 0.45 };

    loop {
        let lh = if px >= 31.0 {
            1.26
        } else if px >= 28.5 {
            1.24
        } else if px >= 26.0 {
            1.22
        } else if px >= 25.0 {
            1.20
        } else if px >= 21.0 {
            1.15
        } else if px >= 17.5 {
            1.12
        } else if px >= 15.0 {
            1.09
        } else {
            1.06
        };
        // Proportional book-serif glyph advance (`MatrixBook` / `ITCStoneSerifMediumItalic`)
        let chars_per_line = (usable_w / (px * glyph_factor)).floor().max(20.0);
        let bullet_chars_per_line = ((usable_w - 22.0).max(100.0) / (px * glyph_factor))
            .floor()
            .max(18.0);
        let mut total_lines = 0.0f32;
        let mut total_margins = 0.0f32;
        let (mat_margin, blk_margin) = if is_hover_fit { (3.0, 2.5) } else { (3.5, 2.0) };

        for block in blocks {
            match block {
                Block::HeaderMarker { .. } | Block::TriviaGap { .. } => continue,
                Block::MaterialLine { span, .. } | Block::SummonCondition { span, .. } => {
                    let text = span.slice(raw_text).trim();
                    for line in text.lines() {
                        let c = line.trim().chars().count().max(1) as f32;
                        total_lines += (c / chars_per_line).ceil().max(1.0);
                    }
                    total_margins += mat_margin;
                }
                Block::NumberedEffect {
                    sentences,
                    bullets,
                    trailing_sentences,
                    ..
                } if is_hover_fit && !bullets.is_empty() => {
                    if !sentences.is_empty() || !trailing_sentences.is_empty() {
                        let mut lead_chars = 3usize;
                        for sent in sentences.iter().chain(trailing_sentences.iter()) {
                            lead_chars += sent.span.slice(raw_text).trim().chars().count() + 1;
                        }
                        total_lines += (lead_chars as f32 / chars_per_line).ceil().max(1.0);
                    }
                    total_margins += 2.0;
                    for bullet in bullets {
                        let b_text = bullet.span.slice(raw_text).trim();
                        for line in b_text.lines() {
                            let c = line.trim().chars().count().max(1) as f32 + 3.0;
                            total_lines += (c / bullet_chars_per_line).ceil().max(1.0);
                        }
                        total_margins += 1.8;
                    }
                    total_margins += blk_margin;
                }
                _ => {
                    let text = block.span().slice(raw_text).trim();
                    for line in text.lines() {
                        let c = line.trim().chars().count().max(1) as f32;
                        total_lines += (c / chars_per_line).ceil().max(1.0);
                    }
                    total_margins += blk_margin;
                }
            }
        }

        let est_h = total_lines * (px * lh) + total_margins;
        if est_h <= usable_h || px <= min_px {
            return (px, lh);
        }
        px = (px - 0.5).max(min_px);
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

    let mut step_cursor = 0usize;
    let pend_indexed = index_blocks_with_offset(&document.pendulum_blocks, &mut step_cursor);
    let monster_indexed = index_blocks_with_offset(&document.monster_blocks, &mut step_cursor);

    let is_light_title = style.title_hex == "#FFFFFF";
    let compress_title = layout.title_target_width >= 605.0 || card.name.chars().count() >= 19;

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
    // with clean vertical margins below [Race/Type] header at y=913 and above ATK/DEF line at y=1078)
    let lore_fo_y = if layout.monster_type_line.is_some() {
        920
    } else {
        893
    };
    let lore_fo_h = if layout.footer_stat_line.is_some() {
        150
    } else if layout.monster_type_line.is_some() {
        188
    } else {
        216
    };
    let lore_div_cls = if style.is_normal_monster {
        "ygo-lore-box ygo-normal-flavor-lore"
    } else {
        "ygo-lore-box"
    };
    // Screen-readable multi-block typography inside the 689px SVG lore box viewport:
    // short/medium texts fit at 28px–32.5px (~12.7px–14.8px on screen), while dense effects
    // clamp at a 26.5px floor (~12.1px on screen) on the hero stage and scroll smoothly via `overflow-y: auto`.
    // In floating hover preview mode (`is_hover_preview`), the floor lowers to 16.5px so dense effects fit
    // completely inside the non-scrolling card preview without clipping.
    let initial_lore_px = if style.is_normal_monster {
        lb.font_size_px.clamp(28.0, 32.5)
    } else {
        lb.font_size_px.clamp(26.5, 32.0)
    };
    let lore_min_px = if is_hover_preview { 12.5 } else { 26.5 };
    let (formatted_px, formatted_lh) = fit_lore_box_typography(
        &document.monster_blocks,
        &document.raw_text,
        689.0,
        lore_fo_h as f32,
        initial_lore_px,
        lore_min_px,
    );
    let lore_inline_style = format!(
        "font-size: {:.1}px; line-height: {:.2};",
        formatted_px, formatted_lh
    );
    let pend_min_px = if is_hover_preview { 12.5 } else { 24.5 };
    let (pend_px, pend_lh) = fit_lore_box_typography(
        &document.pendulum_blocks,
        &document.raw_text,
        561.0,
        114.0,
        26.5,
        pend_min_px,
    );
    let pend_inline_style = format!("font-size: {:.1}px; line-height: {:.2};", pend_px, pend_lh);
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
                if !is_hover_preview {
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
                }
            }

            // 1. Authentic alixsep/yugilife Series-10 Card Frame Template (`813x1185`)
            image {
                class: "ygo-frame-template-image",
                href: "{style.frame_asset_url}",
                x: "0",
                y: "0",
                width: "813",
                height: "1185",
                "preserveAspectRatio": "none",
            }

            // 2. Authentic Series-10 Attribute / Spell / Trap Sphere Orb (`x=678, y=55, width=76, height=76`)
            image {
                class: "ygo-attribute-orb-image",
                "data-attribute": "{layout.orb.label}",
                href: "{layout.orb.orb_asset_url}",
                x: "678",
                y: "55",
                width: "76",
                height: "76",
            }

            // 3. Matrix Regular Small Caps Title Typography (`x=60..664, y=54..133`)
            g {
                "clip-path": "{title_clip_url}",
                if compress_title {
                    text {
                        class: "ygo-card-title-text",
                        x: "60",
                        y: "115.5",
                        "textLength": "604",
                        "lengthAdjust": "spacingAndGlyphs",
                        "font-family": "'MatrixRegularSmallCaps', 'Cinzel', 'Palatino', 'Palatino Linotype', Georgia, serif",
                        "font-size": "86",
                        "font-weight": "400",
                        fill: "{style.title_hex}",
                        stroke: if is_light_title { "rgba(18, 8, 16, 0.45)" } else { "none" },
                        "stroke-width": if is_light_title { "0.8" } else { "0" },
                        "paint-order": "stroke",
                        "{card.name}"
                    }
                } else {
                    text {
                        class: "ygo-card-title-text",
                        x: "60",
                        y: "115.5",
                        "font-family": "'MatrixRegularSmallCaps', 'Cinzel', 'Palatino', 'Palatino Linotype', Georgia, serif",
                        "font-size": "86",
                        "font-weight": "400",
                        fill: "{style.title_hex}",
                        stroke: if is_light_title { "rgba(18, 8, 16, 0.45)" } else { "none" },
                        "stroke-width": if is_light_title { "0.8" } else { "0" },
                        "paint-order": "stroke",
                        "{card.name}"
                    }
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
                            image {
                                class: "ygo-bracket-strip-image",
                                href: "{bracket.bracket_asset_url}",
                                x: "400",
                                y: "140",
                                width: "348",
                                height: "56",
                            }
                            if let Some(icon_url) = bracket.property_icon_asset_url {
                                image {
                                    class: "ygo-property-badge",
                                    "data-property-name": "{prop_name}",
                                    href: "{icon_url}",
                                    x: "667",
                                    y: "148",
                                    width: "44",
                                    height: "44",
                                }
                            }
                        }
                    }
                }
            } else {
                for star in layout.stars {
                    image {
                        key: "star-{star.index}",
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
            image {
                class: "ygo-card-artwork-image",
                href: "{initial_art_href}",
                "data-artwork-url": "{data_art_url}",
                "data-fallback-src": "{placeholder_url}",
                "data-card-id": "{card.id}",
                "data-loaded-artwork-url": "{loaded_art_url}",
                "data-loaded-card-id": "{loaded_card_id}",
                "data-artwork-state": "{initial_art_state}",
                "data-priority": "hero",
                x: "{art.x}",
                y: "{art.y}",
                width: "{art.width}",
                height: "{art.height}",
                opacity: "1.0",
                "preserveAspectRatio": "{art_preserve_aspect_ratio}",
                "clip-path": "{clip_url}",
            }
            if !is_hover_preview {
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
                            style: "cursor: pointer;",
                            onclick: move |_| on_toggle_link_marker.call(marker),
                            image {
                                class: "ygo-link-arrow-sprite",
                                href: "{arrow_href}",
                                x: "{arrow.img_x}",
                                y: "{arrow.img_y}",
                                width: "{arrow.img_w}",
                                height: "{arrow.img_h}",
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
                    "font-family": "'MatrixBoldSmallCaps', 'ITCStoneSerifStdBold', 'Palatino', Georgia, serif",
                    "font-size": "46",
                    "font-weight": "700",
                    fill: "#0E0A08",
                    "{layout.left_scale}"
                }
                text {
                    x: "730",
                    y: "849",
                    "text-anchor": "middle",
                    "font-family": "'MatrixBoldSmallCaps', 'ITCStoneSerifStdBold', 'Palatino', Georgia, serif",
                    "font-size": "46",
                    "font-weight": "700",
                    fill: "#0E0A08",
                    "{layout.right_scale}"
                }
                foreignObject {
                    x: "126",
                    y: "748",
                    width: "561",
                    height: "114",
                    for card_id in [card.id] {
                        div {
                            key: "pend-lore-box-{card_id}",
                            "data-card-id": "{card_id}",
                            class: "ygo-lore-box ygo-pendulum-lore",
                            style: "{pend_inline_style}",
                            PsctBlocksView {
                                raw_text: document.raw_text.clone(),
                                blocks: pend_indexed.clone(),
                                visual_steps: Rc::clone(&visual_steps),
                                show_clause_badges: false,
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
                }
            }

            // 8. Monster Type Header `[Psychic/Effect]`, `[Warrior/Synchro/Effect]`, etc.
            if let Some(type_line) = layout.monster_type_line {
                text {
                    x: "63",
                    y: "913",
                    "font-family": "'StoneSerifITCTTBold-ArtificialSC', 'ITCStoneSerifStdBold', 'Cinzel', 'Palatino', serif",
                    "font-size": "23",
                    "font-weight": "700",
                    "letter-spacing": "0.2",
                    fill: "#0E0A08",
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
                        class: "{lore_div_cls}",
                        style: "{lore_inline_style}",
                        PsctBlocksView {
                            raw_text: document.raw_text.clone(),
                            blocks: monster_indexed.clone(),
                            visual_steps: Rc::clone(&visual_steps),
                            show_clause_badges: false,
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
                    x: "749",
                    y: "1105",
                    "text-anchor": "end",
                    "font-family": "'MatrixBoldSmallCaps', 'ITCStoneSerifStdBold', 'Palatino', Georgia, serif",
                    "font-size": "26.5",
                    "font-weight": "700",
                    "letter-spacing": "0.6",
                    fill: "#0E0A08",
                    "{footer_stat}"
                }
            }

            // 11. Series 10 Footer Typography (`alixsep/yugilife` coordinates: serialCode x=36,y=1148; edition x=156,y=1148)
            text {
                class: "ygo-serial-code-text",
                x: "36",
                y: "1148",
                "font-family": "'Stone Serif ITC Semi', 'ITCStoneSerifMedium', 'Palatino', Georgia, serif",
                "font-size": "17",
                "font-weight": "600",
                fill: "{footer_text_hex}",
                "{layout.passcode_str}"
            }
            text {
                class: "ygo-edition-text",
                x: "156",
                y: "1148",
                "font-family": "'Stone Serif ITC Semi', 'ITCStoneSerifStdBold', 'Palatino', Georgia, serif",
                "font-size": "17",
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
    fn fit_lore_box_typography_preserves_readable_sizes_and_scroll_floor() {
        let index = CardIndex::builtin_demo_index();

        // Dark Magician (Normal Monster, short flavor text)
        let dm = index.get_card(46986414).expect("Dark Magician");
        let dm_doc = compile_card(dm, Some(&index));
        let dm_layout = compute_card_svg_layout(dm);
        let (dm_px, dm_lh) = fit_lore_box_typography(
            &dm_doc.monster_blocks,
            &dm_doc.raw_text,
            689.0,
            150.0,
            dm_layout.lore_box.font_size_px.clamp(28.0, 32.5),
            26.5,
        );
        assert!(
            dm_px >= 32.0,
            "Dark Magician flavor text should render at >= 32px SVG units, got {dm_px}"
        );
        assert!(dm_lh >= 1.24);

        // Red-Eyes Dark Dragoon (dense 5-effect Fusion Monster)
        let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
        let dragoon_doc = compile_card(dragoon, Some(&index));
        let dragoon_layout = compute_card_svg_layout(dragoon);
        let (dragoon_px, dragoon_lh) = fit_lore_box_typography(
            &dragoon_doc.monster_blocks,
            &dragoon_doc.raw_text,
            689.0,
            150.0,
            dragoon_layout.lore_box.font_size_px.clamp(26.5, 32.0),
            26.5,
        );
        assert!(
            dragoon_px >= 26.5,
            "Dense effect monster must clamp at readable >= 26.5px floor (to scroll), got {dragoon_px}"
        );
        assert!(dragoon_lh >= 1.20);

        // Astrograph Sorcerer (Pendulum Effect + Monster Effect)
        let astro = index.get_card(76794549).expect("Astrograph Sorcerer");
        let astro_doc = compile_card(astro, Some(&index));
        let (pend_px, _) = fit_lore_box_typography(
            &astro_doc.pendulum_blocks,
            &astro_doc.raw_text,
            561.0,
            114.0,
            26.5,
            24.5,
        );
        assert!(
            pend_px >= 24.5,
            "Pendulum lore box must clamp at readable >= 24.5px floor, got {pend_px}"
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
        assert!(p1.contains("data-card-id='1000'"));
        assert!(p2.contains("data-card-id='1360'"));

        // Hover preview mode (`min_px = 12.5`) scales dense effects down so they fit without scrollbars
        let index = CardIndex::builtin_demo_index();
        let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
        let dragoon_doc = compile_card(dragoon, Some(&index));
        let (hover_px, hover_lh) = fit_lore_box_typography(
            &dragoon_doc.monster_blocks,
            &dragoon_doc.raw_text,
            689.0,
            150.0,
            26.5,
            12.5,
        );
        assert!((12.5..26.5).contains(&hover_px));
        assert!((1.06..=1.22).contains(&hover_lh));
    }
}
