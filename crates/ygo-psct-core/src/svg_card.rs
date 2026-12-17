use crate::types::{Attribute, CardData, CardType, LinkMarkers};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::visual_audit::{
    audit_card_visual_similarity, audit_title_typography, composite_card_from_frame_assets,
    compute_frame_texture_variance_ratio, compute_patch_ssim, compute_property_icon_similarity,
    lerp_pixel, parse_hex_rgb, pixel_luminance, synthesize_bracket_strip, synthesize_card_artwork,
    synthesize_card_rgb, synthesize_frame_template, synthesize_link_arrow_rgb, synthesize_orb_rgba,
    synthesize_property_icon_rgba, synthesize_star_rgba, RgbImage, TitleTypographyAudit,
    VisualAuditReport,
};
use crate::yugilife::yugilife_assets;
use serde::Serialize;

/// Frame color palette, procedural `alixsep/yugilife` Series-10 template metadata & SVG data URI,
/// and text contrast settings derived from `CardType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FrameStyle {
    pub frame_variant: &'static str,
    pub yugilife_frame_preset: &'static str,
    pub yugilife_effect_box_preset: &'static str,
    pub frame_asset_url: &'static str,
    pub primary_hex: &'static str,
    pub secondary_hex: &'static str,
    pub marble_highlight_hex: &'static str,
    pub marble_shadow_hex: &'static str,
    pub border_hex: &'static str,
    pub outer_rim_light_hex: &'static str,
    pub outer_rim_dark_hex: &'static str,
    pub title_hex: &'static str,
    pub lore_bg_hex: &'static str,
    pub lore_border_hex: &'static str,
    pub lore_inner_border_hex: &'static str,
    pub is_pendulum: bool,
    pub is_xyz: bool,
    pub is_link: bool,
    pub is_token: bool,
    pub is_normal_monster: bool,
}

/// 3D Attribute or Spell/Trap sphere orb color, micro-label, center Kanji glyph, and authentic sprite URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OrbStyle {
    pub orb_asset_url: &'static str,
    pub fill_hex: &'static str,
    pub highlight_hex: &'static str,
    pub shadow_hex: &'static str,
    pub label: &'static str,
    pub kanji: &'static str,
}

/// Segment of a card title formatted in small-caps title typography
/// (tall word-initial capital letters + slightly shorter uppercase small-caps).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TitleSegment {
    pub text: String,
    pub is_small_cap: bool,
}

/// Authentic Spell/Trap bracket header (`[TRAP CARD]`, `[SPELL CARD ⚡]`, etc.) and official sprite URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SpellTrapBracketHeader {
    pub is_spell: bool,
    pub base_word: &'static str,
    pub property_name: Option<&'static str>,
    pub property_icon: Option<&'static str>,
    pub bracket_asset_url: &'static str,
    pub property_icon_asset_url: Option<&'static str>,
}

/// Artwork viewport coordinates within `viewBox="0 0 813 1185"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ArtworkViewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub center_y: i32,
}

/// Ornate double-framed Lore Box geometry and dynamic book-serif typography sizing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LoreBoxGeometry {
    pub outer_x: i32,
    pub outer_y: i32,
    pub outer_width: i32,
    pub outer_height: i32,
    pub inner_x: i32,
    pub inner_y: i32,
    pub inner_width: i32,
    pub inner_height: i32,
    pub font_size_px: f32,
    pub line_height: f32,
}

/// Level or Rank 3D star orb geometry and sprite URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StarOrbGeometry {
    pub index: u8,
    pub cx: i32,
    pub cy: i32,
    pub r: i32,
    pub star_asset_url: &'static str,
    pub bg_hex: &'static str,
    pub stroke_hex: &'static str,
    pub star_fill_hex: &'static str,
}

/// Directional Link Arrow polygon and sprite geometry around the artwork frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LinkArrowGeometry {
    pub marker: LinkMarkers,
    pub cx: i32,
    pub cy: i32,
    pub text_y: i32,
    pub symbol: &'static str,
    pub points: &'static str,
    pub sprite_url: &'static str,
    pub inactive_sprite_url: &'static str,
    pub img_x: i32,
    pub img_y: i32,
    pub img_w: i32,
    pub img_h: i32,
    pub active: bool,
    pub fill_hex: &'static str,
    pub stroke_hex: &'static str,
}

/// Complete precalculated vector/hybrid card geometry and style model consumed by both
/// the declarative Dioxus `CardSvgView` RSX component and headless SVG / visual similarity tests.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardSvgLayout {
    pub card_id: u32,
    pub passcode_str: String,
    pub frame: FrameStyle,
    pub orb: OrbStyle,
    pub title_segments: Vec<TitleSegment>,
    pub title_target_width: f32,
    pub title_scale_x: f32,
    pub spell_trap_property: Option<&'static str>,
    pub spell_trap_bracket: Option<SpellTrapBracketHeader>,
    pub stars: Vec<StarOrbGeometry>,
    pub artwork: ArtworkViewport,
    pub lore_box: LoreBoxGeometry,
    pub link_arrows: Vec<LinkArrowGeometry>,
    pub left_scale: u8,
    pub right_scale: u8,
    pub monster_type_line: Option<String>,
    pub footer_stat_line: Option<String>,
}

