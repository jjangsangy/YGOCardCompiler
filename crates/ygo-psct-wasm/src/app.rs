use crate::bridge::{fetch_index_from_browser_cache, sleep_ms};
use crate::components::card_svg::CardSvgView;
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::duel_board::{format_friendly_step_title, DuelBoardView};
use crate::components::psct_inspector::{AnnotatedTextSliceView, PsctInspectorView};
use crate::components::requirement_drawer::RequirementDrawerView;
use crate::components::{
    describe_frame_tag, format_card_subtitle, resolve_card_art_url_from_ptr,
    resolve_card_placeholder_url, resolve_highlighted_step_range, resolve_ui_orb_asset_url,
    resolve_ui_property_badge, ActiveRequirementQuery,
};
use crate::{build_resolved_requirements, CardSummary};
use dioxus::prelude::*;
use std::fmt;
use std::rc::Rc;
use std::str::FromStr;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::CardIndex;
pub use ygo_psct_core::query::{
    CardCategoryFilter, CardQuery, CardSearchFilter, CmpOp, CorpusCategoryFilter,
    RouteParamParseError,
};
use ygo_psct_core::rate_limiter::{paginate_items, EXPLORER_MODAL_PAGE_SIZE};
use ygo_psct_core::types::{
    Attribute, Block, CardData, CardType, ConjunctionKind, LinkMarkers, Race,
};
use ygo_psct_core::visualizer::{build_conjunction_playback_frames, VisualStep};

pub const DEFAULT_CARD_ID: u32 = 92714517;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveMode {
    Corpus,
    Sandbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceTab {
    #[default]
    Psct,
    Board,
    Matches,
    Studio,
}

impl fmt::Display for WorkspaceTab {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slug = match self {
            WorkspaceTab::Psct => "psct",
            WorkspaceTab::Board => "board",
            WorkspaceTab::Matches => "matches",
            WorkspaceTab::Studio => "studio",
        };
        f.write_str(slug)
    }
}

impl FromStr for WorkspaceTab {
    type Err = RouteParamParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "psct" | "effects" | "breakdown" => Ok(WorkspaceTab::Psct),
            "board" | "playthrough" | "visualizer" => Ok(WorkspaceTab::Board),
            "matches" | "related" | "requirements" => Ok(WorkspaceTab::Matches),
            "studio" | "custom" | "sandbox" => Ok(WorkspaceTab::Studio),
            _ => Err(RouteParamParseError("Invalid workspace tab")),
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
        match s.trim().to_ascii_lowercase().as_str() {
            "punctuation" => Ok(SandboxPresetKey::Punctuation),
            "conjunctions" => Ok(SandboxPresetKey::Conjunctions),
            "pendulum" => Ok(SandboxPresetKey::Pendulum),
            "modals" => Ok(SandboxPresetKey::Modals),
            "link" => Ok(SandboxPresetKey::Link),
            _ => Err(RouteParamParseError("Invalid sandbox preset key")),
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
        match s.trim().to_ascii_lowercase().as_str() {
            "mentions-dm" => Ok(RequirementPresetKey::MentionsDm),
            "archetype-dm" => Ok(RequirementPresetKey::ArchetypeDm),
            "rod-spell-trap" => Ok(RequirementPresetKey::RodSpellTrap),
            "lv4-dark-spellcaster" => Ok(RequirementPresetKey::Lv4DarkSpellcaster),
            _ => Err(RouteParamParseError("Invalid requirement preset key")),
        }
    }
}

