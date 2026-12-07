//! First-principles 100% HTML/CSS native visual diagrams for Duelist Bootcamp (v14).
//!
//! Architectural invariants:
//! - Pure responsive HTML/CSS Grid/Flexbox layouts, borders, shadows, CSS transforms, and
//!   fixed `0.78rem–0.92rem` typography across 2400px down to 390px.
//! - Zero tab-accordions (cookie-cutter pill-bar switchers removed):
//!   * 17 Static Visuals (all information visible at once, zero clicks)
//!   * 5 Always-Visible + Optional Spotlight (nothing ever hidden)
//!   * 8 Direct-Manipulation Controls (single real game input mutating a visible model)
//! - Inline `<svg>` restricted strictly to fixed-pixel (`14px–20px`) crisp icon glyphs
//!   with ZERO SVG text elements.
//! - 100% plain English with zero card-text jargon acronyms leaked into diagram copy.

use dioxus::prelude::*;

use crate::bootcamp_data::{
    card, lesson_link, qt_cond, qt_conj, qt_cost, qt_eff, qt_plain, qt_punct, qt_target, quote,
    strong, t, tag, BootcampChapterKey, RichSpan,
};
use crate::components::bootcamp::RichSpansView;

// ============================================================================
// Shared Visual Primitives & Crisp Fixed-Pixel (14–20px) Icon Glyphs
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiagTone {
    Neutral,
    Indigo,
    Sky,
    Emerald,
    Amber,
    Rose,
    Purple,
    Pink,
    Teal,
}

impl DiagTone {
    pub const fn cls(self) -> &'static str {
        match self {
            Self::Neutral => "tone-neutral",
            Self::Indigo => "tone-indigo",
            Self::Sky => "tone-sky",
            Self::Emerald => "tone-emerald",
            Self::Amber => "tone-amber",
            Self::Rose => "tone-rose",
            Self::Purple => "tone-purple",
            Self::Pink => "tone-pink",
            Self::Teal => "tone-teal",
        }
    }

    pub const fn stroke(self) -> &'static str {
        match self {
            Self::Neutral => "#94a3b8",
            Self::Indigo => "#818cf8",
            Self::Sky => "#38bdf8",
            Self::Emerald => "#34d399",
            Self::Amber => "#fbbf24",
            Self::Rose => "#fb7185",
            Self::Purple => "#c084fc",
            Self::Pink => "#f472b6",
            Self::Teal => "#2dd4bf",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IconGlyph {
    Check,
    Cross,
    ShieldBlock,
    Warn,
    Lock,
    Reticle,
    Star,
    Bolt,
    ArrowRight,
    ArrowDown,
    ArrowUp,
    Spark,
    Swap,
    Shield,
}

/// Strictly fixed-pixel (14–20px) crisp icon glyph with ZERO SVG text elements.
#[component]
fn IconSvg(kind: IconGlyph, tone: DiagTone, #[props(default = 18)] size: u8) -> Element {
    let px = size.clamp(14, 20);
    let stroke = tone.stroke();
    match kind {
        IconGlyph::Check => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                circle {
                    cx: "10",
                    cy: "10",
                    r: "8.5",
                    fill: "rgba(16,185,129,0.2)",
                    stroke: "#34d399",
                    stroke_width: "1.8",
                }
                polyline {
                    points: "6,10.4 8.8,13.2 14.2,7.2",
                    fill: "none",
                    stroke: "#a7f3d0",
                    stroke_width: "2.1",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::Cross => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                circle {
                    cx: "10",
                    cy: "10",
                    r: "8.5",
                    fill: "rgba(244,63,94,0.18)",
                    stroke: "#fb7185",
                    stroke_width: "1.8",
                }
                line {
                    x1: "7",
                    y1: "7",
                    x2: "13",
                    y2: "13",
                    stroke: "#fecdd3",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
                line {
                    x1: "13",
                    y1: "7",
                    x2: "7",
                    y2: "13",
                    stroke: "#fecdd3",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
            }
        },
        IconGlyph::ShieldBlock => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                path {
                    d: "M10 1.8 L16.8 4.6 V9.8 C16.8 14.1 13.8 17 10 18.4 C6.2 17 3.2 14.1 3.2 9.8 V4.6 Z",
                    fill: "rgba(244,63,94,0.16)",
                    stroke: "#fb7185",
                    stroke_width: "1.7",
                    stroke_linejoin: "round",
                }
                line {
                    x1: "7.2",
                    y1: "7.2",
                    x2: "12.8",
                    y2: "12.8",
                    stroke: "#fecdd3",
                    stroke_width: "1.9",
                    stroke_linecap: "round",
                }
                line {
                    x1: "12.8",
                    y1: "7.2",
                    x2: "7.2",
                    y2: "12.8",
                    stroke: "#fecdd3",
                    stroke_width: "1.9",
                    stroke_linecap: "round",
                }
            }
        },
        IconGlyph::Warn => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                path {
                    d: "M10 2.5 L18 16.8 H2 Z",
                    fill: "rgba(245,158,11,0.2)",
                    stroke: "#fbbf24",
                    stroke_width: "1.7",
                    stroke_linejoin: "round",
                }
                line {
                    x1: "10",
                    y1: "7.4",
                    x2: "10",
                    y2: "11.8",
                    stroke: "#fde68a",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
                circle { cx: "10", cy: "14.4", r: "1.1", fill: "#fde68a" }
            }
        },
        IconGlyph::Lock => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                path {
                    d: "M6.5 9 V6.8 A3.5 3.5 0 0 1 13.5 6.8 V9",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "1.8",
                    stroke_linecap: "round",
                }
                rect {
                    x: "4.2",
                    y: "9",
                    width: "11.6",
                    height: "8.6",
                    rx: "2.2",
                    fill: "rgba(15,23,42,0.85)",
                    stroke: "{stroke}",
                    stroke_width: "1.7",
                }
                circle { cx: "10", cy: "13.3", r: "1.4", fill: "{stroke}" }
            }
        },
        IconGlyph::Reticle => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                circle {
                    cx: "10",
                    cy: "10",
                    r: "5.8",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "1.8",
                }
                circle { cx: "10", cy: "10", r: "1.8", fill: "{stroke}" }
                line { x1: "10", y1: "1.8", x2: "10", y2: "5", stroke: "{stroke}", stroke_width: "1.8", stroke_linecap: "round" }
                line { x1: "10", y1: "15", x2: "10", y2: "18.2", stroke: "{stroke}", stroke_width: "1.8", stroke_linecap: "round" }
                line { x1: "1.8", y1: "10", x2: "5", y2: "10", stroke: "{stroke}", stroke_width: "1.8", stroke_linecap: "round" }
                line { x1: "15", y1: "10", x2: "18.2", y2: "10", stroke: "{stroke}", stroke_width: "1.8", stroke_linecap: "round" }
            }
        },
        IconGlyph::Star => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                polygon {
                    points: "10,1.8 12.5,7 18.2,7.7 14,11.6 15.1,17.4 10,14.5 4.9,17.4 6,11.6 1.8,7.7 7.5,7",
                    fill: "{stroke}",
                    stroke: "#fef3c7",
                    stroke_width: "0.9",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::Bolt => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                polygon {
                    points: "11.5,1.8 4.2,11 9.6,11 8.5,18.2 15.8,9 10.4,9",
                    fill: "{stroke}",
                    stroke: "{stroke}",
                    stroke_width: "1.1",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::ArrowRight => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 18 18",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                line {
                    x1: "2.5",
                    y1: "9",
                    x2: "14",
                    y2: "9",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
                polyline {
                    points: "10,4.8 14.8,9 10,13.2",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::ArrowDown => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 18 18",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                line {
                    x1: "9",
                    y1: "2.5",
                    x2: "9",
                    y2: "14",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
                polyline {
                    points: "4.8,10 9,14.8 13.2,10",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::ArrowUp => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 18 18",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                line {
                    x1: "9",
                    y1: "15.5",
                    x2: "9",
                    y2: "4",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                }
                polyline {
                    points: "4.8,8 9,3.2 13.2,8",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "2",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
            }
        },
        IconGlyph::Spark => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                path {
                    d: "M10 1.8 L12.2 7.8 L18.2 10 L12.2 12.2 L10 18.2 L7.8 12.2 L1.8 10 L7.8 7.8 Z",
                    fill: "{stroke}",
                }
            }
        },
        IconGlyph::Swap => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                polyline {
                    points: "6,4 14,4 11.5,1.8",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "1.9",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
                line { x1: "14", y1: "4", x2: "11.5", y2: "6.2", stroke: "{stroke}", stroke_width: "1.9", stroke_linecap: "round" }
                polyline {
                    points: "14,16 6,16 8.5,18.2",
                    fill: "none",
                    stroke: "{stroke}",
                    stroke_width: "1.9",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                }
                line { x1: "6", y1: "16", x2: "8.5", y2: "13.8", stroke: "{stroke}", stroke_width: "1.9", stroke_linecap: "round" }
                line { x1: "10", y1: "7", x2: "10", y2: "13", stroke: "{stroke}", stroke_width: "1.6", stroke_dasharray: "2 2" }
            }
        },
        IconGlyph::Shield => rsx! {
            svg {
                class: "bootcamp-ndiag-svg",
                view_box: "0 0 20 20",
                width: "{px}",
                height: "{px}",
                "aria-hidden": "true",
                path {
                    d: "M10 2 L16.8 4.8 V10 C16.8 14.2 13.8 17 10 18.4 C6.2 17 3.2 14.2 3.2 10 V4.8 Z",
                    fill: "rgba(99,102,241,0.18)",
                    stroke: "{stroke}",
                    stroke_width: "1.8",
                    stroke_linejoin: "round",
                }
            }
        },
    }
}

#[component]
fn ZoneMoveBadge(from: &'static str, to: &'static str, tone: DiagTone) -> Element {
    rsx! {
        span { class: "bootcamp-ndiag-zone-chip {tone.cls()}",
            span { "{from}" }
            IconSvg { kind: IconGlyph::ArrowRight, tone, size: 14 }
            span { "{to}" }
        }
    }
}

fn spot_hover_in(mut sig: Signal<Option<(usize, bool)>>, idx: usize) {
    if !matches!(sig(), Some((_, true))) {
        sig.set(Some((idx, false)));
    }
}

fn spot_hover_out(mut sig: Signal<Option<(usize, bool)>>) {
    if !matches!(sig(), Some((_, true))) {
        sig.set(None);
    }
}

fn spot_click(mut sig: Signal<Option<(usize, bool)>>, idx: usize) {
    if sig() == Some((idx, true)) {
        sig.set(None);
    } else {
        sig.set(Some((idx, true)));
    }
}

fn spot_bool_cls(cur: Option<usize>, col_idx: usize, ok: bool) -> String {
    let base = if ok {
        "ndiag-bool-cell is-ok"
    } else {
        "ndiag-bool-cell is-no"
    };
    match cur {
        Some(active) if active == col_idx => format!("{base} is-col-spot"),
        Some(_) => format!("{base} is-col-dim"),
        None => base.to_string(),
    }
}

#[component]
fn DiagramShell(
    title: &'static str,
    subtitle: &'static str,
    aria_label: &'static str,
    children: Element,
) -> Element {
    rsx! {
        div {
            class: "bootcamp-ndiag",
            role: "region",
            "aria-label": "{aria_label}",
            div { class: "bootcamp-ndiag-head",
                span { class: "bootcamp-ndiag-title", "{title}" }
                span { class: "bootcamp-ndiag-sub", "{subtitle}" }
            }
            div { class: "bootcamp-ndiag-body",
                {children}
            }
        }
    }
}

#[component]
fn RichBanner(tone: DiagTone, badge: &'static str, body: &'static [RichSpan]) -> Element {
    rsx! {
        div { class: "bootcamp-ndiag-banner {tone.cls()}",
            span { class: "bootcamp-ndiag-pill {tone.cls()}", "{badge}" }
            div { class: "bootcamp-ndiag-banner-copy",
                RichSpansView { spans: body }
            }
        }
    }
}

/// Compact hardware pill switch graphic rendered inside binary toggle buttons.
#[component]
fn ToggleSwitchTrack(is_on: bool, tone: DiagTone) -> Element {
    let cls = if is_on {
        format!("ndiag-switch-track is-on {}", tone.cls())
    } else {
        format!("ndiag-switch-track {}", tone.cls())
    };
    rsx! {
        span { class: "{cls}", "aria-hidden": "true",
            span { class: "ndiag-switch-thumb" }
        }
    }
}

// ============================================================================
// MODULE 01: CARD ANATOMY & PUNCTUATION (7 Diagrams: 1.2–1.8)
// ============================================================================