pub fn resolve_frame_style(ct: CardType) -> FrameStyle {
    let assets = yugilife_assets();
    let is_pendulum = ct.is_pendulum();
    let is_xyz = ct.contains(CardType::XYZ);
    let is_link = ct.contains(CardType::LINK);
    let is_token = ct.contains(CardType::TOKEN);
    let is_normal_monster = ct.is_monster()
        && ct.contains(CardType::NORMAL)
        && !ct.contains(CardType::EFFECT)
        && !is_token;

    let is_synchro = ct.contains(CardType::SYNCHRO);
    let is_fusion = ct.contains(CardType::FUSION);
    let is_ritual = ct.contains(CardType::RITUAL);
    let is_effect = ct.contains(CardType::EFFECT);

    let (
        frame_variant,
        yugilife_frame_preset,
        yugilife_effect_box_preset,
        frame_asset_url,
        primary_hex,
        secondary_base_hex,
        marble_highlight_hex,
        marble_shadow_hex,
        lore_bg_hex,
    ) = match (
        ct.is_spell(),
        ct.is_trap(),
        is_token,
        is_link,
        is_pendulum,
        is_xyz,
        is_synchro,
        is_fusion,
        is_ritual,
        is_normal_monster,
        is_effect,
    ) {
        (true, _, _, _, _, _, _, _, _, _, _) => (
            "spell",
            "spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_spell.as_str(),
            "#129582",
            "#0D7F6E",
            "#2DB5A0",
            "#075E51",
            "#B6D8D1",
        ),
        (_, true, _, _, _, _, _, _, _, _, _) => (
            "trap",
            "trap-frame-s10",
            "trap-effect-box-s10",
            assets.frame_trap.as_str(),
            "#AC2977",
            "#9A1E69",
            "#CC4A96",
            "#7A1453",
            "#E6C4D7",
        ),
        (_, _, true, _, _, _, _, _, _, _, _) => (
            "token",
            "token-frame-s10",
            "token-effect-box-s10",
            assets.frame_token.as_str(),
            "#707888",
            "#565E6E",
            "#949EAE",
            "#3E4554",
            "#E2E5EB",
        ),
        (_, _, _, true, _, _, _, _, _, _, _) => (
            "link",
            "link-frame-s10",
            "link-effect-box-s10",
            assets.frame_link.as_str(),
            "#19509C",
            "#103975",
            "#326EC2",
            "#0B2754",
            "#DAE4F2",
        ),
        (_, _, _, _, true, true, _, _, _, _, _) => (
            "pendulum-xyz",
            "xyz-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_xyz.as_str(),
            "#1C1F2B",
            "#129582",
            "#363C52",
            "#07080D",
            "#DCEAE6",
        ),
        (_, _, _, _, true, _, true, _, _, _, _) => (
            "pendulum-synchro",
            "synchro-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_synchro.as_str(),
            "#EBEDF2",
            "#129582",
            "#FFFFFF",
            "#B0B7C6",
            "#DCEAE6",
        ),
        (_, _, _, _, true, _, _, true, _, _, _) => (
            "pendulum-fusion",
            "fusion-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_fusion.as_str(),
            "#7A469C",
            "#129582",
            "#9862BA",
            "#482066",
            "#DCEAE6",
        ),
        (_, _, _, _, true, _, _, _, true, _, _) => (
            "pendulum-ritual",
            "ritual-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_ritual.as_str(),
            "#4E74BC",
            "#129582",
            "#6E94D8",
            "#274480",
            "#DCEAE6",
        ),
        (_, _, _, _, true, _, _, _, _, true, _) => (
            "pendulum-normal",
            "normal-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_normal.as_str(),
            "#C39B55",
            "#129582",
            "#DAB670",
            "#936D2E",
            "#DCEAE6",
        ),
        (_, _, _, _, true, _, _, _, _, _, _) => (
            "pendulum-effect",
            "effect-frame-s10+spell-frame-s10",
            "spell-effect-box-s10",
            assets.frame_pendulum_effect.as_str(),
            "#BE6428",
            "#129582",
            "#D88044",
            "#843A0E",
            "#DCEAE6",
        ),
        (_, _, _, _, false, true, _, _, _, _, _) => (
            "xyz",
            "xyz-frame-s10",
            "xyz-effect-box-s10",
            assets.frame_xyz.as_str(),
            "#1C1F2B",
            "#10121A",
            "#363C52",
            "#07080D",
            "#E2E5EC",
        ),
        (_, _, _, _, false, _, true, _, _, _, _) => (
            "synchro",
            "synchro-frame-s10",
            "synchro-effect-box-s10",
            assets.frame_synchro.as_str(),
            "#EBEDF2",
            "#CFD4DE",
            "#FFFFFF",
            "#B0B7C6",
            "#F2F4F8",
        ),
        (_, _, _, _, false, _, _, true, _, _, _) => (
            "fusion",
            "fusion-frame-s10",
            "fusion-effect-box-s10",
            assets.frame_fusion.as_str(),
            "#7A469C",
            "#5F3180",
            "#9862BA",
            "#482066",
            "#E5D7EE",
        ),
        (_, _, _, _, false, _, _, _, true, _, _) => (
            "ritual",
            "ritual-frame-s10",
            "ritual-effect-box-s10",
            assets.frame_ritual.as_str(),
            "#4E74BC",
            "#385BA0",
            "#6E94D8",
            "#274480",
            "#DCE6F5",
        ),
        (_, _, _, _, false, _, _, _, _, _, true) => (
            "effect",
            "effect-frame-s10",
            "effect-box-s10",
            assets.frame_effect.as_str(),
            "#BE6428",
            "#A34E18",
            "#D88044",
            "#843A0E",
            "#EFE0D1",
        ),
        _ => (
            "normal",
            "normal-frame-s10",
            "normal-effect-box-s10",
            assets.frame_normal.as_str(),
            "#C39B55",
            "#B28842",
            "#DAB670",
            "#936D2E",
            "#EDE0CD",
        ),
    };

    let secondary_hex = if is_pendulum {
        "#129582"
    } else {
        secondary_base_hex
    };

    // On official Series-10 cards (and yugilife), ONLY Spell, Trap, Xyz, and Link frames use white title ink (#FFFFFF).
    // Normal, Effect, Fusion, Synchro, Ritual, Token, and Pendulum frames use deep black ink (#110C08).
    let title_hex = if is_xyz || is_link || ct.is_spell() || ct.is_trap() {
        "#FFFFFF"
    } else {
        "#110C08"
    };

    FrameStyle {
        frame_variant,
        yugilife_frame_preset,
        yugilife_effect_box_preset,
        frame_asset_url,
        primary_hex,
        secondary_hex,
        marble_highlight_hex,
        marble_shadow_hex,
        border_hex: "#3E4257",
        outer_rim_light_hex: "#6C748B",
        outer_rim_dark_hex: "#1A1D2C",
        title_hex,
        lore_bg_hex,
        lore_border_hex: "#DF9F38",
        lore_inner_border_hex: "#AD490B",
        is_pendulum,
        is_xyz,
        is_link,
        is_token,
        is_normal_monster,
    }
}

