use crate::components::psct_inspector::AnnotatedTextSliceView;
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::visualizer::{
    build_conjunction_playback_frames, DuelZone, StepTiming, VisualStep,
};

struct ZoneSpec {
    zone: DuelZone,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    rx: i32,
    title_x: i32,
    title_y: i32,
    sub_y: i32,
    title: &'static str,
    subtitle: &'static str,
}

const ZONE_SPECS: &[ZoneSpec] = &[
    ZoneSpec {
        zone: DuelZone::Field,
        x: 24,
        y: 28,
        w: 86,
        h: 68,
        rx: 6,
        title_x: 67,
        title_y: 60,
        sub_y: 76,
        title: "FIELD",
        subtitle: "Field / Playmat",
    },
    ZoneSpec {
        zone: DuelZone::MonsterZone,
        x: 128,
        y: 28,
        w: 220,
        h: 68,
        rx: 6,
        title_x: 238,
        title_y: 60,
        sub_y: 76,
        title: "MONSTER ZONES",
        subtitle: "Main & Extra (EMZ)",
    },
    ZoneSpec {
        zone: DuelZone::XyzMaterial,
        x: 366,
        y: 28,
        w: 96,
        h: 68,
        rx: 6,
        title_x: 414,
        title_y: 60,
        sub_y: 76,
        title: "XYZ MAT",
        subtitle: "Overlay Units",
    },
    ZoneSpec {
        zone: DuelZone::Banished,
        x: 480,
        y: 28,
        w: 96,
        h: 68,
        rx: 6,
        title_x: 528,
        title_y: 60,
        sub_y: 76,
        title: "BANISHED",
        subtitle: "Removed",
    },
    ZoneSpec {
        zone: DuelZone::ExtraDeck,
        x: 24,
        y: 124,
        w: 86,
        h: 72,
        rx: 6,
        title_x: 67,
        title_y: 156,
        sub_y: 174,
        title: "EXTRA DECK",
        subtitle: "Fus/Syn/Xyz/Lnk",
    },
    ZoneSpec {
        zone: DuelZone::SpellTrapZone,
        x: 128,
        y: 124,
        w: 220,
        h: 72,
        rx: 6,
        title_x: 238,
        title_y: 156,
        sub_y: 174,
        title: "SPELL / TRAP ZONES",
        subtitle: "& Pendulum Zones",
    },
    ZoneSpec {
        zone: DuelZone::GY,
        x: 366,
        y: 124,
        w: 96,
        h: 72,
        rx: 6,
        title_x: 414,
        title_y: 156,
        sub_y: 174,
        title: "GRAVEYARD",
        subtitle: "GY",
    },
    ZoneSpec {
        zone: DuelZone::Deck,
        x: 480,
        y: 124,
        w: 96,
        h: 72,
        rx: 6,
        title_x: 528,
        title_y: 156,
        sub_y: 174,
        title: "MAIN DECK",
        subtitle: "Draw / Search",
    },
    ZoneSpec {
        zone: DuelZone::Hand,
        x: 128,
        y: 224,
        w: 334,
        h: 82,
        rx: 8,
        title_x: 295,
        title_y: 262,
        sub_y: 282,
        title: "PLAYER HAND",
        subtitle: "Cards in Hand",
    },
];

fn compute_live_zone_counts(
    steps: &[VisualStep],
    up_to_end_idx: usize,
) -> (HashMap<DuelZone, i32>, HashMap<DuelZone, i32>) {
    let mut counts: HashMap<DuelZone, i32> = DuelZone::ALL
        .into_iter()
        .map(|z| (z, z.baseline_count()))
        .collect();
    let mut deltas: HashMap<DuelZone, i32> = HashMap::new();

    for step in steps.iter().take(up_to_end_idx) {
        if step.timing == StepTiming::Condition {
            continue;
        }
        if let Some(dst) = step.to_zone {
            let src = step.from_zones.first().copied().unwrap_or(DuelZone::Field);
            if src != dst {
                let n = step.count.numeric_delta();
                let src_entry = counts.entry(src).or_insert(0);
                *src_entry = (*src_entry - n).max(0);
                *deltas.entry(src).or_insert(0) -= n;

                let dst_entry = counts.entry(dst).or_insert(0);
                *dst_entry += n;
                *deltas.entry(dst).or_insert(0) += n;
            }
        }
    }

    (counts, deltas)
}