/// Lesson 1.2 [Static Visual] — Compact 3×3 Spell & Trap Timing Matrix
#[component]
pub fn SpellTrapTimingDiagram() -> Element {
    struct TimingRow {
        name: &'static str,
        cue: &'static str,
        tone: DiagTone,
        is_qp: bool,
        cells: [(bool, &'static str, bool); 3], // (ok, cue, warn_ring)
    }

    const ROWS: [TimingRow; 3] = [
        TimingRow {
            name: "Normal Spell",
            cue: "No icon · Main Phase only",
            tone: DiagTone::Emerald,
            is_qp: false,
            cells: [
                (true, "From Hand", false),
                (false, "Your Main Phase", false),
                (true, "Flip Same Turn", false),
            ],
        },
        TimingRow {
            name: "Quick-Play Spell",
            cue: "Lightning icon · Fast",
            tone: DiagTone::Teal,
            is_qp: true,
            cells: [
                (true, "From Hand", false),
                (true, "If Set Earlier", false),
                (false, "Traps You!", true),
            ],
        },
        TimingRow {
            name: "Trap Card",
            cue: "Magenta frame · Must Set",
            tone: DiagTone::Pink,
            is_qp: false,
            cells: [
                (false, "Must Set First", false),
                (true, "Flip Next Turn", false),
                (false, "Locked That Turn", false),
            ],
        },
    ];

    rsx! {
        DiagramShell {
            title: "WHEN YOU CAN PLAY SPELLS & TRAPS",
            subtitle: "NORMAL SPELL · QUICK-PLAY SPELL · TRAP CARD TIMING",
            aria_label: "Three by three timing chart comparing Normal Spell, Quick-Play Spell, and Trap Card legality across Play From Hand, Opponent's Turn, and Set Same Turn.",
            div { class: "ndiag-timing-grid", role: "table", "aria-label": "Spell and Trap activation timing",
                div { class: "ndiag-timing-hdr", role: "row",
                    div { class: "ndiag-timing-corner", role: "columnheader", "CARD TYPE" }
                    div { class: "ndiag-timing-colhdr", role: "columnheader",
                        span { class: "ndiag-lbl-full", "Play From Hand" }
                        span { class: "ndiag-lbl-short", "From Hand" }
                    }
                    div { class: "ndiag-timing-colhdr", role: "columnheader",
                        span { class: "ndiag-lbl-full", "Opponent's Turn" }
                        span { class: "ndiag-lbl-short", "Opp. Turn" }
                    }
                    div { class: "ndiag-timing-colhdr", role: "columnheader",
                        span { class: "ndiag-lbl-full", "Set Same Turn" }
                        span { class: "ndiag-lbl-short", "Same Turn" }
                    }
                }
                for row in ROWS.iter() {
                    div { key: "st-{row.name}", class: "ndiag-timing-row", role: "row",
                        div { class: "ndiag-row-hdr {row.tone.cls()}", role: "rowheader",
                            strong { class: "ndiag-row-title",
                                "{row.name}"
                                if row.is_qp {
                                    " "
                                    IconSvg { kind: IconGlyph::Bolt, tone: DiagTone::Amber, size: 14 }
                                }
                            }
                            span { class: "ndiag-row-sub", "{row.cue}" }
                        }
                        for (c_idx, (ok, text, warn)) in row.cells.iter().enumerate() {
                            div {
                                key: "st-c-{row.name}-{c_idx}",
                                role: "cell",
                                class: if *warn {
                                    "ndiag-timing-cell is-warn-ring"
                                } else if *ok {
                                    "ndiag-timing-cell is-ok"
                                } else {
                                    "ndiag-timing-cell is-no"
                                },
                                IconSvg {
                                    kind: if *warn {
                                        IconGlyph::Warn
                                    } else if *ok {
                                        IconGlyph::Check
                                    } else {
                                        IconGlyph::Cross
                                    },
                                    tone: if *warn {
                                        DiagTone::Amber
                                    } else if *ok {
                                        DiagTone::Emerald
                                    } else {
                                        DiagTone::Rose
                                    },
                                    size: 18,
                                }
                                span { class: "ndiag-timing-cue", "{text}" }
                            }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Amber,
                badge: "QUICK-PLAY TRAP",
                body: const { &[
                    t("Setting a Quick-Play Spell like "),
                    card("Book of Moon", 14087893),
                    t(" or "),
                    card("Mystical Space Typhoon", 5318639),
                    t(" locks it for the rest of that turn—just like a Trap. Normal Spells like "),
                    card("Raigeki", 12580477),
                    t(" can still flip the same turn they are Set."),
                ] },
            }
        }
    }
}

/// Lesson 1.3 [Always-Visible + Optional Spotlight] — Annotated Card Sentence Ribbon
#[component]
pub fn EffectFormulaDiagram() -> Element {
    let spot = use_signal(|| None::<(usize, bool)>);
    let cur = spot().map(|(i, _)| i);

    let stage_cls = |idx: usize, base: &str| match cur {
        Some(active) if active == idx => format!("{base} is-spotlight"),
        Some(_) => format!("{base} is-soft-dim"),
        None => base.to_string(),
    };

    rsx! {
        DiagramShell {
            title: "THE 3 PARTS OF AN EFFECT SENTENCE",
            subtitle: "CONDITION (:) · COST & TARGET (;) · RESOLUTION EFFECT",
            aria_label: "Annotated Effect Veiler card sentence splitting Before Colon Condition, Before Semicolon Cost and Target, and After Semicolon Effect Resolution.",
            div { class: "ndiag-ribbon-card",
                div { class: "ndiag-ribbon-meta",
                    span { class: "bootcamp-ndiag-pill tone-indigo", "EXAMPLE CARD" }
                    span { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Effect Veiler", 97268402)] } }
                    }
                }
                div { class: "ndiag-ribbon-sentence",
                    button {
                        r#type: "button",
                        class: "{stage_cls(0, \"ndiag-ribbon-seg tone-sky\")}",
                        "aria-pressed": "{cur == Some(0)}",
                        onmouseenter: move |_| spot_hover_in(spot, 0),
                        onmouseleave: move |_| spot_hover_out(spot),
                        onclick: move |_| spot_click(spot, 0),
                        "During your opponent's Main Phase (Quick Effect)"
                    }
                    span { class: "ndiag-punct-anchor tone-sky", ":" }
                    " "
                    button {
                        r#type: "button",
                        class: "{stage_cls(1, \"ndiag-ribbon-seg tone-amber\")}",
                        "aria-pressed": "{cur == Some(1)}",
                        onmouseenter: move |_| spot_hover_in(spot, 1),
                        onmouseleave: move |_| spot_hover_out(spot),
                        onclick: move |_| spot_click(spot, 1),
                        "You can send this card from your hand to the GY, then target 1 Effect Monster your opponent controls"
                    }
                    span { class: "ndiag-punct-anchor tone-amber", ";" }
                    " "
                    button {
                        r#type: "button",
                        class: "{stage_cls(2, \"ndiag-ribbon-seg tone-emerald\")}",
                        "aria-pressed": "{cur == Some(2)}",
                        onmouseenter: move |_| spot_hover_in(spot, 2),
                        onmouseleave: move |_| spot_hover_out(spot),
                        onclick: move |_| spot_click(spot, 2),
                        "negate the effects of that face-up monster your opponent controls, until the end of this turn."
                    }
                }
            }
            div { class: "ndiag-bracket-cols",
                div {
                    class: "{stage_cls(0, \"ndiag-stage-col tone-sky\")}",
                    onmouseenter: move |_| spot_hover_in(spot, 0),
                    onmouseleave: move |_| spot_hover_out(spot),
                    onclick: move |_| spot_click(spot, 0),
                    div { class: "ndiag-stage-stem tone-sky" }
                    span { class: "bootcamp-ndiag-pill tone-sky", "BEFORE :" }
                    strong { class: "ndiag-stage-title", "Can You Play It?" }
                    p { class: "ndiag-stage-copy",
                        "Checks timing and requirements first. Must be your opponent's Main Phase to activate."
                    }
                }
                div {
                    class: "{stage_cls(1, \"ndiag-stage-col tone-amber\")}",
                    onmouseenter: move |_| spot_hover_in(spot, 1),
                    onmouseleave: move |_| spot_hover_out(spot),
                    onclick: move |_| spot_click(spot, 1),
                    div { class: "ndiag-stage-stem tone-amber" }
                    span { class: "bootcamp-ndiag-pill tone-amber", "BEFORE ;" }
                    strong { class: "ndiag-stage-title", "Paid & Locked Now" }
                    p { class: "ndiag-stage-copy",
                        "Cost sent to Graveyard and target chosen immediately at activation—never refunded if negated."
                    }
                }
                div {
                    class: "{stage_cls(2, \"ndiag-stage-col tone-emerald\")}",
                    onmouseenter: move |_| spot_hover_in(spot, 2),
                    onmouseleave: move |_| spot_hover_out(spot),
                    onclick: move |_| spot_click(spot, 2),
                    div { class: "ndiag-stage-stem tone-emerald" }
                    span { class: "bootcamp-ndiag-pill tone-emerald", "AFTER ;" }
                    strong { class: "ndiag-stage-title", "Happens on Resolution" }
                    p { class: "ndiag-stage-copy",
                        "Waits for responses, then negates that face-up monster when the effect resolves."
                    }
                }
            }
        }
    }
}

/// Lesson 1.4 [Direct-Manipulation Toggle] — Semicolon Checkpoint Barrier Timeline
#[component]
pub fn SemicolonTimelineDiagram() -> Element {
    let mut negated = use_signal(|| false);
    let is_neg = negated();
    let banner_tone = if is_neg {
        DiagTone::Rose
    } else {
        DiagTone::Emerald
    };
    let banner_badge: &'static str = if is_neg {
        "COST NEVER REFUNDS"
    } else {
        "CHECKPOINT RULE"
    };
    let banner_body: &'static [RichSpan] = if is_neg {
        const {
            &[
                card("Ash Blossom & Joyous Spring", 14558127),
                t(" cancels "),
                strong("Draw 2"),
                t(" after "),
                tag(";"),
                t(" on "),
                card("Pot of Desires", 35261759),
                t(", and a Counter Trap cancels "),
                card("Solemn Strike", 40605147),
                t("'s effect after "),
                tag(";"),
                t("—while your 10 banished cards and 1500 LP stay permanently paid!"),
            ]
        }
    } else {
        const {
            &[
                t("Everything before "),
                tag(";"),
                t(" is paid the moment you declare activation—even if the effect after "),
                tag(";"),
                t(" is negated, activation costs never refund."),
            ]
        }
    };

    rsx! {
        DiagramShell {
            title: "THE SEMICOLON (;) POINT OF NO RETURN",
            subtitle: "PAID INSTANTLY AT ACTIVATION vs. WAITS FOR RESOLUTION",
            aria_label: "Semicolon point of no return diagram splitting non-refundable costs paid before the semicolon from effects after the semicolon, with a single See It Negated toggle.",
            div { class: "ndiag-action-bar",
                button {
                    r#type: "button",
                    class: if is_neg { "ndiag-toggle-btn ndiag-switch-btn is-danger" } else { "ndiag-toggle-btn ndiag-switch-btn" },
                    "aria-pressed": "{is_neg}",
                    onclick: move |_| negated.set(!is_neg),
                    ToggleSwitchTrack {
                        is_on: is_neg,
                        tone: if is_neg { DiagTone::Rose } else { DiagTone::Amber },
                    }
                    IconSvg {
                        kind: if is_neg { IconGlyph::ShieldBlock } else { IconGlyph::Bolt },
                        tone: if is_neg { DiagTone::Rose } else { DiagTone::Amber },
                        size: 16,
                    }
                    if is_neg {
                        "Negated · After ; Cancelled"
                    } else {
                        "See It Negated"
                    }
                }
            }
            div { class: if is_neg { "ndiag-wall-board is-negated" } else { "ndiag-wall-board" },
                div { class: "ndiag-wall-head",
                    span { class: "ndiag-wall-side-hdr tone-amber", "PAID INSTANTLY · NON-REFUNDABLE" }
                    span { class: "ndiag-wall-mid-hdr", ";" }
                    span { class: "ndiag-wall-side-hdr tone-emerald", "WAIT FOR CHAIN RESOLUTION" }
                }
                // Row 1: Pot of Desires
                div { class: "ndiag-wall-row",
                    div { class: "ndiag-wall-left",
                        div { class: "ndiag-wall-card-hdr",
                            RichSpansView { spans: const { &[card("Pot of Desires", 35261759)] } }
                            span { class: "ndiag-lock-tag",
                                IconSvg { kind: IconGlyph::Lock, tone: DiagTone::Amber, size: 14 }
                                "LOCKED"
                            }
                        }
                        span { class: "ndiag-wall-action", "Banish 10 cards from top of Deck face-down" }
                    }
                    div { class: "ndiag-wall-divider",
                        span { class: "ndiag-wall-glyph", ";" }
                        if is_neg {
                            span { class: "ndiag-wall-strike", "✕" }
                        }
                    }
                    div { class: if is_neg { "ndiag-wall-right is-cut" } else { "ndiag-wall-right" },
                        div { class: "ndiag-wall-card-hdr",
                            span { class: "ndiag-wall-outcome",
                                if is_neg { "✕ NEGATED BY ASH BLOSSOM (0 DRAWN)" } else { "✓ RESOLVES NORMALLY" }
                            }
                        }
                        span { class: if is_neg { "ndiag-wall-action is-struck" } else { "ndiag-wall-action" },
                            "Draw 2 cards"
                        }
                    }
                }
                // Row 2: Solemn Strike
                div { class: "ndiag-wall-row",
                    div { class: "ndiag-wall-left",
                        div { class: "ndiag-wall-card-hdr",
                            RichSpansView { spans: const { &[card("Solemn Strike", 40605147)] } }
                            span { class: "ndiag-lock-tag",
                                IconSvg { kind: IconGlyph::Lock, tone: DiagTone::Amber, size: 14 }
                                "LOCKED"
                            }
                        }
                        span { class: "ndiag-wall-action", "Pay 1500 LP" }
                    }
                    div { class: "ndiag-wall-divider",
                        span { class: "ndiag-wall-glyph", ";" }
                        if is_neg {
                            span { class: "ndiag-wall-strike", "✕" }
                        }
                    }
                    div { class: if is_neg { "ndiag-wall-right is-cut" } else { "ndiag-wall-right" },
                        div { class: "ndiag-wall-card-hdr",
                            span { class: "ndiag-wall-outcome",
                                if is_neg { "✕ NEGATED BY COUNTER TRAP (LP STILL GONE)" } else { "✓ RESOLVES NORMALLY" }
                            }
                        }
                        span { class: if is_neg { "ndiag-wall-action is-struck" } else { "ndiag-wall-action" },
                            "Negate the Summon or activation, and destroy it"
                        }
                    }
                }
            }
            RichBanner {
                tone: banner_tone,
                badge: banner_badge,
                body: banner_body,
            }
        }
    }
}

/// Lesson 1.5 [Static Visual] — Cost Send vs. Effect Send Comparison
#[component]
pub fn CostSendVsEffectSendDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "COST SEND vs. EFFECT SEND",
            subtitle: "BOTH GO TO THE GRAVEYARD · ONLY ONE TRIGGERS EFFECTS",
            aria_label: "Side-by-side comparison of Forbidden Droplet sending to the Graveyard as Cost without triggering Tearlaments Scheiren against Foolish Burial sending by card effect to trigger Tearlaments Scheiren, plus Discard versus Send from Hand.",
            div { class: "ndiag-dual-lanes",
                // Lane 1: Amber Cost Send (Blocked)
                div { class: "ndiag-circuit-lane tone-amber",
                    div { class: "ndiag-lane-node",
                        span { class: "bootcamp-ndiag-pill tone-amber", "COST (BEFORE ;)" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Forbidden Droplet", 24299458)] } }
                        }
                    }
                    div { class: "ndiag-lane-arrow",
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Amber, size: 16 }
                    }
                    div { class: "ndiag-lane-zone",
                        span { class: "ndiag-zone-pill", "GRAVEYARD" }
                    }
                    div { class: "ndiag-lane-gate is-blocked",
                        IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 18 }
                        span { "NOT BY EFFECT" }
                    }
                    div { class: "ndiag-lane-target is-dark",
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Tearlaments Scheiren", 572850)] } }
                        }
                        span { class: "ndiag-outcome-tag tone-rose", "✕ DOES NOT TRIGGER" }
                    }
                }
                // Lane 2: Emerald Effect Send (Lit)
                div { class: "ndiag-circuit-lane tone-emerald",
                    div { class: "ndiag-lane-node",
                        span { class: "bootcamp-ndiag-pill tone-emerald", "EFFECT (AFTER ; / NO ;)" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Foolish Burial", 81439173)] } }
                        }
                    }
                    div { class: "ndiag-lane-arrow",
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Emerald, size: 16 }
                    }
                    div { class: "ndiag-lane-zone",
                        span { class: "ndiag-zone-pill", "GRAVEYARD" }
                    }
                    div { class: "ndiag-lane-gate is-lit",
                        IconSvg { kind: IconGlyph::Spark, tone: DiagTone::Emerald, size: 18 }
                        span { "CARD EFFECT" }
                    }
                    div { class: "ndiag-lane-target is-lit",
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Tearlaments Scheiren", 572850)] } }
                        }
                        span { class: "ndiag-outcome-tag tone-emerald", "✓ TRIGGERS!" }
                    }
                }
            }
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "bootcamp-ndiag-card tone-sky",
                    span { class: "bootcamp-ndiag-pill tone-sky", "DISCARD = DISCARD + SENT TO GY" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Ash Blossom & Joyous Spring", 14558127),
                                t(" prints "),
                                quote(const { &[qt_cost("discard this card")] }),
                                t("—counts as "),
                                strong("both"),
                                t(" discarded and sent to the GY."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-amber",
                    span { class: "bootcamp-ndiag-pill tone-amber", "SEND FROM HAND IS NOT A DISCARD" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Effect Veiler", 97268402),
                                t(" prints "),
                                quote(const { &[qt_cost("send this card from your hand to the GY")] }),
                                t("—never triggers "),
                                quote(const { &[qt_cond("if discarded")] }),
                                t(" effects, even though the card still lands in the GY."),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 1.6 [Static Visual] — Targeting Reticle vs. Blind-Pick 3-Row Comparator
#[component]
pub fn TargetingCompareDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "TARGETING vs. NON-TARGETING",
            subtitle: "LOCKED AT ACTIVATION (;) vs. CHOSEN AT RESOLUTION",
            aria_label: "Side-by-side comparison of Targeting versus Non-Targeting effects across Standard Monster, Target-Immune Boss, and Book of Moon Dodge, plus Equip Spell and Attack Target exceptions.",
            div { class: "bootcamp-ndiag-tracks cols-2",
                // Left: Targeting
                div { class: "bootcamp-ndiag-card tone-amber",
                    div { class: "ndiag-col-icon-hdr",
                        IconSvg { kind: IconGlyph::Reticle, tone: DiagTone::Rose, size: 20 }
                        div { class: "ndiag-row-hdr-plain",
                            span { class: "bootcamp-ndiag-pill tone-amber", "TARGETING · TARGET BEFORE ;" }
                            strong { class: "ndiag-row-title", "Locked at Activation" }
                        }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Mystical Space Typhoon", 5318639),
                                t(" · "),
                                card("Book of Moon", 14087893),
                                t(" — "),
                                quote(const { &[
                                    qt_target("Target"),
                                    qt_cost(" 1 face-up monster on the field"),
                                    qt_punct(";"),
                                    qt_plain(" "),
                                    qt_eff("change that target to face-down Defense Position."),
                                ] }),
                            ] },
                        }
                    }
                    div { class: "ndiag-outcome-list",
                        div { class: "ndiag-outcome-row is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                            span { strong { "Standard Monster: " } "Resolves if still valid." }
                        }
                        div { class: "ndiag-outcome-row is-no",
                            IconSvg { kind: IconGlyph::ShieldBlock, tone: DiagTone::Rose, size: 18 }
                            span {
                                strong { "Target-Immune (" }
                                RichSpansView { spans: const { &[card("Blue-Eyes Chaos MAX Dragon", 55410871)] } }
                                strong { "): " }
                                "Can't even target it!"
                            }
                        }
                        div { class: "ndiag-outcome-row is-no",
                            IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 18 }
                            span {
                                strong { "Chains " }
                                RichSpansView { spans: const { &[card("Book of Moon", 14087893)] } }
                                strong { " Dodge: " }
                                RichSpansView {
                                    spans: const { &[
                                        t("Opponent sees your pick and dodges — it resolves without effect (see "),
                                        lesson_link("Resolving Without Effect (2.5)", BootcampChapterKey::Chains, "fizzling-resolving-without-effect"),
                                        t(")."),
                                    ] },
                                }
                            }
                        }
                    }
                }
                // Right: Non-Targeting
                div { class: "bootcamp-ndiag-card tone-emerald",
                    div { class: "ndiag-col-icon-hdr",
                        span { class: "ndiag-blind-badge", "?" }
                        div { class: "ndiag-row-hdr-plain",
                            span { class: "bootcamp-ndiag-pill tone-emerald", "NON-TARGETING · NO TARGET BEFORE ;" }
                            strong { class: "ndiag-row-title", "Chosen at Resolution" }
                        }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Forbidden Droplet", 24299458),
                                t(" · "),
                                card("Raigeki", 12580477),
                                t(" — "),
                                quote(const { &[
                                    qt_eff("...choose that many Effect Monsters your opponent controls..."),
                                ] }),
                            ] },
                        }
                    }
                    div { class: "ndiag-outcome-list",
                        div { class: "ndiag-outcome-row is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                            span { strong { "Standard Monster: " } "Forces blind responses before you choose." }
                        }
                        div { class: "ndiag-outcome-row is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                            span {
                                strong { "Target-Immune (" }
                                RichSpansView { spans: const { &[card("Blue-Eyes Chaos MAX Dragon", 55410871)] } }
                                strong { "): " }
                                "Bypasses Target Immunity!"
                            }
                        }
                        div { class: "ndiag-outcome-row is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                            span {
                                strong { "Chains " }
                                RichSpansView { spans: const { &[card("Book of Moon", 14087893)] } }
                                strong { " Dodge: " }
                                "Just picks another monster instead."
                            }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Sky,
                badge: "2 EXCEPTIONS",
                body: const { &[
                    strong("Equip Spell activations"),
                    t(" always target their equipped monster by game rule; declaring an attack is an "),
                    strong("Attack Target"),
                    t(", never a card-effect target (see "),
                    lesson_link("Boss Protections (5.2)", BootcampChapterKey::Rulings, "boss-protections"),
                    t(")."),
                ] },
            }
        }
    }
}

