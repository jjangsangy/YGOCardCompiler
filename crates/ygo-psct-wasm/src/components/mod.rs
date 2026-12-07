pub mod bootcamp;
pub mod bootcamp_diagrams;
pub mod card_dossier;
pub mod card_hover_preview;
pub mod card_svg;
pub mod card_tile;
pub mod duel_board;
pub mod duel_board_aura;
pub mod expanded_section_modal;
pub mod filter_panel;
pub mod master_duel_badges;
pub mod psct_inspector;
pub mod requirement_drawer;
pub mod shortcuts_modal;

use std::cell::RefCell;
use std::collections::HashMap;
use ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url;
use ygo_psct_core::svg_card::{
    resolve_frame_style, resolve_orb_style, resolve_property_icon_badge,
};
use ygo_psct_core::types::{ArtPointer, Attribute, CardType, Race};
use ygo_psct_core::visualizer::{build_conjunction_playback_frames, VisualStep};
use ygo_psct_core::yugilife::build_yugilife_placeholder_artwork_data_uri;

thread_local! {
    static PLACEHOLDER_URL_CACHE: RefCell<HashMap<(u32, u32), String>> =
        RefCell::new(HashMap::with_capacity(256));
}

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
/// Memoized in a thread-local cache keyed by `(card_id, card_type_bits)` for $O(1)$ repeat renders.
pub fn resolve_card_placeholder_url(card_id: u32, card_type_bits: u32) -> String {
    PLACEHOLDER_URL_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(cached) = map.get(&(card_id, card_type_bits)) {
            return cached.clone();
        }
        if map.len() >= 2048 {
            map.clear();
        }
        let style = resolve_frame_style(CardType::from_bits_truncate(card_type_bits));
        let uri = build_yugilife_placeholder_artwork_data_uri(
            card_id,
            style.primary_hex,
            style.secondary_hex,
        );
        map.insert((card_id, card_type_bits), uri.clone());
        uri
    })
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

pub use ygo_psct_core::requirements::ActiveRequirementQuery;

/// Returns both the uppercase display tag (`"SPELL"`, `"TRAP"`, ...) and lowercase CSS slug
/// (`"spell"`, `"trap"`, ...) without heap-allocating via `.to_ascii_lowercase()`.
pub fn describe_frame_tag_and_slug(bits: u32) -> (&'static str, &'static str) {
    let ct = CardType::from_bits_truncate(bits);
    if ct.is_spell() {
        ("SPELL", "spell")
    } else if ct.is_trap() {
        ("TRAP", "trap")
    } else if ct.is_pendulum() {
        ("PENDULUM", "pendulum")
    } else if ct.contains(CardType::LINK) {
        ("LINK", "link")
    } else if ct.contains(CardType::XYZ) {
        ("XYZ", "xyz")
    } else if ct.contains(CardType::SYNCHRO) {
        ("SYNCHRO", "synchro")
    } else if ct.contains(CardType::FUSION) {
        ("FUSION", "fusion")
    } else if ct.contains(CardType::RITUAL) {
        ("RITUAL", "ritual")
    } else if ct.contains(CardType::TOKEN) {
        ("TOKEN", "token")
    } else if ct.contains(CardType::EFFECT) {
        ("EFFECT", "effect")
    } else {
        ("NORMAL", "normal")
    }
}

pub fn describe_frame_tag(bits: u32) -> &'static str {
    describe_frame_tag_and_slug(bits).0
}