/// Resolves the 3D Attribute / Spell / Trap orb procedural SVG data URI, palette, label, and Kanji from `(card_type, attribute)`.
pub fn resolve_orb_style(card_type: CardType, attr: Attribute) -> OrbStyle {
    let assets = yugilife_assets();
    let primary_attr = Attribute::from_bits_retain(attr.bits() & attr.bits().wrapping_neg());
    let (orb_asset_url, fill_hex, highlight_hex, shadow_hex, label, kanji) =
        match (card_type.is_spell(), card_type.is_trap(), primary_attr) {
            (true, _, _) => (
                assets.orb_spell.as_str(),
                "#128574",
                "#5CE6CF",
                "#04362E",
                "SPELL",
                "魔",
            ),
            (_, true, _) => (
                assets.orb_trap.as_str(),
                "#8E2060",
                "#EC6AB8",
                "#360624",
                "TRAP",
                "罠",
            ),
            (_, _, Attribute::DARK) => (
                assets.orb_dark.as_str(),
                "#63228E",
                "#B86CD9",
                "#1F0538",
                "DARK",
                "闇",
            ),
            (_, _, Attribute::LIGHT) => (
                assets.orb_light.as_str(),
                "#C9961A",
                "#FFF099",
                "#5C3E04",
                "LIGHT",
                "光",
            ),
            (_, _, Attribute::EARTH) => (
                assets.orb_earth.as_str(),
                "#5A3E28",
                "#A88464",
                "#24160C",
                "EARTH",
                "地",
            ),
            (_, _, Attribute::WATER) => (
                assets.orb_water.as_str(),
                "#1474AE",
                "#6EC8F5",
                "#052C47",
                "WATER",
                "水",
            ),
            (_, _, Attribute::FIRE) => (
                assets.orb_fire.as_str(),
                "#C8281C",
                "#FF846E",
                "#4A0A05",
                "FIRE",
                "炎",
            ),
            (_, _, Attribute::WIND) => (
                assets.orb_wind.as_str(),
                "#218E46",
                "#7AE59C",
                "#083818",
                "WIND",
                "風",
            ),
            (_, _, Attribute::DIVINE) => (
                assets.orb_divine.as_str(),
                "#B47B18",
                "#FFE680",
                "#4A2E04",
                "DIVINE",
                "神",
            ),
            _ => (
                assets.orb_dark.as_str(),
                "#475569",
                "#94A3B8",
                "#1E293B",
                "?",
                "？",
            ),
        };
    OrbStyle {
        orb_asset_url,
        fill_hex,
        highlight_hex,
        shadow_hex,
        label,
        kanji,
    }
}