/// Lesson 1.7 [Static Visual] — 2-Gate CSS Decision Tree + 4 Specimens
#[component]
pub fn ChainLitmusDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "DOES IT START A CHAIN? (2-STEP CHECK)",
            subtitle: "STEP 1 (SPELL/TRAP CARD) → STEP 2 (: OR ; CHECK)",
            aria_label: "Two-step chart checking whether a card starts a Chain using Step 1 Spell or Trap Card activation and Step 2 presence of colon or semicolon, with four real card examples.",
            div { class: "ndiag-tree",
                // Step 1
                div { class: "ndiag-tree-gate tone-indigo",
                    span { class: "bootcamp-ndiag-pill tone-indigo", "STEP 1" }
                    strong { "Activating a Spell/Trap Card (from hand or flipping face-up)?" }
                }
                div { class: "ndiag-tree-branches",
                    // Gate 1 YES
                    div { class: "ndiag-tree-branch tone-emerald",
                        div { class: "ndiag-branch-tag tone-emerald",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 16 }
                            "YES → STARTS A CHAIN"
                        }
                        div { class: "ndiag-specimen-box",
                            div { class: "bootcamp-ndiag-rich-line",
                                RichSpansView { spans: const { &[card("Raigeki", 12580477)] } }
                            }
                            div { class: "bootcamp-ndiag-sub-copy",
                                RichSpansView {
                                    spans: const { &[
                                        quote(const { &[qt_eff("Destroy all monsters your opponent controls.")] }),
                                        t(" No : or ; printed, yet playing the Spell Card itself always starts a Chain."),
                                    ] },
                                }
                            }
                        }
                    }
                    // Step 1 NO -> Step 2
                    div { class: "ndiag-tree-branch tone-sky",
                        div { class: "ndiag-branch-tag tone-sky",
                            IconSvg { kind: IconGlyph::ArrowDown, tone: DiagTone::Sky, size: 16 }
                            "NO → CHECK STEP 2"
                        }
                        div { class: "ndiag-tree-gate tone-sky",
                            span { class: "bootcamp-ndiag-pill tone-sky", "STEP 2" }
                            strong { "Does the effect text contain a : or ; ?" }
                        }
                        div { class: "ndiag-tree-subbranches",
                            div { class: "ndiag-leaf tone-emerald",
                                div { class: "ndiag-branch-tag tone-emerald",
                                    IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 16 }
                                    "YES → STARTS A CHAIN"
                                }
                                div { class: "ndiag-specimen-box",
                                    div { class: "bootcamp-ndiag-rich-line",
                                        RichSpansView {
                                            spans: const { &[
                                                card("Effect Veiler", 97268402),
                                                t(" · "),
                                                card("Dragon Ravine", 62265044),
                                            ] },
                                        }
                                    }
                                    div { class: "bootcamp-ndiag-sub-copy",
                                        RichSpansView {
                                            spans: const { &[
                                                quote(const { &[
                                                    qt_cond("Once per turn"),
                                                    qt_punct(":"),
                                                    qt_plain(" You can "),
                                                    qt_cost("discard 1 card, then activate 1 of these effects"),
                                                    qt_punct(";"),
                                                    qt_plain(" "),
                                                    qt_eff("..."),
                                                ] }),
                                            ] },
                                        }
                                    }
                                }
                            }
                            div { class: "ndiag-leaf tone-rose",
                                div { class: "ndiag-branch-tag tone-rose",
                                    IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 16 }
                                    "NO → NO CHAIN (ALWAYS ON / BUILT-IN)"
                                }
                                div { class: "ndiag-specimen-box",
                                    div { class: "bootcamp-ndiag-rich-line",
                                        RichSpansView {
                                            spans: const { &[
                                                card("Cyber Dragon", 70095154),
                                                t(" · "),
                                                card("Jinzo", 77585513),
                                            ] },
                                        }
                                    }
                                    div { class: "bootcamp-ndiag-sub-copy",
                                        RichSpansView {
                                            spans: const { &[
                                                quote(const { &[
                                                    qt_plain("If only your opponent controls a monster, you can Special Summon this card (from your hand)."),
                                                ] }),
                                            ] },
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
}

/// Lesson 1.8 [Static Visual] — 2×2 Monster Effect Quadrant + "You can" Bar
/// (100% plain English — zero forward acronyms from Module 02+.)
#[component]
pub fn MonsterEffectTypesDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "4 MONSTER EFFECT TYPES",
            subtitle: "ALL 4 MONSTER EFFECT TYPES + OPTIONAL vs. MANDATORY CHECK",
            aria_label: "Four-part overview comparing Continuous, Ignition, Trigger, and Quick Monster Effects side by side, followed by the You Can Optional versus Mandatory check.",
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "bootcamp-ndiag-card tone-neutral",
                    div { class: "ndiag-row-hdr-plain",
                        span { class: "bootcamp-ndiag-pill tone-neutral", "NO CHAIN · PASSIVE" }
                        h4 { class: "bootcamp-ndiag-card-title", "1. Continuous Effect" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Jinzo", 77585513),
                                t(" — No : or ; printed. Active immediately while face-up; stops the instant it leaves the field or flips face-down."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-sky",
                    div { class: "ndiag-row-hdr-plain",
                        span { class: "bootcamp-ndiag-pill tone-sky", "YOUR OPEN MAIN PHASE · SLOW" }
                        h4 { class: "bootcamp-ndiag-card-title", "2. Ignition Effect" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Lonefire Blossom", 48686504),
                                t(" — Manual activation during your own open Main Phase only. Starts a new Chain; cannot answer opponent plays."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-amber",
                    div { class: "ndiag-row-hdr-plain",
                        span { class: "bootcamp-ndiag-pill tone-amber", "EVENT-BASED · EITHER TURN" }
                        h4 { class: "bootcamp-ndiag-card-title", "3. Trigger Effect" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Armageddon Knight", 28985331),
                                t(" — Fires after a Summon or Graveyard event. Simultaneous triggers stack in official order ("),
                                lesson_link("Trigger Ordering (2.4)", BootcampChapterKey::Chains, "chain-blocking-segoc"),
                                t(")."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-indigo",
                    div { class: "ndiag-row-hdr-plain",
                        span { class: "bootcamp-ndiag-pill tone-indigo", "FAST · EITHER TURN" }
                        h4 { class: "bootcamp-ndiag-card-title", "4. Quick Effect" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Effect Veiler", 97268402),
                                t(" — Prints "),
                                quote(const { &[qt_cond("(Quick Effect)")] }),
                                t(". Chains directly to plays on either player's turn ("),
                                lesson_link("Spell Speeds (2.2)", BootcampChapterKey::Chains, "spell-speeds-damage-step"),
                                t(")."),
                            ] },
                        }
                    }
                }
            }
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "ndiag-opt-pill tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "OPTIONAL (YOU CAN)" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Armageddon Knight", 28985331),
                                t(" — You choose whether to activate."),
                            ] },
                        }
                    }
                }
                div { class: "ndiag-opt-pill tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-rose", "MANDATORY (NO YOU CAN)" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Sangan", 26202165),
                                t(" — Must activate & never misses timing ("),
                                lesson_link("Missing the Timing (2.7)", BootcampChapterKey::Chains, "conjunctions-missing-timing"),
                                t(")."),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum QuotedNamesBulletsBand {
    Names,
    #[default]
    Bullets,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BulletLabState {
    /// true = Triple Tactics Talent ("Activate 1 ... ;"), false = Mahaama ("apply 1 ... .")
    pick_at_activation: bool,
    /// Selected bullet index on Triple Tactics Talent (0..=2); default 0 ("Draw 2 cards.")
    ttt_choice: usize,
    /// Mahaama resolution step: None = Chain Window (blind), Some(0 | 1) = resolved pick
    mahaama_resolve_pick: Option<usize>,
    /// Kashtira Fenrir divider specimen: true = Compiler ① ② split (default), false = Raw English paragraph
    fenrir_split: bool,
}

impl Default for BulletLabState {
    fn default() -> Self {
        Self {
            pick_at_activation: true,
            ttt_choice: 0,
            mahaama_resolve_pick: None,
            fenrir_split: true,
        }
    }
}

/// Lesson 1.9 [Direct-Manipulation Tabletop] — Band 1: Quoted Name Matcher · Band 2: Live Card-Text Tabletop
#[component]
pub fn QuotedNamesBulletsDiagram(#[props(default)] band: QuotedNamesBulletsBand) -> Element {
    let mut lab = use_signal(BulletLabState::default);
    let state = lab();

    if band == QuotedNamesBulletsBand::Names {
        return rsx! {
            DiagramShell {
                title: "QUOTED NAMES, ARCHETYPES & MENTIONS",
                subtitle: "EXACT CARD TITLE · SHARED ARCHETYPE · EFFECT TEXT BOX",
                aria_label: "Three-mode card matching comparison: Exact Name matches only one exact card title like Blue-Eyes White Dragon; Archetype matches any card containing a quoted theme phrase like Swordsoul or Kashtira; Mentions checks the effect text box for a printed card name like Fallen of Albaz on Branded Fusion.",
                div { class: "bootcamp-ndiag-tracks cols-3",
                    // Card 1: Exact Name
                    div { class: "bootcamp-ndiag-card tone-sky",
                        span { class: "bootcamp-ndiag-pill tone-sky", "1 · EXACT NAME" }
                        span { class: "ndiag-match-scope tone-sky", "CHECKS: FULL TITLE" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: const { &[
                                    quote(const { &[qt_plain("\"Blue-Eyes White Dragon\"")] }),
                                    t(" — matches "),
                                    strong("only"),
                                    t(" that exact card ("),
                                    card("Blue-Eyes White Dragon", 89631139),
                                    t(")."),
                                ] },
                            }
                        }
                    }
                    // Card 2: Archetype
                    div { class: "bootcamp-ndiag-card tone-teal",
                        span { class: "bootcamp-ndiag-pill tone-teal", "2 · ARCHETYPE" }
                        span { class: "ndiag-match-scope tone-teal", "CHECKS: TITLE PHRASE" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: const { &[
                                    quote(const { &[qt_plain("\"Swordsoul\" / \"Kashtira\"")] }),
                                    t(" — matches "),
                                    strong("any card"),
                                    t(" containing that phrase (e.g., "),
                                    card("Kashtira Fenrir", 32909498),
                                    t(")."),
                                ] },
                            }
                        }
                    }
                    // Card 3: Mentions
                    div { class: "bootcamp-ndiag-card tone-indigo",
                        span { class: "bootcamp-ndiag-pill tone-indigo", "3 · MENTIONS" }
                        span { class: "ndiag-match-scope tone-indigo", "CHECKS: TEXT BOX" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: const { &[
                                    quote(const { &[qt_plain("mentions \"Fallen of Albaz\"")] }),
                                    t(" — checks the "),
                                    strong("text box"),
                                    t(" for that printed name ("),
                                    card("Branded Fusion", 44362883),
                                    t(")."),
                                ] },
                            }
                        }
                    }
                }
                RichBanner {
                    tone: DiagTone::Sky,
                    badge: "WHERE IT LOOKS",
                    body: const { &[
                        t("Quoted names and archetypes scan the "),
                        strong("card title"),
                        t("; "),
                        quote(const { &[qt_plain("mentions")] }),
                        t(" scans the "),
                        strong("effect text box"),
                        t(" instead."),
                    ] },
                }
            }
        };
    }

    const TTT_BULLETS: [&str; 3] = [
        "Draw 2 cards.",
        "Take control of 1 monster your opponent controls until the End Phase.",
        "Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.",
    ];
    const TTT_SHORT: [&str; 3] = [
        "● Draw 2 cards.",
        "● Take control of 1 monster until End Phase.",
        "● Look at opponent's hand & shuffle 1 to Deck.",
    ];
    const MAHAAMA_BULLETS: [&str; 2] = [
        "Gain LP equal to that battle damage.",
        "Inflict damage to your opponent equal to that battle damage.",
    ];
    const ASH_BULLETS: [&str; 3] = [
        "Add a card(s) from the Deck to the hand.",
        "Special Summon a Monster Card(s) from the Deck.",
        "Send a card(s) from the Deck to the GY.",
    ];

    let ttt_idx = state.ttt_choice.min(2);
    let ash_can_chain = ttt_idx == 0;

    rsx! {
        DiagramShell {
            title: "CHOICE BULLET TIMING (●) & EFFECT DIVIDERS (① ②)",
            subtitle: "LIVE CARD-TEXT TABLETOP · PICK NOW (;) VS. PICK AT RESOLUTION (.)",
            aria_label: "Live Card-Text Tabletop comparing Activate 1 of these effects with a semicolon on Triple Tactics Talent (where selecting each bullet dynamically updates whether Ash Blossom & Joyous Spring can chain) versus apply 1 of these effects with a period on Mahaama the Fairy Dragon (where the opponent faces a blind Chain Window until you resolve a bullet), paired with Ash Blossom's non-choice trigger list and Kashtira Fenrir's Raw versus ① ② Split compiler divider specimen.",
            // Top 2-Way Tactile Mode Rocker (zero role="tablist")
            div { class: "ndiag-bullet-rocker",
                button {
                    r#type: "button",
                    class: if state.pick_at_activation {
                        "ndiag-rocker-btn is-active tone-amber"
                    } else {
                        "ndiag-rocker-btn"
                    },
                    "aria-pressed": "{state.pick_at_activation}",
                    onclick: move |_| {
                        let mut next = *lab.peek();
                        next.pick_at_activation = true;
                        lab.set(next);
                    },
                    span { class: "ndiag-rocker-syntax",
                        span { class: "bootcamp-qt-cost", "Activate 1" }
                        span { class: "bootcamp-qt-punct", ";" }
                    }
                    span { class: "ndiag-rocker-meta", "· Pick Now" }
                }
                button {
                    r#type: "button",
                    class: if !state.pick_at_activation {
                        "ndiag-rocker-btn is-active tone-emerald"
                    } else {
                        "ndiag-rocker-btn"
                    },
                    "aria-pressed": "{!state.pick_at_activation}",
                    onclick: move |_| {
                        let mut next = *lab.peek();
                        next.pick_at_activation = false;
                        next.mahaama_resolve_pick = None;
                        lab.set(next);
                    },
                    span { class: "ndiag-rocker-syntax",
                        span { class: "bootcamp-qt-eff", "apply 1" }
                        span { class: "bootcamp-qt-punct", "." }
                    }
                    span { class: "ndiag-rocker-meta", "· Pick at Resolution" }
                }
            }

            // Top Tier — 2-Column Tabletop Stage (Live Card Text | Chain Window)
            div { class: "ndiag-bullet-stage",
                if state.pick_at_activation {
                    // Mode A — Left Pane: Triple Tactics Talent Live Card Text
                    div { class: "ndiag-bullet-pane ndiag-bullet-card-pane",
                        div { class: "ndiag-bullet-pane-head",
                            div { class: "ndiag-bullet-title-group",
                                span { class: "ndiag-bullet-kicker", "LIVE CARD TEXT" }
                                span { class: "ndiag-bullet-card-title",
                                    RichSpansView {
                                        spans: const { &[card("Triple Tactics Talent", 25311006)] },
                                    }
                                }
                            }
                            span { class: "bootcamp-ndiag-pill tone-amber", "AT ACTIVATION" }
                        }
                        div { class: "ndiag-bullet-lead",
                            RichSpansView {
                                spans: const { &[
                                    quote(const { &[
                                        qt_cond("If your opponent has activated a monster effect during your Main Phase this turn"),
                                        qt_punct(":"),
                                        qt_plain(" "),
                                        qt_cost("Activate 1 of these effects"),
                                        qt_punct(";"),
                                    ] }),
                                ] },
                            }
                        }
                        div { class: "ndiag-bullet-choices",
                            for (idx, line) in TTT_BULLETS.iter().enumerate() {
                                button {
                                    key: "ttt-b-{idx}",
                                    r#type: "button",
                                    class: if ttt_idx == idx {
                                        "ndiag-bullet-choice is-selected tone-amber"
                                    } else {
                                        "ndiag-bullet-choice"
                                    },
                                    "aria-pressed": "{ttt_idx == idx}",
                                    onclick: move |_| {
                                        let mut next = *lab.peek();
                                        next.ttt_choice = idx;
                                        lab.set(next);
                                    },
                                    span { class: "ndiag-choice-radio", "aria-hidden": "true",
                                        if ttt_idx == idx { "◉" } else { "○" }
                                    }
                                    span { class: "ndiag-choice-copy", "● {line}" }
                                    if ttt_idx == idx {
                                        span { class: "ndiag-choice-icon",
                                            IconSvg {
                                                kind: IconGlyph::Lock,
                                                tone: DiagTone::Amber,
                                                size: 14,
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Mode A — Right Pane: Live Chain Window Reaction
                    div { class: "ndiag-bullet-pane ndiag-bullet-chain-pane",
                        div { class: "ndiag-bullet-pane-head",
                            span { class: "ndiag-bullet-kicker", "CHAIN WINDOW" }
                            span { class: "ndiag-match-scope tone-amber", "DECLARED UPFRONT" }
                        }
                        div { class: "ndiag-chain-box tone-amber",
                            div { class: "ndiag-chain-box-lbl",
                                IconSvg {
                                    kind: IconGlyph::Lock,
                                    tone: DiagTone::Amber,
                                    size: 14,
                                }
                                span { "STEP 1 · YOU DECLARED" }
                            }
                            div { class: "ndiag-chain-declared", "{TTT_SHORT[ttt_idx]}" }
                        }
                        div {
                            class: if ash_can_chain {
                                "ndiag-chain-box tone-rose"
                            } else {
                                "ndiag-chain-box tone-neutral"
                            },
                            div { class: "ndiag-chain-box-lbl",
                                span { "STEP 2 · OPPONENT'S HAND" }
                            }
                            div { class: "ndiag-chain-card",
                                RichSpansView {
                                    spans: const { &[card("Ash Blossom & Joyous Spring", 14558127)] },
                                }
                            }
                            if ash_can_chain {
                                span { class: "ndiag-verdict-chip is-can", "✓ CAN CHAIN" }
                                p { class: "ndiag-chain-reason",
                                    "Drawing counts as adding from the Deck — Ash Blossom can chain and negate."
                                }
                            } else if ttt_idx == 1 {
                                span { class: "ndiag-verdict-chip is-cannot", "✕ CANNOT CHAIN" }
                                p { class: "ndiag-chain-reason",
                                    "Taking control never adds, Special Summons, or sends from the Deck."
                                }
                            } else {
                                span { class: "ndiag-verdict-chip is-cannot", "✕ CANNOT CHAIN" }
                                p { class: "ndiag-chain-reason",
                                    "Shuffling from hand to Deck never adds, Special Summons, or sends from the Deck."
                                }
                            }
                        }
                        div { class: "ndiag-bullet-footnote",
                            RichSpansView {
                                spans: const { &[
                                    t("Older "),
                                    quote(const { &[qt_cost("activate 1"), qt_punct(".")] }),
                                    t(" on "),
                                    card("Elemental HERO Stratos", 40044918),
                                    t(" also picks upfront."),
                                ] },
                            }
                        }
                    }
                } else {
                    // Mode B — Left Pane: Mahaama the Fairy Dragon Live Card Text
                    div { class: "ndiag-bullet-pane ndiag-bullet-card-pane",
                        div { class: "ndiag-bullet-pane-head",
                            div { class: "ndiag-bullet-title-group",
                                span { class: "ndiag-bullet-kicker", "LIVE CARD TEXT" }
                                span { class: "ndiag-bullet-card-title",
                                    RichSpansView {
                                        spans: const { &[card("Mahaama the Fairy Dragon", 545781)] },
                                    }
                                }
                            }
                            span { class: "bootcamp-ndiag-pill tone-emerald", "AT RESOLUTION" }
                        }
                        div { class: "ndiag-bullet-lead",
                            RichSpansView {
                                spans: const { &[
                                    quote(const { &[
                                        qt_cond("During your opponent's turn, when either player takes battle damage"),
                                        qt_punct(":"),
                                        qt_plain(" "),
                                        qt_eff("You can Special Summon this card from your hand, then apply 1 of these effects"),
                                        qt_punct("."),
                                    ] }),
                                ] },
                            }
                        }
                        div { class: "ndiag-bullet-choices",
                            for (idx, line) in MAHAAMA_BULLETS.iter().enumerate() {
                                button {
                                    key: "mah-b-{idx}",
                                    r#type: "button",
                                    class: match state.mahaama_resolve_pick {
                                        Some(sel) if sel == idx => "ndiag-bullet-choice is-selected tone-emerald",
                                        Some(_) => "ndiag-bullet-choice is-dimmed",
                                        None => "ndiag-bullet-choice is-blind",
                                    },
                                    "aria-pressed": "{state.mahaama_resolve_pick == Some(idx)}",
                                    onclick: move |_| {
                                        let mut next = *lab.peek();
                                        next.mahaama_resolve_pick = if next.mahaama_resolve_pick == Some(idx) {
                                            None
                                        } else {
                                            Some(idx)
                                        };
                                        lab.set(next);
                                    },
                                    span { class: "ndiag-choice-radio", "aria-hidden": "true",
                                        match state.mahaama_resolve_pick {
                                            Some(sel) if sel == idx => "◉",
                                            Some(_) => "○",
                                            None => "?",
                                        }
                                    }
                                    span { class: "ndiag-choice-copy", "● {line}" }
                                    if state.mahaama_resolve_pick == Some(idx) {
                                        span { class: "ndiag-choice-icon",
                                            IconSvg {
                                                kind: IconGlyph::Check,
                                                tone: DiagTone::Emerald,
                                                size: 14,
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Mode B — Right Pane: Blind Chain Window -> Resolution
                    div { class: "ndiag-bullet-pane ndiag-bullet-chain-pane",
                        div { class: "ndiag-bullet-pane-head",
                            span { class: "ndiag-bullet-kicker", "CHAIN WINDOW → RESOLUTION" }
                            span { class: "ndiag-match-scope tone-indigo", "HIDDEN MID-CHAIN" }
                        }
                        div { class: "ndiag-chain-box tone-indigo",
                            div { class: "ndiag-chain-box-lbl",
                                span { "1 · CHAIN WINDOW" }
                            }
                            span { class: "ndiag-verdict-chip is-blind", "OPPONENT SEES: ???" }
                            p { class: "ndiag-chain-reason",
                                "Must decide whether to chain blind before you choose."
                            }
                        }
                        div {
                            class: if state.mahaama_resolve_pick.is_some() {
                                "ndiag-chain-box tone-emerald"
                            } else {
                                "ndiag-chain-box tone-neutral"
                            },
                            div { class: "ndiag-chain-box-lbl",
                                if state.mahaama_resolve_pick.is_some() {
                                    IconSvg {
                                        kind: IconGlyph::Check,
                                        tone: DiagTone::Emerald,
                                        size: 14,
                                    }
                                }
                                span { "2 · RESOLUTION" }
                            }
                            if let Some(pick_idx) = state.mahaama_resolve_pick {
                                div { class: "ndiag-resolve-head",
                                    span { class: "ndiag-verdict-chip is-resolved", "APPLIED AT RESOLUTION" }
                                    button {
                                        r#type: "button",
                                        class: "ndiag-reset-btn",
                                        onclick: move |_| {
                                            let mut next = *lab.peek();
                                            next.mahaama_resolve_pick = None;
                                            lab.set(next);
                                        },
                                        "↺ Chain Window"
                                    }
                                }
                                div { class: "ndiag-chain-declared", "● {MAHAAMA_BULLETS[pick_idx]}" }
                                p { class: "ndiag-chain-reason", "Too late for opponent to react." }
                            } else {
                                span { class: "ndiag-verdict-chip is-standby", "STANDBY · UNANNOUNCED" }
                                p { class: "ndiag-chain-reason",
                                    "No bullet is declared while building the Chain — you choose a bullet only when this effect resolves."
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Tier — Side-by-Side Real-Text Specimens
            div { class: "ndiag-bullet-specimens",
                // Bottom-Left: Trigger-List ● (Ash Blossom — flat non-interactive list)
                div { class: "ndiag-specimen-panel tone-sky",
                    div { class: "ndiag-specimen-head",
                        div { class: "ndiag-bullet-title-group",
                            span { class: "bootcamp-ndiag-pill tone-sky", "TRIGGER-LIST ●" }
                            span { class: "ndiag-bullet-card-title",
                                RichSpansView {
                                    spans: const { &[card("Ash Blossom & Joyous Spring", 14558127)] },
                                }
                            }
                        }
                        span { class: "ndiag-match-scope tone-sky", "NOT A CHOICE" }
                    }
                    div { class: "ndiag-specimen-lead",
                        RichSpansView {
                            spans: const { &[
                                quote(const { &[
                                    qt_cond("…includes any of these effects (Quick Effect)"),
                                    qt_punct(":"),
                                ] }),
                            ] },
                        }
                    }
                    ul { class: "ndiag-trigger-list",
                        for (idx, item) in ASH_BULLETS.iter().enumerate() {
                            li { key: "ash-t-{idx}", class: "ndiag-trigger-row",
                                span { class: "ndiag-trigger-bolt", "aria-hidden": "true",
                                    IconSvg {
                                        kind: IconGlyph::Bolt,
                                        tone: DiagTone::Sky,
                                        size: 14,
                                    }
                                }
                                span { "● {item}" }
                            }
                        }
                    }
                    p { class: "ndiag-specimen-cap",
                        "Not a choice — any 1 listed Deck action lets you activate it."
                    }
                }

                // Bottom-Right: Compiler ① ② (Kashtira Fenrir — Raw vs ① ② Split)
                div { class: "ndiag-specimen-panel tone-teal",
                    div { class: "ndiag-specimen-head",
                        div { class: "ndiag-bullet-title-group",
                            span { class: "bootcamp-ndiag-pill tone-teal", "COMPILER ① ②" }
                            span { class: "ndiag-bullet-card-title",
                                RichSpansView {
                                    spans: const { &[card("Kashtira Fenrir", 32909498)] },
                                }
                            }
                        }
                        div { class: "ndiag-split-switch",
                            button {
                                r#type: "button",
                                class: if !state.fenrir_split {
                                    "ndiag-split-btn is-active"
                                } else {
                                    "ndiag-split-btn"
                                },
                                "aria-pressed": "{!state.fenrir_split}",
                                onclick: move |_| {
                                    let mut next = *lab.peek();
                                    next.fenrir_split = false;
                                    lab.set(next);
                                },
                                "Raw"
                            }
                            button {
                                r#type: "button",
                                class: if state.fenrir_split {
                                    "ndiag-split-btn is-active"
                                } else {
                                    "ndiag-split-btn"
                                },
                                "aria-pressed": "{state.fenrir_split}",
                                onclick: move |_| {
                                    let mut next = *lab.peek();
                                    next.fenrir_split = true;
                                    lab.set(next);
                                },
                                "① ② Split"
                            }
                        }
                    }
                    if state.fenrir_split {
                        div { class: "ndiag-fenrir-blocks",
                            div { class: "ndiag-fenrir-row",
                                span { class: "ndiag-fenrir-tag is-inherent", "Inherent" }
                                div { class: "ndiag-fenrir-copy",
                                    span { "If you control no monsters, you can Special Summon this card (from your hand)." }
                                    span { class: "ndiag-fenrir-opt",
                                        "You can only use each of the following effects of \"Kashtira Fenrir\" once per turn."
                                    }
                                }
                            }
                            div { class: "ndiag-fenrir-row",
                                span { class: "ndiag-fenrir-tag is-num", "①" }
                                span { class: "ndiag-fenrir-copy",
                                    "During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand."
                                }
                            }
                            div { class: "ndiag-fenrir-row",
                                span { class: "ndiag-fenrir-tag is-num", "②" }
                                span { class: "ndiag-fenrir-copy",
                                    "When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down."
                                }
                            }
                        }
                    } else {
                        div { class: "ndiag-fenrir-raw",
                            "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Fenrir\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down."
                        }
                        p { class: "ndiag-specimen-cap",
                            "Printed English runs every clause together into one unbroken paragraph."
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// MODULE 02: CHAINS, SPELL SPEED & TIMING (5 Native Diagrams: 2.2–2.5, 2.7)
// ============================================================================

/// Lesson 2.2 [Always-Visible + Optional Spotlight] — 4×3 Triangular Spell Speed Legality Matrix
#[component]
pub fn SpellSpeedLegalityDiagram() -> Element {
    let spot = use_signal(|| None::<(usize, bool)>);
    let cur = spot().map(|(i, _)| i);

    const COLS: [(&str, &str, &[RichSpan]); 4] = [
        (
            "Speed 1 Top",
            "Speed 1",
            const {
                &[t(
                    "Normal/Continuous/Field/Equip/Ritual Spell, face-up Spell or Spell Graveyard effect (even Quick-Play GY), Ignition, or Trigger on top: Spell Speed 2 or 3 can chain.",
                )]
            },
        ),
        (
            "Speed 2 Top",
            "Speed 2",
            const {
                &[t(
                    "Quick-Play Spell Card, Trap Card, face-up Continuous Trap effect, Trap Graveyard effect (including Counter Trap GY), or Quick Effect on top: Spell Speed 2 or 3 can chain.",
                )]
            },
        ),
        (
            "Speed 3 Top",
            "Speed 3",
            const {
                &[
                    t("Counter Trap Card activation on top: "),
                    strong("only"),
                    t(" another Spell Speed 3 Counter Trap Card can answer! (Counter Trap Graveyard effects are Spell Speed 2.)"),
                ]
            },
        ),
        (
            "Sealed",
            "Lock",
            const {
                &[
                    card("Super Polymerization", 48130397),
                    t(" locks out both players' responses, and "),
                    card("Accesscode Talker", 86066372),
                    t(" locks out all opponent responses—even Counter Traps."),
                ]
            },
        ),
    ];

    struct SpeedRow {
        label: &'static str,
        sub: &'static str,
        tone: DiagTone,
        cells: [bool; 4],
        star_col0: bool,
    }

    const ROWS: [SpeedRow; 3] = [
        SpeedRow {
            label: "Chain Speed 1?",
            sub: "Slow",
            tone: DiagTone::Sky,
            cells: [false, false, false, false],
            star_col0: true,
        },
        SpeedRow {
            label: "Chain Speed 2?",
            sub: "Fast",
            tone: DiagTone::Indigo,
            cells: [true, true, false, false],
            star_col0: false,
        },
        SpeedRow {
            label: "Chain Speed 3?",
            sub: "Counter",
            tone: DiagTone::Pink,
            cells: [true, true, true, false],
            star_col0: false,
        },
    ];

    let col_cls = |idx: usize, base: &str| match cur {
        Some(active) if active == idx => format!("{base} is-col-spot"),
        Some(_) => format!("{base} is-col-dim"),
        None => base.to_string(),
    };

    rsx! {
        DiagramShell {
            title: "WHAT CAN CHAIN TO WHAT? (SPELL SPEED CHART)",
            subtitle: "CHAIN ONLY WITH EQUAL OR HIGHER SPELL SPEED (SPEED 1 → SPEED 2 → SPEED 3)",
            aria_label: "Four by three Spell Speed chart showing whether Spell Speed 1, 2, or 3 can chain to Spell Speed 1, Spell Speed 2, Spell Speed 3 Counter Trap, or Unrespondable cards.",
            div { class: "ndiag-ss-grid", role: "table", "aria-label": "Spell Speed chart",
                div { class: "ndiag-ss-hdr", role: "row",
                    div { class: "ndiag-timing-corner", role: "columnheader", "RESPONSE" }
                    for (idx, (full, short, _)) in COLS.iter().enumerate() {
                        button {
                            key: "ss-h-{idx}",
                            r#type: "button",
                            role: "columnheader",
                            class: "{col_cls(idx, \"ndiag-spot-colbtn\")}",
                            "aria-pressed": "{cur == Some(idx)}",
                            onmouseenter: move |_| spot_hover_in(spot, idx),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, idx),
                            span { class: "ndiag-lbl-full", "{full}" }
                            span { class: "ndiag-lbl-short", "{short}" }
                        }
                    }
                }
                for row in ROWS.iter() {
                    div { key: "ss-r-{row.label}", class: "ndiag-ss-row", role: "row",
                        div { class: "ndiag-row-hdr {row.tone.cls()}", role: "rowheader",
                            strong { class: "ndiag-row-title", "{row.label}" }
                            span { class: "ndiag-row-sub", "{row.sub}" }
                        }
                        for (c_idx, ok) in row.cells.iter().enumerate() {
                            div {
                                key: "ss-c-{row.label}-{c_idx}",
                                role: "cell",
                                class: "{spot_bool_cls(cur, c_idx, *ok)}",
                                IconSvg {
                                    kind: if *ok { IconGlyph::Check } else if c_idx == 3 { IconGlyph::Lock } else { IconGlyph::Cross },
                                    tone: if *ok { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 18,
                                }
                                if row.star_col0 && c_idx == 0 {
                                    span { class: "ndiag-footnote-star", "*" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(idx) = cur {
                div { class: "ndiag-spot-caption",
                    strong { "{COLS[idx].0}: " }
                    RichSpansView { spans: COLS[idx].2 }
                }
            }
            RichBanner {
                tone: DiagTone::Purple,
                badge: "UNRESPONDABLE & *NOTE",
                body: const { &[
                    t("Unrespondable effects such as "),
                    card("Super Polymerization", 48130397),
                    t(" and "),
                    card("Accesscode Talker", 86066372),
                    t(" seal the top of the Chain even against Spell Speed 3 Counter Traps. "),
                    strong("*"),
                    t(" Simultaneous Spell Speed 1 Triggers still stack together before fast responses (see "),
                    lesson_link("Chain Blocking (2.4)", BootcampChapterKey::Chains, "chain-blocking-segoc"),
                    t(")."),
                ] },
            }
        }
    }
}

/// Lesson 2.3 [Static Visual] — Fast Effect Timing Loop
#[component]
pub fn FastEffectTimingDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "FAST EFFECT TIMING LOOP",
            subtitle: "WHO ACTS FIRST · TURN PLAYER PRIORITY HANDOFF → OPEN GAME STATE",
            aria_label: "Two-row timing chart showing Turn Player Open Game State, Action or Summon Trigger Check, priority handoff to Opponent Fast Effect Window, Chain Resolution, and return to an Open Game State.",
            div { class: "ndiag-swimlane",
                // Top Lane: Turn Player
                div { class: "ndiag-lane-band tone-emerald",
                    div { class: "ndiag-lane-tag tone-emerald", "TURN PLAYER'S TURN" }
                    div { class: "ndiag-lane-steps",
                        div { class: "ndiag-swim-step tone-emerald",
                            span { class: "bootcamp-ndiag-pill tone-emerald", "1 · OPEN STATE" }
                            strong { "Turn Player Slow Action" }
                            div { class: "bootcamp-ndiag-sub-copy",
                                RichSpansView {
                                    spans: const { &[
                                        t("Non-Chain action: Normal Summon, Set, or "),
                                        card("Cyber Dragon", 70095154),
                                        t(" (or start a Chain with a Normal Spell)."),
                                    ] },
                                }
                            }
                        }
                        div { class: "ndiag-swim-conn",
                            IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Emerald, size: 16 }
                        }
                        div { class: "ndiag-swim-step tone-sky",
                            span { class: "bootcamp-ndiag-pill tone-sky", "2 · ACTION / SUMMON" }
                            strong { "Triggers & Turn Player Fast Effects" }
                            span { class: "bootcamp-ndiag-sub-copy", "Triggers stack first; if none, the Turn Player gets the first Closed Game State Fast Effect window before passing." }
                        }
                        div { class: "ndiag-swim-conn is-via",
                            IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Indigo, size: 15 }
                            span { class: "ndiag-via-tag", "via 3" }
                        }
                        div { class: "ndiag-swim-step tone-indigo",
                            span { class: "bootcamp-ndiag-pill tone-indigo", "4 · RESOLVE CHAIN" }
                            strong { "Resolve Backwards" }
                            span { class: "bootcamp-ndiag-sub-copy", "Chain resolves top-down → re-check triggers." }
                        }
                    }
                }
                // Bottom Lane: Opponent
                div { class: "ndiag-lane-band tone-amber",
                    div { class: "ndiag-lane-tag tone-amber", "OPPONENT'S RESPONSE" }
                    div { class: "ndiag-opp-handoff",
                        div { class: "ndiag-baton-row",
                            span { class: "ndiag-baton-pill tone-amber",
                                IconSvg { kind: IconGlyph::ArrowDown, tone: DiagTone::Amber, size: 15 }
                                "2 → 3 · PASS TO OPPONENT"
                            }
                            span { class: "ndiag-baton-pill tone-indigo",
                                IconSvg { kind: IconGlyph::ArrowUp, tone: DiagTone::Indigo, size: 15 }
                                "3 → 4 · RESOLVE CHAIN"
                            }
                        }
                        div { class: "ndiag-swim-step tone-amber",
                            span { class: "bootcamp-ndiag-pill tone-amber", "3 · OPPONENT FAST WINDOW (SPEED 2+)" }
                            div { class: "bootcamp-ndiag-rich-line",
                                RichSpansView {
                                    spans: const { &[
                                        t("After the Turn Player passes their Fast Effect window (or tries to exit a Phase), Opponent gets a window as Chain Link 1 for "),
                                        card("Book of Moon", 14087893),
                                        t(" or "),
                                        card("Nibiru, the Primal Being", 27204311),
                                        t(" (or as Chain Link 2 immediately after the Turn Player activates a Spell/Effect)."),
                                    ] },
                                }
                            }
                        }
                    }
                }
                // Return Loop Bar
                div { class: "ndiag-return-loop",
                    span { class: "ndiag-loop-line" }
                    span { class: "ndiag-loop-label", "↶ AFTER RESOLUTION & BOTH PASS → RETURNS TO 1. OPEN GAME STATE" }
                }
            }
        }
    }
}

/// Lesson 2.4 [Direct-Manipulation Control] — Physical Stacked Chain Tower + 4-Tier SEGOC Spine
#[component]
pub fn ChainBlockingDiagram() -> Element {
    let mut swapped = use_signal(|| false);
    let is_swapped = swapped();
    let shielded = !is_swapped;

    rsx! {
        DiagramShell {
            title: "CHAIN BLOCKING & SIMULTANEOUS TRIGGER ORDER",
            subtitle: "CHAIN LINK 1 BURIED UNDER CHAIN LINK 2 SHIELDS AGAINST DIRECT-RESPONSE NEGATES",
            aria_label: "Physical stacked Chain Tower with Swap Chain Link 1 and Chain Link 2 control demonstrating Chain Blocking against Ash Blossom and Baronne de Fleur alongside field bypass by Effect Veiler and the four-step simultaneous trigger order.",
            div { class: "ndiag-action-bar",
                button {
                    r#type: "button",
                    class: if is_swapped { "ndiag-toggle-btn ndiag-swap-btn is-danger" } else { "ndiag-toggle-btn ndiag-swap-btn is-accent" },
                    "aria-pressed": "{is_swapped}",
                    onclick: move |_| swapped.set(!is_swapped),
                    IconSvg { kind: IconGlyph::Swap, tone: if is_swapped { DiagTone::Rose } else { DiagTone::Indigo }, size: 16 }
                    "Swap Link 1 ↔ Link 2"
                }
                span { class: "bootcamp-ndiag-sub-copy",
                    if shielded {
                        "Current: Link 1 Chixiao (Shielded) · Link 2 Longyuan (Top)"
                    } else {
                        "Current: Link 1 Longyuan · Link 2 Chixiao (Exposed!)"
                    }
                }
            }
            div { class: "bootcamp-ndiag-split-2",
                // Left: Stacked Chain Tower + Interception Lanes
                div { class: "ndiag-tower-col",
                    div { class: "ndiag-tower-stack",
                        // Top Rung: CL2
                        div { class: if shielded { "ndiag-tower-card is-top tone-indigo" } else { "ndiag-tower-card is-top tone-rose" },
                            div { class: "ndiag-tower-card-head",
                                span { class: if shielded { "bootcamp-ndiag-pill tone-indigo" } else { "bootcamp-ndiag-pill tone-rose" },
                                    if shielded { "LINK 2 · TOP SHIELD" } else { "LINK 2 · TOP EXPOSED!" }
                                }
                                span { class: "ndiag-tower-badge", "INTERCEPTED HERE" }
                            }
                            div { class: "bootcamp-ndiag-rich-line",
                                RichSpansView {
                                    spans: if shielded {
                                        const { &[
                                            card("Swordsoul Strategist Longyuan", 93490856),
                                            t(" — Inflict 1200 damage (never touches Deck)."),
                                        ] }
                                    } else {
                                        const { &[
                                            card("Swordsoul Grandmaster - Chixiao", 69248256),
                                            t(" — Search 1 "),
                                            quote(const { &[qt_plain("Swordsoul")] }),
                                            t(" card from Deck!"),
                                        ] }
                                    },
                                }
                            }
                            div { class: if shielded { "ndiag-intercept-bar is-safe" } else { "ndiag-intercept-bar is-hit" },
                                IconSvg {
                                    kind: if shielded { IconGlyph::Shield } else { IconGlyph::Cross },
                                    tone: if shielded { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 18,
                                }
                                div { class: "bootcamp-ndiag-sub-copy",
                                    RichSpansView {
                                        spans: if shielded {
                                            const { &[
                                                card("Ash Blossom & Joyous Spring", 14558127),
                                                t(" deflected; "),
                                                card("Baronne de Fleur", 84815190),
                                                t(" can only chain to Link 2 (Longyuan), never Link 1!"),
                                            ] }
                                        } else {
                                            const { &[
                                                card("Ash Blossom & Joyous Spring", 14558127),
                                                t(" and "),
                                                card("Baronne de Fleur", 84815190),
                                                t(" strike Link 2 directly and negate your search!"),
                                            ] }
                                        },
                                    }
                                }
                            }
                        }
                        // Bottom Rung: CL1
                        div { class: "ndiag-tower-card is-bottom tone-emerald",
                            div { class: "ndiag-tower-card-head",
                                span { class: "bootcamp-ndiag-pill tone-emerald",
                                    if shielded { "LINK 1 · PROTECTED BASE" } else { "LINK 1 · BASE" }
                                }
                            }
                            div { class: "bootcamp-ndiag-rich-line",
                                RichSpansView {
                                    spans: if shielded {
                                        const { &[
                                            card("Swordsoul Grandmaster - Chixiao", 69248256),
                                            t(" — Search resolves safely underneath Link 2!"),
                                        ] }
                                    } else {
                                        const { &[
                                            card("Swordsoul Strategist Longyuan", 93490856),
                                            t(" — Inflict 1200 damage."),
                                        ] }
                                    },
                                }
                            }
                        }
                    }
                    // Separate dashed Field Bypass Lane
                    div { class: "ndiag-bypass-lane",
                        span { class: "bootcamp-ndiag-pill tone-amber", "FIELD-TARGET BYPASS" }
                        div { class: "bootcamp-ndiag-sub-copy",
                            RichSpansView {
                                spans: const { &[
                                    card("Effect Veiler", 97268402),
                                    t(" and "),
                                    card("Infinite Impermanence", 10045474),
                                    t(" bypass the top link and target "),
                                    card("Swordsoul Grandmaster - Chixiao", 69248256),
                                    t(" directly on the field as Chain Link 3!"),
                                ] },
                            }
                        }
                    }
                }
                // Right: Compact 4-Step Trigger Order
                div { class: "ndiag-segoc-spine",
                    span { class: "bootcamp-ndiag-pill tone-sky", "4-STEP TRIGGER ORDER" }
                    div { class: "ndiag-segoc-tier", strong { "Tier 1" } span { "Turn Player Mandatory (bottom)" } }
                    div { class: "ndiag-segoc-tier", strong { "Tier 2" } span { "Opponent Mandatory" } }
                    div { class: "ndiag-segoc-tier is-highlight", strong { "Tier 3" } span { "Turn Player Optional (your order!)" } }
                    div { class: "ndiag-segoc-tier", strong { "Tier 4" } span { "Opponent Optional → Fast Effects" } }
                }
            }
        }
    }
}

/// Lesson 2.5 [Static Visual] — 3-Column Mini LIFO Comparison Strips
#[component]
pub fn ResolvingWithoutEffectDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "RESOLVING WITHOUT EFFECT (3 EXAMPLES)",
            subtitle: "CHAIN LINK 2 RESOLVES FIRST ↓ THEN CHAIN LINK 1 CHECKS ITS LEGALITY",
            aria_label: "Three side-by-side Chain examples contrasting Continuous Spell Fire Formation Tenki fizzling, Normal Spell Reinforcement of the Army resolving, and Effect Veiler fizzling after Book of Moon.",
            div { class: "bootcamp-ndiag-tracks cols-3",
                // Strip 1: Continuous Spell
                div { class: "ndiag-lifo-strip tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-amber", "1 · CONTINUOUS / FIELD / EQUIP / PENDULUM" }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 2 ↓" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Mystical Space Typhoon", 5318639), t(" destroys it")] } }
                        }
                    }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 1" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Fire Formation - Tenki", 57103969)] } }
                        }
                    }
                    div { class: "ndiag-lifo-verdict is-no",
                        IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 17 }
                        span { strong { "FIZZLES" } " — must stay face-up on field" }
                    }
                }
                // Strip 2: Normal Spell
                div { class: "ndiag-lifo-strip tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "2 · NORMAL SPELL / TRAP" }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 2 ↓" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Mystical Space Typhoon", 5318639), t(" destroys it")] } }
                        }
                    }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 1" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Reinforcement of the Army", 32807846)] } }
                        }
                    }
                    div { class: "ndiag-lifo-verdict is-ok",
                        IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 17 }
                        span { strong { "RESOLVES!" } " — Destroying it does not negate it" }
                    }
                }
                // Strip 3: Target Dodged
                div { class: "ndiag-lifo-strip tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-sky", "3 · TARGET DODGED" }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 2 ↓" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Book of Moon", 14087893), t(" flips target face-down")] } }
                        }
                    }
                    div { class: "ndiag-lifo-link",
                        span { class: "ndiag-cl-tag", "Link 1" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Effect Veiler", 97268402)] } }
                        }
                    }
                    div { class: "ndiag-lifo-verdict is-no",
                        IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 17 }
                        span {
                            RichSpansView {
                                spans: const {
                                    &[
                                        strong("FIZZLES"),
                                        t(" — "),
                                        quote(const { &[qt_target("that face-up monster")] }),
                                        t(" gone"),
                                    ]
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 2.7 [Static Visual] — 4-Row Stacked Event-Window Timeline
#[component]
pub fn MissingTheTimingDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "MISSING THE TIMING — WHAT HAPPENED LAST?",
            subtitle: "ORDER OF EVENTS → CHECKING WHAT HAPPENED LAST",
            aria_label: "Four-row timeline comparing one-after-another then missing timing on Dupe Frog, Chain Link 2 Summon missing timing on Elemental HERO Stratos, Cost or Summon Material missing timing on Dupe Frog, and simultaneous or If triggers staying safe.",
            div { class: "ndiag-time-axis-hdr",
                span { "EARLIER EVENT" }
                span { class: "ndiag-time-axis-mid", "TIME →" }
                span { class: "ndiag-last-rail-hdr", "● LAST THING TO HAPPEN" }
            }
            div { class: "ndiag-timing-stack",
                // Row 1: "then" -> Miss
                div { class: "ndiag-event-row is-miss",
                    div { class: "ndiag-row-hdr tone-rose",
                        strong { class: "ndiag-row-title",
                            RichSpansView {
                                spans: const { &[t("1. One After Another "), quote(const { &[qt_conj("then")] })] },
                            }
                        }
                        span { class: "ndiag-row-sub", "✕ Misses Timing" }
                    }
                    div { class: "ndiag-event-track",
                        div { class: "ndiag-event-chip",
                            RichSpansView { spans: const { &[t("Destroy "), card("Dupe Frog", 46239604)] } }
                        }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Rose, size: 15 }
                        div { class: "ndiag-event-chip is-last",
                            RichSpansView { spans: const { &[card("Soul Taker", 81510157), t(" +1000 LP ● LAST")] } }
                        }
                    }
                }
                // Row 2: Chain Link 2 Summon -> Miss
                div { class: "ndiag-event-row is-miss",
                    div { class: "ndiag-row-hdr tone-rose",
                        strong { class: "ndiag-row-title", "2. Summoned on Chain Link 2" }
                        span { class: "ndiag-row-sub", "✕ Misses Timing" }
                    }
                    div { class: "ndiag-event-track",
                        div { class: "ndiag-event-chip",
                            RichSpansView { spans: const { &[t("Link 2 "), card("Call of the Haunted", 97077563), t(" → "), card("Elemental HERO Stratos", 40044918)] } }
                        }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Rose, size: 15 }
                        div { class: "ndiag-event-chip is-last",
                            "Link 1 Spell Resolves ● LAST"
                        }
                    }
                }
                // Row 3: Cost (;) or Summon Material -> Miss
                div { class: "ndiag-event-row is-miss",
                    div { class: "ndiag-row-hdr tone-rose",
                        strong { class: "ndiag-row-title", "3. Cost (;) / Material" }
                        span { class: "ndiag-row-sub", "✕ Misses Timing" }
                    }
                    div { class: "ndiag-event-track",
                        div { class: "ndiag-event-chip",
                            RichSpansView {
                                spans: const { &[
                                    card("Dupe Frog", 46239604),
                                    t(" sent as "),
                                    lesson_link("Cost (;)", BootcampChapterKey::Anatomy, "cost-target-semicolon"),
                                    t(" / Material"),
                                ] },
                            }
                        }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Rose, size: 15 }
                        div { class: "ndiag-event-chip is-last",
                            "Effect Activates / Summon Completes ● LAST"
                        }
                    }
                }
                // Row 4: Simultaneous / "If:" -> Safe
                div { class: "ndiag-event-row is-safe",
                    div { class: "ndiag-row-hdr tone-emerald",
                        strong { class: "ndiag-row-title",
                            RichSpansView {
                                spans: const { &[t("4. Simultaneous / "), quote(const { &[qt_cond("If"), qt_punct(":")] })] },
                            }
                        }
                        span { class: "ndiag-row-sub", "✓ Always Triggers" }
                    }
                    div { class: "ndiag-event-track",
                        div { class: "ndiag-event-chip is-same-moment",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 16 }
                            span { "Event A + Event B ● SAME MOMENT  ·  " }
                            RichSpansView {
                                spans: const { &[quote(const { &[qt_cond("If"), qt_punct(":")] })] },
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// MODULE 03: BOARD ZONES, TURN PHASES & COMBAT (4 Diagrams: 3.1, 3.2, 3.4, 3.5)
// ============================================================================

/// Lesson 3.1 [Static Visual] — Side-by-Side Going 1st vs. 2nd Blueprint + Deck/Win Strip
#[component]
pub fn DuelSetupDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "GOING 1ST vs. GOING 2ND",
            subtitle: "TURN 1 vs. TURN 2 · DECK LIMITS & 3 OFFICIAL WIN CONDITIONS",
            aria_label: "Side-by-side comparison of Going 1st Turn 1 with 5 cards, skipped Draw and Battle against Going 2nd Turn 2 with 6 cards, Draw and Battle enabled, plus Life Points, Deck limits, and Win Conditions.",
            div { class: "bootcamp-ndiag-tracks cols-2",
                // Going 1st
                div { class: "bootcamp-ndiag-card tone-indigo",
                    div { class: "ndiag-seat-hdr",
                        span { class: "bootcamp-ndiag-pill tone-indigo", "GOING 1ST · TURN 1" }
                        div { class: "ndiag-card-fan", "aria-hidden": "true",
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                        }
                    }
                    strong { class: "bootcamp-ndiag-card-title", "5-Card Opening Hand" }
                    div { class: "ndiag-seat-checks",
                        span { class: "ndiag-check-pill is-no",
                            IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 15 }
                            "Draw Skipped"
                        }
                        span { class: "ndiag-check-pill is-no",
                            IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 15 }
                            "Battle Skipped"
                        }
                    }
                    div { class: "bootcamp-ndiag-sub-copy",
                        "Goal: Set up monsters, interruptions, and Traps before the opponent plays."
                    }
                }
                // Going 2nd
                div { class: "bootcamp-ndiag-card tone-emerald",
                    div { class: "ndiag-seat-hdr",
                        span { class: "bootcamp-ndiag-pill tone-emerald", "GOING 2ND · TURN 2" }
                        div { class: "ndiag-card-fan", "aria-hidden": "true",
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card" }
                            span { class: "ndiag-mini-card is-sixth" }
                        }
                    }
                    strong { class: "bootcamp-ndiag-card-title", "5 + 1 = 6 Cards on Turn 2" }
                    div { class: "ndiag-seat-checks",
                        span { class: "ndiag-check-pill is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 15 }
                            "Draw ✓ (+1)"
                        }
                        span { class: "ndiag-check-pill is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 15 }
                            "Battle ✓"
                        }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                t("Goal: Disrupt & break boards with "),
                                lesson_link("Hand Traps & Board Breakers (5.4)", BootcampChapterKey::Rulings, "hand-traps-counterplay"),
                                t(" ("),
                                card("Raigeki", 12580477),
                                t(", "),
                                card("Forbidden Droplet", 24299458),
                                t(")."),
                            ] },
                        }
                    }
                }
            }
            div { class: "ndiag-setup-chips",
                div { class: "ndiag-setup-chip", strong { "8,000 LP" } span { "No Mulligans" } }
                div { class: "ndiag-setup-chip", strong { "40–60 Main" } span { "0–15 Extra · 0–15 Side" } }
                div { class: "ndiag-setup-chip",
                    strong { "3 Win Conditions" }
                    span {
                        RichSpansView {
                            spans: const { &[
                                t("0 LP · Deck Out · "),
                                card("Exodia the Forbidden One", 33396948),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 3.2 [Direct-Manipulation Toggle] — Geometrically Anchored 6-Phase Track
#[component]
pub fn TurnPhasesDiagram() -> Element {
    let mut turn_one = use_signal(|| true);
    let is_t1 = turn_one();

    const PHASES: [(&str, &str, bool); 6] = [
        ("DP", "Draw", false),
        ("SP", "Standby", false),
        ("MP1", "Main 1", false),
        ("BP", "Battle", true),
        ("MP2", "Main 2", true),
        ("EP", "End", false),
    ];

    let banner_tone = if is_t1 {
        DiagTone::Amber
    } else {
        DiagTone::Emerald
    };
    let banner_badge: &'static str = if is_t1 { "TURN 1 RULE" } else { "TURN 2+ RULE" };
    let banner_body: &'static [RichSpan] = if is_t1 {
        const {
            &[
                t("Going 1st skips the Turn 1 normal draw (Draw Phase still occurs), Battle Phase, and Main Phase 2—jumping straight from "),
                strong("Main Phase 1 to End Phase"),
                t(" (where End Phase effects like "),
                card("Albion the Branded Dragon", 87746184),
                t(" still resolve)."),
            ]
        }
    } else {
        const {
            &[
                t("From Turn 2 onward, both players draw in the "),
                strong("Draw Phase"),
                t(" and can enter the "),
                strong("Battle Phase"),
                t(" (entering Battle Phase unlocks "),
                strong("Main Phase 2"),
                t(")."),
            ]
        }
    };

    rsx! {
        DiagramShell {
            title: "THE 6-PHASE TURN CLOCK & TURN-1 BYPASS",
            subtitle: "6 OFFICIAL PHASES · GOING 1ST SKIPS DRAW, BATTLE & MAIN PHASE 2",
            aria_label: "Six-phase Yu-Gi-Oh turn track with a Turn 1 versus Turn 2+ switch showing the Turn 1 dashed amber bypass arch from Main Phase 1 directly over skipped Battle and Main Phase 2 into End Phase.",
            div { class: "ndiag-action-bar",
                button {
                    r#type: "button",
                    class: if is_t1 { "ndiag-toggle-btn ndiag-switch-btn is-accent" } else { "ndiag-toggle-btn ndiag-switch-btn is-ok" },
                    "aria-pressed": "{!is_t1}",
                    onclick: move |_| turn_one.set(!is_t1),
                    ToggleSwitchTrack {
                        is_on: !is_t1,
                        tone: if is_t1 { DiagTone::Amber } else { DiagTone::Emerald },
                    }
                    IconSvg {
                        kind: if is_t1 { IconGlyph::Bolt } else { IconGlyph::Check },
                        tone: if is_t1 { DiagTone::Amber } else { DiagTone::Emerald },
                        size: 16,
                    }
                    if is_t1 {
                        "Turn 1 (Going 1st)"
                    } else {
                        "Turn 2+ (Full 6 Phases)"
                    }
                }
            }
            div { class: if is_t1 { "ndiag-phases-stage is-t1" } else { "ndiag-phases-stage is-t2" },
                // Desktop grid-column-anchored bypass arch (col 3 MP1 center -> col 6 EP center)
                if is_t1 {
                    div { class: "ndiag-bypass-arch-desktop", "aria-hidden": "true",
                        div { class: "ndiag-bypass-arch-bridge",
                            span { class: "ndiag-bypass-arch-pill", "TURN 1 SKIPS RIGHT TO END PHASE" }
                        }
                    }
                } else {
                    div { class: "ndiag-t2-banner",
                        IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 15 }
                        "TURN 2+: ALL 6 PHASES OPEN (DRAW 1 · BATTLE · MAIN PHASE 2)"
                    }
                }
                // 6-Phase Grid (horizontal 6 cols on desktop, vertical spine + right bypass rail on mobile)
                div { class: "ndiag-phases-grid",
                    for (idx, (code, name, t1_skip)) in PHASES.iter().enumerate() {
                        div {
                            key: "ph-{code}",
                            class: if is_t1 && *t1_skip {
                                "ndiag-phase-stop is-skipped"
                            } else if is_t1 && (*code == "MP1" || *code == "EP") {
                                "ndiag-phase-stop is-anchor"
                            } else {
                                "ndiag-phase-stop is-active"
                            },
                            style: "--phase-row: {idx + 1};",
                            strong { class: "ndiag-phase-code", "{code}" }
                            span { class: "ndiag-phase-name", "{name}" }
                            if is_t1 && *t1_skip {
                                span { class: "ndiag-phase-skip-tag", "SKIP TURN 1" }
                            } else if is_t1 && *code == "DP" {
                                span { class: "ndiag-phase-note-tag", "NO DRAW" }
                            }
                        }
                    }
                    if is_t1 {
                        div { class: "ndiag-bypass-rail-mobile", "aria-hidden": "true",
                            span { class: "ndiag-bypass-mobile-label", "Main 1 ↷ End" }
                        }
                    }
                }
            }
            RichBanner {
                tone: banner_tone,
                badge: banner_badge,
                body: banner_body,
            }
        }
    }
}

/// Lesson 3.4 [Static Visual] — 4-Step Battle Track + Combat Clash & Damage Step Gate
#[component]
pub fn BattleCombatReplayDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "BATTLE PHASE TRACK, BATTLE DAMAGE & THE DAMAGE STEP",
            subtitle: "4 SUB-STEPS · 5 COMBAT OUTCOMES · WHAT WORKS IN THE DAMAGE STEP",
            aria_label: "Four-step Battle Phase ribbon followed by Battle Damage cards, Damage Step rules, and the Battle Replay rule.",
            // Top 4-stop ribbon
            div { class: "ndiag-battle-ribbon",
                div { class: "ndiag-battle-step", strong { "1. Start" } span { "Enter Battle" } }
                div { class: "ndiag-battle-step is-sky", strong { "2. Battle" } span { "Replay Zone" } }
                div { class: "ndiag-battle-step is-rose", strong { "3. Damage" } span { "Restricted" } }
                div { class: "ndiag-battle-step", strong { "4. End" } span { "Exit Battle" } }
            }
            // Middle 2-col panels
            div { class: "bootcamp-ndiag-tracks cols-2",
                // Left: Battle Damage Cards
                div { class: "bootcamp-ndiag-card tone-sky",
                    span { class: "bootcamp-ndiag-pill tone-sky", "BATTLE DAMAGE" }
                    div { class: "ndiag-clash-list",
                        div { class: "ndiag-clash-item", strong { "ATK > ATK" } span { "Defender destroyed + difference as LP damage" } }
                        div { class: "ndiag-clash-item", strong { "ATK = ATK (1+)" } span { "Both destroyed · 0 battle damage (0 vs. 0: neither)" } }
                        div { class: "ndiag-clash-item", strong { "ATK > DEF" } span { "Defender destroyed · 0 damage" } }
                        div { class: "ndiag-clash-item", strong { "ATK < DEF" } span { "Attacker lives · Attacker takes recoil LP" } }
                        div { class: "ndiag-clash-item is-pierce",
                            strong { "Piercing" }
                            span {
                                RichSpansView {
                                    spans: const { &[
                                        card("Blue-Eyes Chaos MAX Dragon", 55410871),
                                        t(" deals double piercing over DEF!"),
                                    ] },
                                }
                            }
                        }
                    }
                }
                // Right: Damage Step Allowed Effects
                div { class: "bootcamp-ndiag-card tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-rose", "WHAT CAN ACTIVATE IN THE DAMAGE STEP" }
                    div { class: "ndiag-outcome-list",
                        div { class: "ndiag-outcome-row is-ok",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 17 }
                            span {
                                strong { "Legal: " }
                                RichSpansView {
                                    spans: const { &[
                                        t("Counter Traps ("),
                                        card("Solemn Strike", 40605147),
                                        t("), ATK/DEF modifiers ("),
                                        card("Forbidden Droplet", 24299458),
                                        t("), "),
                                        lesson_link(
                                            "Activation Negates (5.6)",
                                            BootcampChapterKey::Rulings,
                                            "activation-vs-effect",
                                        ),
                                        t(" ("),
                                        card("Baronne de Fleur", 84815190),
                                        t(")."),
                                    ] },
                                }
                            }
                        }
                        div { class: "ndiag-outcome-row is-no",
                            IconSvg { kind: IconGlyph::ShieldBlock, tone: DiagTone::Rose, size: 17 }
                            span {
                                strong { "Blocked: " }
                                RichSpansView {
                                    spans: const { &[
                                        card("Ash Blossom & Joyous Spring", 14558127),
                                        t(", "),
                                        card("Effect Veiler", 97268402),
                                        t(", "),
                                        card("Mystical Space Typhoon", 5318639),
                                        t("."),
                                    ] },
                                }
                            }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Amber,
                badge: "BATTLE REPLAY",
                body: const { &[
                    t("If the opponent's available monsters change during the "),
                    strong("Battle Step"),
                    t(", a Battle Replay triggers—re-pick a new attack target or cancel the attack (not a second attack declaration)."),
                ] },
            }
        }
    }
}

/// Lesson 3.5 [Static Visual] — Allowance, Position Silhouettes & Level-Tribute Strip
#[component]
pub fn MainDeckSummoningDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "MAIN DECK SUMMONING RULES & TRIBUTE LEVELS",
            subtitle: "LEGAL POSITIONS · CHAIN CHECK · TRIBUTE LEVELS",
            aria_label: "Compact six-row Main Deck summoning rules chart comparing Normal, Flip, Inherent Special, Card-Effect Special, Monster Tokens, and Ritual Summons with legal card positions and three Tribute level tiers.",
            div { class: "ndiag-summon-table", role: "table", "aria-label": "Main Deck summon rules",
                div { class: "ndiag-summon-hdr", role: "row",
                    div { role: "columnheader", "SUMMON TYPE" }
                    div { role: "columnheader", "LIMIT / TURN" }
                    div { role: "columnheader", "LEGAL POSITION" }
                    div { role: "columnheader", "CHAIN?" }
                }
                // Row 1: Normal / Set
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-amber", role: "rowheader",
                        strong { class: "ndiag-row-title", "Normal / Set" }
                        span { class: "ndiag-row-sub", "Tribute if Lv 5+" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "1 per Turn" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-atk", title: "Face-Up Attack" }
                        span { class: "ndiag-pos-lbl", "ATK" }
                        span { class: "ndiag-card-sil is-fd", title: "Face-Down Defense" }
                        span { class: "ndiag-pos-lbl", "Face-Down DEF" }
                        span { class: "ndiag-pos-no", "✕ Face-Up DEF" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "✕ No Chain" }
                }
                // Row 2: Flip Summon
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-sky", role: "rowheader",
                        strong { class: "ndiag-row-title", "Flip Summon" }
                        span { class: "ndiag-row-sub", "Turn after Set" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Unlimited" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-fd" }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Sky, size: 14 }
                        span { class: "ndiag-card-sil is-atk" }
                        span { class: "ndiag-pos-lbl", "Face-Down → ATK" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "✕ No Chain" }
                }
                // Row 3: Inherent Special
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-emerald", role: "rowheader",
                        strong { class: "ndiag-row-title", "Inherent Special" }
                        span { class: "ndiag-row-sub",
                            RichSpansView { spans: const { &[card("Cyber Dragon", 70095154)] } }
                        }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Unlimited" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-atk" }
                        span { class: "ndiag-pos-lbl", "ATK" }
                        span { class: "ndiag-card-sil is-fudef" }
                        span { class: "ndiag-pos-lbl", "Face-Up DEF" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "✕ No Chain" }
                }
                // Row 4: Card-Effect Special
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-sky", role: "rowheader",
                        strong { class: "ndiag-row-title", "Effect Special" }
                        span { class: "ndiag-row-sub",
                            RichSpansView { spans: const { &[card("Monster Reborn", 83764718)] } }
                        }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Unlimited" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-atk" }
                        span { class: "ndiag-pos-lbl", "ATK" }
                        span { class: "ndiag-card-sil is-fudef" }
                        span { class: "ndiag-pos-lbl", "Face-Up DEF" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "✓ Starts Chain (: / ;)" }
                }
                // Row 5: Tokens
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-indigo", role: "rowheader",
                        strong { class: "ndiag-row-title", "Monster Tokens" }
                        span { class: "ndiag-row-sub",
                            RichSpansView { spans: const { &[card("Nibiru, the Primal Being", 27204311)] } }
                        }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Via Card Effect" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-atk" }
                        span { class: "ndiag-card-sil is-fudef" }
                        span { class: "ndiag-pos-no", "✕ Never Face-Down" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Spawning Effect" }
                }
                // Row 5: Ritual Summon
                div { class: "ndiag-summon-row", role: "row",
                    div { class: "ndiag-row-hdr tone-sky", role: "rowheader",
                        strong { class: "ndiag-row-title", "Ritual Summon" }
                        span { class: "ndiag-row-sub",
                            RichSpansView { spans: const { &[card("Sauravis, the Ancient and Ascended", 4810828)] } }
                        }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "Unlimited" }
                    div { class: "ndiag-summon-cell ndiag-pos-group", role: "cell",
                        span { class: "ndiag-card-sil is-atk" }
                        span { class: "ndiag-pos-lbl", "ATK" }
                        span { class: "ndiag-card-sil is-fudef" }
                        span { class: "ndiag-pos-lbl", "Face-Up DEF" }
                    }
                    div { class: "ndiag-summon-cell", role: "cell", "✓ Ritual Spell" }
                }
            }
            // Level-to-Tribute Star Ruler
            div { class: "ndiag-tribute-ruler",
                div { class: "ndiag-tribute-tier tone-emerald",
                    span { class: "ndiag-star-row",
                        IconSvg { kind: IconGlyph::Star, tone: DiagTone::Amber, size: 15 }
                        strong { "Lv 1–4" }
                    }
                    span { "0 Tributes" }
                }
                div { class: "ndiag-tribute-tier tone-amber",
                    span { class: "ndiag-star-row",
                        IconSvg { kind: IconGlyph::Star, tone: DiagTone::Amber, size: 15 }
                        strong { "Lv 5–6" }
                    }
                    span { "1 Tribute" }
                }
                div { class: "ndiag-tribute-tier tone-rose",
                    span { class: "ndiag-star-row",
                        IconSvg { kind: IconGlyph::Star, tone: DiagTone::Amber, size: 15 }
                        strong { "Lv 7–12" }
                    }
                    span {
                        RichSpansView {
                            spans: const { &[
                                t("2 Tributes ("),
                                card("Blue-Eyes White Dragon", 89631139),
                                t(")"),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// MODULE 04: EXTRA DECK & PENDULUM MASTERY (5 Diagrams: 4.1–4.4, 4.6)
// ============================================================================

/// Lesson 4.1 [Static Visual] — Proper Summon Revival Rule & Extra Deck Zones
#[component]
pub fn ExtraDeckRulesDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "PROPER SUMMON REVIVAL RULE & EXTRA DECK ZONES",
            subtitle: "REVIVABLE vs. LOCKED IN GY · WHERE EACH EXTRA DECK TYPE SUMMONS",
            aria_label: "Two-path Extra Deck Proper Summon guide contrasting revivable proper summons against unrevivable direct sends or negated summons, followed by the two Master Rule 5 zone groups for all five Extra Deck monster types.",
            div { class: "ndiag-dual-lanes",
                // Emerald Proper Summon Path
                div { class: "ndiag-ed-path tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "✓ PROPER SUMMON" }
                    div { class: "ndiag-ed-chain",
                        span { class: "ndiag-zone-pill", "EXTRA DECK" }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Emerald, size: 15 }
                        span { class: "ndiag-zone-pill is-ok", "PROPER SUMMON ✓" }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Emerald, size: 15 }
                        span { class: "ndiag-zone-pill", "FIELD → GY / BANISH" }
                        IconSvg { kind: IconGlyph::Swap, tone: DiagTone::Emerald, size: 15 }
                        span { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: const { &[card("Monster Reborn", 83764718), t(" ✓")] } }
                        }
                    }
                }
                // Rose Direct Send / Negated Path
                div { class: "ndiag-ed-path tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-rose", "✕ CHEATED / NEGATED" }
                    div { class: "ndiag-ed-chain",
                        span { class: "ndiag-zone-pill", "EXTRA DECK" }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Rose, size: 15 }
                        span { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: const { &[
                                    card("Nadir Servant", 1984618),
                                    t(" / "),
                                    card("Solemn Judgment", 41420027),
                                ] },
                            }
                        }
                        IconSvg { kind: IconGlyph::ArrowRight, tone: DiagTone::Rose, size: 15 }
                        span { class: "ndiag-zone-pill is-locked",
                            IconSvg { kind: IconGlyph::Lock, tone: DiagTone::Rose, size: 14 }
                            "GY · UNREVIVABLE"
                        }
                    }
                }
            }
            // All 5 Extra Deck mechanics in 2 MR5 Zone Buckets
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "bootcamp-ndiag-card tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "ANY OPEN MONSTER ZONE OR EXTRA ZONE" }
                    div { class: "ndiag-bucket-links",
                        RichSpansView {
                            spans: const { &[
                                lesson_link("Fusion (4.2)", BootcampChapterKey::Summoning, "fusion-summoning"),
                                t(" · "),
                                lesson_link("Synchro (4.3)", BootcampChapterKey::Summoning, "synchro-summoning"),
                                t(" · "),
                                lesson_link("Xyz (4.4)", BootcampChapterKey::Summoning, "xyz-overlay-materials"),
                            ] },
                        }
                    }
                    span { class: "bootcamp-ndiag-sub-copy", "Freely placed into any open Main Monster Zone or an open Extra Monster Zone." }
                }
                div { class: "bootcamp-ndiag-card tone-sky",
                    span { class: "bootcamp-ndiag-pill tone-sky", "EXTRA MONSTER ZONE OR LINKED ZONE ONLY" }
                    div { class: "ndiag-bucket-links",
                        RichSpansView {
                            spans: const { &[
                                lesson_link("Link (4.5)", BootcampChapterKey::Summoning, "link-emz-colinking"),
                                t(" · "),
                                lesson_link("Face-Up Extra Deck Pendulum (4.6)", BootcampChapterKey::Summoning, "pendulum-scales-extra-deck"),
                            ] },
                        }
                    }
                    span { class: "bootcamp-ndiag-sub-copy", "Must arrive in an open Extra Monster Zone or a Main Monster Zone a Link Arrow points to." }
                }
            }
        }
    }
}