/// Computes the highlighted step range `(start_idx, count)` when a clause or step is selected,
/// delegating directly to the compiler's canonical `build_conjunction_playback_frames` (`B4-14`).
pub fn resolve_highlighted_step_range(
    steps: &[VisualStep],
    start_index: usize,
    count: usize,
) -> (usize, usize) {
    if steps.is_empty() {
        return (0, 0);
    }
    let valid_start = start_index.min(steps.len() - 1);
    let valid_count = count.max(1).min(steps.len() - valid_start);
    let frames = build_conjunction_playback_frames(steps);
    let frame_for_start = frames.iter().find(|f| {
        let f_start = f.indices[0];
        let f_end = f_start + f.indices.len();
        valid_start >= f_start && valid_start < f_end
    });

    if valid_count == 1 {
        if let Some(frame) = frame_for_start {
            return (frame.indices[0], frame.indices.len());
        }
        return (valid_start, 1);
    }

    // Enforce temporal isolation for ANY multi-step selection (`B4-14`): never return a range
    // whose steps mix differing `phase_timing.delayed_execution` schedules.
    let slice = &steps[valid_start..valid_start + valid_count];
    let first_sched = slice[0].phase_timing.delayed_execution;
    let mixes_delayed_schedules = slice
        .iter()
        .any(|st| st.phase_timing.delayed_execution != first_sched);
    if mixes_delayed_schedules {
        if let Some(frame) = frame_for_start {
            return (frame.indices[0], frame.indices.len());
        }
        let same_prefix = slice
            .iter()
            .take_while(|st| st.phase_timing.delayed_execution == first_sched)
            .count()
            .max(1);
        return (valid_start, same_prefix);
    }

    (valid_start, valid_count)
}

#[cfg(test)]
mod tests {
    use super::resolve_highlighted_step_range;
    use ygo_psct_core::types::{CardType, ConjunctionKind};
    use ygo_psct_core::visualizer::{
        build_conjunction_playback_frames, ActionKind, MoveReason, StepTiming, VisualStep,
    };

    #[test]
    fn resolve_highlighted_step_range_groups_all_consecutive_simultaneous_resolution_steps() {
        // 1. Red-Eyes Dark Dragoon (#37818794) Effect ④:
        // Cost (Discard) -> Negate -> and if you do, Destroy -> and if you do, Gain 1000 ATK (3 simultaneous steps).
        let dragoon_text = "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.";
        let dragoon_doc = ygo_psct_core::compile_card_text(
            dragoon_text,
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let dragoon_steps: Vec<VisualStep> = dragoon_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let discard_idx = dragoon_steps
            .iter()
            .position(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard)
            })
            .expect("Dragoon Effect 4 Cost: Discard");
        let negate_idx = discard_idx + 1;

        assert_eq!(
            resolve_highlighted_step_range(&dragoon_steps, discard_idx, 1),
            (discard_idx, 1),
            "Cost step must NOT merge into following Resolution steps"
        );
        assert_eq!(
            resolve_highlighted_step_range(&dragoon_steps, negate_idx, 1),
            (negate_idx, 3),
            "Dragoon Effect 4 resolution must group all 3 simultaneous steps (Negate + Destroy + Gain ATK)"
        );

        // Invariant: for every index inside every playback frame (including non-leading indices
        // such as `1`, `4`, and `5` hit by `◀ Prev` or clicking a later row in `#visual-steps-list`),
        // `resolve_highlighted_step_range(_, idx, 1)` snaps to the exact canonical playback frame.
        let dragoon_frames = build_conjunction_playback_frames(&dragoon_steps);
        for frame in &dragoon_frames {
            let start = frame.indices[0];
            for &idx in &frame.indices {
                assert_eq!(
                    resolve_highlighted_step_range(&dragoon_steps, idx, 1),
                    (start, frame.indices.len()),
                    "resolve_highlighted_step_range must snap index {idx} to canonical frame ({start}, {})",
                    frame.indices.len()
                );
            }
        }
        assert_eq!(resolve_highlighted_step_range(&dragoon_steps, 1, 1), (0, 2));
        assert_eq!(
            resolve_highlighted_step_range(&dragoon_steps, negate_idx + 1, 1),
            (negate_idx, 3)
        );
        assert_eq!(
            resolve_highlighted_step_range(&dragoon_steps, negate_idx + 2, 1),
            (negate_idx, 3)
        );

        // Simulate `◀ Prev` stepping backward from `(0, 2)` around the entire Dragoon cycle:
        // `(0, 2)` -> wrap to last index -> `(3, 3)` -> `(2, 1)` -> `(0, 2)`.
        let mut cursor = resolve_highlighted_step_range(&dragoon_steps, 0, 1);
        let mut visited_backward = Vec::new();
        for _ in 0..dragoon_frames.len() {
            let prev_idx = if cursor.0 == 0 {
                dragoon_steps.len() - 1
            } else {
                cursor.0 - 1
            };
            cursor = resolve_highlighted_step_range(&dragoon_steps, prev_idx, 1);
            visited_backward.push(cursor);
        }
        let expected_backward: Vec<(usize, usize)> = dragoon_frames
            .iter()
            .rev()
            .map(|f| (f.indices[0], f.indices.len()))
            .collect();
        assert_eq!(
            visited_backward, expected_backward,
            "Stepping backward via Prev must visit canonical simultaneous frames in reverse order"
        );