pub fn resolve_orb(card: &CardData) -> OrbStyle {
    resolve_orb_style(card.card_type, card.attribute)
}

/// Splits a card name into small-caps title segments where initial uppercase letters
/// stay full height (`is_small_cap = false`) and lowercase letters are uppercased (`is_small_cap = true`).
pub fn segment_title_small_caps(title: &str) -> Vec<TitleSegment> {
    let mut segments: Vec<TitleSegment> = Vec::new();
    for ch in title.chars() {
        let is_sc = ch.is_ascii_lowercase();
        let rendered_ch = ch.to_ascii_uppercase();
        if let Some(last) = segments.last_mut() {
            if last.is_small_cap == is_sc || !ch.is_alphabetic() {
                last.text.push(rendered_ch);
                continue;
            }
        }
        segments.push(TitleSegment {
            text: rendered_ch.to_string(),
            is_small_cap: is_sc,
        });
    }
    segments
}

/// Card title font size in SVG `viewBox` units, calibrated so YGOCardTitle's cap height matches
/// the Series-10 title slot (`~42px` cap height inside the `y=48..134` clip).
pub const TITLE_FONT_SIZE_PX: f32 = 60.0;

/// Horizontal condensation applied to the OFL-derived YGOCardTitle face so its advance widths
/// track the compact Series-10 title face without changing cap height.
pub const TITLE_HORIZONTAL_SCALE: f32 = 0.82;

