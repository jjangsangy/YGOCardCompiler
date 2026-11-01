pub mod card_svg;
pub mod card_tile;
pub mod duel_board;
pub mod filter_panel;
pub mod psct_inspector;
pub mod requirement_drawer;

use ygo_psct_core::query::CardQuery;
use ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url;
use ygo_psct_core::svg_card::{
    resolve_frame_style, resolve_orb_style, resolve_property_icon_badge,
};
use ygo_psct_core::types::{ArtPointer, Attribute, CardType, Race};
use ygo_psct_core::visualizer::{is_simultaneous_conjunction, StepTiming, VisualStep};
use ygo_psct_core::yugilife::build_yugilife_placeholder_artwork_data_uri;

/// Returns the authentic 3D Attribute / Spell / Trap orb asset URL for UI headers and tiles.
pub fn resolve_ui_orb_asset_url(card_type_bits: u32, attribute_bits: u32) -> &'static str {
    resolve_orb_style(
        CardType::from_bits_truncate(card_type_bits),
        Attribute::from_bits_truncate(attribute_bits),
    )
    .orb_asset_url
}

/// Returns `(property_name, property_symbol, icon_asset_url)` for Quick-Play, Counter, Continuous,
/// Field, Equip, or Ritual Spells/Traps so UI headers and card tiles display the official property icon.
pub fn resolve_ui_property_badge(
    card_type_bits: u32,
) -> Option<(&'static str, &'static str, &'static str)> {
    resolve_property_icon_badge(CardType::from_bits_truncate(card_type_bits))
}

/// Synchronously resolves the remote `images.ygoprodeck.com` cropped artwork URL (`O(1)`)
/// governed by the 15 cards/second rate limiter.
pub fn resolve_card_art_url_from_ptr(card_id: u32, _art: Option<ArtPointer>) -> Option<String> {
    ygoprodeck_cropped_art_url(card_id)
}

/// Generates a non-copyrighted procedural `yugilife` SVG placeholder Data URI for a card
/// while queued in the 15 cards/second rate limiter or when a custom/unavailable passcode is used.
pub fn resolve_card_placeholder_url(card_id: u32, card_type_bits: u32) -> String {
    let style = resolve_frame_style(CardType::from_bits_truncate(card_type_bits));
    build_yugilife_placeholder_artwork_data_uri(card_id, style.primary_hex, style.secondary_hex)
}

/// Formats a clean, player-friendly card subtitle for browser lists and related card grids.
pub fn format_card_subtitle(
    card_type_bits: u32,
    attribute_bits: u32,
    race_bits: u64,
    level: u32,
    atk: i32,
    def: i32,
) -> String {
    let ct = CardType::from_bits_truncate(card_type_bits);
    if ct.is_spell() || ct.is_trap() {
        let kind = if ct.is_spell() { "Spell" } else { "Trap" };
        if let Some((prop_name, prop_sym, _)) = resolve_property_icon_badge(ct) {
            format!("{kind} • {prop_name} {prop_sym}")
        } else {
            format!("{kind} • Normal")
        }
    } else {
        let attr = Attribute::from_bits_truncate(attribute_bits).display_name();
        let race = Race::from_bits_truncate(race_bits).display_name();
        let lv = level & 0xFF;
        let atk_str = if atk < 0 {
            "?".to_string()
        } else {
            atk.to_string()
        };
        if ct.contains(CardType::LINK) {
            format!("{attr} • {race} • ATK {atk_str} • LINK-{lv}")
        } else {
            let def_str = if def < 0 {
                "?".to_string()
            } else {
                def.to_string()
            };
            let lv_prefix = if ct.contains(CardType::XYZ) {
                "Rk"
            } else {
                "Lv"
            };
            format!("{attr} • {race} • {lv_prefix} {lv} • {atk_str}/{def_str}")
        }
    }
}

/// Represents an active `CardQuery` selected by clicking an entity span, requirement badge,
/// visual step filter, or quick ruling preset in the Dioxus UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveRequirementQuery {
    pub label: String,
    pub rule_note: String,
    pub query: CardQuery,
}

pub fn describe_frame_tag(bits: u32) -> &'static str {
    let ct = CardType::from_bits_truncate(bits);
    if ct.is_spell() {
        "SPELL"
    } else if ct.is_trap() {
        "TRAP"
    } else if ct.is_pendulum() {
        "PENDULUM"
    } else if ct.contains(CardType::LINK) {
        "LINK"
    } else if ct.contains(CardType::XYZ) {
        "XYZ"
    } else if ct.contains(CardType::SYNCHRO) {
        "SYNCHRO"
    } else if ct.contains(CardType::FUSION) {
        "FUSION"
    } else if ct.contains(CardType::RITUAL) {
        "RITUAL"
    } else if ct.contains(CardType::TOKEN) {
        "TOKEN"
    } else if ct.contains(CardType::EFFECT) {
        "EFFECT"
    } else {
        "NORMAL"
    }
}

/// Computes the highlighted step range `(start_idx, count)` when a clause or step is selected,
/// automatically grouping simultaneous conjunction steps (`, and if you do,`, `, also`).
pub fn resolve_highlighted_step_range(
    steps: &[VisualStep],
    start_index: usize,
    count: usize,
) -> (usize, usize) {
    if steps.is_empty() {
        return (0, 0);
    }
    let valid_start = start_index.min(steps.len() - 1);
    let mut valid_count = count.max(1).min(steps.len() - valid_start);

    if valid_count == 1
        && valid_start + 1 < steps.len()
        && steps[valid_start].timing == StepTiming::Resolution
        && is_simultaneous_conjunction(steps[valid_start + 1].conjunction)
    {
        valid_count = 2;
    }

    (valid_start, valid_count)
}