/// Lesson 4.2 [Static Visual] — 5 Ways to Summon a Fusion Monster
#[component]
pub fn FusionFlowDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "5 WAYS TO SUMMON A FUSION MONSTER",
            subtitle: "5 MATERIAL SOURCES THAT BUILD A PURPLE-FRAME FUSION MONSTER",
            aria_label: "Five ways to summon a Fusion Monster showing Standard Polymerization, Deck Fusion Branded Fusion, GY-Return Tearlaments Scheiren, Unrespondable Super Polymerization, and Contact Fusion (Special Summon procedure) Chimeratech Megafleet Dragon.",
            div { class: "ndiag-fusion-hub-bar",
                span { class: "bootcamp-ndiag-pill tone-purple", "FUSION MONSTER" }
                span { class: "bootcamp-ndiag-sub-copy", "Purple frame · Every Fusion Summon resolves inside a Chain by card effect—while Contact Fusion is a built-in Special Summon (not a Fusion Summon) with no Spell or Chain." }
            }
            div { class: "ndiag-fusion-spokes",
                div { class: "ndiag-spoke-card tone-purple",
                    span { class: "bootcamp-ndiag-pill tone-purple", "1 · STANDARD" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Polymerization", 24094653)] } }
                    }
                    ZoneMoveBadge { from: "HAND / FIELD (FACE-DOWN OK)", to: "GY (EFFECT)", tone: DiagTone::Purple }
                }
                div { class: "ndiag-spoke-card tone-sky",
                    span { class: "bootcamp-ndiag-pill tone-sky", "2 · DECK FUSION" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Branded Fusion", 44362883)] } }
                    }
                    ZoneMoveBadge { from: "MAIN DECK", to: "GY", tone: DiagTone::Sky }
                }
                div { class: "ndiag-spoke-card tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "3 · GY-RETURN" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Tearlaments Scheiren", 572850)] } }
                    }
                    ZoneMoveBadge { from: "GRAVEYARD", to: "BOTTOM OF DECK", tone: DiagTone::Emerald }
                }
                div { class: "ndiag-spoke-card tone-amber",
                    span { class: "bootcamp-ndiag-pill tone-amber", "4 · UNRESPONDABLE" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Super Polymerization", 48130397)] } }
                    }
                    ZoneMoveBadge { from: "EITHER FIELD", to: "GY (NO RESPONSE)", tone: DiagTone::Amber }
                }
                div { class: "ndiag-spoke-card tone-indigo",
                    span { class: "bootcamp-ndiag-pill tone-indigo", "5 · CONTACT FUSION" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView { spans: const { &[card("Chimeratech Megafleet Dragon", 87116928)] } }
                    }
                    ZoneMoveBadge { from: "FIELD DIRECT", to: "NO SPELL / NO CHAIN", tone: DiagTone::Indigo }
                }
            }
        }
    }
}