/// Glyph advance in `em` units for the OFL-derived YGOCardTitle face, with Noto Serif Greek
/// fallback metrics for Greek symbols used in card names (e.g. PSY-Framelord Ω).
#[inline]
fn title_char_advance_em(ch: char) -> f32 {
    match ch {
        ' ' => 0.364160,
        '!' => 0.339397,
        '"' => 0.493801,
        '#' => 0.528760,
        '$' => 0.463211,
        '%' => 0.416599,
        '&' => 0.640921,
        '\'' => 0.288415,
        '(' => 0.375813,
        ')' => 0.375813,
        '*' => 0.680251,
        '+' => 0.680251,
        ',' => 0.339397,
        '-' => 0.425339,
        '.' => 0.339397,
        '/' => 0.485061,
        '0' => 0.677337,
        '1' => 0.677337,
        '2' => 0.677337,
        '3' => 0.677337,
        '4' => 0.677337,
        '5' => 0.677337,
        '6' => 0.677337,
        '7' => 0.677337,
        '8' => 0.677337,
        '9' => 0.677337,
        ':' => 0.339397,
        ';' => 0.339397,
        '<' => 0.485061,
        '=' => 0.789499,
        '>' => 0.485061,
        '?' => 0.518564,
        '@' => 0.945359,
        'A' => 0.734146,
        'B' => 0.703557,
        'C' => 0.671511,
        'D' => 0.805522,
        'E' => 0.623442,
        'F' => 0.607419,
        'G' => 0.820088,
        'H' => 0.820088,
        'I' => 0.388923,
        'J' => 0.425339,
        'K' => 0.753083,
        'L' => 0.571003,
        'M' => 0.983232,
        'N' => 0.806978,
        'O' => 0.823001,
        'P' => 0.722493,
        'Q' => 0.823001,
        'R' => 0.716667,
        'S' => 0.576829,
        'T' => 0.677337,
        'U' => 0.789499,
        'V' => 0.686077,
        'W' => 1.117243,
        'X' => 0.728320,
        'Y' => 0.674424,
        'Z' => 0.610332,
        '[' => 0.345224,
        '\\' => 0.361247,
        ']' => 0.345224,
        '^' => 0.485061,
        '_' => 0.607419,
        '`' => 0.317547,
        'a' => 0.645291,
        'b' => 0.619072,
        'c' => 0.594309,
        'd' => 0.706470,
        'e' => 0.553523,
        'f' => 0.538957,
        'g' => 0.718123,
        'h' => 0.718123,
        'i' => 0.353963,
        'j' => 0.386009,
        'k' => 0.661314,
        'l' => 0.508367,
        'm' => 0.853591,
        'n' => 0.707927,
        'o' => 0.721037,
        'p' => 0.636551,
        'q' => 0.721037,
        'r' => 0.630725,
        's' => 0.514194,
        't' => 0.598679,
        'u' => 0.691904,
        'v' => 0.605962,
        'w' => 0.967209,
        'x' => 0.640921,
        'y' => 0.594309,
        'z' => 0.543327,
        '{' => 0.671511,
        '|' => 0.677337,
        '}' => 1.369241,
        '~' => 0.425339,
        '¡' => 0.538957,
        '¢' => 0.538957,
        '£' => 0.538957,
        '¤' => 0.538957,
        '¥' => 0.624898,
        '¦' => 0.393293,
        '§' => 0.538957,
        '¨' => 0.439905,
        '©' => 0.476321,
        'ª' => 0.538957,
        '«' => 0.485061,
        '¬' => 0.528760,
        '®' => 0.932249,
        '¯' => 0.364160,
        '°' => 0.538957,
        '±' => 0.000000,
        '²' => 0.000000,
        '³' => 0.000000,
        '´' => 0.317547,
        'µ' => 0.681707,
        '¶' => 0.538957,
        '·' => 0.538957,
        '¸' => 0.305894,
        '¹' => 0.000000,
        'º' => 0.538957,
        '»' => 0.485061,
        '¼' => 0.000000,
        '½' => 0.000000,
        '¾' => 0.000000,
        '¿' => 0.518564,
        'À' => 0.538957,
        'Á' => 0.538957,
        'Â' => 0.457385,
        'Ã' => 0.538957,
        'Ä' => 0.568089,
        'Å' => 0.559350,
        'Æ' => 0.483604,
        'Ç' => 0.476321,
        'È' => 0.335027,
        'É' => 0.538957,
        'Ê' => 0.386009,
        'Ë' => 0.538957,
        'Ì' => 0.000000,
        'Í' => 0.463211,
        'Î' => 0.610332,
        'Ï' => 0.608875,
        'Ð' => 0.818631,
        'Ñ' => 0.538957,
        'Ò' => 0.335027,
        'Ó' => 0.630725,
        'Ô' => 0.860874,
        'Õ' => 0.538957,
        'Ö' => 0.538957,
        '×' => 0.000000,
        'Ø' => 0.619072,
        'Ù' => 0.364160,
        'Ú' => 0.310264,
        'Û' => 0.485061,
        'Ü' => 0.538957,
        'Ý' => 0.000000,
        'Þ' => 0.747256,
        'ß' => 0.514194,
        'à' => 0.645291,
        'á' => 0.645291,
        'â' => 0.645291,
        'ã' => 0.645291,
        'ä' => 0.645291,
        'å' => 0.645291,
        'æ' => 0.783672,
        'ç' => 0.594309,
        'è' => 0.553523,
        'é' => 0.553523,
        'ê' => 0.553523,
        'ë' => 0.553523,
        'ì' => 0.353963,
        'í' => 0.353963,
        'î' => 0.353963,
        'ï' => 0.353963,
        'ð' => 0.716667,
        'ñ' => 0.707927,
        'ò' => 0.721037,
        'ó' => 0.721037,
        'ô' => 0.721037,
        'õ' => 0.721037,
        'ö' => 0.721037,
        '÷' => 0.339397,
        'ø' => 0.731233,
        'ù' => 0.691904,
        'ú' => 0.691904,
        'û' => 0.691904,
        'ü' => 0.691904,
        'ý' => 0.000000,
        'þ' => 0.656944,
        'ÿ' => 0.594309,
        'ı' => 0.608875,
        'Ł' => 0.594309,
        'ł' => 0.528760,
        'Œ' => 0.000000,
        'œ' => 0.986145,
        'Š' => 0.000000,
        'š' => 0.000000,
        'Ÿ' => 0.000000,
        'Ž' => 0.000000,
        'ž' => 0.000000,
        'ƒ' => 0.425339,
        'ˆ' => 0.630725,
        'ˇ' => 0.483604,
        'ˉ' => 0.364160,
        '˘' => 0.436992,
        '˙' => 0.265108,
        '˚' => 0.313178,
        '˛' => 0.310264,
        '˜' => 0.860874,
        '˝' => 0.466125,
        'Δ' => 0.000000,
        'Ω' => 0.753000,
        'μ' => 0.681707,
        'π' => 0.656944,
        '‐' => 0.425339,
        '–' => 0.789499,
        '—' => 0.971579,
        '‘' => 0.288415,
        '’' => 0.288415,
        '‚' => 0.538957,
        '“' => 0.493801,
        '”' => 0.493801,
        '„' => 0.493801,
        '†' => 0.537500,
        '‡' => 0.538957,
        '•' => 0.538957,
        '…' => 1.09248,
        '‰' => 0.568089,
        '‹' => 0.538957,
        '›' => 0.538957,
        '⁄' => 0.538957,
        '™' => 0.538957,
        'Ω' => 0.543327,
        '∂' => 0.416599,
        '∆' => 0.000000,
        '∏' => 0.000000,
        '∑' => 0.000000,
        '−' => 0.434079,
        '∙' => 0.538957,
        '√' => 0.000000,
        '∞' => 0.538957,
        '∫' => 0.000000,
        '≈' => 0.000000,
        '≠' => 0.000000,
        '≤' => 0.339397,
        '≥' => 0.339397,
        '⋲' => 0.000000,
        '◊' => 0.000000,
        // Title stars supplied by YGOCardTitle (1160 design units = 1.16em).
        '★' | '☆' => 1.16,
        // Unmapped ASCII / Latin-ext fallbacks.
        _ if ch.is_ascii() => 0.600,
        '\u{0080}'..='\u{024F}' => 0.620,
        // Greek symbols not present in the title face use Noto Serif Greek fallback metrics.
        'α' => 0.639,
        'β' => 0.570,
        // Katakana middle dot used as a separator in Reactor card titles (browser fallback glyph).
        '・' => 1.000,
        _ => 1.000,
    }
}

