use std::cell::Cell;
use std::rc::Rc;

use dioxus::prelude::*;
use ygo_psct_core::db::CardSummary;
use ygo_psct_core::gist::{extract_card_gist, CardGist};
use ygo_psct_core::types::{CardData, CardDocument, CardType, ConjunctionKind, LinkMarkers, Span};
use ygo_psct_core::visualizer::VisualStep;

use crate::app::{AppContext, Route, WorkspaceTab};
use crate::bootcamp_data::{
    count_glossary_terms_in_category, filter_glossary_terms, item_count_label_for_chapter,
    lesson_meta_by_slug, lessons_for_chapter, qt_cond, qt_conj, qt_eff, qt_plain, quote,
    resolve_lesson_index, search_bootcamp_hub, t, AnatomyLandmark, BoardSpotlightScenario,
    BootcampChapterKey, BootcampLessonMeta, BootcampProgress, ChainPhaseKind, GlossaryCategory,
    ProofCardEntry, ProtectionFloodgateCard, QuoteTokenKind, RichSpan, StructuredListItem,
    SummoningMechanicEntry, WalkthroughBlock, ANATOMY_FUSION_CARD_ID, ANATOMY_LANDMARKS,
    ANATOMY_LINK_CARD_ID, ANATOMY_MONSTER_CARD_ID, ANATOMY_PENDULUM_CARD_ID,
    ANATOMY_RITUAL_MONSTER_CARD_ID, ANATOMY_SYNCHRO_CARD_ID, ANATOMY_XYZ_CARD_ID,
    BOARD_SPOTLIGHT_SCENARIOS, BOOTCAMP_CHAPTERS, CHAIN_LIFO_CARDS, CHAIN_LIFO_STEPS,
    CORE_MAIN_DECK_FRAMES, FUSION_ANATOMY_LANDMARKS, GLOSSARY_TERMS, HANDTRAP_ROLE_CARDS,
    INLINE_BOARD_COST_VS_EFFECT, INLINE_BOARD_FLOODGATES, INLINE_BOARD_HAND_TRAPS,
    INLINE_BOARD_TARGETING, INLINE_BOARD_XYZ_OVERLAY, LINK_ANATOMY_LANDMARKS, MODULE1_COND_PROOFS,
    MODULE1_COST_PROOFS, MODULE1_EFFECT_TYPES_PROOFS, MODULE1_LESSONS, MODULE1_LITMUS_PROOFS,
    MODULE1_PROOF_CARDS, MODULE1_SYNTAX_PROOFS, MODULE1_TARGETING_PROOFS,
    MODULE2_CHAIN_BLOCK_PROOFS, MODULE2_FIZZLE_PROOFS, MODULE2_LESSONS, MODULE2_PRIORITY_PROOFS,
    MODULE2_TIMING_PROOFS, MODULE3_BATTLE_PROOFS, MODULE3_LESSONS, MODULE3_PLAYMAT_PROOFS,
    MODULE3_RITUAL_PROOFS, MODULE3_SETUP_PROOFS, MODULE4_ED_PROOFS, MODULE4_FUSION_PROOFS,
    MODULE4_LESSONS, MODULE4_LINK_PROOFS, MODULE4_PENDULUM_PROOFS, MODULE4_SYNCHRO_PROOFS,
    MODULE4_XYZ_PROOFS, MODULE5_ACTIVATION_EFFECT_PROOFS, MODULE5_HANDTRAP_COUNTER_PROOFS,
    MODULE5_LESSONS, MODULE5_OPT_PROOFS, MODULE5_STATE_RESET_PROOFS, MODULE5_SUMMON_NEGATE_PROOFS,
    PENDULUM_ANATOMY_LANDMARKS, PROPERTY_ICONS, PROTECTION_FLOODGATE_CARDS, PSCT_CONJUNCTIONS,
    PSCT_DISSECTOR_CARDS, REMOVAL_PROOF_CARDS, RITUAL_EXAMPLE_CARD_ID,
    RITUAL_MONSTER_ANATOMY_LANDMARKS, SPELL_SPEED_TIERS, SPELL_TRAP_ANATOMY_TABS,
    SUMMONING_MECHANICS, SYNCHRO_ANATOMY_LANDMARKS, TEMPORAL_BADGE_LEGEND, TURN_PHASE_REFERENCE,
    XYZ_ANATOMY_LANDMARKS,
};
use crate::bridge::{load_bootcamp_progress, save_bootcamp_progress, sleep_ms};
use crate::components::bootcamp_diagrams::{
    ActivationVsEffectDiagram, BattleCombatReplayDiagram, BossProtectionsDiagram,
    ChainBlockingDiagram, ChainLitmusDiagram, CostSendVsEffectSendDiagram, DuelSetupDiagram,
    EffectFormulaDiagram, ExtraDeckRulesDiagram, FastEffectTimingDiagram,
    FloodgatesConditionsDiagram, FusionFlowDiagram, HandTrapChokepointsDiagram,
    MainDeckSummoningDiagram, MissingTheTimingDiagram, MonsterEffectTypesDiagram,
    OptTaxonomyDiagram, PendulumScalesDiagram, QuotedNamesBulletsBand, QuotedNamesBulletsDiagram,
    RemovalHierarchyDiagram, ResolvingWithoutEffectDiagram, SemicolonTimelineDiagram,
    SpellSpeedLegalityDiagram, SpellTrapTimingDiagram, SummonNegationWindowsDiagram,
    SynchroMathDiagram, TargetingCompareDiagram, TriggerStateResetsDiagram, TurnPhasesDiagram,
    XyzOverlayRulesDiagram,
};
use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, HoveredCardState,
};
use crate::components::card_svg::CardSvgView;
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::duel_board::{
    apply_effect_entry_stop_to_signals, apply_playthrough_stop_to_signals,
    collect_effect_step_starts, count_pendulum_visual_steps, next_looping_stop_index,
    resolve_autoplay_stops, resolve_effect_entry_selection_at_stop,
    resolve_initial_card_entry_selection, resolve_or_compute_board_meta_cached,
    BoardMetaCacheEntry, CachedBoardMeta, DuelBoardView, PassiveBulletSelection,
};
use crate::components::psct_inspector::PsctInspectorView;
use crate::components::{
    describe_frame_tag_and_slug, resolve_card_art_url_from_ptr, resolve_card_placeholder_url,
    ActiveRequirementQuery,
};

