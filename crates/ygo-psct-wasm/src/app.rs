use crate::bootcamp_data::BootcampChapterKey;
use crate::bridge::{
    await_popularity_fetch, blur_active_element, blur_explorer_search_input,
    click_active_expand_section_btn, click_board_scrubber_endpoint, click_element_by_id,
    click_modal_branch_tab, consume_pending_open_browse_modal,
    consume_pending_open_shortcuts_modal, focus_and_seed_modal_search_input,
    focus_explorer_search_input, focus_explorer_search_input_with_select, focus_input_with_select,
    focus_modal_grid_tile, focus_shortcuts_modal, is_active_element_editable,
    load_browse_session_state, measure_grid_layout_from_dom, read_modal_grid_focus_state,
    register_global_shortcut_callback, register_grid_resize_callback, register_hover_callbacks,
    register_spa_navigate_callback, restore_expanded_section_dialog_focus,
    restore_shortcuts_trigger_focus, save_browse_session_state, schedule_idle_callback, sleep_ms,
    start_cached_local_popularity_fetch, start_local_popularity_fetch,
    sync_home_landing_visibility,
};
use crate::components::bootcamp::{BootcampOverviewView, BootcampView};
use crate::components::card_dossier::CardDossierView;
use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, CardHoverPreviewView, HoveredCardState,
};
use crate::components::card_svg::CardSvgView;
use crate::components::card_tile::{CardListLoadingView, CardTileVariant, CardTileView};
use crate::components::duel_board::{
    collect_effect_step_starts, count_pendulum_visual_steps, resolve_or_compute_board_meta_cached,
    visible_step_count, BoardMetaCacheEntry, DuelBoardView, PassiveBulletSelection,
};
use crate::components::expanded_section_modal::ExpandedPageJump;
use crate::components::filter_panel::CardFilterPanelView;
use crate::components::master_duel_badges::{render_master_duel_overview_badge, MdRaritySurface};
use crate::components::psct_inspector::PsctInspectorView;
use crate::components::requirement_drawer::{
    build_resolved_archetype_sections, ArchetypeMembershipView, RequirementDrawerView,
};
use crate::components::shortcuts_modal::ShortcutsModalView;
use crate::components::{
    describe_frame_tag_and_slug, format_card_subtitle, resolve_card_art_url_from_ptr,
    resolve_highlighted_step_range, resolve_ui_orb_asset_url, resolve_ui_property_badge,
    ActiveRequirementQuery,
};
use crate::search_debounce::{SearchDebounceState, SEARCH_DEBOUNCE_MS};
use crate::shortcuts::{
    is_type_to_search_char, resolve_shortcut, step_grid_focus, ActiveWorkspaceView, GridDirection,
    GridFocusStep, KeyInput, ShortcutCommand, ShortcutUiState, DOM_FLAG_ACTIVE_EDITABLE,
    DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL, DOM_FLAG_EXPANDED_SECTION_OPEN,
    DOM_FLAG_HOVER_PREVIEW_VISIBLE, DOM_FLAG_IN_MODAL_SEARCH, DOM_FLAG_IS_CARD_TILE,
};
use crate::{build_resolved_requirements, CardSummary};
use dioxus::prelude::*;
use std::fmt;
use std::rc::Rc;
use std::str::FromStr;
use wasm_bindgen::JsCast;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::gist::{extract_card_gist, CardGist};
pub use ygo_psct_core::query::{
    CardCategoryFilter, CardQuery, CardSearchFilter, CardSortField, CmpOp, RouteParamParseError,
    SortDirection,
};
use ygo_psct_core::rate_limiter::{
    compute_explorer_grid_tiling, compute_grid_columns, compute_retiled_page, paginate_items,
    GridTiling, TiledPaginationState, CARD_GRID_GAP_PX, CARD_GRID_MIN_TILE_WIDTH_PX,
    MAX_PAGE_DOWNLOAD_CARDS,
};
use ygo_psct_core::types::{
    Attribute, CardData, CardType, ConjunctionKind, LinkMarkers, Race, Span,
};
use ygo_psct_core::visualizer::VisualStep;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveMode {
    Corpus,
    Sandbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceTab {
    #[default]
    Matches,
    Archetype,
    Board,
    Studio,
}

impl fmt::Display for WorkspaceTab {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slug = match self {
            WorkspaceTab::Matches => "matches",
            WorkspaceTab::Archetype => "archetype",
            WorkspaceTab::Board => "board",
            WorkspaceTab::Studio => "studio",
        };
        f.write_str(slug)
    }
}

impl FromStr for WorkspaceTab {
    type Err = RouteParamParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("matches")
            || trimmed.eq_ignore_ascii_case("related")
            || trimmed.eq_ignore_ascii_case("requirements")
            || trimmed.eq_ignore_ascii_case("psct")
            || trimmed.eq_ignore_ascii_case("effects")
            || trimmed.eq_ignore_ascii_case("breakdown")
        {
            Ok(WorkspaceTab::Matches)
        } else if trimmed.eq_ignore_ascii_case("archetype")
            || trimmed.eq_ignore_ascii_case("archetypes")
            || trimmed.eq_ignore_ascii_case("series")
        {
            Ok(WorkspaceTab::Archetype)
        } else if trimmed.eq_ignore_ascii_case("board")
            || trimmed.eq_ignore_ascii_case("playthrough")
            || trimmed.eq_ignore_ascii_case("visualizer")
        {
            Ok(WorkspaceTab::Board)
        } else if trimmed.eq_ignore_ascii_case("studio")
            || trimmed.eq_ignore_ascii_case("custom")
            || trimmed.eq_ignore_ascii_case("sandbox")
        {
            Ok(WorkspaceTab::Studio)
        } else {
            Err(RouteParamParseError("Invalid workspace tab"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SandboxPresetKey {
    #[default]
    Punctuation,
    Conjunctions,
    Pendulum,
    Modals,
    Link,
}

impl fmt::Display for SandboxPresetKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slug = match self {
            SandboxPresetKey::Punctuation => "punctuation",
            SandboxPresetKey::Conjunctions => "conjunctions",
            SandboxPresetKey::Pendulum => "pendulum",
            SandboxPresetKey::Modals => "modals",
            SandboxPresetKey::Link => "link",
        };
        f.write_str(slug)
    }
}

impl FromStr for SandboxPresetKey {
    type Err = RouteParamParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("punctuation") {
            Ok(SandboxPresetKey::Punctuation)
        } else if trimmed.eq_ignore_ascii_case("conjunctions") {
            Ok(SandboxPresetKey::Conjunctions)
        } else if trimmed.eq_ignore_ascii_case("pendulum") {
            Ok(SandboxPresetKey::Pendulum)
        } else if trimmed.eq_ignore_ascii_case("modals") {
            Ok(SandboxPresetKey::Modals)
        } else if trimmed.eq_ignore_ascii_case("link") {
            Ok(SandboxPresetKey::Link)
        } else {
            Err(RouteParamParseError("Invalid sandbox preset key"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequirementPresetKey {
    #[default]
    MentionsDm,
    ArchetypeDm,
    RodSpellTrap,
    Lv4DarkSpellcaster,
}

impl RequirementPresetKey {
    pub fn button_label(self) -> &'static str {
        match self {
            RequirementPresetKey::MentionsDm => "Mentions \"Dark Magician\"",
            RequirementPresetKey::ArchetypeDm => "\"Dark Magician\" Archetype",
            RequirementPresetKey::RodSpellTrap => "Magician's Rod Search",
            RequirementPresetKey::Lv4DarkSpellcaster => "Lv≤4 DARK Spellcasters",
        }
    }

    pub fn to_active_query(self) -> ActiveRequirementQuery {
        match self {
            RequirementPresetKey::MentionsDm => ActiveRequirementQuery {
                label: "Cards that mention \"Dark Magician\"".to_string(),
                rule_note: "Ruling Tip: Only includes cards that specifically write \"Dark Magician\" in their text. Cards that only say '\"Dark Magician\" monster' (like The Eye of Timaeus) are not included.".to_string(),
                query: CardQuery::MentionsCard(46986414),
            },
            RequirementPresetKey::ArchetypeDm => ActiveRequirementQuery {
                label: "\"Dark Magician\" Cards".to_string(),
                rule_note: "Ruling Tip: Includes any card with \"Dark Magician\" in its name.".to_string(),
                query: CardQuery::Archetype {
                    name: "Dark Magician".to_string(),
                    setcode: Some(0x10a2),
                },
            },
            RequirementPresetKey::RodSpellTrap => ActiveRequirementQuery {
                label: "Spells/Traps that mention \"Dark Magician\"".to_string(),
                rule_note: "Ruling Tip: Magician's Rod searches Spells/Traps that specifically mention \"Dark Magician\". The Eye of Timaeus says '\"Dark Magician\" monster' (archetype), so it cannot be searched by Magician's Rod.".to_string(),
                query: CardQuery::And(vec![
                    CardQuery::Category(CardCategoryFilter::SpellOrTrap),
                    CardQuery::MentionsCard(46986414),
                ]),
            },
            RequirementPresetKey::Lv4DarkSpellcaster => ActiveRequirementQuery {
                label: "Level 4 or lower DARK Spellcaster Monsters".to_string(),
                rule_note: String::new(),
                query: CardQuery::And(vec![
                    CardQuery::LevelRankLink {
                        kind: ygo_psct_core::lexer::LevelKind::Level,
                        op: CmpOp::Le,
                        value: 4,
                    },
                    CardQuery::Attribute(Attribute::DARK.bits()),
                    CardQuery::Race(Race::SPELLCASTER.bits()),
                    CardQuery::Category(CardCategoryFilter::Monster),
                ]),
            },
        }
    }
}

impl fmt::Display for RequirementPresetKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slug = match self {
            RequirementPresetKey::MentionsDm => "mentions-dm",
            RequirementPresetKey::ArchetypeDm => "archetype-dm",
            RequirementPresetKey::RodSpellTrap => "rod-spell-trap",
            RequirementPresetKey::Lv4DarkSpellcaster => "lv4-dark-spellcaster",
        };
        f.write_str(slug)
    }
}

impl FromStr for RequirementPresetKey {
    type Err = RouteParamParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("mentions-dm") {
            Ok(RequirementPresetKey::MentionsDm)
        } else if trimmed.eq_ignore_ascii_case("archetype-dm") {
            Ok(RequirementPresetKey::ArchetypeDm)
        } else if trimmed.eq_ignore_ascii_case("rod-spell-trap") {
            Ok(RequirementPresetKey::RodSpellTrap)
        } else if trimmed.eq_ignore_ascii_case("lv4-dark-spellcaster") {
            Ok(RequirementPresetKey::Lv4DarkSpellcaster)
        } else {
            Err(RouteParamParseError("Invalid requirement preset key"))
        }
    }
}

// Dioxus 0.7's `Routable` derive expands into sibling `impl` blocks outside the enum item,
// which trigger `unreachable_code` on Rust 1.100+; keep the allow scoped strictly to this submodule.
#[allow(unreachable_code)]
mod route_def {
    use super::*;

    /// Typed application routes powered by Dioxus Router (`#[derive(Routable)]`).
    #[derive(Routable, Clone, PartialEq, Eq, Debug)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(AppShell)]
            #[route("/?:q")]
            Home {
                q: String,
            },
            #[route("/card/:card_id?:q")]
            Card {
                card_id: u32,
                q: String,
            },
            #[route("/card/:card_id/matches/:preset?:q")]
            CardMatchesPreset {
                card_id: u32,
                preset: RequirementPresetKey,
                q: String,
            },
            #[route("/card/:card_id/:tab?:q")]
            CardTab {
                card_id: u32,
                tab: WorkspaceTab,
                q: String,
            },
            #[route("/studio?:q")]
            Studio {
                q: String,
            },
            #[route("/studio/:preset?:q")]
            StudioPreset {
                preset: SandboxPresetKey,
                q: String,
            },
            #[route("/bootcamp?:q")]
            Bootcamp {
                q: String,
            },
            #[route("/bootcamp/:chapter?:q")]
            BootcampChapter {
                chapter: BootcampChapterKey,
                q: String,
            },
            #[route("/bootcamp/:chapter/:lesson?:q")]
            BootcampLesson {
                chapter: BootcampChapterKey,
                lesson: String,
                q: String,
            },
            #[route("/:..segments")]
            NotFound {
                segments: Vec<String>,
            },
    }
}

pub use route_def::Route;

impl Route {
    pub fn search_query(&self) -> &str {
        match self {
            Route::Home { q }
            | Route::Card { q, .. }
            | Route::CardMatchesPreset { q, .. }
            | Route::CardTab { q, .. }
            | Route::Studio { q }
            | Route::StudioPreset { q, .. }
            | Route::Bootcamp { q }
            | Route::BootcampChapter { q, .. }
            | Route::BootcampLesson { q, .. } => q,
            Route::NotFound { .. } => "",
        }
    }

    pub fn is_bootcamp(&self) -> bool {
        matches!(
            self,
            Route::Bootcamp { .. } | Route::BootcampChapter { .. } | Route::BootcampLesson { .. }
        )
    }

    pub fn active_card_id(&self, fallback_id: Option<u32>) -> Option<u32> {
        match self {
            Route::Card { card_id, .. }
            | Route::CardMatchesPreset { card_id, .. }
            | Route::CardTab { card_id, .. } => Some(*card_id),
            Route::Home { .. }
            | Route::Bootcamp { .. }
            | Route::BootcampChapter { .. }
            | Route::BootcampLesson { .. } => None,
            Route::Studio { .. } | Route::NotFound { .. } => fallback_id,
            Route::StudioPreset { .. } => Some(99999999),
        }
    }

    pub fn active_tab(&self, _fallback_corpus_tab: WorkspaceTab) -> WorkspaceTab {
        match self {
            Route::Home { .. }
            | Route::Card { .. }
            | Route::CardMatchesPreset { .. }
            | Route::Bootcamp { .. }
            | Route::BootcampChapter { .. }
            | Route::BootcampLesson { .. }
            | Route::NotFound { .. } => WorkspaceTab::Matches,
            Route::CardTab { tab, .. } => *tab,
            Route::Studio { .. } | Route::StudioPreset { .. } => WorkspaceTab::Studio,
        }
    }

    /// Returns a copy of this route with only its `q` search query replaced.
    /// Routes without a `q` parameter (e.g. `NotFound`) are returned unchanged.
    pub fn with_search_query(&self, next_q: String) -> Route {
        match self {
            Route::Home { .. } => Route::Home { q: next_q },
            Route::Card { card_id, .. } => Route::Card {
                card_id: *card_id,
                q: next_q,
            },
            Route::CardMatchesPreset {
                card_id, preset, ..
            } => Route::CardMatchesPreset {
                card_id: *card_id,
                preset: *preset,
                q: next_q,
            },
            Route::CardTab { card_id, tab, .. } => Route::CardTab {
                card_id: *card_id,
                tab: *tab,
                q: next_q,
            },
            Route::Studio { .. } => Route::Studio { q: next_q },
            Route::StudioPreset { preset, .. } => Route::StudioPreset {
                preset: *preset,
                q: next_q,
            },
            Route::Bootcamp { .. } => Route::Bootcamp { q: next_q },
            Route::BootcampChapter { chapter, .. } => Route::BootcampChapter {
                chapter: *chapter,
                q: next_q,
            },
            Route::BootcampLesson {
                chapter, lesson, ..
            } => Route::BootcampLesson {
                chapter: *chapter,
                lesson: lesson.clone(),
                q: next_q,
            },
            Route::NotFound { segments } => Route::NotFound {
                segments: segments.clone(),
            },
        }
    }
}

struct SandboxPreset {
    key: SandboxPresetKey,
    label: &'static str,
    name: &'static str,
    card_type_bits: u32,
    attribute_bits: u32,
    race_bits: u64,
    level: u32,
    atk: i32,
    def: i32,
    desc: &'static str,
}

const SANDBOX_PRESETS: &[SandboxPreset] = &[
    SandboxPreset {
        key: SandboxPresetKey::Punctuation,
        label: "Quick Effect & Search",
        name: "Magician of Problem-Solving",
        card_type_bits: (CardType::MONSTER.bits() | CardType::EFFECT.bits()),
        attribute_bits: Attribute::DARK.bits(),
        race_bits: Race::SPELLCASTER.bits(),
        level: 7,
        atk: 2500,
        def: 2100,
        desc: "If \"D.D. Crow\", \"B.E.S. Big Core\", or \"Number 39: Utopia\" is in your GY (Quick Effect): You can discard 1 card, then target 1 \"Dark Magician\" monster you control; add 1 Spell/Trap that mentions \"Dark Magician\" from your Deck to your hand, and if you do, draw 1 card. You can only use this effect of \"Magician of Problem-Solving\" once per turn.",
    },
    SandboxPreset {
        key: SandboxPresetKey::Conjunctions,
        label: "Timing Words",
        name: "Chronicle of the Four Conjunctions",
        card_type_bits: (CardType::SPELL.bits() | CardType::QUICKPLAY.bits()),
        attribute_bits: 0,
        race_bits: 0,
        level: 0,
        atk: 0,
        def: 0,
        desc: "Discard 1 card; destroy 1 monster on the field, and if you do, draw 1 card, then send 1 card from your hand to the GY, also, after that, banish 1 card from your GY.",
    },
    SandboxPreset {
        key: SandboxPresetKey::Pendulum,
        label: "Pendulum Monster",
        name: "Pendulum Savant of Dark Magic",
        card_type_bits: (CardType::MONSTER.bits()
            | CardType::EFFECT.bits()
            | CardType::PENDULUM.bits()),
        attribute_bits: Attribute::DARK.bits(),
        race_bits: Race::SPELLCASTER.bits(),
        level: 0x0808_0007,
        atk: 2500,
        def: 2000,
        desc: "[ Pendulum Effect ]\nDuring your Main Phase: You can destroy this card, and if you do, add 1 Spell/Trap that mentions \"Dark Magician\" from your Deck to your hand.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Normal or Special Summoned: You can send 1 Level 6 or higher Spellcaster monster from your Deck to the GY; Special Summon 1 \"Dark Magician\" from your hand or GY. You can only use this effect of \"Pendulum Savant of Dark Magic\" once per turn.",
    },
    SandboxPreset {
        key: SandboxPresetKey::Modals,
        label: "Bullet ● Choices",
        name: "Tome of Modal Rulings",
        card_type_bits: (CardType::TRAP.bits() | CardType::CONTINUOUS.bits()),
        attribute_bits: 0,
        race_bits: 0,
        level: 0,
        atk: 0,
        def: 0,
        desc: "You can target 1 \"Dark Magician\" monster you control; activate 1 of these effects;\n● Special Summon 1 \"Dark Magician\" from your hand or GY.\n● Add 1 Spell/Trap that mentions \"Dark Magician\" from your Deck to your hand, except \"Soul Servant\".\nYou can only use this effect of \"Tome of Modal Rulings\" once per turn.",
    },
    SandboxPreset {
        key: SandboxPresetKey::Link,
        label: "Link-4 Monster",
        name: "Code Talker of Rulings",
        card_type_bits: (CardType::MONSTER.bits() | CardType::EFFECT.bits() | CardType::LINK.bits()),
        attribute_bits: Attribute::DARK.bits(),
        race_bits: Race::CYBERSE.bits(),
        level: 4,
        atk: 2300,
        def: (LinkMarkers::TOP.bits()
            | LinkMarkers::LEFT.bits()
            | LinkMarkers::RIGHT.bits()
            | LinkMarkers::BOTTOM.bits()) as i32,
        desc: "2+ Effect Monsters\nIf this card is Link Summoned: You can target 1 \"Dark Magician\" in your GY; Special Summon it. You can banish 1 monster from your GY; destroy 1 card on the field, then draw 1 card.",
    },
];

const FRAME_OPTIONS: &[(u32, &str)] = &[
    (33, "Effect Monster"),
    (17, "Normal Monster"),
    (161, "Ritual Effect Monster"),
    (97, "Fusion Effect Monster"),
    (8225, "Synchro Effect Monster"),
    (8388641, "Xyz Effect Monster"),
    (16777249, "Pendulum Effect Monster"),
    (16777233, "Pendulum Normal Monster"),
    (67108897, "Link Effect Monster"),
    (16401, "Token Monster"),
    (2, "Normal Spell"),
    (65538, "Quick-Play Spell"),
    (131074, "Continuous Spell"),
    (262146, "Equip Spell"),
    (524290, "Field Spell"),
    (130, "Ritual Spell"),
    (4, "Normal Trap"),
    (131076, "Continuous Trap"),
    (1048580, "Counter Trap"),
];

const ATTRIBUTE_OPTIONS: &[(u32, &str)] = &[
    (Attribute::DARK.bits(), "DARK"),
    (Attribute::LIGHT.bits(), "LIGHT"),
    (Attribute::EARTH.bits(), "EARTH"),
    (Attribute::WATER.bits(), "WATER"),
    (Attribute::FIRE.bits(), "FIRE"),
    (Attribute::WIND.bits(), "WIND"),
    (Attribute::DIVINE.bits(), "DIVINE"),
    (0, "NONE (Spell/Trap)"),
];

const RACE_OPTIONS: &[(u64, &str)] = &[
    (Race::DRAGON.bits(), "Dragon"),
    (Race::SPELLCASTER.bits(), "Spellcaster"),
    (Race::WARRIOR.bits(), "Warrior"),
    (Race::FIEND.bits(), "Fiend"),
    (Race::FAIRY.bits(), "Fairy"),
    (Race::ZOMBIE.bits(), "Zombie"),
    (Race::MACHINE.bits(), "Machine"),
    (Race::CYBERSE.bits(), "Cyberse"),
    (Race::WINGEDBEAST.bits(), "Winged Beast"),
    (Race::BEASTWARRIOR.bits(), "Beast-Warrior"),
    (Race::BEAST.bits(), "Beast"),
    (Race::AQUA.bits(), "Aqua"),
    (Race::PYRO.bits(), "Pyro"),
    (Race::ROCK.bits(), "Rock"),
    (Race::PLANT.bits(), "Plant"),
    (Race::INSECT.bits(), "Insect"),
    (Race::THUNDER.bits(), "Thunder"),
    (Race::DINOSAUR.bits(), "Dinosaur"),
    (Race::FISH.bits(), "Fish"),
    (Race::SEASERPENT.bits(), "Sea Serpent"),
    (Race::REPTILE.bits(), "Reptile"),
    (Race::PSYCHIC.bits(), "Psychic"),
    (Race::WYRM.bits(), "Wyrm"),
    (Race::ILLUSION.bits(), "Illusion"),
    (Race::DIVINE.bits(), "Divine-Beast"),
    (Race::CREATORGOD.bits(), "Creator God"),
    (0, "None (Spell/Trap)"),
];

const LINK_MARKER_BUTTONS: &[(LinkMarkers, &str, &str)] = &[
    (LinkMarkers::TOP_LEFT, "↖", "Top-Left"),
    (LinkMarkers::TOP, "▲", "Top"),
    (LinkMarkers::TOP_RIGHT, "↗", "Top-Right"),
    (LinkMarkers::LEFT, "◀", "Left"),
    (LinkMarkers::RIGHT, "▶", "Right"),
    (LinkMarkers::BOTTOM_LEFT, "↙", "Bottom-Left"),
    (LinkMarkers::BOTTOM, "▼", "Bottom"),
    (LinkMarkers::BOTTOM_RIGHT, "↘", "Bottom-Right"),
];

thread_local! {
    static PRELOADED_CARD_INDEX: std::cell::RefCell<Option<(Rc<CardIndex>, bool)>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) fn set_preloaded_card_index(index: CardIndex, popularity_applied: bool) {
    PRELOADED_CARD_INDEX.with(|slot| {
        *slot.borrow_mut() = Some((Rc::new(index), popularity_applied));
    });
}

fn take_preloaded_card_index() -> (Rc<CardIndex>, bool) {
    PRELOADED_CARD_INDEX.with(|slot| {
        #[cfg(target_arch = "wasm32")]
        {
            slot.borrow_mut()
                .take()
                .expect("mount_dioxus_app must preload CardIndex before mounting AppShell")
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            slot.borrow_mut()
                .take()
                .unwrap_or_else(|| (Rc::new(CardIndex::cached_corpus_index().clone()), false))
        }
    })
}

#[derive(Clone, Copy)]
pub(crate) struct AppContext {
    pub(crate) card_index: Signal<Rc<CardIndex>>,
    last_corpus_card_id: Signal<Option<u32>>,
    last_corpus_tab: Signal<WorkspaceTab>,
    editor_card: Signal<CardData>,
    last_synced_target: Signal<Option<(ActiveMode, u32, Option<SandboxPresetKey>)>>,
    last_synced_req_preset: Signal<Option<RequirementPresetKey>>,
    last_synced_tab: Signal<WorkspaceTab>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    branch_step_filter: Signal<Option<Rc<[usize]>>>,
    active_passive_bullet: Signal<Option<PassiveBulletSelection>>,
    active_effect_span: Signal<Option<Span>>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    timing_guide_open: Signal<bool>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    board_selection_version: Signal<u32>,
    drawer_cols: Signal<usize>,
    explorer_tiling: Signal<GridTiling>,
    browse_overlay_open: Signal<bool>,
    popularity_epoch: Signal<usize>,
    popularity_load_requested: Signal<bool>,
}

impl AppContext {
    /// Test-only context provider for mounting isolated components (for example Bootcamp
    /// `InlineBoardDemo` harnesses) that read `AppContext` without the full AppShell.
    #[cfg(test)]
    pub(crate) fn use_test_context_provider() -> Self {
        let card_index = use_signal(|| Rc::new(CardIndex::cached_corpus_index().clone()));
        let last_corpus_card_id = use_signal(|| None::<u32>);
        let last_corpus_tab = use_signal(WorkspaceTab::default);
        let editor_card = use_signal(|| synthetic_sandbox_card(&SANDBOX_PRESETS[0]));
        let last_synced_target = use_signal(|| None::<(ActiveMode, u32, Option<SandboxPresetKey>)>);
        let last_synced_req_preset = use_signal(|| None::<RequirementPresetKey>);
        let last_synced_tab = use_signal(WorkspaceTab::default);
        let active_step_idx = use_signal(|| Some(0usize));
        let active_step_range = use_signal(|| (0usize, 1usize));
        let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
        let active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
        let active_effect_span = use_signal(|| None::<Span>);
        let active_conjunction = use_signal(|| None::<ConjunctionKind>);
        let timing_guide_open = use_signal(|| false);
        let active_query = use_signal(|| None::<ActiveRequirementQuery>);
        let is_playing = use_signal(|| false);
        let board_selection_version = use_signal(|| 0u32);
        let drawer_cols = use_signal(|| 0usize);
        let explorer_tiling = use_signal(|| GridTiling::new(4, 2));
        let browse_overlay_open = use_signal(|| false);
        let popularity_epoch = use_signal(|| 0usize);
        let popularity_load_requested = use_signal(|| false);
        use_context_provider(|| AppContext {
            card_index,
            last_corpus_card_id,
            last_corpus_tab,
            editor_card,
            last_synced_target,
            last_synced_req_preset,
            last_synced_tab,
            active_step_idx,
            active_step_range,
            branch_step_filter,
            active_passive_bullet,
            active_effect_span,
            active_conjunction,
            timing_guide_open,
            active_query,
            is_playing,
            board_selection_version,
            drawer_cols,
            explorer_tiling,
            browse_overlay_open,
            popularity_epoch,
            popularity_load_requested,
        })
    }