        // 2. Crystal Wing Synchro Dragon (#50954680): 3 consecutive simultaneous resolution steps
        // (Negate -> and if you do, Destroy -> and if you do that, Gain ATK).
        let crystal_doc = ygo_psct_core::compile_card_text(
            "1 Tuner + 1+ non-Tuner Synchro Monsters\nOnce per turn, when another monster's effect is activated (Quick Effect): You can negate the activation, and if you do, destroy that monster, and if you do that, this card gains ATK equal to the destroyed monster's original ATK until the end of this turn.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let crystal_steps: Vec<VisualStep> = crystal_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let crystal_neg_idx = crystal_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Crystal Wing negate step");
        for frame in build_conjunction_playback_frames(&crystal_steps) {
            for &idx in &frame.indices {
                assert_eq!(
                    resolve_highlighted_step_range(&crystal_steps, idx, 1),
                    (frame.indices[0], frame.indices.len()),
                    "Crystal Wing index {idx} must snap to canonical simultaneous frame"
                );
            }
        }
        assert_eq!(
            resolve_highlighted_step_range(&crystal_steps, crystal_neg_idx, 1),
            (crystal_neg_idx, 3)
        );

        // 3. Toadally Awesome (#90809975): Negate -> and if you do, Destroy -> then Set.
        // Simultaneous grouping MUST stop before `, then` (sequential).
        let toad_doc = ygo_psct_core::compile_card_text(
            "2 Level 2 Aqua monsters\nOnce per turn, when your opponent activates a Spell/Trap Card, or monster effect (Quick Effect): You can send 1 Aqua monster from your hand or face-up field to the GY; negate the activation, and if you do, destroy that card, then you can Set it to your field.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let toad_steps: Vec<VisualStep> =
            toad_doc.all_visual_steps().into_iter().cloned().collect();
        let toad_neg_idx = toad_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Toadally Awesome negate step");
        assert_eq!(
            resolve_highlighted_step_range(&toad_steps, toad_neg_idx, 1),
            (toad_neg_idx, 2),
            "Simultaneous grouping must include AndIfYouDo Destroy and stop before sequential Then Set"
        );
        assert_eq!(
            resolve_highlighted_step_range(&toad_steps, toad_neg_idx + 1, 1),
            (toad_neg_idx, 2),
            "Selecting the chained Destroy step must snap back to the Negate+Destroy frame"
        );
        assert_eq!(
            resolve_highlighted_step_range(&toad_steps, toad_neg_idx + 2, 1),
            (toad_neg_idx + 2, 1),
            "Selecting the sequential Then Set step must NOT merge backward into Negate+Destroy"
        );
        assert_eq!(
            toad_steps[toad_neg_idx + 2].conjunction,
            Some(ConjunctionKind::Then)
        );
    }