/// Lesson 4.3 [Direct-Manipulation Control] — Live Level-Star Equation + 2 Illegal Pitfall Chips
#[component]
pub fn SynchroMathDiagram() -> Element {
    let mut levels = use_signal(|| (2u8, 8u8));
    let (tuner_lv, non_tuner_lv) = levels();
    let total = tuner_lv + non_tuner_lv;

    let synchro_match: Option<(&'static str, u32)> = match total {
        2 => Some(("Formula Synchron", 50091196)),
        3 => Some(("Tatsunoko", 55863245)),
        4 => Some(("Herald of the Arc Light", 79606837)),
        5 => Some(("Accel Synchron", 37675907)),
        6 => Some(("Coral Dragon", 42566602)),
        7 => Some(("Black Rose Dragon", 73580471)),
        8 => Some(("Swordsoul Grandmaster - Chixiao", 69248256)),
        9 => Some(("Virtual World Kyubi - Shenshen", 92519087)),
        10 => Some(("Baronne de Fleur", 84815190)),
        11 => Some(("Psychic End Punisher", 60465049)),
        12 => Some(("Crimson Dragon", 63436931)),
        _ => None,
    };

    rsx! {
        DiagramShell {
            title: "SYNCHRO LEVEL CALCULATOR",
            subtitle: "1 TUNER + 1+ NON-TUNERS = EXACT SYNCHRO LEVEL (LV 2–12)",
            aria_label: "Interactive Synchro Level calculator with steppers for Tuner Level 1 to 6 and Non-Tuner Level 1 to 8 displaying gold level stars and a matching real Synchro Monster card, plus two illegal material pitfall chips.",
            div { class: "ndiag-synchro-eq",
                // Tuner Stepper Card
                div { class: "ndiag-synchro-card tone-sky",
                    span { class: "bootcamp-ndiag-pill tone-sky", "TUNER" }
                    div { class: "ndiag-stepper-row",
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Decrease Tuner Level",
                            disabled: tuner_lv <= 1,
                            onclick: move |_| {
                                let (t_lv, nt_lv) = levels();
                                levels.set((t_lv.saturating_sub(1).max(1), nt_lv));
                            },
                            "−"
                        }
                        strong { class: "ndiag-lv-num", "LV {tuner_lv}" }
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Increase Tuner Level",
                            disabled: tuner_lv >= 6,
                            onclick: move |_| {
                                let (t_lv, nt_lv) = levels();
                                levels.set(((t_lv + 1).min(6), nt_lv));
                            },
                            "+"
                        }
                    }
                    div { class: "ndiag-star-pips", "aria-hidden": "true",
                        for i in 0..tuner_lv {
                            IconSvg { key: "ts-{i}", kind: IconGlyph::Star, tone: DiagTone::Amber, size: 14 }
                        }
                    }
                }
                div { class: "ndiag-eq-op", "+" }
                // Non-Tuner Stepper Card
                div { class: "ndiag-synchro-card tone-indigo",
                    span { class: "bootcamp-ndiag-pill tone-indigo", "NON-TUNER" }
                    div { class: "ndiag-stepper-row",
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Decrease Non-Tuner Level",
                            disabled: non_tuner_lv <= 1,
                            onclick: move |_| {
                                let (t_lv, nt_lv) = levels();
                                levels.set((t_lv, nt_lv.saturating_sub(1).max(1)));
                            },
                            "−"
                        }
                        strong { class: "ndiag-lv-num", "LV {non_tuner_lv}" }
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Increase Non-Tuner Level",
                            disabled: non_tuner_lv >= 8,
                            onclick: move |_| {
                                let (t_lv, nt_lv) = levels();
                                levels.set((t_lv, (nt_lv + 1).min(8)));
                            },
                            "+"
                        }
                    }
                    div { class: "ndiag-star-pips", "aria-hidden": "true",
                        for i in 0..non_tuner_lv {
                            IconSvg { key: "nts-{i}", kind: IconGlyph::Star, tone: DiagTone::Amber, size: 14 }
                        }
                    }
                }
                div { class: "ndiag-eq-op is-eq", "=" }
                // White Synchro Result Card
                div { class: if synchro_match.is_some() { "ndiag-synchro-result is-valid" } else { "ndiag-synchro-result is-over" },
                    span { class: "ndiag-synchro-frame-tag", "SYNCHRO · LV {total}" }
                    if let Some((_name, cid)) = synchro_match {
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: match cid {
                                    50091196 => const { &[card("Formula Synchron", 50091196)] },
                                    55863245 => const { &[card("Tatsunoko", 55863245)] },
                                    79606837 => const { &[card("Herald of the Arc Light", 79606837)] },
                                    37675907 => const { &[card("Accel Synchron", 37675907)] },
                                    42566602 => const { &[card("Coral Dragon", 42566602)] },
                                    73580471 => const { &[card("Black Rose Dragon", 73580471)] },
                                    69248256 => const { &[card("Swordsoul Grandmaster - Chixiao", 69248256)] },
                                    92519087 => const { &[card("Virtual World Kyubi - Shenshen", 92519087)] },
                                    84815190 => const { &[card("Baronne de Fleur", 84815190)] },
                                    60465049 => const { &[card("Psychic End Punisher", 60465049)] },
                                    _ => const { &[card("Crimson Dragon", 63436931)] },
                                },
                            }
                        }
                        span { class: "ndiag-synchro-sub", "Exact Level {total} match" }
                    } else {
                        strong { class: "ndiag-over-warn", "Exceeds Lv 12 Cap!" }
                        span { class: "ndiag-synchro-sub", "No printed Synchro exceeds Level 12 — lower a material." }
                    }
                }
            }
            // Always-visible 2 Illegal Pitfall Chips
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "ndiag-pitfall-chip",
                    IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 17 }
                    span { strong { "Two Tuners: " } "Standard Synchro requires 1 Tuner + 1+ Non-Tuners." }
                }
                div { class: "ndiag-pitfall-chip",
                    IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 17 }
                    span { strong { "Xyz Rank ★ (Left-Aligned) / Link Rating: " } "Neither has a Level — cannot be Synchro Material!" }
                }
            }
        }
    }
}