#[cfg(target_arch = "wasm32")]
fn scroll_to_element_by_id(id: &str) {
    if let Some(win) = web_sys::window() {
        if let Some(doc) = win.document() {
            if let Some(el) = doc.get_element_by_id(id) {
                let topbar_h = doc
                    .query_selector(".topbar")
                    .ok()
                    .flatten()
                    .map(|t| t.get_bounding_client_rect().height())
                    .unwrap_or(64.0);
                let pills_h = doc
                    .query_selector(".bootcamp-mobile-pills")
                    .ok()
                    .flatten()
                    .map(|p| p.get_bounding_client_rect().height())
                    .unwrap_or(0.0);
                let offset = topbar_h + pills_h + 16.0;
                let rect = el.get_bounding_client_rect();
                let scroll_y = win.scroll_y().unwrap_or(0.0);
                let target_y = (rect.top() + scroll_y - offset).max(0.0);
                win.scroll_to_with_x_and_y(0.0, target_y);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn scroll_to_element_by_id(_id: &str) {}

#[cfg(target_arch = "wasm32")]
fn scroll_to_lesson_anchor() {
    scroll_to_element_by_id("bootcamp-lesson-anchor");
}

#[cfg(not(target_arch = "wasm32"))]
fn scroll_to_lesson_anchor() {}

#[cfg(target_arch = "wasm32")]
fn is_narrow_viewport() -> bool {
    web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .is_some_and(|w| w < 768.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn is_narrow_viewport() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
fn scroll_active_pill_into_view(container_selector: &'static str, active_selector: &'static str) {
    use wasm_bindgen::JsCast;
    let Some(win) = web_sys::window() else {
        return;
    };
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        let Some(win) = web_sys::window() else {
            return;
        };
        let Some(doc) = win.document() else {
            return;
        };
        if let (Ok(Some(nav)), Ok(Some(pill))) = (
            doc.query_selector(container_selector),
            doc.query_selector(active_selector),
        ) {
            let nav_rect = nav.get_bounding_client_rect();
            if nav_rect.width() > 0.0 {
                let pill_rect = pill.get_bounding_client_rect();
                let cur = nav.scroll_left() as f64;
                let pill_start = cur + (pill_rect.left() - nav_rect.left());
                let pill_end = cur + (pill_rect.right() - nav_rect.left());
                if pill_end <= nav_rect.width() {
                    nav.set_scroll_left(0);
                } else if pill_rect.left() < nav_rect.left() || pill_rect.right() > nav_rect.right()
                {
                    let target = pill_start - (nav_rect.width() - pill_rect.width()) / 2.0;
                    nav.set_scroll_left(target.max(0.0).round() as i32);
                }
            }
        }
    });
    let _ = win.request_animation_frame(cb.unchecked_ref::<js_sys::Function>());
}

#[cfg(not(target_arch = "wasm32"))]
fn scroll_active_pill_into_view(_container_selector: &'static str, _active_selector: &'static str) {
}

#[cfg(target_arch = "wasm32")]
fn focus_element_by_id(id: &str) {
    use wasm_bindgen::JsCast;
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_element_by_id(_id: &str) {}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BootcampLightboxState {
    src: &'static str,
    alt: &'static str,
    width: u32,
    height: u32,
}

const GLOSSARY_HUB_QUICK_TAGS: [&str; 9] = [
    "Spin",
    "Dump",
    "Omni-Negate",
    "Chain Block",
    "HOPT",
    "Negate",
    "Search",
    "Floodgate",
    "Kaiju",
];

struct GuidedPathEntry {
    id: &'static str,
    badge: &'static str,
    title: &'static str,
    description: &'static str,
    chapter: BootcampChapterKey,
    lesson: Option<&'static str>,
}

const GUIDED_LEARNING_PATHS: [GuidedPathEntry; 4] = [
    GuidedPathEntry {
        id: "new-player",
        badge: "START HERE",
        title: "Brand-New Player",
        description: "Start from how a Monster card works and read punctuation step by step.",
        chapter: BootcampChapterKey::Anatomy,
        lesson: Some("reading-a-monster"),
    },
    GuidedPathEntry {
        id: "returning-player",
        badge: "CATCH UP",
        title: "Returning Player",
        description: "Played older Yu-Gi-Oh!? Catch up on Fusion, Synchro, Xyz, Link & Pendulum.",
        chapter: BootcampChapterKey::Summoning,
        lesson: Some("extra-deck-rules"),
    },
    GuidedPathEntry {
        id: "chains-timing",
        badge: "CORE MECHANICS",
        title: "Chains & Timing",
        description:
            "Learn backwards-resolving Chains, Spell Speeds, Chain Blocking & Missing the Timing.",
        chapter: BootcampChapterKey::Chains,
        lesson: Some("chains-lifo"),
    },
    GuidedPathEntry {
        id: "slang-glossary",
        badge: "GLOSSARY",
        title: "Look Up Slang & Shorthand",
        description: "Instantly decode dump, spin, fizzle, omni-negate, HOPT, EMZ & 100+ more.",
        chapter: BootcampChapterKey::Glossary,
        lesson: None,
    },
];

#[component]
pub fn BootcampOverviewView() -> Element {
    let mut hub_query = use_signal(String::new);

    let progress = use_hook(|| {
        load_bootcamp_progress()
            .as_deref()
            .map(BootcampProgress::decode)
            .unwrap_or_default()
    });
    let total_lessons = BootcampProgress::total_trackable_lessons();
    let visited_lessons = progress.total_visited().min(total_lessons);
    let progress_pct = ((visited_lessons * 100) + (total_lessons / 2))
        .checked_div(total_lessons)
        .unwrap_or(0);

    let resume_target = progress
        .last_visited
        .and_then(|(ch, slug)| lesson_meta_by_slug(ch, slug).map(|meta| (ch, meta)));

    let cur_query = hub_query();
    let has_query = !cur_query.trim().is_empty();
    let search_hits = use_memo(move || search_bootcamp_hub(&hub_query()));
    let results = search_hits.read();
    let total_modules = BOOTCAMP_CHAPTERS.len();
    let total_glossary = GLOSSARY_TERMS.len();
    const HUB_QUICK_CHIPS: [&str; 5] = ["fizzle", "hand trap", "chain block", "spin", "xyz"];

    rsx! {
        main {
            id: "bootcamp-page",
            class: "bootcamp-page bootcamp-overview-page",
            "data-chapter": "overview",

            // 1. Welcome Header + Study Progress & Resume Strip
            header { class: "bootcamp-hub-header",
                div { class: "bootcamp-hub-intro",
                    div { class: "bootcamp-hub-eyebrow-row",
                        span { class: "bootcamp-eyebrow", "DUELIST BOOTCAMP · VISUAL GUIDE" }
                        div { class: "bootcamp-hub-telemetry", aria_label: "Curriculum overview",
                            span { class: "bootcamp-hub-telemetry-pill", "{total_modules} Modules" }
                            span { class: "bootcamp-hub-telemetry-pill", "{total_lessons} Lessons" }
                            span { class: "bootcamp-hub-telemetry-pill", "{total_glossary} Glossary Terms" }
                        }
                    }
                    h1 { class: "bootcamp-overview-title", "Learn Yu-Gi-Oh! Step by Step" }
                    p { class: "bootcamp-overview-sub",
                        "Learn card anatomy, Chains, board zones, Extra Deck & Pendulum summoning, tournament rulings, and {total_glossary} community terms using real cards and interactive visual guides."
                    }
                }

                aside {
                    class: "bootcamp-hub-progress-card",
                    aria_label: "Your study progress",
                    div { class: "bootcamp-hub-progress-top",
                        span { class: "bootcamp-hub-progress-label", "{visited_lessons} / {total_lessons} lessons explored" }
                        span { class: "bootcamp-hub-progress-pct", "{progress_pct}%" }
                    }
                    div {
                        class: "bootcamp-hub-progress-track",
                        role: "progressbar",
                        "aria-valuenow": "{visited_lessons}",
                        "aria-valuemin": "0",
                        "aria-valuemax": "{total_lessons}",
                        div {
                            class: "bootcamp-hub-progress-fill",
                            style: "width: {progress_pct}%;",
                        }
                    }
                    if let Some((ch, meta)) = resume_target {
                        Link {
                            to: Route::BootcampLesson {
                                chapter: ch,
                                lesson: meta.slug.to_string(),
                                q: String::new(),
                            },
                            class: "bootcamp-hub-cta-btn",
                            "Continue: {meta.code} {meta.short_title} →"
                        }
                    } else {
                        Link {
                            to: Route::BootcampLesson {
                                chapter: BootcampChapterKey::Anatomy,
                                lesson: "reading-a-monster".to_string(),
                                q: String::new(),
                            },
                            class: "bootcamp-hub-cta-btn",
                            "Start Lesson 1.1: Reading a Monster →"
                        }
                    }
                }
            }

            // 2. Instant Curriculum & Glossary Jump Search
            section {
                class: "bootcamp-hub-search",
                aria_label: "Quick jump search across lessons and glossary",
                div { class: "bootcamp-hub-search-bar",
                    div { class: "bootcamp-hub-search-input-wrap",
                        input {
                            id: "bootcamp-hub-search",
                            class: "bootcamp-hub-search-input",
                            r#type: "search",
                            value: "{cur_query}",
                            placeholder: "Jump to any lesson or term (e.g., chain block, targeting, xyz, spin, omni-negate)...",
                            aria_label: "Jump to any Bootcamp lesson or glossary term",
                            oninput: move |evt| {
                                hub_query.set(evt.value());
                            },
                        }
                        if !cur_query.is_empty() {
                            button {
                                r#type: "button",
                                class: "bootcamp-hub-search-clear",
                                aria_label: "Clear quick jump search",
                                onclick: move |_| hub_query.set(String::new()),
                                "✕"
                            }
                        }
                    }
                    div {
                        class: "bootcamp-hub-quick-chips",
                        role: "group",
                        aria_label: "Suggested quick jumps",
                        span { class: "bootcamp-hub-quick-label", "Try:" }
                        for chip in HUB_QUICK_CHIPS.iter().copied() {
                            button {
                                key: "hub-chip-{chip}",
                                r#type: "button",
                                class: if cur_query.trim().eq_ignore_ascii_case(chip) {
                                    "bootcamp-hub-quick-chip active"
                                } else {
                                    "bootcamp-hub-quick-chip"
                                },
                                onclick: move |_| hub_query.set(chip.to_string()),
                                "{chip}"
                            }
                        }
                    }
                }

                if has_query {
                    div {
                        class: "bootcamp-hub-search-results",
                        role: "region",
                        aria_label: "Quick jump search results",
                        if results.lessons.is_empty() && results.glossary.is_empty() {
                            div { class: "bootcamp-hub-search-empty", role: "status",
                                p { "No lessons or glossary terms matched \"{cur_query.trim()}\"." }
                                button {
                                    r#type: "button",
                                    class: "bootcamp-hub-search-reset",
                                    onclick: move |_| hub_query.set(String::new()),
                                    "Clear search"
                                }
                            }
                        } else {
                            div { class: "bootcamp-hub-results-cols",
                                if !results.lessons.is_empty() {
                                    div { class: "bootcamp-hub-results-group",
                                        div { class: "bootcamp-hub-results-head",
                                            span { "Lessons" }
                                            span { class: "bootcamp-hub-results-count", "{results.lessons.len()}" }
                                        }
                                        div { class: "bootcamp-hub-results-list",
                                            for (ch, lesson) in results.lessons.iter().copied().take(6) {
                                                Link {
                                                    key: "hub-hit-lesson-{ch.slug()}-{lesson.slug}",
                                                    to: Route::BootcampLesson {
                                                        chapter: ch,
                                                        lesson: lesson.slug.to_string(),
                                                        q: String::new(),
                                                    },
                                                    class: "bootcamp-hub-result-row",
                                                    span { class: "bootcamp-hub-result-main",
                                                        strong { class: "bootcamp-hub-result-code", "{lesson.code}" }
                                                        span { class: "bootcamp-hub-result-title", "{lesson.title}" }
                                                    }
                                                    span { class: "bootcamp-hub-result-badge", "Module {ch.meta().number}" }
                                                }
                                            }
                                        }
                                    }
                                }

                                if !results.glossary.is_empty() {
                                    div { class: "bootcamp-hub-results-group",
                                        div { class: "bootcamp-hub-results-head",
                                            span { "Glossary Terms" }
                                            span { class: "bootcamp-hub-results-count", "{results.glossary.len()}" }
                                        }
                                        div { class: "bootcamp-hub-results-list",
                                            for term in results.glossary.iter().copied().take(6) {
                                                Link {
                                                    key: "hub-hit-term-{term.id}",
                                                    to: Route::BootcampChapter {
                                                        chapter: BootcampChapterKey::Glossary,
                                                        q: term.term.to_string(),
                                                    },
                                                    class: "bootcamp-hub-result-row",
                                                    span { class: "bootcamp-hub-result-main",
                                                        strong { class: "bootcamp-hub-result-title", "{term.term}" }
                                                    }
                                                    span { class: "bootcamp-hub-result-cue", "{term.visual_cue}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        div { class: "bootcamp-hub-search-footer",
                            Link {
                                to: Route::BootcampChapter {
                                    chapter: BootcampChapterKey::Glossary,
                                    q: String::new(),
                                },
                                class: "bootcamp-hub-search-all-link",
                                "Browse all {total_glossary} terms in Glossary →"
                            }
                        }
                    }
                }
            }

            // 3. Guided Learning Paths ("Where Should I Start?") — Symmetrical 4-Card Row
            section {
                class: "bootcamp-hub-section",
                aria_labelledby: "bootcamp-paths-heading",
                div { class: "bootcamp-hub-section-head",
                    h2 { id: "bootcamp-paths-heading", class: "bootcamp-hub-section-title", "Where Should I Start?" }
                    span { class: "bootcamp-hub-section-note", "Pick the entry point that matches your experience." }
                }
                div { class: "bootcamp-paths-grid",
                    for path in GUIDED_LEARNING_PATHS.iter() {
                        {
                            let dest = match path.lesson {
                                Some(slug) => Route::BootcampLesson {
                                    chapter: path.chapter,
                                    lesson: slug.to_string(),
                                    q: String::new(),
                                },
                                None => Route::BootcampChapter {
                                    chapter: path.chapter,
                                    q: String::new(),
                                },
                            };
                            let badge_text = if path.chapter == BootcampChapterKey::Glossary {
                                format!("{total_glossary} TERMS")
                            } else {
                                path.badge.to_string()
                            };
                            rsx! {
                                Link {
                                    key: "guided-path-{path.id}",
                                    to: dest,
                                    class: "bootcamp-path-card",
                                    span { class: "bootcamp-path-badge", "{badge_text}" }
                                    h3 { class: "bootcamp-path-title", "{path.title}" }
                                    p { class: "bootcamp-path-desc", "{path.description}" }
                                    span { class: "bootcamp-path-cta", "Jump in →" }
                                }
                            }
                        }
                    }
                }
            }

            // 4. Rich 6-Module Curriculum Map (3x2 / 2x3 / 1x6 — Zero Orphans!)
            section {
                class: "bootcamp-hub-section",
                aria_labelledby: "bootcamp-curriculum-heading",
                div { class: "bootcamp-hub-section-head",
                    h2 { id: "bootcamp-curriculum-heading", class: "bootcamp-hub-section-title", "All 6 Bootcamp Modules" }
                    span { class: "bootcamp-hub-section-note", "{total_lessons} structured lessons + {total_glossary} searchable glossary terms" }
                }
                div {
                    class: "bootcamp-overview-grid",
                    for ch in BOOTCAMP_CHAPTERS.iter() {
                        {
                            let lessons = lessons_for_chapter(ch.key);
                            let count_label = item_count_label_for_chapter(ch.key);
                            let ch_visited = progress.visited_count_for_chapter(ch.key);
                            let ch_total = lessons.len();
                            let ch_complete = ch_total > 0 && ch_visited >= ch_total;
                            let badge_text = if ch_total > 0 && ch_visited > 0 {
                                if ch_complete {
                                    format!("✓ {ch_visited}/{ch_total} explored")
                                } else {
                                    format!("{ch_visited}/{ch_total} explored")
                                }
                            } else {
                                count_label.to_string()
                            };
                            let badge_cls = if ch_complete {
                                "bootcamp-overview-card-count is-complete"
                            } else if ch_visited > 0 {
                                "bootcamp-overview-card-count is-active"
                            } else {
                                "bootcamp-overview-card-count"
                            };
                            rsx! {
                                article {
                                    key: "overview-ch-{ch.key.slug()}",
                                    class: "bootcamp-overview-card",
                                    div { class: "bootcamp-overview-card-top",
                                        span { class: "bootcamp-overview-card-num", "{ch.number}" }
                                        span { class: "{badge_cls}", "{badge_text}" }
                                    }
                                    h3 { class: "bootcamp-overview-card-title",
                                        Link {
                                            to: Route::BootcampChapter {
                                                chapter: ch.key,
                                                q: String::new(),
                                            },
                                            class: "bootcamp-overview-card-title-link",
                                            "{ch.title}"
                                        }
                                    }
                                    p { class: "bootcamp-overview-card-desc", "{ch.subtitle}" }

                                    div { class: "bootcamp-overview-lesson-tags",
                                        if !lessons.is_empty() {
                                            for lesson in lessons.iter() {
                                                {
                                                    let visited = progress.is_visited(ch.key, lesson.slug);
                                                    let tag_cls = if visited {
                                                        "bootcamp-overview-lesson-tag is-visited"
                                                    } else {
                                                        "bootcamp-overview-lesson-tag"
                                                    };
                                                    rsx! {
                                                        Link {
                                                            key: "ov-tag-{ch.key.slug()}-{lesson.slug}",
                                                            to: Route::BootcampLesson {
                                                                chapter: ch.key,
                                                                lesson: lesson.slug.to_string(),
                                                                q: String::new(),
                                                            },
                                                            class: "{tag_cls}",
                                                            if visited {
                                                                span { class: "bootcamp-overview-tag-check", "✓" }
                                                            }
                                                            span { class: "bootcamp-overview-tag-code", "{lesson.code}" }
                                                            span { "{lesson.short_title}" }
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            for term_label in GLOSSARY_HUB_QUICK_TAGS.iter().copied() {
                                                Link {
                                                    key: "ov-gloss-{term_label}",
                                                    to: Route::BootcampChapter {
                                                        chapter: BootcampChapterKey::Glossary,
                                                        q: term_label.to_string(),
                                                    },
                                                    class: "bootcamp-overview-lesson-tag",
                                                    "{term_label}"
                                                }
                                            }
                                        }
                                    }

                                    div { class: "bootcamp-overview-card-foot",
                                        Link {
                                            to: Route::BootcampChapter {
                                                chapter: ch.key,
                                                q: String::new(),
                                            },
                                            class: "bootcamp-overview-card-cta",
                                            "Open Module →"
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

#[component]
fn PunctuationLegendStrip() -> Element {
    rsx! {
        div {
            class: "bootcamp-punctuation-key",
            role: "note",
            aria_label: "Card punctuation key",
            span { class: "bootcamp-punctuation-key-label", "Punctuation Key" }
            div { class: "bootcamp-punctuation-key-pills",
                span { class: "bootcamp-legend-item bootcamp-legend-cond",
                    strong { ":" }
                    " Condition"
                }
                span { class: "bootcamp-legend-item bootcamp-legend-cost",
                    strong { ";" }
                    " Cost & Target"
                }
                span { class: "bootcamp-legend-item bootcamp-legend-eff",
                    strong { "●" }
                    " Effect at Resolution"
                }
            }
        }
    }
}

#[component]
pub fn BootcampView(
    chapter: BootcampChapterKey,
    lesson_slug: Option<String>,
    initial_query: String,
) -> Element {
    let meta = chapter.meta();
    let total_modules = BootcampChapterKey::ALL.len();
    let step_idx = chapter.index() + 1;
    let progress_pct = (step_idx * 100) / total_modules;
    let lessons = lessons_for_chapter(chapter);
    let current_lesson_idx = resolve_lesson_index(chapter, lesson_slug.as_deref());

    let mut show_all_lessons = use_signal(|| false);
    let mut active_show_all_board = use_signal(|| None::<&'static str>);
    let mut tracked_chapter = use_signal(|| chapter);
    let mut tracked_lesson_idx = use_signal(|| current_lesson_idx);
    let mut lightbox_state = use_context_provider(|| Signal::new(None::<BootcampLightboxState>));

    if *tracked_chapter.peek() != chapter {
        tracked_chapter.set(chapter);
        show_all_lessons.set(false);
        active_show_all_board.set(None);
        lightbox_state.set(None);
    }
    if *tracked_lesson_idx.peek() != current_lesson_idx {
        tracked_lesson_idx.set(current_lesson_idx);
        lightbox_state.set(None);
    }

    use_effect(move || {
        let _ = tracked_chapter();
        scroll_active_pill_into_view(".bootcamp-mobile-pills", ".bootcamp-mobile-pill.active");
    });

    use_effect(move || {
        let ch = tracked_chapter();
        let idx = tracked_lesson_idx();
        scroll_active_pill_into_view(
            ".bootcamp-lesson-step-pills",
            ".bootcamp-lesson-step-pill.active",
        );
        if let Some(lesson) = lessons_for_chapter(ch).get(idx) {
            let mut progress = load_bootcamp_progress()
                .as_deref()
                .map(BootcampProgress::decode)
                .unwrap_or_default();
            progress.record_visit(ch, lesson.slug);
            save_bootcamp_progress(&progress.encode());
            if *show_all_lessons.peek() {
                scroll_to_element_by_id(&format!("bootcamp-lesson-{}", lesson.slug));
            }
        }
    });

    let show_all = show_all_lessons();

    rsx! {
        main {
            id: "bootcamp-page",
            class: "bootcamp-page",
            "data-chapter": "{chapter.slug()}",

            // Mobile / Tablet Sticky Chapter Pill Bar (<= 1120px)
            nav {
                class: "bootcamp-mobile-pills",
                aria_label: "Bootcamp chapters",
                Link {
                    to: Route::Bootcamp { q: String::new() },
                    class: "bootcamp-mobile-pill bootcamp-mobile-pill-overview",
                    "← Overview"
                }
                for ch in BOOTCAMP_CHAPTERS.iter() {
                    {
                        let is_active = ch.key == chapter;
                        let pill_cls = if is_active {
                            "bootcamp-mobile-pill active"
                        } else {
                            "bootcamp-mobile-pill"
                        };
                        rsx! {
                            Link {
                                key: "mobile-ch-{ch.key.slug()}",
                                to: Route::BootcampChapter {
                                    chapter: ch.key,
                                    q: String::new(),
                                },
                                class: "{pill_cls}",
                                "aria-current": is_active.then_some("page"),
                                span { class: "bootcamp-pill-num", "{ch.number}" }
                                span { "{ch.short_title}" }
                            }
                        }
                    }
                }
            }

            // Responsive 2-Column Workspace Layout
            div { class: "bootcamp-layout",
                // Desktop Sticky Left Chapter Rail (> 1120px)
                aside { class: "bootcamp-rail", aria_label: "Bootcamp curriculum",
                    Link {
                        to: Route::Bootcamp { q: String::new() },
                        class: "bootcamp-rail-overview-link",
                        "← Bootcamp Overview"
                    }
                    div { class: "bootcamp-rail-progress",
                        div { class: "bootcamp-rail-progress-row",
                            span { class: "bootcamp-rail-progress-label", "Module {step_idx} of {total_modules}" }
                            span { class: "bootcamp-rail-progress-pct", "{progress_pct}%" }
                        }
                        div { class: "bootcamp-rail-progress-track",
                            div {
                                class: "bootcamp-rail-progress-fill",
                                style: "width: {progress_pct}%;",
                            }
                        }
                    }
                    nav { class: "bootcamp-rail-nav",
                        for ch in BOOTCAMP_CHAPTERS.iter() {
                            {
                                let is_active = ch.key == chapter;
                                let link_cls = if is_active {
                                    "bootcamp-rail-link active"
                                } else {
                                    "bootcamp-rail-link"
                                };
                                rsx! {
                                    div { key: "rail-ch-wrap-{ch.key.slug()}", class: "bootcamp-rail-group",
                                        Link {
                                            to: Route::BootcampChapter {
                                                chapter: ch.key,
                                                q: String::new(),
                                            },
                                            class: "{link_cls}",
                                            "aria-current": is_active.then_some("page"),
                                            span { class: "bootcamp-rail-num", "{ch.number}" }
                                            span { class: "bootcamp-rail-text",
                                                span { class: "bootcamp-rail-title", "{ch.short_title}" }
                                                span { class: "bootcamp-rail-desc", "{ch.title}" }
                                            }
                                        }
                                        if is_active && !lessons.is_empty() {
                                            div { class: "bootcamp-rail-sublist", role: "list", aria_label: "Module lessons",
                                                for (l_idx, lesson) in lessons.iter().enumerate() {
                                                    {
                                                        let is_cur = !show_all && current_lesson_idx == l_idx;
                                                        let sub_cls = if is_cur {
                                                            "bootcamp-rail-subitem active"
                                                        } else {
                                                            "bootcamp-rail-subitem"
                                                        };
                                                        let slug = lesson.slug;
                                                        rsx! {
                                                            Link {
                                                                key: "rail-sub-{slug}",
                                                                to: Route::BootcampLesson {
                                                                    chapter,
                                                                    lesson: slug.to_string(),
                                                                    q: String::new(),
                                                                },
                                                                class: "{sub_cls}",
                                                                "aria-current": is_cur.then_some("step"),
                                                                onclick: move |_| {
                                                                    if show_all_lessons() {
                                                                        scroll_to_element_by_id(&format!(
                                                                            "bootcamp-lesson-{slug}"
                                                                        ));
                                                                    } else {
                                                                        scroll_to_lesson_anchor();
                                                                    }
                                                                },
                                                                span { class: "bootcamp-rail-subcode", "{lesson.code}" }
                                                                span { "{lesson.short_title}" }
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
                }

                // Active Chapter Canvas
                div { class: "bootcamp-canvas",
                    header { id: "bootcamp-lesson-anchor", class: "bootcamp-chapter-header",
                        div { class: "bootcamp-chapter-kicker",
                            span { class: "bootcamp-chapter-num", "MODULE {meta.number}" }
                            span { class: "bootcamp-chapter-progress-tag", "{step_idx} / {total_modules}" }
                        }
                        h2 { class: "bootcamp-chapter-title", "{meta.title}" }
                        p { class: "bootcamp-chapter-subtitle", "{meta.subtitle}" }
                    }

                    // Top Single-Concept Lesson Stepper Bar
                    if !lessons.is_empty() {
                        div { class: "bootcamp-lesson-stepper", id: "bootcamp-lesson-stepper",
                            div { class: "bootcamp-lesson-step-pills", role: "tablist", aria_label: "Select lesson",
                                for (l_idx, lesson) in lessons.iter().enumerate() {
                                    {
                                        let is_cur = !show_all && current_lesson_idx == l_idx;
                                        let pill_cls = if is_cur {
                                            "bootcamp-lesson-step-pill active"
                                        } else {
                                            "bootcamp-lesson-step-pill"
                                        };
                                        let slug = lesson.slug;
                                        rsx! {
                                            Link {
                                                key: "stepper-pill-{slug}",
                                                to: Route::BootcampLesson {
                                                    chapter,
                                                    lesson: slug.to_string(),
                                                    q: String::new(),
                                                },
                                                role: "tab",
                                                "aria-selected": "{is_cur}",
                                                class: "{pill_cls}",
                                                onclick: move |_| {
                                                    if show_all_lessons() {
                                                        scroll_to_element_by_id(&format!(
                                                            "bootcamp-lesson-{slug}"
                                                        ));
                                                    }
                                                },
                                                span { class: "bootcamp-pill-num", "{lesson.code}" }
                                                span { "{lesson.short_title}" }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "bootcamp-lesson-stepper-meta",
                                span { class: "bootcamp-lesson-counter",
                                    if show_all {
                                        "ALL {lessons.len()} LESSONS"
                                    } else {
                                        "LESSON {current_lesson_idx + 1} OF {lessons.len()}"
                                    }
                                }
                                div { class: "bootcamp-view-toggle", role: "group", aria_label: "Lesson display mode",
                                    button {
                                        r#type: "button",
                                        class: if !show_all { "bootcamp-view-toggle-btn active" } else { "bootcamp-view-toggle-btn" },
                                        "aria-pressed": "{!show_all}",
                                        onclick: move |_| {
                                            show_all_lessons.set(false);
                                            active_show_all_board.set(None);
                                        },
                                        "Focused Lesson"
                                    }
                                    button {
                                        r#type: "button",
                                        class: if show_all { "bootcamp-view-toggle-btn active" } else { "bootcamp-view-toggle-btn" },
                                        "aria-pressed": "{show_all}",
                                        onclick: move |_| {
                                            show_all_lessons.set(true);
                                            active_show_all_board.set(None);
                                        },
                                        "Show All"
                                    }
                                }
                            }
                        }
                    }

                    match chapter {
                        BootcampChapterKey::Anatomy => rsx! {
                            ModuleAnatomyView {
                                current_lesson_idx,
                                show_all,
                                active_show_all_board,
                            }
                        },
                        BootcampChapterKey::Chains => rsx! {
                            ModuleChainsView {
                                current_lesson_idx,
                                show_all,
                            }
                        },
                        BootcampChapterKey::Board => rsx! {
                            ModuleBoardView {
                                current_lesson_idx,
                                show_all,
                                active_show_all_board,
                            }
                        },
                        BootcampChapterKey::Summoning => rsx! {
                            ModuleSummoningView {
                                current_lesson_idx,
                                show_all,
                                active_show_all_board,
                            }
                        },
                        BootcampChapterKey::Rulings => rsx! {
                            ModuleRulingsView {
                                current_lesson_idx,
                                show_all,
                                active_show_all_board,
                            }
                        },
                        BootcampChapterKey::Glossary => rsx! {
                            GlossaryFieldGuide {
                                initial_query,
                            }
                        },
                    }

                    // Prev / Next Module Footer (shown when browsing all lessons or modules without focused lesson footer)
                    if lessons.is_empty() || show_all {
                        nav { class: "bootcamp-chapter-footer", aria_label: "Module pagination",
                            if let Some(prev_ch) = chapter.prev() {
                                Link {
                                    to: Route::BootcampChapter {
                                        chapter: prev_ch,
                                        q: String::new(),
                                    },
                                    class: "bootcamp-footer-btn bootcamp-footer-prev",
                                    span { class: "bootcamp-footer-dir", "← Previous Module" }
                                    span { class: "bootcamp-footer-name", "{prev_ch.meta().number} · {prev_ch.meta().short_title}" }
                                }
                            } else {
                                div { class: "bootcamp-footer-spacer" }
                            }
                            if let Some(next_ch) = chapter.next() {
                                Link {
                                    to: Route::BootcampChapter {
                                        chapter: next_ch,
                                        q: String::new(),
                                    },
                                    class: "bootcamp-footer-btn bootcamp-footer-next",
                                    span { class: "bootcamp-footer-dir", "Next Module →" }
                                    span { class: "bootcamp-footer-name", "{next_ch.meta().number} · {next_ch.meta().short_title}" }
                                }
                            }
                        }
                    }
                }
            }

            BootcampDiagramLightbox { state: lightbox_state }
        }
    }
}

// ============================================================================
// RichSpan & WalkthroughBlock Rendering Engine
// ============================================================================

const fn quote_token_css_class(kind: QuoteTokenKind) -> &'static str {
    match kind {
        QuoteTokenKind::Plain => "bootcamp-qt-plain",
        QuoteTokenKind::Condition => "bootcamp-qt-cond",
        QuoteTokenKind::Punctuation => "bootcamp-qt-punct",
        QuoteTokenKind::Cost => "bootcamp-qt-cost",
        QuoteTokenKind::TargetWord => "bootcamp-qt-target",
        QuoteTokenKind::Effect => "bootcamp-qt-eff",
        QuoteTokenKind::Conjunction => "bootcamp-qt-conj",
    }
}

fn leading_closing_punct_len(text: &str) -> usize {
    text.char_indices()
        .take_while(|(_, ch)| matches!(ch, '.' | ',' | ')' | ']' | ';' | ':' | '!' | '?'))
        .map(|(idx, ch)| idx + ch.len_utf8())
        .last()
        .unwrap_or(0)
}

fn is_chip_span(span: &RichSpan) -> bool {
    matches!(
        span,
        RichSpan::Card { .. }
            | RichSpan::LessonLink { .. }
            | RichSpan::Keyword(_)
            | RichSpan::RuleTag(_)
            | RichSpan::Quote(_)
    )
}

#[component]
pub(crate) fn RichSpansView(spans: &'static [RichSpan]) -> Element {
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    rsx! {
        for (idx, span) in spans.iter().enumerate() {
            {
                let trailing_punct: &'static str = if is_chip_span(span) {
                    if let Some(RichSpan::Text(next)) = spans.get(idx + 1) {
                        let n = leading_closing_punct_len(next);
                        if n > 0 { &next[..n] } else { "" }
                    } else {
                        ""
                    }
                } else {
                    ""
                };
                match *span {
                    RichSpan::Text(text) => {
                        let trimmed = if idx > 0 && is_chip_span(&spans[idx - 1]) {
                            let n = leading_closing_punct_len(text);
                            &text[n..]
                        } else {
                            text
                        };
                        if trimmed.is_empty() {
                            rsx! { Fragment { key: "rs-t-{idx}" } }
                        } else {
                            rsx! { Fragment { key: "rs-t-{idx}", "{trimmed}" } }
                        }
                    }
                    RichSpan::Strong(text) => rsx! {
                        strong { key: "rs-s-{idx}", "{text}" }
                    },
                    RichSpan::Keyword(text) => rsx! {
                        span {
                            key: "rs-kw-{idx}",
                            class: if trailing_punct.is_empty() { "bootcamp-inline-card-wrap" } else { "bootcamp-inline-card-wrap has-punct" },
                            span { class: "bootcamp-inline-keyword", "{text}" }
                            if !trailing_punct.is_empty() {
                                span { class: "bootcamp-inline-card-punct", "{trailing_punct}" }
                            }
                        }
                    },
                    RichSpan::RuleTag(text) => rsx! {
                        span {
                            key: "rs-tag-{idx}",
                            class: if trailing_punct.is_empty() { "bootcamp-inline-card-wrap" } else { "bootcamp-inline-card-wrap has-punct" },
                            span { class: "bootcamp-inline-rule-tag", "{text}" }
                            if !trailing_punct.is_empty() {
                                span { class: "bootcamp-inline-card-punct", "{trailing_punct}" }
                            }
                        }
                    },
                    RichSpan::Card { name, card_id } => rsx! {
                        span {
                            key: "rs-card-{idx}-{card_id}",
                            class: if trailing_punct.is_empty() { "bootcamp-inline-card-wrap" } else { "bootcamp-inline-card-wrap has-punct" },
                            onmouseenter: move |evt| {
                                if !crate::bridge::is_coarse_touch_environment() {
                                    if let Some(sig) = hovered_card {
                                        let coords = evt.client_coordinates();
                                        show_hover_card_signal(sig, card_id, coords.x, coords.y);
                                    }
                                }
                            },
                            onmouseleave: move |_| {
                                if let Some(sig) = hovered_card {
                                    clear_hover_card_signal(sig);
                                }
                            },
                            Link {
                                to: Route::Card {
                                    card_id,
                                    q: String::new(),
                                },
                                class: "bootcamp-inline-card-mention",
                                "data-card-id": "{card_id}",
                                "data-hover-card-id": "{card_id}",
                                onclick: move |_| {
                                    if let Some(sig) = hovered_card {
                                        clear_hover_card_signal(sig);
                                    }
                                },
                                "{name}"
                            }
                            if !trailing_punct.is_empty() {
                                span { class: "bootcamp-inline-card-punct", "{trailing_punct}" }
                            }
                        }
                    },
                    RichSpan::Quote(tokens) => {
                        let is_short_quote =
                            tokens.iter().map(|tok| tok.text.len()).sum::<usize>() <= 24;
                        let quote_cls = if is_short_quote {
                            "bootcamp-card-quote is-short-quote"
                        } else {
                            "bootcamp-card-quote"
                        };
                        rsx! {
                            span {
                                key: "rs-q-{idx}",
                                class: if trailing_punct.is_empty() { "bootcamp-inline-card-wrap" } else { "bootcamp-inline-card-wrap has-punct" },
                                span { class: "{quote_cls}",
                                    for (t_idx, tok) in tokens.iter().enumerate() {
                                        if t_idx > 0
                                            && tok.kind == QuoteTokenKind::Punctuation
                                            && tokens[t_idx - 1].kind != QuoteTokenKind::Punctuation
                                        {
                                            Fragment { key: "rs-qt-skip-{idx}-{t_idx}" }
                                        } else if let Some(next_tok) = tokens.get(t_idx + 1).filter(|n| {
                                            n.kind == QuoteTokenKind::Punctuation
                                                && tok.kind != QuoteTokenKind::Punctuation
                                        }) {
                                            if let Some((head, tail)) = tok.text.rsplit_once(' ') {
                                                Fragment { key: "rs-qt-g-{idx}-{t_idx}",
                                                    span {
                                                        class: "{quote_token_css_class(tok.kind)}",
                                                        "{head} "
                                                    }
                                                    span { class: "bootcamp-qt-glue",
                                                        span {
                                                            class: "{quote_token_css_class(tok.kind)}",
                                                            "{tail}"
                                                        }
                                                        span {
                                                            class: "bootcamp-qt-punct",
                                                            "{next_tok.text}"
                                                        }
                                                    }
                                                }
                                            } else {
                                                span {
                                                    key: "rs-qt-g-{idx}-{t_idx}",
                                                    class: "bootcamp-qt-glue",
                                                    span {
                                                        class: "{quote_token_css_class(tok.kind)}",
                                                        "{tok.text}"
                                                    }
                                                    span {
                                                        class: "bootcamp-qt-punct",
                                                        "{next_tok.text}"
                                                    }
                                                }
                                            }
                                        } else {
                                            span {
                                                key: "rs-qt-{idx}-{t_idx}",
                                                class: "{quote_token_css_class(tok.kind)}",
                                                "{tok.text}"
                                            }
                                        }
                                    }
                                }
                                if !trailing_punct.is_empty() {
                                    span { class: "bootcamp-inline-card-punct", "\u{2060}{trailing_punct}" }
                                }
                            }
                        }
                    }
                    RichSpan::LessonLink {
                        label,
                        chapter,
                        lesson,
                    } => rsx! {
                        span {
                            key: "rs-ll-{idx}-{lesson}",
                            class: if trailing_punct.is_empty() { "bootcamp-inline-card-wrap" } else { "bootcamp-inline-card-wrap has-punct" },
                            Link {
                                to: Route::BootcampLesson {
                                    chapter,
                                    lesson: lesson.to_string(),
                                    q: String::new(),
                                },
                                class: "bootcamp-inline-lesson-link",
                                onclick: move |_| {
                                    scroll_to_lesson_anchor();
                                },
                                "{label}"
                            }
                            if !trailing_punct.is_empty() {
                                span { class: "bootcamp-inline-card-punct", "{trailing_punct}" }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn StructuredListItemsView(
    items: &'static [StructuredListItem],
    key_prefix: &'static str,
    block_idx: usize,
) -> Element {
    rsx! {
        for (i_idx, item) in items.iter().enumerate() {
            li { key: "{key_prefix}-{block_idx}-{i_idx}", class: "bootcamp-struct-item",
                if let Some(badge) = item.badge {
                    span { class: "bootcamp-struct-badge", "{badge}" }
                }
                div { class: "bootcamp-struct-content",
                    if !item.lead.is_empty() {
                        strong { class: "bootcamp-struct-lead", "{item.lead}" }
                        " "
                    }
                    RichSpansView { spans: item.body }
                }
            }
        }
    }
}

#[component]
fn WalkthroughBlocksView(slug: &'static str, blocks: &'static [WalkthroughBlock]) -> Element {
    rsx! {
        for (b_idx, block) in blocks.iter().enumerate() {
            match *block {
                WalkthroughBlock::Paragraph(spans) => rsx! {
                    p { key: "wb-p-{slug}-{b_idx}",
                        RichSpansView { spans }
                    }
                },
                WalkthroughBlock::StepList(items) => rsx! {
                    ol { key: "wb-step-{slug}-{b_idx}", class: "bootcamp-step-list",
                        StructuredListItemsView {
                            items,
                            key_prefix: slug,
                            block_idx: b_idx,
                        }
                    }
                },
                WalkthroughBlock::BulletList(items) => rsx! {
                    ul { key: "wb-bullet-{slug}-{b_idx}", class: "bootcamp-bullet-list",
                        StructuredListItemsView {
                            items,
                            key_prefix: slug,
                            block_idx: b_idx,
                        }
                    }
                },
                WalkthroughBlock::LadderList(items) => rsx! {
                    ol { key: "wb-ladder-{slug}-{b_idx}", class: "bootcamp-ladder-list",
                        StructuredListItemsView {
                            items,
                            key_prefix: slug,
                            block_idx: b_idx,
                        }
                    }
                },
            }
        }
    }
}

// ============================================================================
// Reusable Single-Concept Lesson Components
// ============================================================================

#[component]
fn BootcampSvgFigure(src: &'static str, alt: &'static str, width: u32, height: u32) -> Element {
    let lightbox = try_use_context::<Signal<Option<BootcampLightboxState>>>();
    let open_lightbox = move |_| {
        if let Some(mut lb) = lightbox {
            lb.set(Some(BootcampLightboxState {
                src,
                alt,
                width,
                height,
            }));
        }
    };

    rsx! {
        figure { class: "bootcamp-figure",
            div {
                class: "bootcamp-figure-stage",
                onclick: open_lightbox,
                img {
                    src,
                    alt,
                    width: "{width}",
                    height: "{height}",
                    decoding: "async",
                }
            }
            div { class: "bootcamp-figure-bar",
                span {
                    class: "bootcamp-figure-pan-hint",
                    "aria-hidden": "true",
                    "Tap diagram for fullscreen zoom ⤢"
                }
                button {
                    r#type: "button",
                    class: "bootcamp-figure-expand-btn",
                    aria_label: "Expand diagram full size",
                    onclick: open_lightbox,
                    "Expand Diagram ⤢"
                }
            }
        }
    }
}

#[component]
fn BootcampDiagramLightbox(mut state: Signal<Option<BootcampLightboxState>>) -> Element {
    let active = state();
    let mut full_size = use_signal(is_narrow_viewport);
    let mut last_src = use_signal(|| "");

    use_effect(move || {
        if let Some(item) = state() {
            if *last_src.peek() != item.src {
                last_src.set(item.src);
                full_size.set(is_narrow_viewport());
            }
            focus_element_by_id("bootcamp-diagram-lightbox");
        } else if !last_src.peek().is_empty() {
            last_src.set("");
        }
    });

    let Some(item) = active else {
        return rsx! {};
    };
    let is_zoomed = full_size();
    let canvas_cls = if is_zoomed {
        "bootcamp-lightbox-canvas is-zoomed"
    } else {
        "bootcamp-lightbox-canvas"
    };
    let zoom_btn_cls = if is_zoomed {
        "bootcamp-lightbox-zoom-btn active"
    } else {
        "bootcamp-lightbox-zoom-btn"
    };
    let zoom_label = if is_zoomed {
        "Fit to Width ⊡"
    } else {
        "Full Size (100%) 🔍"
    };
    let hint_text = if is_zoomed {
        "Scroll or pan to inspect at full 1:1 detail"
    } else {
        "Fitted to screen — tap Full Size (100%) to inspect 1:1 detail"
    };

    rsx! {
        div {
            id: "bootcamp-diagram-lightbox",
            class: "bootcamp-lightbox-backdrop",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Expanded diagram view",
            tabindex: "-1",
            onmounted: move |_| {
                focus_element_by_id("bootcamp-diagram-lightbox");
            },
            onclick: move |_| {
                full_size.set(false);
                state.set(None);
            },
            onkeydown: move |evt| {
                if evt.key() == Key::Escape {
                    evt.prevent_default();
                    evt.stop_propagation();
                    full_size.set(false);
                    state.set(None);
                }
            },
            div {
                class: "bootcamp-lightbox-dialog",
                onclick: move |evt| evt.stop_propagation(),
                div { class: "bootcamp-lightbox-header",
                    span { class: "bootcamp-lightbox-hint", "{hint_text}" }
                    div { class: "bootcamp-lightbox-actions",
                        button {
                            id: "bootcamp-lightbox-zoom",
                            r#type: "button",
                            class: "{zoom_btn_cls}",
                            "aria-pressed": "{is_zoomed}",
                            onclick: move |_| full_size.set(!full_size()),
                            "{zoom_label}"
                        }
                        button {
                            id: "bootcamp-lightbox-close",
                            r#type: "button",
                            class: "bootcamp-lightbox-close",
                            aria_label: "Close expanded diagram",
                            onclick: move |_| {
                                full_size.set(false);
                                state.set(None);
                            },
                            "Close ✕"
                        }
                    }
                }
                div { class: "{canvas_cls}",
                    img {
                        src: item.src,
                        alt: item.alt,
                        width: "{item.width}",
                        height: "{item.height}",
                        decoding: "async",
                    }
                }
                p { class: "bootcamp-lightbox-caption", "{item.alt}" }
            }
        }
    }
}

#[component]
fn LessonNarrativeColumn(
    lesson: BootcampLessonMeta,
    #[props(default)] narrative_extra: Option<Element>,
) -> Element {
    rsx! {
        div { class: "bootcamp-lesson-narrative-col",
            div { class: "bootcamp-lesson-narrative",
                div { class: "bootcamp-section-head",
                    span { class: "bootcamp-sec-badge", "LESSON {lesson.code}" }
                    h3 { class: "bootcamp-section-title", "{lesson.title}" }
                }

                div { class: "bootcamp-why-box",
                    span { class: "bootcamp-why-label", "Why This Matters in a Real Duel" }
                    p {
                        RichSpansView { spans: lesson.why_it_matters }
                    }
                }

                div { class: "bootcamp-walkthrough",
                    WalkthroughBlocksView {
                        slug: lesson.slug,
                        blocks: lesson.walkthrough,
                    }
                }

                if let Some(extra) = narrative_extra {
                    {extra}
                }
            }

            div { class: "bootcamp-lesson-guardrails",
                div { class: "bootcamp-mistake-callout",
                    span { class: "bootcamp-mistake-label", "Common Pitfall" }
                    p {
                        RichSpansView { spans: lesson.common_mistake }
                    }
                }

                div { class: "bootcamp-takeaway-bar",
                    span { class: "bootcamp-takeaway-label", "Golden Takeaway" }
                    p {
                        RichSpansView { spans: lesson.golden_takeaway }
                    }
                }
            }
        }
    }
}

#[component]
fn LessonPaginationFooter(
    chapter: BootcampChapterKey,
    lessons: &'static [BootcampLessonMeta],
    lesson_idx: usize,
    show_all: bool,
) -> Element {
    if show_all {
        return rsx! {};
    }
    let prev_lesson = lesson_idx.checked_sub(1).and_then(|i| lessons.get(i));
    let next_lesson = lessons.get(lesson_idx + 1);

    rsx! {
        nav { class: "bootcamp-lesson-nav", aria_label: "Lesson pagination",
            if let Some(prev) = prev_lesson {
                Link {
                    to: Route::BootcampLesson {
                        chapter,
                        lesson: prev.slug.to_string(),
                        q: String::new(),
                    },
                    class: "bootcamp-lesson-nav-btn",
                    onclick: move |_| {
                        scroll_to_lesson_anchor();
                    },
                    "← Previous: {prev.code} {prev.short_title}"
                }
            } else if let Some(prev_ch) = chapter.prev() {
                Link {
                    to: Route::BootcampChapter {
                        chapter: prev_ch,
                        q: String::new(),
                    },
                    class: "bootcamp-lesson-nav-btn",
                    "← Previous Module: {prev_ch.meta().short_title}"
                }
            } else {
                span {}
            }

            if let Some(next) = next_lesson {
                Link {
                    to: Route::BootcampLesson {
                        chapter,
                        lesson: next.slug.to_string(),
                        q: String::new(),
                    },
                    class: "bootcamp-lesson-nav-btn primary",
                    onclick: move |_| {
                        scroll_to_lesson_anchor();
                    },
                    "Next Lesson: {next.code} {next.short_title} →"
                }
            } else if let Some(next_ch) = chapter.next() {
                Link {
                    to: Route::BootcampChapter {
                        chapter: next_ch,
                        q: String::new(),
                    },
                    class: "bootcamp-lesson-nav-btn primary",
                    "Next Module: {next_ch.meta().number} · {next_ch.meta().short_title} →"
                }
            }
        }
    }
}

#[component]
fn LessonSplitFrame(
    chapter: BootcampChapterKey,
    lessons: &'static [BootcampLessonMeta],
    lesson_idx: usize,
    show_all: bool,
    primary: Element,
    #[props(default)] narrative_extra: Option<Element>,
    #[props(default)] companion: Option<Element>,
    #[props(default)] bottom_stage: Option<Element>,
) -> Element {
    let lesson = lessons[lesson_idx];
    let split_cls = if companion.is_some() {
        "bootcamp-lesson-split has-companion"
    } else {
        "bootcamp-lesson-split"
    };
    rsx! {
        section {
            class: "bootcamp-lesson",
            id: "bootcamp-lesson-{lesson.slug}",
            "data-lesson-code": "{lesson.code}",
            div { class: "{split_cls}",
                LessonNarrativeColumn { lesson, narrative_extra }
                div { class: "bootcamp-lesson-stage",
                    div { class: "bootcamp-stage-primary",
                        {primary}
                    }
                    if let Some(comp) = companion {
                        div { class: "bootcamp-stage-companion",
                            {comp}
                        }
                    }
                }
            }
            if let Some(bottom) = bottom_stage {
                div { class: "bootcamp-lesson-bottom-stage",
                    {bottom}
                }
            }
            LessonPaginationFooter {
                chapter,
                lessons,
                lesson_idx,
                show_all,
            }
        }
    }
}

#[component]
fn LessonDualBandFrame(
    chapter: BootcampChapterKey,
    lessons: &'static [BootcampLessonMeta],
    lesson_idx: usize,
    show_all: bool,
    band1_heading: &'static str,
    band1_prose: &'static [WalkthroughBlock],
    band1_proof: Element,
    band1_visual: Element,
    band2_heading: &'static str,
    band2_prose: &'static [WalkthroughBlock],
    band2_proof: Element,
    band2_visual: Element,
) -> Element {
    let lesson = lessons[lesson_idx];
    rsx! {
        section {
            class: "bootcamp-lesson bootcamp-lesson-dual-band",
            id: "bootcamp-lesson-{lesson.slug}",
            "data-lesson-code": "{lesson.code}",
            div { class: "bootcamp-dual-intro",
                div { class: "bootcamp-section-head",
                    span { class: "bootcamp-sec-badge", "LESSON {lesson.code}" }
                    h3 { class: "bootcamp-section-title", "{lesson.title}" }
                }
                div { class: "bootcamp-why-box",
                    span { class: "bootcamp-why-label", "Why This Matters in a Real Duel" }
                    p {
                        RichSpansView { spans: lesson.why_it_matters }
                    }
                }
            }

            div { class: "bootcamp-concept-bands",
                article {
                    class: "bootcamp-concept-band",
                    "data-concept-band": "names-archetypes-mentions",
                    h2 { class: "bootcamp-band-heading", "{band1_heading}" }
                    div { class: "bootcamp-band-prose",
                        div { class: "bootcamp-walkthrough",
                            WalkthroughBlocksView {
                                slug: lesson.slug,
                                blocks: band1_prose,
                            }
                        }
                    }
                    div { class: "bootcamp-band-visual",
                        {band1_visual}
                    }
                    div { class: "bootcamp-band-proof",
                        {band1_proof}
                    }
                }

                article {
                    class: "bootcamp-concept-band",
                    "data-concept-band": "choose-one-bullets",
                    h2 { class: "bootcamp-band-heading", "{band2_heading}" }
                    div { class: "bootcamp-band-prose",
                        div { class: "bootcamp-walkthrough",
                            WalkthroughBlocksView {
                                slug: lesson.slug,
                                blocks: band2_prose,
                            }
                        }
                    }
                    div { class: "bootcamp-band-visual",
                        {band2_visual}
                    }
                    div { class: "bootcamp-band-proof",
                        {band2_proof}
                    }
                }
            }

            div { class: "bootcamp-lesson-guardrails",
                div { class: "bootcamp-mistake-callout",
                    span { class: "bootcamp-mistake-label", "Common Pitfall" }
                    p {
                        RichSpansView { spans: lesson.common_mistake }
                    }
                }
                div { class: "bootcamp-takeaway-bar",
                    span { class: "bootcamp-takeaway-label", "Golden Takeaway" }
                    p {
                        RichSpansView { spans: lesson.golden_takeaway }
                    }
                }
            }

            LessonPaginationFooter {
                chapter,
                lessons,
                lesson_idx,
                show_all,
            }
        }
    }
}

#[component]
fn LessonFullFrame(
    chapter: BootcampChapterKey,
    lessons: &'static [BootcampLessonMeta],
    lesson_idx: usize,
    show_all: bool,
    children: Element,
) -> Element {
    let lesson = lessons[lesson_idx];
    rsx! {
        section {
            class: "bootcamp-lesson",
            id: "bootcamp-lesson-{lesson.slug}",
            "data-lesson-code": "{lesson.code}",
            div { class: "bootcamp-lesson-full",
                div { class: "bootcamp-section-head",
                    span { class: "bootcamp-sec-badge", "LESSON {lesson.code}" }
                    h3 { class: "bootcamp-section-title", "{lesson.title}" }
                }
                div { class: "bootcamp-lesson-full-intro",
                    div { class: "bootcamp-lesson-narrative",
                        div { class: "bootcamp-why-box",
                            span { class: "bootcamp-why-label", "Why This Matters in a Real Duel" }
                            p {
                                RichSpansView { spans: lesson.why_it_matters }
                            }
                        }
                        div { class: "bootcamp-walkthrough",
                            WalkthroughBlocksView {
                                slug: lesson.slug,
                                blocks: lesson.walkthrough,
                            }
                        }
                    }
                    div { class: "bootcamp-lesson-full-side",
                        div { class: "bootcamp-mistake-callout",
                            span { class: "bootcamp-mistake-label", "Common Pitfall" }
                            p {
                                RichSpansView { spans: lesson.common_mistake }
                            }
                        }
                        div { class: "bootcamp-takeaway-bar",
                            span { class: "bootcamp-takeaway-label", "Golden Takeaway" }
                            p {
                                RichSpansView { spans: lesson.golden_takeaway }
                            }
                        }
                    }
                }
                {children}
            }
            LessonPaginationFooter {
                chapter,
                lessons,
                lesson_idx,
                show_all,
            }
        }
    }
}

#[component]
fn ProofCardStrip(entries: &'static [ProofCardEntry], prefix: &'static str) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();

    rsx! {
        div { class: "bootcamp-proof-strip",
            for proof in entries.iter() {
                if let Some(card) = idx_rc.get_card(proof.card_id) {
                    {
                        let summary = CardSummary::from(card);
                        rsx! {
                            div { key: "{prefix}-{proof.card_id}", class: "bootcamp-proof-item",
                                div { class: "bootcamp-proof-caption",
                                    span { class: "bootcamp-proof-tag", "{proof.label}" }
                                    p { "{proof.takeaway}" }
                                }
                                CardTileView {
                                    card: summary,
                                    variant: CardTileVariant::RequirementPill,
                                    load_artwork: true,
                                    to: Route::Card {
                                        card_id: proof.card_id,
                                        q: String::new(),
                                    },
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// Module 01: Card Anatomy & Card Punctuation (8 Single-Concept Lessons)
// ============================================================================

#[derive(Clone)]
struct CompiledAnatomyCard {
    card: CardData,
    document: Rc<CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    art_url: Option<String>,
    frame_slug: &'static str,
}

impl PartialEq for CompiledAnatomyCard {
    fn eq(&self, other: &Self) -> bool {
        self.card.id == other.card.id
    }
}

#[component]
fn CardAnatomyShowcase(
    widget_id: &'static str,
    card_id: u32,
    landmarks: &'static [AnatomyLandmark],
    default_idx: usize,
    svg_id_prefix: &'static str,
    list_aria_label: &'static str,
) -> Element {
    let ctx = use_context::<AppContext>();
    let mut active_landmark = use_signal(|| default_idx);
    let mut tracked_card_id = use_signal(|| card_id);
    if *tracked_card_id.peek() != card_id {
        tracked_card_id.set(card_id);
        active_landmark.set(default_idx);
    }

    let active_step_idx = use_signal(|| None::<usize>);
    let active_step_range = use_signal(|| (0usize, 0usize));
    let active_conjunction = use_signal(|| None::<ConjunctionKind>);
    let active_query = use_signal(|| None::<ActiveRequirementQuery>);

    let card_index_sig = ctx.card_index;
    let compiled = use_memo(move || {
        let cur_card_id = tracked_card_id();
        let idx_rc = card_index_sig.read();
        let card = idx_rc.get_card(cur_card_id)?.clone();
        let doc = Rc::new(ygo_psct_core::compile_card(&card, Some(&idx_rc)));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let art_url = resolve_card_art_url_from_ptr(card.id, card.art);
        let (_, frame_slug) = describe_frame_tag_and_slug(card.card_type.bits());
        Some(CompiledAnatomyCard {
            card,
            document: doc,
            visual_steps,
            art_url,
            frame_slug,
        })
    });

    let cur_idx = active_landmark().min(landmarks.len().saturating_sub(1));
    let cur = landmarks[cur_idx];
    let compiled_guard = compiled.read();

    rsx! {
        div { class: "bootcamp-widget bootcamp-anatomy-showcase", id: "{widget_id}",
            if let Some(data) = compiled_guard.as_ref() {
                div { class: "bootcamp-anatomy-grid",
                    div {
                        class: "bootcamp-anatomy-card-col svg-card-stage",
                        "data-frame-theme": "{data.frame_slug}",
                        div { class: "bootcamp-anatomy-card-wrap",
                            CardSvgView {
                                card: data.card.clone(),
                                document: Rc::clone(&data.document),
                                visual_steps: Rc::clone(&data.visual_steps),
                                art_url: data.art_url.clone(),
                                active_step_idx,
                                active_step_range,
                                active_conjunction,
                                active_query,
                                svg_id_prefix,
                                on_toggle_link_marker: move |_: LinkMarkers| {},
                            }
                            svg {
                                class: "bootcamp-anatomy-overlay",
                                view_box: "0 0 813 1185",
                                role: "group",
                                "aria-label": "Interactive card anatomy landmarks",
                                rect {
                                    x: "{cur.x}",
                                    y: "{cur.y}",
                                    width: "{cur.w}",
                                    height: "{cur.h}",
                                    rx: "14",
                                    fill: "rgba(99, 102, 241, 0.16)",
                                    stroke: "#6366f1",
                                    stroke_width: "7",
                                }
                                if let Some((sx, sy, sw, sh)) = cur.secondary_rect {
                                    rect {
                                        x: "{sx}",
                                        y: "{sy}",
                                        width: "{sw}",
                                        height: "{sh}",
                                        rx: "14",
                                        fill: "rgba(99, 102, 241, 0.16)",
                                        stroke: "#6366f1",
                                        stroke_width: "7",
                                    }
                                }
                                for (idx, lm) in landmarks.iter().enumerate() {
                                    {
                                        let is_sel = idx == cur_idx;
                                        let pin_fill = if is_sel { "#6366f1" } else { "#0f172a" };
                                        let pin_stroke = if is_sel { "#e0e7ff" } else { "#94a3b8" };
                                        let pin_text = if is_sel { "#ffffff" } else { "#e2e8f0" };
                                        rsx! {
                                            g {
                                                key: "{svg_id_prefix}pin-{lm.number}",
                                                class: if is_sel { "bootcamp-anatomy-pin active" } else { "bootcamp-anatomy-pin" },
                                                onclick: move |_| active_landmark.set(idx),
                                                circle {
                                                    cx: "{lm.pin_x}",
                                                    cy: "{lm.pin_y}",
                                                    r: "20",
                                                    fill: "{pin_fill}",
                                                    stroke: "{pin_stroke}",
                                                    stroke_width: "4",
                                                }
                                                text {
                                                    x: "{lm.pin_x}",
                                                    y: "{lm.pin_y + 7}",
                                                    text_anchor: "middle",
                                                    fill: "{pin_text}",
                                                    font_family: "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
                                                    font_size: "21",
                                                    font_weight: "800",
                                                    "{lm.number}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    div { class: "bootcamp-anatomy-list", role: "list", aria_label: "{list_aria_label}",
                        for (idx, lm) in landmarks.iter().enumerate() {
                            {
                                let is_sel = idx == cur_idx;
                                let row_cls = if is_sel {
                                    "bootcamp-anatomy-row active"
                                } else {
                                    "bootcamp-anatomy-row"
                                };
                                rsx! {
                                    button {
                                        key: "{svg_id_prefix}row-{lm.number}",
                                        r#type: "button",
                                        class: "{row_cls}",
                                        "aria-pressed": "{is_sel}",
                                        onclick: move |_| active_landmark.set(idx),
                                        span { class: "bootcamp-anatomy-num", "{lm.number}" }
                                        span { class: "bootcamp-anatomy-copy",
                                            strong { "{lm.label}" }
                                            span { "{lm.description}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "bootcamp-widget-footer",
                    Link {
                        to: Route::Card {
                            card_id,
                            q: String::new(),
                        },
                        class: "bootcamp-open-workspace-link",
                        "Inspect {data.card.name} in Card Workspace →"
                    }
                }
            }
        }
    }
}

#[component]
fn SpellTrapAnatomyShowcase() -> Element {
    let mut selected_tab = use_signal(|| 0usize);
    let active_idx = selected_tab().min(SPELL_TRAP_ANATOMY_TABS.len() - 1);
    let cur_tab = SPELL_TRAP_ANATOMY_TABS[active_idx];
    let showcase_cls = if active_idx < 6 {
        "bootcamp-spell-trap-showcase is-spell-active"
    } else {
        "bootcamp-spell-trap-showcase is-trap-active"
    };

    rsx! {
        div { class: "{showcase_cls}",
            div {
                class: "bootcamp-widget-tabs bootcamp-st-tab-drawer",
                role: "tablist",
                aria_label: "Spell and Trap Card frame examples",
                div { class: "bootcamp-st-tab-group is-spell-group", role: "presentation",
                    for (i, tab) in SPELL_TRAP_ANATOMY_TABS[..6].iter().enumerate() {
                        {
                            let is_sel = active_idx == i;
                            let btn_cls = if is_sel {
                                "bootcamp-tab-pill is-spell active"
                            } else {
                                "bootcamp-tab-pill is-spell"
                            };
                            rsx! {
                                button {
                                    key: "st-anatomy-tab-{tab.card_id}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_sel}",
                                    class: "{btn_cls}",
                                    onclick: move |_| selected_tab.set(i),
                                    "{tab.tab_label}"
                                }
                            }
                        }
                    }
                }
                div { class: "bootcamp-st-tab-group is-trap-group", role: "presentation",
                    for (offset, tab) in SPELL_TRAP_ANATOMY_TABS[6..].iter().enumerate() {
                        {
                            let i = 6 + offset;
                            let is_sel = active_idx == i;
                            let btn_cls = if is_sel {
                                "bootcamp-tab-pill is-trap active"
                            } else {
                                "bootcamp-tab-pill is-trap"
                            };
                            rsx! {
                                button {
                                    key: "st-anatomy-tab-{tab.card_id}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_sel}",
                                    class: "{btn_cls}",
                                    onclick: move |_| selected_tab.set(i),
                                    "{tab.tab_label}"
                                }
                            }
                        }
                    }
                }
            }
            CardAnatomyShowcase {
                key: "anatomy-st-{cur_tab.card_id}",
                widget_id: "bootcamp-spell-anatomy",
                card_id: cur_tab.card_id,
                landmarks: cur_tab.landmarks,
                default_idx: cur_tab.default_idx,
                svg_id_prefix: cur_tab.svg_id_prefix,
                list_aria_label: cur_tab.list_aria_label,
            }
        }
    }
}

#[component]
fn ModuleAnatomyView(
    current_lesson_idx: usize,
    show_all: bool,
    active_show_all_board: Signal<Option<&'static str>>,
) -> Element {
    let cur_idx = current_lesson_idx.min(MODULE1_LESSONS.len() - 1);
    let visible = |i: usize| show_all || cur_idx == i;

    rsx! {
        // Lesson 1.1 — Reading a Basic Monster Card
        if visible(0) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 0,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-monster-{ANATOMY_MONSTER_CARD_ID}",
                        widget_id: "bootcamp-monster-anatomy",
                        card_id: ANATOMY_MONSTER_CARD_ID,
                        landmarks: &ANATOMY_LANDMARKS,
                        default_idx: 0,
                        svg_id_prefix: "anatomy-mon-",
                        list_aria_label: "7 Monster Card Landmarks",
                    }
                    div { class: "bootcamp-subblock",
                        h4 { class: "bootcamp-subblock-title", "2 Main Deck Monster Frames" }
                        div { class: "bootcamp-frames-grid",
                            for frame in CORE_MAIN_DECK_FRAMES[..2].iter() {
                                div {
                                    key: "core-mon-{frame.slug}",
                                    class: "bootcamp-frame-chip",
                                    div { class: "bootcamp-frame-top",
                                        span { class: "bootcamp-frame-name-group",
                                            span { class: "bootcamp-frame-swatch frame-swatch-{frame.slug}", aria_hidden: "true" }
                                            strong { "{frame.name}" }
                                        }
                                        span { class: "bootcamp-frame-deck", "{frame.deck}" }
                                    }
                                    span { class: "bootcamp-frame-note", "{frame.note}" }
                                }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 1.2 — Spells, Traps & Property Icons
        if visible(1) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 1,
                show_all,
                primary: rsx! {
                    SpellTrapAnatomyShowcase {}
                    div { class: "bootcamp-subblock",
                        h4 { class: "bootcamp-subblock-title", "2 Spell & Trap Card Frames" }
                        div { class: "bootcamp-frames-grid",
                            for frame in CORE_MAIN_DECK_FRAMES[2..].iter() {
                                div {
                                    key: "core-st-{frame.slug}",
                                    class: "bootcamp-frame-chip",
                                    div { class: "bootcamp-frame-top",
                                        span { class: "bootcamp-frame-name-group",
                                            span { class: "bootcamp-frame-swatch frame-swatch-{frame.slug}", aria_hidden: "true" }
                                            strong { "{frame.name}" }
                                        }
                                        span { class: "bootcamp-frame-deck", "{frame.deck}" }
                                    }
                                    span { class: "bootcamp-frame-note", "{frame.note}" }
                                }
                            }
                        }
                    }
                    SpellTrapTimingDiagram {}
                },
                narrative_extra: rsx! {
                    div { class: "bootcamp-subblock",
                        h4 { class: "bootcamp-subblock-title", "6 Spell & Trap Property Icons" }
                        div { class: "bootcamp-icons-grid",
                            for icon in PROPERTY_ICONS.iter() {
                                div {
                                    key: "prop-icon-{icon.name}",
                                    class: "bootcamp-icon-card",
                                    img {
                                        src: "{icon.icon_url}",
                                        alt: "{icon.name} icon",
                                        width: "28",
                                        height: "28",
                                        decoding: "async",
                                        class: "bootcamp-s10-icon",
                                    }
                                    div { class: "bootcamp-icon-body",
                                        div { class: "bootcamp-icon-head",
                                            strong { "{icon.name}" }
                                            span { class: "bootcamp-speed-pill", "{icon.speed}" }
                                        }
                                        p { class: "bootcamp-icon-note", "{icon.note}" }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 1.3 — Card Punctuation: The Condition (:)
        if visible(2) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 2,
                show_all,
                primary: rsx! {
                    PunctuationLegendStrip {}
                    EffectFormulaDiagram {}
                    ProofCardStrip { entries: &MODULE1_COND_PROOFS, prefix: "m1-cond" }
                },
            }
        }

        // Lesson 1.4 — Cost & Target: Before the Semicolon (;)
        if visible(3) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 3,
                show_all,
                primary: rsx! {
                    PunctuationLegendStrip {}
                    SemicolonTimelineDiagram {}
                    ProofCardStrip { entries: &MODULE1_COST_PROOFS, prefix: "m1-cost" }
                },
            }
        }

        // Lesson 1.5 — Resolution: Cost Send vs. Effect Send
        if visible(4) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 4,
                show_all,
                primary: rsx! {
                    PunctuationLegendStrip {}
                    CostSendVsEffectSendDiagram {}
                    ProofCardStrip { entries: &MODULE1_PROOF_CARDS, prefix: "m1-res" }
                },
                bottom_stage: rsx! {
                    InlineBoardDemo {
                        widget_id: "inline-board-1-5",
                        title: "Live Duel Board: Cost Send (;) vs. Effect Send",
                        scenarios: &INLINE_BOARD_COST_VS_EFFECT,
                        show_all,
                        active_show_all_board,
                    }
                },
            }
        }

        // Lesson 1.6 — Targeting vs. Non-Targeting
        if visible(5) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 5,
                show_all,
                primary: rsx! {
                    PunctuationLegendStrip {}
                    TargetingCompareDiagram {}
                    ProofCardStrip { entries: &MODULE1_TARGETING_PROOFS, prefix: "m1-target" }
                },
                bottom_stage: rsx! {
                    InlineBoardDemo {
                        widget_id: "inline-board-1-6",
                        title: "Live Duel Board: Targeting (;) vs. Non-Targeting",
                        scenarios: &INLINE_BOARD_TARGETING,
                        show_all,
                        active_show_all_board,
                    }
                },
            }
        }

        // Lesson 1.7 — Does It Start a Chain? (The : / ; Test)
        if visible(6) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 6,
                show_all,
                primary: rsx! {
                    ChainLitmusDiagram {}
                    ProofCardStrip { entries: &MODULE1_LITMUS_PROOFS, prefix: "m1-litmus" }
                },
            }
        }

        // Lesson 1.8 — Monster Effect Types & Mandatory vs. Optional
        if visible(7) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 7,
                show_all,
                primary: rsx! {
                    MonsterEffectTypesDiagram {}
                    ProofCardStrip { entries: &MODULE1_EFFECT_TYPES_PROOFS, prefix: "m1-eff-types" }
                },
            }
        }

        // Lesson 1.9 — Quoted Names, Archetypes & Choose-One Bullets (Physically Separate Dual Concept Bands)
        if visible(8) {
            LessonDualBandFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 8,
                show_all,
                band1_heading: "Quoted Names, Archetypes & Mentions",
                band1_prose: &MODULE1_LESSONS[8].walkthrough[0..1],
                band1_proof: rsx! {
                    ProofCardStrip { entries: &MODULE1_SYNTAX_PROOFS[0..1], prefix: "m1-syntax-names" }
                },
                band1_visual: rsx! {
                    QuotedNamesBulletsDiagram { band: QuotedNamesBulletsBand::Names }
                },
                band2_heading: "Bullet Lists (●) & Numbered Effects (① ②)",
                band2_prose: &MODULE1_LESSONS[8].walkthrough[1..2],
                band2_proof: rsx! {
                    ProofCardStrip { entries: &MODULE1_SYNTAX_PROOFS[1..2], prefix: "m1-syntax-bullets" }
                },
                band2_visual: rsx! {
                    QuotedNamesBulletsDiagram { band: QuotedNamesBulletsBand::Bullets }
                },
            }
        }

        // Lesson 1.10 — Interactive Card-Reading Lab (Desktop Side-by-Side Split)
        if visible(9) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Anatomy,
                lessons: &MODULE1_LESSONS,
                lesson_idx: 9,
                show_all,
                primary: rsx! {
                    PsctDissectorWidget {}
                },
            }
        }
    }
}

#[derive(Clone)]
struct CompiledDissectorCard {
    card: CardData,
    document: Rc<CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    board_meta: Rc<CachedBoardMeta>,
    art_url: Option<String>,
    frame_slug: &'static str,
}

impl PartialEq for CompiledDissectorCard {
    fn eq(&self, other: &Self) -> bool {
        self.card.id == other.card.id
    }
}

#[component]
fn PsctDissectorWidget() -> Element {
    let ctx = use_context::<AppContext>();
    let mut selected_idx = use_signal(|| 0usize);
    let mut active_step_idx = use_signal(|| None::<usize>);
    let mut active_step_range = use_signal(|| (0usize, 0usize));
    let mut active_conjunction = use_signal(|| None::<ConjunctionKind>);
    let mut active_query = use_signal(|| None::<ActiveRequirementQuery>);
    let mut active_effect_span = use_signal(|| None::<Span>);
    let mut branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
    let mut active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
    let board_meta_cache =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<BoardMetaCacheEntry>)));

    let card_index_sig = ctx.card_index;
    let compiled = use_memo(move || {
        let preset = PSCT_DISSECTOR_CARDS[selected_idx()];
        let idx_rc = card_index_sig.read();
        let card = idx_rc.get_card(preset.card_id)?.clone();
        let doc = Rc::new(ygo_psct_core::compile_card(&card, Some(&idx_rc)));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let gist = Rc::new(extract_card_gist(&card, &doc, &visual_steps));
        let link_markers = card
            .card_type
            .contains(CardType::LINK)
            .then(|| LinkMarkers::from_bits_truncate(card.def as u32));
        let board_meta = resolve_or_compute_board_meta_cached(
            &board_meta_cache,
            Some(&doc),
            Some(&gist),
            &visual_steps,
            Some(card.card_type),
            link_markers,
        );
        let art_url = resolve_card_art_url_from_ptr(card.id, card.art);
        let (_, frame_slug) = describe_frame_tag_and_slug(card.card_type.bits());
        Some(CompiledDissectorCard {
            card,
            document: doc,
            visual_steps,
            board_meta,
            art_url,
            frame_slug,
        })
    });

    let preset = PSCT_DISSECTOR_CARDS[selected_idx()];
    let compiled_guard = compiled.read();

    rsx! {
        div { class: "bootcamp-widget bootcamp-dissector bootcamp-tabbed-widget", id: "bootcamp-psct-dissector",
            div { class: "bootcamp-tabbed-shell",
                div { class: "bootcamp-widget-tabs", role: "tablist", aria_label: "Card breakdown example cards",
                    for (i, item) in PSCT_DISSECTOR_CARDS.iter().enumerate() {
                        {
                            let is_sel = selected_idx() == i;
                            let btn_cls = if is_sel {
                                "bootcamp-tab-pill active"
                            } else {
                                "bootcamp-tab-pill"
                            };
                            rsx! {
                                button {
                                    key: "dissect-tab-{item.card_id}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_sel}",
                                    class: "{btn_cls}",
                                    onclick: move |_| {
                                        selected_idx.set(i);
                                        active_step_idx.set(None);
                                        active_step_range.set((0, 0));
                                        active_conjunction.set(None);
                                        active_query.set(None);
                                        active_effect_span.set(None);
                                        branch_step_filter.set(None);
                                        active_passive_bullet.set(None);
                                    },
                                    "{item.tab_label}"
                                }
                            }
                        }
                    }
                }

                div { class: "bootcamp-tabpanel", role: "tabpanel",
                    if let Some(data) = compiled_guard.as_ref() {
                        div { class: "bootcamp-dissector-grid",
                    div {
                        class: "bootcamp-dissector-card-col svg-card-stage",
                        "data-frame-theme": "{data.frame_slug}",
                        div { class: "bootcamp-dissector-card-frame",
                            CardSvgView {
                                card: data.card.clone(),
                                document: Rc::clone(&data.document),
                                visual_steps: Rc::clone(&data.visual_steps),
                                art_url: data.art_url.clone(),
                                active_step_idx,
                                active_step_range,
                                active_conjunction,
                                active_query,
                                active_effect_span: Some(active_effect_span),
                                board_meta: Some(Rc::clone(&data.board_meta)),
                                branch_step_filter: Some(branch_step_filter),
                                active_passive_bullet: Some(active_passive_bullet),
                                svg_id_prefix: "dissect-",
                                on_toggle_link_marker: move |_: LinkMarkers| {},
                            }
                        }
                    }
                    div { class: "bootcamp-dissector-inspector-col",
                        div { class: "bootcamp-dissector-banner",
                            span { class: "bootcamp-dissector-badge", "{preset.concept_badge}" }
                            p { class: "bootcamp-dissector-prompt",
                                RichSpansView { spans: preset.prompt }
                            }
                        }
                        PsctInspectorView {
                            card: data.card.clone(),
                            document: Rc::clone(&data.document),
                            visual_steps: Rc::clone(&data.visual_steps),
                            active_step_idx,
                            active_step_range,
                            active_conjunction,
                            active_query,
                            active_effect_span: Some(active_effect_span),
                            board_meta: Some(Rc::clone(&data.board_meta)),
                            branch_step_filter: Some(branch_step_filter),
                            active_passive_bullet: Some(active_passive_bullet),
                        }
                    }
                }
                        div { class: "bootcamp-widget-footer",
                            Link {
                                to: Route::Card {
                                    card_id: data.card.id,
                                    q: String::new(),
                                },
                                class: "bootcamp-open-workspace-link",
                                "Open Full Card Workspace ({data.card.name}) →"
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// Module 02: Chains, Spell Speed & Timing (5 Single-Concept Lessons)
// ============================================================================

#[component]
fn ConjunctionMiniGlyph(kind: u8) -> Element {
    match kind {
        0 => rsx! {
            // Simultaneous A -> B
            svg { class: "bootcamp-conj-glyph", view_box: "0 0 88 22", width: "88", height: "22", "aria-hidden": "true",
                rect { x: "2", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(56,189,248,0.2)", stroke: "#38bdf8", stroke_width: "1.6" }
                text { x: "11", y: "14.5", text_anchor: "middle", fill: "#e0f2fe", font_size: "10", font_weight: "800", "A" }
                line { class: "ndiag-flow-anim", x1: "23", y1: "11", x2: "61", y2: "11", stroke: "#34d399", stroke_width: "2", stroke_linecap: "round" }
                polyline { points: "57,7 64,11 57,15", fill: "none", stroke: "#34d399", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round" }
                rect { x: "68", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(16,185,129,0.2)", stroke: "#34d399", stroke_width: "1.6" }
                text { x: "77", y: "14.5", text_anchor: "middle", fill: "#d1fae5", font_size: "10", font_weight: "800", "B" }
            }
        },
        1 => rsx! {
            // Sequential A -gap-> B
            svg { class: "bootcamp-conj-glyph", view_box: "0 0 88 22", width: "88", height: "22", "aria-hidden": "true",
                rect { x: "2", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(56,189,248,0.2)", stroke: "#38bdf8", stroke_width: "1.6" }
                text { x: "11", y: "14.5", text_anchor: "middle", fill: "#e0f2fe", font_size: "10", font_weight: "800", "A" }
                line { x1: "23", y1: "11", x2: "36", y2: "11", stroke: "#fbbf24", stroke_width: "2", stroke_dasharray: "3 3" }
                circle { cx: "44", cy: "11", r: "3", fill: "#fbbf24" }
                line { class: "ndiag-flow-anim", x1: "51", y1: "11", x2: "62", y2: "11", stroke: "#fbbf24", stroke_width: "2" }
                polyline { points: "58,7 64,11 58,15", fill: "none", stroke: "#fbbf24", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round" }
                rect { x: "68", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(245,158,11,0.22)", stroke: "#fbbf24", stroke_width: "1.6" }
                text { x: "77", y: "14.5", text_anchor: "middle", fill: "#fef3c7", font_size: "10", font_weight: "800", "B" }
            }
        },
        2 => rsx! {
            // Simultaneous Independent A || B
            svg { class: "bootcamp-conj-glyph", view_box: "0 0 88 22", width: "88", height: "22", "aria-hidden": "true",
                rect { x: "2", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(16,185,129,0.2)", stroke: "#34d399", stroke_width: "1.6" }
                text { x: "11", y: "14.5", text_anchor: "middle", fill: "#d1fae5", font_size: "10", font_weight: "800", "A" }
                line { class: "ndiag-flow-anim", x1: "25", y1: "8", x2: "63", y2: "8", stroke: "#34d399", stroke_width: "1.8" }
                line { class: "ndiag-flow-anim", x1: "25", y1: "14", x2: "63", y2: "14", stroke: "#34d399", stroke_width: "1.8" }
                rect { x: "68", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(16,185,129,0.2)", stroke: "#34d399", stroke_width: "1.6" }
                text { x: "77", y: "14.5", text_anchor: "middle", fill: "#d1fae5", font_size: "10", font_weight: "800", "B" }
            }
        },
        3 => rsx! {
            // Sequential Independent A || -gap-> B
            svg { class: "bootcamp-conj-glyph", view_box: "0 0 88 22", width: "88", height: "22", "aria-hidden": "true",
                rect { x: "2", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(16,185,129,0.2)", stroke: "#34d399", stroke_width: "1.6" }
                text { x: "11", y: "14.5", text_anchor: "middle", fill: "#d1fae5", font_size: "10", font_weight: "800", "A" }
                line { x1: "24", y1: "8", x2: "36", y2: "8", stroke: "#fbbf24", stroke_width: "1.7" }
                line { x1: "24", y1: "14", x2: "36", y2: "14", stroke: "#fbbf24", stroke_width: "1.7" }
                circle { cx: "44", cy: "11", r: "3", fill: "#fbbf24" }
                line { class: "ndiag-flow-anim", x1: "51", y1: "11", x2: "62", y2: "11", stroke: "#fbbf24", stroke_width: "2" }
                polyline { points: "58,7 64,11 58,15", fill: "none", stroke: "#fbbf24", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round" }
                rect { x: "68", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(245,158,11,0.22)", stroke: "#fbbf24", stroke_width: "1.6" }
                text { x: "77", y: "14.5", text_anchor: "middle", fill: "#fef3c7", font_size: "10", font_weight: "800", "B" }
            }
        },
        _ => rsx! {
            // Both Required A && B
            svg { class: "bootcamp-conj-glyph", view_box: "0 0 88 22", width: "88", height: "22", "aria-hidden": "true",
                rect { x: "2", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(56,189,248,0.2)", stroke: "#38bdf8", stroke_width: "1.6" }
                text { x: "11", y: "14.5", text_anchor: "middle", fill: "#e0f2fe", font_size: "10", font_weight: "800", "A" }
                line { class: "ndiag-flow-anim", x1: "24", y1: "11", x2: "64", y2: "11", stroke: "#818cf8", stroke_width: "2" }
                circle { cx: "44", cy: "11", r: "6", fill: "#1e1b4b", stroke: "#818cf8", stroke_width: "1.5" }
                text { x: "44", y: "14", text_anchor: "middle", fill: "#e0e7ff", font_size: "9", font_weight: "800", "&" }
                rect { x: "68", y: "3", width: "18", height: "16", rx: "4", fill: "rgba(56,189,248,0.2)", stroke: "#38bdf8", stroke_width: "1.6" }
                text { x: "77", y: "14.5", text_anchor: "middle", fill: "#e0f2fe", font_size: "10", font_weight: "800", "B" }
            }
        },
    }
}

#[component]
fn ConjunctionMatrixDiagram(mut selected_idx: Signal<usize>) -> Element {
    let cur = selected_idx();
    rsx! {
        div {
            class: "bootcamp-conj-matrix",
            role: "region",
            aria_label: "Interactive 2 by 2 Connecting Phrases chart synced with the Connecting Phrases Lab below",
            div { class: "bootcamp-conj-matrix-head",
                span { class: "bootcamp-conj-matrix-kicker", "HOW CONNECTING PHRASES WORK" }
                span { class: "bootcamp-conj-matrix-sub", "Does B Need A? · Same Time or After?" }
            }
            div { class: "bootcamp-conj-matrix-grid",
                // Column Headers (visible on 2x2 layout >= 520px container)
                div { class: "bootcamp-conj-corner", aria_hidden: "true", "DOES B NEED A? ↓ / WHEN? →" }
                div { class: "bootcamp-conj-col-hdr conj-hdr-safe",
                    span { class: "bootcamp-conj-hdr-badge badge-safe", "SIMULTANEOUS · SAFE" }
                    span { class: "bootcamp-conj-hdr-sub", "A & B happen together — never misses timing" }
                }
                div { class: "bootcamp-conj-col-hdr conj-hdr-warn",
                    span { class: "bootcamp-conj-hdr-badge badge-warn", "SEQUENTIAL · TIMING RISK" }
                    span { class: "bootcamp-conj-hdr-sub",
                        "B happens "
                        strong { "after" }
                        " A — optional "
                        RichSpansView { spans: const { &[quote(const { &[qt_cond("When")] })] } }
                        " on A misses"
                    }
                }

                // Row 1: A Required for B
                div { class: "bootcamp-conj-row-hdr",
                    strong { "A Required for B" }
                    span {
                        "If A fails, B does "
                        strong { "not" }
                        " happen"
                    }
                }
                div {
                    class: if cur == 0 { "bootcamp-conj-cell conj-cell-safe active" } else { "bootcamp-conj-cell conj-cell-safe" },
                    onclick: move |_| selected_idx.set(0),
                    div { class: "bootcamp-conj-cell-tags",
                        span { class: "bootcamp-conj-mobile-axis", "A Required · Same Time" }
                        span { class: "bootcamp-compiler-tag", "Same time · Needs A" }
                        ConjunctionMiniGlyph { kind: 0 }
                    }
                    div { class: "bootcamp-conj-phrases",
                        button {
                            r#type: "button",
                            class: "bootcamp-conj-cell-btn",
                            "aria-pressed": "{cur == 0}",
                            onclick: move |evt| {
                                evt.stop_propagation();
                                selected_idx.set(0);
                            },
                            RichSpansView { spans: const { &[quote(const { &[qt_conj("and if you do")] })] } }
                        }
                    }
                    p {
                        "A must succeed for B to resolve; both happen at the exact same moment (e.g., "
                        RichSpansView { spans: &[RichSpan::Card { name: "Baronne de Fleur", card_id: 84815190 }] }
                        ")."
                    }
                }
                div {
                    class: if cur == 1 { "bootcamp-conj-cell conj-cell-warn active" } else { "bootcamp-conj-cell conj-cell-warn" },
                    onclick: move |_| selected_idx.set(1),
                    div { class: "bootcamp-conj-cell-tags",
                        span { class: "bootcamp-conj-mobile-axis", "A Required · After A" }
                        span { class: "bootcamp-compiler-tag", "After A · Needs A" }
                        ConjunctionMiniGlyph { kind: 1 }
                    }
                    div { class: "bootcamp-conj-phrases",
                        button {
                            r#type: "button",
                            class: "bootcamp-conj-cell-btn",
                            "aria-pressed": "{cur == 1}",
                            onclick: move |evt| {
                                evt.stop_propagation();
                                selected_idx.set(1);
                            },
                            RichSpansView { spans: const { &[quote(const { &[qt_conj("then")] })] } }
                        }
                    }
                    p {
                        "A must succeed, and B happens "
                        strong { "after" }
                        " A — so B is the final event (e.g., "
                        RichSpansView { spans: &[RichSpan::Card { name: "Infinite Impermanence", card_id: 10045474 }] }
                        ")."
                    }
                }

                // Row 2: Independent
                div { class: "bootcamp-conj-row-hdr",
                    strong { "Independent (A + B)" }
                    span { "Even if A fails, still do B" }
                }
                div {
                    class: if cur == 2 { "bootcamp-conj-cell conj-cell-safe active" } else { "bootcamp-conj-cell conj-cell-safe" },
                    onclick: move |_| selected_idx.set(2),
                    div { class: "bootcamp-conj-cell-tags",
                        span { class: "bootcamp-conj-mobile-axis", "Independent · Same Time" }
                        span { class: "bootcamp-compiler-tag", "Same time · Either works" }
                        ConjunctionMiniGlyph { kind: 2 }
                    }
                    div { class: "bootcamp-conj-phrases",
                        button {
                            r#type: "button",
                            class: "bootcamp-conj-cell-btn",
                            "aria-pressed": "{cur == 2}",
                            onclick: move |evt| {
                                evt.stop_propagation();
                                selected_idx.set(2);
                            },
                            RichSpansView { spans: const { &[quote(const { &[qt_conj("also")] })] } }
                        }
                    }
                    p {
                        "Do A and B independently at the exact same moment — neither blocks the other (e.g., "
                        RichSpansView { spans: &[RichSpan::Card { name: "Forbidden Droplet", card_id: 24299458 }] }
                        ")."
                    }
                }
                div {
                    class: if cur == 3 { "bootcamp-conj-cell conj-cell-warn active" } else { "bootcamp-conj-cell conj-cell-warn" },
                    onclick: move |_| selected_idx.set(3),
                    div { class: "bootcamp-conj-cell-tags",
                        span { class: "bootcamp-conj-mobile-axis", "Independent · After A" }
                        span { class: "bootcamp-compiler-tag", "After A · Either works" }
                        ConjunctionMiniGlyph { kind: 3 }
                    }
                    div { class: "bootcamp-conj-phrases",
                        button {
                            r#type: "button",
                            class: "bootcamp-conj-cell-btn",
                            "aria-pressed": "{cur == 3}",
                            onclick: move |evt| {
                                evt.stop_propagation();
                                selected_idx.set(3);
                            },
                            RichSpansView { spans: const { &[quote(const { &[qt_conj("also, after that")] })] } }
                        }
                    }
                    p {
                        "B still happens even if A fails, but strictly "
                        strong { "after" }
                        " A — making B the last event (e.g., "
                        RichSpansView { spans: &[RichSpan::Card { name: "Pot of Duality", card_id: 98645731 }] }
                        ")."
                    }
                }
            }
            div {
                class: if cur == 4 { "bootcamp-conj-and-strip active" } else { "bootcamp-conj-and-strip" },
                onclick: move |_| selected_idx.set(4),
                div { class: "bootcamp-conj-and-head",
                    span { class: "bootcamp-compiler-tag", "Same time · Needs both" }
                    button {
                        r#type: "button",
                        class: "bootcamp-conj-cell-btn",
                        "aria-pressed": "{cur == 4}",
                        onclick: move |evt| {
                            evt.stop_propagation();
                            selected_idx.set(4);
                        },
                        RichSpansView { spans: const { &[quote(const { &[qt_conj("and")] })] } }
                    }
                    ConjunctionMiniGlyph { kind: 4 }
                    span { class: "bootcamp-conj-and-rule", "Both A and B required · Simultaneous (safe)" }
                }
                p {
                    "Both A and B must be legally possible at resolution; if either cannot happen, neither happens (e.g., "
                    RichSpansView { spans: &[RichSpan::Card { name: "Dark Magical Circle", card_id: 47222536 }] }
                    ")."
                }
            }
        }
    }
}

#[component]
fn ModuleChainsView(current_lesson_idx: usize, show_all: bool) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let selected_conj = use_signal(|| 0usize);
    let cur_idx = current_lesson_idx.min(MODULE2_LESSONS.len() - 1);
    let visible = |i: usize| show_all || cur_idx == i;

    rsx! {
        // Lesson 2.1 — What Is a Chain? (Build Up ↑, Resolve Down ↓ — LIFO)
        // Lesson 2.1 — LIFO Chain Simulator (Desktop Side-by-Side Split)
        if visible(0) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 0,
                show_all,
                primary: rsx! {
                    ChainLifoStepper {}
                },
            }
        }

        // Lesson 2.2 — Spell Speeds 1, 2 & 3
        if visible(1) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 1,
                show_all,
                primary: rsx! {
                    SpellSpeedLegalityDiagram {}
                    div { class: "bootcamp-speed-ladder",
                        div { class: "bootcamp-speed-ladder-hdr",
                            span { class: "bootcamp-conj-matrix-kicker", "SPELL SPEED LADDER · FASTEST ↑ TO SLOWEST ↓" }
                            span { class: "bootcamp-conj-matrix-sub", "You can only chain equal or higher speed (Spell Speed 2 or higher)" }
                        }
                        div { class: "bootcamp-speed-grid",
                            for tier in SPELL_SPEED_TIERS.iter() {
                                div {
                                    key: "speed-tier-{tier.slug}",
                                    class: "bootcamp-speed-card speed-tier-{tier.slug}",
                                    div { class: "bootcamp-speed-card-top",
                                        div { class: "bootcamp-speed-card-copy",
                                            div { class: "bootcamp-speed-card-head",
                                                span { class: "bootcamp-speed-badge", "{tier.badge}" }
                                                h4 { "{tier.title}" }
                                            }
                                            p { class: "bootcamp-speed-members", "{tier.members}" }
                                            p { class: "bootcamp-speed-rule", "{tier.rule}" }
                                        }
                                    }
                                    if let Some(card) = idx_rc.get_card(tier.example_card_id) {
                                        div { class: "bootcamp-speed-card-tile",
                                            CardTileView {
                                                card: CardSummary::from(card),
                                                variant: CardTileVariant::RequirementPill,
                                                load_artwork: true,
                                                to: Route::Card {
                                                    card_id: tier.example_card_id,
                                                    q: String::new(),
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 2.3 — Turn Player Priority & Fast Effect Timing
        if visible(2) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 2,
                show_all,
                primary: rsx! {
                    FastEffectTimingDiagram {}
                    ProofCardStrip { entries: &MODULE2_PRIORITY_PROOFS, prefix: "m2-priority" }
                },
            }
        }

        // Lesson 2.4 — Chain Blocking & Simultaneous Triggers (SEGOC)
        if visible(3) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 3,
                show_all,
                primary: rsx! {
                    ChainBlockingDiagram {}
                    ProofCardStrip { entries: &MODULE2_CHAIN_BLOCK_PROOFS, prefix: "m2-block" }
                },
            }
        }

        // Lesson 2.5 — Resolving Without Effect ("Fizzling")
        if visible(4) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 4,
                show_all,
                primary: rsx! {
                    ResolvingWithoutEffectDiagram {}
                    ProofCardStrip { entries: &MODULE2_FIZZLE_PROOFS, prefix: "m2-fizzle" }
                },
            }
        }

        // Lesson 2.6 — Connecting Phrases & Interactive Lab
        if visible(5) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 5,
                show_all,
                primary: rsx! {
                    ConjunctionMatrixDiagram { selected_idx: selected_conj }
                },
                companion: rsx! {
                    ConjunctionMatrixWidget { selected_idx: selected_conj }
                },
            }
        }

        // Lesson 2.7 — Missing the Timing
        if visible(6) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Chains,
                lessons: &MODULE2_LESSONS,
                lesson_idx: 6,
                show_all,
                primary: rsx! {
                    MissingTheTimingDiagram {}
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE2_TIMING_PROOFS, prefix: "m2-timing" }
                },
            }
        }
    }
}

#[component]
fn ChainLifoStepper() -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let mut step_idx = use_signal(|| 0usize);

    let cur_i = step_idx();
    let cur = CHAIN_LIFO_STEPS[cur_i];
    let is_building = cur.phase == ChainPhaseKind::Build;
    let phase_label = if cur.chain_complete {
        format!("CHAIN COMPLETE ✓ · {}/6", cur.step_num)
    } else if is_building {
        format!("BUILDING UP ↑ · {}/6", cur.step_num)
    } else {
        format!("RESOLVING DOWN ↓ · {}/6", cur.step_num)
    };
    let phase_cls = if is_building {
        "bootcamp-phase-pill phase-build"
    } else {
        "bootcamp-phase-pill phase-resolve"
    };

    let visible_max_link = if is_building { cur.active_link } else { 3 };
    let spine_cls = if is_building {
        "bootcamp-lifo-spine spine-build"
    } else {
        "bootcamp-lifo-spine spine-resolve"
    };

    rsx! {
        div { class: "bootcamp-widget bootcamp-stepper", id: "bootcamp-chain-stepper",
            // Widget Header: Clear Scenario Title + Live Phase Pill
            div { class: "bootcamp-stepper-header",
                div { class: "bootcamp-stepper-title-group",
                    span { class: "bootcamp-stepper-kicker", "INTERACTIVE CHAIN SIMULATOR · 3-LINK EXAMPLE" }
                    span { class: "bootcamp-stepper-sub", "3-link Chain walkthrough: builds upward from Link 1 to Link 3, then resolves backwards from Link 3 to Link 1 (newest card first)." }
                }
                span { class: "{phase_cls}", "{phase_label}" }
            }

            // Two-Phase Visual Timeline Scrubber (Build Up 1-3 | LOCK | Resolve Down 4-6)
            div { class: "bootcamp-scrubber", role: "tablist", aria_label: "Chain walkthrough steps",
                div { class: "bootcamp-scrubber-group scrubber-build",
                    span { class: "bootcamp-scrubber-group-label", "PHASE 1 · BUILD UP ↑" }
                    div { class: "bootcamp-scrubber-steps",
                        for (i, st) in CHAIN_LIFO_STEPS[..3].iter().enumerate() {
                            {
                                let is_cur = cur_i == i;
                                let is_done = i < cur_i;
                                let btn_cls = if is_cur {
                                    "bootcamp-scrubber-btn active"
                                } else if is_done {
                                    "bootcamp-scrubber-btn done"
                                } else {
                                    "bootcamp-scrubber-btn"
                                };
                                rsx! {
                                    button {
                                        key: "chain-step-dot-{st.step_num}",
                                        r#type: "button",
                                        role: "tab",
                                        "aria-selected": "{is_cur}",
                                        class: "{btn_cls}",
                                        onclick: move |_| step_idx.set(i),
                                        span { class: "scrubber-num", "{st.step_num}" }
                                        span { class: "scrubber-full", "{st.scrubber_label}" }
                                        span { class: "scrubber-short", "{st.scrubber_short}" }
                                    }
                                }
                            }
                        }
                    }
                }

                div {
                    class: if !is_building {
                        "bootcamp-scrubber-lock locked"
                    } else {
                        "bootcamp-scrubber-lock"
                    },
                    aria_hidden: "true",
                    span { class: "scrubber-lock-icon", "🔒" }
                    span { class: "scrubber-lock-text", "LOCK" }
                }

                div { class: "bootcamp-scrubber-group scrubber-resolve",
                    span { class: "bootcamp-scrubber-group-label", "PHASE 2 · RESOLVE BACKWARDS ↓" }
                    div { class: "bootcamp-scrubber-steps",
                        for (offset, st) in CHAIN_LIFO_STEPS[3..].iter().enumerate() {
                            {
                                let i = offset + 3;
                                let is_cur = cur_i == i;
                                let is_done = i < cur_i;
                                let is_neg_step = st.step_num == 5;
                                let btn_cls = if is_cur && is_neg_step {
                                    "bootcamp-scrubber-btn active is-negated"
                                } else if is_cur {
                                    "bootcamp-scrubber-btn active"
                                } else if is_done {
                                    "bootcamp-scrubber-btn done"
                                } else {
                                    "bootcamp-scrubber-btn"
                                };
                                rsx! {
                                    button {
                                        key: "chain-step-dot-{st.step_num}",
                                        r#type: "button",
                                        role: "tab",
                                        "aria-selected": "{is_cur}",
                                        class: "{btn_cls}",
                                        onclick: move |_| step_idx.set(i),
                                        span { class: "scrubber-num", "{st.step_num}" }
                                        span { class: "scrubber-full", "{st.scrubber_label}" }
                                        span { class: "scrubber-short", "{st.scrubber_short}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Main 2-Column Simulator Body: Left = Spine + LIFO Stack + Duel State | Right = Explanation + Controls
            div { class: "bootcamp-stepper-grid",
                div { class: "bootcamp-chain-stage",
                    div { class: "bootcamp-chain-body",
                        // Directional LIFO Spine Gutter
                        div { class: "{spine_cls}", aria_hidden: "true",
                            span { class: "bootcamp-spine-cap", "TOP" }
                            div { class: "bootcamp-spine-track",
                                span { class: "bootcamp-spine-arrow",
                                    if is_building { "↑" } else { "↓" }
                                }
                            }
                            span { class: "bootcamp-spine-cap", "BASE" }
                        }

                        // Visual LIFO Stack (CL3 top -> CL1 bottom)
                        div { class: "bootcamp-chain-stack",
                            for card_ref in CHAIN_LIFO_CARDS.iter().rev() {
                                {
                                    let mounted = card_ref.link_num <= visible_max_link;
                                    let is_active = card_ref.link_num == cur.active_link;
                                    let is_negated = card_ref.link_num == 2 && cur.cl2_negated;
                                    let is_complete_cl1 = cur.chain_complete && card_ref.link_num == 1;
                                    let is_resolved = !is_building && (card_ref.link_num > cur.active_link || is_complete_cl1);

                                    // Precedence fix: negated state ALWAYS wins over generic active indigo
                                    let slot_cls = if !mounted {
                                        "bootcamp-chain-slot slot-empty"
                                    } else if is_active && is_negated {
                                        "bootcamp-chain-slot slot-active slot-negated"
                                    } else if is_complete_cl1 {
                                        "bootcamp-chain-slot slot-resolved slot-complete"
                                    } else if is_active && is_building {
                                        "bootcamp-chain-slot slot-active slot-building"
                                    } else if is_active {
                                        "bootcamp-chain-slot slot-active slot-resolving"
                                    } else if is_negated {
                                        "bootcamp-chain-slot slot-negated"
                                    } else if is_resolved {
                                        "bootcamp-chain-slot slot-resolved"
                                    } else {
                                        "bootcamp-chain-slot slot-stacked"
                                    };

                                    let (status_txt, status_cls) = if !mounted {
                                        ("EMPTY SLOT", "bootcamp-chain-status status-empty")
                                    } else if is_active && is_negated {
                                        ("NEGATED ✕ · SKIPPED", "bootcamp-chain-status status-negated")
                                    } else if is_complete_cl1 {
                                        ("RESOLVED ✓ · COMPLETE", "bootcamp-chain-status status-resolved")
                                    } else if is_active && is_building {
                                        ("ACTIVATING ↑", "bootcamp-chain-status status-building")
                                    } else if is_active {
                                        ("RESOLVING ↓", "bootcamp-chain-status status-resolving")
                                    } else if is_negated {
                                        ("NEGATED ✕", "bootcamp-chain-status status-negated")
                                    } else if is_resolved {
                                        ("RESOLVED ✓", "bootcamp-chain-status status-resolved")
                                    } else {
                                        ("ON CHAIN", "bootcamp-chain-status status-stacked")
                                    };

                                    let owner_cls = if card_ref.is_opponent {
                                        "bootcamp-owner-pill owner-opp"
                                    } else {
                                        "bootcamp-owner-pill owner-you"
                                    };

                                    let card_opt = idx_rc.get_card(card_ref.card_id);
                                    let art_url = card_opt
                                        .and_then(|c| resolve_card_art_url_from_ptr(c.id, c.art));
                                    let placeholder_url = card_opt
                                        .map(|c| {
                                            resolve_card_placeholder_url(
                                                card_ref.card_id,
                                                c.card_type.bits(),
                                            )
                                        })
                                        .unwrap_or_default();
                                    let cid = card_ref.card_id;

                                    rsx! {
                                        div {
                                            key: "chain-slot-{card_ref.link_num}",
                                            class: "{slot_cls}",
                                            "data-link": "{card_ref.link_num}",
                                            if !mounted {
                                                div { class: "bootcamp-chain-empty-row",
                                                    span { class: "bootcamp-chain-badge badge-muted", "Link {card_ref.link_num}" }
                                                    span { class: "bootcamp-chain-empty-hint", "{card_ref.empty_prompt}" }
                                                }
                                            } else {
                                                div { class: "bootcamp-chain-slot-left",
                                                    span {
                                                        class: "bootcamp-chain-art-wrap",
                                                        onmouseenter: move |evt| {
                                                            if !crate::bridge::is_coarse_touch_environment() {
                                                                if let Some(sig) = hovered_card {
                                                                    let coords = evt.client_coordinates();
                                                                    show_hover_card_signal(sig, cid, coords.x, coords.y);
                                                                }
                                                            }
                                                        },
                                                        onmouseleave: move |_| {
                                                            if let Some(sig) = hovered_card {
                                                                clear_hover_card_signal(sig);
                                                            }
                                                        },
                                                        Link {
                                                            to: Route::Card {
                                                                card_id: cid,
                                                                q: String::new(),
                                                            },
                                                            class: "bootcamp-chain-art-link",
                                                            title: "Open {card_ref.short_name} in Card Workspace",
                                                            "data-card-id": "{cid}",
                                                            "data-hover-card-id": "{cid}",
                                                            onclick: move |_| {
                                                                if let Some(sig) = hovered_card {
                                                                    clear_hover_card_signal(sig);
                                                                }
                                                            },
                                                            if let Some(url) = art_url {
                                                                img {
                                                                    src: "{placeholder_url}",
                                                                    "data-artwork-url": "{url}",
                                                                    "data-fallback-src": "{placeholder_url}",
                                                                    "data-card-id": "{cid}",
                                                                    "data-artwork-state": "placeholder",
                                                                    alt: "{card_ref.short_name}",
                                                                    decoding: "async",
                                                                    width: "52",
                                                                    height: "52",
                                                                    class: "bootcamp-chain-art-img",
                                                                }
                                                            } else {
                                                                span { class: "bootcamp-chain-art-fallback", "Link {card_ref.link_num}" }
                                                            }
                                                        }
                                                    }

                                                    div { class: "bootcamp-chain-meta",
                                                        div { class: "bootcamp-chain-badges",
                                                            span { class: "bootcamp-chain-badge", "Link {card_ref.link_num} · {card_ref.spell_speed}" }
                                                            span { class: "{owner_cls}", "{card_ref.controller}" }
                                                            span { class: "bootcamp-chain-role", "{card_ref.role}" }
                                                        }
                                                        Link {
                                                            to: Route::Card {
                                                                card_id: cid,
                                                                q: String::new(),
                                                            },
                                                            class: if is_negated {
                                                                "bootcamp-chain-card-name is-negated"
                                                            } else {
                                                                "bootcamp-chain-card-name"
                                                            },
                                                            "{card_ref.short_name}"
                                                        }
                                                        span { class: "bootcamp-chain-action", "{card_ref.action_summary}" }
                                                    }
                                                }
                                                span { class: "{status_cls}", "{status_txt}" }
                                            }
                                        }

                                        // Explicit Negation Connector between CL3 and CL2 on Steps 4-6
                                        if card_ref.link_num == 3 && cur.cl2_negated {
                                            div {
                                                key: "chain-negate-{card_ref.link_num}",
                                                class: "bootcamp-chain-negate-beam",
                                                role: "note",
                                                "↓ Link 3 negated Link 2's activation — Ash Blossom is skipped"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Live Duel State Footer Bar
                    div { class: "bootcamp-duel-state-bar", role: "status", aria_live: "polite",
                        div { class: "bootcamp-duel-state-item",
                            span { class: "duel-state-label", "YOUR LP" }
                            strong {
                                class: if cur.lp_changed { "duel-state-val val-cost" } else { "duel-state-val" },
                                "{cur.lp_state}"
                            }
                        }
                        div { class: "bootcamp-duel-state-item",
                            span { class: "duel-state-label", "ASH BLOSSOM" }
                            strong { class: "duel-state-val", "{cur.opp_gy_state}" }
                        }
                        div { class: "bootcamp-duel-state-item",
                            span { class: "duel-state-label", "WARRIOR SEARCH" }
                            strong {
                                class: if cur.chain_complete { "duel-state-val val-resolved" } else { "duel-state-val" },
                                "{cur.rota_outcome}"
                            }
                        }
                    }
                }

                // Active Step Explanation Card + Aligned Controls
                div { class: "bootcamp-stepper-panel",
                    div { class: "bootcamp-stepper-panel-top",
                        span { class: "bootcamp-stepper-counter", "STEP {cur.step_num} OF 6" }
                        span {
                            class: if is_building {
                                "bootcamp-stepper-phase-tag tag-build"
                            } else {
                                "bootcamp-stepper-phase-tag tag-resolve"
                            },
                            if is_building { "BUILD PHASE ↑" } else { "RESOLVE PHASE ↓" }
                        }
                    }
                    h4 { class: "bootcamp-stepper-headline", "{cur.headline}" }
                    p { class: "bootcamp-stepper-detail", "{cur.detail}" }
                    div { class: "bootcamp-stepper-ruling",
                        strong { "Ruling Key: " }
                        "{cur.ruling_callout}"
                    }

                    div { class: "bootcamp-stepper-controls",
                        button {
                            r#type: "button",
                            class: "secondary-btn bootcamp-step-btn",
                            disabled: cur_i == 0,
                            onclick: move |_| {
                                let i = step_idx();
                                if i > 0 {
                                    step_idx.set(i - 1);
                                }
                            },
                            "◀ Prev"
                        }
                        button {
                            r#type: "button",
                            class: "primary-btn bootcamp-step-btn",
                            disabled: cur_i + 1 >= CHAIN_LIFO_STEPS.len(),
                            onclick: move |_| {
                                let i = step_idx();
                                if i + 1 < CHAIN_LIFO_STEPS.len() {
                                    step_idx.set(i + 1);
                                }
                            },
                            "Next ▶"
                        }
                        button {
                            r#type: "button",
                            class: if cur.chain_complete {
                                "primary-btn bootcamp-step-btn"
                            } else {
                                "secondary-btn bootcamp-step-btn"
                            },
                            disabled: cur_i == 0,
                            onclick: move |_| step_idx.set(0),
                            if cur.chain_complete { "Replay Chain ↺" } else { "Reset ↺" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ConjunctionMatrixWidget(mut selected_idx: Signal<usize>) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let active = PSCT_CONJUNCTIONS[selected_idx().min(PSCT_CONJUNCTIONS.len() - 1)];

    rsx! {
        div { class: "bootcamp-widget bootcamp-matrix-widget bootcamp-tabbed-widget", id: "bootcamp-conjunction-widget",
            div { class: "bootcamp-tabbed-shell",
                div { class: "bootcamp-widget-tabs", role: "tablist", aria_label: "Select card-text conjunction",
                    for (i, item) in PSCT_CONJUNCTIONS.iter().enumerate() {
                        {
                            let is_sel = selected_idx() == i;
                            let btn_cls = if is_sel {
                                "bootcamp-tab-pill active"
                            } else {
                                "bootcamp-tab-pill"
                            };
                            rsx! {
                                button {
                                    key: "conj-btn-{item.key}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_sel}",
                                    class: "{btn_cls}",
                                    onclick: move |_| selected_idx.set(i),
                                    "\"{item.phrase}\""
                                }
                            }
                        }
                    }
                }

                div { class: "bootcamp-tabpanel", role: "tabpanel",
                    div { class: "bootcamp-verdict-card",
                div { class: "bootcamp-verdict-top",
                    div { class: "bootcamp-verdict-title-group",
                        h4 {
                            "Do A, "
                            span { class: "bootcamp-card-quote is-short-quote",
                                span { class: "bootcamp-qt-conj", "{active.phrase}" }
                            }
                            ", do B"
                        }
                        span { class: "bootcamp-compiler-tag", "{active.compiler_tag}" }
                    }
                    p { class: "bootcamp-prose-compact", "{active.explanation}" }
                }

                div { class: "bootcamp-verdict-grid",
                    div { class: "bootcamp-verdict-cell",
                        span { class: "bootcamp-verdict-label", "If A fails, does B happen?" }
                        strong { "{active.if_a_fails}" }
                    }
                    div {
                        class: if active.missing_timing {
                            "bootcamp-verdict-cell verdict-warn"
                        } else {
                            "bootcamp-verdict-cell verdict-safe"
                        },
                        span { class: "bootcamp-verdict-label",
                            RichSpansView {
                                spans: const { &[
                                    t("Can optional "),
                                    quote(const { &[qt_cond("When..."), qt_plain(" "), qt_eff("you can")] }),
                                    t(" on A miss timing?"),
                                ] },
                            }
                        }
                        strong { "{active.timing_verdict}" }
                    }
                }

                if let Some(card) = idx_rc.get_card(active.example_card_id) {
                    div { class: "bootcamp-verdict-proof",
                        div { class: "bootcamp-verdict-proof-copy",
                            span { class: "bootcamp-proof-tag", "REAL CARD EXAMPLE" }
                            p { "{active.example_note}" }
                        }
                                CardTileView {
                                    card: CardSummary::from(card),
                                    variant: CardTileVariant::RequirementPill,
                                    load_artwork: true,
                                    to: Route::Card {
                                        card_id: active.example_card_id,
                                        q: String::new(),
                                    },
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// Module 03: Board Zones, Phases & Summoning (6 Single-Concept Lessons)
// ============================================================================

#[component]
fn SummonMechanicCard(mech: SummoningMechanicEntry) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();

    rsx! {
        div { class: "bootcamp-summon-card",
            div { class: "bootcamp-summon-head",
                span { class: "bootcamp-frame-name-group",
                    if let Some(swatch) = mech.swatch_slug {
                        span { class: "bootcamp-frame-swatch frame-swatch-{swatch}", aria_hidden: "true" }
                    }
                    h4 { "{mech.name}" }
                }
                span { class: "bootcamp-summon-badge", "{mech.badge_label}" }
            }
            p { class: "bootcamp-summon-formula", "{mech.formula}" }
            p { class: "bootcamp-summon-tip", "{mech.ruling_tip}" }
            if let Some(card) = idx_rc.get_card(mech.card_id) {
                div { class: "bootcamp-summon-tile",
                    CardTileView {
                        card: CardSummary::from(card),
                        variant: CardTileVariant::RequirementPill,
                        load_artwork: true,
                        to: Route::Card {
                            card_id: mech.card_id,
                            q: String::new(),
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn ModuleBoardView(
    current_lesson_idx: usize,
    show_all: bool,
    active_show_all_board: Signal<Option<&'static str>>,
) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let cur_idx = current_lesson_idx.min(MODULE3_LESSONS.len() - 1);
    let visible = |i: usize| show_all || cur_idx == i;

    rsx! {
        // Lesson 3.1 — Duel Setup, Win Conditions & Deck Rules
        if visible(0) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 0,
                show_all,
                primary: rsx! {
                    DuelSetupDiagram {}
                    ProofCardStrip { entries: &MODULE3_SETUP_PROOFS, prefix: "m3-setup" }
                },
            }
        }

        // Lesson 3.2 — The 6 Official Turn Phases
        if visible(1) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 1,
                show_all,
                primary: rsx! {
                    TurnPhasesDiagram {}
                    div { class: "bootcamp-phase-grid",
                        for phase in TURN_PHASE_REFERENCE.iter() {
                            div {
                                key: "turn-phase-{phase.code}",
                                class: "bootcamp-phase-card",
                                div { class: "bootcamp-phase-card-head",
                                    span { class: "bootcamp-phase-code", "{phase.code}" }
                                    h4 { "{phase.name}" }
                                    span { class: "bootcamp-phase-note", "{phase.timing_note}" }
                                }
                                p { "{phase.summary}" }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 3.3 — The Playmat: Core Zones, Columns & Public Knowledge
        if visible(2) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 2,
                show_all,
                primary: rsx! {
                    BootcampSvgFigure {
                        src: "/bootcamp/playmat-basics.svg",
                        alt: "Full playmat map showing mirrored opponent front and back rows across the top, two shared Extra Monster Zones between both halves, a continuous cross-board vertical column highlight, Field, Extra Deck, five Main Monster Zones over five Spell and Trap Zones, Banished, Graveyard, Main Deck, and Your Hand.",
                        width: 760,
                        height: 392,
                    }
                    div { class: "bootcamp-zone-callouts",
                        div { class: "bootcamp-callout-card",
                            span { class: "bootcamp-callout-kicker", "BOARD SYMMETRY" }
                            h4 { "Shared Extra Monster Zones" }
                            p {
                                "Both halves mirror across the two central Extra Monster Zones—each player normally claims at most 1 Extra Monster Zone."
                            }
                        }
                        div { class: "bootcamp-callout-card",
                            span { class: "bootcamp-callout-kicker", "DUEL BOARD RIM" }
                            h4 { "Player vs. OPP Labels" }
                            p {
                                "On YGO Card Compiler's Duel Board, your zones line the bottom while opponent zones carry OPP prefixes along the top rim."
                            }
                        }
                    }
                    ProofCardStrip { entries: &MODULE3_PLAYMAT_PROOFS, prefix: "m3-playmat" }
                },
            }
        }

        // Lesson 3.4 — Battle Phase, Combat Math & Battle Replay
        if visible(3) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 3,
                show_all,
                primary: rsx! {
                    BattleCombatReplayDiagram {}
                    ProofCardStrip { entries: &MODULE3_BATTLE_PROOFS[..2], prefix: "m3-battle-a" }
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE3_BATTLE_PROOFS[2..], prefix: "m3-battle-b" }
                },
            }
        }

        // Lesson 3.5 — Main Deck Summoning: Normal, Tribute, Flip, Inherent & Ritual
        if visible(4) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 4,
                show_all,
                primary: rsx! {
                    MainDeckSummoningDiagram {}
                    SummonMechanicCard { mech: SUMMONING_MECHANICS[3] }
                },
                bottom_stage: rsx! {
                    div { class: "bootcamp-summon-grid",
                        SummonMechanicCard { mech: SUMMONING_MECHANICS[0] }
                        SummonMechanicCard { mech: SUMMONING_MECHANICS[1] }
                        SummonMechanicCard { mech: SUMMONING_MECHANICS[2] }
                        div { class: "bootcamp-summon-card",
                            div { class: "bootcamp-summon-head",
                                span { class: "bootcamp-frame-name-group",
                                    span { class: "bootcamp-frame-swatch frame-swatch-ritual", aria_hidden: "true" }
                                    h4 { "Ritual Summon" }
                                }
                                span { class: "bootcamp-summon-badge", "MAIN DECK" }
                            }
                            p { class: "bootcamp-summon-formula", "Ritual Spell + Tributes meeting the Spell's Level requirement (equal or higher, or exact)" }
                            p { class: "bootcamp-summon-tip",
                                "Blue-framed Ritual Monsters live in the Main Deck (not Extra Deck) and must be properly Ritual Summoned before reviving from the GY."
                            }
                            if let Some(card) = idx_rc.get_card(RITUAL_EXAMPLE_CARD_ID) {
                                div { class: "bootcamp-summon-tile",
                                    CardTileView {
                                        card: CardSummary::from(card),
                                        variant: CardTileVariant::RequirementPill,
                                        load_artwork: true,
                                        to: Route::Card {
                                            card_id: RITUAL_EXAMPLE_CARD_ID,
                                            q: String::new(),
                                        },
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 3.6 — Ritual Monsters: Ritual Spells, Tribute Levels & Revival
        if visible(5) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 5,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-ritual-monster-{ANATOMY_RITUAL_MONSTER_CARD_ID}",
                        widget_id: "bootcamp-ritual-monster-anatomy",
                        card_id: ANATOMY_RITUAL_MONSTER_CARD_ID,
                        landmarks: &RITUAL_MONSTER_ANATOMY_LANDMARKS,
                        default_idx: 4,
                        svg_id_prefix: "anatomy-ritual-monster-",
                        list_aria_label: "7 Ritual Monster Card Landmarks",
                    }
                },
                bottom_stage: rsx! {
                    div { class: "bootcamp-summon-grid",
                        div { class: "bootcamp-summon-card",
                            div { class: "bootcamp-summon-head",
                                span { class: "bootcamp-frame-name-group",
                                    span { class: "bootcamp-frame-swatch frame-swatch-ritual", aria_hidden: "true" }
                                    h4 { "1. Pair the Spell" }
                                }
                                span { class: "bootcamp-summon-badge", "MAIN DECK" }
                            }
                            p { class: "bootcamp-summon-formula", "Ritual Monster + the Ritual Spell named on its text" }
                            p { class: "bootcamp-summon-tip",
                                "Both pieces stay in the Main Deck; the monster is never an Extra Deck card."
                            }
                        }
                        div { class: "bootcamp-summon-card",
                            div { class: "bootcamp-summon-head",
                                span { class: "bootcamp-frame-name-group",
                                    span { class: "bootcamp-frame-swatch frame-swatch-ritual", aria_hidden: "true" }
                                    h4 { "2. Tribute at Resolution" }
                                }
                                span { class: "bootcamp-summon-badge", "SPELL SPEED 1" }
                            }
                            p { class: "bootcamp-summon-formula", "Total Levels exactly equal—or equal or higher—than the monster's Level" }
                            p { class: "bootcamp-summon-tip",
                                "The Tributes are not a cost; they leave the field only when the Ritual Spell resolves."
                            }
                        }
                        div { class: "bootcamp-summon-card",
                            div { class: "bootcamp-summon-head",
                                span { class: "bootcamp-frame-name-group",
                                    span { class: "bootcamp-frame-swatch frame-swatch-ritual", aria_hidden: "true" }
                                    h4 { "3. Ritual Summon" }
                                }
                                span { class: "bootcamp-summon-badge", "SPECIAL SUMMON" }
                            }
                            p { class: "bootcamp-summon-formula", "Special Summon the Ritual Monster from your hand" }
                            p { class: "bootcamp-summon-tip",
                                "A proper Ritual Summon is required before the monster can be revived from the GY."
                            }
                        }
                    }
                    ProofCardStrip { entries: &MODULE3_RITUAL_PROOFS, prefix: "m3-ritual" }
                },
            }
        }

        // Lesson 3.7 — Live Duel Board Playthrough Lab (Full-Width)
        if visible(6) {
            LessonFullFrame {
                chapter: BootcampChapterKey::Board,
                lessons: &MODULE3_LESSONS,
                lesson_idx: 6,
                show_all,
                InlineBoardDemo {
                    widget_id: "bootcamp-board-spotlight",
                    title: "Live Duel Board Playthrough Lab",
                    scenarios: &BOARD_SPOTLIGHT_SCENARIOS,
                    show_all,
                    active_show_all_board,
                }
                div { class: "bootcamp-subblock",
                    h4 { class: "bootcamp-subblock-title", "Duel Board Phase & Duration Badge Key" }
                    div { class: "bootcamp-temporal-legend", aria_label: "Duel Board phase and duration badge key",
                        for item in TEMPORAL_BADGE_LEGEND.iter() {
                            div {
                                key: "temp-badge-{item.code}",
                                class: if item.kind_slug == "danger" {
                                    "bootcamp-temporal-pill temporal-danger"
                                } else {
                                    "bootcamp-temporal-pill"
                                },
                                span { class: "bootcamp-temporal-code", "{item.code}" }
                                span { class: "bootcamp-temporal-label", "{item.label}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct CompiledSpotlightData {
    card: CardData,
    document: Rc<CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    gist: Rc<CardGist>,
    board_meta: Rc<CachedBoardMeta>,
    pendulum_step_count: usize,
    effect_step_starts: Rc<[usize]>,
    link_markers: Option<LinkMarkers>,
}

impl PartialEq for CompiledSpotlightData {
    fn eq(&self, other: &Self) -> bool {
        self.card.id == other.card.id
    }
}

#[inline]
fn inline_board_default_playing() -> bool {
    false
}

#[inline]
fn inline_board_is_mounted(
    show_all: bool,
    active_show_all_board: Option<&str>,
    widget_id: &str,
) -> bool {
    !show_all || active_show_all_board == Some(widget_id)
}

#[inline]
fn apply_inline_board_scenario_tab_selection(
    playback_epoch: &Rc<Cell<u64>>,
    selected_idx: Signal<usize>,
    index: usize,
) {
    // Switching scenarios preserves explicit Pause/Play; only the selected scenario and its
    // refreshed scope/animations change. The epoch bump cancels any in-flight step loop and the
    // selection-sync effect bumps selection_version so the loop restarts only when playing.
    playback_epoch.set(playback_epoch.get().wrapping_add(1));
    let mut selected_idx = selected_idx;
    selected_idx.set(index);
}

#[inline]
fn reconcile_inline_board_unmount(
    is_mounted: bool,
    is_playing: bool,
    playback_epoch: u64,
) -> (bool, u64) {
    // Collapsing/hiding a board cancels its in-flight step loop via the epoch bump while
    // preserving the user's paused/playing choice across same-route Show All/Focused toggles.
    // Board CSS/SMIL animations remain active whenever the board is mounted/visible.
    if !is_mounted {
        (is_playing, playback_epoch.wrapping_add(1))
    } else {
        (is_playing, playback_epoch)
    }
}

/// Snapshot of the user's active step/effect selection inside an embedded board.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineBoardSelectionState {
    active_step_idx: Option<usize>,
    active_step_range: (usize, usize),
    active_effect_span: Option<Span>,
    branch_step_filter: Option<Rc<[usize]>>,
    active_passive_bullet: Option<PassiveBulletSelection>,
}

#[derive(Clone, Copy)]
struct InlineBoardSelectionSignals {
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Signal<Option<Span>>,
    branch_step_filter: Signal<Option<Rc<[usize]>>>,
    active_passive_bullet: Signal<Option<PassiveBulletSelection>>,
}

impl InlineBoardSelectionSignals {
    fn capture(self) -> InlineBoardSelectionState {
        InlineBoardSelectionState {
            active_step_idx: *self.active_step_idx.peek(),
            active_step_range: *self.active_step_range.peek(),
            active_effect_span: *self.active_effect_span.peek(),
            branch_step_filter: self.branch_step_filter.peek().clone(),
            active_passive_bullet: *self.active_passive_bullet.peek(),
        }
    }

    fn restore(mut self, state: &InlineBoardSelectionState) {
        self.active_step_idx.set(state.active_step_idx);
        self.active_step_range.set(state.active_step_range);
        self.active_effect_span.set(state.active_effect_span);
        self.branch_step_filter
            .set(state.branch_step_filter.clone());
        self.active_passive_bullet.set(state.active_passive_bullet);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum InlineBoardSelectionAction {
    /// Same scenario/scene re-entered (e.g. Show All -> Focused Lesson remount): keep live selection.
    Preserve,
    /// Different scenario that was previously visited: restore its saved selection.
    Restore(InlineBoardSelectionState),
    /// First visit to this scenario: apply its configured entry stop.
    ApplyInitial,
}

#[derive(Default)]
struct InlineBoardSelectionTracker {
    applied_scenario_id: Option<&'static str>,
    saved: Vec<(&'static str, InlineBoardSelectionState)>,
}

impl InlineBoardSelectionTracker {
    fn reset(&mut self) {
        self.applied_scenario_id = None;
        self.saved.clear();
    }

    fn save_scenario(&mut self, scenario_id: &'static str, state: InlineBoardSelectionState) {
        if let Some((_, slot)) = self.saved.iter_mut().find(|(id, _)| *id == scenario_id) {
            *slot = state;
        } else {
            self.saved.push((scenario_id, state));
        }
    }

    fn select_scenario(&mut self, scenario_id: &'static str) -> InlineBoardSelectionAction {
        if self.applied_scenario_id == Some(scenario_id) {
            return InlineBoardSelectionAction::Preserve;
        }
        self.applied_scenario_id = Some(scenario_id);
        match self
            .saved
            .iter()
            .find(|(id, _)| *id == scenario_id)
            .map(|(_, state)| state.clone())
        {
            Some(state) => InlineBoardSelectionAction::Restore(state),
            None => InlineBoardSelectionAction::ApplyInitial,
        }
    }
}

/// Applies or preserves embedded-board selection state for the scenario-selection sync effect.
/// Returns `true` when the visible selection changed and playback needs a `selection_version` bump.
fn sync_inline_board_scenario_selection<F: FnOnce()>(
    tracker: &mut InlineBoardSelectionTracker,
    scenario_id: &'static str,
    signals: InlineBoardSelectionSignals,
    apply_initial: F,
) -> bool {
    match tracker.select_scenario(scenario_id) {
        InlineBoardSelectionAction::Preserve => false,
        InlineBoardSelectionAction::Restore(state) => {
            signals.restore(&state);
            true
        }
        InlineBoardSelectionAction::ApplyInitial => {
            apply_initial();
            true
        }
    }
}

#[component]
fn InlineBoardDemo(
    widget_id: &'static str,
    title: &'static str,
    scenarios: &'static [BoardSpotlightScenario],
    show_all: bool,
    mut active_show_all_board: Signal<Option<&'static str>>,
) -> Element {
    let ctx = use_context::<AppContext>();
    let mut selected_idx = use_signal(|| 0usize);
    let mut tracked_widget_id = use_signal(|| widget_id);
    let mut tracked_scenarios = use_signal(|| scenarios);
    let mut tracked_show_all = use_signal(|| show_all);

    let active_step_idx = use_signal(|| Some(0usize));
    let active_step_range = use_signal(|| (0usize, 0usize));
    let active_query = use_signal(|| None::<ActiveRequirementQuery>);
    // Embedded Bootcamp board demos start PAUSED by default (`▶ Play Steps`); the Play/Pause
    // control advances steps one by one, while board animations always run on visible boards.
    let mut is_playing = use_signal(inline_board_default_playing);
    let mut active_effect_span = use_signal(|| None::<Span>);
    let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
    let active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
    // Bumped after the scenario selection sync applies the new entry/step signals
    // so the autoplay loop re-resolves stops for the selected scenario instead of
    // continuing with stops resolved from the previous scenario's selection.
    let mut selection_version = use_signal(|| 0u32);

    let board_meta_cache =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<BoardMetaCacheEntry>)));
    let playback_epoch = use_hook(|| Rc::new(Cell::new(0u64)));
    let selection_tracker = use_hook(|| {
        Rc::new(std::cell::RefCell::new(
            InlineBoardSelectionTracker::default(),
        ))
    });
    let selection_signals = InlineBoardSelectionSignals {
        active_step_idx,
        active_step_range,
        active_effect_span,
        branch_step_filter,
        active_passive_bullet,
    };

    if *tracked_widget_id.peek() != widget_id {
        tracked_widget_id.set(widget_id);
        tracked_scenarios.set(scenarios);
        playback_epoch.set(playback_epoch.get().wrapping_add(1));
        is_playing.set(inline_board_default_playing());
        selected_idx.set(0);
        selection_tracker.borrow_mut().reset();
    }
    if *tracked_show_all.peek() != show_all {
        tracked_show_all.set(show_all);
    }

    let is_mounted = inline_board_is_mounted(show_all, active_show_all_board(), widget_id);
    if !is_mounted && *is_playing.peek() {
        let (next_playing, next_epoch) =
            reconcile_inline_board_unmount(false, true, playback_epoch.get());
        playback_epoch.set(next_epoch);
        is_playing.set(next_playing);
    }

    let compiled = use_memo(move || {
        let cur_scenarios = tracked_scenarios();
        let cur_widget_id = tracked_widget_id();
        let mounted =
            inline_board_is_mounted(tracked_show_all(), active_show_all_board(), cur_widget_id);
        if !mounted || cur_scenarios.is_empty() {
            return None;
        }
        let idx = selected_idx().min(cur_scenarios.len().saturating_sub(1));
        let scenario = cur_scenarios[idx];
        let idx_rc = ctx.card_index.read().clone();
        let card = idx_rc.get_card(scenario.card_id)?.clone();
        let doc = Rc::new(ygo_psct_core::compile_card(&card, Some(idx_rc.as_ref())));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let gist = Rc::new(extract_card_gist(&card, &doc, &visual_steps));
        let is_link = card.card_type.contains(CardType::LINK);
        let link_markers = is_link.then(|| LinkMarkers::from_bits_truncate(card.def as u32));
        let board_meta = resolve_or_compute_board_meta_cached(
            &board_meta_cache,
            Some(&doc),
            Some(&gist),
            &visual_steps,
            Some(card.card_type),
            link_markers,
        );
        let pendulum_step_count = count_pendulum_visual_steps(&doc);
        let effect_step_starts = collect_effect_step_starts(&doc);
        Some(CompiledSpotlightData {
            card,
            document: doc,
            visual_steps,
            gist,
            board_meta,
            pendulum_step_count,
            effect_step_starts,
            link_markers,
        })
    });

    // Synchronize initial/tab-switch effect selection using DuelBoardView's canonical entry helpers
    // so every embedded board opens directly on its featured mechanic with live animations active.
    // Same-scenario remounts (Show All/Focused Lesson toggles, overlay open/close) preserve the
    // user's selected step/effect span, and returning to a previously visited scenario restores
    // that scenario's selection instead of resetting to its entry stop.
    let tracker_for_sync = Rc::clone(&selection_tracker);
    use_effect(move || {
        let cur_scenarios = tracked_scenarios();
        if cur_scenarios.is_empty() {
            return;
        }
        let idx = selected_idx().min(cur_scenarios.len().saturating_sub(1));
        let scenario = cur_scenarios[idx];
        let compiled_guard = compiled.read();
        let Some(data) = compiled_guard.as_ref() else {
            return;
        };
        if data.card.id != scenario.card_id {
            return;
        }
        let changed = sync_inline_board_scenario_selection(
            &mut tracker_for_sync.borrow_mut(),
            scenario.id,
            selection_signals,
            || {
                let meta = data.board_meta.as_ref();
                let needs_filter = meta.actionable_tabs.len() >= 2;
                if let Some(tab) = meta.actionable_tabs.get(scenario.initial_effect_index) {
                    let entry = resolve_effect_entry_selection_at_stop(
                        &data.visual_steps,
                        &meta.modal_groups,
                        Some(tab.block_span),
                        tab.step_start,
                        tab.step_count,
                        scenario.initial_stop_offset,
                    );
                    let pin_span = if needs_filter {
                        Some(tab.block_span)
                    } else {
                        entry.entry_passive_bullet().map(|_| tab.block_span)
                    };
                    active_effect_span.set(pin_span);
                    apply_effect_entry_stop_to_signals(
                        entry,
                        data.card.id,
                        needs_filter,
                        Some(branch_step_filter),
                        Some(active_passive_bullet),
                        active_step_idx,
                        active_step_range,
                    );
                } else {
                    let (pin_span, entry, fallback_filter) =
                        resolve_initial_card_entry_selection(&data.visual_steps, meta);
                    active_effect_span.set(pin_span);
                    apply_effect_entry_stop_to_signals(
                        entry,
                        data.card.id,
                        fallback_filter,
                        Some(branch_step_filter),
                        Some(active_passive_bullet),
                        active_step_idx,
                        active_step_range,
                    );
                }
            },
        );
        if changed {
            let next_selection_version = selection_version.peek().wrapping_add(1);
            selection_version.set(next_selection_version);
        }
    });

    // Cancel any in-flight step loop immediately whenever this board collapses (via Show All
    // toggle, Collapse Board button, or launching another board in Show All mode), while
    // preserving the user's paused/playing state across same-route unmount/remount toggles.
    // On remount, bumping selection_version re-triggers the epoch-guarded loop only if playing.
    let epoch_for_mount = Rc::clone(&playback_epoch);
    let was_mounted_sig = use_hook(|| std::cell::Cell::new(is_mounted));
    use_effect(move || {
        let mounted = inline_board_is_mounted(
            tracked_show_all(),
            active_show_all_board(),
            tracked_widget_id(),
        );
        let was_mounted = was_mounted_sig.replace(mounted);
        if !mounted {
            let (next_playing, next_epoch) =
                reconcile_inline_board_unmount(false, *is_playing.peek(), epoch_for_mount.get());
            epoch_for_mount.set(next_epoch);
            if *is_playing.peek() != next_playing {
                is_playing.set(next_playing);
            }
        } else if !was_mounted {
            epoch_for_mount.set(epoch_for_mount.get().wrapping_add(1));
            let next_selection_version = selection_version.peek().wrapping_add(1);
            selection_version.set(next_selection_version);
        }
    });

    // Epoch-guarded continuous local autoplay effect reusing DuelBoardView's exact stop sequence.
    let epoch_for_effect = Rc::clone(&playback_epoch);
    use_effect(move || {
        // Subscribe to scenario selection, compiled data, and the post-sync selection
        // version so switching tabs while already playing restarts the loop with the
        // new scenario's stops and selection signals.
        let _scenario_idx = selected_idx();
        let _selection_version = selection_version();
        let playing = is_playing();
        let next_epoch = epoch_for_effect.get().wrapping_add(1);
        epoch_for_effect.set(next_epoch);
        if !playing {
            return;
        }
        let compiled_value = compiled();
        let Some(data) = compiled_value.as_ref() else {
            return;
        };
        let cur_effect_span = *active_effect_span.peek();
        let cur_step_range = *active_step_range.peek();
        let cur_step_idx = *active_step_idx.peek();
        let cur_filter = branch_step_filter.peek();
        let autoplay_stops = resolve_autoplay_stops(
            &data.visual_steps,
            Some(data.board_meta.as_ref()),
            cur_effect_span,
            cur_step_range,
            cur_step_idx,
            cur_filter.as_deref(),
        );
        let play_card_id = data.card.id;
        drop(cur_filter);
        drop(compiled_value);
        if autoplay_stops.is_empty() {
            return;
        }
        let epoch_for_task = Rc::clone(&epoch_for_effect);
        spawn(async move {
            let stop_count = autoplay_stops.len();
            let mut stop_index = 0usize;
            while let Some(next_index) = next_looping_stop_index(stop_index, stop_count) {
                if !*is_playing.peek() || epoch_for_task.get() != next_epoch {
                    break;
                }
                apply_playthrough_stop_to_signals(
                    autoplay_stops[stop_index],
                    play_card_id,
                    active_passive_bullet,
                    active_step_idx,
                    active_step_range,
                );
                sleep_ms(1200).await;
                stop_index = next_index;
            }
        });
    });

    let safe_idx = selected_idx().min(scenarios.len().saturating_sub(1));
    let scenario = scenarios[safe_idx];

    if !is_mounted {
        return rsx! {
            div { class: "bootcamp-widget bootcamp-inline-board-launcher", id: "{widget_id}",
                div { class: "bootcamp-inline-board-launcher-copy",
                    div { class: "bootcamp-inline-board-title-group",
                        span { class: "bootcamp-inline-board-kicker", "LIVE DUEL BOARD DEMO" }
                        span { class: "bootcamp-spotlight-tag", "{scenario.concept_tag}" }
                    }
                    h4 { class: "bootcamp-inline-board-title", "{title}" }
                    p { class: "bootcamp-spotlight-watch",
                        strong { "What to Watch: " }
                        "{scenario.what_to_watch}"
                    }
                }
                div { class: "bootcamp-inline-board-launcher-actions",
                    button {
                        r#type: "button",
                        class: "primary-btn bootcamp-inline-board-launch-btn",
                        onclick: move |_| active_show_all_board.set(Some(widget_id)),
                        "▶ Launch Animated Board"
                    }
                    Link {
                        to: Route::CardTab {
                            card_id: scenario.card_id,
                            tab: WorkspaceTab::Board,
                            q: String::new(),
                        },
                        class: "bootcamp-open-workspace-link bootcamp-spotlight-deeplink",
                        "Inspect Full Card Board →"
                    }
                }
            }
        };
    }

    rsx! {
        div { class: "bootcamp-widget bootcamp-spotlight", id: "{widget_id}",
            div { class: "bootcamp-inline-board-header",
                div { class: "bootcamp-inline-board-title-group",
                    span { class: "bootcamp-inline-board-kicker", "LIVE DUEL BOARD DEMO" }
                    h4 { class: "bootcamp-inline-board-title", "{title}" }
                }
                if show_all {
                    {
                        let epoch_for_collapse = Rc::clone(&playback_epoch);
                        rsx! {
                            button {
                                r#type: "button",
                                class: "bootcamp-inline-board-collapse",
                                onclick: move |_| {
                                    let (next_playing, next_epoch) = reconcile_inline_board_unmount(
                                        false,
                                        *is_playing.peek(),
                                        epoch_for_collapse.get(),
                                    );
                                    epoch_for_collapse.set(next_epoch);
                                    is_playing.set(next_playing);
                                    active_show_all_board.set(None);
                                },
                                "Collapse Board ✕"
                            }
                        }
                    }
                }
            }

            div {
                class: if scenarios.len() > 1 {
                    if scenarios.len() > 4 {
                        "bootcamp-tabbed-shell is-dense-tabs"
                    } else {
                        "bootcamp-tabbed-shell"
                    }
                } else {
                    "bootcamp-board-solo-shell"
                },
                if scenarios.len() > 1 {
                    div { class: "bootcamp-widget-tabs", role: "tablist", aria_label: "{title}",
                        for (i, sc) in scenarios.iter().enumerate() {
                            {
                                let is_sel = safe_idx == i;
                                let btn_cls = if is_sel {
                                    "bootcamp-tab-pill active"
                                } else {
                                    "bootcamp-tab-pill"
                                };
                                let epoch_for_click = Rc::clone(&playback_epoch);
                                let tracker_for_click = Rc::clone(&selection_tracker);
                                let signals_for_click = selection_signals;
                                rsx! {
                                    button {
                                        key: "{widget_id}-tab-{sc.id}",
                                        r#type: "button",
                                        role: "tab",
                                        "aria-selected": "{is_sel}",
                                        class: "{btn_cls}",
                                        onclick: move |_| {
                                            if i != safe_idx {
                                                tracker_for_click.borrow_mut().save_scenario(
                                                    scenarios[safe_idx].id,
                                                    signals_for_click.capture(),
                                                );
                                            }
                                            apply_inline_board_scenario_tab_selection(
                                                &epoch_for_click,
                                                selected_idx,
                                                i,
                                            );
                                        },
                                        "{sc.tab_label}"
                                    }
                                }
                            }
                        }
                    }
                }

                div {
                    class: if scenarios.len() > 1 { "bootcamp-tabpanel" } else { "bootcamp-board-solo-panel" },
                    role: if scenarios.len() > 1 { Some("tabpanel") } else { None },
                    div { class: "bootcamp-spotlight-caption",
                        div { class: "bootcamp-spotlight-meta",
                            div { class: "bootcamp-spotlight-tags",
                                span { class: "bootcamp-spotlight-tag", "{scenario.concept_tag}" }
                            }
                            p { class: "bootcamp-spotlight-watch",
                                strong { "What to Watch: " }
                                "{scenario.what_to_watch}"
                            }
                        }
                        Link {
                            to: Route::CardTab {
                                card_id: scenario.card_id,
                                tab: WorkspaceTab::Board,
                                q: String::new(),
                            },
                            class: "bootcamp-open-workspace-link bootcamp-spotlight-deeplink",
                            "Inspect Full Card Board →"
                        }
                    }

                    {
                        let compiled_guard = compiled.read();
                        if let Some(data) = compiled_guard.as_ref() {
                            rsx! {
                                div { class: "bootcamp-board-frame", "data-scenario": "{scenario.id}",
                                    DuelBoardView {
                                        visual_steps: Rc::clone(&data.visual_steps),
                                        active_step_idx,
                                        active_step_range,
                                        active_query,
                                        is_playing,
                                        selection_version: Some(selection_version),
                                        is_visible: true,
                                        card_index: Some(ctx.card_index),
                                        card_id: data.card.id,
                                        card_name: data.card.name.clone(),
                                        pendulum_step_count: data.pendulum_step_count,
                                        card_type: Some(data.card.card_type),
                                        link_markers: data.link_markers,
                                        effect_step_starts: Rc::clone(&data.effect_step_starts),
                                        document: Some(Rc::clone(&data.document)),
                                        gist: Some(Rc::clone(&data.gist)),
                                        board_meta: Some(Rc::clone(&data.board_meta)),
                                        active_effect_span: Some(active_effect_span),
                                        branch_step_filter: Some(branch_step_filter),
                                        active_passive_bullet: Some(active_passive_bullet),
                                        compact_embed: true,
                                        div {}
                                    }
                                }
                            }
                        } else {
                            rsx! {}
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// Module 04: Extra Deck & Pendulum Mastery (6 Single-Concept Lessons)
// ============================================================================

#[component]
fn ModuleSummoningView(
    current_lesson_idx: usize,
    show_all: bool,
    active_show_all_board: Signal<Option<&'static str>>,
) -> Element {
    let cur_idx = current_lesson_idx.min(MODULE4_LESSONS.len() - 1);
    let visible = |i: usize| show_all || cur_idx == i;

    rsx! {
        // Lesson 4.1 — Extra Deck Rules & Proper Summoning
        if visible(0) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 0,
                show_all,
                primary: rsx! {
                    ExtraDeckRulesDiagram {}
                    ProofCardStrip { entries: &MODULE4_ED_PROOFS, prefix: "m4-ed" }
                },
            }
        }

        // Lesson 4.2 — Fusion Summoning
        if visible(1) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 1,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-fusion-{ANATOMY_FUSION_CARD_ID}",
                        widget_id: "bootcamp-fusion-anatomy",
                        card_id: ANATOMY_FUSION_CARD_ID,
                        landmarks: &FUSION_ANATOMY_LANDMARKS,
                        default_idx: 4,
                        svg_id_prefix: "anatomy-fusion-",
                        list_aria_label: "7 Fusion Monster Card Landmarks",
                    }
                },
                bottom_stage: rsx! {
                    FusionFlowDiagram {}
                    ProofCardStrip { entries: &MODULE4_FUSION_PROOFS, prefix: "m4-fusion" }
                },
            }
        }

        // Lesson 4.3 — Synchro Summoning
        if visible(2) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 2,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-synchro-{ANATOMY_SYNCHRO_CARD_ID}",
                        widget_id: "bootcamp-synchro-anatomy",
                        card_id: ANATOMY_SYNCHRO_CARD_ID,
                        landmarks: &SYNCHRO_ANATOMY_LANDMARKS,
                        default_idx: 3,
                        svg_id_prefix: "anatomy-synchro-",
                        list_aria_label: "6 Synchro Monster Card Landmarks",
                    }
                    SynchroMathDiagram {}
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE4_SYNCHRO_PROOFS, prefix: "m4-synchro" }
                },
            }
        }

        // Lesson 4.4 — Xyz Summoning & Overlay Materials
        if visible(3) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 3,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-xyz-{ANATOMY_XYZ_CARD_ID}",
                        widget_id: "bootcamp-xyz-anatomy",
                        card_id: ANATOMY_XYZ_CARD_ID,
                        landmarks: &XYZ_ANATOMY_LANDMARKS,
                        default_idx: 1,
                        svg_id_prefix: "anatomy-xyz-",
                        list_aria_label: "6 Xyz Monster Card Landmarks",
                    }
                    XyzOverlayRulesDiagram {}
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE4_XYZ_PROOFS, prefix: "m4-xyz" }
                    InlineBoardDemo {
                        widget_id: "inline-board-4-4",
                        title: "Live Duel Board: Xyz Overlay Attach & Non-Target Send",
                        scenarios: &INLINE_BOARD_XYZ_OVERLAY,
                        show_all,
                        active_show_all_board,
                    }
                },
            }
        }

        // Lesson 4.5 — Link Summoning, EMZ & Co-Linking
        if visible(4) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 4,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-link-{ANATOMY_LINK_CARD_ID}",
                        widget_id: "bootcamp-link-anatomy",
                        card_id: ANATOMY_LINK_CARD_ID,
                        landmarks: &LINK_ANATOMY_LANDMARKS,
                        default_idx: 1,
                        svg_id_prefix: "anatomy-link-",
                        list_aria_label: "6 Link Monster Card Landmarks",
                    }
                    BootcampSvgFigure {
                        src: "/bootcamp/link-emz-colinking.svg",
                        alt: "Diagram showing a Link Monster in the Extra Monster Zone unlocking Main Monster Zones with red directional arrows, Co-Linked bidirectional arrows, and Link Climbing math.",
                        width: 760,
                        height: 285,
                    }
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE4_LINK_PROOFS, prefix: "m4-link" }
                },
            }
        }

        // Lesson 4.6 — Pendulum Summoning & Face-Up Extra Deck
        if visible(5) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Summoning,
                lessons: &MODULE4_LESSONS,
                lesson_idx: 5,
                show_all,
                primary: rsx! {
                    CardAnatomyShowcase {
                        key: "anatomy-pendulum-{ANATOMY_PENDULUM_CARD_ID}",
                        widget_id: "bootcamp-pendulum-anatomy",
                        card_id: ANATOMY_PENDULUM_CARD_ID,
                        landmarks: &PENDULUM_ANATOMY_LANDMARKS,
                        default_idx: 2,
                        svg_id_prefix: "anatomy-pendulum-",
                        list_aria_label: "7 Pendulum Monster Card Landmarks",
                    }
                    PendulumScalesDiagram {}
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE4_PENDULUM_PROOFS, prefix: "m4-pend" }
                },
            }
        }
    }
}

// ============================================================================
// Module 05: Removal, Protections & Competitive Rulings
// ============================================================================

#[component]
fn ModuleRulingsView(
    current_lesson_idx: usize,
    show_all: bool,
    active_show_all_board: Signal<Option<&'static str>>,
) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let cur_idx = current_lesson_idx.min(MODULE5_LESSONS.len() - 1);
    let visible = |i: usize| show_all || cur_idx == i;

    rsx! {
        // Lesson 5.1 — The Removal Hierarchy: Why Removal Types Differ
        if visible(0) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 0,
                show_all,
                primary: rsx! {
                    RemovalHierarchyDiagram {}
                },
                bottom_stage: rsx! {
                    div { class: "bootcamp-removal-strip",
                        for item in REMOVAL_PROOF_CARDS.iter() {
                            if let Some(card) = idx_rc.get_card(item.card_id) {
                                div {
                                    key: "removal-proof-{item.slug}",
                                    class: "bootcamp-proof-item",
                                    div { class: "bootcamp-proof-caption",
                                        div { class: "bootcamp-removal-head",
                                            span { class: "bootcamp-proof-tag", "{item.rung}" }
                                            strong { class: "bootcamp-removal-label", "{item.label}" }
                                        }
                                        span { class: "bootcamp-proof-note", "{item.note}" }
                                    }
                                    CardTileView {
                                        card: CardSummary::from(card),
                                        variant: CardTileVariant::RequirementPill,
                                        load_artwork: true,
                                        to: Route::Card {
                                            card_id: item.card_id,
                                            q: String::new(),
                                        },
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }

        // Lesson 5.2 — Boss Protections & How to Beat Them
        if visible(1) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 1,
                show_all,
                primary: rsx! {
                    BossProtectionsDiagram {}
                },
                bottom_stage: rsx! {
                    ProtectionCardsGrid {
                        entries: &PROTECTION_FLOODGATE_CARDS[..3],
                        key_prefix: "prot-card",
                        counter_label: "",
                    }
                },
            }
        }

        // Lesson 5.3 — Floodgates, Lingering Locks & Conditions
        if visible(2) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 2,
                show_all,
                primary: rsx! {
                    FloodgatesConditionsDiagram {}
                    ProtectionCardsGrid {
                        entries: &PROTECTION_FLOODGATE_CARDS[3..],
                        key_prefix: "flood-card",
                        counter_label: "How to Play Around It: ",
                    }
                },
                bottom_stage: rsx! {
                    InlineBoardDemo {
                        widget_id: "inline-board-5-3",
                        title: "Live Duel Board: Turn-Long Effects & Locks",
                        scenarios: &INLINE_BOARD_FLOODGATES,
                        show_all,
                        active_show_all_board,
                    }
                },
            }
        }

        // Lesson 5.4 — Hand Traps & Counterplay
        if visible(3) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 3,
                show_all,
                primary: rsx! {
                    HandTrapChokepointsDiagram {}
                    div { class: "bootcamp-handtrap-roles-grid",
                        for role in HANDTRAP_ROLE_CARDS.iter() {
                            div {
                                key: "ht-role-{role.id}",
                                class: "bootcamp-handtrap-role-card",
                                div { class: "bootcamp-protection-head",
                                    span { class: "bootcamp-protection-cat", "{role.badge}" }
                                    h4 { "{role.title}" }
                                }
                                p { class: "bootcamp-protection-summary", "{role.summary}" }
                                p { class: "bootcamp-protection-counter",
                                    strong { "When to Fire: " }
                                    "{role.when_to_fire}"
                                }
                                div { class: "bootcamp-handtrap-examples",
                                    for &(card_name, card_id) in role.examples.iter() {
                                        span {
                                            key: "ht-ex-{role.id}-{card_id}",
                                            class: "bootcamp-inline-card-wrap",
                                            onmouseenter: move |evt| {
                                                if !crate::bridge::is_coarse_touch_environment() {
                                                    if let Some(sig) = hovered_card {
                                                        let coords = evt.client_coordinates();
                                                        show_hover_card_signal(sig, card_id, coords.x, coords.y);
                                                    }
                                                }
                                            },
                                            onmouseleave: move |_| {
                                                if let Some(sig) = hovered_card {
                                                    clear_hover_card_signal(sig);
                                                }
                                            },
                                            Link {
                                                to: Route::Card {
                                                    card_id,
                                                    q: String::new(),
                                                },
                                                class: "bootcamp-inline-card-mention",
                                                "data-card-id": "{card_id}",
                                                "data-hover-card-id": "{card_id}",
                                                onclick: move |_| {
                                                    if let Some(sig) = hovered_card {
                                                        clear_hover_card_signal(sig);
                                                    }
                                                },
                                                "{card_name}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    ProofCardStrip { entries: &MODULE5_HANDTRAP_COUNTER_PROOFS, prefix: "m5-ht-counter" }
                },
                bottom_stage: rsx! {
                    InlineBoardDemo {
                        widget_id: "inline-board-5-4",
                        title: "Live Duel Board: Hand Traps in Action",
                        scenarios: &INLINE_BOARD_HAND_TRAPS,
                        show_all,
                        active_show_all_board,
                    }
                },
            }
        }

        // Lesson 5.5 — Once-Per-Turn (OPT) Limits: Soft, Hard, Chain & Duel
        if visible(4) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 4,
                show_all,
                primary: rsx! {
                    OptTaxonomyDiagram {}
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE5_OPT_PROOFS, prefix: "m5-opt" }
                },
            }
        }

        // Lesson 5.6 — Activation vs. Effect (& Negate Activation vs. Negate Effect)
        if visible(5) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 5,
                show_all,
                primary: rsx! {
                    ActivationVsEffectDiagram {}
                    ProofCardStrip { entries: &MODULE5_ACTIVATION_EFFECT_PROOFS, prefix: "m5-act-eff" }
                },
            }
        }

        // Lesson 5.7 — Summon Negation Windows: Inherent vs. Effect Summons
        if visible(6) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 6,
                show_all,
                primary: rsx! {
                    SummonNegationWindowsDiagram {}
                    ProofCardStrip { entries: &MODULE5_SUMMON_NEGATE_PROOFS, prefix: "m5-summon-neg" }
                },
            }
        }

        // Lesson 5.8 — Leaving the Field, Trigger Location & Card-State Resets
        if visible(7) {
            LessonSplitFrame {
                chapter: BootcampChapterKey::Rulings,
                lessons: &MODULE5_LESSONS,
                lesson_idx: 7,
                show_all,
                primary: rsx! {
                    TriggerStateResetsDiagram {}
                    ProofCardStrip { entries: &MODULE5_STATE_RESET_PROOFS[..2], prefix: "m5-state-reset-a" }
                },
                bottom_stage: rsx! {
                    ProofCardStrip { entries: &MODULE5_STATE_RESET_PROOFS[2..], prefix: "m5-state-reset-b" }
                },
            }
        }
    }
}

#[component]
fn ProtectionCardsGrid(
    entries: &'static [ProtectionFloodgateCard],
    key_prefix: &'static str,
    counter_label: &'static str,
) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();

    rsx! {
        div { class: "bootcamp-protections-grid",
            for entry in entries.iter() {
                div {
                    key: "{key_prefix}-{entry.id}",
                    class: "bootcamp-protection-card",
                    div { class: "bootcamp-protection-head",
                        span { class: "bootcamp-protection-cat", "{entry.category}" }
                        h4 { "{entry.title}" }
                    }
                    p { class: "bootcamp-protection-summary", "{entry.summary}" }
                    if !counter_label.is_empty() {
                        p { class: "bootcamp-protection-counter",
                            strong { "{counter_label}" }
                            "{entry.counterplay}"
                        }
                    }
                    if let Some(card) = idx_rc.get_card(entry.card_id) {
                        div { class: "bootcamp-protection-tile",
                            CardTileView {
                                card: CardSummary::from(card),
                                variant: CardTileVariant::RequirementPill,
                                load_artwork: true,
                                to: Route::Card {
                                    card_id: entry.card_id,
                                    q: String::new(),
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// Module 06: Searchable Interactive Yu-Gi-Oh! Glossary (140 Terms)
// ============================================================================

#[component]
fn GlossaryFieldGuide(initial_query: String) -> Element {
    let ctx = use_context::<AppContext>();
    let idx_rc = ctx.card_index.read().clone();
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();

    let mut search_query = use_signal(|| initial_query.clone());
    let mut selected_category = use_signal(|| GlossaryCategory::All);
    let mut tracked_initial_query = use_signal(|| initial_query.clone());
    if *tracked_initial_query.peek() != initial_query {
        tracked_initial_query.set(initial_query.clone());
        search_query.set(initial_query);
        selected_category.set(GlossaryCategory::All);
    }

    let filtered = use_memo(move || {
        let q = search_query();
        let cat = selected_category();
        filter_glossary_terms(&q, cat)
    });

    let cur_query = search_query();
    let cur_cat = selected_category();
    let visible_terms = filtered.read();
    let total_terms = GLOSSARY_TERMS.len();

    rsx! {
        section { class: "bootcamp-section bootcamp-glossary-section", id: "bootcamp-sec-5",
            div { class: "bootcamp-glossary-controls",
                div { class: "bootcamp-glossary-search-row",
                    div { class: "bootcamp-glossary-search-wrap",
                        input {
                            id: "bootcamp-glossary-search",
                            class: "bootcamp-glossary-search-input",
                            r#type: "search",
                            value: "{cur_query}",
                            placeholder: "Search terms, slang, or abbreviations (e.g. dump, spin, omni-negate, HOPT, EMZ)...",
                            aria_label: "Search Yu-Gi-Oh! glossary and shorthand",
                            oninput: move |evt| {
                                search_query.set(evt.value());
                            },
                        }
                        if !cur_query.is_empty() {
                            button {
                                r#type: "button",
                                class: "bootcamp-glossary-clear-btn",
                                aria_label: "Clear glossary search",
                                onclick: move |_| search_query.set(String::new()),
                                "✕"
                            }
                        }
                    }
                    span { class: "bootcamp-glossary-count", role: "status", aria_live: "polite",
                        "Showing {visible_terms.len()} of {total_terms} terms"
                    }
                }

                div { class: "bootcamp-glossary-chips", role: "group", aria_label: "Filter glossary by category",
                    for cat in GlossaryCategory::ALL.iter().copied() {
                        {
                            let is_active = cur_cat == cat;
                            let count = count_glossary_terms_in_category(cat);
                            let chip_cls = if is_active {
                                "bootcamp-glossary-chip active"
                            } else {
                                "bootcamp-glossary-chip"
                            };
                            rsx! {
                                button {
                                    key: "gloss-cat-{cat.css_slug()}",
                                    r#type: "button",
                                    class: "{chip_cls}",
                                    "aria-pressed": "{is_active}",
                                    onclick: move |_| selected_category.set(cat),
                                    span { "{cat.label()}" }
                                    span { class: "bootcamp-glossary-chip-count", "{count}" }
                                }
                            }
                        }
                    }
                }
            }

            if visible_terms.is_empty() {
                div { class: "bootcamp-glossary-empty", role: "status",
                    h4 { "No matching terms found" }
                    p {
                        if !cur_query.trim().is_empty() {
                            "No glossary entries matched \"{cur_query.trim()}\" in {cur_cat.label()}."
                        } else {
                            "No glossary entries matched {cur_cat.label()}."
                        }
                    }
                    button {
                        r#type: "button",
                        class: "primary-btn bootcamp-glossary-reset-btn",
                        onclick: move |_| {
                            search_query.set(String::new());
                            selected_category.set(GlossaryCategory::All);
                        },
                        "Reset Filters"
                    }
                }
            } else {
                div { class: "bootcamp-glossary-grid",
                    for entry in visible_terms.iter().copied() {
                        {
                            let cat_slug = entry.category.css_slug();
                            let example_card = entry
                                .example_card_id
                                .and_then(|cid| idx_rc.get_card(cid).map(|c| (cid, c)));
                            rsx! {
                                article {
                                    key: "term-{entry.id}",
                                    class: "bootcamp-term-card term-cat-{cat_slug}",
                                    "data-term-id": "{entry.id}",
                                    div { class: "bootcamp-term-head",
                                        div { class: "bootcamp-term-title-row",
                                            h4 { class: "bootcamp-term-title", "{entry.term}" }
                                        }
                                        if !entry.aliases.is_empty() {
                                            div { class: "bootcamp-term-aliases",
                                                for alias in entry.aliases.iter() {
                                                    span { key: "alias-{entry.id}-{alias}", class: "bootcamp-term-alias", "{alias}" }
                                                }
                                            }
                                        }
                                    }

                                    div { class: "bootcamp-term-cue-row",
                                        span { class: "bootcamp-term-cue", "{entry.visual_cue}" }
                                        span { class: "bootcamp-term-where", "{entry.app_where}" }
                                    }

                                    p { class: "bootcamp-term-summary", "{entry.summary}" }

                                    div { class: "bootcamp-term-footer",
                                        if let Some((cid, card)) = example_card {
                                            {
                                                let (frame_tag, frame_slug) =
                                                    describe_frame_tag_and_slug(card.card_type.bits());
                                                rsx! {
                                                    span {
                                                        class: "bootcamp-term-card-hover-wrap",
                                                        onmouseenter: move |evt| {
                                                            if !crate::bridge::is_coarse_touch_environment() {
                                                                if let Some(sig) = hovered_card {
                                                                    let coords = evt.client_coordinates();
                                                                    show_hover_card_signal(sig, cid, coords.x, coords.y);
                                                                }
                                                            }
                                                        },
                                                        onmouseleave: move |_| {
                                                            if let Some(sig) = hovered_card {
                                                                clear_hover_card_signal(sig);
                                                            }
                                                        },
                                                        Link {
                                                            to: Route::Card {
                                                                card_id: cid,
                                                                q: String::new(),
                                                            },
                                                            class: "bootcamp-term-card-link",
                                                            "data-card-id": "{cid}",
                                                            "data-hover-card-id": "{cid}",
                                                            onclick: move |_| {
                                                                if let Some(sig) = hovered_card {
                                                                    clear_hover_card_signal(sig);
                                                                }
                                                            },
                                                            span { class: "bootcamp-term-frame-dot frame-dot-{frame_slug}", title: "{frame_tag}" }
                                                            span { class: "bootcamp-term-card-name", "{card.name}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if let Some((ch, lesson_slug)) = entry.related_lesson {
                                            if let Some(meta) = lesson_meta_by_slug(ch, lesson_slug) {
                                                Link {
                                                    to: Route::BootcampLesson {
                                                        chapter: ch,
                                                        lesson: lesson_slug.to_string(),
                                                        q: String::new(),
                                                    },
                                                    class: "bootcamp-term-module-link",
                                                    "Lesson {meta.code} →"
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
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use dioxus::prelude::*;

    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::gist::extract_card_gist;
    use ygo_psct_core::types::Span;
    use ygo_psct_core::visualizer::VisualStep;

    use super::{
        apply_inline_board_scenario_tab_selection, inline_board_default_playing,
        inline_board_is_mounted, reconcile_inline_board_unmount,
        sync_inline_board_scenario_selection, InlineBoardDemo, InlineBoardSelectionAction,
        InlineBoardSelectionSignals, InlineBoardSelectionState, InlineBoardSelectionTracker,
        BOARD_SPOTLIGHT_SCENARIOS,
    };
    use crate::components::duel_board::{
        next_looping_stop_index, resolve_autoplay_stops, resolve_effect_entry_selection_at_stop,
        resolve_initial_card_entry_selection, resolve_or_compute_board_meta_cached,
        BoardMetaCacheEntry, PassiveBulletSelection, PlaythroughStop,
    };

    #[test]
    fn embedded_board_defaults_paused_and_unmount_preserves_play_state_while_cancelling_loop() {
        assert!(
            !inline_board_default_playing(),
            "embedded Bootcamp board views must default to PAUSED (▶ Play Steps)"
        );
        // Unmount/collapse cancels any in-flight loop via the epoch bump while preserving the
        // user's explicit paused/playing choice across same-route Show All/Focused toggles.
        let (playing_after, epoch_after) = reconcile_inline_board_unmount(false, true, 3);
        assert!(playing_after);
        assert_ne!(epoch_after, 3);
        let (paused_after, paused_epoch) = reconcile_inline_board_unmount(false, false, 3);
        assert!(!paused_after);
        assert_ne!(paused_epoch, 3);
    }

    #[test]
    fn inline_board_demo_starts_paused_with_animations_active_in_dom() {
        use crate::app::AppContext;
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;

        #[component]
        fn InlineBoardDemoHarness() -> Element {
            let _ctx = AppContext::use_test_context_provider();
            let active_show_all_board = use_signal(|| None::<&'static str>);
            rsx! {
                InlineBoardDemo {
                    widget_id: "test-inline-board",
                    title: "Test Inline Board",
                    scenarios: &BOARD_SPOTLIGHT_SCENARIOS,
                    show_all: false,
                    active_show_all_board,
                }
            }
        }

        let mut vdom = VirtualDom::new(InlineBoardDemoHarness);
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        let play_btn = dom
            .find_by_attr(0, "id", Some("play-all-steps-btn"))
            .first()
            .copied()
            .expect("InlineBoardDemo must render #play-all-steps-btn");
        assert_eq!(
            dom.node_text(play_btn),
            "▶ Play Steps",
            "InlineBoardDemo must default to PAUSED"
        );
        assert_eq!(dom.attr(play_btn, "disabled"), None);
        let tab_pills = dom.find_by_class(0, "bootcamp-tab-pill");
        assert!(
            tab_pills.len() >= 2,
            "InlineBoardDemo must render scenario tabs for regression coverage"
        );
        for &pill in &tab_pills {
            assert!(
                dom.listeners(pill).contains(&"click"),
                "scenario tab must register a click listener"
            );
        }
        let svg = dom
            .find_by_attr(0, "id", Some("duel-board-svg"))
            .first()
            .copied()
            .expect("InlineBoardDemo must render #duel-board-svg");
        assert!(
            dom.attr(svg, "class")
                .unwrap_or("")
                .split_whitespace()
                .any(|tok| tok == "duel-board-motion-active"),
            "paused InlineBoardDemo must keep board animations active"
        );
        let indefinite = ["animate", "animateMotion", "animateTransform", "set"]
            .iter()
            .flat_map(|tag| dom.find_by_tag(0, tag))
            .filter(|&id| dom.attr(id, "repeatCount") == Some("indefinite"))
            .count();
        assert!(
            indefinite > 0,
            "paused InlineBoardDemo must keep live looping SMIL VFX"
        );
    }

    #[test]
    fn inline_board_scenario_selection_preserves_paused_state_and_bumps_epoch() {
        use crate::app::AppContext;
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;

        let snap = Rc::new(RefCell::new((false, 7u64, 0usize)));
        let snap_in = Rc::clone(&snap);

        #[derive(Props, Clone)]
        struct ScenarioSelectionHarnessProps {
            snap: Rc<RefCell<(bool, u64, usize)>>,
        }
        impl PartialEq for ScenarioSelectionHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.snap, &other.snap)
            }
        }

        #[component]
        fn ScenarioSelectionHarness(props: ScenarioSelectionHarnessProps) -> Element {
            let _ctx = AppContext::use_test_context_provider();
            let is_playing = use_signal(|| false);
            let selected_idx = use_signal(|| 0usize);
            let playback_epoch = use_hook(|| Rc::new(Cell::new(7u64)));
            // Simulate an explicit Pause, then scenario-tab selection through the exact handler
            // helper used by InlineBoardDemo's onclick closure.
            let mut is_playing_sig = is_playing;
            is_playing_sig.set(false);
            apply_inline_board_scenario_tab_selection(&playback_epoch, selected_idx, 1);
            *props.snap.borrow_mut() = (is_playing(), playback_epoch.get(), selected_idx());
            rsx! { div { "scenario" } }
        }

        let mut vdom = VirtualDom::new_with_props(
            ScenarioSelectionHarness,
            ScenarioSelectionHarnessProps { snap: snap_in },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        let (playing, epoch, idx) = *snap.borrow();
        assert!(
            !playing,
            "scenario tab selection must preserve explicit Pause"
        );
        assert_ne!(epoch, 7, "scenario tab selection must bump playback epoch");
        assert_eq!(
            idx, 1,
            "scenario tab selection must update the selected scenario"
        );
    }

    #[test]
    fn embedded_board_scenarios_resolve_looping_stops_after_selection_sync() {
        // Mirrors the post-sync selection resolution used by InlineBoardDemo's autoplay
        // effect: every Bootcamp lab scenario must resolve its own non-empty looping
        // stop sequence (and never keep a stale previous-scenario stop list).
        let index = CardIndex::cached_corpus_index();
        let mut previous_first_stops: Option<Vec<PlaythroughStop>> = None;
        for scenario in BOARD_SPOTLIGHT_SCENARIOS {
            let card = index
                .get_card(scenario.card_id)
                .unwrap_or_else(|| panic!("scenario {} card missing", scenario.id))
                .clone();
            let doc = Rc::new(ygo_psct_core::compile_card(&card, Some(index)));
            let steps: Rc<[VisualStep]> = Rc::from(
                doc.all_visual_steps()
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            let gist = Rc::new(extract_card_gist(&card, &doc, &steps));
            let cache = RefCell::new(None::<BoardMetaCacheEntry>);
            let meta = resolve_or_compute_board_meta_cached(
                &cache,
                Some(&doc),
                Some(&gist),
                &steps,
                Some(card.card_type),
                None,
            );
            let needs_filter = meta.actionable_tabs.len() >= 2;
            let (pin_span, entry) =
                if let Some(tab) = meta.actionable_tabs.get(scenario.initial_effect_index) {
                    let entry = resolve_effect_entry_selection_at_stop(
                        &steps,
                        &meta.modal_groups,
                        Some(tab.block_span),
                        tab.step_start,
                        tab.step_count,
                        scenario.initial_stop_offset,
                    );
                    let pin = if needs_filter {
                        Some(tab.block_span)
                    } else {
                        entry.entry_passive_bullet().map(|_| tab.block_span)
                    };
                    (pin, entry)
                } else {
                    let (pin, entry, _) = resolve_initial_card_entry_selection(&steps, &meta);
                    (pin, entry)
                };
            let filter: Option<Vec<usize>> = (needs_filter && !entry.visible_indices.is_empty())
                .then(|| entry.visible_indices.clone());
            let (range, idx) = match entry.entry_stop {
                Some(PlaythroughStop::Frame(first, count)) => ((first, count), Some(first)),
                _ => ((0, 0), None),
            };
            let stops = resolve_autoplay_stops(
                &steps,
                Some(&meta),
                pin_span,
                range,
                idx,
                filter.as_deref(),
            );
            assert!(
                !stops.is_empty(),
                "scenario {} must resolve loopable autoplay stops after selection sync",
                scenario.id
            );
            // The continuous loop must visit every resolved stop, wrapping back to 0.
            let mut seen = vec![false; stops.len()];
            let mut current = 0usize;
            seen[current] = true;
            while let Some(next) = next_looping_stop_index(current, stops.len()) {
                if next == 0 {
                    break;
                }
                seen[next] = true;
                current = next;
            }
            assert!(
                seen.iter().all(|&visited| visited),
                "scenario {} loop must visit every stop exactly once per cycle",
                scenario.id
            );
            if matches!(scenario.id, "boomerang" | "column") {
                assert!(
                    stops.len() >= 2,
                    "scenario {} must cycle multiple steps (got {:?})",
                    scenario.id,
                    stops
                );
                assert_ne!(
                    previous_first_stops.as_deref(),
                    Some(stops.as_slice()),
                    "scenario {} must resolve its own stops, not a previous scenario's",
                    scenario.id
                );
            }
            previous_first_stops = Some(stops);
        }
    }

    #[test]
    fn inline_board_selection_tracker_preserves_remount_and_restores_per_scenario_selection() {
        let mut tracker = InlineBoardSelectionTracker::default();
        assert_eq!(
            tracker.select_scenario("spin"),
            InlineBoardSelectionAction::ApplyInitial
        );
        // Same-scenario re-entry (Show All -> Focused Lesson remount) must not reset selection.
        assert_eq!(
            tracker.select_scenario("spin"),
            InlineBoardSelectionAction::Preserve
        );

        let advanced = InlineBoardSelectionState {
            active_step_idx: Some(3),
            active_step_range: (3, 1),
            active_effect_span: Some(Span::new(10, 20)),
            branch_step_filter: Some(Rc::<[usize]>::from([1usize, 2, 3])),
            active_passive_bullet: None,
        };
        tracker.save_scenario("spin", advanced.clone());
        assert_eq!(
            tracker.select_scenario("omni"),
            InlineBoardSelectionAction::ApplyInitial
        );
        let omni_selection = InlineBoardSelectionState {
            active_step_idx: Some(1),
            active_step_range: (1, 2),
            active_effect_span: Some(Span::new(30, 40)),
            branch_step_filter: Some(Rc::<[usize]>::from([4usize, 5])),
            active_passive_bullet: None,
        };
        tracker.save_scenario("omni", omni_selection.clone());

        // Returning to a previously visited scenario restores its own selected step/scope.
        assert_eq!(
            tracker.select_scenario("spin"),
            InlineBoardSelectionAction::Restore(advanced)
        );
        assert_eq!(
            tracker.select_scenario("omni"),
            InlineBoardSelectionAction::Restore(omni_selection)
        );

        tracker.reset();
        assert_eq!(
            tracker.select_scenario("spin"),
            InlineBoardSelectionAction::ApplyInitial
        );
    }

    #[test]
    fn inline_board_selection_sync_preserves_step_across_remount_and_tab_roundtrip() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;

        type SelectionOp = Box<dyn FnMut(usize)>;

        #[derive(Props, Clone)]
        struct SelectionSyncHarnessProps {
            snapshot: Rc<RefCell<InlineBoardSelectionState>>,
            op: Rc<RefCell<Option<SelectionOp>>>,
        }
        impl PartialEq for SelectionSyncHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.snapshot, &other.snapshot) && Rc::ptr_eq(&self.op, &other.op)
            }
        }

        #[component]
        fn SelectionSyncHarness(props: SelectionSyncHarnessProps) -> Element {
            let mut active_step_idx = use_signal(|| Some(0usize));
            let mut active_step_range = use_signal(|| (0usize, 0usize));
            let mut active_effect_span = use_signal(|| None::<Span>);
            let mut branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
            let active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
            let signals = InlineBoardSelectionSignals {
                active_step_idx,
                active_step_range,
                active_effect_span,
                branch_step_filter,
                active_passive_bullet,
            };
            let tracker =
                use_hook(|| Rc::new(RefCell::new(InlineBoardSelectionTracker::default())));
            *props.snapshot.borrow_mut() = signals.capture();

            let snapshot = Rc::clone(&props.snapshot);
            let tracker_for_op = Rc::clone(&tracker);
            *props.op.borrow_mut() = Some(Box::new(move |op: usize| {
                match op {
                    0 => {
                        let changed = sync_inline_board_scenario_selection(
                            &mut tracker_for_op.borrow_mut(),
                            "spin",
                            signals,
                            || {
                                signals.restore(&InlineBoardSelectionState {
                                    active_step_idx: Some(1),
                                    active_step_range: (1, 1),
                                    active_effect_span: Some(Span::new(0, 1)),
                                    branch_step_filter: None,
                                    active_passive_bullet: None,
                                });
                            },
                        );
                        assert!(changed, "first scenario selection applies its entry stop");
                    }
                    1 => {
                        active_step_idx.set(Some(3));
                        active_step_range.set((3, 1));
                        active_effect_span.set(Some(Span::new(4, 8)));
                        branch_step_filter.set(Some(Rc::<[usize]>::from([1usize, 2, 3])));
                    }
                    2 => {
                        let changed = sync_inline_board_scenario_selection(
                            &mut tracker_for_op.borrow_mut(),
                            "spin",
                            signals,
                            || panic!("same-scenario remount must not re-apply its entry stop"),
                        );
                        assert!(
                            !changed,
                            "same-scenario remount preserves selection unchanged"
                        );
                    }
                    3 => {
                        tracker_for_op
                            .borrow_mut()
                            .save_scenario("spin", signals.capture());
                        let changed = sync_inline_board_scenario_selection(
                            &mut tracker_for_op.borrow_mut(),
                            "omni",
                            signals,
                            || {
                                signals.restore(&InlineBoardSelectionState {
                                    active_step_idx: Some(0),
                                    active_step_range: (0, 1),
                                    active_effect_span: Some(Span::new(1, 2)),
                                    branch_step_filter: Some(Rc::<[usize]>::from([0usize])),
                                    active_passive_bullet: None,
                                });
                            },
                        );
                        assert!(
                            changed,
                            "first visit to a new scenario applies its entry stop"
                        );
                    }
                    4 => {
                        tracker_for_op
                            .borrow_mut()
                            .save_scenario("omni", signals.capture());
                        let changed = sync_inline_board_scenario_selection(
                            &mut tracker_for_op.borrow_mut(),
                            "spin",
                            signals,
                            || {
                                panic!("returning to a visited scenario must restore its saved selection")
                            },
                        );
                        assert!(
                            changed,
                            "returning to a visited scenario restores saved selection"
                        );
                    }
                    _ => {}
                }
                *snapshot.borrow_mut() = signals.capture();
            }));
            rsx! { div { "selection-sync" } }
        }

        let snapshot = Rc::new(RefCell::new(InlineBoardSelectionState {
            active_step_idx: None,
            active_step_range: (0, 0),
            active_effect_span: None,
            branch_step_filter: None,
            active_passive_bullet: None,
        }));
        let op: Rc<RefCell<Option<SelectionOp>>> = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            SelectionSyncHarness,
            SelectionSyncHarnessProps {
                snapshot: Rc::clone(&snapshot),
                op: Rc::clone(&op),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let run_op = |vdom: &mut VirtualDom,
                      dom: &mut TestDom,
                      op: &Rc<RefCell<Option<SelectionOp>>>,
                      kind: usize| {
            vdom.in_scope(dioxus::dioxus_core::ScopeId::ROOT, || {
                if let Some(cb) = op.borrow_mut().as_mut() {
                    cb(kind);
                }
            });
            vdom.render_immediate(dom);
            vdom.render_immediate(dom);
        };

        run_op(&mut vdom, &mut dom, &op, 0);
        assert_eq!(snapshot.borrow().active_step_idx, Some(1));
        run_op(&mut vdom, &mut dom, &op, 1);
        assert_eq!(snapshot.borrow().active_step_idx, Some(3));

        // Step 3 must survive a same-scenario unmount/remount (Show All -> Focused Lesson).
        run_op(&mut vdom, &mut dom, &op, 2);
        let after_remount = snapshot.borrow().clone();
        assert_eq!(after_remount.active_step_idx, Some(3));
        assert_eq!(after_remount.active_step_range, (3, 1));
        assert_eq!(after_remount.active_effect_span, Some(Span::new(4, 8)));
        assert_eq!(
            after_remount.branch_step_filter.as_deref(),
            Some(&[1usize, 2, 3][..])
        );

        // Switching to a fresh scenario applies its entry stop; returning restores spin's step 3.
        run_op(&mut vdom, &mut dom, &op, 3);
        assert_eq!(snapshot.borrow().active_step_idx, Some(0));
        run_op(&mut vdom, &mut dom, &op, 4);
        let restored = snapshot.borrow().clone();
        assert_eq!(restored.active_step_idx, Some(3));
        assert_eq!(restored.active_step_range, (3, 1));
        assert_eq!(restored.active_effect_span, Some(Span::new(4, 8)));
        assert_eq!(
            restored.branch_step_filter.as_deref(),
            Some(&[1usize, 2, 3][..])
        );
    }

    #[test]
    fn inline_board_mount_and_autoplay_cancellation_invariants() {
        // Focused mode: always mounted regardless of active_show_all_board.
        assert!(inline_board_is_mounted(false, None, "inline-board-1-5"));
        assert!(inline_board_is_mounted(
            false,
            Some("inline-board-1-6"),
            "inline-board-1-5"
        ));

        // Show All mode: strict mutual exclusion by widget_id.
        assert!(!inline_board_is_mounted(true, None, "inline-board-1-5"));
        assert!(inline_board_is_mounted(
            true,
            Some("inline-board-1-5"),
            "inline-board-1-5"
        ));
        assert!(!inline_board_is_mounted(
            true,
            Some("inline-board-1-6"),
            "inline-board-1-5"
        ));

        // Mounted state preserves playback state and epoch.
        assert_eq!(reconcile_inline_board_unmount(true, true, 7), (true, 7));
        assert_eq!(reconcile_inline_board_unmount(true, false, 7), (false, 7));

        // Unmounting/collapsing cancels any sleeping loop via the epoch bump while preserving
        // the user's explicit paused/playing choice across same-route remount toggles.
        let (playing_after, epoch_after) = reconcile_inline_board_unmount(false, true, 7);
        assert!(playing_after);
        assert_ne!(epoch_after, 7);
        assert_eq!(epoch_after, 8);

        // Unmounting even while paused bumps epoch safely (including wrapping u64::MAX).
        assert_eq!(
            reconcile_inline_board_unmount(false, false, u64::MAX),
            (false, 0)
        );
    }
}