    /// Marks that a browse/sort surface needs popularity ranks, allowing the
    /// shell to lazily fetch uncached `popularity.bin` without eager boot fetches.
    #[inline]
    pub(crate) fn request_popularity_load(&self) {
        let mut requested = self.popularity_load_requested;
        let already_requested = *requested.peek();
        if !already_requested {
            requested.set(true);
        }
    }
}

/// Returns whether the active UI surface actually consumes popularity ranks.
///
/// Uncached `popularity.bin` must not be downloaded during boot on non-browse
/// routes such as `/studio` or `/card/:id`; it is fetched only when the Card
/// Browser browse/sort overlay is open or an explicit related-card/archetype
/// sort interaction requests it.
#[inline]
pub(crate) const fn should_fetch_popularity_ranks(
    popularity_applied: bool,
    browse_overlay_open: bool,
    sort_requested: bool,
) -> bool {
    !popularity_applied && (browse_overlay_open || sort_requested)
}

fn apply_popularity_sidecar_to_index(
    card_index: &mut Signal<Rc<CardIndex>>,
    popularity_epoch: &mut Signal<usize>,
    sidecar: Vec<u8>,
) -> bool {
    if sidecar.is_empty() {
        return false;
    }
    let mut idx_rc = card_index.write();
    let idx_mut = Rc::make_mut(&mut *idx_rc);
    if idx_mut.apply_popularity_sidecar_bytes(&sidecar).is_ok() {
        *popularity_epoch.write() += 1;
        true
    } else {
        false
    }
}

/// Root Dioxus application mounting the declarative `Router::<Route>`.
#[component]
pub fn App() -> Element {
    rsx! {
        Router::<Route> {}
    }
}

struct CachedExplorerIds {
    index_ptr: *const CardIndex,
    index_len: usize,
    popularity_epoch: usize,
    query: String,
    filter: CardSearchFilter,
    ids: Rc<[u32]>,
}

pub(crate) struct CachedCompiledCard {
    card: CardData,
    index_ptr: *const CardIndex,
    index_len: usize,
    popularity_epoch: usize,
    doc: Rc<ygo_psct_core::types::CardDocument>,
    visual_steps: Rc<[VisualStep]>,
    requirements: Rc<[crate::ResolvedRequirementSet]>,
    archetype_sections: Rc<[crate::components::requirement_drawer::ResolvedArchetypeSection]>,
    gist: Rc<CardGist>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShortcutRouteSnapshot {
    view: ActiveWorkspaceView,
    card_browser_open: bool,
    active_card_id: Option<u32>,
    explorer_cur_page: usize,
    explorer_total_pages: usize,
    explorer_page_size: usize,
    explorer_total_filtered: usize,
    explorer_search_pending: bool,
    q: String,
}

/// Resolves the target `card_id` when switching to `Matches` / `Archetype` / `Board` via `1`–`3`,
/// staying aligned with `Route::Studio`'s card-ID precedence so editing a custom card (`99999999`)
/// in `/studio` navigates to `/card/99999999/<tab>` rather than reverting to a prior corpus card.
#[inline]
pub(crate) const fn resolve_shortcut_tab_card_id(
    view: ActiveWorkspaceView,
    snapshot_active_card_id: Option<u32>,
    editor_card_id: u32,
) -> u32 {
    if matches!(view, ActiveWorkspaceView::CustomStudio) && editor_card_id == 99999999 {
        99999999
    } else if let Some(id) = snapshot_active_card_id {
        id
    } else {
        editor_card_id
    }
}

/// Shared layout shell rendered across all routes via `#[layout(AppShell)]`.
#[component]
pub fn AppShell() -> Element {
    let card_index_init = std::cell::Cell::new(None);
    let initial_popularity_applied = use_hook(|| {
        let (idx, pop_applied) = take_preloaded_card_index();
        card_index_init.set(Some(idx));
        pop_applied
    });
    let card_index = use_signal(|| {
        card_index_init
            .take()
            .expect("AppShell card_index must initialize on first render")
    });
    let popularity_loaded =
        use_hook(move || Rc::new(std::cell::Cell::new(initial_popularity_applied)));
    let cached_popularity_probe_started = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    let full_popularity_load_started = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    let current_route = use_route::<Route>();
    let nav = use_navigator();

    let initial_corpus_card_id = match &current_route {
        Route::Card { card_id, .. } | Route::CardMatchesPreset { card_id, .. }
            if *card_id != 99999999 && card_index.peek().get_card(*card_id).is_some() =>
        {
            Some(*card_id)
        }
        Route::CardTab { card_id, tab, .. }
            if *tab != WorkspaceTab::Studio
                && *card_id != 99999999
                && card_index.peek().get_card(*card_id).is_some() =>
        {
            Some(*card_id)
        }
        _ => None,
    };

    let editor_card = use_signal(|| {
        let idx = card_index.peek();
        match &current_route {
            Route::Card { card_id, .. }
            | Route::CardMatchesPreset { card_id, .. }
            | Route::CardTab { card_id, .. } => idx
                .get_card(*card_id)
                .cloned()
                .unwrap_or_else(|| synthetic_sandbox_card(&SANDBOX_PRESETS[0])),
            Route::StudioPreset { preset, .. } => SANDBOX_PRESETS
                .iter()
                .find(|p| p.key == *preset)
                .map(synthetic_sandbox_card)
                .unwrap_or_else(|| synthetic_sandbox_card(&SANDBOX_PRESETS[0])),
            _ => synthetic_sandbox_card(&SANDBOX_PRESETS[0]),
        }
    });
    let mut last_corpus_card_id = use_signal(|| initial_corpus_card_id);
    let last_corpus_tab = use_signal(WorkspaceTab::default);
    let last_synced_target = use_signal(|| None::<(ActiveMode, u32, Option<SandboxPresetKey>)>);
    let last_synced_req_preset = use_signal(|| None::<RequirementPresetKey>);
    let last_synced_tab = use_signal(WorkspaceTab::default);

    let active_step_idx = use_signal(|| Some(0usize));
    let active_step_range = use_signal(|| (0usize, 1usize));
    let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
    let active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
    let active_effect_span = use_signal(|| None::<Span>);
    let active_conjunction = use_signal(|| None::<ConjunctionKind>);
    let timing_guide_open = use_signal(|| false);
    let active_query = use_signal(|| None::<ActiveRequirementQuery>);
    // Board step progression starts PAUSED by default (`▶ Play Steps`). Board/playthrough
    // visual animations still run continuously on visible boards while paused; `is_playing`
    // gates only whether the selected step advances over time.
    let mut is_playing = use_signal(|| false);
    let board_selection_version = use_signal(|| 0u32);
    // Reset to the default PAUSED state on the rising edge of the Board route/tab becoming
    // active (Home/Matches/Archetype/Studio/Bootcamp -> Board), while leaving re-renders of
    // the currently mounted board alone so explicit Pause/Play stays untouched across Card
    // Browser overlay toggles, visibility changes, and route query updates. Stored behind
    // `Rc<Cell<_>>` because `use_hook` returns a cloned state handle on every render; a plain
    // `Cell` clone would silently reset the latch to false and re-trigger on every re-render.
    let board_entry_latch = use_hook(BoardRouteEntryLatch::new);
    let on_board_route = matches!(
        &current_route,
        Route::CardTab {
            tab: WorkspaceTab::Board,
            ..
        }
    );
    if board_entry_latch.observe(on_board_route) {
        is_playing.set(false);
    }
    let hovered_card = use_signal(|| None::<HoveredCardState>);
    let mut explorer_filter = use_signal(CardSearchFilter::default);
    let mut show_explorer_filters = use_signal(|| false);
    let mut explorer_reset_epoch = use_signal(|| 0usize);
    let popularity_epoch = use_signal(|| 0usize);
    let popularity_load_requested = use_signal(|| false);
    let mut pending_spa_nav = use_signal(|| None::<String>);
    let mut pending_shortcut_route = use_signal(|| None::<Route>);
    let mut expanded_page_jump = use_signal(|| None::<ExpandedPageJump>);
    let initial_shortcuts_open = use_hook(consume_pending_open_shortcuts_modal);
    let pending_open_browse_query = use_hook(consume_pending_open_browse_modal);
    let initial_overlay_open = pending_open_browse_query.is_some();
    let route_initial_q = if matches!(
        current_route,
        Route::BootcampChapter {
            chapter: BootcampChapterKey::Glossary,
            ..
        }
    ) {
        String::new()
    } else {
        current_route.search_query().to_string()
    };
    let initial_q = pending_open_browse_query.unwrap_or(route_initial_q);
    let mut shortcuts_modal_open = use_signal(|| initial_shortcuts_open);
    let mut shortcut_route_snapshot = use_signal(|| ShortcutRouteSnapshot {
        view: ActiveWorkspaceView::Home,
        card_browser_open: initial_overlay_open,
        active_card_id: initial_corpus_card_id,
        explorer_cur_page: 0,
        explorer_total_pages: 1,
        explorer_page_size: MAX_PAGE_DOWNLOAD_CARDS,
        explorer_total_filtered: 0,
        explorer_search_pending: false,
        q: initial_q.clone(),
    });

    let initial_metrics = use_hook(measure_grid_layout_from_dom);
    let mut explorer_tiling_sig = use_signal(|| {
        compute_explorer_grid_tiling(
            initial_metrics.explorer_grid_width,
            initial_metrics.explorer_avail_height,
        )
    });
    let mut drawer_cols_sig = use_signal(|| {
        compute_grid_columns(
            initial_metrics.drawer_grid_width,
            CARD_GRID_MIN_TILE_WIDTH_PX,
            CARD_GRID_GAP_PX,
        )
    });

    let mut browse_overlay_open_sig = use_signal(|| initial_overlay_open);
    let mut explorer_search_debounce =
        use_signal(|| SearchDebounceState::new(initial_overlay_open, &initial_q));
    let mut explorer_pagination_ctrl = use_signal(|| {
        let mut ctrl = ExplorerPaginationController::new(
            initial_overlay_open,
            explorer_tiling_sig.peek().per_page,
        );
        if let Some((saved_page, saved_per_page, saved_anchor)) =
            load_browse_session_state(&initial_q)
        {
            let eff_per_page = saved_per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
            ctrl.pagination = TiledPaginationState {
                page: saved_page,
                per_page: eff_per_page,
                anchor_idx: saved_anchor,
            };
            if initial_overlay_open && (saved_page > 0 || saved_anchor > 0) {
                ctrl.was_overlay_open = false;
            }
        }
        ctrl
    });
    let explorer_filtered_ids =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<CachedExplorerIds>)));
    let explorer_focus_ctrl =
        use_hook(|| Rc::new(std::cell::Cell::new(ExplorerFocusController::new())));
    let workspace_bg_route_q = use_hook(|| Rc::new(std::cell::RefCell::new(initial_q.clone())));
    let empty_ids = use_hook(|| Rc::<[u32]>::from(&[][..]));

    use_context_provider(|| hovered_card);
    use_context_provider(|| expanded_page_jump);
    let ctx = use_context_provider(|| AppContext {
        card_index,
        last_corpus_card_id,
        last_corpus_tab,
        editor_card,
        last_synced_target,
        last_synced_req_preset,
        last_synced_tab,
        active_step_idx,
        active_step_range,
        branch_step_filter,
        active_passive_bullet,
        active_effect_span,
        active_conjunction,
        timing_guide_open,
        active_query,
        is_playing,
        board_selection_version,
        drawer_cols: drawer_cols_sig,
        explorer_tiling: explorer_tiling_sig,
        browse_overlay_open: browse_overlay_open_sig,
        popularity_epoch,
        popularity_load_requested,
    });

    // Register global hover preview show/dismiss and screen-size grid tiling callbacks once on mount
    use_effect(move || {
        let show_cb = wasm_bindgen::closure::Closure::wrap(Box::new(
            move |card_id: u32, client_x: f64, client_y: f64| {
                show_hover_card_signal(hovered_card, card_id, client_x, client_y);
            },
        )
            as Box<dyn FnMut(u32, f64, f64)>);
        let dismiss_cb = wasm_bindgen::closure::Closure::wrap(Box::new(move || {
            clear_hover_card_signal(hovered_card);
        }) as Box<dyn FnMut()>);
        register_hover_callbacks(
            show_cb.as_ref().unchecked_ref(),
            dismiss_cb.as_ref().unchecked_ref(),
        );
        show_cb.forget();
        dismiss_cb.forget();

        let mut is_initial_mount_call = true;
        let resize_cb = wasm_bindgen::closure::Closure::wrap(Box::new(
            move |explorer_w: f64, explorer_h: f64, drawer_w: f64| {
                let next_exp = compute_explorer_grid_tiling(explorer_w, explorer_h);
                let next_d_cols =
                    compute_grid_columns(drawer_w, CARD_GRID_MIN_TILE_WIDTH_PX, CARD_GRID_GAP_PX);
                if is_initial_mount_call {
                    is_initial_mount_call = false;
                    let mut ctrl = explorer_pagination_ctrl.write();
                    let cur_page = ctrl.pagination.page;
                    let cur_anchor = ctrl.pagination.anchor_idx;
                    let next_per_page = next_exp.per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
                    if cur_anchor > 0 {
                        ctrl.pagination.per_page = next_per_page;
                        ctrl.pagination.page = cur_anchor / next_per_page;
                    } else {
                        ctrl.pagination =
                            TiledPaginationState::with_initial_page(cur_page, next_per_page);
                    }
                }
                if *explorer_tiling_sig.peek() != next_exp {
                    explorer_tiling_sig.set(next_exp);
                }
                if *drawer_cols_sig.peek() != next_d_cols {
                    drawer_cols_sig.set(next_d_cols);
                }
            },
        )
            as Box<dyn FnMut(f64, f64, f64)>);
        register_grid_resize_callback(resize_cb.as_ref().unchecked_ref());
        resize_cb.forget();

        let spa_nav_cb = wasm_bindgen::closure::Closure::wrap(Box::new(move |raw_path: String| {
            pending_spa_nav.set(Some(raw_path));
        }) as Box<dyn FnMut(String)>);
        register_spa_navigate_callback(spa_nav_cb.as_ref().unchecked_ref());
        spa_nav_cb.forget();

        if *shortcuts_modal_open.peek() {
            focus_shortcuts_modal();
        }

        let mut active_query_for_key = ctx.active_query;
        let mut active_conj_for_key = ctx.active_conjunction;
        let mut timing_guide_open_for_key = ctx.timing_guide_open;
        let editor_card_for_key = ctx.editor_card;
        let mut browse_overlay_open_for_shortcut = browse_overlay_open_sig;
        let global_shortcut_cb = wasm_bindgen::closure::Closure::wrap(Box::new(
            move |key_str: String, code_str: String, mods_bits: u32, dom_flags: u32| -> bool {
                let snap = shortcut_route_snapshot.peek().clone();
                let expanded_open = (dom_flags & DOM_FLAG_EXPANDED_SECTION_OPEN) != 0;
                let hover_visible = hovered_card.peek().is_some()
                    || (dom_flags & DOM_FLAG_HOVER_PREVIEW_VISIBLE) != 0;
                let ui_state = ShortcutUiState {
                    shortcuts_modal_open: *shortcuts_modal_open.peek(),
                    expanded_section_open: expanded_open,
                    card_browser_open: snap.card_browser_open,
                    hover_preview_visible: hover_visible,
                    has_active_inline_query: active_query_for_key.peek().is_some(),
                    active_element_editable: (dom_flags & DOM_FLAG_ACTIVE_EDITABLE) != 0,
                    active_element_in_modal_search: (dom_flags & DOM_FLAG_IN_MODAL_SEARCH) != 0,
                    active_element_is_card_tile: (dom_flags & DOM_FLAG_IS_CARD_TILE) != 0,
                    active_element_interactive_control: (dom_flags
                        & DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL)
                        != 0,
                    view: snap.view,
                };
                let input = KeyInput::from_bits(&key_str, &code_str, mods_bits);
                match resolve_shortcut(&input, &ui_state) {
                    ShortcutCommand::None => false,
                    ShortcutCommand::BlurActiveElement => blur_active_element(),
                    ShortcutCommand::CloseShortcutsModal => {
                        shortcuts_modal_open.set(false);
                        restore_shortcuts_trigger_focus();
                        true
                    }
                    ShortcutCommand::ToggleShortcutsModal => {
                        let next = !*shortcuts_modal_open.peek();
                        shortcuts_modal_open.set(next);
                        if next {
                            clear_hover_card_signal(hovered_card);
                            focus_shortcuts_modal();
                        } else {
                            restore_shortcuts_trigger_focus();
                        }
                        true
                    }
                    ShortcutCommand::DismissHoverPreview => {
                        clear_hover_card_signal(hovered_card);
                        true
                    }
                    ShortcutCommand::CloseExpandedSectionModal => {
                        clear_hover_card_signal(hovered_card);
                        click_element_by_id("close-expanded-section-modal-btn")
                    }
                    ShortcutCommand::CloseCardBrowser => {
                        clear_hover_card_signal(hovered_card);
                        browse_overlay_open_for_shortcut.set(false);
                        true
                    }
                    ShortcutCommand::ClearActiveInlineQuery => {
                        active_query_for_key.set(None);
                        true
                    }
                    ShortcutCommand::FocusExpandedSectionSearch { select_all } => {
                        if *shortcuts_modal_open.peek() {
                            shortcuts_modal_open.set(false);
                        }
                        clear_hover_card_signal(hovered_card);
                        focus_input_with_select("expanded-section-search-input", select_all);
                        true
                    }
                    ShortcutCommand::OpenOrFocusCardBrowser { select_all } => {
                        if *shortcuts_modal_open.peek() {
                            shortcuts_modal_open.set(false);
                        }
                        clear_hover_card_signal(hovered_card);
                        if !snap.card_browser_open {
                            browse_overlay_open_for_shortcut.set(true);
                        }
                        focus_explorer_search_input_with_select(select_all);
                        true
                    }
                    ShortcutCommand::ModalPagePrev => {
                        clear_hover_card_signal(hovered_card);
                        if expanded_open {
                            let _ = click_element_by_id("expanded-section-page-prev");
                            restore_expanded_section_dialog_focus();
                        } else if snap.card_browser_open {
                            let _ = click_element_by_id("explorer-page-prev");
                        }
                        true
                    }
                    ShortcutCommand::ModalPageNext => {
                        clear_hover_card_signal(hovered_card);
                        if expanded_open {
                            let _ = click_element_by_id("expanded-section-page-next");
                            restore_expanded_section_dialog_focus();
                        } else if snap.card_browser_open {
                            let _ = click_element_by_id("explorer-page-next");
                        }
                        true
                    }
                    ShortcutCommand::ModalPageFirst => {
                        clear_hover_card_signal(hovered_card);
                        if expanded_open {
                            expanded_page_jump.set(Some(ExpandedPageJump::First));
                            if (dom_flags & DOM_FLAG_IS_CARD_TILE) != 0 {
                                focus_modal_grid_tile("expanded-section-card-list", 0, true);
                            } else {
                                restore_expanded_section_dialog_focus();
                            }
                        } else if snap.card_browser_open
                            && !snap.explorer_search_pending
                            && snap.explorer_cur_page > 0
                        {
                            let mut ctrl_w = explorer_pagination_ctrl.write();
                            ctrl_w.navigate_explicit(
                                0,
                                snap.explorer_page_size,
                                snap.explorer_total_filtered,
                            );
                            save_browse_session_state(
                                &snap.q,
                                ctrl_w.pagination.page,
                                ctrl_w.pagination.per_page,
                                ctrl_w.pagination.anchor_idx,
                            );
                            drop(ctrl_w);
                            if (dom_flags & DOM_FLAG_IS_CARD_TILE) != 0 {
                                focus_modal_grid_tile("card-list", 0, true);
                            }
                        }
                        true
                    }
                    ShortcutCommand::ModalPageLast => {
                        clear_hover_card_signal(hovered_card);
                        if expanded_open {
                            expanded_page_jump.set(Some(ExpandedPageJump::Last));
                            if (dom_flags & DOM_FLAG_IS_CARD_TILE) != 0 {
                                focus_modal_grid_tile("expanded-section-card-list", 0, true);
                            } else {
                                restore_expanded_section_dialog_focus();
                            }
                        } else if snap.card_browser_open {
                            let last_page = snap.explorer_total_pages.saturating_sub(1);
                            if !snap.explorer_search_pending && snap.explorer_cur_page < last_page {
                                let mut ctrl_w = explorer_pagination_ctrl.write();
                                ctrl_w.navigate_explicit(
                                    last_page,
                                    snap.explorer_page_size,
                                    snap.explorer_total_filtered,
                                );
                                save_browse_session_state(
                                    &snap.q,
                                    ctrl_w.pagination.page,
                                    ctrl_w.pagination.per_page,
                                    ctrl_w.pagination.anchor_idx,
                                );
                                drop(ctrl_w);
                                if (dom_flags & DOM_FLAG_IS_CARD_TILE) != 0 {
                                    focus_modal_grid_tile("card-list", 0, true);
                                }
                            }
                        }
                        true
                    }
                    ShortcutCommand::ModalEnterGrid => {
                        clear_hover_card_signal(hovered_card);
                        if expanded_open {
                            focus_modal_grid_tile("expanded-section-card-list", 0, false)
                        } else if snap.card_browser_open {
                            focus_modal_grid_tile("card-list", 0, false)
                        } else {
                            false
                        }
                    }
                    ShortcutCommand::ModalTypeToSearch(_) => false,
                    ShortcutCommand::SwitchWorkspaceTab(target_tab) => {
                        clear_hover_card_signal(hovered_card);
                        if snap.view == ActiveWorkspaceView::from_workspace_tab(target_tab) {
                            return true;
                        }
                        if target_tab == WorkspaceTab::Studio {
                            pending_shortcut_route.set(Some(Route::Studio { q: snap.q }));
                        } else {
                            if target_tab != WorkspaceTab::Matches {
                                active_query_for_key.set(None);
                            }
                            let card_id = resolve_shortcut_tab_card_id(
                                snap.view,
                                snap.active_card_id,
                                editor_card_for_key.peek().id,
                            );
                            pending_shortcut_route.set(Some(Route::CardTab {
                                card_id,
                                tab: target_tab,
                                q: snap.q,
                            }));
                        }
                        true
                    }
                    ShortcutCommand::ToggleTimingWordsGuide => {
                        let next_open = !*timing_guide_open_for_key.peek();
                        timing_guide_open_for_key.set(next_open);
                        if !next_open && active_conj_for_key.peek().is_some() {
                            active_conj_for_key.set(None);
                        }
                        true
                    }
                    ShortcutCommand::OpenCardMentions => {
                        click_element_by_id("dossier-mentions-pill")
                    }
                    ShortcutCommand::ExpandActiveSection => {
                        clear_hover_card_signal(hovered_card);
                        click_active_expand_section_btn()
                    }
                    ShortcutCommand::BoardTogglePlayPause => {
                        click_element_by_id("play-all-steps-btn")
                    }
                    ShortcutCommand::BoardPrevStep => click_element_by_id("step-prev-btn"),
                    ShortcutCommand::BoardNextStep => click_element_by_id("step-next-btn"),
                    ShortcutCommand::BoardFirstStep => click_board_scrubber_endpoint(false),
                    ShortcutCommand::BoardLastStep => click_board_scrubber_endpoint(true),
                    ShortcutCommand::BoardSelectBranch(branch_idx) => {
                        click_modal_branch_tab(branch_idx)
                    }
                    ShortcutCommand::StudioViewRelatedCards => {
                        let _ = blur_active_element();
                        clear_hover_card_signal(hovered_card);
                        click_element_by_id("compile-custom-btn")
                    }
                }
            },
        )
            as Box<dyn FnMut(String, String, u32, u32) -> bool>);
        register_global_shortcut_callback(global_shortcut_cb.as_ref().unchecked_ref());
        global_shortcut_cb.forget();
    });

    // Dispatch delegated internal SPA link clicks from `#home-landing` inside Dioxus's runtime context
    use_effect(move || {
        if let Some(raw_path) = pending_spa_nav() {
            pending_spa_nav.set(None);
            let target = Route::from_str(&raw_path).unwrap_or(Route::Home { q: String::new() });
            nav.push(target);
        }
    });

    // Dispatch keyboard-shortcut route transitions inside Dioxus's runtime context
    use_effect(move || {
        if let Some(target) = pending_shortcut_route() {
            pending_shortcut_route.set(None);
            nav.push(target);
        }
    });

    // Apply cached/preloaded `popularity.bin` immediately at mount (read-only SW cache
    // probe, zero network when uncached) and defer fuzzy search warm-up to browser idle.
    let popularity_loaded_for_cached_probe = Rc::clone(&popularity_loaded);
    let cached_probe_started_for_effect = Rc::clone(&cached_popularity_probe_started);
    let card_index_for_cached_probe = card_index;
    let popularity_epoch_for_cached_probe = popularity_epoch;
    use_effect(move || {
        if !initial_popularity_applied
            && !popularity_loaded_for_cached_probe.get()
            && !cached_probe_started_for_effect.get()
        {
            cached_probe_started_for_effect.set(true);
            let popularity_loaded = Rc::clone(&popularity_loaded_for_cached_probe);
            let mut card_index = card_index_for_cached_probe;
            let mut popularity_epoch = popularity_epoch_for_cached_probe;
            spawn(async move {
                let local_pop_promise = start_cached_local_popularity_fetch();
                if let Some(pop) = await_popularity_fetch(local_pop_promise).await {
                    if let Some(sidecar) = pop.sidecar_bytes {
                        if !popularity_loaded.get()
                            && apply_popularity_sidecar_to_index(
                                &mut card_index,
                                &mut popularity_epoch,
                                sidecar,
                            )
                        {
                            popularity_loaded.set(true);
                        }
                    }
                }
            });
        }

        let warm_cb = wasm_bindgen::closure::Closure::once(move || {
            card_index_for_cached_probe.peek().warm_fuzzy_entries();
        });
        schedule_idle_callback(warm_cb.as_ref().unchecked_ref(), 2500);
        warm_cb.forget();
    });

    // Lazy network fetch: only pull uncached `popularity.bin` once the Card Browser
    // browse/sort overlay opens or a related-card/archetype sort interaction needs ranks.
    let popularity_loaded_for_full_load = Rc::clone(&popularity_loaded);
    let full_load_started_for_effect = Rc::clone(&full_popularity_load_started);
    let card_index_for_full_load = card_index;
    let popularity_epoch_for_full_load = popularity_epoch;
    use_effect(move || {
        let browse_overlay_open = browse_overlay_open_sig();
        let sort_requested = popularity_load_requested();
        if full_load_started_for_effect.get()
            || !should_fetch_popularity_ranks(
                popularity_loaded_for_full_load.get(),
                browse_overlay_open,
                sort_requested,
            )
        {
            return;
        }
        full_load_started_for_effect.set(true);
        let popularity_loaded = Rc::clone(&popularity_loaded_for_full_load);
        let mut card_index = card_index_for_full_load;
        let mut popularity_epoch = popularity_epoch_for_full_load;
        spawn(async move {
            let local_pop_promise = start_local_popularity_fetch();
            if let Some(pop) = await_popularity_fetch(local_pop_promise).await {
                if let Some(sidecar) = pop.sidecar_bytes {
                    if !popularity_loaded.get()
                        && apply_popularity_sidecar_to_index(
                            &mut card_index,
                            &mut popularity_epoch,
                            sidecar,
                        )
                    {
                        popularity_loaded.set(true);
                    }
                }
            }
        });
    });

    let idx_rc = (ctx.card_index)();
    let route_q = if matches!(
        current_route,
        Route::BootcampChapter {
            chapter: BootcampChapterKey::Glossary,
            ..
        }
    ) {
        ""
    } else {
        current_route.search_query()
    };
    let previous_route_page = use_hook(|| Rc::new(std::cell::RefCell::new(current_route.clone())));
    let route_page_changed = {
        let mut prev = previous_route_page.borrow_mut();
        let changed =
            prev.with_search_query(String::new()) != current_route.with_search_query(String::new());
        if *prev != current_route {
            *prev = current_route.clone();
        }
        changed
    };
    let mut overlay_is_open = browse_overlay_open_sig();
    if route_page_changed && overlay_is_open {
        browse_overlay_open_sig.set(false);
        overlay_is_open = false;
    }
    if explorer_search_debounce
        .peek()
        .needs_route_sync(overlay_is_open, route_q)
    {
        explorer_search_debounce
            .write()
            .sync_from_route(overlay_is_open, route_q);
    }
    let (draft_q, q, is_search_pending) = {
        let deb = explorer_search_debounce.read();
        (
            deb.draft_query().to_string(),
            deb.committed_query().to_string(),
            deb.is_pending(),
        )
    };
    match ExplorerFocusController::sync_rc(&explorer_focus_ctrl, overlay_is_open) {
        ExplorerFocusAction::FocusSearchInput => {
            focus_explorer_search_input();
        }
        ExplorerFocusAction::BlurModalControls => {
            blur_explorer_search_input();
        }
        ExplorerFocusAction::None => {}
    }
    let is_home_route = matches!(current_route, Route::Home { .. });
    let is_bootcamp_route = current_route.is_bootcamp();
    if is_home_route && last_corpus_card_id.peek().is_some() {
        last_corpus_card_id.set(None);
    }
    sync_home_landing_visibility(is_home_route && !overlay_is_open);

    let card_route_resolution = resolve_card_route_state(&current_route, &idx_rc);
    let (fallback_card_id, fallback_tab) =
        if matches!(card_route_resolution, CardRouteResolution::NotFound(_)) {
            (*ctx.last_corpus_card_id.peek(), *ctx.last_corpus_tab.peek())
        } else {
            resolve_corpus_fallback_for_route(
                &current_route,
                *ctx.last_corpus_card_id.peek(),
                *ctx.last_corpus_tab.peek(),
            )
        };
    let current_card_id = current_route.active_card_id(fallback_card_id);
    let current_tab = current_route.active_tab(fallback_tab);

    // Filtered card list for the Card Browser modal
    // Paginates `&CardData` references BEFORE converting the <=30 visible page items to `CardSummary`
    let idx_for_memo = idx_rc.clone();
    let active_explorer_filter = explorer_filter();
    let explorer_facet_count = active_explorer_filter.total_active_filter_count();
    let has_active_explorer_facets = explorer_facet_count > 0;
    let has_explorer_sort = active_explorer_filter.has_non_default_sort();
    let (explorer_sort_field, explorer_sort_dir) = active_explorer_filter.effective_sort();

    let pop_ep = popularity_epoch();
    let matched_ids: Rc<[u32]> = if !overlay_is_open {
        empty_ids.clone()
    } else if is_search_pending {
        explorer_filtered_ids
            .borrow()
            .as_ref()
            .map(|c| c.ids.clone())
            .unwrap_or_else(|| empty_ids.clone())
    } else {
        let index_ptr = Rc::as_ptr(&idx_rc);
        let index_len = idx_rc.cards().len();
        let mut cache_borrow = explorer_filtered_ids.borrow_mut();
        let hit = cache_borrow.as_ref().and_then(|c| {
            if std::ptr::eq(c.index_ptr, index_ptr)
                && c.index_len == index_len
                && c.popularity_epoch == pop_ep
                && c.query == q
                && c.filter == active_explorer_filter
            {
                Some(c.ids.clone())
            } else {
                None
            }
        });
        if let Some(cached) = hit {
            cached
        } else {
            let (_, matched) = idx_rc.filter_cards(&q, &active_explorer_filter, index_len);
            let ids: Rc<[u32]> = matched
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<u32>>()
                .into();
            *cache_borrow = Some(CachedExplorerIds {
                index_ptr,
                index_len,
                popularity_epoch: pop_ep,
                query: q.clone(),
                filter: active_explorer_filter.clone(),
                ids: ids.clone(),
            });
            ids
        }
    };
    let total_filtered_count = matched_ids.len();
    let explorer_tiling = explorer_tiling_sig();
    let explorer_page_size = explorer_tiling.per_page;

    let last_explorer_filter = use_hook(|| {
        Rc::new(std::cell::RefCell::new((
            q.clone(),
            active_explorer_filter.clone(),
        )))
    });

    let filter_or_query_changed = if is_search_pending {
        false
    } else {
        let prev = last_explorer_filter.borrow();
        prev.0 != q || prev.1 != active_explorer_filter
    };
    if filter_or_query_changed {
        *last_explorer_filter.borrow_mut() = (q.clone(), active_explorer_filter.clone());
    }

    let prev_ctrl = explorer_pagination_ctrl();
    let mut ctrl = prev_ctrl;
    if !is_search_pending {
        ctrl.sync(
            overlay_is_open,
            explorer_page_size,
            total_filtered_count,
            filter_or_query_changed,
        );
    }
    if ctrl != prev_ctrl {
        *explorer_pagination_ctrl.write() = ctrl;
        save_browse_session_state(
            &q,
            ctrl.pagination.page,
            ctrl.pagination.per_page,
            ctrl.pagination.anchor_idx,
        );
    }

    let pag_state = ctrl.pagination;
    let explorer_effective_page =
        ctrl.effective_page(overlay_is_open, explorer_page_size, total_filtered_count);
    let ws_q =
        resolve_workspace_route_query(&mut workspace_bg_route_q.borrow_mut(), overlay_is_open, &q);
    let explorer_anchor_idx = pag_state.anchor_idx;
    let explorer_page_slice =
        paginate_items(&matched_ids, explorer_effective_page, explorer_page_size);
    let filtered_cards: Vec<CardSummary> = if is_search_pending {
        Vec::new()
    } else {
        explorer_page_slice
            .items
            .iter()
            .filter_map(|&cid| idx_for_memo.get_card(cid).map(CardSummary::from))
            .collect()
    };
    let explorer_cur_page = explorer_page_slice.page;
    let explorer_total_pages = explorer_page_slice.total_pages;
    let explorer_has_prev = explorer_page_slice.has_prev;
    let explorer_has_next = explorer_page_slice.has_next;
    let explorer_start_idx = explorer_page_slice.display_start;
    let explorer_end_idx = explorer_page_slice.display_end;

    // Immediately dismiss any active hover preview when route, modal, page, tab, filter, sort, or search pending state changes
    let last_hover_route_state = use_hook(|| {
        Rc::new(std::cell::RefCell::new((
            overlay_is_open,
            explorer_cur_page,
            current_card_id,
            current_tab,
            q.clone(),
            is_search_pending,
            explorer_facet_count,
            explorer_sort_field,
            explorer_sort_dir,
            show_explorer_filters(),
        )))
    });
    let cur_hover_route_state = (
        overlay_is_open,
        explorer_cur_page,
        current_card_id,
        current_tab,
        q.clone(),
        is_search_pending,
        explorer_facet_count,
        explorer_sort_field,
        explorer_sort_dir,
        show_explorer_filters(),
    );
    if *last_hover_route_state.borrow() != cur_hover_route_state {
        *last_hover_route_state.borrow_mut() = cur_hover_route_state;
        clear_hover_card_signal(hovered_card);
    }

    let next_shortcut_snapshot = ShortcutRouteSnapshot {
        view: ActiveWorkspaceView::from_route(
            &current_route,
            fallback_tab,
            matches!(card_route_resolution, CardRouteResolution::NotFound(_)),
        ),
        card_browser_open: overlay_is_open,
        active_card_id: current_card_id,
        explorer_cur_page,
        explorer_total_pages,
        explorer_page_size,
        explorer_total_filtered: total_filtered_count,
        explorer_search_pending: is_search_pending,
        q: q.clone(),
    };
    if *shortcut_route_snapshot.peek() != next_shortcut_snapshot {
        shortcut_route_snapshot.set(next_shortcut_snapshot);
    }
    let (is_studio_active, toggle_studio_route) = resolve_studio_toggle_state(
        current_tab,
        card_route_resolution,
        fallback_card_id,
        q.clone(),
    );

    let q_for_prev_page = q.clone();
    let q_for_next_page = q.clone();
    let q_for_dialog_page_nav = q.clone();
    let q_for_input_page_nav = q.clone();
    let q_for_grid_key_nav = q.clone();
    let mut reset_browse_page = move || {
        explorer_pagination_ctrl.write().reset(explorer_page_size);
        let flushed = if explorer_search_debounce.peek().is_pending() {
            explorer_search_debounce.write().flush_now()
        } else {
            None
        };
        let cur_q = flushed.unwrap_or_else(|| {
            explorer_search_debounce
                .peek()
                .committed_query()
                .to_string()
        });
        save_browse_session_state(&cur_q, 0, explorer_page_size, 0);
        let cur_route = router().current::<Route>();
        if cur_route.search_query() != cur_q {
            nav.replace(cur_route.with_search_query(cur_q));
        }
    };

    rsx! {
        div { class: "dioxus-app-shell",
            // Clean Header Bar with Master Duel Meta–Inspired Search Overlay Trigger
            header { class: "topbar",
                div { class: "brand",
                    Link {
                        to: Route::Home { q: String::new() },
                        class: "brand-home-link",
                        "aria-label": "YGO Card Compiler home",
                        title: "YGO Card Compiler",
                        img {
                            class: "brand-logo",
                            src: "/logo.svg",
                            alt: "YGO Card Compiler logo",
                            width: "32",
                            height: "32",
                        }
                        h1 { class: "brand-title", "YGO Card Compiler" }
                    }
                    span { class: "db-count-pill",
                        "{idx_rc.cards().len()} Cards"
                    }
                }

                div { class: "topbar-search-cluster",
                    div { class: "search-row",
                        input {
                            r#type: "search",
                            id: "card-search-input",
                            class: "topbar-search-trigger",
                            placeholder: "Search cards by name (click to open Card Browser)...",
                            aria_label: "Search Yu-Gi-Oh! cards by name",
                            autocomplete: "off",
                            autocorrect: "off",
                            autocapitalize: "off",
                            spellcheck: "false",
                            value: "{draft_q}",
                            onmousedown: move |evt| {
                                let is_primary_or_synthetic = evt
                                    .trigger_button()
                                    .map(|btn| btn == dioxus::html::input_data::MouseButton::Primary)
                                    .unwrap_or(true);
                                if is_primary_or_synthetic {
                                    evt.prevent_default();
                                    if !*browse_overlay_open_sig.peek() {
                                        browse_overlay_open_sig.set(true);
                                    }
                                    focus_explorer_search_input();
                                }
                            },
                            onfocus: move |_| {
                                if !*browse_overlay_open_sig.peek() {
                                    browse_overlay_open_sig.set(true);
                                }
                                focus_explorer_search_input();
                            },
                            onclick: move |_| {
                                if !*browse_overlay_open_sig.peek() {
                                    browse_overlay_open_sig.set(true);
                                }
                                focus_explorer_search_input();
                            },
                            onkeydown: move |evt| {
                                if evt.key() == Key::Enter {
                                    evt.prevent_default();
                                    let flushed = explorer_search_debounce.write().flush_now();
                                    let committed = flushed.unwrap_or_else(|| {
                                        explorer_search_debounce
                                            .peek()
                                            .committed_query()
                                            .to_string()
                                    });
                                    explorer_pagination_ctrl.write().reset(explorer_page_size);
                                    save_browse_session_state(&committed, 0, explorer_page_size, 0);
                                    if !*browse_overlay_open_sig.peek() {
                                        browse_overlay_open_sig.set(true);
                                    }
                                    let cur_route = router().current::<Route>();
                                    if cur_route.search_query() != committed {
                                        nav.replace(cur_route.with_search_query(committed));
                                    }
                                    focus_explorer_search_input();
                                }
                            },
                            oninput: move |evt| {
                                let new_q = evt.value();
                                let token_opt = explorer_search_debounce.write().edit(&new_q);
                                if !*browse_overlay_open_sig.peek() {
                                    browse_overlay_open_sig.set(true);
                                }
                                focus_explorer_search_input();
                                if let Some(token) = token_opt {
                                    spawn(async move {
                                        sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                        if !explorer_search_debounce.peek().can_commit(token) {
                                            return;
                                        }
                                        let committed_opt = explorer_search_debounce
                                            .write()
                                            .commit_if_current(token);
                                        if let Some(committed) = committed_opt {
                                            let page_sz = explorer_tiling_sig.peek().per_page;
                                            explorer_pagination_ctrl.write().reset(page_sz);
                                            save_browse_session_state(&committed, 0, page_sz, 0);
                                            if *browse_overlay_open_sig.peek() {
                                                let cur_route = router().current::<Route>();
                                                if cur_route.search_query() != committed {
                                                    nav.replace(
                                                        cur_route.with_search_query(committed),
                                                    );
                                                }
                                            }
                                        }
                                    });
                                }
                            },
                        }
                        kbd {
                            class: "topbar-search-hint",
                            "aria-hidden": "true",
                            "/"
                        }
                    }
                }

                div {
                    class: "topbar-pwa-slot",
                    "data-pwa-topbar-slot": "app",
                }

                div { class: "topbar-actions",
                    button {
                        r#type: "button",
                        class: if overlay_is_open { "tab-btn browse-overlay-btn active" } else { "tab-btn browse-overlay-btn" },
                        id: "open-browser-btn",
                        "aria-pressed": "{overlay_is_open}",
                        onclick: move |_| {
                            let next = !*browse_overlay_open_sig.peek();
                            browse_overlay_open_sig.set(next);
                            if next {
                                focus_explorer_search_input();
                            } else {
                                clear_hover_card_signal(hovered_card);
                                blur_explorer_search_input();
                            }
                        },
                        svg {
                            class: "topbar-action-icon",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            "aria-hidden": "true",
                            "focusable": "false",
                            rect { x: "3", y: "3", width: "7", height: "7", rx: "1.5" }
                            rect { x: "14", y: "3", width: "7", height: "7", rx: "1.5" }
                            rect { x: "14", y: "14", width: "7", height: "7", rx: "1.5" }
                            rect { x: "3", y: "14", width: "7", height: "7", rx: "1.5" }
                        }
                        "Browse Cards"
                    }
                    Link {
                        to: Route::Bootcamp { q: q.clone() },
                        id: "open-bootcamp-btn",
                        class: if is_bootcamp_route { "tab-btn bootcamp-nav-btn active" } else { "tab-btn bootcamp-nav-btn" },
                        "aria-current": is_bootcamp_route.then_some("page"),
                        svg {
                            class: "topbar-action-icon",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            "aria-hidden": "true",
                            "focusable": "false",
                            path { d: "M22 10v6M2 10l10-5 10 5-10 5z" }
                            path { d: "M6 12v5c3 3 9 3 12 0v-5" }
                        }
                        "Bootcamp"
                    }
                    Link {
                        to: toggle_studio_route,
                        class: if is_studio_active { "tab-btn studio-toggle-btn active" } else { "tab-btn studio-toggle-btn" },
                        id: "toggle-studio-btn",
                        svg {
                            class: "topbar-action-icon",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            "aria-hidden": "true",
                            "focusable": "false",
                            path { d: "M12 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-6" }
                            path { d: "M18.5 2.5a2.121 2.121 0 0 1 3 3L12 15l-4 1 1-4Z" }
                        }
                        "Custom Card"
                    }
                    button {
                        r#type: "button",
                        class: if shortcuts_modal_open() { "tab-btn shortcuts-help-btn active" } else { "tab-btn shortcuts-help-btn" },
                        id: "open-shortcuts-btn",
                        aria_label: "Keyboard shortcuts (?)",
                        "aria-haspopup": "dialog",
                        "aria-expanded": "{shortcuts_modal_open()}",
                        title: "Keyboard shortcuts (?)",
                        onclick: move |_| {
                            let next = !shortcuts_modal_open();
                            shortcuts_modal_open.set(next);
                            if next {
                                clear_hover_card_signal(hovered_card);
                                focus_shortcuts_modal();
                            } else {
                                restore_shortcuts_trigger_focus();
                            }
                        },
                        span { "aria-hidden": "true", "?" }
                    }
                }
            }

            // Master Duel Meta–Inspired Card Browser Overlay Modal (local overlay state, not a route)
            div {
                id: "search-overlay-modal",
                class: if overlay_is_open { "search-overlay-backdrop open" } else { "search-overlay-backdrop" },
                onclick: move |_| {
                    browse_overlay_open_sig.set(false);
                    clear_hover_card_signal(hovered_card);
                    blur_explorer_search_input();
                },
                div {
                    id: "view-corpus",
                    class: "tab-view corpus-browser-box search-overlay-dialog",
                    tabindex: "-1",
                    onclick: move |evt| evt.stop_propagation(),
                    onkeydown: move |evt| {
                        let mods = evt.modifiers();
                        let no_mods =
                            !mods.ctrl() && !mods.meta() && !mods.alt() && !mods.shift();
                        if !overlay_is_open || !no_mods {
                            return;
                        }
                        match evt.key() {
                            Key::PageUp => {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if !is_search_pending && explorer_cur_page > 0 {
                                    clear_hover_card_signal(hovered_card);
                                    let target_page = explorer_cur_page - 1;
                                    let mut ctrl_w = explorer_pagination_ctrl.write();
                                    ctrl_w.navigate_explicit(
                                        target_page,
                                        explorer_page_size,
                                        total_filtered_count,
                                    );
                                    save_browse_session_state(
                                        &q_for_dialog_page_nav,
                                        ctrl_w.pagination.page,
                                        ctrl_w.pagination.per_page,
                                        ctrl_w.pagination.anchor_idx,
                                    );
                                }
                            }
                            Key::PageDown => {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if !is_search_pending && explorer_has_next {
                                    clear_hover_card_signal(hovered_card);
                                    let target_page = explorer_cur_page + 1;
                                    let mut ctrl_w = explorer_pagination_ctrl.write();
                                    ctrl_w.navigate_explicit(
                                        target_page,
                                        explorer_page_size,
                                        total_filtered_count,
                                    );
                                    save_browse_session_state(
                                        &q_for_dialog_page_nav,
                                        ctrl_w.pagination.page,
                                        ctrl_w.pagination.per_page,
                                        ctrl_w.pagination.anchor_idx,
                                    );
                                }
                            }
                            Key::Home if !is_active_element_editable() => {
                                evt.prevent_default();
                                evt.stop_propagation();
                                clear_hover_card_signal(hovered_card);
                                if !is_search_pending && explorer_cur_page > 0 {
                                    let mut ctrl_w = explorer_pagination_ctrl.write();
                                    ctrl_w.navigate_explicit(
                                        0,
                                        explorer_page_size,
                                        total_filtered_count,
                                    );
                                    save_browse_session_state(
                                        &q_for_dialog_page_nav,
                                        ctrl_w.pagination.page,
                                        ctrl_w.pagination.per_page,
                                        ctrl_w.pagination.anchor_idx,
                                    );
                                }
                            }
                            Key::End if !is_active_element_editable() => {
                                evt.prevent_default();
                                evt.stop_propagation();
                                clear_hover_card_signal(hovered_card);
                                let last_page = explorer_total_pages.saturating_sub(1);
                                if !is_search_pending && explorer_cur_page < last_page {
                                    let mut ctrl_w = explorer_pagination_ctrl.write();
                                    ctrl_w.navigate_explicit(
                                        last_page,
                                        explorer_page_size,
                                        total_filtered_count,
                                    );
                                    save_browse_session_state(
                                        &q_for_dialog_page_nav,
                                        ctrl_w.pagination.page,
                                        ctrl_w.pagination.per_page,
                                        ctrl_w.pagination.anchor_idx,
                                    );
                                }
                            }
                            _ => {}
                        }
                    },
                    div { class: "overlay-header-bar",
                        div { class: "overlay-title-cluster",
                            span { class: "browser-title", "Card Browser" }
                            span { class: "browser-count-badge",
                                "Showing {explorer_start_idx}–{explorer_end_idx} of {total_filtered_count} cards"
                            }
                        }
                        div { class: "overlay-header-controls",
                            button {
                                r#type: "button",
                                id: "close-search-overlay-btn",
                                class: "overlay-close-btn",
                                onclick: move |_| {
                                    browse_overlay_open_sig.set(false);
                                    clear_hover_card_signal(hovered_card);
                                    blur_explorer_search_input();
                                },
                                "✕ Close"
                            }
                        }
                    }

                    div {
                        class: "similar-cards-toolbar overlay-pagination-toolbar",
                        "data-explorer-toolbar": "true",
                        div { class: "similar-search-wrap",
                            div { class: "explorer-search-field",
                            input {
                                r#type: "search",
                                id: "explorer-search-input",
                                class: "similar-search-input",
                                "data-explorer-search-input": "true",
                                placeholder: "Filter cards by name...",
                                autocomplete: "off",
                                autocorrect: "off",
                                autocapitalize: "off",
                                spellcheck: "false",
                                value: "{draft_q}",
                                onkeydown: move |evt| {
                                    let mods = evt.modifiers();
                                    let no_mods =
                                        !mods.ctrl() && !mods.meta() && !mods.alt() && !mods.shift();
                                    if !no_mods {
                                        return;
                                    }
                                    match evt.key() {
                                        Key::Enter => {
                                            evt.prevent_default();
                                            evt.stop_propagation();
                                            let committed_opt =
                                                explorer_search_debounce.write().flush_now();
                                            if let Some(committed) = committed_opt {
                                                explorer_pagination_ctrl
                                                    .write()
                                                    .reset(explorer_page_size);
                                                save_browse_session_state(
                                                    &committed,
                                                    0,
                                                    explorer_page_size,
                                                    0,
                                                );
                                                let cur_route = router().current::<Route>();
                                                if cur_route.search_query() != committed {
                                                    nav.replace(
                                                        cur_route.with_search_query(committed),
                                                    );
                                                }
                                            }
                                        }
                                        Key::ArrowDown => {
                                            evt.prevent_default();
                                            evt.stop_propagation();
                                            clear_hover_card_signal(hovered_card);
                                            if !is_search_pending {
                                                focus_modal_grid_tile("card-list", 0, false);
                                            }
                                        }
                                        Key::PageUp => {
                                            evt.prevent_default();
                                            evt.stop_propagation();
                                            if !is_search_pending && explorer_cur_page > 0 {
                                                clear_hover_card_signal(hovered_card);
                                                let target_page = explorer_cur_page - 1;
                                                let mut ctrl_w = explorer_pagination_ctrl.write();
                                                ctrl_w.navigate_explicit(
                                                    target_page,
                                                    explorer_page_size,
                                                    total_filtered_count,
                                                );
                                                save_browse_session_state(
                                                    &q_for_input_page_nav,
                                                    ctrl_w.pagination.page,
                                                    ctrl_w.pagination.per_page,
                                                    ctrl_w.pagination.anchor_idx,
                                                );
                                            }
                                        }
                                        Key::PageDown => {
                                            evt.prevent_default();
                                            evt.stop_propagation();
                                            if !is_search_pending && explorer_has_next {
                                                clear_hover_card_signal(hovered_card);
                                                let target_page = explorer_cur_page + 1;
                                                let mut ctrl_w = explorer_pagination_ctrl.write();
                                                ctrl_w.navigate_explicit(
                                                    target_page,
                                                    explorer_page_size,
                                                    total_filtered_count,
                                                );
                                                save_browse_session_state(
                                                    &q_for_input_page_nav,
                                                    ctrl_w.pagination.page,
                                                    ctrl_w.pagination.per_page,
                                                    ctrl_w.pagination.anchor_idx,
                                                );
                                            }
                                        }
                                        _ => {}
                                    }
                                },
                                oninput: move |evt| {
                                    let new_q = evt.value();
                                    let token_opt = explorer_search_debounce.write().edit(&new_q);
                                    if let Some(token) = token_opt {
                                        spawn(async move {
                                            sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                            if !explorer_search_debounce.peek().can_commit(token) {
                                                return;
                                            }
                                            let committed_opt = explorer_search_debounce
                                                .write()
                                                .commit_if_current(token);
                                            if let Some(committed) = committed_opt {
                                                let page_sz = explorer_tiling_sig.peek().per_page;
                                                explorer_pagination_ctrl.write().reset(page_sz);
                                                save_browse_session_state(&committed, 0, page_sz, 0);
                                                if *browse_overlay_open_sig.peek() {
                                                    let cur_route = router().current::<Route>();
                                                    if cur_route.search_query() != committed {
                                                        nav.replace(
                                                            cur_route.with_search_query(committed),
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                },
                            }
                            if !draft_q.is_empty() || !q.is_empty() {
                                button {
                                    r#type: "button",
                                    id: "explorer-search-clear-btn",
                                    class: "explorer-search-clear",
                                    "data-explorer-search-clear": "true",
                                    aria_label: "Clear card search",
                                    title: "Clear search",
                                    onclick: move |_| {
                                        explorer_search_debounce.write().set_immediate("");
                                        explorer_pagination_ctrl.write().reset(explorer_page_size);
                                        save_browse_session_state("", 0, explorer_page_size, 0);
                                        let cur_route = router().current::<Route>();
                                        if !cur_route.search_query().is_empty() {
                                            nav.replace(cur_route.with_search_query(String::new()));
                                        }
                                        focus_explorer_search_input();
                                    },
                                    span { class: "explorer-search-clear-label", "Clear" }
                                    span {
                                        class: "explorer-search-clear-icon",
                                        "aria-hidden": "true",
                                        "✕"
                                    }
                                }
                            }
                            }
                            div { class: "mdm-sort-controls-wrap",
                                select {
                                    id: "explorer-sort-select",
                                    class: "mdm-facet-select mdm-sort-select",
                                    "data-sort-select": "explorer",
                                    "aria-label": "Sort cards by",
                                    value: "{explorer_sort_field.code()}",
                                    onchange: move |evt| {
                                        if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                            let mut next_f = explorer_filter();
                                            next_f.set_sort_field(next_field);
                                            explorer_filter.set(next_f);
                                            reset_browse_page();
                                        }
                                    },
                                    for &field_opt in CardSortField::ALL {
                                        option {
                                            value: "{field_opt.code()}",
                                            selected: explorer_sort_field == field_opt,
                                            "Sort: {field_opt.label()}"
                                        }
                                    }
                                }
                                button {
                                    r#type: "button",
                                    id: "explorer-sort-dir-btn",
                                    class: "pagination-btn mdm-sort-dir-btn",
                                    "data-sort-dir-toggle": "explorer",
                                    "data-sort-dir": "{explorer_sort_dir.code()}",
                                    title: "Toggle ascending / descending sort order",
                                    onclick: move |_| {
                                        let mut next_f = explorer_filter();
                                        next_f.toggle_sort_direction();
                                        explorer_filter.set(next_f);
                                        reset_browse_page();
                                    },
                                    "{explorer_sort_dir.button_label()}"
                                }
                            }
                            button {
                                r#type: "button",
                                id: "explorer-toggle-filters-btn",
                                class: if show_explorer_filters() || has_active_explorer_facets {
                                    "filter-chip mdm-filter-toggle-btn active"
                                } else {
                                    "filter-chip mdm-filter-toggle-btn"
                                },
                                "data-toggle-explorer-filters": "true",
                                "aria-expanded": "{show_explorer_filters()}",
                                onclick: move |_| show_explorer_filters.set(!show_explorer_filters()),
                                if show_explorer_filters() {
                                    if explorer_facet_count > 0 {
                                        "Hide Filters ({explorer_facet_count}) ▴"
                                    } else {
                                        "Hide Filters ▴"
                                    }
                                } else if explorer_facet_count > 0 {
                                    "Filters ({explorer_facet_count}) ▾"
                                } else {
                                    "Filters ▾"
                                }
                            }
                            if !draft_q.is_empty()
                                || !q.is_empty()
                                || has_active_explorer_facets
                                || has_explorer_sort
                            {
                                button {
                                    r#type: "button",
                                    id: "explorer-reset-facets-btn",
                                    class: "filter-chip mdm-reset-chip",
                                    onclick: move |_| {
                                        explorer_search_debounce.write().set_immediate("");
                                        explorer_filter.set(CardSearchFilter::default());
                                        explorer_reset_epoch.set(explorer_reset_epoch() + 1);
                                        explorer_pagination_ctrl.write().reset(explorer_page_size);
                                        save_browse_session_state("", 0, explorer_page_size, 0);
                                        let cur_route = router().current::<Route>();
                                        if !cur_route.search_query().is_empty() {
                                            nav.replace(cur_route.with_search_query(String::new()));
                                        }
                                        focus_explorer_search_input();
                                    },
                                    "✕ Reset"
                                }
                            }
                        }
                        div {
                            class: "similar-pagination-controls",
                            id: "explorer-pagination-controls",
                            button {
                                r#type: "button",
                                id: "explorer-page-prev",
                                class: "pagination-btn pagination-prev",
                                "data-page-action": "prev",
                                disabled: is_search_pending || !explorer_has_prev,
                                onclick: move |_| {
                                    if !is_search_pending && explorer_cur_page > 0 {
                                        let target_page = explorer_cur_page - 1;
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            target_page,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_prev_page,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                    }
                                },
                                "‹ Prev"
                            }
                            span {
                                class: "pagination-info",
                                id: "explorer-page-info",
                                "data-page-current": "{explorer_cur_page + 1}",
                                "data-page-total": "{explorer_total_pages}",
                                "data-page-size": "{explorer_page_size}",
                                "data-anchor-index": "{explorer_anchor_idx}",
                                "Page {explorer_cur_page + 1} / {explorer_total_pages}"
                            }
                            button {
                                r#type: "button",
                                id: "explorer-page-next",
                                class: "pagination-btn pagination-next",
                                "data-page-action": "next",
                                disabled: is_search_pending || !explorer_has_next,
                                onclick: move |_| {
                                    if !is_search_pending && explorer_has_next {
                                        let target_page = explorer_cur_page + 1;
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            target_page,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_next_page,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                    }
                                },
                                "Next ›"
                            }
                        }
                    }

                    // Unified Single-Click Multi-Faceted Filter Panel
                    if show_explorer_filters() {
                        CardFilterPanelView {
                            filter: active_explorer_filter.clone(),
                            section_idx: None,
                            card_index: Some(card_index),
                            reset_epoch: explorer_reset_epoch(),
                            on_change: move |next_filter: CardSearchFilter| {
                                explorer_filter.set(next_filter);
                                reset_browse_page();
                            },
                        }
                    }

                    div {
                        class: "card-list mdm-card-grid",
                        id: "card-list",
                        role: "listbox",
                        "aria-label": "Yu-Gi-Oh! Card List",
                        "aria-busy": "{is_search_pending}",
                        "data-grid-cols": "{explorer_tiling.cols}",
                        "data-grid-rows": "{explorer_tiling.rows}",
                        "data-page-size": "{explorer_page_size}",
                        "data-anchor-index": "{explorer_anchor_idx}",
                        onkeydown: move |evt| {
                            let mods = evt.modifiers();
                            if mods.ctrl() || mods.meta() || mods.alt() {
                                return;
                            }
                            if !mods.shift() {
                                let dir_opt = match evt.key() {
                                    Key::ArrowLeft => Some(GridDirection::Left),
                                    Key::ArrowRight => Some(GridDirection::Right),
                                    Key::ArrowUp => Some(GridDirection::Up),
                                    Key::ArrowDown => Some(GridDirection::Down),
                                    _ => None,
                                };
                                if let Some(dir) = dir_opt {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    clear_hover_card_signal(hovered_card);
                                    if is_search_pending {
                                        return;
                                    }
                                    let (active_opt, total, live_cols) =
                                        read_modal_grid_focus_state("card-list")
                                            .unwrap_or((None, 0, explorer_tiling.cols));
                                    let current_idx = active_opt.unwrap_or(0);
                                    let cols = if live_cols > 0 {
                                        live_cols
                                    } else {
                                        explorer_tiling.cols
                                    };
                                    match step_grid_focus(current_idx, total, cols, dir) {
                                        GridFocusStep::FocusTile(next_idx) => {
                                            focus_modal_grid_tile("card-list", next_idx, false);
                                        }
                                        GridFocusStep::ReturnToSearch => {
                                            focus_input_with_select("explorer-search-input", false);
                                        }
                                        GridFocusStep::Stay => {}
                                    }
                                    return;
                                }
                                if evt.key() == Key::PageUp {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    if !is_search_pending && explorer_cur_page > 0 {
                                        clear_hover_card_signal(hovered_card);
                                        let target_page = explorer_cur_page - 1;
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            target_page,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_grid_key_nav,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                        drop(ctrl_w);
                                        focus_modal_grid_tile("card-list", 0, true);
                                    }
                                    return;
                                }
                                if evt.key() == Key::PageDown {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    if !is_search_pending && explorer_has_next {
                                        clear_hover_card_signal(hovered_card);
                                        let target_page = explorer_cur_page + 1;
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            target_page,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_grid_key_nav,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                        drop(ctrl_w);
                                        focus_modal_grid_tile("card-list", 0, true);
                                    }
                                    return;
                                }
                                if evt.key() == Key::Home {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    clear_hover_card_signal(hovered_card);
                                    if !is_search_pending && explorer_cur_page > 0 {
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            0,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_grid_key_nav,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                        drop(ctrl_w);
                                        focus_modal_grid_tile("card-list", 0, true);
                                    }
                                    return;
                                }
                                if evt.key() == Key::End {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    clear_hover_card_signal(hovered_card);
                                    let last_page = explorer_total_pages.saturating_sub(1);
                                    if !is_search_pending && explorer_cur_page < last_page {
                                        let mut ctrl_w = explorer_pagination_ctrl.write();
                                        ctrl_w.navigate_explicit(
                                            last_page,
                                            explorer_page_size,
                                            total_filtered_count,
                                        );
                                        save_browse_session_state(
                                            &q_for_grid_key_nav,
                                            ctrl_w.pagination.page,
                                            ctrl_w.pagination.per_page,
                                            ctrl_w.pagination.anchor_idx,
                                        );
                                        drop(ctrl_w);
                                        focus_modal_grid_tile("card-list", 0, true);
                                    }
                                    return;
                                }
                            }
                            if let Key::Character(ref s) = evt.key() {
                                if let Some(ch) = is_type_to_search_char(s) {
                                    evt.prevent_default();
                                    evt.stop_propagation();
                                    clear_hover_card_signal(hovered_card);
                                    let mut next_q = explorer_search_debounce
                                        .peek()
                                        .draft_query()
                                        .to_string();
                                    next_q.push(ch);
                                    focus_and_seed_modal_search_input(
                                        "explorer-search-input",
                                        &next_q,
                                    );
                                    let token_opt = explorer_search_debounce.write().edit(&next_q);
                                    if let Some(token) = token_opt {
                                        spawn(async move {
                                            sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                            if !explorer_search_debounce.peek().can_commit(token) {
                                                return;
                                            }
                                            let committed_opt = explorer_search_debounce
                                                .write()
                                                .commit_if_current(token);
                                            if let Some(committed) = committed_opt {
                                                let page_sz = explorer_tiling_sig.peek().per_page;
                                                explorer_pagination_ctrl.write().reset(page_sz);
                                                save_browse_session_state(
                                                    &committed, 0, page_sz, 0,
                                                );
                                                if *browse_overlay_open_sig.peek() {
                                                    let cur_route = router().current::<Route>();
                                                    if cur_route.search_query() != committed {
                                                        nav.replace(
                                                            cur_route.with_search_query(committed),
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                            }
                        },
                        if is_search_pending {
                            CardListLoadingView {}
                        } else if filtered_cards.is_empty() {
                            div { class: "card-list-empty",
                                if q.trim().is_empty() {
                                    "No matching cards found for this filter."
                                } else {
                                    "No cards match \"{q}\"."
                                }
                            }
                        } else {
                            for card_item in filtered_cards {
                                {
                                    let cid = card_item.id;
                                    let is_selected = current_card_id == Some(cid);
                                    let q_for_tile = q.clone();
                                    rsx! {
                                        CardTileView {
                                            key: "card-item-{cid}",
                                            card: card_item,
                                            variant: CardTileVariant::CorpusList { is_selected },
                                            load_artwork: overlay_is_open,
                                            to: Route::CardTab {
                                                card_id: cid,
                                                tab: fallback_tab,
                                                q: q_for_tile,
                                            },
                                            on_select: move |_| {
                                                browse_overlay_open_sig.set(false);
                                                clear_hover_card_signal(hovered_card);
                                                blur_explorer_search_input();
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if matches!(current_route, Route::NotFound { .. }) || is_bootcamp_route {
                // Rendered by `Outlet::<Route>` (`NotFound` / `Bootcamp` / `BootcampChapter` / `BootcampLesson`)
            } else if is_home_route {
                // Single-source-of-truth `#home-landing` renders beneath `.topbar` via `sync_home_landing_visibility(true)`.
            } else if let CardRouteResolution::NotFound(missing_card_id) = card_route_resolution {
                CardNotFoundView {
                    card_id: missing_card_id,
                    total_cards: idx_rc.cards().len(),
                }
            } else {
                {
                    let (ws_mode, ws_card_id, ws_tab, ws_sandbox_preset, ws_req_preset) =
                        match &current_route {
                            Route::Card { card_id, .. } => (
                                ActiveMode::Corpus,
                                *card_id,
                                WorkspaceTab::Matches,
                                None,
                                None,
                            ),
                            Route::CardMatchesPreset {
                                card_id, preset, ..
                            } => (
                                ActiveMode::Corpus,
                                *card_id,
                                WorkspaceTab::Matches,
                                None,
                                Some(*preset),
                            ),
                            Route::CardTab { card_id, tab, .. } => (
                                if *tab == WorkspaceTab::Studio {
                                    ActiveMode::Sandbox
                                } else {
                                    ActiveMode::Corpus
                                },
                                *card_id,
                                *tab,
                                None,
                                None,
                            ),
                            Route::Studio { .. } => {
                                let editor_id = ctx.editor_card.peek().id;
                                let cid = if editor_id == 99999999 {
                                    99999999
                                } else {
                                    fallback_card_id.unwrap_or(99999999)
                                };
                                (
                                    ActiveMode::Sandbox,
                                    cid,
                                    WorkspaceTab::Studio,
                                    None,
                                    None,
                                )
                            }
                            Route::StudioPreset { preset, .. } => (
                                ActiveMode::Sandbox,
                                99999999,
                                WorkspaceTab::Studio,
                                Some(*preset),
                                None,
                            ),
                            Route::Home { .. }
                            | Route::Bootcamp { .. }
                            | Route::BootcampChapter { .. }
                            | Route::BootcampLesson { .. }
                            | Route::NotFound { .. } => unreachable!(),
                        };
                    rsx! {
                        WorkspaceRouteContent {
                            mode: ws_mode,
                            card_id: ws_card_id,
                            tab: ws_tab,
                            sandbox_preset: ws_sandbox_preset,
                            req_preset: ws_req_preset,
                            q: ws_q,
                        }
                    }
                }
            }

            Outlet::<Route> {}

            ShortcutsModalView {
                is_open: shortcuts_modal_open(),
                on_close: move |_| {
                    shortcuts_modal_open.set(false);
                    restore_shortcuts_trigger_focus();
                },
            }

            CardHoverPreviewView {
                card_index,
                hovered_card,
            }
        }
    }
}

#[component]
fn Home(q: String) -> Element {
    let _ = q;
    rsx! {}
}

#[component]
fn Card(card_id: u32, q: String) -> Element {
    let _ = (card_id, q);
    rsx! {}
}

#[component]
fn CardMatchesPreset(card_id: u32, preset: RequirementPresetKey, q: String) -> Element {
    let _ = (card_id, preset, q);
    rsx! {}
}

#[component]
fn CardTab(card_id: u32, tab: WorkspaceTab, q: String) -> Element {
    let _ = (card_id, tab, q);
    rsx! {}
}

#[component]
fn Studio(q: String) -> Element {
    let _ = q;
    rsx! {}
}

#[component]
fn StudioPreset(preset: SandboxPresetKey, q: String) -> Element {
    let _ = (preset, q);
    rsx! {}
}

#[component]
fn Bootcamp(q: String) -> Element {
    let _ = q;
    rsx! {
        BootcampOverviewView {}
    }
}

#[component]
fn BootcampChapter(chapter: BootcampChapterKey, q: String) -> Element {
    rsx! {
        BootcampView {
            chapter,
            lesson_slug: None,
            initial_query: q,
        }
    }
}

#[component]
fn BootcampLesson(chapter: BootcampChapterKey, lesson: String, q: String) -> Element {
    rsx! {
        BootcampView {
            chapter,
            lesson_slug: Some(lesson),
            initial_query: q,
        }
    }
}

#[component]
fn NotFound(segments: Vec<String>) -> Element {
    let mut ctx = use_context::<AppContext>();
    let joined = segments.join("/");
    rsx! {
        main { class: "workspace-grid",
            section {
                class: "panel hero-card-overview-card",
                id: "route-not-found-panel",
                div { class: "hero-overview-top",
                    div { class: "hero-overview-title-group",
                        h2 { class: "hero-overview-title", "Page Not Found" }
                        span { class: "brand-sub", "No route matched \"/{joined}\"." }
                    }
                    div { class: "not-found-actions",
                        button {
                            r#type: "button",
                            class: "primary-btn",
                            id: "not-found-browse-link",
                            onclick: move |_| ctx.browse_overlay_open.set(true),
                            "Browse Cards"
                        }
                        Link {
                            to: Route::Home {
                                q: String::new(),
                            },
                            class: "filter-chip",
                            id: "not-found-home-link",
                            "Back to Home"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn CardNotFoundView(card_id: u32, total_cards: usize) -> Element {
    let mut ctx = use_context::<AppContext>();
    rsx! {
        main { class: "workspace-grid",
            section {
                class: "panel hero-card-overview-card card-not-found-panel",
                id: "card-not-found-panel",
                div { class: "hero-overview-top",
                    div { class: "hero-overview-title-group",
                        h2 { class: "hero-overview-title", "Card Not Found" }
                        p { class: "card-not-found-copy",
                            "No card with passcode #{card_id:08} exists in the {total_cards}-card database."
                        }
                    }
                    div { class: "not-found-actions",
                        button {
                            r#type: "button",
                            class: "primary-btn",
                            id: "card-not-found-browse-link",
                            onclick: move |_| ctx.browse_overlay_open.set(true),
                            "Browse Cards"
                        }
                        Link {
                            to: Route::Home {
                                q: String::new(),
                            },
                            class: "filter-chip",
                            id: "card-not-found-home-link",
                            "Back to Home"
                        }
                    }
                }
            }
        }
    }
}

#[inline]
const fn is_duel_board_visible(show_board_pane: bool, browse_overlay_open: bool) -> bool {
    show_board_pane && !browse_overlay_open
}

#[component]
fn WorkspaceRouteContent(
    mode: ActiveMode,
    card_id: u32,
    tab: WorkspaceTab,
    sandbox_preset: Option<SandboxPresetKey>,
    req_preset: Option<RequirementPresetKey>,
    q: String,
) -> Element {
    let mut ctx = use_context::<AppContext>();
    let nav = use_navigator();

    // Keep last corpus card ID and tab updated for `/studio` return links
    if mode == ActiveMode::Corpus
        && card_id != 99999999
        && *ctx.last_corpus_card_id.peek() != Some(card_id)
    {
        ctx.last_corpus_card_id.set(Some(card_id));
    }
    if tab != WorkspaceTab::Studio && *ctx.last_corpus_tab.peek() != tab {
        ctx.last_corpus_tab.set(tab);
    }

    let idx_rc = (ctx.card_index)();
    let target_key = (mode, card_id, sandbox_preset);
    let mut pending_step_sync_start: Option<usize> = None;

    if *ctx.last_synced_target.peek() != Some(target_key) {
        let same_card_mode_transition = is_same_card_mode_transition(
            *ctx.last_synced_target.peek(),
            mode,
            sandbox_preset,
            card_id,
            ctx.editor_card.peek().id,
        );
        let preserve_inline_query = sandbox_preset.is_none()
            && req_preset.is_none()
            && ctx.editor_card.peek().id == card_id
            && *ctx.last_synced_tab.peek() == tab
            && ctx.active_query.peek().is_some();

        ctx.last_synced_target.set(Some(target_key));
        if !same_card_mode_transition {
            pending_step_sync_start = Some(0);
        }

        if let Some(preset_key) = sandbox_preset {
            if let Some(preset_def) = SANDBOX_PRESETS.iter().find(|p| p.key == preset_key) {
                apply_sandbox_preset(preset_def, &mut ctx.editor_card, &mut ctx.active_query);
            }
        } else if card_id != 99999999 {
            if let Some(found) = idx_rc.get_card(card_id).cloned() {
                if *ctx.editor_card.peek() != found {
                    ctx.editor_card.set(found);
                }
            }
        }

        ctx.last_synced_req_preset.set(req_preset);
        if !preserve_inline_query {
            ctx.active_query
                .set(req_preset.map(|p| p.to_active_query()));
        }
        ctx.last_synced_tab.set(tab);
    } else {
        if *ctx.last_synced_req_preset.peek() != req_preset {
            ctx.last_synced_req_preset.set(req_preset);
            ctx.active_query
                .set(req_preset.map(|p| p.to_active_query()));
        }

        if *ctx.last_synced_tab.peek() != tab {
            ctx.last_synced_tab.set(tab);
            if tab != WorkspaceTab::Matches {
                ctx.active_query.set(None);
            }
        }
    }

    // Single-pass synchronous card compilation, requirement resolution, archetype membership, and tactical gist cache
    let compiled_cache = use_hook(|| Rc::new(std::cell::RefCell::new(None::<CachedCompiledCard>)));
    let board_meta_cache =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<BoardMetaCacheEntry>)));
    let current_card = (ctx.editor_card)();
    let pop_epoch = (ctx.popularity_epoch)();
    let (
        compiled_doc,
        visual_steps,
        resolved_requirements,
        archetype_sections,
        card_gist,
        desc_changed,
    ) = resolve_or_compile_card_cached(&compiled_cache, &current_card, &idx_rc, pop_epoch);
    let current_link_markers = LinkMarkers::from_bits_truncate(current_card.def as u32);
    let is_link_monster = current_card.card_type.contains(CardType::LINK);
    let board_meta = resolve_or_compute_board_meta_cached(
        &board_meta_cache,
        Some(&compiled_doc),
        Some(&card_gist),
        &visual_steps,
        Some(current_card.card_type),
        is_link_monster.then_some(current_link_markers),
    );
    let pendulum_step_count = count_pendulum_visual_steps(&compiled_doc);
    let effect_step_starts = collect_effect_step_starts(&compiled_doc);

    if let Some(preferred_start) = pending_step_sync_start {
        reset_card_selection_signals(
            current_card.id,
            &visual_steps,
            Some(&board_meta),
            preferred_start,
            true,
            &mut ctx,
        );
    } else if desc_changed {
        let cur = (*ctx.active_step_idx.peek()).unwrap_or(0);
        reset_card_selection_signals(
            current_card.id,
            &visual_steps,
            Some(&board_meta),
            cur,
            false,
            &mut ctx,
        );
    }

    // Automated step-by-step playback loop driven by the active effect's ordered `PlaythroughStop`
    // sequence (visiting both step-bearing conjunction frames and 0-step passive modal branches in
    // layout order, reading live context via a hook cell so card switches, `/studio` edits, and
    // rapid effect switches never let a sleeping task play stale stops or cancel a newer run).
    let latest_playback_ctx =
        use_hook(|| Rc::new(std::cell::RefCell::new(PlaybackRunState::new())));
    latest_playback_ctx.borrow_mut().sync_context(
        pending_step_sync_start.is_some() || desc_changed,
        current_card.id,
        &visual_steps,
        &board_meta,
    );
    let playback_ctx_for_effect = Rc::clone(&latest_playback_ctx);
    let is_playing_sig = ctx.is_playing;
    let active_step_idx_sig = ctx.active_step_idx;
    let active_step_range_sig = ctx.active_step_range;
    let active_effect_span_sig = ctx.active_effect_span;
    let active_passive_bullet_sig = ctx.active_passive_bullet;
    let branch_filter_sig = ctx.branch_step_filter;
    let board_selection_version_sig = ctx.board_selection_version;
    let editor_card_for_playback = ctx.editor_card;
    use_effect(move || {
        // Subscribe to card identity and user-selection transitions so switching cards or
        // selecting another effect/step/filter while playing re-resolves stops for the new scope
        // instead of continuing a stale loop or pausing playback.
        let _playback_card_id = (editor_card_for_playback)().id;
        let _selection_version = board_selection_version_sig();
        let playing = is_playing_sig();
        let (play_epoch, play_card_id, steps, meta) =
            playback_ctx_for_effect.borrow_mut().transition_run();
        let active_filter = branch_filter_sig.peek().clone();
        let cur_effect_span = *active_effect_span_sig.peek();
        let cur_step_range = *active_step_range_sig.peek();
        let cur_step_idx = *active_step_idx_sig.peek();
        let playback_ctx_task = Rc::clone(&playback_ctx_for_effect);
        if playing {
            let autoplay_stops = crate::components::duel_board::resolve_autoplay_stops(
                &steps,
                meta.as_deref(),
                cur_effect_span,
                cur_step_range,
                cur_step_idx,
                active_filter.as_deref(),
            );
            if !autoplay_stops.is_empty() {
                spawn(async move {
                    let stop_count = autoplay_stops.len();
                    let mut stop_index = 0usize;
                    while let Some(next_index) =
                        crate::components::duel_board::next_looping_stop_index(
                            stop_index, stop_count,
                        )
                    {
                        if !is_playing_sig()
                            || !playback_ctx_task.borrow().is_epoch_current(play_epoch)
                        {
                            break;
                        }
                        crate::components::duel_board::apply_playthrough_stop_to_signals(
                            autoplay_stops[stop_index],
                            play_card_id,
                            active_passive_bullet_sig,
                            active_step_idx_sig,
                            active_step_range_sig,
                        );
                        sleep_ms(1200).await;
                        stop_index = next_index;
                    }
                });
            }
        }
    });

    // When the user clicks an inline entity pill in PsctInspectorView, CardSvgView, Hero Lore, or DuelBoardView,
    // navigate to the Related Cards (`Matches`) tab via Dioxus Router so Back returns to the previous tab.
    let current_nav_params =
        use_hook(|| Rc::new(std::cell::RefCell::new((current_card.id, tab, q.clone()))));
    *current_nav_params.borrow_mut() = (current_card.id, tab, q.clone());
    let nav_params_for_effect = current_nav_params.clone();
    let active_query_sig = ctx.active_query;
    let mut last_tab_sig = ctx.last_synced_tab;
    use_effect(move || {
        if active_query_sig().is_some() {
            let (cur_card_id, cur_tab, cur_q) = nav_params_for_effect.borrow().clone();
            if cur_tab != WorkspaceTab::Matches && *last_tab_sig.peek() == cur_tab {
                last_tab_sig.set(WorkspaceTab::Matches);
                nav.push(Route::CardTab {
                    card_id: cur_card_id,
                    tab: WorkspaceTab::Matches,
                    q: cur_q,
                });
            }
        }
    });

    let total_req_matches: usize = resolved_requirements.iter().map(|r| r.cards.len()).sum();
    let archetype_count = archetype_sections.len();
    let total_archetype_cards: usize = archetype_sections.iter().map(|a| a.cards.len()).sum();
    let current_tab = tab;
    let show_board_pane = current_tab == WorkspaceTab::Board;
    let show_matches_pane = current_tab == WorkspaceTab::Matches;
    let show_archetype_pane = current_tab == WorkspaceTab::Archetype;
    let show_studio_pane = current_tab == WorkspaceTab::Studio;

    let active_art_url = resolve_card_art_url_from_ptr(current_card.id, current_card.art);
    let current_level_num = current_card.level_or_rank();
    let current_left_scale = current_card.left_scale();
    let current_right_scale = current_card.right_scale();
    let is_pendulum_monster = current_card.card_type.is_pendulum();

    let (active_frame_tag, active_frame_lower) =
        describe_frame_tag_and_slug(current_card.card_type.bits());
    let active_orb_url =
        resolve_ui_orb_asset_url(current_card.card_type.bits(), current_card.attribute.bits());
    let active_prop_badge = resolve_ui_property_badge(current_card.card_type.bits());
    let active_card_subtitle = format_card_subtitle(
        current_card.card_type.bits(),
        current_card.attribute.bits(),
        current_card.race.bits(),
        current_card.level,
        current_card.atk,
        current_card.def,
    );

    let mut editor_card_sig = ctx.editor_card;
    let current_meta_flags = ctx.card_index.read().card_meta_flags(current_card.id);

    rsx! {
        main { class: "workspace-grid",
            // Left Stage: Organic Hero Card Showcase + Tactical Card Dossier
            aside { class: "panel panel-left hero-card-stage",
                div {
                    class: "svg-card-stage",
                    "data-frame-theme": "{active_frame_lower}",
                    div { class: "svg-card-container", id: "svg-card-container",
                        CardSvgView {
                            card: current_card.clone(),
                            document: Rc::clone(&compiled_doc),
                            visual_steps: Rc::clone(&visual_steps),
                            art_url: active_art_url,
                            active_step_idx: ctx.active_step_idx,
                            active_step_range: ctx.active_step_range,
                            active_conjunction: ctx.active_conjunction,
                            timing_guide_open: Some(ctx.timing_guide_open),
                            active_query: ctx.active_query,
                            selection_version: Some(ctx.board_selection_version),
                            active_effect_span: Some(ctx.active_effect_span),
                            board_meta: Some(Rc::clone(&board_meta)),
                            branch_step_filter: Some(ctx.branch_step_filter),
                            active_passive_bullet: Some(ctx.active_passive_bullet),
                            on_toggle_link_marker: move |marker: LinkMarkers| {
                                let mut card = editor_card_sig.write();
                                toggle_card_link_marker(&mut card, marker, false);
                            },
                        }
                    }
                }
                CardDossierView {
                    card: current_card.clone(),
                    gist: Rc::clone(&card_gist),
                    visual_steps: Rc::clone(&visual_steps),
                    card_index: ctx.card_index,
                    archetype_sections: archetype_sections.clone(),
                    active_step_idx: ctx.active_step_idx,
                    active_step_range: ctx.active_step_range,
                    active_effect_span: ctx.active_effect_span,
                    active_query: ctx.active_query,
                    selection_version: Some(ctx.board_selection_version),
                    search_query: q.clone(),
                    document: Some(Rc::clone(&compiled_doc)),
                    board_meta: Some(Rc::clone(&board_meta)),
                    branch_step_filter: Some(ctx.branch_step_filter),
                    active_passive_bullet: Some(ctx.active_passive_bullet),
                }
            }

            // Right Stage: High-Contrast Card Overview & Player-Friendly Tabs
            div { class: "right-stage-container",
                section { class: "panel hero-card-overview-card",
                    div { class: "hero-overview-top",
                        div { class: "hero-overview-title-group",
                            h2 { class: "hero-overview-title", "{current_card.name}" }
                            div { class: "hero-overview-badges",
                                span { class: "card-frame-tag frame-tag-{active_frame_lower}", "{active_frame_tag}" }
                                {render_master_duel_overview_badge(current_card.id, current_meta_flags, MdRaritySurface::Hero)}
                                span { class: "hero-stat-pill",
                                    for orb_src in [active_orb_url] {
                                        img {
                                            key: "hero-orb-{orb_src}",
                                            class: "ui-attribute-orb-badge",
                                            src: "{orb_src}",
                                            alt: "Attribute Orb",
                                            width: "20",
                                            height: "20",
                                        }
                                    }
                                    if let Some((prop_name, _prop_sym, prop_icon_url)) = active_prop_badge {
                                        for prop_src in [prop_icon_url] {
                                            img {
                                                key: "hero-prop-{prop_src}",
                                                class: "ui-property-icon-badge",
                                                "data-property-icon": "{prop_name}",
                                                src: "{prop_src}",
                                                alt: "{prop_name}",
                                                title: "{prop_name} Icon",
                                                width: "20",
                                                height: "20",
                                            }
                                        }
                                    }
                                    span { "{active_card_subtitle}" }
                                }
                                span { class: "hero-passcode-pill", "#{current_card.id:08}" }
                            }
                        }
                        button {
                            r#type: "button",
                            class: "filter-chip",
                            onclick: move |_| ctx.browse_overlay_open.set(true),
                            "Switch Card (⊞)"
                        }
                    }
                    PsctInspectorView {
                        card: current_card.clone(),
                        document: Rc::clone(&compiled_doc),
                        visual_steps: Rc::clone(&visual_steps),
                        active_step_idx: ctx.active_step_idx,
                        active_step_range: ctx.active_step_range,
                        active_conjunction: ctx.active_conjunction,
                        timing_guide_open: Some(ctx.timing_guide_open),
                        active_query: ctx.active_query,
                        selection_version: Some(ctx.board_selection_version),
                        active_effect_span: Some(ctx.active_effect_span),
                        board_meta: Some(Rc::clone(&board_meta)),
                        branch_step_filter: Some(ctx.branch_step_filter),
                        active_passive_bullet: Some(ctx.active_passive_bullet),
                    }
                }

                nav {
                    class: "workspace-seg-bar",
                    role: "tablist",
                    "aria-label": "Card Guide Tabs",
                    div { class: "seg-tabs-group",
                        Link {
                            to: Route::CardTab {
                                card_id: current_card.id,
                                tab: WorkspaceTab::Matches,
                                q: q.clone(),
                            },
                            id: "tab-matches",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Matches { "seg-tab-btn active" } else { "seg-tab-btn" },
                            span { "Related Cards" }
                            if total_req_matches > 0 {
                                span { class: "seg-badge", "{total_req_matches}" }
                            }
                        }
                        Link {
                            to: Route::CardTab {
                                card_id: current_card.id,
                                tab: WorkspaceTab::Archetype,
                                q: q.clone(),
                            },
                            id: "tab-archetype",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Archetype { "seg-tab-btn active" } else { "seg-tab-btn" },
                            onclick: move |_| {
                                ctx.active_query.set(None);
                            },
                            span { "Archetype" }
                            if archetype_count > 0 {
                                span {
                                    class: "seg-badge",
                                    "data-archetype-count": "{archetype_count}",
                                    "data-archetype-card-count": "{total_archetype_cards}",
                                    "{archetype_count}"
                                }
                            }
                        }
                        Link {
                            to: Route::CardTab {
                                card_id: current_card.id,
                                tab: WorkspaceTab::Board,
                                q: q.clone(),
                            },
                            id: "tab-board",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Board { "seg-tab-btn active" } else { "seg-tab-btn" },
                            onclick: move |_| {
                                ctx.active_query.set(None);
                            },
                            span { "Board Playthrough" }
                            {
                                let total_visible_steps = visible_step_count(&visual_steps);
                                (total_visible_steps > 0).then(|| rsx! {
                                    span { class: "seg-badge", "{total_visible_steps}" }
                                })
                            }
                        }
                        if current_tab == WorkspaceTab::Studio || current_card.id == 99999999 {
                            Link {
                                to: Route::Studio {
                                    q: q.clone(),
                                },
                                id: "tab-custom",
                                role: "tab",
                                class: if current_tab == WorkspaceTab::Studio { "seg-tab-btn active" } else { "seg-tab-btn" },
                                span { "Custom Card" }
                            }
                        }
                    }
                }

                div {
                    class: if current_tab == WorkspaceTab::Studio {
                        "right-panes-stack studio-mode"
                    } else {
                        "right-panes-stack"
                    },

                    // Pane 1: Related & Searchable Cards
                    div {
                        class: if show_matches_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        RequirementDrawerView {
                            current_card_id: current_card.id,
                            card_index: ctx.card_index,
                            card_requirements: resolved_requirements,
                            active_query: ctx.active_query,
                            search_query: q.clone(),
                            is_visible: show_matches_pane,
                            drawer_cols: Some((ctx.drawer_cols)()),
                            modal_tiling: Some((ctx.explorer_tiling)()),
                            browse_overlay_open: (ctx.browse_overlay_open)(),
                            popularity_epoch: pop_epoch,
                        }
                    }

                    // Pane 2: Archetype Membership
                    div {
                        id: "view-archetype",
                        class: if show_archetype_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        ArchetypeMembershipView {
                            current_card_id: current_card.id,
                            current_card_name: current_card.name.clone(),
                            card_index: ctx.card_index,
                            archetype_sections,
                            search_query: q.clone(),
                            is_visible: show_archetype_pane,
                            drawer_cols: Some((ctx.drawer_cols)()),
                            modal_tiling: Some((ctx.explorer_tiling)()),
                            browse_overlay_open: (ctx.browse_overlay_open)(),
                            popularity_epoch: pop_epoch,
                        }
                    }

                    // Pane 3: Step-by-Step Board Playthrough
                    div {
                        class: if show_board_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        DuelBoardView {
                            visual_steps: Rc::clone(&visual_steps),
                            active_step_idx: ctx.active_step_idx,
                            active_step_range: ctx.active_step_range,
                            active_query: ctx.active_query,
                            is_playing: ctx.is_playing,
                            selection_version: Some(ctx.board_selection_version),
                            is_visible: is_duel_board_visible(show_board_pane, (ctx.browse_overlay_open)()),
                            card_index: Some(ctx.card_index),
                            card_id: current_card.id,
                            card_name: current_card.name.clone(),
                            pendulum_step_count,
                            card_type: Some(current_card.card_type),
                            link_markers: is_link_monster.then_some(current_link_markers),
                            effect_step_starts,
                            document: Some(Rc::clone(&compiled_doc)),
                            gist: Some(Rc::clone(&card_gist)),
                            board_meta: Some(Rc::clone(&board_meta)),
                            active_effect_span: Some(ctx.active_effect_span),
                            branch_step_filter: Some(ctx.branch_step_filter),
                            active_passive_bullet: Some(ctx.active_passive_bullet),
                            div {}
                        }
                    }

                    // Pane 3: Custom Card Builder
                    div {
                        id: "view-custom",
                        class: if show_studio_pane { "workspace-pane panel live-editor-panel" } else { "workspace-pane panel live-editor-panel workspace-pane-hidden" },
                        div { class: "panel-header",
                            div {
                                h2 { "Custom Card Builder" }
                                span { class: "brand-sub", "Write or edit any card effect to see its breakdown and board playthrough in real time." }
                            }
                        }
                        div { class: "custom-form",
                            div { class: "sandbox-presets",
                                span { class: "preset-label", "Example Templates:" }
                                for preset in SANDBOX_PRESETS {
                                    {
                                        let p_key = preset.key;
                                        let p_slug = p_key.to_string();
                                        let is_preset_active = sandbox_preset == Some(p_key);
                                        let p_cls = if is_preset_active {
                                            "filter-chip active"
                                        } else {
                                            "filter-chip"
                                        };
                                        let q_for_preset = q.clone();
                                        rsx! {
                                            Link {
                                                key: "preset-{p_slug}",
                                                to: Route::StudioPreset {
                                                    preset: p_key,
                                                    q: q_for_preset,
                                                },
                                                class: "{p_cls}",
                                                "data-sandbox-preset": "{p_slug}",
                                                "{preset.label}"
                                            }
                                        }
                                    }
                                }
                            }

                            label {
                                "Card Effect Text"
                                textarea {
                                    id: "custom-card-desc",
                                    rows: "4",
                                    value: "{current_card.desc}",
                                    oninput: move |evt| {
                                        let new_desc = evt.value();
                                        let mut updated = ctx.editor_card.peek().clone();
                                        mark_as_custom_studio_card(&mut updated);
                                        updated.desc = new_desc;
                                        ctx.editor_card.set(updated);
                                    },
                                }
                            }

                            div { class: "editor-grid-2col",
                                label {
                                    "Card Name"
                                    input {
                                        r#type: "text",
                                        id: "custom-card-name",
                                        autocomplete: "off",
                                        autocorrect: "off",
                                        autocapitalize: "off",
                                        spellcheck: "false",
                                        value: "{current_card.name}",
                                        oninput: move |evt| {
                                            let mut card = ctx.editor_card.write();
                                            mark_as_custom_studio_card(&mut card);
                                            card.name = evt.value();
                                        },
                                    }
                                }
                                label {
                                    "Card Frame"
                                    select {
                                        id: "custom-card-type",
                                        value: "{current_card.card_type.bits()}",
                                        onchange: move |evt| {
                                            if let Ok(bits) = evt.value().parse::<u32>() {
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.card_type = CardType::from_bits_truncate(bits);
                                                if card.card_type.is_pendulum() && card.left_scale() == 0 {
                                                    let lv = card.level_or_rank().max(1);
                                                    card.level = (8 << 24) | (8 << 16) | (lv as u32);
                                                }
                                            }
                                        },
                                        for &(bits, label) in FRAME_OPTIONS {
                                            option {
                                                key: "frame-opt-{bits}",
                                                value: "{bits}",
                                                selected: current_card.card_type.bits() == bits,
                                                "{label}"
                                            }
                                        }
                                    }
                                }
                            }

                            div { class: "editor-grid-3col",
                                label {
                                    "Attribute"
                                    select {
                                        id: "custom-card-attribute",
                                        value: "{current_card.attribute.bits()}",
                                        onchange: move |evt| {
                                            if let Ok(bits) = evt.value().parse::<u32>() {
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.attribute = Attribute::from_bits_truncate(bits);
                                            }
                                        },
                                        for &(bits, label) in ATTRIBUTE_OPTIONS {
                                            option {
                                                key: "attr-opt-{bits}",
                                                value: "{bits}",
                                                selected: current_card.attribute.bits() == bits,
                                                "{label}"
                                            }
                                        }
                                    }
                                }
                                label {
                                    "Monster Type"
                                    select {
                                        id: "custom-card-race",
                                        value: "{current_card.race.bits()}",
                                        onchange: move |evt| {
                                            if let Ok(bits) = evt.value().parse::<u64>() {
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.race = Race::from_bits_truncate(bits);
                                            }
                                        },
                                        for &(bits, label) in RACE_OPTIONS {
                                            option {
                                                key: "race-opt-{bits}",
                                                value: "{bits}",
                                                selected: current_card.race.bits() == bits,
                                                "{label}"
                                            }
                                        }
                                    }
                                }
                                label {
                                    if is_link_monster {
                                        "Link Rating"
                                    } else {
                                        "Level / Rank"
                                    }
                                    input {
                                        r#type: "number",
                                        inputmode: "numeric",
                                        id: "custom-card-level",
                                        min: "0",
                                        max: "13",
                                        value: "{current_level_num}",
                                        oninput: move |evt| {
                                            if let Ok(lv) = evt.value().parse::<u8>() {
                                                let clamped = lv.min(13) as u32;
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.level = (card.level & 0xFFFF_0000) | clamped;
                                            }
                                        },
                                    }
                                }
                            }

                            div { class: "editor-grid-3col",
                                label {
                                    "ATK"
                                    input {
                                        r#type: "number",
                                        inputmode: "numeric",
                                        id: "custom-card-atk",
                                        step: "100",
                                        value: "{current_card.atk}",
                                        oninput: move |evt| {
                                            if let Ok(val) = evt.value().parse::<i32>() {
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.atk = val;
                                            }
                                        },
                                    }
                                }
                                label {
                                    if is_link_monster {
                                        "Link Arrows Mask"
                                    } else {
                                        "DEF"
                                    }
                                    input {
                                        r#type: "number",
                                        inputmode: "numeric",
                                        id: "custom-card-def",
                                        step: "100",
                                        value: "{current_card.def}",
                                        oninput: move |evt| {
                                            if let Ok(val) = evt.value().parse::<i32>() {
                                                let mut card = ctx.editor_card.write();
                                                mark_as_custom_studio_card(&mut card);
                                                card.def = val;
                                            }
                                        },
                                    }
                                }
                                label {
                                    "Pendulum Scales (L/R)"
                                    div { class: "scale-inputs-row",
                                        input {
                                            r#type: "number",
                                            inputmode: "numeric",
                                            id: "custom-card-left-scale",
                                            min: "0",
                                            max: "13",
                                            disabled: !is_pendulum_monster,
                                            value: "{current_left_scale}",
                                            oninput: move |evt| {
                                                if let Ok(ls) = evt.value().parse::<u8>() {
                                                    let clamped = (ls.min(13) as u32) << 24;
                                                    let mut card = ctx.editor_card.write();
                                                    mark_as_custom_studio_card(&mut card);
                                                    card.level = (card.level & 0x00FF_FFFF) | clamped;
                                                }
                                            },
                                        }
                                        input {
                                            r#type: "number",
                                            inputmode: "numeric",
                                            id: "custom-card-right-scale",
                                            min: "0",
                                            max: "13",
                                            disabled: !is_pendulum_monster,
                                            value: "{current_right_scale}",
                                            oninput: move |evt| {
                                                if let Ok(rs) = evt.value().parse::<u8>() {
                                                    let clamped = (rs.min(13) as u32) << 16;
                                                    let mut card = ctx.editor_card.write();
                                                    mark_as_custom_studio_card(&mut card);
                                                    card.level = (card.level & 0xFF00_FFFF) | clamped;
                                                }
                                            },
                                        }
                                    }
                                }
                            }

                            // Link Arrow 8-Direction Selector
                            div { class: "link-marker-bar",
                                span { class: "preset-label", "Link Arrows:" }
                                for &(marker, sym, title_str) in LINK_MARKER_BUTTONS {
                                    {
                                        let is_on = current_link_markers.contains(marker);
                                        let btn_cls = if is_on && is_link_monster {
                                            "filter-chip link-marker-btn active"
                                        } else {
                                            "filter-chip link-marker-btn"
                                        };
                                        rsx! {
                                            button {
                                                key: "lm-{sym}",
                                                r#type: "button",
                                                class: "{btn_cls}",
                                                title: "Toggle Link Arrow {title_str}",
                                                "data-link-marker": "{title_str}",
                                                onclick: move |_| {
                                                    let mut card = ctx.editor_card.write();
                                                    mark_as_custom_studio_card(&mut card);
                                                    toggle_card_link_marker(&mut card, marker, true);
                                                },
                                                "{sym}"
                                            }
                                        }
                                    }
                                }
                            }

                            div { class: "studio-footer-actions",
                                Link {
                                    to: Route::CardTab {
                                        card_id: current_card.id,
                                        tab: WorkspaceTab::Matches,
                                        q: q.clone(),
                                    },
                                    class: "primary-btn",
                                    id: "compile-custom-btn",
                                    "View Related Cards →"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerFocusAction {
    None,
    FocusSearchInput,
    BlurModalControls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExplorerFocusController {
    pub was_overlay_open: bool,
}

impl ExplorerFocusController {
    pub const fn new() -> Self {
        Self {
            was_overlay_open: false,
        }
    }

    pub fn sync(&mut self, overlay_is_open: bool) -> ExplorerFocusAction {
        match (self.was_overlay_open, overlay_is_open) {
            (false, true) => {
                self.was_overlay_open = true;
                ExplorerFocusAction::FocusSearchInput
            }
            (true, false) => {
                self.was_overlay_open = false;
                ExplorerFocusAction::BlurModalControls
            }
            (true, true) | (false, false) => ExplorerFocusAction::None,
        }
    }

    pub fn sync_rc(
        shared: &Rc<std::cell::Cell<Self>>,
        overlay_is_open: bool,
    ) -> ExplorerFocusAction {
        let mut ctrl = shared.get();
        let action = ctrl.sync(overlay_is_open);
        shared.set(ctrl);
        action
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardRouteResolution {
    Found(u32),
    NotFound(u32),
    NotACardRoute,
}

pub(crate) fn resolve_card_route_state(route: &Route, index: &CardIndex) -> CardRouteResolution {
    match route {
        Route::Card { card_id, .. } | Route::CardMatchesPreset { card_id, .. } => {
            if index.get_card(*card_id).is_some() {
                CardRouteResolution::Found(*card_id)
            } else {
                CardRouteResolution::NotFound(*card_id)
            }
        }
        Route::CardTab { card_id, .. } => {
            if *card_id == 99999999 {
                CardRouteResolution::NotACardRoute
            } else if index.get_card(*card_id).is_some() {
                CardRouteResolution::Found(*card_id)
            } else {
                CardRouteResolution::NotFound(*card_id)
            }
        }
        Route::Home { .. }
        | Route::Studio { .. }
        | Route::StudioPreset { .. }
        | Route::Bootcamp { .. }
        | Route::BootcampChapter { .. }
        | Route::BootcampLesson { .. }
        | Route::NotFound { .. } => CardRouteResolution::NotACardRoute,
    }
}

pub(crate) fn resolve_studio_toggle_state(
    current_tab: WorkspaceTab,
    card_route_resolution: CardRouteResolution,
    fallback_card_id: Option<u32>,
    q: String,
) -> (bool, Route) {
    let is_studio_active = current_tab == WorkspaceTab::Studio
        && !matches!(card_route_resolution, CardRouteResolution::NotFound(_));
    let route = if is_studio_active {
        match fallback_card_id {
            Some(cid) => Route::CardTab {
                card_id: cid,
                tab: WorkspaceTab::Matches,
                q,
            },
            None => Route::Home { q },
        }
    } else {
        Route::Studio { q }
    };
    (is_studio_active, route)
}

pub(crate) fn resolve_corpus_fallback_for_route(
    route: &Route,
    prev_card_id: Option<u32>,
    prev_tab: WorkspaceTab,
) -> (Option<u32>, WorkspaceTab) {
    match route {
        Route::Home { .. } => (None, WorkspaceTab::Matches),
        Route::Card { card_id, .. } | Route::CardMatchesPreset { card_id, .. } => {
            let cid = if *card_id != 99999999 {
                Some(*card_id)
            } else {
                prev_card_id
            };
            (cid, WorkspaceTab::Matches)
        }
        Route::CardTab { card_id, tab, .. } => {
            let cid = if *tab != WorkspaceTab::Studio && *card_id != 99999999 {
                Some(*card_id)
            } else {
                prev_card_id
            };
            let next_tab = if *tab != WorkspaceTab::Studio {
                *tab
            } else {
                prev_tab
            };
            (cid, next_tab)
        }
        Route::Studio { .. }
        | Route::StudioPreset { .. }
        | Route::Bootcamp { .. }
        | Route::BootcampChapter { .. }
        | Route::BootcampLesson { .. }
        | Route::NotFound { .. } => (prev_card_id, prev_tab),
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn resolve_or_compile_card_cached(
    compiled_cache: &std::cell::RefCell<Option<CachedCompiledCard>>,
    current_card: &CardData,
    idx_rc: &Rc<CardIndex>,
    popularity_epoch: usize,
) -> (
    Rc<ygo_psct_core::types::CardDocument>,
    Rc<[VisualStep]>,
    Rc<[crate::ResolvedRequirementSet]>,
    Rc<[crate::components::requirement_drawer::ResolvedArchetypeSection]>,
    Rc<CardGist>,
    bool,
) {
    let index_ptr = Rc::as_ptr(idx_rc);
    let index_len = idx_rc.cards().len();
    let mut cache_borrow = compiled_cache.borrow_mut();
    let hit = cache_borrow.as_ref().and_then(|c| {
        if std::ptr::eq(c.index_ptr, index_ptr)
            && c.index_len == index_len
            && c.popularity_epoch == popularity_epoch
            && c.card == *current_card
        {
            Some((
                Rc::clone(&c.doc),
                Rc::clone(&c.visual_steps),
                Rc::clone(&c.requirements),
                Rc::clone(&c.archetype_sections),
                Rc::clone(&c.gist),
                false,
            ))
        } else {
            None
        }
    });
    if let Some(cached) = hit {
        cached
    } else {
        let desc_changed = cache_borrow
            .as_ref()
            .is_some_and(|c| c.card.id == current_card.id && c.card.desc != current_card.desc);
        let doc = Rc::new(compile_card(current_card, Some(idx_rc)));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let reqs: Rc<[crate::ResolvedRequirementSet]> =
            Rc::from(build_resolved_requirements(current_card, &doc, idx_rc));
        let arch_sections: Rc<[crate::components::requirement_drawer::ResolvedArchetypeSection]> =
            Rc::from(build_resolved_archetype_sections(current_card, idx_rc));
        let gist = Rc::new(extract_card_gist(current_card, &doc, &steps_vec));
        let steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        *cache_borrow = Some(CachedCompiledCard {
            card: current_card.clone(),
            index_ptr,
            index_len,
            popularity_epoch,
            doc: Rc::clone(&doc),
            visual_steps: Rc::clone(&steps),
            requirements: Rc::clone(&reqs),
            archetype_sections: Rc::clone(&arch_sections),
            gist: Rc::clone(&gist),
        });
        (doc, steps, reqs, arch_sections, gist, desc_changed)
    }
}

pub(crate) fn compute_initial_step_selection(
    steps: &[VisualStep],
    preferred_start: usize,
) -> (Option<usize>, (usize, usize)) {
    if steps.is_empty() {
        (None, (0, 0))
    } else {
        let clamped = if preferred_start >= steps.len() {
            0
        } else {
            preferred_start
        };
        let init_r = resolve_highlighted_step_range(steps, clamped, 1);
        (Some(init_r.0), init_r)
    }
}

fn sync_step_signals_from_visual_steps(
    steps: &[VisualStep],
    preferred_start: usize,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
) {
    let (next_idx, next_range) = compute_initial_step_selection(steps, preferred_start);
    active_step_idx.set(next_idx);
    active_step_range.set(next_range);
}

#[allow(clippy::too_many_arguments)]
fn reset_selection_signals_for_card_change(
    card_id: u32,
    steps: &[VisualStep],
    board_meta: Option<&crate::components::duel_board::CachedBoardMeta>,
    preferred_start: usize,
    close_timing_guide: bool,
    active_effect_span: &mut Signal<Option<Span>>,
    active_conjunction: &mut Signal<Option<ConjunctionKind>>,
    timing_guide_open: &mut Signal<bool>,
    branch_step_filter: &mut Signal<Option<Rc<[usize]>>>,
    active_passive_bullet: &mut Signal<Option<PassiveBulletSelection>>,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
) {
    active_conjunction.set(None);
    if close_timing_guide {
        timing_guide_open.set(false);
    }
    if let Some(meta) =
        board_meta.filter(|_| preferred_start == 0 || preferred_start >= steps.len())
    {
        let (pin_span, entry, needs_filter) =
            crate::components::duel_board::resolve_initial_card_entry_selection(steps, meta);
        active_effect_span.set(pin_span);
        crate::components::duel_board::apply_effect_entry_stop_to_signals(
            entry,
            card_id,
            needs_filter,
            Some(*branch_step_filter),
            Some(*active_passive_bullet),
            *active_step_idx,
            *active_step_range,
        );
    } else {
        active_effect_span.set(None);
        branch_step_filter.set(None);
        active_passive_bullet.set(None);
        sync_step_signals_from_visual_steps(
            steps,
            preferred_start,
            active_step_idx,
            active_step_range,
        );
    }
}

/// Returns `true` on the rising edge of the Board route/tab becoming active so selecting Board
/// from Home, Matches, Archetype, Studio, or Bootcamp resets to the default PAUSED playthrough
/// state, while subsequent renders of the already-mounted Board leave explicit Pause/Play
/// untouched.
#[inline]
const fn is_board_route_entry(was_on_board_route: bool, on_board_route: bool) -> bool {
    on_board_route && !was_on_board_route
}

/// Shared cell backing the Board route/tab entry rising-edge latch. Stored behind `Rc` because
/// Dioxus `use_hook` clones its stored state on every render; mutating a cloned plain `Cell`
/// would not persist, causing every shell re-render (such as opening or closing the Card
/// Browser overlay) to look like a fresh Board entry and override explicit paused/playing state.
#[derive(Clone)]
pub(crate) struct BoardRouteEntryLatch {
    was_on_board_route: Rc<std::cell::Cell<bool>>,
}

impl BoardRouteEntryLatch {
    pub(crate) fn new() -> Self {
        Self {
            was_on_board_route: Rc::new(std::cell::Cell::new(false)),
        }
    }

    /// Records the current Board route/tab activation state and reports whether this render is a
    /// genuine rising edge into Board (and therefore should reset to default paused).
    pub(crate) fn observe(&self, on_board_route: bool) -> bool {
        is_board_route_entry(
            self.was_on_board_route.replace(on_board_route),
            on_board_route,
        )
    }
}

/// Returns `true` when `WorkspaceRouteContent`'s `(mode, card_id, sandbox_preset)` target
/// changes only because the user switched modes/tabs on the already-loaded card (such as
/// `/studio` or `/studio/:preset` <-> `/card/99999999/{matches,archetype,board}`, or forking a
/// loaded corpus card into custom ID `99999999` in `/studio` and staying in `/studio` or switching
/// to `/card/99999999/{matches,archetype,board}`), rather than switching to a different card or
/// loading a Sandbox preset.
#[inline]
fn is_same_card_mode_transition(
    last_synced_target: Option<(ActiveMode, u32, Option<SandboxPresetKey>)>,
    _mode: ActiveMode,
    sandbox_preset: Option<SandboxPresetKey>,
    card_id: u32,
    editor_card_id: u32,
) -> bool {
    if sandbox_preset.is_some() || editor_card_id != card_id {
        return false;
    }
    match last_synced_target {
        Some((_, prev_id, _)) if prev_id == card_id => true,
        Some((ActiveMode::Sandbox, _, None)) if card_id == 99999999 => true,
        _ => false,
    }
}

fn reset_card_selection_signals(
    card_id: u32,
    steps: &[VisualStep],
    board_meta: Option<&crate::components::duel_board::CachedBoardMeta>,
    preferred_start: usize,
    close_timing_guide: bool,
    ctx: &mut AppContext,
) {
    reset_selection_signals_for_card_change(
        card_id,
        steps,
        board_meta,
        preferred_start,
        close_timing_guide,
        &mut ctx.active_effect_span,
        &mut ctx.active_conjunction,
        &mut ctx.timing_guide_open,
        &mut ctx.branch_step_filter,
        &mut ctx.active_passive_bullet,
        &mut ctx.active_step_idx,
        &mut ctx.active_step_range,
    );
}

fn mark_as_custom_studio_card(card: &mut CardData) {
    card.id = 99999999;
    card.art = None;
    card.setcode = 0;
    card.alias = 0;
    card.conditional_alias = None;
}

fn toggle_card_link_marker(card: &mut CardData, marker: LinkMarkers, force_link_type: bool) {
    if force_link_type && !card.card_type.contains(CardType::LINK) {
        card.card_type = CardType::MONSTER | CardType::EFFECT | CardType::LINK;
        card.def = 0;
    }
    let mut markers = LinkMarkers::from_bits_truncate(card.def as u32);
    markers.toggle(marker);
    card.def = markers.bits() as i32;
    card.level = markers.bits().count_ones();
}

fn synthetic_sandbox_card(preset: &SandboxPreset) -> CardData {
    CardData {
        id: 99999999,
        alias: 0,
        conditional_alias: None,
        name: preset.name.to_string(),
        card_type: CardType::from_bits_truncate(preset.card_type_bits),
        atk: preset.atk,
        def: preset.def,
        level: preset.level,
        race: Race::from_bits_truncate(preset.race_bits),
        attribute: Attribute::from_bits_truncate(preset.attribute_bits),
        setcode: 0,
        desc: preset.desc.to_string(),
        art: None,
        release_date: 0,
    }
}

fn apply_sandbox_preset(
    preset: &SandboxPreset,
    editor_card: &mut Signal<CardData>,
    active_query: &mut Signal<Option<ActiveRequirementQuery>>,
) {
    let synthetic = synthetic_sandbox_card(preset);
    active_query.set(None);
    editor_card.set(synthetic);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExplorerPaginationController {
    pub pagination: TiledPaginationState,
    pub was_overlay_open: bool,
}

impl ExplorerPaginationController {
    pub fn new(overlay_is_open: bool, per_page: usize) -> Self {
        Self {
            pagination: TiledPaginationState::new(per_page),
            was_overlay_open: overlay_is_open,
        }
    }

    pub fn reset(&mut self, explorer_page_size: usize) {
        let page_size = explorer_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        self.pagination.per_page = page_size;
        self.pagination.reset();
    }

    pub fn navigate_explicit(
        &mut self,
        target_page: usize,
        explorer_page_size: usize,
        total_filtered_count: usize,
    ) -> usize {
        let page_size = explorer_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        self.pagination.per_page = page_size;
        self.pagination
            .navigate_to_page(target_page, total_filtered_count)
    }

    pub fn effective_page(
        &self,
        overlay_is_open: bool,
        explorer_page_size: usize,
        total_filtered_count: usize,
    ) -> usize {
        if !overlay_is_open {
            return 0;
        }
        compute_retiled_page(
            self.pagination.anchor_idx,
            explorer_page_size,
            total_filtered_count,
        )
    }

    pub fn remembered_page(&self, explorer_page_size: usize, total_filtered_count: usize) -> usize {
        let page_size = explorer_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        if self.pagination.anchor_idx == 0 && self.pagination.page == 0 {
            return 0;
        }
        if total_filtered_count == 0 {
            if self.pagination.per_page == page_size {
                return self.pagination.page;
            }
            return self.pagination.anchor_idx / page_size;
        }
        compute_retiled_page(self.pagination.anchor_idx, page_size, total_filtered_count)
    }

    pub fn sync(
        &mut self,
        overlay_is_open: bool,
        explorer_page_size: usize,
        total_filtered_count: usize,
        filter_or_query_changed: bool,
    ) {
        let page_size = explorer_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);

        if filter_or_query_changed {
            self.reset(page_size);
            self.was_overlay_open = overlay_is_open;
            return;
        }

        if !overlay_is_open {
            self.was_overlay_open = false;
            return;
        }

        let just_opened = !self.was_overlay_open;
        self.was_overlay_open = true;

        if just_opened {
            let has_remembered_pos = self.pagination.anchor_idx > 0 || self.pagination.page > 0;
            if has_remembered_pos {
                if total_filtered_count > 0 {
                    self.pagination.anchor_idx =
                        self.pagination.anchor_idx.min(total_filtered_count - 1);
                } else {
                    self.pagination.anchor_idx = 0;
                }
                if self.pagination.per_page != page_size {
                    self.pagination.retile(page_size, total_filtered_count);
                } else {
                    self.pagination
                        .navigate_to_page(self.pagination.page, total_filtered_count);
                }
            } else {
                self.pagination.per_page = page_size;
                self.pagination.navigate_to_page(0, total_filtered_count);
            }
        } else if self.pagination.per_page != page_size {
            if total_filtered_count > 0 {
                self.pagination.anchor_idx =
                    self.pagination.anchor_idx.min(total_filtered_count - 1);
            } else {
                self.pagination.anchor_idx = 0;
            }
            self.pagination.retile(page_size, total_filtered_count);
        } else {
            let effective_page =
                compute_retiled_page(self.pagination.anchor_idx, page_size, total_filtered_count);
            self.pagination.page = effective_page;
            if total_filtered_count > 0 && self.pagination.anchor_idx >= total_filtered_count {
                self.pagination.anchor_idx = self.pagination.page.saturating_mul(page_size);
            }
        }
    }
}

/// Freezes the background workspace's `q` prop while the Card Browser modal is open
/// (`overlay_is_open == true`) so typing in `#explorer-search-input` never forces Dioxus to
/// re-render `WorkspaceRouteContent` or mutate background `.workspace-grid` DOM nodes behind the backdrop.
fn resolve_workspace_route_query(cache: &mut String, overlay_is_open: bool, q: &str) -> String {
    if !overlay_is_open && cache != q {
        cache.clear();
        cache.push_str(q);
    }
    cache.clone()
}

#[derive(Clone)]
struct PlaybackRunState {
    epoch: u64,
    card_id: u32,
    steps: Rc<[VisualStep]>,
    board_meta: Option<Rc<crate::components::duel_board::CachedBoardMeta>>,
}

impl PlaybackRunState {
    fn new() -> Self {
        Self {
            epoch: 0,
            card_id: 0,
            steps: Rc::from([]),
            board_meta: None,
        }
    }

    fn sync_context(
        &mut self,
        force_bump: bool,
        card_id: u32,
        steps: &Rc<[VisualStep]>,
        board_meta: &Rc<crate::components::duel_board::CachedBoardMeta>,
    ) {
        let meta_changed = self
            .board_meta
            .as_ref()
            .is_none_or(|m| !Rc::ptr_eq(m, board_meta));
        if force_bump || self.card_id != card_id || !Rc::ptr_eq(&self.steps, steps) || meta_changed
        {
            self.epoch = self.epoch.wrapping_add(1);
            self.card_id = card_id;
            self.steps = Rc::clone(steps);
            self.board_meta = Some(Rc::clone(board_meta));
        }
    }

    fn transition_run(
        &mut self,
    ) -> (
        u64,
        u32,
        Rc<[VisualStep]>,
        Option<Rc<crate::components::duel_board::CachedBoardMeta>>,
    ) {
        self.epoch = self.epoch.wrapping_add(1);
        (
            self.epoch,
            self.card_id,
            Rc::clone(&self.steps),
            self.board_meta.clone(),
        )
    }

    #[inline]
    fn is_epoch_current(&self, play_epoch: u64) -> bool {
        self.epoch == play_epoch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_routable_display_and_from_str_roundtrip_all_variants_and_queries() {
        let cases = vec![
            (Route::Home { q: String::new() }, "/?q="),
            (
                Route::Home {
                    q: "dark magician".to_string(),
                },
                "/?q=dark%20magician",
            ),
            (
                Route::Card {
                    card_id: 92714517,
                    q: String::new(),
                },
                "/card/92714517?q=",
            ),
            (
                Route::CardTab {
                    card_id: 24224830,
                    tab: WorkspaceTab::Board,
                    q: "called by".to_string(),
                },
                "/card/24224830/board?q=called%20by",
            ),
            (
                Route::CardTab {
                    card_id: 84013237,
                    tab: WorkspaceTab::Matches,
                    q: String::new(),
                },
                "/card/84013237/matches?q=",
            ),
            (
                Route::CardTab {
                    card_id: 90960358,
                    tab: WorkspaceTab::Archetype,
                    q: String::new(),
                },
                "/card/90960358/archetype?q=",
            ),
            (
                Route::CardMatchesPreset {
                    card_id: 46986414,
                    preset: RequirementPresetKey::RodSpellTrap,
                    q: String::new(),
                },
                "/card/46986414/matches/rod-spell-trap?q=",
            ),
            (Route::Studio { q: String::new() }, "/studio?q="),
            (
                Route::StudioPreset {
                    preset: SandboxPresetKey::Conjunctions,
                    q: "timing".to_string(),
                },
                "/studio/conjunctions?q=timing",
            ),
            (Route::Bootcamp { q: String::new() }, "/bootcamp?q="),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Anatomy,
                    q: String::new(),
                },
                "/bootcamp/anatomy?q=",
            ),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Chains,
                    q: String::new(),
                },
                "/bootcamp/chains?q=",
            ),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Board,
                    q: String::new(),
                },
                "/bootcamp/board?q=",
            ),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Summoning,
                    q: String::new(),
                },
                "/bootcamp/summoning?q=",
            ),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Rulings,
                    q: String::new(),
                },
                "/bootcamp/rulings?q=",
            ),
            (
                Route::BootcampChapter {
                    chapter: BootcampChapterKey::Glossary,
                    q: "ash".to_string(),
                },
                "/bootcamp/glossary?q=ash",
            ),
            (
                Route::BootcampLesson {
                    chapter: BootcampChapterKey::Anatomy,
                    lesson: "reading-a-monster".to_string(),
                    q: String::new(),
                },
                "/bootcamp/anatomy/reading-a-monster?q=",
            ),
            (
                Route::BootcampLesson {
                    chapter: BootcampChapterKey::Chains,
                    lesson: "chains-lifo".to_string(),
                    q: "ash".to_string(),
                },
                "/bootcamp/chains/chains-lifo?q=ash",
            ),
        ];

        for (route, expected_url) in cases {
            let formatted = route.to_string();
            assert_eq!(formatted, expected_url);
            let parsed =
                Route::from_str(&formatted).expect("Route should parse from formatted URL");
            assert_eq!(parsed, route);
        }
    }

    #[test]
    fn route_parses_clean_paths_without_query_params_and_handles_aliases() {
        assert_eq!(
            Route::from_str("/").unwrap(),
            Route::Home { q: String::new() }
        );
        assert_eq!(
            Route::from_str("/browse").unwrap(),
            Route::NotFound {
                segments: vec!["browse".to_string()],
            }
        );
        assert_eq!(
            Route::from_str("/card/92714517").unwrap(),
            Route::Card {
                card_id: 92714517,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/24224830/board").unwrap(),
            Route::CardTab {
                card_id: 24224830,
                tab: WorkspaceTab::Board,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/90960358/archetype").unwrap(),
            Route::CardTab {
                card_id: 90960358,
                tab: WorkspaceTab::Archetype,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/90960358/archetypes").unwrap(),
            Route::CardTab {
                card_id: 90960358,
                tab: WorkspaceTab::Archetype,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/79791878/series").unwrap(),
            Route::CardTab {
                card_id: 79791878,
                tab: WorkspaceTab::Archetype,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/92714517/psct").unwrap(),
            Route::CardTab {
                card_id: 92714517,
                tab: WorkspaceTab::Matches,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/92714517/effects").unwrap(),
            Route::CardTab {
                card_id: 92714517,
                tab: WorkspaceTab::Matches,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/92714517/breakdown").unwrap(),
            Route::CardTab {
                card_id: 92714517,
                tab: WorkspaceTab::Matches,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/card/46986414/matches/mentions-dm").unwrap(),
            Route::CardMatchesPreset {
                card_id: 46986414,
                preset: RequirementPresetKey::MentionsDm,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/studio").unwrap(),
            Route::Studio { q: String::new() }
        );
        assert_eq!(
            Route::from_str("/studio/pendulum").unwrap(),
            Route::StudioPreset {
                preset: SandboxPresetKey::Pendulum,
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/bootcamp").unwrap(),
            Route::Bootcamp { q: String::new() }
        );
        for chapter in BootcampChapterKey::ALL {
            let url = format!("/bootcamp/{}", chapter.slug());
            assert_eq!(
                Route::from_str(&url).unwrap(),
                Route::BootcampChapter {
                    chapter,
                    q: String::new(),
                }
            );
        }
        assert_eq!(
            Route::from_str("/bootcamp/glossary?q=ash").unwrap(),
            Route::BootcampChapter {
                chapter: BootcampChapterKey::Glossary,
                q: "ash".to_string(),
            }
        );
        assert_eq!(
            Route::from_str("/bootcamp/anatomy/reading-a-monster").unwrap(),
            Route::BootcampLesson {
                chapter: BootcampChapterKey::Anatomy,
                lesson: "reading-a-monster".to_string(),
                q: String::new(),
            }
        );
        assert_eq!(
            Route::from_str("/bootcamp/chains/chains-lifo?q=ash").unwrap(),
            Route::BootcampLesson {
                chapter: BootcampChapterKey::Chains,
                lesson: "chains-lifo".to_string(),
                q: "ash".to_string(),
            }
        );
        assert_eq!(
            Route::from_str("/bootcamp/nonexistent").unwrap(),
            Route::NotFound {
                segments: vec!["bootcamp".to_string(), "nonexistent".to_string()],
            }
        );
        assert_eq!(
            Route::from_str("/unknown/deep/path").unwrap(),
            Route::NotFound {
                segments: vec![
                    "unknown".to_string(),
                    "deep".to_string(),
                    "path".to_string()
                ],
            }
        );
    }

    #[test]
    fn route_helper_methods_resolve_active_context() {
        assert_eq!(WorkspaceTab::default(), WorkspaceTab::Matches);

        let home = Route::Home { q: String::new() };
        assert_eq!(home.active_card_id(Some(37818794)), None);
        assert_eq!(home.active_tab(WorkspaceTab::Board), WorkspaceTab::Matches);

        let card = Route::Card {
            card_id: 37818794,
            q: String::new(),
        };
        assert_eq!(card.active_card_id(None), Some(37818794));
        assert_eq!(card.active_tab(WorkspaceTab::Board), WorkspaceTab::Matches);

        let r = Route::CardTab {
            card_id: 29301450,
            tab: WorkspaceTab::Matches,
            q: "little knight".to_string(),
        };
        assert_eq!(r.active_card_id(Some(37818794)), Some(29301450));
        assert_eq!(r.active_tab(WorkspaceTab::Board), WorkspaceTab::Matches);
        assert_eq!(r.search_query(), "little knight");

        let replaced = r.with_search_query("ash".to_string());
        assert_eq!(
            replaced,
            Route::CardTab {
                card_id: 29301450,
                tab: WorkspaceTab::Matches,
                q: "ash".to_string(),
            }
        );
        assert_eq!(replaced.search_query(), "ash");
        let not_found = Route::NotFound {
            segments: vec!["browse".to_string()],
        };
        assert_eq!(
            not_found.with_search_query("ash".to_string()),
            Route::NotFound {
                segments: vec!["browse".to_string()],
            }
        );
    }

    #[test]
    fn resolve_card_route_state_distinguishes_valid_unknown_and_studio_routes() {
        let index = CardIndex::cached_corpus_index();
        assert_eq!(
            resolve_card_route_state(
                &Route::Card {
                    card_id: 37818794,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::Found(37818794)
        );
        assert_eq!(
            resolve_card_route_state(
                &Route::Card {
                    card_id: 99999998,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::NotFound(99999998)
        );
        assert_eq!(
            resolve_card_route_state(
                &Route::CardTab {
                    card_id: 99999998,
                    tab: WorkspaceTab::Board,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::NotFound(99999998)
        );
        assert_eq!(
            resolve_card_route_state(
                &Route::CardMatchesPreset {
                    card_id: 99999998,
                    preset: RequirementPresetKey::MentionsDm,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::NotFound(99999998)
        );
        assert_eq!(
            resolve_card_route_state(
                &Route::CardTab {
                    card_id: 99999998,
                    tab: WorkspaceTab::Studio,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::NotFound(99999998)
        );
        // Synthetic custom card ID (99999999) is valid across all CardTab views (Studio, Board,
        // Matches, Archetype), while direct Route::Card { card_id: 99999999 } remains NotFound.
        for tab in [
            WorkspaceTab::Studio,
            WorkspaceTab::Board,
            WorkspaceTab::Matches,
            WorkspaceTab::Archetype,
        ] {
            assert_eq!(
                resolve_card_route_state(
                    &Route::CardTab {
                        card_id: 99999999,
                        tab,
                        q: String::new(),
                    },
                    index,
                ),
                CardRouteResolution::NotACardRoute,
                "synthetic studio card route /card/99999999/{tab:?} must not resolve to NotFound"
            );
        }
        assert_eq!(
            resolve_card_route_state(
                &Route::Card {
                    card_id: 99999999,
                    q: String::new(),
                },
                index,
            ),
            CardRouteResolution::NotFound(99999999)
        );
        assert_eq!(
            resolve_card_route_state(&Route::Home { q: String::new() }, index),
            CardRouteResolution::NotACardRoute
        );
        assert_eq!(
            resolve_card_route_state(&Route::Studio { q: String::new() }, index),
            CardRouteResolution::NotACardRoute
        );
    }

    #[test]
    fn resolve_studio_toggle_state_stays_inactive_on_unknown_card_studio_route() {
        let (active, target) = resolve_studio_toggle_state(
            WorkspaceTab::Studio,
            CardRouteResolution::NotFound(99999998),
            None,
            String::new(),
        );
        assert!(!active);
        assert_eq!(target, Route::Studio { q: String::new() });

        let (active, target) = resolve_studio_toggle_state(
            WorkspaceTab::Studio,
            CardRouteResolution::NotACardRoute,
            None,
            String::new(),
        );
        assert!(active);
        assert_eq!(target, Route::Home { q: String::new() });

        let (active, target) = resolve_studio_toggle_state(
            WorkspaceTab::Studio,
            CardRouteResolution::Found(37818794),
            Some(37818794),
            "dragoon".to_string(),
        );
        assert!(active);
        assert_eq!(
            target,
            Route::CardTab {
                card_id: 37818794,
                tab: WorkspaceTab::Matches,
                q: "dragoon".to_string(),
            }
        );
    }

    #[test]
    fn take_preloaded_card_index_transfers_unique_ownership_for_in_place_make_mut() {
        let empty = CardIndex::from_cards_and_archetypes(Vec::new(), Vec::new());
        set_preloaded_card_index(empty, false);

        let (mut idx_rc, pop_applied) = take_preloaded_card_index();
        assert!(!pop_applied);
        assert_eq!(Rc::strong_count(&idx_rc), 1);

        let slot_is_empty = PRELOADED_CARD_INDEX.with(|slot| slot.borrow().is_none());
        assert!(
            slot_is_empty,
            "PRELOADED_CARD_INDEX must release ownership so Rc::strong_count stays 1"
        );

        let ptr_before = Rc::as_ptr(&idx_rc);
        let _mut_ref = Rc::make_mut(&mut idx_rc);
        let ptr_after = Rc::as_ptr(&idx_rc);
        assert_eq!(
            ptr_before, ptr_after,
            "Rc::make_mut must mutate in place without cloning the CardIndex"
        );
    }

    #[test]
    fn mark_as_custom_studio_card_clears_corpus_setcode_and_aliases() {
        let index = CardIndex::cached_corpus_index();
        let mut card = index
            .get_card(90960358)
            .expect("Toon Dark Magician Girl")
            .clone();
        assert_ne!(card.setcode, 0);
        mark_as_custom_studio_card(&mut card);
        card.name = "Elemental HERO Sandbox".to_string();
        assert_eq!(card.id, 99999999);
        assert_eq!(card.setcode, 0);
        assert_eq!(card.alias, 0);
        assert!(card.conditional_alias.is_none());
        assert!(card.art.is_none());

        let archs: Vec<&str> = index
            .archetypes_for_card(&card)
            .into_iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(archs, vec!["Elemental HERO", "HERO"]);
    }

    #[test]
    fn explorer_pagination_cold_load_on_preloaded_corpus_preserves_saved_anchor_and_clamps_oob() {
        // With the full 14,139-card corpus always pre-loaded before Dioxus mounts, restoring a
        // saved `sessionStorage` position preserves its anchor across viewport mount measurements,
        // while out-of-bounds saved positions clamp immediately on frame 1.
        let full_count = 14139usize;
        for &(saved_per_page, mounted_per_page) in &[
            (28usize, 24usize), // 1280x800 (7x4 fallback -> 6x4 mounted)
            (20, 16),           // 940x800 (5x4 fallback -> 4x4 mounted)
            (8, 6),             // 768x600 (4x2 fallback -> 3x2 mounted)
            (6, 4),             // 600x550 (3x2 fallback -> 2x2 mounted)
            (24, 24),           // Exact match pre-mount and post-mount
        ] {
            let saved_page = 4usize;
            let mut ctrl = ExplorerPaginationController::new(true, mounted_per_page);
            ctrl.pagination = TiledPaginationState::with_initial_page(saved_page, saved_per_page);
            ctrl.was_overlay_open = false;

            ctrl.sync(true, mounted_per_page, full_count, false);

            let expected_anchor = saved_page * saved_per_page;
            assert_eq!(ctrl.pagination.anchor_idx, expected_anchor);
            assert_eq!(ctrl.pagination.per_page, mounted_per_page);
            assert_eq!(ctrl.pagination.page, expected_anchor / mounted_per_page);
            assert_eq!(
                ctrl.effective_page(true, mounted_per_page, full_count),
                ctrl.pagination.page,
                "effective_page and pagination.page must stay synchronized after mount measurement"
            );
        }

        // Out-of-bounds saved position (e.g. saved page 9999) clamps on frame 1
        let mut oob_ctrl = ExplorerPaginationController::new(true, 24);
        oob_ctrl.pagination = TiledPaginationState {
            page: 9999,
            per_page: 24,
            anchor_idx: 9999 * 24,
        };
        oob_ctrl.was_overlay_open = false;
        oob_ctrl.sync(true, 24, full_count, false);
        let expected_max_page = full_count.div_ceil(24) - 1; // 589
        assert_eq!(oob_ctrl.pagination.page, expected_max_page);
        assert_eq!(oob_ctrl.pagination.anchor_idx, expected_max_page * 24);
        assert_eq!(
            oob_ctrl.effective_page(true, 24, full_count),
            expected_max_page
        );
    }

    #[test]
    fn explorer_pagination_resizing_while_closed_retiles_on_reopen() {
        let full_count = 14139usize;
        let mut ctrl = ExplorerPaginationController::new(false, 24);
        ctrl.sync(false, 24, full_count, false);
        ctrl.sync(true, 24, full_count, false);
        assert_eq!(ctrl.navigate_explicit(2, 24, full_count), 2);
        assert_eq!(ctrl.pagination.anchor_idx, 48);

        // Close, then resize while closed: state remains untouched until reopened
        ctrl.sync(false, 24, 0, false);
        ctrl.sync(false, 16, full_count, false);
        assert_eq!(ctrl.pagination.per_page, 24);
        assert_eq!(ctrl.pagination.anchor_idx, 48);

        // Reopen with the new page size preserves the anchor and retiles the page
        ctrl.sync(true, 16, full_count, false);
        assert_eq!(ctrl.pagination.per_page, 16);
        assert_eq!(ctrl.pagination.anchor_idx, 48);
        assert_eq!(ctrl.pagination.page, 3);
        assert_eq!(ctrl.effective_page(true, 16, full_count), 3);
    }

    #[test]
    fn explorer_pagination_retile_while_open_preserves_anchor() {
        let full_count = 14139usize;
        let mut ctrl = ExplorerPaginationController::new(true, 24);
        ctrl.sync(true, 24, full_count, false);
        assert_eq!(ctrl.navigate_explicit(4, 24, full_count), 4);
        assert_eq!(ctrl.pagination.anchor_idx, 96);

        // Sweep across viewports while open: 1280x800 (24) -> 940x800 (16) -> 768x600 (6) -> 600x550 (4) -> 1280x800 (24)
        for &next_per_page in &[16usize, 6, 4, 16, 24] {
            ctrl.sync(true, next_per_page, full_count, false);
            assert_eq!(
                ctrl.pagination.anchor_idx, 96,
                "Anchor index 96 must be preserved across all open resizes"
            );
            assert_eq!(ctrl.pagination.per_page, next_per_page);
            assert_eq!(ctrl.pagination.page, 96 / next_per_page);
            assert_eq!(
                ctrl.effective_page(true, next_per_page, full_count),
                ctrl.pagination.page
            );
        }
        assert_eq!(
            ctrl.pagination.page, 4,
            "Returning to 1280x800 restores page 4"
        );
    }

    #[test]
    fn explorer_pagination_persists_page_across_close_reopen_and_resets_on_filter_change() {
        let full_count = 14139usize;
        let per_page = 12usize;
        let mut ctrl = ExplorerPaginationController::new(false, per_page);
        ctrl.sync(false, per_page, 0, false);

        // 1. Open the Card Browser on Page 1 (`page = 0`), then navigate to Page 3 (`page = 2`)
        ctrl.sync(true, per_page, full_count, false);
        assert_eq!(ctrl.pagination.page, 0);
        assert_eq!(ctrl.navigate_explicit(2, per_page, full_count), 2);
        assert_eq!(ctrl.pagination.page, 2);
        assert_eq!(ctrl.pagination.anchor_idx, 24);
        assert_eq!(ctrl.remembered_page(per_page, full_count), 2);

        // 2. Close the overlay (`overlay_is_open = false`, `total_filtered_count = 0` while closed)
        ctrl.sync(false, per_page, 0, false);
        assert_eq!(
            ctrl.pagination.page, 2,
            "Closing the Card Browser must not reset pagination.page to 0"
        );
        assert_eq!(
            ctrl.pagination.anchor_idx, 24,
            "Closing the Card Browser must not reset anchor_idx to 0"
        );
        assert_eq!(
            ctrl.remembered_page(per_page, 0),
            2,
            "remembered_page while closed must remain 2 (Page 3)"
        );

        // 3. Reopen the overlay -> restores Page 3 (`page = 2`)
        ctrl.sync(true, per_page, full_count, false);
        assert_eq!(ctrl.pagination.page, 2);
        assert_eq!(ctrl.pagination.anchor_idx, 24);
        assert_eq!(ctrl.effective_page(true, per_page, full_count), 2);

        // 4. Select a card on Page 3 (closes the overlay), then reopen -> must restore Page 3
        ctrl.sync(false, per_page, 0, false);
        ctrl.sync(true, per_page, full_count, false);
        assert_eq!(ctrl.pagination.page, 2);
        assert_eq!(ctrl.pagination.anchor_idx, 24);
        assert_eq!(ctrl.effective_page(true, per_page, full_count), 2);

        // 5. Close on Page 3 (`anchor_idx = 24`), resize viewport from `per_page = 12` to `per_page = 8`,
        // then reopen -> preserves anchor_idx 24 (`page = 24 / 8 = 3`, Page 4)
        ctrl.sync(false, per_page, 0, false);
        assert_eq!(ctrl.remembered_page(8, 0), 3);
        ctrl.sync(true, 8, full_count, false);
        assert_eq!(ctrl.pagination.page, 3);
        assert_eq!(ctrl.pagination.anchor_idx, 24);
        assert_eq!(ctrl.effective_page(true, 8, full_count), 3);

        // 6. Cold-booting the overlay with a saved `sessionStorage` state (`saved_page = 2`,
        // `saved_per_page = 12`, `saved_anchor = 24`) restores `page = 2` on frame 1.
        let mut reload_ctrl = ExplorerPaginationController::new(true, per_page);
        reload_ctrl.pagination = TiledPaginationState {
            page: 2,
            per_page,
            anchor_idx: 24,
        };
        reload_ctrl.was_overlay_open = false;
        reload_ctrl.sync(true, per_page, full_count, false);
        assert_eq!(reload_ctrl.pagination.page, 2);
        assert_eq!(reload_ctrl.pagination.anchor_idx, 24);
        assert_eq!(reload_ctrl.effective_page(true, per_page, full_count), 2);

        // 7. Changing search query, sort order, or filter facets (`filter_or_query_changed = true`) resets to Page 1 (`0`)
        ctrl.sync(true, 8, 120, true);
        assert_eq!(ctrl.pagination.page, 0);
        assert_eq!(ctrl.pagination.anchor_idx, 0);
        assert_eq!(ctrl.remembered_page(8, 120), 0);
        assert_eq!(ctrl.effective_page(true, 8, 120), 0);
    }

    #[test]
    fn resolve_or_compile_card_cached_and_step_selection_reuse_compiled_steps_without_recompiling()
    {
        let full = CardIndex::cached_corpus_index();
        let dragoon_id = 37818794u32;
        let sample_ids = [dragoon_id, 46986414, 38033121, 7084129, 23020408];
        let sample_cards: Vec<CardData> = sample_ids
            .iter()
            .filter_map(|&id| full.get_card(id).cloned())
            .collect();
        let idx_rc = Rc::new(CardIndex::from_cards_and_archetypes(
            sample_cards,
            vec![ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x3b,
                name: "Red-Eyes".to_string(),
            }],
        ));
        let cache = std::cell::RefCell::new(None::<CachedCompiledCard>);

        let card = idx_rc
            .get_card(dragoon_id)
            .expect("Red-Eyes Dark Dragoon")
            .clone();

        // First call compiles the card and populates the cache (`desc_changed == false`)
        let (doc1, steps1, reqs1, arch1, gist1, desc_changed1) =
            resolve_or_compile_card_cached(&cache, &card, &idx_rc, 0);
        assert!(!desc_changed1);
        assert!(!steps1.is_empty());
        assert!(!gist1.recipes.is_empty());

        let (init_idx, init_range) = compute_initial_step_selection(&steps1, 0);
        assert_eq!(init_idx, Some(0));
        assert!(init_range.1 >= 1);

        // Second call with the same card, index, and popularity_epoch reuses Rc pointers from cache
        let (doc2, steps2, reqs2, arch2, gist2, desc_changed2) =
            resolve_or_compile_card_cached(&cache, &card, &idx_rc, 0);
        assert!(!desc_changed2);
        assert!(Rc::ptr_eq(&doc1, &doc2));
        assert!(Rc::ptr_eq(&steps1, &steps2));
        assert!(Rc::ptr_eq(&reqs1, &reqs2));
        assert!(Rc::ptr_eq(&arch1, &arch2));
        assert!(Rc::ptr_eq(&gist1, &gist2));

        // Editing the card description (e.g. in Studio) flags `desc_changed == true` and updates steps + gist
        let mut edited = card.clone();
        edited.desc = "Draw 1 card.".to_string();
        let (_, steps_edited, _, _, gist_edited, desc_changed3) =
            resolve_or_compile_card_cached(&cache, &edited, &idx_rc, 0);
        assert!(desc_changed3);
        assert_eq!(steps_edited.len(), 1);
        assert!(gist_edited
            .role_mask
            .contains(ygo_psct_core::gist::TacticalRoleTag::DrawPower));
        assert_eq!(
            compute_initial_step_selection(&steps_edited, 99),
            (Some(0), (0, 1))
        );

        // Empty-step cards (e.g. Normal Monster flavor text) resolve to `(None, (0, 0))`
        assert_eq!(compute_initial_step_selection(&[], 0), (None, (0, 0)));
    }

    #[test]
    fn popularity_fetch_is_gated_on_browse_or_sort_demand_not_eager_route_boot() {
        // Non-browse/non-sort routes (`/studio`, `/card/:id`) boot without any
        // popularity demand surface, so uncached `popularity.bin` stays deferred.
        assert_eq!(
            Route::from_str("/studio").expect("studio route"),
            Route::Studio { q: String::new() }
        );
        assert_eq!(
            Route::from_str("/card/89631139").expect("card route"),
            Route::Card {
                card_id: 89631139,
                q: String::new(),
            }
        );
        assert!(!should_fetch_popularity_ranks(false, false, false));

        // Already-applied cached/preloaded ranks never trigger another fetch.
        assert!(!should_fetch_popularity_ranks(true, true, true));

        // Browse overlay opening or an explicit related/archetype sort request
        // is the lazy trigger that allows fetching uncached popularity ranks.
        assert!(should_fetch_popularity_ranks(false, true, false));
        assert!(should_fetch_popularity_ranks(false, false, true));
    }

    #[test]
    fn resolve_or_compile_card_cached_invalidates_on_popularity_epoch_under_in_place_rc_make_mut() {
        let full = CardIndex::cached_corpus_index();
        // Red-Eyes Dark Dragoon has both a multi-card Dragon Effect Monster requirement and a Red-Eyes archetype section
        let dragoon_id = 37818794u32;
        let mut sample_cards: Vec<CardData> = [
            dragoon_id, 46986414, // Dark Magician
            74677422, // Red-Eyes Black Dragon (Red-Eyes Normal Monster)
            6172122,  // Red-Eyes Fusion (Red-Eyes Spell)
        ]
        .iter()
        .filter_map(|&id| full.get_card(id).cloned())
        .collect();
        // Add 2 Dragon Effect Monsters that are NOT Red-Eyes archetype members
        sample_cards.extend(
            full.cards()
                .iter()
                .filter(|c| {
                    c.card_type.contains(CardType::MONSTER | CardType::EFFECT)
                        && c.race.contains(ygo_psct_core::types::Race::DRAGON)
                        && c.setcode == 0
                        && c.id != dragoon_id
                })
                .take(2)
                .cloned(),
        );
        let mut idx_rc = Rc::new(CardIndex::from_cards_and_archetypes(
            sample_cards,
            vec![ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x3b,
                name: "Red-Eyes".to_string(),
            }],
        ));
        let card = idx_rc
            .get_card(dragoon_id)
            .expect("Red-Eyes Dark Dragoon")
            .clone();
        let cache = std::cell::RefCell::new(None::<CachedCompiledCard>);

        // Epoch 0: initial compile before popularity.bin arrives
        let (_, _, reqs0, arch0, _, desc_changed0) =
            resolve_or_compile_card_cached(&cache, &card, &idx_rc, 0);
        assert!(!desc_changed0);

        let multi_arch_idx = arch0
            .iter()
            .position(|a| a.cards.len() >= 2)
            .expect("Dragoon should have an archetype section with >= 2 cards");
        let multi_req_idx = reqs0
            .iter()
            .position(|r| {
                r.cards.len() >= 2
                    && r.cards[1..]
                        .iter()
                        .any(|c| !arch0[multi_arch_idx].cards.iter().any(|a| a.id == c.id))
            })
            .expect("Dragoon should have a requirement set with >= 2 cards disjoint from Red-Eyes");

        let req_target = reqs0[multi_req_idx].cards[1..]
            .iter()
            .find(|c| !arch0[multi_arch_idx].cards.iter().any(|a| a.id == c.id))
            .expect("non-first requirement card disjoint from archetype section")
            .id;
        let arch_target = arch0[multi_arch_idx].cards[1..]
            .iter()
            .find(|c| !reqs0[multi_req_idx].cards.iter().any(|r| r.id == c.id))
            .expect("non-first archetype card disjoint from requirement set")
            .id;
        assert_ne!(reqs0[multi_req_idx].cards[0].id, req_target);
        assert_ne!(arch0[multi_arch_idx].cards[0].id, arch_target);

        // Mutate CardIndex IN-PLACE via Rc::make_mut (strong_count == 1 -> identical Rc::as_ptr and len!)
        let ptr_before = Rc::as_ptr(&idx_rc);
        let len_before = idx_rc.cards().len();
        assert_eq!(Rc::strong_count(&idx_rc), 1);
        {
            let idx_mut = Rc::make_mut(&mut idx_rc);
            idx_mut.set_popularity_ranks(&[(req_target, 1), (arch_target, 2)]);
        }
        assert!(
            std::ptr::eq(Rc::as_ptr(&idx_rc), ptr_before),
            "Rc::make_mut with strong_count == 1 must mutate CardIndex in-place"
        );
        assert_eq!(idx_rc.cards().len(), len_before);

        // Same popularity_epoch (0) still hits the cache (same Rc handles)
        let (_, _, reqs_stale, arch_stale, _, _) =
            resolve_or_compile_card_cached(&cache, &card, &idx_rc, 0);
        assert!(Rc::ptr_eq(&reqs0, &reqs_stale));
        assert!(Rc::ptr_eq(&arch0, &arch_stale));

        // Bumped popularity_epoch (1) invalidates CachedCompiledCard without flagging desc_changed
        // and refreshes both resolved_requirements and archetype_sections in new popularity order!
        let (_, _, reqs1, arch1, _, desc_changed1) =
            resolve_or_compile_card_cached(&cache, &card, &idx_rc, 1);
        assert!(!desc_changed1);
        assert!(!Rc::ptr_eq(&reqs0, &reqs1));
        assert!(!Rc::ptr_eq(&arch0, &arch1));
        assert_eq!(
            reqs1[multi_req_idx].cards[0].id, req_target,
            "requirement pool must re-sort with newly loaded popularity ranks"
        );
        assert_eq!(
            arch1[multi_arch_idx].cards[0].id, arch_target,
            "archetype section must re-sort with newly loaded popularity ranks"
        );
    }

    #[test]
    fn resolve_corpus_fallback_for_route_tracks_corpus_routes_and_preserves_on_studio() {
        let (cid, tab) = resolve_corpus_fallback_for_route(
            &Route::CardTab {
                card_id: 46986414,
                tab: WorkspaceTab::Archetype,
                q: String::new(),
            },
            None,
            WorkspaceTab::Matches,
        );
        assert_eq!(cid, Some(46986414));
        assert_eq!(tab, WorkspaceTab::Archetype);

        // Navigating to /studio preserves the last corpus card ID and tab
        assert_eq!(
            resolve_corpus_fallback_for_route(&Route::Studio { q: String::new() }, cid, tab),
            (Some(46986414), WorkspaceTab::Archetype)
        );
        assert_eq!(
            resolve_corpus_fallback_for_route(
                &Route::CardTab {
                    card_id: 99999999,
                    tab: WorkspaceTab::Studio,
                    q: String::new(),
                },
                cid,
                tab,
            ),
            (Some(46986414), WorkspaceTab::Archetype)
        );

        // Returning to `Route::Home` clears the fallback card ID
        assert_eq!(
            resolve_corpus_fallback_for_route(&Route::Home { q: String::new() }, cid, tab),
            (None, WorkspaceTab::Matches)
        );
    }

    #[test]
    fn explorer_focus_controller_focuses_search_input_on_every_open_and_never_steals_focus_while_open(
    ) {
        let mut ctrl = ExplorerFocusController::new();
        assert!(!ctrl.was_overlay_open);

        // 1. Steady-state closed renders (e.g. `/` or `/card/:id/matches`) do not trigger modal focus actions
        assert_eq!(ctrl.sync(false), ExplorerFocusAction::None);
        assert_eq!(ctrl.sync(false), ExplorerFocusAction::None);
        assert!(!ctrl.was_overlay_open);

        // 2. First open of the Card Browser overlay (via clicking topbar search bar, Browse button, or direct `/?q=...` boot)
        //    must focus `#explorer-search-input`
        assert_eq!(ctrl.sync(true), ExplorerFocusAction::FocusSearchInput);
        assert!(ctrl.was_overlay_open);

        // 3. Re-renders while already inside the open modal (typing query, clicking filter buttons,
        //    interacting with `#explorer-archetype-input`, changing sort order, or paginating)
        //    must NEVER steal focus back to `#explorer-search-input`
        for _ in 0..5 {
            assert_eq!(ctrl.sync(true), ExplorerFocusAction::None);
            assert!(ctrl.was_overlay_open);
        }

        // 4. Closing the modal (Escape, backdrop click, Close button, or selecting a card)
        //    blurs modal controls and resets state to closed
        assert_eq!(ctrl.sync(false), ExplorerFocusAction::BlurModalControls);
        assert!(!ctrl.was_overlay_open);
        assert_eq!(ctrl.sync(false), ExplorerFocusAction::None);

        // 5. Second and third close-and-reopen cycles must focus `#explorer-search-input` every single time
        for _ in 0..3 {
            assert_eq!(ctrl.sync(true), ExplorerFocusAction::FocusSearchInput);
            assert!(ctrl.was_overlay_open);
            assert_eq!(ctrl.sync(true), ExplorerFocusAction::None);
            assert_eq!(ctrl.sync(false), ExplorerFocusAction::BlurModalControls);
            assert!(!ctrl.was_overlay_open);
        }

        // 6. Cold boot directly into the overlay (`overlay_is_open = true` on initial render)
        //    must immediately focus `#explorer-search-input`
        let mut cold_browse_ctrl = ExplorerFocusController::new();
        assert_eq!(
            cold_browse_ctrl.sync(true),
            ExplorerFocusAction::FocusSearchInput
        );
        assert_eq!(cold_browse_ctrl.sync(true), ExplorerFocusAction::None);

        // 7. Simulated `use_hook` render passes (`Rc::clone` per render): state inside
        //    `Rc<Cell<ExplorerFocusController>>` must persist across renders so typing into
        //    modal filter inputs (`min_atk`, `archetype`, `sort`) never steals focus back
        //    to `#explorer-search-input`, and closing the modal emits `BlurModalControls`.
        let hook_slot = Rc::new(std::cell::Cell::new(ExplorerFocusController::new()));
        assert_eq!(
            ExplorerFocusController::sync_rc(&hook_slot.clone(), false),
            ExplorerFocusAction::None
        );
        assert_eq!(
            ExplorerFocusController::sync_rc(&hook_slot.clone(), true),
            ExplorerFocusAction::FocusSearchInput
        );
        for _ in 0..6 {
            assert_eq!(
                ExplorerFocusController::sync_rc(&hook_slot.clone(), true),
                ExplorerFocusAction::None
            );
        }
        assert_eq!(
            ExplorerFocusController::sync_rc(&hook_slot.clone(), false),
            ExplorerFocusAction::BlurModalControls
        );
        assert_eq!(
            ExplorerFocusController::sync_rc(&hook_slot.clone(), false),
            ExplorerFocusAction::None
        );
    }

    #[test]
    fn workspace_route_query_freezes_while_explorer_overlay_is_open() {
        // Simulate `use_hook(|| Rc::new(RefCell::new(initial_q)))` cloning the Rc on every render pass
        let hook_slot = Rc::new(std::cell::RefCell::new(String::new()));
        let render_pass = |overlay_is_open: bool, q: &str| -> String {
            let cloned_hook = hook_slot.clone();
            let mut guard = cloned_hook.borrow_mut();
            resolve_workspace_route_query(&mut guard, overlay_is_open, q)
        };

        // When overlay is closed, changes to `q` propagate immediately and persist across renders
        assert_eq!(render_pass(false, ""), "");
        assert_eq!(render_pass(false, "initial"), "initial");

        // While the Explorer modal is open (`overlay_is_open == true`), typing keystrokes must keep
        // `WorkspaceRouteContent`'s `ws_q` prop frozen
        for typed in ["d", "da", "dar", "dark", "dark m", "dark magician"] {
            assert_eq!(render_pass(true, typed), "initial");
        }

        // Closing the modal or selecting a card (`overlay_is_open == false`) updates the cached props in the shared Rc<RefCell<...>>
        assert_eq!(render_pass(false, "dark magician"), "dark magician");

        // Reopening the overlay after closing with a non-empty query retains `"dark magician"` rather than reverting to `""`
        assert_eq!(render_pass(true, "dark magician"), "dark magician");
        assert_eq!(render_pass(true, "dark magician girl"), "dark magician");
    }

    #[test]
    fn duel_board_unmounts_svg_and_animations_while_browse_overlay_is_open() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Attribute, CardData, CardDocument, CardType, Race};
        use ygo_psct_core::visualizer::VisualStep;

        assert!(is_duel_board_visible(true, false));
        assert!(!is_duel_board_visible(true, true));
        assert!(!is_duel_board_visible(false, false));
        assert!(!is_duel_board_visible(false, true));

        #[derive(Props, Clone)]
        struct BoardVisibilityHarnessProps {
            visual_steps: Rc<[VisualStep]>,
            card_type: CardType,
            document: Rc<CardDocument>,
            gist: Rc<ygo_psct_core::gist::CardGist>,
            show_board_pane: bool,
            browse_overlay_open: bool,
        }

        impl PartialEq for BoardVisibilityHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.visual_steps, &other.visual_steps)
                    && self.card_type == other.card_type
                    && self.show_board_pane == other.show_board_pane
                    && self.browse_overlay_open == other.browse_overlay_open
            }
        }

        #[component]
        fn BoardVisibilityHarness(props: BoardVisibilityHarnessProps) -> Element {
            // Select Kashtira Shangri-Ira's Effect ③ (DestructionReplacement, step 1) so the board
            // actively mounts its `.board-aura-shield` overlay when visible.
            let active_step_idx = use_signal(|| Some(1usize));
            let active_step_range = use_signal(|| (1usize, 1usize));
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let is_playing = use_signal(|| false);
            rsx! {
                DuelBoardView {
                    visual_steps: props.visual_steps,
                    active_step_idx,
                    active_step_range,
                    active_query,
                    is_playing,
                    is_visible: is_duel_board_visible(props.show_board_pane, props.browse_overlay_open),
                    card_id: 73542331,
                    card_name: "Kashtira Shangri-Ira".to_string(),
                    card_type: Some(props.card_type),
                    document: Some(props.document),
                    gist: Some(props.gist),
                }
            }
        }

        // Kashtira Shangri-Ira (#73542331): has zone locks, destruction replacement shield, and Xyz overlay stack.
        let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let desc = "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.";
        let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let card = CardData {
            id: 73542331,
            alias: 0,
            conditional_alias: None,
            name: "Kashtira Shangri-Ira".to_string(),
            card_type: ct,
            atk: 0,
            def: 3000,
            level: 7,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let gist = extract_card_gist(&card, &doc, &steps);

        let visual_steps: Rc<[VisualStep]> = Rc::from(steps);
        let doc = Rc::new(doc);
        let gist = Rc::new(gist);

        // 1. Active board route with Browse closed -> #duel-board-svg mounts with live aura animations.
        let mut active_vdom = VirtualDom::new_with_props(
            BoardVisibilityHarness,
            BoardVisibilityHarnessProps {
                visual_steps: Rc::clone(&visual_steps),
                card_type: ct,
                document: Rc::clone(&doc),
                gist: Rc::clone(&gist),
                show_board_pane: true,
                browse_overlay_open: false,
            },
        );
        let mut active_dom = TestDom::new();
        active_vdom.rebuild(&mut active_dom);
        assert!(
            !active_dom
                .find_by_attr(0, "id", Some("duel-board-svg"))
                .is_empty(),
            "Active board route with Browse closed must mount #duel-board-svg"
        );
        assert!(
            !active_dom.find_by_class(0, "board-aura-shield").is_empty(),
            "Active Kashtira Shangri-Ira board must mount aura shield overlays"
        );

        // 2. Opening the Card Browser overlay (`browse_overlay_open == true`) -> #duel-board-svg unmounts cleanly.
        let mut browse_vdom = VirtualDom::new_with_props(
            BoardVisibilityHarness,
            BoardVisibilityHarnessProps {
                visual_steps,
                card_type: ct,
                document: doc,
                gist,
                show_board_pane: true,
                browse_overlay_open: true,
            },
        );
        let mut browse_dom = TestDom::new();
        browse_vdom.rebuild(&mut browse_dom);
        assert!(
            browse_dom
                .find_by_attr(0, "id", Some("duel-board-svg"))
                .is_empty(),
            "Opening the Card Browser overlay must unmount #duel-board-svg so zero infinite .duel-* animations leak"
        );
        assert!(
            browse_dom.find_by_class(0, "board-aura-shield").is_empty()
                && browse_dom.find_by_class(0, "board-aura-lock").is_empty(),
            "Opening the Card Browser overlay must unmount all board aura overlay elements"
        );
    }

    #[test]
    fn shortcut_tab_card_id_preserves_custom_studio_card_over_corpus_fallback() {
        // 1. On /studio AFTER editing a custom card (editor_card.id == 99999999) with a prior
        //    corpus fallback card (89631139): `1`/`2`/`3` MUST target 99999999, matching `#tab-*`.
        assert_eq!(
            resolve_shortcut_tab_card_id(
                ActiveWorkspaceView::CustomStudio,
                Some(89631139),
                99999999,
            ),
            99999999
        );

        // 2. On /studio BEFORE editing (still viewing corpus card 89631139): `1`/`2`/`3` stay on 89631139.
        assert_eq!(
            resolve_shortcut_tab_card_id(
                ActiveWorkspaceView::CustomStudio,
                Some(89631139),
                89631139,
            ),
            89631139
        );

        // 3. On /studio directly from Home (no corpus fallback): falls back to editor_card.id (99999999).
        assert_eq!(
            resolve_shortcut_tab_card_id(ActiveWorkspaceView::CustomStudio, None, 99999999),
            99999999
        );

        // 4. On corpus card views (/card/89631139, /card/89631139/matches, /archetype, /board):
        //    always uses the active route card ID even if editor_card holds a different ID.
        for view in [
            ActiveWorkspaceView::CardMatches,
            ActiveWorkspaceView::CardArchetype,
            ActiveWorkspaceView::CardBoard,
        ] {
            assert_eq!(
                resolve_shortcut_tab_card_id(view, Some(89631139), 99999999),
                89631139
            );
            assert_eq!(
                resolve_shortcut_tab_card_id(view, Some(99999999), 99999999),
                99999999
            );
        }
    }

    #[test]
    fn board_route_entry_resets_to_paused_and_same_route_rerenders_preserve_state() {
        // Simulates AppShell's rising-edge latch: `was_on_board_route` tracks the previous
        // render's Board route/tab. Re-rendering the same mounted Board must never override an
        // explicit Pause/Play, and entering Board always resets to the default PAUSED state.
        let mut was_on_board = false;
        let mut observe = |on_board: bool| -> bool {
            let entry = is_board_route_entry(was_on_board, on_board);
            was_on_board = on_board;
            entry
        };

        // Fresh navigation to Board is an entry edge and resets to paused.
        assert!(observe(true));
        // Explicit Play/Pause while staying on Board must survive subsequent renders.
        assert!(!observe(true));
        assert!(!observe(true));

        // Playing -> Home (leaves workspace/Board route) -> back to Board resets paused.
        assert!(!observe(false));
        assert!(
            observe(true),
            "returning to Board must reset to default paused"
        );
        // Re-render after entry still respects explicit pause/play changes.
        assert!(!observe(true));

        // Pause -> Matches tab (same card) -> Board tab (same card) resets paused.
        assert!(!observe(false));
        assert!(
            observe(true),
            "switching Matches -> Board for the same card must reset to default paused"
        );
        assert!(!observe(true));

        // Pause -> Studio/Archetype/Bootcamp routes -> Board resets paused as well.
        assert!(!observe(false));
        assert!(observe(true));
    }

    #[test]
    fn board_entry_latch_survives_cloned_hook_handles_across_rerenders() {
        // `use_hook` returns a clone of its stored value on every render. The latch state must
        // therefore live behind a shared `Rc` so same-route re-renders (Card Browser overlay
        // open/close, route query updates, visibility toggles) never look like a fresh Board
        // entry and never override explicit paused/playing state.
        let hook_slot = BoardRouteEntryLatch::new();
        let mut is_playing = true;

        // First render on the Board route is the genuine rising edge and resets to paused.
        let first_render = hook_slot.clone();
        if first_render.observe(true) {
            is_playing = false;
        }
        assert!(!is_playing);

        // Explicit Play, then repeated same-route re-renders must preserve playing state.
        is_playing = true;
        for _ in 0..5 {
            let rerender = hook_slot.clone();
            if rerender.observe(true) {
                is_playing = false;
            }
        }
        assert!(
            is_playing,
            "same-route re-renders must not reset explicit Play back to paused"
        );

        // Leaving Board (Home/Matches/Archetype/Studio/Bootcamp) clears the latch, and returning
        // to Board is a genuine rising edge that resets to paused.
        let leave_board = hook_slot.clone();
        assert!(!leave_board.observe(false));
        let return_to_board = hook_slot.clone();
        assert!(return_to_board.observe(true));
        assert!(!hook_slot.clone().observe(true));
    }

    #[test]
    fn board_pause_and_selected_step_survive_overlay_and_visibility_toggles() {
        use crate::components::card_hover_preview::tests::TestDom;
        use crate::components::duel_board::{apply_cross_effect_step_navigation, StepNavDirection};
        use dioxus::dioxus_core::{ScopeId, VirtualDom};

        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        struct BoardPauseSnap {
            is_playing: bool,
            active_step_idx: Option<usize>,
            active_step_range: (usize, usize),
            active_effect_span: Option<Span>,
        }

        #[derive(Clone, Copy, Debug)]
        enum BoardAction {
            Pause,
            NextStep,
            ToggleOverlay,
            SetBoardVisible(bool),
        }

        type BoardRunner = Box<dyn FnMut(BoardAction)>;

        #[derive(Props, Clone)]
        struct BoardPauseHarnessProps {
            card: CardData,
            doc: Rc<ygo_psct_core::types::CardDocument>,
            gist: Rc<CardGist>,
            steps: Rc<[VisualStep]>,
            meta: Rc<crate::components::duel_board::CachedBoardMeta>,
            initial_span: Option<Span>,
            initial_step_idx: Option<usize>,
            initial_step_range: (usize, usize),
            snap: Rc<std::cell::RefCell<BoardPauseSnap>>,
            runner: Rc<std::cell::RefCell<Option<BoardRunner>>>,
        }
        impl PartialEq for BoardPauseHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                self.card.id == other.card.id
            }
        }

        #[component]
        fn BoardPauseHarness(props: BoardPauseHarnessProps) -> Element {
            let mut is_playing = use_signal(|| false);
            let active_step_idx = use_signal(|| props.initial_step_idx);
            let active_step_range = use_signal(|| props.initial_step_range);
            let active_effect_span = use_signal(|| props.initial_span);
            let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
            let active_passive_bullet = use_signal(|| None::<PassiveBulletSelection>);
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let mut overlay_open = use_signal(|| false);
            let mut board_visible = use_signal(|| true);
            let selection_version = use_signal(|| 0u32);

            // Mirrors AppShell's Board-route entry latch: same-route re-renders (including
            // overlay open/close and visibility toggles) must preserve explicit Pause/Play.
            let board_entry_latch = use_hook(BoardRouteEntryLatch::new);
            if board_entry_latch.observe(true) {
                is_playing.set(false);
            }

            *props.snap.borrow_mut() = BoardPauseSnap {
                is_playing: is_playing(),
                active_step_idx: active_step_idx(),
                active_step_range: active_step_range(),
                active_effect_span: active_effect_span(),
            };

            let steps_cb = Rc::clone(&props.steps);
            let meta_cb = Rc::clone(&props.meta);
            let card_id_cb = props.card.id;
            *props.runner.borrow_mut() = Some(Box::new(move |action| match action {
                BoardAction::Pause => {
                    is_playing.set(false);
                }
                BoardAction::NextStep => {
                    apply_cross_effect_step_navigation(
                        &steps_cb,
                        &meta_cb.actionable_tabs,
                        &meta_cb.modal_groups,
                        card_id_cb,
                        StepNavDirection::Next,
                        Some(active_effect_span),
                        Some(branch_step_filter),
                        active_passive_bullet,
                        active_step_idx,
                        active_step_range,
                        Some(selection_version),
                    );
                }
                BoardAction::ToggleOverlay => {
                    let next = !overlay_open();
                    overlay_open.set(next);
                }
                BoardAction::SetBoardVisible(visible) => {
                    board_visible.set(visible);
                }
            }));

            rsx! {
                div {
                    "data-overlay-open": if overlay_open() { "true" } else { "false" },
                    DuelBoardView {
                        visual_steps: Rc::clone(&props.steps),
                        active_step_idx,
                        active_step_range,
                        active_query,
                        is_playing,
                        selection_version: Some(selection_version),
                        is_visible: board_visible() && !overlay_open(),
                        card_id: props.card.id,
                        card_name: props.card.name.clone(),
                        card_type: Some(props.card.card_type),
                        document: Some(Rc::clone(&props.doc)),
                        gist: Some(Rc::clone(&props.gist)),
                        board_meta: Some(Rc::clone(&props.meta)),
                        active_effect_span: Some(active_effect_span),
                        branch_step_filter: Some(branch_step_filter),
                        active_passive_bullet: Some(active_passive_bullet),
                    }
                }
            }
        }

        let card_type = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
        let desc = "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.";
        let card = CardData {
            id: 37818794,
            alias: 0,
            conditional_alias: None,
            name: "Red-Eyes Dark Dragoon".to_string(),
            card_type,
            atk: 3000,
            def: 2500,
            level: 8,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let doc = ygo_psct_core::compile_card_text(desc, Some(card_type), None);
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let doc = Rc::new(doc);
        let gist = Rc::new(extract_card_gist(&card, &doc, &steps_vec));
        let steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let cache = std::cell::RefCell::new(None::<BoardMetaCacheEntry>);
        let meta = Rc::new(resolve_or_compute_board_meta_cached(
            &cache,
            Some(&doc),
            Some(&gist),
            &steps,
            Some(card_type),
            None,
        ));
        let active_tab = meta
            .actionable_tabs
            .iter()
            .find(|tab| tab.step_count >= 2)
            .expect("Dragoon must expose a multi-step effect for Next navigation");
        let initial_span = Some(active_tab.block_span);
        let initial_step_idx = Some(active_tab.step_start);
        let initial_step_range = (active_tab.step_start, active_tab.step_count);

        let snap = Rc::new(std::cell::RefCell::new(BoardPauseSnap::default()));
        let runner: Rc<std::cell::RefCell<Option<BoardRunner>>> =
            Rc::new(std::cell::RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            BoardPauseHarness,
            BoardPauseHarnessProps {
                card,
                doc: Rc::clone(&doc),
                gist: Rc::clone(&gist),
                steps: Rc::clone(&steps),
                meta: Rc::clone(&meta),
                initial_span,
                initial_step_idx,
                initial_step_range,
                snap: Rc::clone(&snap),
                runner: Rc::clone(&runner),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        let dispatch = |vdom: &mut VirtualDom, dom: &mut TestDom, action: BoardAction| {
            vdom.in_scope(ScopeId::ROOT, || {
                (runner.borrow_mut().as_mut().unwrap())(action);
            });
            vdom.render_immediate(dom);
        };

        // Explicit Pause, then select a later step while paused.
        dispatch(&mut vdom, &mut dom, BoardAction::Pause);
        assert!(!snap.borrow().is_playing);
        dispatch(&mut vdom, &mut dom, BoardAction::NextStep);
        dispatch(&mut vdom, &mut dom, BoardAction::NextStep);
        let paused_step_idx = snap.borrow().active_step_idx;
        let paused_step_range = snap.borrow().active_step_range;
        let paused_effect_span = snap.borrow().active_effect_span;
        assert_ne!(
            paused_step_idx, initial_step_idx,
            "Next must advance the selected step while paused"
        );

        // Open the Card Browser overlay -> DuelBoardView is_visible false. Same-route re-render
        // must preserve Pause and the selected step.
        dispatch(&mut vdom, &mut dom, BoardAction::ToggleOverlay);
        assert!(!snap.borrow().is_playing);
        assert_eq!(snap.borrow().active_step_idx, paused_step_idx);
        assert_eq!(snap.borrow().active_step_range, paused_step_range);
        assert!(dom.find_by_attr(0, "id", Some("duel-board-svg")).is_empty());

        // Close the overlay -> DuelBoardView is_visible true again. Still paused, same step.
        dispatch(&mut vdom, &mut dom, BoardAction::ToggleOverlay);
        assert!(!snap.borrow().is_playing);
        assert_eq!(snap.borrow().active_step_idx, paused_step_idx);
        assert_eq!(snap.borrow().active_step_range, paused_step_range);
        assert_eq!(snap.borrow().active_effect_span, paused_effect_span);
        let play_btn = dom.find_by_attr(0, "id", Some("play-all-steps-btn"))[0];
        assert_eq!(dom.node_text(play_btn), "▶ Play Steps");
        let svg_id = dom.find_by_attr(0, "id", Some("duel-board-svg"))[0];
        assert!(
            dom.attr(svg_id, "class")
                .unwrap_or("")
                .split_whitespace()
                .any(|tok| tok == "duel-board-motion-active"),
            "paused visible board must keep animations active"
        );

        // Direct is_visible false -> true transition on the unchanged Board route (without any
        // route/card/tab change) must also preserve Pause and the selected step.
        dispatch(&mut vdom, &mut dom, BoardAction::SetBoardVisible(false));
        assert!(!snap.borrow().is_playing);
        assert_eq!(snap.borrow().active_step_idx, paused_step_idx);
        dispatch(&mut vdom, &mut dom, BoardAction::SetBoardVisible(true));
        assert!(!snap.borrow().is_playing);
        assert_eq!(snap.borrow().active_step_idx, paused_step_idx);
        assert_eq!(snap.borrow().active_step_range, paused_step_range);
        let play_btn = dom.find_by_attr(0, "id", Some("play-all-steps-btn"))[0];
        assert_eq!(dom.node_text(play_btn), "▶ Play Steps");
        let svg_id = dom.find_by_attr(0, "id", Some("duel-board-svg"))[0];
        assert!(dom
            .attr(svg_id, "class")
            .unwrap_or("")
            .split_whitespace()
            .any(|tok| tok == "duel-board-motion-active"));
    }

    #[test]
    fn playback_run_state_invalidates_prior_epoch_on_rapid_restart_and_step_change() {
        let mut state = PlaybackRunState::new();
        let steps_a: Rc<[VisualStep]> = Rc::from([]);
        let meta_a = Rc::new(crate::components::duel_board::CachedBoardMeta {
            modal_groups: Rc::from([]),
            actionable_tabs: Rc::from([]),
            passive_branch_auras: Rc::from([]),
        });
        state.sync_context(false, 1001, &steps_a, &meta_a);

        // Starting playback on Effect 1 allocates epoch_1.
        let (epoch_1, _, _, _) = state.transition_run();
        assert!(state.is_epoch_current(epoch_1));

        // Stopping playback (e.g. clicking Effect 2) and immediately restarting Play Steps on
        // the SAME card MUST bump the epoch so Effect 1's sleeping task exits cleanly without
        // advancing stale steps or clearing `is_playing` prematurely.
        let (epoch_stop, _, _, _) = state.transition_run();
        assert!(!state.is_epoch_current(epoch_1));
        assert!(state.is_epoch_current(epoch_stop));

        let (epoch_2, _, _, _) = state.transition_run();
        assert!(!state.is_epoch_current(epoch_1));
        assert!(!state.is_epoch_current(epoch_stop));
        assert!(state.is_epoch_current(epoch_2));

        // Recompiling / switching cards invalidates the in-flight playback epoch too.
        let steps_b: Rc<[VisualStep]> = Rc::from([]);
        state.sync_context(true, 1002, &steps_b, &meta_a);
        assert!(!state.is_epoch_current(epoch_2));
    }

    #[test]
    fn card_switch_reset_clears_pinned_conjunction_effect_span_and_stale_step_state() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;

        let new_doc = ygo_psct_core::compile_card_text(
            "During your Main Phase: You can draw 1 card.",
            Some(CardType::SPELL),
            None,
        );
        let new_steps: Rc<[VisualStep]> = Rc::from(
            new_doc
                .all_visual_steps()
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
        );

        let verified = Rc::new(std::cell::Cell::new(false));
        let verified_in = Rc::clone(&verified);
        let steps_in = Rc::clone(&new_steps);

        #[derive(Props, Clone)]
        struct ResetHarnessProps {
            steps: Rc<[VisualStep]>,
            verified: Rc<std::cell::Cell<bool>>,
        }
        impl PartialEq for ResetHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.steps, &other.steps)
            }
        }

        #[component]
        fn ResetHarness(props: ResetHarnessProps) -> Element {
            let mut is_playing = use_signal(|| false);
            let mut active_effect_span = use_signal(|| Some(Span::new(10, 42)));
            let mut active_conjunction = use_signal(|| Some(ConjunctionKind::Then));
            let mut timing_guide_open = use_signal(|| true);
            let mut branch_step_filter = use_signal(|| Some(Rc::<[usize]>::from([0usize, 1usize])));
            let mut active_passive_bullet =
                use_signal(|| Some((1234u32, Span::new(10, 42), 0usize)));
            let mut active_step_idx = use_signal(|| Some(5usize));
            let mut active_step_range = use_signal(|| (5usize, 2usize));

            // 1. Card switch (`close_timing_guide = true`) clears all selection signals AND closes Timing Words Guide
            //    while preserving the user's explicit paused/playing state.
            reset_selection_signals_for_card_change(
                99999999,
                &props.steps,
                None,
                0,
                true,
                &mut active_effect_span,
                &mut active_conjunction,
                &mut timing_guide_open,
                &mut branch_step_filter,
                &mut active_passive_bullet,
                &mut active_step_idx,
                &mut active_step_range,
            );

            assert!(
                !*is_playing.peek(),
                "card switch while paused must preserve explicit Pause"
            );
            assert_eq!(*active_effect_span.peek(), None);
            assert_eq!(*active_conjunction.peek(), None);
            assert!(!*timing_guide_open.peek());
            assert!(branch_step_filter.peek().is_none());
            assert_eq!(*active_passive_bullet.peek(), None);
            assert_eq!(*active_step_idx.peek(), Some(0));
            assert_eq!(active_step_range.peek().0, 0);
            assert!(active_step_range.peek().1 >= 1);

            // 2. Live Studio description edit (`close_timing_guide = false`) clears stale conjunction/effect state
            //    and re-syncs steps while preserving an open Timing Words Guide for reference while authoring.
            is_playing.set(true);
            active_effect_span.set(Some(Span::new(0, 12)));
            active_conjunction.set(Some(ConjunctionKind::AndIfYouDo));
            timing_guide_open.set(true);
            reset_selection_signals_for_card_change(
                99999999,
                &props.steps,
                None,
                0,
                false,
                &mut active_effect_span,
                &mut active_conjunction,
                &mut timing_guide_open,
                &mut branch_step_filter,
                &mut active_passive_bullet,
                &mut active_step_idx,
                &mut active_step_range,
            );
            assert!(
                *is_playing.peek(),
                "live text edits while playing must preserve playing state"
            );
            assert_eq!(*active_effect_span.peek(), None);
            assert_eq!(*active_conjunction.peek(), None);
            assert!(
                *timing_guide_open.peek(),
                "Studio live text edits must not collapse an open Timing Words Guide"
            );
            assert_eq!(*active_step_idx.peek(), Some(0));

            // 3. Switching to a 0-step passive/normal card (`close_timing_guide = true`) leaves step indices
            //    cleanly cleared and closes any manually opened Timing Words Guide.
            timing_guide_open.set(true);
            reset_selection_signals_for_card_change(
                99999999,
                &[],
                None,
                0,
                true,
                &mut active_effect_span,
                &mut active_conjunction,
                &mut timing_guide_open,
                &mut branch_step_filter,
                &mut active_passive_bullet,
                &mut active_step_idx,
                &mut active_step_range,
            );
            assert!(!*timing_guide_open.peek());
            assert_eq!(*active_step_idx.peek(), None);
            assert_eq!(*active_step_range.peek(), (0, 0));

            // 4. Switching to a card whose initial effect begins with a 0-step passive modal branch
            //    (Crusadia Testament, Penalty Game!, Performapal Five-Rainbow Magician) selects that
            //    leading passive branch immediately instead of skipping to a later step-bearing branch.
            for (cid, name, ct, desc, expect_filter) in [
                (
                    87497553u32,
                    "Crusadia Testament",
                    CardType::SPELL | CardType::QUICKPLAY,
                    "Activate 1 of these effects.\n● Your opponent cannot activate cards or effects in response to the activation of your \"Crusadia\" monster effects this turn.\n● After damage calculation, if your \"Crusadia\" Link Monster destroys an opponent's monster by battle: Draw cards equal to your monster's Link Rating.\nYou can only activate 1 \"Crusadia Testament\" per turn.",
                    false,
                ),
                (
                    967928u32,
                    "Penalty Game!",
                    CardType::TRAP,
                    "When your opponent has 4 cards in their hand: Activate 1 of these effects.\n● Your opponent cannot draw during their next Draw Phase.\n● Your opponent cannot activate Spell/Trap Cards this turn.",
                    false,
                ),
                (
                    19619755u32,
                    "Performapal Five-Rainbow Magician",
                    CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
                    "[ Pendulum Effect ]\nYou cannot Pendulum Summon, except from the Extra Deck. This effect cannot be negated. Each player applies 1 of these effects based on the number of Set cards in their Spell & Trap Zones.\n● 0: All monsters they control cannot attack or activate their effects.\n● 4 or more: The ATK of all monsters they control become double their original ATK.\n----------------------------------------\n[ Monster Effect ]\nIf either player Sets a Spell/Trap on your field while this card is in your GY (except during the Damage Step): You can place this card in your Pendulum Zone.",
                    true,
                ),
            ] {
                let card = CardData {
                    id: cid,
                    alias: 0,
                    conditional_alias: None,
                    name: name.to_string(),
                    card_type: ct,
                    atk: 0,
                    def: 0,
                    level: 0,
                    race: Race::empty(),
                    attribute: Attribute::empty(),
                    setcode: 0,
                    desc: desc.to_string(),
                    art: None,
                    release_date: 0,
                };
                let doc = Rc::new(compile_card(&card, None));
                let steps: Rc<[VisualStep]> =
                    Rc::from(doc.all_visual_steps().into_iter().cloned().collect::<Vec<_>>());
                let gist = Rc::new(extract_card_gist(&card, &doc, &steps));
                let cache = std::cell::RefCell::new(None::<BoardMetaCacheEntry>);
                let meta = resolve_or_compute_board_meta_cached(
                    &cache,
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    None,
                );
                reset_selection_signals_for_card_change(
                    cid,
                    &steps,
                    Some(&meta),
                    0,
                    true,
                    &mut active_effect_span,
                    &mut active_conjunction,
                    &mut timing_guide_open,
                    &mut branch_step_filter,
                    &mut active_passive_bullet,
                    &mut active_step_idx,
                    &mut active_step_range,
                );
                let expected_span = meta.modal_groups[0]
                    .block_span
                    .expect("modal group must have block_span");
                assert_eq!(
                    *active_effect_span.peek(),
                    Some(expected_span),
                    "{name}: initial load must pin the modal effect span"
                );
                assert_eq!(
                    *active_passive_bullet.peek(),
                    Some((cid, expected_span, 0)),
                    "{name}: initial load must select leading passive branch bullet 0"
                );
                assert_eq!(*active_step_idx.peek(), None);
                assert_eq!(*active_step_range.peek(), (0, 0));
                assert_eq!(
                    branch_step_filter.peek().is_some(),
                    expect_filter,
                    "{name}: branch_step_filter expectation mismatch"
                );
            }

            props.verified.set(true);
            rsx! { div {} }
        }

        let mut vdom = VirtualDom::new_with_props(
            ResetHarness,
            ResetHarnessProps {
                steps: steps_in,
                verified: verified_in,
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        assert!(verified.get());
    }

    #[test]
    fn studio_and_custom_card_tab_transitions_preserve_selection_and_timing_guide_while_card_switches_and_presets_reset(
    ) {
        // 1. Navigating between `/studio` (or `/studio/:preset`) and `/card/99999999/{matches,archetype,board}`
        //    on the already-loaded Custom Card (99999999) is a same-card mode transition and must NOT
        //    collapse the Timing Words Guide or wipe effect/step selection.
        assert!(is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 99999999, None)),
            ActiveMode::Corpus,
            None,
            99999999,
            99999999,
        ));
        assert!(is_same_card_mode_transition(
            Some((
                ActiveMode::Sandbox,
                99999999,
                Some(SandboxPresetKey::Modals),
            )),
            ActiveMode::Corpus,
            None,
            99999999,
            99999999,
        ));
        assert!(is_same_card_mode_transition(
            Some((ActiveMode::Corpus, 99999999, None)),
            ActiveMode::Sandbox,
            None,
            99999999,
            99999999,
        ));
        // Forking a loaded corpus card in `/studio` into custom ID `99999999` on first edit
        // (without loading a Sandbox preset) preserves the Timing Words Guide and active
        // selection both while staying in `/studio` and when switching directly to
        // `/card/99999999/{board,matches,archetype}` (where `last_synced_target` still holds the
        // pre-fork corpus card ID from entering `/studio`).
        assert!(is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 572850, None)),
            ActiveMode::Sandbox,
            None,
            99999999,
            99999999,
        ));
        assert!(is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 572850, None)),
            ActiveMode::Corpus,
            None,
            99999999,
            99999999,
        ));

        // 2. Loading a Sandbox preset (`sandbox_preset.is_some()`), initial boot (`None`),
        //    leaving `/studio` without forking (`editor_card_id != card_id`), or switching to a
        //    different card MUST trigger a full reset (`close_timing_guide = true`).
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 572850, None)),
            ActiveMode::Corpus,
            None,
            99999999,
            572850,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 572850, None)),
            ActiveMode::Corpus,
            None,
            37818794,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 572850, None)),
            ActiveMode::Corpus,
            None,
            572850,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Sandbox, 99999999, None)),
            ActiveMode::Sandbox,
            Some(SandboxPresetKey::Modals),
            99999999,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            Some((
                ActiveMode::Sandbox,
                99999999,
                Some(SandboxPresetKey::Modals),
            )),
            ActiveMode::Sandbox,
            Some(SandboxPresetKey::Conjunctions),
            99999999,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            None,
            ActiveMode::Sandbox,
            None,
            99999999,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Corpus, 99999999, None)),
            ActiveMode::Corpus,
            None,
            572850,
            99999999,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Corpus, 572850, None)),
            ActiveMode::Corpus,
            None,
            37818794,
            572850,
        ));
        assert!(!is_same_card_mode_transition(
            Some((ActiveMode::Corpus, 572850, None)),
            ActiveMode::Sandbox,
            None,
            99999999,
            572850,
        ));
    }
}