#[derive(Clone, PartialEq)]
struct ArcTransition {
    key: String,
    d_path: String,
    stroke_color: &'static str,
    marker_url: &'static str,
    badge_x: i32,
    badge_y: i32,
    badge_text: String,
    show_badge: bool,
}

#[derive(Clone, PartialEq)]
struct PulseIndicator {
    key: String,
    cx: i32,
    cy: i32,
    stroke_color: &'static str,
    badge_text: String,
}

fn friendly_zone_name(z: DuelZone) -> &'static str {
    match z {
        DuelZone::Hand => "Hand",
        DuelZone::Deck => "Deck",
        DuelZone::ExtraDeck => "Extra Deck",
        DuelZone::MonsterZone => "Monster Zone",
        DuelZone::SpellTrapZone => "Spell/Trap Zone",
        DuelZone::Field => "Field",
        DuelZone::GY => "GY",
        DuelZone::Banished => "Banished",
        DuelZone::XyzMaterial => "Xyz Material",
    }
}

fn step_action_verb(step: &VisualStep) -> &'static str {
    match step.move_reason {
        Some(ygo_psct_core::visualizer::MoveReason::SpecialSummon) => "Special Summon",
        Some(ygo_psct_core::visualizer::MoveReason::NormalSummon) => "Normal Summon",
        Some(ygo_psct_core::visualizer::MoveReason::AddToHand) => "Add to Hand",
        Some(ygo_psct_core::visualizer::MoveReason::Equip) => "Equip",
        Some(ygo_psct_core::visualizer::MoveReason::Excavate) => "Excavate",
        Some(r) => r.as_str(),
        None => match step.action {
            ygo_psct_core::visualizer::ActionKind::PayLP => "Pay LP",
            ygo_psct_core::visualizer::ActionKind::DamageLP => "Burn Damage",
            ygo_psct_core::visualizer::ActionKind::RecoverLP => "Gain LP",
            ygo_psct_core::visualizer::ActionKind::ChangeStat => "Change ATK/DEF",
            ygo_psct_core::visualizer::ActionKind::ChangeLevelRankScale => "Modulate Lv/Rk/Scale",
            ygo_psct_core::visualizer::ActionKind::ChangePosition => "Change Position",
            ygo_psct_core::visualizer::ActionKind::ChangeControl => "Change Control",
            ygo_psct_core::visualizer::ActionKind::CounterAction => "Counter Action",
            ygo_psct_core::visualizer::ActionKind::BattleModifier => "Battle Modifier",
            ygo_psct_core::visualizer::ActionKind::RevealOrLook => "Reveal / Inspect",
            ygo_psct_core::visualizer::ActionKind::RollOrCoin => "Dice / Coin Effect",
            ygo_psct_core::visualizer::ActionKind::CopyOrChangeProperty => "Modify Property / Copy",
            ygo_psct_core::visualizer::ActionKind::DeclareOrRule => "Declare / Rule Effect",
            a => a.as_str(),
        },
    }
}

fn format_zone_list(zones: &[DuelZone], sep: &str) -> String {
    if zones.is_empty() {
        "Field".to_string()
    } else {
        zones
            .iter()
            .map(|&z| friendly_zone_name(z))
            .collect::<Vec<_>>()
            .join(sep)
    }
}

pub fn format_friendly_step_title(step_num: usize, step: &VisualStep) -> String {
    let verb = step_action_verb(step);
    let from_str = format_zone_list(&step.from_zones, " or ");

    if step.action == ygo_psct_core::visualizer::ActionKind::PayLP {
        format!("Step {step_num}: Pay LP")
    } else if step.action == ygo_psct_core::visualizer::ActionKind::RollOrCoin {
        format!("Step {step_num}: Dice / Coin Effect")
    } else if step.move_reason == Some(ygo_psct_core::visualizer::MoveReason::SpecialSummon) {
        format!("Step {step_num}: Special Summon from {from_str}")
    } else if step.move_reason == Some(ygo_psct_core::visualizer::MoveReason::NormalSummon) {
        format!("Step {step_num}: Normal Summon from {from_str}")
    } else if step.move_reason == Some(ygo_psct_core::visualizer::MoveReason::AddToHand) {
        format!("Step {step_num}: Add from {from_str} to Hand")
    } else if step.move_reason == Some(ygo_psct_core::visualizer::MoveReason::Draw) {
        format!("Step {step_num}: Draw from Deck to Hand")
    } else if let Some(tz) = step.to_zone {
        format!(
            "Step {step_num}: {verb} from {from_str} to {}",
            friendly_zone_name(tz)
        )
    } else {
        format!("Step {step_num}: {verb} on {from_str}")
    }
}