/// Proportional glyph advance in SVG `viewBox` units calibrated against YGOCardTitle at
/// `TITLE_FONT_SIZE_PX` with `TITLE_HORIZONTAL_SCALE` condensation (and Noto Serif Greek
/// fallback metrics).
#[inline]
pub fn title_char_advance(ch: char) -> f32 {
    title_char_advance_em(ch) * TITLE_FONT_SIZE_PX * TITLE_HORIZONTAL_SCALE
}

/// Computes the natural title width and horizontal condensation factor
/// `(target_width_px, scale_x)` so wide card titles exceeding `604px` condense cleanly without
/// stretching narrower titles.
pub fn compute_title_width_and_scale(title: &str) -> (f32, f32) {
    let natural_w: f32 = title.chars().map(title_char_advance).sum();
    let clamped_natural_w = natural_w.max(80.0);
    let target_w = natural_w.clamp(90.0, 607.0);
    let scale_x = if natural_w > 604.0 {
        (604.0 / clamped_natural_w).clamp(0.28, 1.0)
    } else {
        1.0
    };
    (target_w, scale_x)
}

/// Returns `(property_name, property_symbol, icon_asset_url)` for non-Normal Spells & Traps
/// (`Quick-Play`, `Counter`, `Continuous`, `Field`, `Equip`, `Ritual`).
pub fn resolve_property_icon_badge(
    ct: CardType,
) -> Option<(&'static str, &'static str, &'static str)> {
    if !ct.is_spell() && !ct.is_trap() {
        return None;
    }
    let assets = yugilife_assets();
    let prop_bits = ct
        & (CardType::QUICKPLAY
            | CardType::COUNTER
            | CardType::CONTINUOUS
            | CardType::FIELD
            | CardType::EQUIP
            | CardType::RITUAL);
    match prop_bits {
        CardType::QUICKPLAY => Some(("Quick-Play", "⚡", assets.icon_quickplay.as_str())),
        CardType::COUNTER => Some(("Counter", "↩", assets.icon_counter.as_str())),
        CardType::CONTINUOUS => Some(("Continuous", "∞", assets.icon_continuous.as_str())),
        CardType::FIELD => Some(("Field", "✦", assets.icon_field.as_str())),
        CardType::EQUIP => Some(("Equip", "+", assets.icon_equip.as_str())),
        CardType::RITUAL => Some(("Ritual", "🔥", assets.icon_ritual.as_str())),
        _ => None,
    }
}

pub fn spell_trap_property_label(ct: CardType) -> &'static str {
    if ct.is_spell() {
        match resolve_property_icon_badge(ct).map(|(name, _, _)| name) {
            Some("Quick-Play") => "Spell Card / Quick-Play ⚡",
            Some("Continuous") => "Spell Card / Continuous ∞",
            Some("Equip") => "Spell Card / Equip +",
            Some("Field") => "Spell Card / Field ✦",
            Some("Ritual") => "Spell Card / Ritual 🔥",
            _ => "Spell Card / Normal",
        }
    } else {
        match resolve_property_icon_badge(ct).map(|(name, _, _)| name) {
            Some("Continuous") => "Trap Card / Continuous ∞",
            Some("Counter") => "Trap Card / Counter ↩",
            _ => "Trap Card / Normal",
        }
    }
}

pub fn resolve_spell_trap_bracket(ct: CardType) -> Option<SpellTrapBracketHeader> {
    if !ct.is_spell() && !ct.is_trap() {
        return None;
    }
    let assets = yugilife_assets();
    let is_spell = ct.is_spell();
    let base_word = if is_spell { "SPELL" } else { "TRAP" };
    let badge = resolve_property_icon_badge(ct);
    let bracket_asset_url = match (is_spell, badge.map(|(name, _, _)| name)) {
        (true, Some("Quick-Play")) => assets.bracket_spell_quickplay.as_str(),
        (true, Some("Continuous")) => assets.bracket_spell_continuous.as_str(),
        (true, Some("Equip")) => assets.bracket_spell_equip.as_str(),
        (true, Some("Field")) => assets.bracket_spell_field.as_str(),
        (true, Some("Ritual")) => assets.bracket_spell_ritual.as_str(),
        (true, _) => assets.bracket_spell_normal.as_str(),
        (false, Some("Continuous")) => assets.bracket_trap_continuous.as_str(),
        (false, Some("Counter")) => assets.bracket_trap_counter.as_str(),
        (false, _) => assets.bracket_trap_normal.as_str(),
    };

    Some(SpellTrapBracketHeader {
        is_spell,
        base_word,
        property_name: badge.map(|(n, _, _)| n),
        property_icon: badge.map(|(_, sym, _)| sym),
        bracket_asset_url,
        property_icon_asset_url: badge.map(|(_, _, url)| url),
    })
}