/// Lesson 4.4 [Direct-Manipulation Control] — Live CSS 3D-Offset Xyz Stack Animator
#[component]
pub fn XyzOverlayRulesDiagram() -> Element {
    let mut state = use_signal(|| 0usize);
    let cur = state();

    const ACTIONS: [&str; 5] = [
        "1. Stacked",
        "2. Detach Cost (;)",
        "3. Detach Effect",
        "4. Flip Face-Down (Book of Moon)",
        "5. Boss Leaves Field",
    ];

    let stage_cls = match cur {
        1 => "ndiag-xyz-stage state-detach-cost",
        2 => "ndiag-xyz-stage state-detach-eff",
        3 => "ndiag-xyz-stage state-flip-fd",
        4 => "ndiag-xyz-stage state-boss-exit",
        _ => "ndiag-xyz-stage state-stacked",
    };

    let gy_badge: (&str, DiagTone) = match cur {
        1 => ("COST (;) · NO EFFECT TRIGGER", DiagTone::Amber),
        2 => ("EFFECT DETACH · TRIGGERS ✓", DiagTone::Emerald),
        4 => ("SENT BY GAME MECHANIC", DiagTone::Neutral),
        _ => ("GY LANDING SLOT", DiagTone::Neutral),
    };

    let ruling_spans: &'static [RichSpan] = match cur {
        1 => {
            const {
                &[
                    card("Divine Arsenal AA-ZEUS - Sky Thunder", 90448279),
                    t(" detaches 2 materials before "),
                    tag(";"),
                    t(" to pay activation cost. Materials are "),
                    strong("not considered on the field"),
                    t(", so "),
                    quote(const { &[qt_cond("leaves the field")] }),
                    t(" and "),
                    quote(const { &[qt_cond("sent to the GY by card effect")] }),
                    t(" ("),
                    card("Tearlaments Scheiren", 572850),
                    t(") stay silent."),
                ]
            }
        }
        2 => {
            const {
                &[
                    card("Time Thief Redoer", 55285840),
                    t(" detaches "),
                    strong("at resolution"),
                    t(" (no "),
                    tag(";"),
                    t(") by card effect—so "),
                    card("Tearlaments Scheiren", 572850),
                    t(" "),
                    strong("does"),
                    t(" trigger!"),
                ]
            }
        }
        3 => {
            const {
                &[
                t("Flipping the Xyz Boss face-down with "),
                card("Book of Moon", 14087893),
                t(" wipes buffs and negation while keeping all tucked materials attached underneath."),
            ]
            }
        }
        4 => {
            const {
                &[
                t("When the Xyz Boss leaves the field (destroyed, returned to hand/Extra Deck, or banished), all attached materials drop to the GY by "),
                strong("game mechanic"),
                t("—not by card effect."),
            ]
            }
        }
        _ => {
            const {
                &[
                    t("Overlaying stacks materials underneath the Xyz Boss—they are "),
                    strong("not considered on the field"),
                    t(" and do not trigger "),
                    quote(const { &[qt_cond("leaves the field")] }),
                    t(" effects when attached."),
                ]
            }
        }
    };

    rsx! {
        DiagramShell {
            title: "XYZ OVERLAY STACK & MATERIAL RULINGS",
            subtitle: "MATERIALS SIT UNDER THE XYZ MONSTER — NOT ON THE FIELD",
            aria_label: "Interactive Xyz overlay stack showing the Black Xyz Boss card over a dashed Not On The Field boundary above two tucked Level 4 materials and a Graveyard landing slot across five states.",
            div { class: "ndiag-action-bar",
                for (idx, label) in ACTIONS.iter().enumerate() {
                    button {
                        key: "xyz-a-{idx}",
                        r#type: "button",
                        class: if cur == idx { "ndiag-toggle-btn is-accent is-active" } else { "ndiag-toggle-btn" },
                        "aria-pressed": "{cur == idx}",
                        onclick: move |_| state.set(idx),
                        span { class: "ndiag-btn-dot", "aria-hidden": "true" }
                        "{label}"
                    }
                }
            }
            div { class: "bootcamp-ndiag-split-2",
                // Left: Live CSS 3D-Offset Xyz Stack + GY Landing Slot
                div { class: "{stage_cls}",
                    div { class: "ndiag-xyz-stack-zone",
                        span { class: "ndiag-xyz-zone-tag", "ON THE FIELD" }
                        div { class: "ndiag-xyz-boss-card",
                            strong {
                                if cur == 1 {
                                    "RANK 12 XYZ BOSS"
                                } else if cur == 3 {
                                    "FACE-DOWN DEF"
                                } else if cur == 4 {
                                    "EXITED FIELD"
                                } else {
                                    "RANK 4 XYZ BOSS"
                                }
                            }
                            div { class: "bootcamp-ndiag-rich-line",
                                if cur == 1 {
                                    RichSpansView {
                                        spans: const { &[card("Divine Arsenal AA-ZEUS - Sky Thunder", 90448279)] },
                                    }
                                } else if cur == 3 {
                                    RichSpansView {
                                        spans: const { &[t("Flipped by "), card("Book of Moon", 14087893)] },
                                    }
                                } else if cur == 4 {
                                    span { "Leaves Field →" }
                                } else {
                                    RichSpansView {
                                        spans: const { &[card("Time Thief Redoer", 55285840)] },
                                    }
                                }
                            }
                        }
                        div { class: "ndiag-xyz-field-line",
                            span { "NOT ON THE FIELD" }
                        }
                        div { class: "ndiag-xyz-mats-layer",
                            div { class: "ndiag-xyz-mat-card is-m1", "Material #1 · Lv 4" }
                            div { class: "ndiag-xyz-mat-card is-m2", "Material #2 · Lv 4" }
                        }
                    }
                    div { class: "ndiag-xyz-gy-slot",
                        span { class: "bootcamp-ndiag-pill {gy_badge.1.cls()}", "{gy_badge.0}" }
                        div { class: "ndiag-xyz-gy-box",
                            if cur == 2 {
                                div { class: "ndiag-xyz-gy-card", "Material #1 (Lv 4)" }
                            } else if cur == 1 || cur == 4 {
                                div { class: "ndiag-xyz-gy-card", "Material #1 (Lv 4)" }
                                div { class: "ndiag-xyz-gy-card", "Material #2 (Lv 4)" }
                            } else {
                                span { class: "ndiag-xyz-gy-empty", "Both materials tucked under Boss" }
                            }
                        }
                    }
                }
                // Right: Concise Ruling Readout + 1-Material Alternate Overlay Note
                div { class: "bootcamp-ndiag-side-col",
                    div { class: "bootcamp-ndiag-card tone-amber",
                        span { class: "bootcamp-ndiag-pill tone-amber", "HOW THIS WORKS" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView { spans: ruling_spans }
                        }
                    }
                    div { class: "bootcamp-ndiag-card tone-indigo",
                        span { class: "bootcamp-ndiag-pill tone-indigo", "1-MATERIAL ALTERNATE OVERLAY" }
                        div { class: "bootcamp-ndiag-rich-line",
                            RichSpansView {
                                spans: const { &[
                                    card("Dingirsu, the Orcust of the Evening Star", 93854893),
                                    t(" and "),
                                    card("Divine Arsenal AA-ZEUS - Sky Thunder", 90448279),
                                    t(" can stack directly atop 1 qualifying monster via their printed shortcut."),
                                ] },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 4.6 [Direct-Manipulation Top + Static Visual Bottom] — Pendulum Scale Ruler & 3-Branch Fork
#[component]
pub fn PendulumScalesDiagram() -> Element {
    let mut scales = use_signal(|| (1u8, 8u8));
    let (left_s, right_s) = scales();
    let low = left_s.min(right_s);
    let high = left_s.max(right_s);
    let valid_count = high.saturating_sub(low).saturating_sub(1);

    rsx! {
        DiagramShell {
            title: "PENDULUM SCALE CALCULATOR & WHERE PENDULUMS GO",
            subtitle: "SUMMON LEVELS STRICTLY BETWEEN SCALES · FIELD-TO-EXTRA-DECK REDIRECT",
            aria_label: "Interactive Pendulum Scale stepper controlling Blue Left Scale 0 to 12 and Red Right Scale 1 to 13 over a 1 to 12 Level scale, followed by where Pendulums go when leaving the field, hand, Deck, or under Dimension Shifter.",
            div { class: "ndiag-pend-stage",
                div { class: "ndiag-scale-diamond is-blue",
                    span { class: "ndiag-scale-dir", "◀ BLUE SCALE" }
                    div { class: "ndiag-stepper-row",
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Decrease Blue Left Scale",
                            disabled: left_s == 0,
                            onclick: move |_| {
                                let (l, r) = scales();
                                scales.set((l.saturating_sub(1), r));
                            },
                            "−"
                        }
                        strong { class: "ndiag-lv-num", "{left_s}" }
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Increase Blue Left Scale",
                            disabled: left_s >= 12,
                            onclick: move |_| {
                                let (l, r) = scales();
                                scales.set(((l + 1).min(12), r));
                            },
                            "+"
                        }
                    }
                }
                div { class: if valid_count == 0 { "ndiag-pend-status is-zero" } else { "ndiag-pend-status is-ok" },
                    if valid_count == 0 {
                        IconSvg { kind: IconGlyph::Warn, tone: DiagTone::Amber, size: 18 }
                        strong { "0 Valid Levels (Scales too close!)" }
                    } else {
                        IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                        strong { "Summons Lv {low + 1}–{high - 1} ({valid_count} Levels)" }
                    }
                }
                div { class: "ndiag-scale-diamond is-red",
                    span { class: "ndiag-scale-dir", "RED SCALE ▶" }
                    div { class: "ndiag-stepper-row",
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Decrease Red Right Scale",
                            disabled: right_s <= 1,
                            onclick: move |_| {
                                let (l, r) = scales();
                                scales.set((l, r.saturating_sub(1).max(1)));
                            },
                            "−"
                        }
                        strong { class: "ndiag-lv-num", "{right_s}" }
                        button {
                            r#type: "button",
                            class: "ndiag-step-btn",
                            "aria-label": "Increase Red Right Scale",
                            disabled: right_s >= 13,
                            onclick: move |_| {
                                let (l, r) = scales();
                                scales.set((l, (r + 1).min(13)));
                            },
                            "+"
                        }
                    }
                }
            }
            div { class: "bootcamp-ndiag-scale-bar", role: "list", "aria-label": "Monster Levels 1 through 12",
                for lv in 1u8..=12u8 {
                    {
                        let is_scale = lv == low || lv == high;
                        let is_valid = lv > low && lv < high;
                        let cls = if is_scale {
                            "bootcamp-ndiag-scale-num is-scale"
                        } else if is_valid {
                            "bootcamp-ndiag-scale-num is-valid"
                        } else {
                            "bootcamp-ndiag-scale-num is-out"
                        };
                        rsx! {
                            div { key: "plv-{lv}", class: "{cls}", role: "listitem",
                                strong { "{lv}" }
                                span {
                                    if is_scale { "SCALE" } else if is_valid { "✓" } else { "·" }
                                }
                            }
                        }
                    }
                }
            }
            // Bottom: Static 3-Branch Destination Fork (zero second pill bar!)
            div { class: "bootcamp-ndiag-tracks cols-3",
                div { class: "bootcamp-ndiag-card tone-teal",
                    ZoneMoveBadge { from: "FIELD", to: "FACE-UP EXTRA DECK", tone: DiagTone::Teal }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                t("Sent from field to GY → redirects face-up to Extra Deck (fueling "),
                                card("Astrograph Sorcerer", 76794549),
                                t(")."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-amber",
                    ZoneMoveBadge { from: "HAND / DECK / XYZ / NEGATED", to: "GY", tone: DiagTone::Amber }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                t("Hand discards, cards sent/milled from Main Deck ("),
                                card("Foolish Burial", 81439173),
                                t("), detached "),
                                lesson_link("Xyz Materials (4.4)", BootcampChapterKey::Summoning, "xyz-overlay-materials"),
                                t(", and negated summons or Scale activations ("),
                                lesson_link("Activation vs. Effect (5.6)", BootcampChapterKey::Rulings, "activation-vs-effect"),
                                t(") still go to GY."),
                            ] },
                        }
                    }
                }
                div { class: "bootcamp-ndiag-card tone-rose",
                    ZoneMoveBadge { from: "UNDER SHIFTER", to: "BANISHED", tone: DiagTone::Rose }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Dimension Shifter", 91800273),
                                t(" ("),
                                lesson_link("Floodgates (5.3)", BootcampChapterKey::Rulings, "floodgates-disruption"),
                                t(") takes priority over the Extra Deck redirect and banishes it!"),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// MODULE 05: REMOVAL, PROTECTIONS, HAND TRAPS & RULINGS (8 Diagrams: 5.1–5.8)
// ============================================================================

/// Lesson 5.1 [FLAGSHIP — Always-Visible + Optional Spotlight] — 6×5 Removal Penetration Matrix
#[component]
pub fn RemovalHierarchyDiagram() -> Element {
    let spot = use_signal(|| None::<(usize, bool)>);
    let cur = spot().map(|(i, _)| i);

    const DEFENSES: [(&str, &str, &[RichSpan]); 5] = [
        (
            "Normal",
            "Normal",
            const { &[t("Unprotected monster — every removal rung removes it.")] },
        ),
        (
            "Can't Destroy",
            "Can't Destroy",
            const {
                &[t(
                    "Destruction Immunity stops Rung 1 only; Send (No Destroy) and higher beat it.",
                )]
            },
        ),
        (
            "GY Trigger",
            "GY",
            const {
                &[t("GY trigger effects (searchers, GY recovery, disruption, or replacement effects) — Rungs 1–2 and Tribute removal still send to the GY and trigger them; Bounce/Spin or Banish avoid the GY.")]
            },
        ),
        (
            "Extra Deck Trigger",
            "Extra Deck*",
            const {
                &[
                    t("Extra Deck "),
                    quote(const { &[qt_cond("leaves the field")] }),
                    t(" triggers (e.g. "),
                    card("Mirrorjade the Iceblade Dragon", 44146295),
                    t(") — hidden destinations (face-down to Extra Deck or banished face-down) cancel triggers, while GY send and Tribute still trigger them!"),
                ]
            },
        ),
        (
            "Unaffected",
            "Immune",
            const {
                &[
                    t("Unaffected by card effects — only Rung 6 Inherent Tribute ("),
                    card("Gameciel, the Sea Turtle Kaiju", 55063751),
                    t("), battle, or player-forcing cards beat it (note: Tribute still sends to the GY and does not stop GY/leaves-field triggers)."),
                ]
            },
        ),
    ];

    struct RungRow {
        potency: u8,
        name: &'static str,
        from: &'static str,
        to: &'static str,
        tone: DiagTone,
        card_ref: &'static [RichSpan],
        pierces: [bool; 5],
        has_star_col3: bool,
    }

    const RUNGS: [RungRow; 6] = [
        RungRow {
            potency: 1,
            name: "1. Destroy",
            from: "FIELD",
            to: "GY",
            tone: DiagTone::Rose,
            card_ref: const { &[card("Baronne de Fleur", 84815190)] },
            pierces: [true, false, false, false, false],
            has_star_col3: false,
        },
        RungRow {
            potency: 2,
            name: "2. Send (No Destroy)",
            from: "FIELD",
            to: "GY",
            tone: DiagTone::Amber,
            card_ref: const { &[card("Dingirsu, the Orcust of the Evening Star", 93854893)] },
            pierces: [true, true, false, false, false],
            has_star_col3: false,
        },
        RungRow {
            potency: 3,
            name: "3. Bounce / Spin",
            from: "FIELD",
            to: "HAND / EXTRA DECK",
            tone: DiagTone::Sky,
            card_ref: const { &[card("Knightmare Unicorn", 38342335)] },
            pierces: [true, true, true, true, false],
            has_star_col3: true,
        },
        RungRow {
            potency: 4,
            name: "4. Banish Face-Up",
            from: "FIELD",
            to: "BANISH",
            tone: DiagTone::Indigo,
            card_ref: const { &[card("S:P Little Knight", 29301450)] },
            pierces: [true, true, true, false, false],
            has_star_col3: false,
        },
        RungRow {
            potency: 5,
            name: "5. Banish Face-Down",
            from: "FIELD",
            to: "BANISH FACE-DOWN",
            tone: DiagTone::Purple,
            card_ref: const { &[card("Kashtira Fenrir", 32909498)] },
            pierces: [true, true, true, true, false],
            has_star_col3: false,
        },
        RungRow {
            potency: 6,
            name: "6. Inherent Tribute",
            from: "OPPONENT'S MONSTER",
            to: "GY",
            tone: DiagTone::Emerald,
            card_ref: const { &[card("Gameciel, the Sea Turtle Kaiju", 55063751)] },
            pierces: [true, true, false, false, true],
            has_star_col3: false,
        },
    ];

    let col_cls = |idx: usize, base: &str| match cur {
        Some(active) if active == idx => format!("{base} is-col-spot"),
        Some(_) => format!("{base} is-col-dim"),
        None => base.to_string(),
    };

    rsx! {
        DiagramShell {
            title: "WHICH REMOVAL BEATS WHICH DEFENSE? (6-STEP LADDER)",
            subtitle: "6 REMOVAL TYPES (WEAKEST TO STRONGEST) vs. 5 DEFENSES",
            aria_label: "Six by five Removal Ladder chart comparing Destroy, Non-Destruction Send, Bounce or Spin, Banish Face-Up, Banish Face-Down, and Inherent Tribute across Normal, Destruction Immune, GY Trigger, Extra Deck Trigger, and Unaffected bosses, plus the separate Target Immunity rule.",
            div { class: "ndiag-mat6x5", role: "table", "aria-label": "Removal ladder comparison chart",
                div { class: "ndiag-mat6x5-hdr", role: "row",
                    div { class: "ndiag-timing-corner", role: "columnheader", "REMOVAL RUNG" }
                    for (idx, (full, short, _)) in DEFENSES.iter().enumerate() {
                        button {
                            key: "r51-h-{idx}",
                            r#type: "button",
                            role: "columnheader",
                            class: "{col_cls(idx, \"ndiag-spot-colbtn\")}",
                            "aria-pressed": "{cur == Some(idx)}",
                            onmouseenter: move |_| spot_hover_in(spot, idx),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, idx),
                            span { class: "ndiag-lbl-full", "{full}" }
                            span { class: "ndiag-lbl-short", "{short}" }
                        }
                    }
                }
                if let Some(idx) = cur {
                    div { class: "ndiag-spot-caption",
                        strong { "{DEFENSES[idx].0}: " }
                        RichSpansView { spans: DEFENSES[idx].2 }
                    }
                }
                for row in RUNGS.iter() {
                    div { key: "r51-{row.potency}", class: "ndiag-mat6x5-row", role: "row",
                        div { class: "ndiag-row-hdr {row.tone.cls()}", role: "rowheader",
                            div { class: "ndiag-potency-top",
                                strong { class: "ndiag-row-title", "{row.name}" }
                                div { class: "ndiag-potency-bar", "aria-hidden": "true",
                                    for seg in 1u8..=6u8 {
                                        span {
                                            key: "seg-{row.potency}-{seg}",
                                            class: if seg <= row.potency { "ndiag-pseg is-filled {row.tone.cls()}" } else { "ndiag-pseg" },
                                        }
                                    }
                                }
                            }
                            div { class: "ndiag-rung-meta",
                                ZoneMoveBadge { from: row.from, to: row.to, tone: row.tone }
                                span { class: "ndiag-rung-card",
                                    RichSpansView { spans: row.card_ref }
                                }
                            }
                        }
                        for (c_idx, ok) in row.pierces.iter().enumerate() {
                            div {
                                key: "r51-c-{row.potency}-{c_idx}",
                                role: "cell",
                                class: "{spot_bool_cls(cur, c_idx, *ok)}",
                                IconSvg {
                                    kind: if *ok { IconGlyph::Check } else { IconGlyph::ShieldBlock },
                                    tone: if *ok { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 18,
                                }
                                if row.has_star_col3 && c_idx == 3 {
                                    span { class: "ndiag-footnote-star", "*" }
                                }
                            }
                        }
                    }
                }
            }
            // Dedicated Separate Rule Footer Strip — Target Immunity
            div { class: "ndiag-ortho-footer",
                div { class: "ndiag-ortho-head",
                    IconSvg { kind: IconGlyph::Reticle, tone: DiagTone::Indigo, size: 17 }
                    strong { "SEPARATE RULE — TARGET IMMUNITY" }
                }
                div { class: "bootcamp-ndiag-rich-line",
                    RichSpansView {
                        spans: const { &[
                            lesson_link("Non-Targeting (1.6)", BootcampChapterKey::Anatomy, "targeting-vs-nontargeting"),
                            t(" pierces Target Immunity at "),
                            strong("any rung"),
                            t(": "),
                            card("Black Rose Dragon", 73580471),
                            t(" (Rung 1), "),
                            card("Dingirsu, the Orcust of the Evening Star", 93854893),
                            t(" (Rung 2), "),
                            card("Evenly Matched", 15693423),
                            t(" (Rung 5). "),
                            strong("*"),
                            t(" Rung 3 returns Extra Deck bosses face-down to the Extra Deck, canceling triggers ("),
                            lesson_link("Zone & Flip Rules (5.8)", BootcampChapterKey::Rulings, "leaves-field-trigger-location"),
                            t(")."),
                        ] },
                    }
                }
            }
        }
    }
}

/// Lesson 5.2 [Static Visual] — 4-Layer Shield-Stack Penetration Chart
#[component]
pub fn BossProtectionsDiagram() -> Element {
    struct ShieldTier {
        badge: &'static str,
        tone: DiagTone,
        boss: &'static [RichSpan],
        bounces: &'static [RichSpan],
        pierces: &'static [RichSpan],
    }

    const TIERS: [ShieldTier; 4] = [
        ShieldTier {
            badge: "1 · TARGET IMMUNITY",
            tone: DiagTone::Sky,
            boss: const { &[card("Blue-Eyes Chaos MAX Dragon", 55410871)] },
            bounces: const {
                &[
                    card("Infinite Impermanence", 10045474),
                    t(", "),
                    card("Effect Veiler", 97268402),
                    t(", "),
                    card("Compulsory Evacuation Device", 94192409),
                    t("."),
                ]
            },
            pierces: const {
                &[
                    lesson_link(
                        "Non-Targeting (1.6)",
                        BootcampChapterKey::Anatomy,
                        "targeting-vs-nontargeting",
                    ),
                    t(": "),
                    card("Forbidden Droplet", 24299458),
                    t(", "),
                    card("Dingirsu, the Orcust of the Evening Star", 93854893),
                    t(", "),
                    card("Dark Ruler No More", 54693926),
                    t("."),
                ]
            },
        },
        ShieldTier {
            badge: "2 · DESTRUCTION IMMUNITY",
            tone: DiagTone::Amber,
            boss: const { &[card("Blue-Eyes Chaos MAX Dragon", 55410871)] },
            bounces: const {
                &[
                    card("Raigeki", 12580477),
                    t(", "),
                    card("Black Rose Dragon", 73580471),
                    t(" (non-targeting destruction wipes)."),
                ]
            },
            pierces: const {
                &[
                    lesson_link(
                        "Rung 2+ Removal (5.1)",
                        BootcampChapterKey::Rulings,
                        "removal-hierarchy",
                    ),
                    t(": Non-targeting Send or Banish ("),
                    card("Dingirsu, the Orcust of the Evening Star", 93854893),
                    t(", "),
                    card("Mirrorjade the Iceblade Dragon", 44146295),
                    t(", "),
                    card("Evenly Matched", 15693423),
                    t(")."),
                ]
            },
        },
        ShieldTier {
            badge: "3 · DESTRUCTION REPLACEMENT",
            tone: DiagTone::Indigo,
            boss: const { &[card("Dingirsu, the Orcust of the Evening Star", 93854893)] },
            bounces: const {
                &[t(
                    "Single destruction absorbed mid-resolution with no Chain.",
                )]
            },
            pierces: const {
                &[
                    t("Non-destruction removal, or negate first with "),
                    card("Infinite Impermanence", 10045474),
                    t("."),
                ]
            },
        },
        ShieldTier {
            badge: "4 · UNAFFECTED (\"TOWERS\")",
            tone: DiagTone::Purple,
            boss: const { &[card("Expurrely Noir", 83827392), t(" (5+ Materials)")] },
            bounces: const {
                &[
                    strong("Opponent's Activated Effects: "),
                    t("Even non-targeting wipes and negates are blocked (continuous or already-active effects can still affect it)."),
                ]
            },
            pierces: const {
                &[
                    card("Gameciel, the Sea Turtle Kaiju", 55063751),
                    t(", battle, or player-forcing "),
                    card("Evenly Matched", 15693423),
                    t(" / "),
                    card("Herald of the Abyss", 94016752),
                    t("!"),
                ]
            },
        },
    ];

    rsx! {
        DiagramShell {
            title: "4 BOSS PROTECTIONS & HOW TO BEAT THEM",
            subtitle: "4 PROTECTION TYPES · WHAT'S BLOCKED vs. WHAT WORKS",
            aria_label: "Four boss protections comparing Target Immunity, Destruction Immunity, Destruction Replacement, and Unaffected Towers with what is blocked versus what works.",
            div { class: "ndiag-shield-stack",
                for tier in TIERS.iter() {
                    div { key: "sh-{tier.badge}", class: "ndiag-shield-row {tier.tone.cls()}",
                        div { class: "ndiag-row-hdr {tier.tone.cls()}",
                            span { class: "bootcamp-ndiag-pill {tier.tone.cls()}", "{tier.badge}" }
                            div { class: "bootcamp-ndiag-rich-line",
                                RichSpansView { spans: tier.boss }
                            }
                        }
                        div { class: "ndiag-shield-cell is-bounce",
                            IconSvg { kind: IconGlyph::ShieldBlock, tone: DiagTone::Rose, size: 17 }
                            div { class: "bootcamp-ndiag-sub-copy",
                                strong { "Blocked: " }
                                RichSpansView { spans: tier.bounces }
                            }
                        }
                        div { class: "ndiag-shield-cell is-pierce",
                            IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 17 }
                            div { class: "bootcamp-ndiag-sub-copy",
                                strong { "What Works: " }
                                RichSpansView { spans: tier.pierces }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 5.3 [Direct-Manipulation Toggle] — 3 Lock Types Persistence Tester
#[component]
pub fn FloodgatesConditionsDiagram() -> Element {
    let mut removed = use_signal(|| false);
    let is_removed = removed();

    rsx! {
        DiagramShell {
            title: "HOW LONG EACH LOCK LASTS (3 LOCK TYPES)",
            subtitle: "CONTINUOUS FLOODGATE · LINGERING TURN LOCK · BUILT-IN CONDITION",
            aria_label: "Three-row comparison with a Remove or Negate Source Card switch showing a Continuous Floodgate turning off, a Lingering Turn Lock staying active, and a Built-In Condition always binding.",
            div { class: "ndiag-action-bar",
                button {
                    r#type: "button",
                    class: if is_removed { "ndiag-toggle-btn ndiag-switch-btn is-ok" } else { "ndiag-toggle-btn ndiag-switch-btn is-danger" },
                    "aria-pressed": "{is_removed}",
                    onclick: move |_| removed.set(!is_removed),
                    ToggleSwitchTrack {
                        is_on: is_removed,
                        tone: if is_removed { DiagTone::Emerald } else { DiagTone::Rose },
                    }
                    IconSvg {
                        kind: if is_removed { IconGlyph::Check } else { IconGlyph::Bolt },
                        tone: if is_removed { DiagTone::Emerald } else { DiagTone::Rose },
                        size: 16,
                    }
                    if is_removed {
                        "Source Card: Removed / Negated"
                    } else {
                        "Remove / Negate Source Card"
                    }
                }
            }
            div { class: "ndiag-power-lanes",
                // Lane 1: Continuous Floodgate
                div { class: if is_removed { "ndiag-power-lane is-off" } else { "ndiag-power-lane is-on tone-amber" },
                    div { class: "ndiag-row-hdr tone-amber",
                        strong { class: "ndiag-row-title", "1. Continuous Floodgate" }
                        span { class: "ndiag-row-sub",
                            RichSpansView { spans: const { &[card("Skill Drain", 82732705)] } }
                        }
                    }
                    div { class: "ndiag-power-line-wrap",
                        span { class: if is_removed { "ndiag-power-bar is-snapped" } else { "ndiag-power-bar tone-amber" } }
                        span { class: if is_removed { "ndiag-power-badge is-safe" } else { "ndiag-power-badge is-live" },
                            if is_removed { "OFF ✓ · LIFTED" } else { "ON · NEEDS FIELD" }
                        }
                    }
                }
                // Lane 2: Lingering Turn Lock
                div { class: "ndiag-power-lane is-on tone-sky",
                    div { class: "ndiag-row-hdr tone-sky",
                        strong { class: "ndiag-row-title", "2. Lingering Turn Lock" }
                        span { class: "ndiag-row-sub",
                            RichSpansView {
                                spans: const { &[
                                    card("Dimension Shifter", 91800273),
                                    t(" · "),
                                    card("Droll & Lock Bird", 94145021),
                                    t(" · "),
                                    card("Nadir Servant", 1984618),
                                ] },
                            }
                        }
                    }
                    div { class: "ndiag-power-line-wrap",
                        span { class: "ndiag-power-bar tone-sky is-detached" }
                        span { class: "ndiag-power-badge is-warn",
                            if is_removed { "STILL ACTIVE · REST OF TURN" } else { "ON · REST OF TURN" }
                        }
                    }
                }
                // Lane 3: Built-In Condition
                div { class: "ndiag-power-lane is-on tone-purple",
                    div { class: "ndiag-row-hdr tone-purple",
                        strong { class: "ndiag-row-title", "3. Built-In Condition" }
                        span { class: "ndiag-row-sub",
                            RichSpansView {
                                spans: const { &[
                                    card("Branded Fusion", 44362883),
                                    t(" · "),
                                    card("Pot of Duality", 98645731),
                                ] },
                            }
                        }
                    }
                    div { class: "ndiag-power-line-wrap",
                        span { class: "ndiag-power-bar tone-purple" }
                        span { class: "ndiag-power-badge is-locked",
                            IconSvg { kind: IconGlyph::Lock, tone: DiagTone::Purple, size: 14 }
                            if is_removed { "STILL APPLIES" } else { "CANNOT EFFECT-NEGATE" }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Purple,
                badge: "CONDITION vs. LINGERING",
                body: const { &[
                    t("Effect negation cannot lift a Built-In Condition ("),
                    card("Branded Fusion", 44362883),
                    t(" / "),
                    card("Pot of Duality", 98645731),
                    t("), whereas "),
                    lesson_link(
                        "activation negation (5.6)",
                        BootcampChapterKey::Rulings,
                        "activation-vs-effect",
                    ),
                    t(" lifts "),
                    quote(const { &[qt_plain("the turn you activate")] }),
                    t(" locks. Negating "),
                    card("Nadir Servant", 1984618),
                    t(" prevents its rest-of-turn lock."),
                ] },
            }
        }
    }
}

/// Lesson 5.4 [Always-Visible + Optional Spotlight] — Annotated Turn-1 Combo Interception Map
#[component]
pub fn HandTrapChokepointsDiagram() -> Element {
    let spot = use_signal(|| None::<(usize, bool)>);
    let cur = spot().map(|(i, _)| i);

    // stage_idx: 0 = Opener Search, 1 = Field Starter Engine, 2 = GY Loop / 5th Summon Boss
    // counter_idx: 0 = Called by / Crossout, 1 = Chain Blocking (2.4), 2 = Baronne by Summon #5
    struct HtSpec {
        stage: usize,
        counter: usize,
        tip: &'static [RichSpan],
    }

    const HTS: [HtSpec; 5] = [
        HtSpec {
            stage: 0,
            counter: 1,
            tip: const {
                &[
                    card("Ash Blossom & Joyous Spring", 14558127),
                    t(" stops Deck search, Deck Summon, or Deck-to-GY send; beaten by "),
                    lesson_link(
                        "Chain Blocking (2.4)",
                        BootcampChapterKey::Chains,
                        "chain-blocking-segoc",
                    ),
                    t(" or "),
                    card("Called by the Grave", 24224830),
                    t("."),
                ]
            },
        },
        HtSpec {
            stage: 0,
            counter: 0,
            tip: const {
                &[
                    card("Droll & Lock Bird", 94145021),
                    t(" drops after the opponent's 1st non-Draw-Phase add to lock all remaining Deck searches for the turn."),
                ]
            },
        },
        HtSpec {
            stage: 1,
            counter: 0,
            tip: const {
                &[
                    card("Infinite Impermanence", 10045474),
                    t(" negates the key field engine monster—"),
                    card("Crossout Designator", 65681983),
                    t(" can negate it, whereas "),
                    card("Called by the Grave", 24224830),
                    t(" cannot because it is a Trap!"),
                ]
            },
        },
        HtSpec {
            stage: 2,
            counter: 2,
            tip: const {
                &[
                    card("Nibiru, the Primal Being", 27204311),
                    t(" tributes all face-up monsters on Summon #5+ unless the combo lands an omni-negate (negates any Monster, Spell, or Trap) like "),
                    card("Baronne de Fleur", 84815190),
                    t(" by Summon #5."),
                ]
            },
        },
        HtSpec {
            stage: 2,
            counter: 0,
            tip: const {
                &[
                    card("Bystial Magnamhut", 33854624),
                    t(" quick-banishes a LIGHT/DARK target straight out of the GY mid-Chain to break GY loops."),
                ]
            },
        },
    ];

    let ht_cls = |idx: usize| match cur {
        Some(active) if active == idx => "ndiag-ht-chip is-spotlight",
        Some(_) => "ndiag-ht-chip is-soft-dim",
        None => "ndiag-ht-chip",
    };

    let stage_cls = |s_idx: usize| match cur {
        Some(active) if HTS[active].stage == s_idx => "ndiag-combo-stage is-spotlight",
        Some(_) => "ndiag-combo-stage is-soft-dim",
        None => "ndiag-combo-stage",
    };

    let ctr_cls = |c_idx: usize| match cur {
        Some(active) if HTS[active].counter == c_idx => "ndiag-ctr-chip is-spotlight",
        Some(_) => "ndiag-ctr-chip is-soft-dim",
        None => "ndiag-ctr-chip",
    };

    rsx! {
        DiagramShell {
            title: "WHEN TO USE HAND TRAPS ON A TURN-1 COMBO",
            subtitle: "5 HAND TRAPS PINNED TO TURN-1 COMBO CHOKEPOINTS & COUNTERPLAY",
            aria_label: "Guide showing when to use five Hand Traps across three Turn-1 combo stages and universal counterplay answers below.",
            // Top Row: 3 Stage Columns with Hand Traps pinned directly above their stage
            div { class: "ndiag-ht-map",
                // Stage 1 Column
                div { class: "ndiag-ht-col",
                    div { class: "ndiag-ht-pins",
                        button {
                            r#type: "button",
                            class: "{ht_cls(0)}",
                            "aria-pressed": "{cur == Some(0)}",
                            onmouseenter: move |_| spot_hover_in(spot, 0),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, 0),
                            "Ash Blossom"
                        }
                        button {
                            r#type: "button",
                            class: "{ht_cls(1)}",
                            "aria-pressed": "{cur == Some(1)}",
                            onmouseenter: move |_| spot_hover_in(spot, 1),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, 1),
                            "Droll & Lock"
                        }
                    }
                    div { class: "ndiag-drop-stem",
                        IconSvg { kind: IconGlyph::ArrowDown, tone: DiagTone::Rose, size: 15 }
                    }
                    div { class: "{stage_cls(0)}",
                        span { class: "bootcamp-ndiag-pill tone-sky", "STAGE 1" }
                        strong { "Opener Search" }
                        span { class: "bootcamp-ndiag-sub-copy", "Deck searches & starter Spells" }
                    }
                }
                // Stage 2 Column
                div { class: "ndiag-ht-col",
                    div { class: "ndiag-ht-pins",
                        button {
                            r#type: "button",
                            class: "{ht_cls(2)}",
                            "aria-pressed": "{cur == Some(2)}",
                            onmouseenter: move |_| spot_hover_in(spot, 2),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, 2),
                            "Infinite Impermanence"
                        }
                    }
                    div { class: "ndiag-drop-stem",
                        IconSvg { kind: IconGlyph::ArrowDown, tone: DiagTone::Amber, size: 15 }
                    }
                    div { class: "{stage_cls(1)}",
                        span { class: "bootcamp-ndiag-pill tone-amber", "STAGE 2" }
                        strong { "Field Starter Engine" }
                        span { class: "bootcamp-ndiag-sub-copy", "Key monster ignition / trigger" }
                    }
                }
                // Stage 3 Column
                div { class: "ndiag-ht-col",
                    div { class: "ndiag-ht-pins",
                        button {
                            r#type: "button",
                            class: "{ht_cls(3)}",
                            "aria-pressed": "{cur == Some(3)}",
                            onmouseenter: move |_| spot_hover_in(spot, 3),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, 3),
                            "Nibiru (#5+)"
                        }
                        button {
                            r#type: "button",
                            class: "{ht_cls(4)}",
                            "aria-pressed": "{cur == Some(4)}",
                            onmouseenter: move |_| spot_hover_in(spot, 4),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, 4),
                            "Bystial Magnamhut"
                        }
                    }
                    div { class: "ndiag-drop-stem",
                        IconSvg { kind: IconGlyph::ArrowDown, tone: DiagTone::Purple, size: 15 }
                    }
                    div { class: "{stage_cls(2)}",
                        span { class: "bootcamp-ndiag-pill tone-purple", "STAGE 3" }
                        strong { "GY Loop / 5th Summon Boss" }
                        span { class: "bootcamp-ndiag-sub-copy", "GY targets & end-board climb" }
                    }
                }
            }
            if let Some(idx) = cur {
                div { class: "ndiag-spot-caption",
                    RichSpansView { spans: HTS[idx].tip }
                }
            }
            // Bottom: Universal Counterplay Shields
            div { class: "ndiag-ctr-strip",
                div { class: "{ctr_cls(0)}",
                    IconSvg { kind: IconGlyph::Shield, tone: DiagTone::Emerald, size: 16 }
                    span {
                        RichSpansView {
                            spans: const { &[
                                card("Called by the Grave", 24224830),
                                t(" · "),
                                card("Crossout Designator", 65681983),
                            ] },
                        }
                    }
                }
                div { class: "{ctr_cls(1)}",
                    IconSvg { kind: IconGlyph::Shield, tone: DiagTone::Indigo, size: 16 }
                    span {
                        RichSpansView {
                            spans: const { &[
                                lesson_link("Chain Blocking (2.4)", BootcampChapterKey::Chains, "chain-blocking-segoc"),
                                t(" shields "),
                                card("Ash Blossom & Joyous Spring", 14558127),
                            ] },
                        }
                    }
                }
                div { class: "{ctr_cls(2)}",
                    IconSvg { kind: IconGlyph::Shield, tone: DiagTone::Sky, size: 16 }
                    span {
                        RichSpansView {
                            spans: const { &[
                                card("Baronne de Fleur", 84815190),
                                t(" before Summon #5 stops "),
                                card("Nibiru, the Primal Being", 27204311),
                            ] },
                        }
                    }
                }
            }
            div { class: "bootcamp-ndiag-sub-copy",
                RichSpansView {
                    spans: const { &[
                        t("Featured Hand Traps: "),
                        card("Ash Blossom & Joyous Spring", 14558127),
                        t(" · "),
                        card("Droll & Lock Bird", 94145021),
                        t(" · "),
                        card("Infinite Impermanence", 10045474),
                        t(" · "),
                        card("Nibiru, the Primal Being", 27204311),
                        t(" · "),
                        card("Bystial Magnamhut", 33854624),
                        t("."),
                    ] },
                }
            }
        }
    }
}

/// Lesson 5.5 [Always-Visible + Optional Spotlight] — Complete 6×5 OPT Reset Truth Matrix
#[component]
pub fn OptTaxonomyDiagram() -> Element {
    let spot = use_signal(|| None::<(usize, bool)>);
    let cur = spot().map(|(i, _)| i);

    const EVENTS: [(&str, &str, &[RichSpan]); 5] = [
        (
            "2nd Copy",
            "2nd",
            const {
                &[t("Playing a second copy resets copy-specific limits only—never Hard once-per-turn or Once per Duel.")]
            },
        ),
        (
            "Flip Face-Down",
            "Flip",
            const {
                &[
                    card("Book of Moon", 14087893),
                    t(" resets Soft once-per-turn & Once While Face-Up, never Hard once-per-turn or Once per Duel. Cannot reset Once per Chain mid-Chain because flipping face-down resolves during Chain resolution (every new Chain resets Once per Chain automatically)."),
                ]
            },
        ),
        (
            "Leave & Return",
            "Zone",
            const {
                &[t("Leaving the field and returning creates a new copy—resets Soft once-per-turn & Once While Face-Up. Cannot reset Once per Chain mid-Chain because it resolves during Chain resolution (every new Chain resets Once per Chain automatically).")]
            },
        ),
        (
            "Activation Negated",
            "Negated",
            const {
                &[
                    t("Negating the activation (see "),
                    lesson_link("Activation vs. Effect (5.6)", BootcampChapterKey::Rulings, "activation-vs-effect"),
                    t(") lets only Hard once-per-turn "),
                    quote(const { &[qt_cond("activate")] }),
                    t(" retry this turn. Soft once-per-turn, Once While Face-Up, and Hard once-per-turn "),
                    quote(const { &[qt_cond("use")] }),
                    t(" still count as spent, while Once per Chain stays locked only for that Chain (it resets on any new Chain)."),
                ]
            },
        ),
        (
            "Next Turn",
            "Turn",
            const {
                &[t("Passing to the next turn resets every once-per-turn cap—only Once While Face-Up & Once per Duel hold.")]
            },
        ),
    ];

    struct OptRow {
        name: &'static str,
        syntax: &'static [RichSpan],
        tone: DiagTone,
        card_ref: &'static [RichSpan],
        resets: [bool; 5],
    }

    const ROWS: [OptRow; 6] = [
        OptRow {
            name: "1. Soft (Per Copy)",
            syntax: const { &[quote(const { &[qt_cond("Once per turn"), qt_punct(":")] })] },
            tone: DiagTone::Emerald,
            card_ref: const { &[card("Lonefire Blossom", 48686504)] },
            resets: [true, true, true, false, true],
        },
        OptRow {
            name: "2. Once While Face-Up",
            syntax: const {
                &[quote(
                    const { &[qt_cond("Once while face-up"), qt_punct(":")] },
                )]
            },
            tone: DiagTone::Sky,
            card_ref: const { &[card("Wind-Up Kitten", 25716180)] },
            resets: [true, true, true, false, false],
        },
        OptRow {
            name: "3. Hard ('Only Use')",
            syntax: const { &[quote(const { &[qt_cond("only use ... once per turn")] })] },
            tone: DiagTone::Rose,
            card_ref: const { &[card("Ash Blossom & Joyous Spring", 14558127)] },
            resets: [false, false, false, false, true],
        },
        OptRow {
            name: "4. Hard ('Only Activate')",
            syntax: const { &[quote(const { &[qt_cond("only activate 1 ... per turn")] })] },
            tone: DiagTone::Amber,
            card_ref: const { &[card("Triple Tactics Talent", 25311006)] },
            resets: [false, false, false, true, true],
        },
        OptRow {
            name: "5. Once per Chain",
            syntax: const { &[quote(const { &[qt_cond("Once per Chain"), qt_punct(":")] })] },
            tone: DiagTone::Indigo,
            card_ref: const { &[card("Formula Synchron", 50091196)] },
            resets: [true, false, false, false, true],
        },
        OptRow {
            name: "6. Once per Duel",
            syntax: const { &[quote(const { &[qt_cond("Once per Duel")] })] },
            tone: DiagTone::Purple,
            card_ref: const { &[card("Glow-Up Bulb", 67441435)] },
            resets: [false, false, false, false, false],
        },
    ];

    let col_cls = |idx: usize, base: &str| match cur {
        Some(active) if active == idx => format!("{base} is-col-spot"),
        Some(_) => format!("{base} is-col-dim"),
        None => base.to_string(),
    };

    rsx! {
        DiagramShell {
            title: "ONCE-PER-TURN RESET CHART",
            subtitle: "6 LIMIT TYPES vs. 5 WAYS TO RESET THEM",
            aria_label: "Six by five Once-Per-Turn reset chart comparing Soft Per Copy, Once While Face-Up, Hard Only Use, Hard Only Activate, Once per Chain, and Once per Duel across 2nd Copy, Flip Face-Down, Leave and Return, Activation Negated, and Next Turn.",
            div { class: "ndiag-mat6x5", role: "table", "aria-label": "Once per turn reset chart",
                div { class: "ndiag-mat6x5-hdr", role: "row",
                    div { class: "ndiag-timing-corner", role: "columnheader", "LIMIT TYPE" }
                    for (idx, (full, short, _)) in EVENTS.iter().enumerate() {
                        button {
                            key: "opt-h-{idx}",
                            r#type: "button",
                            role: "columnheader",
                            class: "{col_cls(idx, \"ndiag-spot-colbtn\")}",
                            "aria-pressed": "{cur == Some(idx)}",
                            onmouseenter: move |_| spot_hover_in(spot, idx),
                            onmouseleave: move |_| spot_hover_out(spot),
                            onclick: move |_| spot_click(spot, idx),
                            span { class: "ndiag-lbl-full", "{full}" }
                            span { class: "ndiag-lbl-short", "{short}" }
                        }
                    }
                }
                if let Some(idx) = cur {
                    div { class: "ndiag-spot-caption",
                        strong { "{EVENTS[idx].0}: " }
                        RichSpansView { spans: EVENTS[idx].2 }
                    }
                }
                for row in ROWS.iter() {
                    div { key: "opt-{row.name}", class: "ndiag-mat6x5-row", role: "row",
                        div { class: "ndiag-row-hdr {row.tone.cls()}", role: "rowheader",
                            strong { class: "ndiag-row-title", "{row.name}" }
                            span { class: "ndiag-row-sub",
                                RichSpansView { spans: row.syntax }
                            }
                            span { class: "ndiag-rung-card",
                                RichSpansView { spans: row.card_ref }
                            }
                        }
                        for (c_idx, ok) in row.resets.iter().enumerate() {
                            div {
                                key: "opt-c-{row.name}-{c_idx}",
                                role: "cell",
                                class: "{spot_bool_cls(cur, c_idx, *ok)}",
                                IconSvg {
                                    kind: if *ok { IconGlyph::Check } else { IconGlyph::Cross },
                                    tone: if *ok { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 18,
                                }
                            }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Amber,
                badge: "FLIP RESET",
                body: const { &[
                    t("Flipping a monster face-down with "),
                    card("Book of Moon", 14087893),
                    t(" resets Soft once-per-turn & Once While Face-Up, never Hard once-per-turn (see "),
                    lesson_link("Zone & Flip Rules (5.8)", BootcampChapterKey::Rulings, "leaves-field-trigger-location"),
                    t(")."),
                ] },
            }
        }
    }
}

/// Lesson 5.6 [Static Visual] — Side-by-Side 5-Split Comparison Table
#[component]
pub fn ActivationVsEffectDiagram() -> Element {
    struct SplitRow {
        num: &'static str,
        title: &'static [RichSpan],
        act_ok: bool,
        act_spans: &'static [RichSpan],
        eff_ok: bool,
        eff_spans: &'static [RichSpan],
    }

    const SPLITS: [SplitRow; 5] = [
        SplitRow {
            num: "1",
            title: const {
                &[
                    t("Hard 1/Turn ("),
                    quote(const { &[qt_cond("Activate")] }),
                    t(") Retry"),
                ]
            },
            act_ok: true,
            act_spans: const { &[t("Can play a 2nd copy (activation was erased).")] },
            eff_ok: false,
            eff_spans: const { &[t("Locked out — activation still counted.")] },
        },
        SplitRow {
            num: "2",
            title: const {
                &[
                    t("Hard 1/Turn ("),
                    quote(const { &[qt_cond("Use")] }),
                    t(") Retry"),
                ]
            },
            act_ok: false,
            act_spans: const {
                &[
                    t("Locked out — "),
                    quote(const { &[qt_cond("use")] }),
                    t(" counts even if erased."),
                ]
            },
            eff_ok: false,
            eff_spans: const { &[t("Locked out for the rest of the turn.")] },
        },
        SplitRow {
            num: "3",
            title: const { &[t("Damage Step Legality")] },
            act_ok: true,
            act_spans: const { &[t("Legal inside the Damage Step.")] },
            eff_ok: false,
            eff_spans: const { &[t("Generally illegal in the Damage Step.")] },
        },
        SplitRow {
            num: "4",
            title: const { &[t("Continuous / Field / Equip Presence")] },
            act_ok: false,
            act_spans: const { &[t("Never hits field → sent to GY.")] },
            eff_ok: true,
            eff_spans: const {
                &[t(
                    "Stays face-up on field (continuous buffs remain active).",
                )]
            },
        },
        SplitRow {
            num: "5",
            title: const { &[t("Spell Counter Placement")] },
            act_ok: false,
            act_spans: const {
                &[t(
                    "Places 0 Spell Counters — the Spell Card's activation was erased.",
                )]
            },
            eff_ok: true,
            eff_spans: const {
                &[t(
                    "Still places a Spell Counter when the negated Spell Card resolves.",
                )]
            },
        },
    ];

    rsx! {
        DiagramShell {
            title: "NEGATE ACTIVATION vs. NEGATE EFFECT (5 KEY DIFFERENCES)",
            subtitle: "5 KEY DIFFERENCES: NEGATE ACTIVATION vs. NEGATE EFFECT",
            aria_label: "Three-column comparison table contrasting Negate Activation against Negate Effect across all five key differences.",
            div { class: "ndiag-split5-table", role: "table", "aria-label": "Five key differences between activation and effect negation",
                div { class: "ndiag-split5-hdr", role: "row",
                    div { role: "columnheader", "KEY DIFFERENCE (1–5)" }
                    div { role: "columnheader",
                        strong { "Negate Activation" }
                        div { class: "ndiag-hdr-cards",
                            RichSpansView {
                                spans: const { &[
                                    card("Solemn Judgment", 41420027),
                                    t(" · "),
                                    card("Baronne de Fleur", 84815190),
                                ] },
                            }
                        }
                    }
                    div { role: "columnheader",
                        strong { "Negate Effect" }
                        div { class: "ndiag-hdr-cards",
                            RichSpansView {
                                spans: const { &[
                                    card("Ash Blossom & Joyous Spring", 14558127),
                                    t(" · "),
                                    card("Infinite Impermanence", 10045474),
                                ] },
                            }
                        }
                    }
                }
                for row in SPLITS.iter() {
                    div { key: "sp5-{row.num}", class: "ndiag-split5-row", role: "row",
                        div { class: "ndiag-row-hdr tone-indigo", role: "rowheader",
                            strong { class: "ndiag-row-title",
                                "{row.num}. "
                                RichSpansView { spans: row.title }
                            }
                        }
                        div { class: if row.act_ok { "ndiag-split5-cell is-ok" } else { "ndiag-split5-cell is-no" }, role: "cell",
                            span { class: "ndiag-mobile-coltag", "NEGATE ACTIVATION" }
                            div { class: "ndiag-split5-val",
                                IconSvg {
                                    kind: if row.act_ok { IconGlyph::Check } else { IconGlyph::Cross },
                                    tone: if row.act_ok { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 16,
                                }
                                span { RichSpansView { spans: row.act_spans } }
                            }
                        }
                        div { class: if row.eff_ok { "ndiag-split5-cell is-ok" } else { "ndiag-split5-cell is-no" }, role: "cell",
                            span { class: "ndiag-mobile-coltag", "NEGATE EFFECT" }
                            div { class: "ndiag-split5-val",
                                IconSvg {
                                    kind: if row.eff_ok { IconGlyph::Check } else { IconGlyph::Cross },
                                    tone: if row.eff_ok { DiagTone::Emerald } else { DiagTone::Rose },
                                    size: 16,
                                }
                                span { RichSpansView { spans: row.eff_spans } }
                            }
                        }
                    }
                }
            }
            RichBanner {
                tone: DiagTone::Indigo,
                badge: "SPELL/TRAP CARD vs. EFFECT",
                body: const { &[
                    card("Solemn Judgment", 41420027),
                    t(" stops "),
                    strong("only"),
                    t(" initial Spell/Trap Card activations (from hand or flipped face-up), and Spell Counters count "),
                    strong("only"),
                    t(" Spell Card activations—never effects that "),
                    quote(const { &[qt_eff("place")] }),
                    t(" cards or face-up/GY Spell/Trap effects like "),
                    card("Dragon Ravine", 62265044),
                    t(". Meanwhile, "),
                    card("Ash Blossom & Joyous Spring", 14558127),
                    t(" and "),
                    card("Baronne de Fleur", 84815190),
                    t(" ("),
                    quote(const { &[qt_cond("card or effect")] }),
                    t(") still stop face-up and GY Spell/Trap effect activations."),
                ] },
            }
        }
    }
}

/// Lesson 5.7 [Static Visual] — Open vs. Closed Window Gate + CL1/CL2+ Split
#[component]
pub fn SummonNegationWindowsDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "SUMMON NEGATION WINDOWS: OPEN vs. CLOSED",
            subtitle: "OUTSIDE A CHAIN vs. INSIDE A CHAIN · QUICK-SUMMON CHAIN LINK 1 vs. CHAIN LINK 2+",
            aria_label: "Two side-by-side Summon Negation Window panels comparing Outside a Chain open window against Inside a Chain closed window, followed by I:P Masquerena and Formula Synchron at Chain Link 1 versus Chain Link 2 or higher.",
            div { class: "bootcamp-ndiag-tracks cols-2",
                // Left: Window Open
                div { class: "ndiag-gate-panel tone-emerald",
                    div { class: "ndiag-gate-banner is-open",
                        IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 18 }
                        strong { "OUTSIDE A CHAIN · WINDOW OPEN\u{00A0}✓" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                strong("Inherent / Extra Deck: "),
                                t("Normal, Tribute, Flip, Synchro, Xyz, Link, Pendulum, plus "),
                                card("Cyber Dragon", 70095154),
                                t("."),
                            ] },
                        }
                    }
                    div { class: "bootcamp-ndiag-sub-copy",
                        RichSpansView {
                            spans: const { &[
                                t("Pauses before hitting the field—"),
                                card("Solemn Judgment", 41420027),
                                t(" (all) or "),
                                card("Solemn Strike", 40605147),
                                t(" (Special Summons) intercept before it hits the field (never properly summoned — see "),
                                lesson_link(
                                    "Proper Summon Rule (4.1)",
                                    BootcampChapterKey::Summoning,
                                    "extra-deck-rules",
                                ),
                                t(")."),
                            ] },
                        }
                    }
                }
                // Right: Window Closed
                div { class: "ndiag-gate-panel tone-rose",
                    div { class: "ndiag-gate-banner is-closed",
                        IconSvg { kind: IconGlyph::Lock, tone: DiagTone::Rose, size: 18 }
                        strong { "INSIDE A CHAIN · WINDOW CLOSED\u{00A0}✕" }
                    }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                strong("Effect Summons: "),
                                card("Monster Reborn", 83764718),
                                t(", "),
                                card("Polymerization", 24094653),
                                t(", "),
                                card("Branded Fusion", 44362883),
                                t(", "),
                                card("Tearlaments Scheiren", 572850),
                                t("."),
                            ] },
                        }
                    }
                    div { class: "bootcamp-ndiag-sub-copy",
                        RichSpansView {
                            spans: const { &[
                                t("Stop it on the Chain: "),
                                card("Solemn Warning", 84749824),
                                t(" (all 4: Spell/Trap Cards & monsters) · "),
                                card("Solemn Judgment", 41420027),
                                t(" (Spell/Trap Cards) · "),
                                card("Solemn Strike", 40605147),
                                t(" (monsters) · "),
                                card("Ash Blossom & Joyous Spring", 14558127),
                                t(" (Deck touch)."),
                            ] },
                        }
                    }
                }
            }
            // Bottom Split Strip: I:P Masquerena / Formula Synchron Chain Link 1 vs Chain Link 2+
            div { class: "bootcamp-ndiag-tracks cols-2",
                div { class: "ndiag-opt-pill tone-emerald",
                    span { class: "bootcamp-ndiag-pill tone-emerald", "CHAIN LINK 1 · WINDOW OPEN ✓" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("I:P Masquerena", 65741786),
                                t(" / "),
                                card("Formula Synchron", 50091196),
                                t(" at "),
                                tag("Chain Link 1"),
                                t(": Chain finishes right as summon occurs → "),
                                card("Solemn Strike", 40605147),
                                t(" legal!"),
                            ] },
                        }
                    }
                }
                div { class: "ndiag-opt-pill tone-rose",
                    span { class: "bootcamp-ndiag-pill tone-rose", "CHAIN LINK 2+ · WINDOW CLOSED\u{00A0}✕" }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                t("At "),
                                tag("Chain Link 2+"),
                                t(", Chain Link 1 is still waiting to resolve → no card can interrupt mid-Chain to negate the summon!"),
                            ] },
                        }
                    }
                }
            }
        }
    }
}