#[component]
pub fn DuelBoardView(
    visual_steps: Rc<[VisualStep]>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    #[props(default)] card_index: Option<Signal<Rc<CardIndex>>>,
    children: Element,
) -> Element {
    let total_steps = visual_steps.len();
    let (range_start, range_count) = if total_steps == 0 {
        (0, 0)
    } else {
        let current = active_step_range();
        if current.1 > 0 && current.0 < total_steps {
            (current.0, current.1.min(total_steps - current.0))
        } else if let Some(idx) = active_step_idx() {
            resolve_highlighted_step_range(&visual_steps, idx, 1)
        } else {
            resolve_highlighted_step_range(&visual_steps, 0, 1)
        }
    };

    let active_slice: &[VisualStep] = if range_count > 0 && range_start < total_steps {
        &visual_steps[range_start..range_start + range_count]
    } else {
        &[]
    };

    let active_indices: HashSet<usize> = (range_start..range_start + range_count).collect();

    let mut from_zones_set: HashSet<DuelZone> = HashSet::new();
    let mut to_zones_set: HashSet<DuelZone> = HashSet::new();
    let mut arcs: Vec<ArcTransition> = Vec::new();
    let mut pulses: Vec<PulseIndicator> = Vec::new();

    for (step_offset, step) in active_slice.iter().enumerate() {
        let from_zones: Vec<DuelZone> = if step.from_zones.is_empty() {
            vec![DuelZone::Field]
        } else {
            step.from_zones.clone()
        };
        for &fz in &from_zones {
            from_zones_set.insert(fz);
        }
        if let Some(tz) = step.to_zone {
            to_zones_set.insert(tz);
        }

        let is_cost_or_target = matches!(step.timing, StepTiming::Cost | StepTiming::Target);
        let stroke_color = if is_cost_or_target {
            "#F59E0B"
        } else {
            "#38BDF8"
        };
        let marker_url = if is_cost_or_target {
            "url(#arrow-cost)"
        } else {
            "url(#arrow-effect)"
        };
        let reason_str = step_action_verb(step);
        let timing_label = if is_cost_or_target { "Cost" } else { "Effect" };
        let badge_text = format!("{timing_label}: {reason_str}");

        if let Some(dst_zone) = step.to_zone {
            let (dst_x, dst_y) = dst_zone.coords();
            for (fz_idx, fz) in from_zones.iter().enumerate() {
                let (src_x, src_y) = fz.coords();
                let arc_offset = (step_offset as i32) * 20 + (fz_idx as i32) * 12;
                let mid_x = (src_x + dst_x) / 2;

                let (d_path, badge_x, badge_y) = if src_y == dst_y && src_y == 160 {
                    // Row 2 horizontal neighbor (e.g. Deck <-> GY): curve below Row 2 so title & top-right counter pill stay unobstructed
                    let start_y = 180;
                    let end_y = 180;
                    let ctrl_y = 222 + arc_offset;
                    let bx = if src_x.min(dst_x) >= 366 {
                        mid_x.max(496)
                    } else {
                        mid_x
                    };
                    let by = 210 + (step_offset as i32) * 20;
                    (
                        format!("M {src_x} {start_y} Q {mid_x} {ctrl_y} {dst_x} {end_y}"),
                        bx,
                        by,
                    )
                } else if src_y == dst_y && src_y == 62 {
                    // Row 1 horizontal neighbor: curve through the Row 1-Row 2 corridor (y = 96..124)
                    let start_y = 80;
                    let end_y = 80;
                    let ctrl_y = 118 + arc_offset;
                    let by = 110 + (step_offset as i32) * 20;
                    (
                        format!("M {src_x} {start_y} Q {mid_x} {ctrl_y} {dst_x} {end_y}"),
                        mid_x,
                        by,
                    )
                } else {
                    let ctrl_y = src_y.min(dst_y) - 28 - arc_offset;
                    let min_y = src_y.min(dst_y);
                    let max_y = src_y.max(dst_y);
                    let by = if min_y <= 62 && max_y >= 160 {
                        110 + (step_offset as i32) * 20
                    } else {
                        210 - (step_offset as i32) * 20
                    };
                    (
                        format!("M {src_x} {src_y} Q {mid_x} {ctrl_y} {dst_x} {dst_y}"),
                        mid_x,
                        by,
                    )
                };

                arcs.push(ArcTransition {
                    key: format!("arc-{step_offset}-{fz_idx}"),
                    d_path,
                    stroke_color,
                    marker_url,
                    badge_x,
                    badge_y,
                    badge_text: badge_text.clone(),
                    show_badge: fz_idx == 0,
                });
            }
        } else {
            let target_zone = from_zones.first().copied().unwrap_or(DuelZone::Field);
            let (cx, cy) = target_zone.coords();
            pulses.push(PulseIndicator {
                key: format!("pulse-{step_offset}"),
                cx,
                cy,
                stroke_color,
                badge_text,
            });
        }
    }

    let (zone_counts, zone_deltas) =
        compute_live_zone_counts(&visual_steps, range_start + range_count);
    let frames = build_conjunction_playback_frames(&visual_steps);

    rsx! {
        section { class: "panel panel-right",
            div { class: "panel-header",
                div {
                    h2 { "Step-by-Step Board Playthrough" }
                    span { class: "brand-sub", id: "board-cadence-badge",
                        "Step through how this card moves cards across the field, hand, Deck, and Graveyard."
                    }
                }
                div { class: "board-controls",
                    button {
                        class: "secondary-btn scrubber-btn",
                        id: "step-prev-btn",
                        r#type: "button",
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_prev = visual_steps.clone();
                            move |_| {
                                if !steps_prev.is_empty() {
                                    is_playing.set(false);
                                    let prev_idx = if range_start == 0 {
                                        steps_prev.len() - 1
                                    } else {
                                        range_start - 1
                                    };
                                    let r = resolve_highlighted_step_range(&steps_prev, prev_idx, 1);
                                    active_step_idx.set(Some(r.0));
                                    active_step_range.set(r);
                                }
                            }
                        },
                        "◀ Prev"
                    }
                    button {
                        class: "secondary-btn",
                        id: "play-all-steps-btn",
                        r#type: "button",
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_play = visual_steps.clone();
                            move |_| {
                                if !steps_play.is_empty() {
                                    let next_play = !is_playing();
                                    if next_play {
                                        let r = resolve_highlighted_step_range(&steps_play, 0, 1);
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    }
                                    is_playing.set(next_play);
                                }
                            }
                        },
                        if is_playing() {
                            "⏸ Pause"
                        } else {
                            "▶ Play Steps"
                        }
                    }
                    button {
                        class: "secondary-btn scrubber-btn",
                        id: "step-next-btn",
                        r#type: "button",
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_next = visual_steps.clone();
                            move |_| {
                                if !steps_next.is_empty() {
                                    is_playing.set(false);
                                    let next_idx = (range_start + range_count.max(1)) % steps_next.len();
                                    let r = resolve_highlighted_step_range(&steps_next, next_idx, 1);
                                    active_step_idx.set(Some(r.0));
                                    active_step_range.set(r);
                                }
                            }
                        },
                        "Next ▶"
                    }
                }
            }

            if !frames.is_empty() {
                div { class: "step-scrubber-bar", role: "group", "aria-label": "Step Scrubber Pills",
                    span { class: "preset-label", "Playthrough:" }
                    for (f_idx , frame) in frames.into_iter().enumerate() {
                        {
                            let first_step = frame.indices.first().copied().unwrap_or(0);
                            let count = frame.indices.len();
                            let is_active_pill = frame.indices.iter().any(|i| active_indices.contains(i));
                            let pill_cls = if is_active_pill {
                                "filter-chip step-pill active"
                            } else {
                                "filter-chip step-pill"
                            };
                            let label = if count > 1 {
                                format!(
                                    "Steps {}–{} (Same Time)",
                                    first_step + 1,
                                    first_step + count
                                )
                            } else {
                                format!("Step {}", first_step + 1)
                            };
                            rsx! {
                                button {
                                    key: "frame-pill-{f_idx}",
                                    r#type: "button",
                                    class: "{pill_cls}",
                                    "data-frame-idx": "{f_idx}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        active_step_idx.set(Some(first_step));
                                        active_step_range.set((first_step, count));
                                    },
                                    "{label}"
                                }
                            }
                        }
                    }
                }
            }

            div { class: "duel-board-wrapper",
                svg {
                    id: "duel-board-svg",
                    view_box: "0 0 600 340",
                    xmlns: "http://www.w3.org/2000/svg",
                    role: "img",
                    "aria-label": "2D Yu-Gi-Oh! Duel Zone Visualizer",
                    title { "2D Yu-Gi-Oh! Duel Zone Visualizer" }
                    defs {
                        marker {
                            id: "arrow-cost",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#F59E0B" }
                        }
                        marker {
                            id: "arrow-effect",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#38BDF8" }
                        }
                    }

                    // Board Mat Background
                    rect {
                        x: "8",
                        y: "8",
                        width: "584",
                        height: "324",
                        rx: "14",
                        fill: "#0F172A",
                        stroke: "#334155",
                        "stroke-width": "2",
                    }

                    // Declarative Duel Zones with Live Card Counters
                    for spec in ZONE_SPECS {
                        {
                            let is_from = from_zones_set.contains(&spec.zone);
                            let is_to = to_zones_set.contains(&spec.zone);
                            let mut zone_cls = String::from("duel-zone");
                            if is_from {
                                zone_cls.push_str(" zone-from");
                            }
                            if is_to {
                                zone_cls.push_str(" zone-to");
                            }
                            let zone_id_str = spec.zone.id_str();
                            let count_val = zone_counts.get(&spec.zone).copied().unwrap_or(0);
                            let delta_val = zone_deltas.get(&spec.zone).copied().unwrap_or(0);
                            let counter_label = if delta_val > 0 {
                                format!("{count_val} (+{delta_val})")
                            } else if delta_val < 0 {
                                format!("{count_val} ({delta_val})")
                            } else {
                                format!("{count_val}")
                            };
                            let badge_w = if delta_val != 0 { 46 } else { 26 };
                            let badge_x = spec.x + spec.w - badge_w - 4;
                            let badge_y = spec.y + 4;
                            rsx! {
                                g {
                                    key: "zone-{zone_id_str}",
                                    class: "{zone_cls}",
                                    "data-zone": "{zone_id_str}",
                                    "data-zone-count": "{count_val}",
                                    id: "zone-{zone_id_str}",
                                    rect {
                                        x: "{spec.x}",
                                        y: "{spec.y}",
                                        width: "{spec.w}",
                                        height: "{spec.h}",
                                        rx: "{spec.rx}",
                                    }
                                    text { x: "{spec.title_x}", y: "{spec.title_y}", "{spec.title}" }
                                    text {
                                        x: "{spec.title_x}",
                                        y: "{spec.sub_y}",
                                        class: "zone-sub",
                                        "{spec.subtitle}"
                                    }
                                    // Live Zone Card Counter Pill
                                    rect {
                                        class: "zone-counter-rect",
                                        x: "{badge_x}",
                                        y: "{badge_y}",
                                        width: "{badge_w}",
                                        height: "15",
                                        rx: "4",
                                        fill: "#090D16",
                                        stroke: "#334155",
                                        "stroke-width": "1",
                                    }
                                    text {
                                        class: "zone-counter-text",
                                        x: "{badge_x + badge_w / 2}",
                                        y: "{badge_y + 11}",
                                        "font-size": "8.5",
                                        "font-family": "monospace",
                                        fill: "#94A3B8",
                                        "{counter_label}"
                                    }
                                }
                            }
                        }
                    }

                    // Dynamic Bezier Transition Overlay
                    g { id: "board-transition-layer",
                        for arc in arcs {
                            g { key: "{arc.key}",
                                path {
                                    id: "{arc.key}",
                                    d: "{arc.d_path}",
                                    fill: "none",
                                    stroke: "{arc.stroke_color}",
                                    "stroke-width": "3.5",
                                    "stroke-dasharray": "6 4",
                                    "marker-end": "{arc.marker_url}",
                                }
                                g {
                                    rect {
                                        x: "-8",
                                        y: "-11",
                                        width: "16",
                                        height: "22",
                                        rx: "2.5",
                                        fill: "{arc.stroke_color}",
                                        stroke: "#FFFFFF",
                                        "stroke-width": "1.2",
                                        animateMotion {
                                            dur: "1.15s",
                                            "repeatCount": "indefinite",
                                            path: "{arc.d_path}",
                                        }
                                    }
                                }
                                if arc.show_badge {
                                    rect {
                                        x: "{arc.badge_x - 68}",
                                        y: "{arc.badge_y - 10}",
                                        width: "136",
                                        height: "19",
                                        rx: "4",
                                        fill: "#0F172A",
                                        stroke: "{arc.stroke_color}",
                                        "stroke-width": "1.2",
                                    }
                                    text {
                                        x: "{arc.badge_x}",
                                        y: "{arc.badge_y + 3}",
                                        "text-anchor": "middle",
                                        fill: "#F8FAFC",
                                        "font-size": "9",
                                        "font-weight": "800",
                                        "{arc.badge_text}"
                                    }
                                }
                            }
                        }

                        for pulse in pulses {
                            {
                                let badge_x = pulse.cx.clamp(80, 520);
                                let badge_rect_y = pulse.cy + 26;
                                let badge_text_y = pulse.cy + 39;
                                rsx! {
                                    g { key: "{pulse.key}",
                                        circle {
                                            cx: "{pulse.cx}",
                                            cy: "{pulse.cy}",
                                            r: "24",
                                            fill: "none",
                                            stroke: "{pulse.stroke_color}",
                                            "stroke-width": "2.5",
                                            "stroke-dasharray": "5 3",
                                            animate {
                                                "attributeName": "r",
                                                values: "18;30;18",
                                                dur: "1.2s",
                                                "repeatCount": "indefinite",
                                            }
                                        }
                                        rect {
                                            x: "{badge_x - 66}",
                                            y: "{badge_rect_y}",
                                            width: "132",
                                            height: "19",
                                            rx: "4",
                                            fill: "#0F172A",
                                            stroke: "{pulse.stroke_color}",
                                            "stroke-width": "1.2",
                                        }
                                        text {
                                            x: "{badge_x}",
                                            y: "{badge_text_y}",
                                            "text-anchor": "middle",
                                            fill: "#F8FAFC",
                                            "font-size": "9.5",
                                            "font-weight": "800",
                                            "{pulse.badge_text}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div { class: "visual-steps-list", id: "visual-steps-list",
                if visual_steps.is_empty() {
                    div { class: "visual-step-card visual-step-empty",
                        span { "Continuous / Passive Effect (No Zone Transition)" }
                    }
                } else {
                    for (idx , step) in visual_steps.iter().enumerate() {
                        {
                            let is_active = active_indices.contains(&idx);
                            let card_cls = if is_active {
                                "visual-step-card active"
                            } else {
                                "visual-step-card"
                            };
                            let is_cost = matches!(step.timing, StepTiming::Cost | StepTiming::Target);
                            let badge_cls = if is_cost {
                                "step-badge-cost"
                            } else {
                                "step-badge-effect"
                            };
                            let badge_txt = match step.timing {
                                StepTiming::Condition => "Condition",
                                StepTiming::Cost => "Cost",
                                StepTiming::Target => "Target",
                                StepTiming::Resolution => "Effect",
                            };
                            let step_heading = format_friendly_step_title(idx + 1, step);
                            let from_str = format_zone_list(&step.from_zones, " / ");
                            let zone_str = if let Some(tz) = step.to_zone {
                                format!("{from_str} → {}", friendly_zone_name(tz))
                            } else {
                                from_str
                            };
                            let conj_label = match step.conjunction {
                                Some(ygo_psct_core::types::ConjunctionKind::AndIfYouDo) => "and if you do (same time)",
                                Some(ygo_psct_core::types::ConjunctionKind::Then) => "then (next step)",
                                Some(ygo_psct_core::types::ConjunctionKind::Also) => "also (same time)",
                                Some(ygo_psct_core::types::ConjunctionKind::AlsoAfterThat) => "also, after that (next step)",
                                Some(ygo_psct_core::types::ConjunctionKind::And) => "and (same time)",
                                None => "",
                            };
                            let all_steps = visual_steps.clone();
                            rsx! {
                                div {
                                    key: "step-card-{idx}",
                                    class: "{card_cls}",
                                    "data-step-idx": "{idx}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        let r = resolve_highlighted_step_range(&all_steps, idx, 1);
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    },
                                    div { class: "step-card-main",
                                        div { class: "step-card-top",
                                            span { class: "{badge_cls}", "{badge_txt}" }
                                            strong { "{step_heading}" }
                                            if !conj_label.is_empty() {
                                                span { class: "step-conj-pill", "{conj_label}" }
                                            }
                                        }
                                        div { class: "step-subject",
                                            if let Some(idx_sig) = card_index {
                                                AnnotatedTextSliceView {
                                                    text: step.subject_label.clone(),
                                                    card_index: idx_sig,
                                                    active_query,
                                                }
                                            } else {
                                                "{step.subject_label}"
                                            }
                                        }
                                    }
                                    code { class: "step-zone-code", "{zone_str}" }
                                }
                            }
                        }
                    }
                }
            }

            {children}
        }
    }
}