pub fn compute_star_orbs(card: &CardData, style: &FrameStyle) -> Vec<StarOrbGeometry> {
    if card.card_type.is_spell() || card.card_type.is_trap() || style.is_link || style.is_token {
        return Vec::new();
    }
    let assets = yugilife_assets();
    let count = card.level_or_rank().min(13);
    (0..count)
        .map(|i| {
            let cx = if count >= 13 {
                if style.is_xyz {
                    105 + (i as i32) * 50
                } else {
                    705 - (i as i32) * 50
                }
            } else if style.is_xyz {
                107 + (i as i32) * 54
            } else {
                702 - (i as i32) * 52
            };
            let star_asset_url = if style.is_xyz {
                assets.star_rank.as_str()
            } else {
                assets.star_level.as_str()
            };
            let bg_hex = if style.is_xyz { "#1E293B" } else { "#DF3B1A" };
            let star_fill_hex = if style.is_xyz { "#F4C430" } else { "#FFE033" };
            StarOrbGeometry {
                index: i,
                cx,
                cy: 166,
                r: 21,
                star_asset_url,
                bg_hex,
                stroke_hex: "#9E210A",
                star_fill_hex,
            }
        })
        .collect()
}

#[allow(clippy::type_complexity)]
pub fn compute_link_arrows(markers: LinkMarkers) -> Vec<LinkArrowGeometry> {
    let assets = yugilife_assets();
    let arrows: [(
        LinkMarkers,
        i32,
        i32,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        i32,
        i32,
        i32,
        i32,
    ); 8] = [
        (
            LinkMarkers::TOP_LEFT,
            106,
            224,
            "↖",
            "69,187 143,187 69,261",
            assets.arrow_top_left.as_str(),
            assets.arrow_inactive_top_left.as_str(),
            69,
            187,
            74,
            74,
        ),
        (
            LinkMarkers::TOP,
            406,
            196,
            "▲",
            "406,173 334,219 479,219",
            assets.arrow_top.as_str(),
            assets.arrow_inactive_top.as_str(),
            334,
            173,
            145,
            46,
        ),
        (
            LinkMarkers::TOP_RIGHT,
            708,
            224,
            "↗",
            "745,187 671,187 745,261",
            assets.arrow_top_right.as_str(),
            assets.arrow_inactive_top_right.as_str(),
            671,
            187,
            74,
            74,
        ),
        (
            LinkMarkers::LEFT,
            78,
            524,
            "◀",
            "56,524 101,454 101,595",
            assets.arrow_left.as_str(),
            assets.arrow_inactive_left.as_str(),
            56,
            454,
            45,
            141,
        ),
        (
            LinkMarkers::RIGHT,
            736,
            525,
            "▶",
            "759,525 714,454 714,596",
            assets.arrow_right.as_str(),
            assets.arrow_inactive_right.as_str(),
            714,
            454,
            45,
            142,
        ),
        (
            LinkMarkers::BOTTOM_LEFT,
            106,
            827,
            "↙",
            "69,864 143,864 69,790",
            assets.arrow_bottom_left.as_str(),
            assets.arrow_inactive_bottom_left.as_str(),
            69,
            790,
            74,
            74,
        ),
        (
            LinkMarkers::BOTTOM,
            408,
            854,
            "▼",
            "408,877 337,832 479,832",
            assets.arrow_bottom.as_str(),
            assets.arrow_inactive_bottom.as_str(),
            337,
            832,
            142,
            45,
        ),
        (
            LinkMarkers::BOTTOM_RIGHT,
            708,
            827,
            "↘",
            "745,864 671,864 745,790",
            assets.arrow_bottom_right.as_str(),
            assets.arrow_inactive_bottom_right.as_str(),
            671,
            790,
            74,
            74,
        ),
    ];

    arrows
        .iter()
        .map(
            |&(
                marker,
                cx,
                cy,
                symbol,
                points,
                sprite_url,
                inactive_sprite_url,
                img_x,
                img_y,
                img_w,
                img_h,
            )| {
                let active = markers.contains(marker);
                LinkArrowGeometry {
                    marker,
                    cx,
                    cy,
                    text_y: cy + 5,
                    symbol,
                    points,
                    sprite_url,
                    inactive_sprite_url,
                    img_x,
                    img_y,
                    img_w,
                    img_h,
                    active,
                    fill_hex: if active { "#EF4444" } else { "#334155" },
                    stroke_hex: if active { "#FDE047" } else { "#64748B" },
                }
            },
        )
        .collect()
}

pub fn format_monster_type_line(card: &CardData) -> String {
    let mut parts = Vec::new();
    let race_str = card.race.display_name();
    if !race_str.is_empty() {
        parts.push(race_str);
    }
    let ct = card.card_type;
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
            parts.push(label);
        }
    }
    if ct.contains(CardType::EFFECT) {
        parts.push("Effect");
    } else if ct.contains(CardType::NORMAL) && !ct.contains(CardType::TOKEN) {
        parts.push("Normal");
    }
    format!("[{}]", parts.join("/"))
}