/// Typed application routes powered by Dioxus Router (`#[derive(Routable)]`).
#[derive(Routable, Clone, PartialEq, Eq, Debug)]
#[rustfmt::skip]
pub enum Route {
    #[layout(AppShell)]
        #[route("/?:q&:cat")]
        Home {
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/browse?:q&:cat&:page")]
        Browse {
            q: String,
            cat: CorpusCategoryFilter,
            page: usize,
        },
        #[route("/card/:card_id?:q&:cat")]
        Card {
            card_id: u32,
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/card/:card_id/matches/:preset?:q&:cat")]
        CardMatchesPreset {
            card_id: u32,
            preset: RequirementPresetKey,
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/card/:card_id/:tab?:q&:cat")]
        CardTab {
            card_id: u32,
            tab: WorkspaceTab,
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/studio?:q&:cat")]
        Studio {
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/studio/:preset?:q&:cat")]
        StudioPreset {
            preset: SandboxPresetKey,
            q: String,
            cat: CorpusCategoryFilter,
        },
        #[route("/:..segments")]
        NotFound {
            segments: Vec<String>,
        },
}

impl Route {
    pub fn search_query(&self) -> &str {
        match self {
            Route::Home { q, .. }
            | Route::Browse { q, .. }
            | Route::Card { q, .. }
            | Route::CardMatchesPreset { q, .. }
            | Route::CardTab { q, .. }
            | Route::Studio { q, .. }
            | Route::StudioPreset { q, .. } => q,
            Route::NotFound { .. } => "",
        }
    }

    pub fn category_filter(&self) -> CorpusCategoryFilter {
        match self {
            Route::Home { cat, .. }
            | Route::Browse { cat, .. }
            | Route::Card { cat, .. }
            | Route::CardMatchesPreset { cat, .. }
            | Route::CardTab { cat, .. }
            | Route::Studio { cat, .. }
            | Route::StudioPreset { cat, .. } => *cat,
            Route::NotFound { .. } => CorpusCategoryFilter::All,
        }
    }

    pub fn is_browse_open(&self) -> bool {
        matches!(self, Route::Browse { .. })
    }

    pub fn browse_page(&self) -> usize {
        match self {
            Route::Browse { page, .. } => *page,
            _ => 0,
        }
    }

    pub fn active_card_id(&self, fallback_id: u32) -> u32 {
        match self {
            Route::Card { card_id, .. }
            | Route::CardMatchesPreset { card_id, .. }
            | Route::CardTab { card_id, .. } => *card_id,
            Route::Home { .. } => DEFAULT_CARD_ID,
            Route::Browse { .. } | Route::Studio { .. } => fallback_id,
            Route::StudioPreset { .. } => 99999999,
            Route::NotFound { .. } => fallback_id,
        }
    }

    pub fn active_tab(&self, fallback_corpus_tab: WorkspaceTab) -> WorkspaceTab {
        match self {
            Route::Home { .. } | Route::Card { .. } => WorkspaceTab::Psct,
            Route::Browse { .. } => fallback_corpus_tab,
            Route::CardMatchesPreset { .. } => WorkspaceTab::Matches,
            Route::CardTab { tab, .. } => *tab,
            Route::Studio { .. } | Route::StudioPreset { .. } => WorkspaceTab::Studio,
            Route::NotFound { .. } => WorkspaceTab::Psct,
        }
    }

    pub fn with_category(&self, new_cat: CorpusCategoryFilter) -> Route {
        self.with_search_and_category(self.search_query().to_string(), new_cat)
    }

    pub fn with_search_and_category(&self, new_q: String, new_cat: CorpusCategoryFilter) -> Route {
        match self {
            Route::Home { .. } => Route::Home {
                q: new_q,
                cat: new_cat,
            },
            Route::Browse { .. } => Route::Browse {
                q: new_q,
                cat: new_cat,
                page: 0,
            },
            Route::Card { card_id, .. } => Route::Card {
                card_id: *card_id,
                q: new_q,
                cat: new_cat,
            },
            Route::CardMatchesPreset {
                card_id, preset, ..
            } => Route::CardMatchesPreset {
                card_id: *card_id,
                preset: *preset,
                q: new_q,
                cat: new_cat,
            },
            Route::CardTab { card_id, tab, .. } => Route::CardTab {
                card_id: *card_id,
                tab: *tab,
                q: new_q,
                cat: new_cat,
            },
            Route::Studio { .. } => Route::Studio {
                q: new_q,
                cat: new_cat,
            },
            Route::StudioPreset { preset, .. } => Route::StudioPreset {
                preset: *preset,
                q: new_q,
                cat: new_cat,
            },
            Route::NotFound { .. } => Route::Home {
                q: new_q,
                cat: new_cat,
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

pub const QUICK_DOCK_IDS: &[u32] = &[
    92714517, // Big Welcome Labrynth (Normal Trap)
    24224830, // Called by the Grave (Quick-Play Spell ⚡)
    41420027, // Solemn Judgment (Counter Trap ↩)
    32909498, // Kashtira Fenrir (EARTH Effect Monster)
    84815190, // Baronne de Fleur (WIND Synchro Monster)
    29301450, // S:P Little Knight (DARK Link-2 Monster)
    46986414, // Dark Magician (Normal Monster)
    38033121, // Dark Magician Girl (Effect Monster)
    37818794, // Red-Eyes Dark Dragoon (Fusion Monster)
    84013237, // Number 39: Utopia (Xyz Monster)
    76794549, // Astrograph Sorcerer (Pendulum Monster)
    55410871, // Blue-Eyes Chaos MAX Dragon (Ritual Monster)
];

#[derive(Clone, Copy)]
struct AppContext {
    card_index: Signal<Rc<CardIndex>>,
    last_corpus_card_id: Signal<u32>,
    last_corpus_tab: Signal<WorkspaceTab>,
    editor_card: Signal<CardData>,
    last_synced_target: Signal<(ActiveMode, u32, Option<SandboxPresetKey>)>,
    last_synced_req_preset: Signal<Option<RequirementPresetKey>>,
    last_synced_tab: Signal<WorkspaceTab>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_conjunction: Signal<Option<ConjunctionKind>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
}

/// Root Dioxus application mounting the declarative `Router::<Route>`.
#[component]
pub fn App() -> Element {
    rsx! {
        Router::<Route> {}
    }
}

/// Shared layout shell rendered across all routes via `#[layout(AppShell)]`.
#[component]
pub fn AppShell() -> Element {
    let initial_index = Rc::new(CardIndex::builtin_demo_index());
    let default_card = initial_index
        .get_card(DEFAULT_CARD_ID)
        .cloned()
        .unwrap_or_else(|| initial_index.cards()[0].clone());

    let mut card_index = use_signal(|| initial_index);
    let last_corpus_card_id = use_signal(|| default_card.id);
    let last_corpus_tab = use_signal(|| WorkspaceTab::Psct);
    let mut editor_card = use_signal(|| default_card);
    let last_synced_target = use_signal(|| {
        (
            ActiveMode::Corpus,
            DEFAULT_CARD_ID,
            None::<SandboxPresetKey>,
        )
    });
    let last_synced_req_preset = use_signal(|| None::<RequirementPresetKey>);
    let last_synced_tab = use_signal(|| WorkspaceTab::Psct);

    let mut active_step_idx = use_signal(|| Some(0usize));
    let mut active_step_range = use_signal(|| (0usize, 1usize));
    let active_conjunction = use_signal(|| None::<ConjunctionKind>);
    let active_query = use_signal(|| None::<ActiveRequirementQuery>);
    let is_playing = use_signal(|| false);
    let mut explorer_filter = use_signal(CardSearchFilter::default);
    let mut show_explorer_filters = use_signal(|| false);
    let mut show_more_explorer_facets = use_signal(|| false);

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
        active_conjunction,
        active_query,
        is_playing,
    });

    // Load `cards-index.bin` from IndexedDB / network on mount
    use_effect(move || {
        spawn(async move {
            if let Some(payload) = fetch_index_from_browser_cache().await {
                if let Some(bytes) = payload.bytes {
                    if let Ok(loaded) = CardIndex::from_bincode_bytes(&bytes) {
                        let (mode, target_id, _) = *last_synced_target.peek();
                        if mode == ActiveMode::Corpus {
                            if let Some(updated_card) = loaded.get_card(target_id).cloned() {
                                if *editor_card.peek() != updated_card {
                                    sync_step_signals_for_card(
                                        &updated_card,
                                        &loaded,
                                        0,
                                        &mut active_step_idx,
                                        &mut active_step_range,
                                    );
                                    editor_card.set(updated_card);
                                }
                            }
                        }
                        card_index.set(Rc::new(loaded));
                    }
                }
            }
        });
    });

    let current_route = use_route::<Route>();
    let nav = use_navigator();

    let idx_rc = (ctx.card_index)();
    let q = current_route.search_query().to_string();
    let cat = current_route.category_filter();
    let overlay_is_open = current_route.is_browse_open();
    let requested_page = current_route.browse_page();
    let fallback_card_id = (ctx.last_corpus_card_id)();
    let fallback_tab = (ctx.last_corpus_tab)();
    let current_card_id = current_route.active_card_id(fallback_card_id);
    let current_tab = current_route.active_tab(fallback_tab);

    // Filtered card list for the Card Database Explorer modal
    // Paginates `&CardData` references BEFORE converting the <=30 visible page items to `CardSummary`
    let q_for_memo = q.clone();
    let idx_for_memo = idx_rc.clone();
    let mut active_explorer_filter = explorer_filter();
    active_explorer_filter.sanitize_for_category(cat);
    let explorer_facet_count = active_explorer_filter.active_facet_count();
    let has_active_explorer_facets = explorer_facet_count > 0;
    let explorer_arch_val = active_explorer_filter.archetype.clone().unwrap_or_default();
    let explorer_level_val = active_explorer_filter
        .level_rank_link
        .map(|v| v.to_string())
        .unwrap_or_default();
    let selected_explorer_race_bits = active_explorer_filter.race_mask.bits();
    let is_explorer_spell_trap = matches!(
        cat,
        CorpusCategoryFilter::Spell | CorpusCategoryFilter::Trap
    );
    let is_explorer_monster_only = matches!(
        cat,
        CorpusCategoryFilter::Monster
            | CorpusCategoryFilter::ExtraDeck
            | CorpusCategoryFilter::Pendulum
    );
    let explorer_st_options = match cat {
        CorpusCategoryFilter::Spell => CardSearchFilter::SPELL_SUBTYPE_OPTIONS,
        CorpusCategoryFilter::Trap => CardSearchFilter::TRAP_SUBTYPE_OPTIONS,
        _ => CardSearchFilter::SPELL_TRAP_SUBTYPE_OPTIONS,
    };

    let (total_filtered_count, matched_refs) = idx_for_memo.search_cards_by_name_with_filter(
        &q_for_memo,
        idx_for_memo.cards().len(),
        |c| active_explorer_filter.matches_card(c, &idx_for_memo),
    );
    let explorer_page_slice =
        paginate_items(&matched_refs, requested_page, EXPLORER_MODAL_PAGE_SIZE);
    let filtered_cards: Vec<CardSummary> = explorer_page_slice
        .items
        .iter()
        .copied()
        .map(CardSummary::from)
        .collect();
    let explorer_cur_page = explorer_page_slice.page;
    let explorer_total_pages = explorer_page_slice.total_pages;
    let explorer_has_prev = explorer_page_slice.has_prev;
    let explorer_has_next = explorer_page_slice.has_next;
    let explorer_start_idx = explorer_page_slice.display_start;
    let explorer_end_idx = explorer_page_slice.display_end;

    let close_overlay_route = Route::CardTab {
        card_id: fallback_card_id,
        tab: fallback_tab,
        q: q.clone(),
        cat,
    };
    let toggle_browse_route = if overlay_is_open {
        close_overlay_route.clone()
    } else {
        Route::Browse {
            q: q.clone(),
            cat,
            page: 0,
        }
    };
    let toggle_studio_route = if current_tab == WorkspaceTab::Studio {
        Route::CardTab {
            card_id: fallback_card_id,
            tab: WorkspaceTab::Psct,
            q: q.clone(),
            cat,
        }
    } else {
        Route::Studio { q: q.clone(), cat }
    };

    let q_for_search_focus = q.clone();
    let q_for_search_click = q.clone();
    let close_for_backdrop = close_overlay_route.clone();
    let q_for_prev_page = q.clone();
    let q_for_next_page = q.clone();
    let reset_browse_page = move || {
        if requested_page > 0 {
            let cur = router().current::<Route>();
            nav.replace(Route::Browse {
                q: cur.search_query().to_string(),
                cat,
                page: 0,
            });
        }
    };

    rsx! {
        div { class: "dioxus-app-shell",
            datalist {
                id: "archetype-datalist",
                for arch_entry in idx_rc.archetypes() {
                    option {
                        key: "arch-opt-{arch_entry.setcode}-{arch_entry.name}",
                        value: "{arch_entry.name}",
                    }
                }
            }

            // Clean Header Bar with Master Duel Meta–Inspired Search Overlay Trigger
            header { class: "topbar",
                div { class: "brand",
                    img {
                        class: "brand-logo",
                        src: "/logo.svg",
                        alt: "YGO Card Explorer logo",
                        width: "32",
                        height: "32",
                    }
                    h1 { "YGO Card Explorer" }
                    span { class: "db-count-pill",
                        "{idx_rc.cards().len()} Cards"
                    }
                }

                div { class: "topbar-search-cluster",
                    div { class: "search-row",
                        input {
                            r#type: "search",
                            id: "card-search-input",
                            placeholder: "Search {idx_rc.cards().len()} cards by name (click to open Card Explorer)...",
                            autocomplete: "off",
                            value: "{q}",
                            onfocus: move |_| {
                                if !overlay_is_open && !is_browser_currently_on_browse_path() {
                                    nav.push(Route::Browse {
                                        q: q_for_search_focus.clone(),
                                        cat,
                                        page: requested_page,
                                    });
                                }
                            },
                            onclick: move |_| {
                                if !overlay_is_open && !is_browser_currently_on_browse_path() {
                                    nav.push(Route::Browse {
                                        q: q_for_search_click.clone(),
                                        cat,
                                        page: requested_page,
                                    });
                                }
                            },
                            oninput: move |evt| {
                                let new_q = evt.value();
                                let target = Route::Browse {
                                    q: new_q,
                                    cat,
                                    page: 0,
                                };
                                if !overlay_is_open && !is_browser_currently_on_browse_path() {
                                    nav.push(target);
                                } else {
                                    nav.replace(target);
                                }
                            },
                        }
                    }
                    div {
                        class: "corpus-filter-bar",
                        role: "group",
                        "aria-label": "Filter by Card Type",
                        for filter_val in CorpusCategoryFilter::ALL_VARIANTS {
                            {
                                let filter_code = filter_val.code();
                                let filter_label = filter_val.label();
                                let target_route = Route::Browse {
                                    q: q.clone(),
                                    cat: filter_val,
                                    page: 0,
                                };
                                rsx! {
                                    Link {
                                        key: "cat-{filter_code}",
                                        to: target_route,
                                        class: if cat == filter_val { "filter-chip active" } else { "filter-chip" },
                                        "data-corpus-filter": "{filter_code}",
                                        onclick: move |_| {
                                            explorer_filter.write().sanitize_for_category(filter_val);
                                        },
                                        "{filter_label}"
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "topbar-actions",
                    Link {
                        to: toggle_browse_route,
                        class: if overlay_is_open { "tab-btn browse-overlay-btn active" } else { "tab-btn browse-overlay-btn" },
                        id: "open-browser-btn",
                        "⊞ Browse Cards"
                    }
                    Link {
                        to: toggle_studio_route,
                        class: if current_tab == WorkspaceTab::Studio { "tab-btn studio-toggle-btn active" } else { "tab-btn studio-toggle-btn" },
                        id: "toggle-studio-btn",
                        "Custom Card"
                    }
                }
            }

            // Master Duel Meta–Inspired Card Explorer Overlay Modal (deep-linked via `/browse`)
            div {
                id: "search-overlay-modal",
                class: if overlay_is_open { "search-overlay-backdrop open" } else { "search-overlay-backdrop" },
                onclick: move |_| {
                    nav.push(close_for_backdrop.clone());
                },
                div {
                    id: "view-corpus",
                    class: "tab-view corpus-browser-box search-overlay-dialog",
                    onclick: move |evt| evt.stop_propagation(),
                    div { class: "overlay-header-bar",
                        div { class: "overlay-title-cluster",
                            span { class: "browser-title", "Card Database Explorer" }
                            span { class: "browser-count-badge",
                                "Showing {explorer_start_idx}–{explorer_end_idx} of {total_filtered_count} cards"
                            }
                        }
                        div { class: "overlay-header-controls",
                            if !q.is_empty() || cat != CorpusCategoryFilter::All || has_active_explorer_facets {
                                Link {
                                    to: Route::Browse {
                                        q: String::new(),
                                        cat: CorpusCategoryFilter::All,
                                        page: 0,
                                    },
                                    class: "filter-chip mdm-reset-chip",
                                    id: "clear-search-btn",
                                    onclick: move |_| {
                                        explorer_filter.set(CardSearchFilter::default());
                                    },
                                    "✕ Reset All Filters"
                                }
                            }
                            Link {
                                to: close_overlay_route,
                                id: "close-search-overlay-btn",
                                class: "overlay-close-btn",
                                "✕ Close"
                            }
                        }
                    }

                    div {
                        class: "similar-cards-toolbar overlay-pagination-toolbar",
                        "data-explorer-toolbar": "true",
                        div { class: "similar-search-wrap",
                            input {
                                r#type: "search",
                                id: "overlay-search-input",
                                class: "similar-search-input",
                                placeholder: "Filter cards by name...",
                                value: "{q}",
                                oninput: move |evt| {
                                    let new_q = evt.value();
                                    nav.replace(Route::Browse {
                                        q: new_q,
                                        cat,
                                        page: 0,
                                    });
                                },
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
                            if has_active_explorer_facets {
                                button {
                                    r#type: "button",
                                    id: "explorer-reset-facets-btn",
                                    class: "filter-chip mdm-reset-chip",
                                    onclick: move |_| {
                                        explorer_filter.set(CardSearchFilter::default());
                                        reset_browse_page();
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
                                disabled: !explorer_has_prev,
                                onclick: move |_| {
                                    if explorer_cur_page > 0 {
                                        nav.push(Route::Browse {
                                            q: q_for_prev_page.clone(),
                                            cat,
                                            page: explorer_cur_page - 1,
                                        });
                                    }
                                },
                                "‹ Prev"
                            }
                            span {
                                class: "pagination-info",
                                id: "explorer-page-info",
                                "data-page-current": "{explorer_cur_page + 1}",
                                "data-page-total": "{explorer_total_pages}",
                                "Page {explorer_cur_page + 1} / {explorer_total_pages}"
                            }
                            button {
                                r#type: "button",
                                id: "explorer-page-next",
                                class: "pagination-btn pagination-next",
                                "data-page-action": "next",
                                disabled: !explorer_has_next,
                                onclick: move |_| {
                                    if explorer_has_next {
                                        nav.push(Route::Browse {
                                            q: q_for_next_page.clone(),
                                            cat,
                                            page: explorer_cur_page + 1,
                                        });
                                    }
                                },
                                "Next ›"
                            }
                        }
                    }

                    // Master Duel Meta–Style Multi-Faceted Filter Panel (hidden by default until toggled)
                    if show_explorer_filters() {
                        div {
                            id: "explorer-facet-panel",
                            class: "mdm-facet-panel",
                            div { class: "mdm-facet-top-row",
                                if is_explorer_spell_trap {
                                    div { class: "mdm-facet-group",
                                        span { class: "preset-label", "Spell / Trap Subtypes:" }
                                        for &(sub_cat, label) in explorer_st_options {
                                            {
                                                let is_on = active_explorer_filter.has_sub_category(sub_cat);
                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                rsx! {
                                                    button {
                                                        key: "exp-st-primary-{label}",
                                                        r#type: "button",
                                                        class: "{cls}",
                                                        "data-filter-spelltrap": "{label}",
                                                        onclick: move |_| {
                                                            let mut f = explorer_filter.write();
                                                            f.sanitize_for_category(cat);
                                                            f.toggle_sub_category(sub_cat);
                                                            drop(f);
                                                            reset_browse_page();
                                                        },
                                                        "{label}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    div { class: "mdm-facet-group",
                                        span { class: "preset-label", "Monster / Extra Deck:" }
                                        for &(flag, label) in &[
                                            (CardType::NORMAL, "Normal"),
                                            (CardType::EFFECT, "Effect"),
                                            (CardType::RITUAL, "Ritual"),
                                            (CardType::FUSION, "Fusion"),
                                            (CardType::SYNCHRO, "Synchro"),
                                            (CardType::XYZ, "Xyz"),
                                            (CardType::PENDULUM, "Pendulum"),
                                            (CardType::LINK, "Link"),
                                            (CardType::TUNER, "Tuner"),
                                        ] {
                                            {
                                                let is_on = active_explorer_filter.card_type_mask.contains(flag);
                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                rsx! {
                                                    button {
                                                        key: "exp-ct-{label}",
                                                        r#type: "button",
                                                        class: "{cls}",
                                                        "data-filter-subtype": "{label}",
                                                        onclick: move |_| {
                                                            let mut f = explorer_filter.write();
                                                            f.sanitize_for_category(cat);
                                                            f.toggle_card_type(flag);
                                                            drop(f);
                                                            reset_browse_page();
                                                        },
                                                        "{label}"
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    div { class: "mdm-facet-group",
                                        span { class: "preset-label", "Attribute:" }
                                        for &(attr, label) in Attribute::ALL_ATTRIBUTES {
                                            {
                                                let is_on = active_explorer_filter.attribute_mask.contains(attr);
                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                rsx! {
                                                    button {
                                                        key: "exp-attr-{label}",
                                                        r#type: "button",
                                                        class: "{cls}",
                                                        "data-filter-attribute": "{label}",
                                                        onclick: move |_| {
                                                            let mut f = explorer_filter.write();
                                                            f.sanitize_for_category(cat);
                                                            f.toggle_attribute(attr);
                                                            drop(f);
                                                            reset_browse_page();
                                                        },
                                                        "{label}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            div { class: "mdm-facet-controls-row",
                                if !is_explorer_spell_trap {
                                    div { class: "mdm-facet-select-wrap",
                                        span { class: "preset-label", "Monster Type:" }
                                        select {
                                            id: "explorer-race-select",
                                            class: "mdm-facet-select",
                                            "data-filter-race-select": "true",
                                            value: "{selected_explorer_race_bits}",
                                            onchange: move |evt| {
                                                let val = evt.value().parse::<u64>().unwrap_or(0);
                                                let mut f = explorer_filter.write();
                                                f.sanitize_for_category(cat);
                                                f.race_mask = Race::from_bits_truncate(val);
                                                drop(f);
                                                reset_browse_page();
                                            },
                                            option { value: "0", "All 26 Monster Types" }
                                            for &(race, label) in Race::ALL_RACES {
                                                option {
                                                    key: "exp-race-opt-{label}",
                                                    value: "{race.bits()}",
                                                    selected: selected_explorer_race_bits == race.bits(),
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }

                                    div { class: "mdm-facet-select-wrap",
                                        span { class: "preset-label", "Lv / Rk / Link:" }
                                        select {
                                            id: "explorer-level-select",
                                            class: "mdm-facet-select",
                                            "data-filter-level-select": "true",
                                            value: "{explorer_level_val}",
                                            onchange: move |evt| {
                                                let lv_opt = evt.value().parse::<u8>().ok();
                                                let mut f = explorer_filter.write();
                                                f.sanitize_for_category(cat);
                                                f.level_rank_link = lv_opt;
                                                drop(f);
                                                reset_browse_page();
                                            },
                                            option { value: "", "Any" }
                                            for lv in 1u8..=13u8 {
                                                option {
                                                    key: "exp-lv-opt-{lv}",
                                                    value: "{lv}",
                                                    selected: active_explorer_filter.level_rank_link == Some(lv),
                                                    "Lv/Rk/Link {lv}"
                                                }
                                            }
                                        }
                                        div { class: "mdm-quick-level-pills",
                                            for lv in [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] {
                                                {
                                                    let is_on = active_explorer_filter.level_rank_link == Some(lv);
                                                    let cls = if is_on { "filter-chip mdm-lv-chip active" } else { "filter-chip mdm-lv-chip" };
                                                    rsx! {
                                                        button {
                                                            key: "exp-lv-btn-{lv}",
                                                            r#type: "button",
                                                            class: "{cls}",
                                                            "data-filter-level": "{lv}",
                                                            onclick: move |_| {
                                                                let mut f = explorer_filter.write();
                                                                f.sanitize_for_category(cat);
                                                                if f.level_rank_link == Some(lv) {
                                                                    f.level_rank_link = None;
                                                                } else {
                                                                    f.level_rank_link = Some(lv);
                                                                }
                                                                drop(f);
                                                                reset_browse_page();
                                                            },
                                                            "{lv}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                div { class: "mdm-facet-select-wrap mdm-archetype-wrap",
                                    span { class: "preset-label", "Archetype:" }
                                    input {
                                        r#type: "search",
                                        id: "explorer-archetype-input",
                                        class: "similar-search-input mdm-archetype-input",
                                        "data-filter-archetype": "true",
                                        list: "archetype-datalist",
                                        placeholder: "Archetype (e.g. Xyz Dragon, Rokket)...",
                                        value: "{explorer_arch_val}",
                                        oninput: move |evt| {
                                            let val = evt.value();
                                            let mut f = explorer_filter.write();
                                            f.sanitize_for_category(cat);
                                            f.archetype = if val.trim().is_empty() {
                                                None
                                            } else {
                                                Some(val)
                                            };
                                            drop(f);
                                            reset_browse_page();
                                        },
                                    }
                                }

                                if !is_explorer_spell_trap {
                                    button {
                                        r#type: "button",
                                        id: "explorer-more-facets-btn",
                                        class: if show_more_explorer_facets() { "filter-chip active" } else { "filter-chip" },
                                        onclick: move |_| show_more_explorer_facets.set(!show_more_explorer_facets()),
                                        if show_more_explorer_facets() {
                                            "Fewer Subtypes ▴"
                                        } else if is_explorer_monster_only {
                                            "More Monster Types & Abilities ▾"
                                        } else {
                                            "Spell/Trap & Ability Subtypes ▾"
                                        }
                                    }
                                }
                            }

                            if show_more_explorer_facets() && !is_explorer_spell_trap {
                                div { class: "mdm-facet-expanded-box",
                                    div { class: "mdm-facet-group mdm-race-pills-row",
                                        span { class: "preset-label", "Monster Types:" }
                                        for &(race, label) in Race::ALL_RACES {
                                            {
                                                let is_on = active_explorer_filter.race_mask.contains(race);
                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                rsx! {
                                                    button {
                                                        key: "exp-race-pill-{label}",
                                                        r#type: "button",
                                                        class: "{cls}",
                                                        "data-filter-race": "{label}",
                                                        onclick: move |_| {
                                                            let mut f = explorer_filter.write();
                                                            f.sanitize_for_category(cat);
                                                            f.toggle_race(race);
                                                            drop(f);
                                                            reset_browse_page();
                                                        },
                                                        "{label}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "mdm-facet-group",
                                        span { class: "preset-label", "Monster Abilities:" }
                                        for &(flag, label) in &[
                                            (CardType::FLIP, "Flip"),
                                            (CardType::SPIRIT, "Spirit"),
                                            (CardType::UNION, "Union"),
                                            (CardType::GEMINI, "Gemini"),
                                            (CardType::TOON, "Toon"),
                                        ] {
                                            {
                                                let is_on = active_explorer_filter.card_type_mask.contains(flag);
                                                let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                rsx! {
                                                    button {
                                                        key: "exp-ab-{label}",
                                                        r#type: "button",
                                                        class: "{cls}",
                                                        "data-filter-subtype": "{label}",
                                                        onclick: move |_| {
                                                            let mut f = explorer_filter.write();
                                                            f.sanitize_for_category(cat);
                                                            f.toggle_card_type(flag);
                                                            drop(f);
                                                            reset_browse_page();
                                                        },
                                                        "{label}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if !is_explorer_monster_only {
                                        div { class: "mdm-facet-group",
                                            span { class: "preset-label", "Spell / Trap Subtypes:" }
                                            for &(sub_cat, label) in explorer_st_options {
                                                {
                                                    let is_on = active_explorer_filter.has_sub_category(sub_cat);
                                                    let cls = if is_on { "filter-chip active" } else { "filter-chip" };
                                                    rsx! {
                                                        button {
                                                            key: "exp-st-{label}",
                                                            r#type: "button",
                                                            class: "{cls}",
                                                            "data-filter-spelltrap": "{label}",
                                                            onclick: move |_| {
                                                                let mut f = explorer_filter.write();
                                                                f.sanitize_for_category(cat);
                                                                f.toggle_sub_category(sub_cat);
                                                                drop(f);
                                                                reset_browse_page();
                                                            },
                                                            "{label}"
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

                    div {
                        class: "card-list mdm-card-grid",
                        id: "card-list",
                        role: "listbox",
                        "aria-label": "Yu-Gi-Oh! Card List",
                        if filtered_cards.is_empty() {
                            div { class: "card-list-empty",
                                "No cards match \"{q}\" in this category."
                            }
                        } else {
                            for card_item in filtered_cards {
                                {
                                    let cid = card_item.id;
                                    let is_selected = current_card_id == cid;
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
                                                cat,
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Outlet::<Route> {}
        }
    }
}

#[component]
fn Home(q: String, cat: CorpusCategoryFilter) -> Element {
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Corpus,
            card_id: DEFAULT_CARD_ID,
            tab: WorkspaceTab::Psct,
            sandbox_preset: None,
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn Browse(q: String, cat: CorpusCategoryFilter, page: usize) -> Element {
    let ctx = use_context::<AppContext>();
    let cid = (ctx.last_corpus_card_id)();
    let tab = (ctx.last_corpus_tab)();
    let _ = page;
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Corpus,
            card_id: cid,
            tab,
            sandbox_preset: None,
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn Card(card_id: u32, q: String, cat: CorpusCategoryFilter) -> Element {
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Corpus,
            card_id,
            tab: WorkspaceTab::Psct,
            sandbox_preset: None,
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn CardMatchesPreset(
    card_id: u32,
    preset: RequirementPresetKey,
    q: String,
    cat: CorpusCategoryFilter,
) -> Element {
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Corpus,
            card_id,
            tab: WorkspaceTab::Matches,
            sandbox_preset: None,
            req_preset: Some(preset),
            q,
            cat,
        }
    }
}

#[component]
fn CardTab(card_id: u32, tab: WorkspaceTab, q: String, cat: CorpusCategoryFilter) -> Element {
    let mode = if tab == WorkspaceTab::Studio {
        ActiveMode::Sandbox
    } else {
        ActiveMode::Corpus
    };
    rsx! {
        WorkspaceRouteContent {
            mode,
            card_id,
            tab,
            sandbox_preset: None,
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn Studio(q: String, cat: CorpusCategoryFilter) -> Element {
    let ctx = use_context::<AppContext>();
    let cid = (ctx.last_corpus_card_id)();
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Sandbox,
            card_id: cid,
            tab: WorkspaceTab::Studio,
            sandbox_preset: None,
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn StudioPreset(preset: SandboxPresetKey, q: String, cat: CorpusCategoryFilter) -> Element {
    rsx! {
        WorkspaceRouteContent {
            mode: ActiveMode::Sandbox,
            card_id: 99999999,
            tab: WorkspaceTab::Studio,
            sandbox_preset: Some(preset),
            req_preset: None,
            q,
            cat,
        }
    }
}

#[component]
fn NotFound(segments: Vec<String>) -> Element {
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
                    Link {
                        to: Route::Home {
                            q: String::new(),
                            cat: CorpusCategoryFilter::All,
                        },
                        class: "primary-btn",
                        id: "not-found-home-link",
                        "Return to Card Explorer →"
                    }
                }
            }
        }
    }
}

#[component]
fn WorkspaceRouteContent(
    mode: ActiveMode,
    card_id: u32,
    tab: WorkspaceTab,
    sandbox_preset: Option<SandboxPresetKey>,
    req_preset: Option<RequirementPresetKey>,
    q: String,
    cat: CorpusCategoryFilter,
) -> Element {
    let mut ctx = use_context::<AppContext>();
    let nav = use_navigator();
    let current_route = use_route::<Route>();
    let overlay_is_open = current_route.is_browse_open();

    // Keep last corpus card ID and tab updated for `/browse` and `/studio` return links
    if mode == ActiveMode::Corpus && card_id != 99999999 && (ctx.last_corpus_card_id)() != card_id {
        ctx.last_corpus_card_id.set(card_id);
    }
    if tab != WorkspaceTab::Studio && (ctx.last_corpus_tab)() != tab {
        ctx.last_corpus_tab.set(tab);
    }

    let idx_rc = (ctx.card_index)();
    let target_key = (mode, card_id, sandbox_preset);

    if (ctx.last_synced_target)() != target_key {
        ctx.last_synced_target.set(target_key);
        ctx.is_playing.set(false);

        if let Some(preset_key) = sandbox_preset {
            if let Some(preset_def) = SANDBOX_PRESETS.iter().find(|p| p.key == preset_key) {
                apply_sandbox_preset(
                    preset_def,
                    &idx_rc,
                    &mut ctx.editor_card,
                    &mut ctx.active_step_idx,
                    &mut ctx.active_step_range,
                    &mut ctx.active_query,
                    &mut ctx.is_playing,
                );
            }
        } else if card_id != 99999999 {
            if let Some(found) = idx_rc.get_card(card_id).cloned() {
                sync_step_signals_for_card(
                    &found,
                    &idx_rc,
                    0,
                    &mut ctx.active_step_idx,
                    &mut ctx.active_step_range,
                );
                ctx.editor_card.set(found);
            }
        } else {
            let custom = (ctx.editor_card)();
            sync_step_signals_for_card(
                &custom,
                &idx_rc,
                0,
                &mut ctx.active_step_idx,
                &mut ctx.active_step_range,
            );
        }

        ctx.last_synced_req_preset.set(req_preset);
        ctx.active_query
            .set(req_preset.map(|p| p.to_active_query()));
        ctx.last_synced_tab.set(tab);
    } else {
        // If `cards-index.bin` just finished loading for a deep-linked card ID outside the 18 starter cards
        if mode == ActiveMode::Corpus && card_id != 99999999 && (ctx.editor_card)().id != card_id {
            if let Some(found) = idx_rc.get_card(card_id).cloned() {
                sync_step_signals_for_card(
                    &found,
                    &idx_rc,
                    0,
                    &mut ctx.active_step_idx,
                    &mut ctx.active_step_range,
                );
                ctx.editor_card.set(found);
            }
        }

        if (ctx.last_synced_req_preset)() != req_preset {
            ctx.last_synced_req_preset.set(req_preset);
            ctx.active_query
                .set(req_preset.map(|p| p.to_active_query()));
        }

        if (ctx.last_synced_tab)() != tab {
            ctx.last_synced_tab.set(tab);
            if tab != WorkspaceTab::Matches {
                ctx.active_query.set(None);
            }
        }
    }

    // Memoize card compilation & 14,139-card requirement resolution
    let compiled_state = use_memo(move || {
        let current = (ctx.editor_card)();
        let idx = (ctx.card_index)();
        let doc = compile_card(&current, Some(&idx));
        let eff_count = doc
            .pendulum_blocks
            .iter()
            .chain(doc.monster_blocks.iter())
            .filter(|b| matches!(b, Block::NumberedEffect { .. }))
            .count();
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let reqs = build_resolved_requirements(&current, &doc, &idx);
        (doc, eff_count, steps, reqs)
    });

    let current_card = (ctx.editor_card)();
    let (compiled_doc, effect_count, visual_steps, resolved_requirements) = compiled_state();

    // Automated step-by-step playback loop
    let steps_for_playback = visual_steps.clone();
    let mut is_playing_sig = ctx.is_playing;
    let mut active_step_idx_sig = ctx.active_step_idx;
    let mut active_step_range_sig = ctx.active_step_range;
    use_effect(move || {
        let playing = is_playing_sig();
        let steps = steps_for_playback.clone();
        if playing && !steps.is_empty() {
            spawn(async move {
                let frames = build_conjunction_playback_frames(&steps);
                for frame in frames {
                    if !is_playing_sig() {
                        break;
                    }
                    let first = frame.indices.first().copied().unwrap_or(0);
                    let count = frame.indices.len();
                    active_step_idx_sig.set(Some(first));
                    active_step_range_sig.set((first, count));
                    sleep_ms(1200).await;
                }
                is_playing_sig.set(false);
            });
        }
    });

    // When the user clicks an inline entity pill in PsctInspectorView, CardSvgView, Hero Lore, or DuelBoardView,
    // navigate to the Related Cards (`Matches`) tab via Dioxus Router so Back returns to the previous tab.
    let mut current_nav_params = use_signal(|| (current_card.id, tab, q.clone(), cat));
    if *current_nav_params.peek() != (current_card.id, tab, q.clone(), cat) {
        current_nav_params.set((current_card.id, tab, q.clone(), cat));
    }
    let active_query_sig = ctx.active_query;
    let mut last_tab_sig = ctx.last_synced_tab;
    use_effect(move || {
        let (cur_card_id, cur_tab, cur_q, cur_cat) = current_nav_params();
        if active_query_sig().is_some()
            && cur_tab != WorkspaceTab::Matches
            && last_tab_sig() == cur_tab
        {
            last_tab_sig.set(WorkspaceTab::Matches);
            nav.push(Route::CardTab {
                card_id: cur_card_id,
                tab: WorkspaceTab::Matches,
                q: cur_q,
                cat: cur_cat,
            });
        }
    });

    let total_req_matches: usize = resolved_requirements.iter().map(|r| r.cards.len()).sum();
    let current_tab = tab;
    let show_psct_pane = current_tab == WorkspaceTab::Psct;
    let show_board_pane = current_tab == WorkspaceTab::Board;
    let show_matches_pane = current_tab == WorkspaceTab::Matches;
    let show_studio_pane = current_tab == WorkspaceTab::Studio;

    let active_art_url = resolve_card_art_url_from_ptr(current_card.id, current_card.art);
    let current_level_num = current_card.level_or_rank();
    let current_left_scale = current_card.left_scale();
    let current_right_scale = current_card.right_scale();
    let current_link_markers = LinkMarkers::from_bits_truncate(current_card.def as u32);
    let is_link_monster = current_card.card_type.contains(CardType::LINK);
    let is_pendulum_monster = current_card.card_type.is_pendulum();

    let active_frame_tag = describe_frame_tag(current_card.card_type.bits());
    let active_frame_lower = active_frame_tag.to_ascii_lowercase();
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

    // Quick Showcase Dock (Featured Cards)
    let quick_dock_cards: Vec<CardSummary> = QUICK_DOCK_IDS
        .iter()
        .filter_map(|&cid| idx_rc.get_card(cid).map(CardSummary::from))
        .collect();

    let nav_target_tab = if current_tab == WorkspaceTab::Studio {
        WorkspaceTab::Psct
    } else {
        current_tab
    };

    let active_step_preview = (ctx.active_step_idx)()
        .and_then(|idx| visual_steps.get(idx))
        .map(|st| ((ctx.active_step_idx)().unwrap_or(0) + 1, st.clone()));

    let mut editor_card_sig = ctx.editor_card;

    rsx! {
        main { class: "workspace-grid",
            // Left Stage: Organic Hero Card Showcase + Quick Showcase Dock
            aside { class: "panel panel-left hero-card-stage",
                div {
                    class: "svg-card-stage",
                    "data-frame-theme": "{active_frame_lower}",
                    div { class: "svg-card-container", id: "svg-card-container",
                        CardSvgView {
                            card: current_card.clone(),
                            document: compiled_doc.clone(),
                            visual_steps: visual_steps.clone(),
                            art_url: active_art_url,
                            active_step_idx: ctx.active_step_idx,
                            active_step_range: ctx.active_step_range,
                            active_conjunction: ctx.active_conjunction,
                            active_query: ctx.active_query,
                            is_playing: ctx.is_playing,
                            on_toggle_link_marker: move |marker: LinkMarkers| {
                                let mut card = editor_card_sig.write();
                                toggle_card_link_marker(&mut card, marker, false);
                            },
                        }
                    }
                }

                // Organic Quick Showcase Dock (Featured Cards)
                div { class: "hero-quick-dock",
                    div { class: "quick-dock-header",
                        span { class: "quick-dock-title", "Featured Cards" }
                        Link {
                            to: Route::Browse {
                                q: q.clone(),
                                cat,
                                page: 0,
                            },
                            id: "hero-browse-btn",
                            class: "quick-dock-browse-btn",
                            "All {idx_rc.cards().len()} Cards ↗"
                        }
                    }
                    div { class: "quick-dock-grid",
                        for dock_card in quick_dock_cards {
                            {
                                let dcid = dock_card.id;
                                let d_selected = mode == ActiveMode::Corpus && current_card.id == dcid;
                                let d_frame = describe_frame_tag(dock_card.card_type_bits).to_ascii_lowercase();
                                let d_url = if !overlay_is_open {
                                    resolve_card_art_url_from_ptr(dcid, dock_card.art)
                                } else {
                                    None
                                };
                                let d_data_art_url = d_url.unwrap_or_default();
                                let d_placeholder = resolve_card_placeholder_url(dcid, dock_card.card_type_bits);
                                let d_cls = if d_selected {
                                    format!("quick-dock-tile frame-border-{d_frame} active")
                                } else {
                                    format!("quick-dock-tile frame-border-{d_frame}")
                                };
                                let q_for_dock = q.clone();
                                rsx! {
                                    Link {
                                        key: "dock-{dcid}",
                                        to: Route::CardTab {
                                            card_id: dcid,
                                            tab: nav_target_tab,
                                            q: q_for_dock,
                                            cat,
                                        },
                                        class: "{d_cls}",
                                        "data-dock-card-id": "{dcid}",
                                        "data-card-id": "{dcid}",
                                        title: "{dock_card.name}",
                                        img {
                                            src: "{d_placeholder}",
                                            "data-artwork-url": "{d_data_art_url}",
                                            "data-fallback-src": "{d_placeholder}",
                                            "data-card-id": "{dcid}",
                                            alt: "{dock_card.name}",
                                            decoding: "async",
                                            width: "56",
                                            height: "56",
                                        }
                                        span { class: "quick-dock-name", "{dock_card.name}" }
                                    }
                                }
                            }
                        }
                    }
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
                                span { class: "hero-stat-pill",
                                    img {
                                        class: "ui-attribute-orb-badge",
                                        src: "{active_orb_url}",
                                        alt: "Attribute Orb",
                                        width: "20",
                                        height: "20",
                                    }
                                    if let Some((prop_name, _prop_sym, prop_icon_url)) = active_prop_badge {
                                        img {
                                            class: "ui-property-icon-badge",
                                            "data-property-icon": "{prop_name}",
                                            src: "{prop_icon_url}",
                                            alt: "{prop_name}",
                                            title: "{prop_name} Icon",
                                            width: "20",
                                            height: "20",
                                        }
                                    }
                                    span { "{active_card_subtitle}" }
                                }
                                span { class: "hero-passcode-pill", "#{current_card.id:08}" }
                            }
                        }
                        Link {
                            to: Route::Browse {
                                q: q.clone(),
                                cat,
                                page: 0,
                            },
                            class: "filter-chip",
                            "Switch Card (⊞)"
                        }
                    }
                    div {
                        class: "hero-readable-lore-box",
                        id: "hero-readable-lore-box",
                        AnnotatedTextSliceView {
                            text: current_card.desc.clone(),
                            card_index: ctx.card_index,
                            active_query: ctx.active_query,
                            card_id: current_card.id,
                            card_name: current_card.name.clone(),
                        }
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
                                tab: WorkspaceTab::Psct,
                                q: q.clone(),
                                cat,
                            },
                            id: "tab-psct",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Psct { "seg-tab-btn active" } else { "seg-tab-btn" },
                            onclick: move |_| {
                                ctx.active_query.set(None);
                            },
                            span { "Effect Breakdown" }
                            if effect_count > 0 {
                                span { class: "seg-badge", "{effect_count}" }
                            }
                        }
                        Link {
                            to: Route::CardTab {
                                card_id: current_card.id,
                                tab: WorkspaceTab::Board,
                                q: q.clone(),
                                cat,
                            },
                            id: "tab-board",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Board { "seg-tab-btn active" } else { "seg-tab-btn" },
                            onclick: move |_| {
                                ctx.active_query.set(None);
                            },
                            span { "Board Playthrough" }
                            if !visual_steps.is_empty() {
                                span { class: "seg-badge", "{visual_steps.len()}" }
                            }
                        }
                        Link {
                            to: Route::CardTab {
                                card_id: current_card.id,
                                tab: WorkspaceTab::Matches,
                                q: q.clone(),
                                cat,
                            },
                            id: "tab-matches",
                            role: "tab",
                            class: if current_tab == WorkspaceTab::Matches { "seg-tab-btn active" } else { "seg-tab-btn" },
                            span { "Related Cards" }
                            if total_req_matches > 0 {
                                span { class: "seg-badge", "{total_req_matches}" }
                            }
                        }
                        if current_tab == WorkspaceTab::Studio || current_card.id == 99999999 {
                            Link {
                                to: Route::Studio {
                                    q: q.clone(),
                                    cat,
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

                    // Pane 1: Effect Breakdown
                    div {
                        class: if show_psct_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        PsctInspectorView {
                            card: current_card.clone(),
                            document: compiled_doc,
                            visual_steps: visual_steps.clone(),
                            active_step_idx: ctx.active_step_idx,
                            active_step_range: ctx.active_step_range,
                            active_conjunction: ctx.active_conjunction,
                            active_query: ctx.active_query,
                            is_playing: ctx.is_playing,
                        }

                        // Step-by-Step Quick Bar inside Effect Breakdown
                        if current_tab == WorkspaceTab::Psct && !visual_steps.is_empty() {
                            div { class: "compact-step-strip",
                                div { class: "compact-step-info",
                                    if let Some((num, st)) = &active_step_preview {
                                        span { class: "compact-step-pill",
                                            "{format_friendly_step_title(*num, st)}"
                                        }
                                        span { class: "compact-step-desc",
                                            AnnotatedTextSliceView {
                                                text: st.subject_label.clone(),
                                                card_index: ctx.card_index,
                                                active_query: ctx.active_query,
                                            }
                                        }
                                    }
                                }
                                div { class: "compact-step-actions",
                                    Link {
                                        to: Route::CardTab {
                                            card_id: current_card.id,
                                            tab: WorkspaceTab::Board,
                                            q: q.clone(),
                                            cat,
                                        },
                                        class: "filter-chip",
                                        "Board Playthrough ↗"
                                    }
                                    if total_req_matches > 0 {
                                        Link {
                                            to: Route::CardTab {
                                                card_id: current_card.id,
                                                tab: WorkspaceTab::Matches,
                                                q: q.clone(),
                                                cat,
                                            },
                                            class: "filter-chip",
                                            "Related Cards ↗"
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Pane 2: Step-by-Step Board Playthrough
                    div {
                        class: if show_board_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        DuelBoardView {
                            visual_steps: visual_steps.clone(),
                            active_step_idx: ctx.active_step_idx,
                            active_step_range: ctx.active_step_range,
                            active_query: ctx.active_query,
                            is_playing: ctx.is_playing,
                            card_index: Some(ctx.card_index),
                            div {}
                        }
                    }

                    // Pane 3: Related & Searchable Cards
                    div {
                        class: if show_matches_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                        RequirementDrawerView {
                            current_card_id: current_card.id,
                            card_index: ctx.card_index,
                            card_requirements: resolved_requirements,
                            active_query: ctx.active_query,
                            search_query: q.clone(),
                            category_filter: cat,
                            is_visible: show_matches_pane && !overlay_is_open,
                        }
                    }

                    // Pane 4: Custom Card Builder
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
                                                    cat,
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
                                        let idx_in = (ctx.card_index)();
                                        let mut updated = (ctx.editor_card)();
                                        updated.id = 99999999;
                                        updated.art = None;
                                        updated.desc = new_desc;
                                        let cur = (ctx.active_step_idx)().unwrap_or(0);
                                        sync_step_signals_for_card(
                                            &updated,
                                            &idx_in,
                                            cur,
                                            &mut ctx.active_step_idx,
                                            &mut ctx.active_step_range,
                                        );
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
                                        value: "{current_card.name}",
                                        oninput: move |evt| {
                                            let mut card = ctx.editor_card.write();
                                            card.id = 99999999;
                                            card.art = None;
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
                                                card.id = 99999999;
                                                card.art = None;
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
                                                card.id = 99999999;
                                                card.art = None;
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
                                                card.id = 99999999;
                                                card.art = None;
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
                                        id: "custom-card-level",
                                        min: "0",
                                        max: "13",
                                        value: "{current_level_num}",
                                        oninput: move |evt| {
                                            if let Ok(lv) = evt.value().parse::<u8>() {
                                                let clamped = lv.min(13) as u32;
                                                let mut card = ctx.editor_card.write();
                                                card.id = 99999999;
                                                card.art = None;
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
                                        id: "custom-card-atk",
                                        step: "100",
                                        value: "{current_card.atk}",
                                        oninput: move |evt| {
                                            if let Ok(val) = evt.value().parse::<i32>() {
                                                let mut card = ctx.editor_card.write();
                                                card.id = 99999999;
                                                card.art = None;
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
                                        id: "custom-card-def",
                                        step: "100",
                                        value: "{current_card.def}",
                                        oninput: move |evt| {
                                            if let Ok(val) = evt.value().parse::<i32>() {
                                                let mut card = ctx.editor_card.write();
                                                card.id = 99999999;
                                                card.art = None;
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
                                            id: "custom-card-left-scale",
                                            min: "0",
                                            max: "13",
                                            disabled: !is_pendulum_monster,
                                            value: "{current_left_scale}",
                                            oninput: move |evt| {
                                                if let Ok(ls) = evt.value().parse::<u8>() {
                                                    let clamped = (ls.min(13) as u32) << 24;
                                                    let mut card = ctx.editor_card.write();
                                                    card.id = 99999999;
                                                    card.art = None;
                                                    card.level = (card.level & 0x00FF_FFFF) | clamped;
                                                }
                                            },
                                        }
                                        input {
                                            r#type: "number",
                                            id: "custom-card-right-scale",
                                            min: "0",
                                            max: "13",
                                            disabled: !is_pendulum_monster,
                                            value: "{current_right_scale}",
                                            oninput: move |evt| {
                                                if let Ok(rs) = evt.value().parse::<u8>() {
                                                    let clamped = (rs.min(13) as u32) << 16;
                                                    let mut card = ctx.editor_card.write();
                                                    card.id = 99999999;
                                                    card.art = None;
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
                                                    card.id = 99999999;
                                                    card.art = None;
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
                                        tab: WorkspaceTab::Psct,
                                        q: q.clone(),
                                        cat,
                                    },
                                    class: "primary-btn",
                                    id: "compile-custom-btn",
                                    onclick: move |_| {
                                        ctx.is_playing.set(false);
                                        let idx_btn = (ctx.card_index)();
                                        let c = (ctx.editor_card)();
                                        sync_step_signals_for_card(
                                            &c,
                                            &idx_btn,
                                            0,
                                            &mut ctx.active_step_idx,
                                            &mut ctx.active_step_range,
                                        );
                                    },
                                    "View Effect Breakdown →"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn is_browser_currently_on_browse_path() -> bool {
    web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .map(|p| p == "/browse")
        .unwrap_or(false)
}

fn sync_step_signals_for_card(
    card: &CardData,
    index: &CardIndex,
    preferred_start: usize,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
) {
    let doc = compile_card(card, Some(index));
    let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
    if steps.is_empty() {
        active_step_idx.set(None);
        active_step_range.set((0, 0));
    } else {
        let clamped = if preferred_start >= steps.len() {
            0
        } else {
            preferred_start
        };
        let init_r = resolve_highlighted_step_range(&steps, clamped, 1);
        active_step_idx.set(Some(init_r.0));
        active_step_range.set(init_r);
    }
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

fn apply_sandbox_preset(
    preset: &SandboxPreset,
    index: &CardIndex,
    editor_card: &mut Signal<CardData>,
    active_step_idx: &mut Signal<Option<usize>>,
    active_step_range: &mut Signal<(usize, usize)>,
    active_query: &mut Signal<Option<ActiveRequirementQuery>>,
    is_playing: &mut Signal<bool>,
) {
    is_playing.set(false);
    let synthetic = CardData {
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
    };
    sync_step_signals_for_card(&synthetic, index, 0, active_step_idx, active_step_range);
    active_query.set(None);
    editor_card.set(synthetic);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_routable_display_and_from_str_roundtrip_all_variants_and_queries() {
        let cases = vec![
            (
                Route::Home {
                    q: String::new(),
                    cat: CorpusCategoryFilter::All,
                },
                "/?q=&cat=all",
            ),
            (
                Route::Home {
                    q: "dark magician".to_string(),
                    cat: CorpusCategoryFilter::Monster,
                },
                "/?q=dark%20magician&cat=monster",
            ),
            (
                Route::Browse {
                    q: "labrynth".to_string(),
                    cat: CorpusCategoryFilter::Trap,
                    page: 2,
                },
                "/browse?q=labrynth&cat=trap&page=2",
            ),
            (
                Route::Card {
                    card_id: 92714517,
                    q: String::new(),
                    cat: CorpusCategoryFilter::All,
                },
                "/card/92714517?q=&cat=all",
            ),
            (
                Route::CardTab {
                    card_id: 24224830,
                    tab: WorkspaceTab::Board,
                    q: "called by".to_string(),
                    cat: CorpusCategoryFilter::Spell,
                },
                "/card/24224830/board?q=called%20by&cat=spell",
            ),
            (
                Route::CardTab {
                    card_id: 84013237,
                    tab: WorkspaceTab::Matches,
                    q: String::new(),
                    cat: CorpusCategoryFilter::ExtraDeck,
                },
                "/card/84013237/matches?q=&cat=extradeck",
            ),
            (
                Route::CardMatchesPreset {
                    card_id: 46986414,
                    preset: RequirementPresetKey::RodSpellTrap,
                    q: String::new(),
                    cat: CorpusCategoryFilter::Spell,
                },
                "/card/46986414/matches/rod-spell-trap?q=&cat=spell",
            ),
            (
                Route::Studio {
                    q: String::new(),
                    cat: CorpusCategoryFilter::Pendulum,
                },
                "/studio?q=&cat=pendulum",
            ),
            (
                Route::StudioPreset {
                    preset: SandboxPresetKey::Conjunctions,
                    q: "timing".to_string(),
                    cat: CorpusCategoryFilter::Spell,
                },
                "/studio/conjunctions?q=timing&cat=spell",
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
            Route::Home {
                q: String::new(),
                cat: CorpusCategoryFilter::All,
            }
        );
        assert_eq!(
            Route::from_str("/browse").unwrap(),
            Route::Browse {
                q: String::new(),
                cat: CorpusCategoryFilter::All,
                page: 0,
            }
        );
        assert_eq!(
            Route::from_str("/card/92714517").unwrap(),
            Route::Card {
                card_id: 92714517,
                q: String::new(),
                cat: CorpusCategoryFilter::All,
            }
        );
        assert_eq!(
            Route::from_str("/card/24224830/board").unwrap(),
            Route::CardTab {
                card_id: 24224830,
                tab: WorkspaceTab::Board,
                q: String::new(),
                cat: CorpusCategoryFilter::All,
            }
        );
        assert_eq!(
            Route::from_str("/card/46986414/matches/mentions-dm").unwrap(),
            Route::CardMatchesPreset {
                card_id: 46986414,
                preset: RequirementPresetKey::MentionsDm,
                q: String::new(),
                cat: CorpusCategoryFilter::All,
            }
        );
        assert_eq!(
            Route::from_str("/studio").unwrap(),
            Route::Studio {
                q: String::new(),
                cat: CorpusCategoryFilter::All,
            }
        );
        assert_eq!(
            Route::from_str("/studio/pendulum").unwrap(),
            Route::StudioPreset {
                preset: SandboxPresetKey::Pendulum,
                q: String::new(),
                cat: CorpusCategoryFilter::All,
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
    fn route_helper_methods_preserve_context_when_switching_filters() {
        let r = Route::CardTab {
            card_id: 29301450,
            tab: WorkspaceTab::Psct,
            q: "little knight".to_string(),
            cat: CorpusCategoryFilter::All,
        };
        let updated = r.with_category(CorpusCategoryFilter::ExtraDeck);
        assert_eq!(
            updated,
            Route::CardTab {
                card_id: 29301450,
                tab: WorkspaceTab::Psct,
                q: "little knight".to_string(),
                cat: CorpusCategoryFilter::ExtraDeck,
            }
        );
        assert_eq!(updated.active_card_id(DEFAULT_CARD_ID), 29301450);
        assert_eq!(updated.active_tab(WorkspaceTab::Board), WorkspaceTab::Psct);
        assert_eq!(updated.search_query(), "little knight");
        assert_eq!(updated.category_filter(), CorpusCategoryFilter::ExtraDeck);
    }
}