/// Lesson 5.8 [Static Visual] — 5-Rule Visual Zone-Transition & Reset Map
#[component]
pub fn TriggerStateResetsDiagram() -> Element {
    rsx! {
        DiagramShell {
            title: "5 RULES WHEN CARDS MOVE OR FLIP FACE-DOWN",
            subtitle: "LEAVES-THE-FIELD · TRIGGER ZONE · RESOLUTION · FLIPPING FACE-DOWN · OWNER RULE",
            aria_label: "Five rules when cards move or flip face-down covering Hidden Destination Cancels Triggers, Must Stay in Trigger Zone, Effects Resolve Where Activated, Flipping Face-Down Resets Cards, and Owner vs. Controller return rule.",
            div { class: "bootcamp-ndiag-tracks cols-2",
                // Panel 1
                div { class: "bootcamp-ndiag-card tone-rose",
                    div { class: "ndiag-panel-head",
                        IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Rose, size: 17 }
                        strong { "1. Hidden Destination Cancels Triggers" }
                    }
                    ZoneMoveBadge { from: "FIELD", to: "FACE-DOWN EXTRA DECK / BANISHED FACE-DOWN", tone: DiagTone::Rose }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Mirrorjade the Iceblade Dragon", 44146295),
                                t(" spun face-down to Extra Deck or banished face-down cannot fire its "),
                                quote(const { &[qt_cond("leaves the field")] }),
                                t(" trigger."),
                            ] },
                        }
                    }
                }
                // Panel 2
                div { class: "bootcamp-ndiag-card tone-amber",
                    div { class: "ndiag-panel-head",
                        IconSvg { kind: IconGlyph::Cross, tone: DiagTone::Amber, size: 17 }
                        strong { "2. Must Stay in Trigger Zone" }
                    }
                    ZoneMoveBadge { from: "GY", to: "BANISHED MID-CHAIN", tone: DiagTone::Amber }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Bystial Magnamhut", 33854624),
                                t(" banishing a monster out of the GY mid-Chain cancels its GY trigger before the next Chain builds."),
                            ] },
                        }
                    }
                }
                // Panel 3
                div { class: "bootcamp-ndiag-card tone-emerald",
                    div { class: "ndiag-panel-head",
                        IconSvg { kind: IconGlyph::Check, tone: DiagTone::Emerald, size: 17 }
                        strong { "3. Effects Resolve Where Activated" }
                    }
                    ZoneMoveBadge { from: "NEGATED ON FIELD", to: "RESOLVES IN GY ✓", tone: DiagTone::Emerald }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Sangan", 26202165),
                                t(" negated on the field still activates and resolves in the Graveyard."),
                            ] },
                        }
                    }
                }
                // Panel 4
                div { class: "bootcamp-ndiag-card tone-sky",
                    div { class: "ndiag-panel-head",
                        IconSvg { kind: IconGlyph::Spark, tone: DiagTone::Sky, size: 17 }
                        strong { "4. Flipping Face-Down Resets Cards" }
                    }
                    ZoneMoveBadge { from: "FACE-UP", to: "SET FACE-DOWN", tone: DiagTone::Sky }
                    div { class: "bootcamp-ndiag-rich-line",
                        RichSpansView {
                            spans: const { &[
                                card("Book of Moon", 14087893),
                                t(" clears "),
                                card("Effect Veiler", 97268402),
                                t(" / "),
                                card("Infinite Impermanence", 10045474),
                                t(" negation, Counters, Equips, and ATK modifiers while keeping "),
                                lesson_link("Xyz Materials (4.4)", BootcampChapterKey::Summoning, "xyz-overlay-materials"),
                                t(" attached."),
                            ] },
                        }
                    }
                }
            }
            // Rule 5: Dedicated full-width Owner vs. Controller panel
            div { class: "bootcamp-ndiag-card tone-indigo",
                div { class: "ndiag-panel-head",
                    IconSvg { kind: IconGlyph::Swap, tone: DiagTone::Indigo, size: 17 }
                    strong { "5. Owner vs. Controller Return Rule" }
                }
                ZoneMoveBadge { from: "STOLEN ON FIELD", to: "OWNER'S GY / HAND / DECK / BANISH", tone: DiagTone::Indigo }
                div { class: "bootcamp-ndiag-rich-line",
                    RichSpansView {
                        spans: const { &[
                            t("Whenever any card leaves the field—even if temporarily controlled by the opponent via "),
                            card("Triple Tactics Talent", 25311006),
                            t("—it always returns to its original "),
                            strong("Owner's"),
                            t(" GY, Hand, Deck, or Banishment."),
                        ] },
                    }
                }
            }
        }
    }
}