    #[test]
    fn resolve_highlighted_step_range_merges_companion_material_and_temp_banish_steps() {
        // 1. Underworld Goddess of the Closed World (#98127546) Effect ①:
        //    Step 0 (Material Extension) + Step 1 (CompanionMaterialMove Extra Material Send).
        let goddess_doc = ygo_psct_core::compile_card_text(
            "4+ Effect Monsters\nYou can also use 1 monster your opponent controls as material to Link Summon this card. If this card is Link Summoned: You can negate the effects of all face-up monsters your opponent currently controls. This Link Summoned card is unaffected by your opponent's activated effects, unless they target this card. Once per turn, when your opponent activates a card or effect that includes an effect that Special Summons a monster(s) from the GY (Quick Effect): You can negate the activation.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let goddess_steps: Vec<VisualStep> = goddess_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(
            resolve_highlighted_step_range(&goddess_steps, 0, 1),
            (0, 2),
            "Underworld Goddess initial board load (0, 1) must merge companion Extra Material Send -> (0, 2)"
        );
        assert_eq!(
            resolve_highlighted_step_range(&goddess_steps, 1, 1),
            (0, 2),
            "Selecting Underworld Goddess companion step 1 must snap back to (0, 2)"
        );

        // 2. Polymerization (#24094653):
        //    Step 0 (Fusion Summon) + Step 1 (CompanionMaterialMove Send).
        let poly_doc = ygo_psct_core::compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Material.",
            Some(CardType::SPELL),
            None,
        );
        let poly_steps: Vec<VisualStep> =
            poly_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(
            resolve_highlighted_step_range(&poly_steps, 0, 1),
            (0, 2),
            "Polymerization initial board load (0, 1) must merge companion Material Send -> (0, 2)"
        );
        assert_eq!(
            resolve_highlighted_step_range(&poly_steps, 1, 1),
            (0, 2),
            "Selecting Polymerization companion step 1 must snap back to (0, 2)"
        );

        // Invariant: resolve_highlighted_step_range matches build_conjunction_playback_frames 1-to-1
        for (name, steps) in [
            ("Underworld Goddess", &goddess_steps),
            ("Polymerization", &poly_steps),
        ] {
            for frame in build_conjunction_playback_frames(steps) {
                for &idx in &frame.indices {
                    assert_eq!(
                        resolve_highlighted_step_range(steps, idx, 1),
                        (frame.indices[0], frame.indices.len()),
                        "{name}: index {idx} must match canonical playback frame"
                    );
                }
            }
        }
    }

    #[test]
    fn resolve_highlighted_step_range_enforces_temporal_isolation_on_multi_step_selections() {
        for (name, ct, desc) in [
            (
                "Raider's Knight",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "2 Level 4 DARK monsters\n(This card is always treated as a \"The Phantom Knights\" and \"Raidraptor\" card.)\nYou can detach 1 material from this card; Special Summon from your Extra Deck, 1 \"The Phantom Knights\", \"Raidraptor\", or \"Xyz Dragon\" Xyz Monster that is 1 Rank higher or lower than this card, by using this face-up card you control as material, but destroy it during your opponent's next End Phase. You can only use this effect of \"Raider's Knight\" once per turn.",
            ),
            (
                "The Gaze of Timaeus",
                CardType::SPELL | CardType::QUICKPLAY,
                "Target 1 \"Dark Magician\" or \"Dark Magician Girl\" in your field or GY; Fusion Summon 1 Fusion Monster from your Extra Deck that mentions that monster as material, by shuffling it into the Deck as material (this is treated as a Fusion Summon with \"The Eye of Timaeus\"), but banish it during the End Phase of the next turn. You can only activate 1 \"The Gaze of Timaeus\" per turn.",
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let ss_idx = steps
                .iter()
                .position(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Summon step");
            let delayed_idx = steps
                .iter()
                .position(|s| s.phase_timing.delayed_execution.is_some())
                .expect("Delayed End Phase step");
            assert!(delayed_idx > ss_idx);

            // Even if a caller requests a multi-step span crossing immediate Summon + delayed End Phase,
            // resolve_highlighted_step_range MUST isolate the canonical frame and never mix schedules.
            let span_crossing = delayed_idx - ss_idx + 1;
            let (sel_start, sel_count) = resolve_highlighted_step_range(&steps, ss_idx, span_crossing);
            let selected = &steps[sel_start..sel_start + sel_count];
            assert!(
                selected
                    .iter()
                    .all(|s| s.phase_timing.delayed_execution.is_none()),
                "{name}: multi-step selection starting at Summon must NOT include delayed End Phase step: {selected:?}"
            );

            // Selecting the delayed step directly must stay strictly on the delayed End Phase frame.
            let (d_start, d_count) = resolve_highlighted_step_range(&steps, delayed_idx, 1);
            let d_selected = &steps[d_start..d_start + d_count];
            assert!(
                d_selected
                    .iter()
                    .all(|s| s.phase_timing.delayed_execution.is_some()),
                "{name}: delayed End Phase selection must NOT include immediate Summon steps: {d_selected:?}"
            );
        }
    }
}