/// Extracts the character length of the monster lore box portion of `desc`
/// (excluding any `[ Pendulum Effect ]` section on Pendulum monsters).
pub fn monster_lore_char_len(desc: &str) -> usize {
    let lower = desc.to_ascii_lowercase();
    for marker in [
        "[ monster effect ]",
        "[monster effect]",
        "[ flavor text ]",
        "[flavor text]",
    ] {
        if let Some(idx) = lower.find(marker) {
            return desc[idx + marker.len()..].trim().len();
        }
    }
    desc.trim().len()
}

/// Computes dynamic typography sizing for the `709x228` SVG lore box (`813x1185` viewBox).
/// Returns `(font_size_px, line_height)` calibrated so rendered card text is clearly readable
/// on screen (`~12px–15px` effective screen CSS px at ~0.455x SVG scale), while long card text
/// maintains a readable minimum font size (`>= 26.5px` SVG units) and scrolls vertically inside `.ygo-lore-box`.
pub fn compute_lore_typography(char_len: usize, is_monster: bool) -> (f32, f32) {
    if !is_monster {
        return if char_len <= 120 {
            (32.0, 1.26)
        } else if char_len <= 200 {
            (30.5, 1.25)
        } else if char_len <= 280 {
            (29.0, 1.24)
        } else if char_len <= 380 {
            (28.0, 1.23)
        } else if char_len <= 500 {
            (27.0, 1.22)
        } else {
            (26.5, 1.22)
        };
    }

    if char_len <= 75 {
        (32.5, 1.26)
    } else if char_len <= 160 {
        (30.0, 1.24)
    } else if char_len <= 220 {
        (28.5, 1.23)
    } else if char_len <= 300 {
        (27.5, 1.22)
    } else if char_len <= 420 {
        (27.0, 1.22)
    } else {
        (26.5, 1.22)
    }
}

pub fn compute_card_svg_layout(card: &CardData) -> CardSvgLayout {
    let frame = resolve_frame_style(card.card_type);
    let orb = resolve_orb(card);
    let title_segments = segment_title_small_caps(&card.name);
    let (title_target_width, title_scale_x) = compute_title_width_and_scale(&card.name);
    let spell_trap_property = if card.card_type.is_spell() || card.card_type.is_trap() {
        Some(spell_trap_property_label(card.card_type))
    } else {
        None
    };
    let spell_trap_bracket = resolve_spell_trap_bracket(card.card_type);
    let stars = compute_star_orbs(card, &frame);
    let (x, y, width, height) = if frame.is_pendulum {
        (55, 210, 703, 656)
    } else {
        (98, 218, 617, 617)
    };
    let artwork = ArtworkViewport {
        x,
        y,
        width,
        height,
        center_y: y + height / 2,
    };
    let lore_len = if card.card_type.is_monster() {
        monster_lore_char_len(&card.desc)
    } else {
        card.desc.len()
    };
    let (font_size_px, line_height) =
        compute_lore_typography(lore_len, card.card_type.is_monster());
    let lore_box = LoreBoxGeometry {
        outer_x: 44,
        outer_y: 880,
        outer_width: 725,
        outer_height: 244,
        inner_x: 52,
        inner_y: 888,
        inner_width: 709,
        inner_height: 228,
        font_size_px,
        line_height,
    };
    let link_arrows = if frame.is_link {
        compute_link_arrows(LinkMarkers::from_bits_truncate(card.def as u32))
    } else {
        Vec::new()
    };
    let monster_type_line = if card.card_type.is_monster() {
        Some(format_monster_type_line(card))
    } else {
        None
    };
    let footer_stat_line = if card.card_type.is_monster() {
        let atk_str = if card.atk < 0 {
            "?".to_string()
        } else {
            card.atk.to_string()
        };
        let right_stat = if frame.is_link {
            format!("LINK-{}", card.level_or_rank())
        } else if card.def < 0 {
            "DEF/?".to_string()
        } else {
            format!("DEF/{}", card.def)
        };
        Some(format!("ATK/{atk_str}  {right_stat}"))
    } else {
        None
    };

    CardSvgLayout {
        card_id: card.id,
        passcode_str: format!("{:08}", card.id),
        frame,
        orb,
        title_segments,
        title_target_width,
        title_scale_x,
        spell_trap_property,
        spell_trap_bracket,
        stars,
        artwork,
        lore_box,
        link_arrows,
        left_scale: card.left_scale(),
        right_scale: card.right_scale(),
        monster_type_line,
        footer_stat_line,
    }
}

pub fn ocg_circled_number(index: u8) -> &'static str {
    match index {
        1 => "①",
        2 => "②",
        3 => "③",
        4 => "④",
        5 => "⑤",
        6 => "⑥",
        7 => "⑦",
        8 => "⑧",
        9 => "⑨",
        10 => "⑩",
        _ => "●",
    }
}
