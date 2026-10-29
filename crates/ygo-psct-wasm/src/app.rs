use crate::bridge::{fetch_index_from_browser_cache, sleep_ms};
use crate::components::card_svg::CardSvgView;
use crate::components::card_tile::{CardTileVariant, CardTileView};
use crate::components::duel_board::{format_friendly_step_title, DuelBoardView};
use crate::components::psct_inspector::PsctInspectorView;
use crate::components::requirement_drawer::RequirementDrawerView;
use crate::components::{
    describe_frame_tag, format_card_subtitle, resolve_card_art_url_from_ptr,
    resolve_card_placeholder_url, resolve_highlighted_step_range, resolve_ui_orb_asset_url,
    resolve_ui_property_badge, ActiveRequirementQuery,
};
use crate::{build_resolved_requirements, CardSummary};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::rate_limiter::{paginate_items, EXPLORER_MODAL_PAGE_SIZE};
use ygo_psct_core::types::{
    Attribute, Block, CardData, CardType, ConjunctionKind, LinkMarkers, Race,
};
use ygo_psct_core::visualizer::{build_conjunction_playback_frames, VisualStep};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorpusCategoryFilter {
    All,
    Monster,
    Spell,
    Trap,
    ExtraDeck,
    Pendulum,
}

impl CorpusCategoryFilter {
    pub fn matches(self, bits: u32) -> bool {
        let ct = CardType::from_bits_truncate(bits);
        match self {
            CorpusCategoryFilter::All => true,
            CorpusCategoryFilter::Monster => ct.is_monster(),
            CorpusCategoryFilter::Spell => ct.is_spell(),
            CorpusCategoryFilter::Trap => ct.is_trap(),
            CorpusCategoryFilter::ExtraDeck => ct.is_extra_deck(),
            CorpusCategoryFilter::Pendulum => ct.is_pendulum(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveMode {
    Corpus,
    Sandbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTab {
    Psct,
    Board,
    Matches,
    Studio,
}

struct SandboxPreset {
    key: &'static str,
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
        key: "punctuation",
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
        key: "conjunctions",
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
        key: "pendulum",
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
        key: "modals",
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
        key: "link",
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
    (Race::SPELLCASTER.bits(), "Spellcaster"),
    (Race::DRAGON.bits(), "Dragon"),
    (Race::WARRIOR.bits(), "Warrior"),
    (Race::MACHINE.bits(), "Machine"),
    (Race::CYBERSE.bits(), "Cyberse"),
    (Race::FIEND.bits(), "Fiend"),
    (Race::FAIRY.bits(), "Fairy"),
    (Race::ZOMBIE.bits(), "Zombie"),
    (Race::WINGEDBEAST.bits(), "Winged Beast"),
    (Race::BEASTWARRIOR.bits(), "Beast-Warrior"),
    (Race::THUNDER.bits(), "Thunder"),
    (Race::PSYCHIC.bits(), "Psychic"),
    (Race::WYRM.bits(), "Wyrm"),
    (Race::ILLUSION.bits(), "Illusion"),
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

#[component]
pub fn App() -> Element {
    let initial_index = Rc::new(CardIndex::builtin_demo_index());
    let default_card = initial_index
        .get_card(92714517)
        .cloned()
        .unwrap_or_else(|| initial_index.cards()[0].clone());

    let mut card_index = use_signal(|| initial_index);
    let mut active_mode = use_signal(|| ActiveMode::Corpus);
    let mut workspace_tab = use_signal(|| WorkspaceTab::Psct);
    let mut search_query = use_signal(String::new);
    let mut category_filter = use_signal(|| CorpusCategoryFilter::All);
    let mut search_overlay_open = use_signal(|| false);
    let mut explorer_page = use_signal(|| 0usize);
    let mut selected_card_id = use_signal(|| default_card.id);
    let mut editor_card = use_signal(|| default_card);

    // Cross-panel reactive signals
    let mut active_step_idx = use_signal(|| Some(0usize));
    let mut active_step_range = use_signal(|| (0usize, 1usize));
    let active_conjunction = use_signal(|| None::<ConjunctionKind>);
    let mut active_query = use_signal(|| None::<ActiveRequirementQuery>);
    let mut is_playing = use_signal(|| false);

    // 1. On mount: load `cards-index.bin` from IndexedDB / network without blocking main-thread artwork loops
    use_effect(move || {
        spawn(async move {
            if let Some(payload) = fetch_index_from_browser_cache().await {
                if let Some(bytes) = payload.bytes {
                    if let Ok(loaded) = CardIndex::from_bincode_bytes(&bytes) {
                        let current_id = selected_card_id();
                        if let Some(updated_card) = loaded.get_card(current_id).cloned() {
                            if active_mode() == ActiveMode::Corpus
                                && *editor_card.peek() != updated_card
                            {
                                editor_card.set(updated_card);
                            }
                        }
                        card_index.set(Rc::new(loaded));
                    }
                }
            }
        });
    });

    // 2. Memoize card compilation & 14,139-card requirement resolution so UI interactions
    //    (step playback, tab switches, search typing, overlay open/close) never re-run PSCT compilation
    let compiled_state = use_memo(move || {
        let current = editor_card();
        let idx = card_index();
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

    let current_card = editor_card();
    let idx_rc = card_index();
    let (compiled_doc, effect_count, visual_steps, resolved_requirements) = compiled_state();

    // 3. Automated step-by-step playback loop
    let steps_for_playback = visual_steps.clone();
    use_effect(move || {
        let playing = is_playing();
        let steps = steps_for_playback.clone();
        if playing && !steps.is_empty() {
            spawn(async move {
                let frames = build_conjunction_playback_frames(&steps);
                for frame in frames {
                    if !is_playing() {
                        break;
                    }
                    let first = frame.indices.first().copied().unwrap_or(0);
                    let count = frame.indices.len();
                    active_step_idx.set(Some(first));
                    active_step_range.set((first, count));
                    sleep_ms(1200).await;
                }
                is_playing.set(false);
            });
        }
    });

    // 3b. Automatically switch to Related Cards tab when the user clicks an entity pill to inspect matching cards
    use_effect(move || {
        if active_query().is_some() {
            workspace_tab.set(WorkspaceTab::Matches);
        }
    });

    // Helper closure to select a card by ID from the database
    let mut select_corpus_card = move |card_id: u32| {
        let idx_for_select = card_index();
        if let Some(found) = idx_for_select.get_card(card_id).cloned() {
            is_playing.set(false);
            active_mode.set(ActiveMode::Corpus);
            selected_card_id.set(card_id);
            sync_step_signals_for_card(
                &found,
                &idx_for_select,
                0,
                &mut active_step_idx,
                &mut active_step_range,
            );
            active_query.set(None);
            editor_card.set(found);
        }
    };

    // Memoize card search & category filtering so it only runs when search_query, category_filter, or card_index changes
    let filtered_state = use_memo(move || {
        let idx = card_index();
        let q_lower = search_query().trim().to_ascii_lowercase();
        let cat = category_filter();
        let mut total_count = 0usize;
        let cards: Vec<CardSummary> = if q_lower.is_empty() {
            let iter = idx
                .cards()
                .iter()
                .filter(|c| cat.matches(c.card_type.bits()));
            let mut top = Vec::with_capacity(1200);
            for c in iter {
                total_count += 1;
                if top.len() < 1200 {
                    top.push(CardSummary::from(c));
                }
            }
            top
        } else {
            let mut name_hits = Vec::new();
            let mut desc_hits = Vec::new();
            for c in idx.cards() {
                if !cat.matches(c.card_type.bits()) {
                    continue;
                }
                if c.name.to_ascii_lowercase().contains(&q_lower) {
                    total_count += 1;
                    if name_hits.len() < 1200 {
                        name_hits.push(CardSummary::from(c));
                    }
                } else if c.desc.to_ascii_lowercase().contains(&q_lower) {
                    total_count += 1;
                    if name_hits.len() + desc_hits.len() < 1200 {
                        desc_hits.push(CardSummary::from(c));
                    }
                }
            }
            name_hits.extend(desc_hits);
            name_hits.truncate(1200);
            name_hits
        };
        (cards, total_count)
    });
    let (all_filtered_cards, total_filtered_count) = filtered_state();
    let explorer_page_slice = paginate_items(
        &all_filtered_cards,
        explorer_page(),
        EXPLORER_MODAL_PAGE_SIZE,
    );
    let filtered_cards = explorer_page_slice.items.clone();
    let explorer_cur_page = explorer_page_slice.page;
    let explorer_total_pages = explorer_page_slice.total_pages;
    let explorer_has_prev = explorer_page_slice.has_prev;
    let explorer_has_next = explorer_page_slice.has_next;
    let explorer_start_idx = explorer_page_slice.display_start;
    let explorer_end_idx = explorer_page_slice.display_end;

    let total_req_matches: usize = resolved_requirements.iter().map(|r| r.cards.len()).sum();
    let current_tab = workspace_tab();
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
    let quick_dock_ids: &[u32] = &[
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
    let quick_dock_cards: Vec<CardSummary> = quick_dock_ids
        .iter()
        .filter_map(|&cid| idx_rc.get_card(cid).map(CardSummary::from))
        .collect();
    let overlay_is_open = search_overlay_open();

    let active_step_preview = active_step_idx()
        .and_then(|idx| visual_steps.get(idx))
        .map(|st| (active_step_idx().unwrap_or(0) + 1, st.clone()));

    rsx! {
        div { class: "dioxus-app-shell",
            // Clean Header Bar with Master Duel Meta–Inspired Search Overlay Trigger
            header { class: "topbar",
                div { class: "brand",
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
                            placeholder: "Search {idx_rc.cards().len()} cards by name or effect text (click to open Card Explorer)...",
                            autocomplete: "off",
                            value: "{search_query}",
                            onfocus: move |_| search_overlay_open.set(true),
                            onclick: move |_| search_overlay_open.set(true),
                            oninput: move |evt| {
                                search_query.set(evt.value());
                                explorer_page.set(0);
                                search_overlay_open.set(true);
                            },
                        }
                    }
                    div {
                        class: "corpus-filter-bar",
                        role: "group",
                        "aria-label": "Filter by Card Type",
                        for (filter_val , filter_code , filter_label) in [
                            (CorpusCategoryFilter::All, "ALL", "All"),
                            (CorpusCategoryFilter::Monster, "MONSTER", "Monsters"),
                            (CorpusCategoryFilter::Spell, "SPELL", "Spells"),
                            (CorpusCategoryFilter::Trap, "TRAP", "Traps"),
                            (CorpusCategoryFilter::ExtraDeck, "EXTRADEK", "Extra Deck"),
                            (CorpusCategoryFilter::Pendulum, "PENDULUM", "Pendulum"),
                        ] {
                            button {
                                key: "cat-{filter_code}",
                                r#type: "button",
                                class: if category_filter() == filter_val { "filter-chip active" } else { "filter-chip" },
                                "data-corpus-filter": "{filter_code}",
                                onclick: move |_| {
                                    category_filter.set(filter_val);
                                    explorer_page.set(0);
                                    search_overlay_open.set(true);
                                },
                                "{filter_label}"
                            }
                        }
                    }
                }

                div { class: "topbar-actions",
                    button {
                        class: if search_overlay_open() { "tab-btn browse-overlay-btn active" } else { "tab-btn browse-overlay-btn" },
                        id: "open-browser-btn",
                        r#type: "button",
                        onclick: move |_| search_overlay_open.set(!search_overlay_open()),
                        "⊞ Browse Cards"
                    }
                    button {
                        class: if current_tab == WorkspaceTab::Studio { "tab-btn studio-toggle-btn active" } else { "tab-btn studio-toggle-btn" },
                        id: "toggle-studio-btn",
                        r#type: "button",
                        onclick: move |_| {
                            if workspace_tab() == WorkspaceTab::Studio {
                                active_mode.set(ActiveMode::Corpus);
                                workspace_tab.set(WorkspaceTab::Psct);
                                let cid = selected_card_id();
                                if let Some(c) = card_index().get_card(cid).cloned() {
                                    editor_card.set(c);
                                }
                            } else {
                                workspace_tab.set(WorkspaceTab::Studio);
                            }
                        },
                        "Custom Card"
                    }
                }
            }

            // Master Duel Meta–Inspired Card Explorer Overlay Modal
            div {
                id: "search-overlay-modal",
                class: if search_overlay_open() { "search-overlay-backdrop open" } else { "search-overlay-backdrop" },
                onclick: move |_| search_overlay_open.set(false),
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
                            if !search_query().is_empty() {
                                button {
                                    r#type: "button",
                                    class: "filter-chip",
                                    onclick: move |_| {
                                        search_query.set(String::new());
                                        explorer_page.set(0);
                                    },
                                    "Clear Search"
                                }
                            }
                            button {
                                r#type: "button",
                                id: "close-search-overlay-btn",
                                class: "overlay-close-btn",
                                onclick: move |_| search_overlay_open.set(false),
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
                                placeholder: "Filter cards by name or effect text...",
                                value: "{search_query}",
                                oninput: move |evt| {
                                    search_query.set(evt.value());
                                    explorer_page.set(0);
                                },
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
                                        explorer_page.set(explorer_cur_page - 1);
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
                                        explorer_page.set(explorer_cur_page + 1);
                                    }
                                },
                                "Next ›"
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
                                "No cards match \"{search_query}\" in this category."
                            }
                        } else {
                            for card_item in filtered_cards {
                                {
                                    let cid = card_item.id;
                                    let is_selected = active_mode() == ActiveMode::Corpus && selected_card_id() == cid;
                                    rsx! {
                                        CardTileView {
                                            key: "card-item-{cid}",
                                            card: card_item,
                                            variant: CardTileVariant::CorpusList { is_selected },
                                            load_artwork: search_overlay_open(),
                                            on_select: move |id| {
                                                select_corpus_card(id);
                                                search_overlay_open.set(false);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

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
                                active_step_idx,
                                active_step_range,
                                active_conjunction,
                                active_query,
                                is_playing,
                                on_toggle_link_marker: move |marker: LinkMarkers| {
                                    let mut card = editor_card.write();
                                    toggle_card_link_marker(&mut card, marker, false);
                                },
                            }
                        }
                    }

                    // Organic Quick Showcase Dock (Featured Cards)
                    div { class: "hero-quick-dock",
                        div { class: "quick-dock-header",
                            span { class: "quick-dock-title", "Featured Cards" }
                            button {
                                r#type: "button",
                                id: "hero-browse-btn",
                                class: "quick-dock-browse-btn",
                                onclick: move |_| search_overlay_open.set(true),
                                "All {idx_rc.cards().len()} Cards ↗"
                            }
                        }
                        div { class: "quick-dock-grid",
                            for dock_card in quick_dock_cards {
                                {
                                    let dcid = dock_card.id;
                                    let d_selected = active_mode() == ActiveMode::Corpus && selected_card_id() == dcid;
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
                                    rsx! {
                                        button {
                                            key: "dock-{dcid}",
                                            r#type: "button",
                                            class: "{d_cls}",
                                            "data-dock-card-id": "{dcid}",
                                            title: "{dock_card.name}",
                                            onclick: move |_| select_corpus_card(dcid),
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
                    // Hero Card Identity & Large Readable Card Text Panel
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
                            button {
                                r#type: "button",
                                class: "filter-chip",
                                onclick: move |_| search_overlay_open.set(true),
                                "Switch Card (⊞)"
                            }
                        }
                        div {
                            class: "hero-readable-lore-box",
                            id: "hero-readable-lore-box",
                            "{current_card.desc}"
                        }
                    }

                    nav {
                        class: "workspace-seg-bar",
                        role: "tablist",
                        "aria-label": "Card Guide Tabs",
                        div { class: "seg-tabs-group",
                            button {
                                r#type: "button",
                                id: "tab-psct",
                                role: "tab",
                                class: if current_tab == WorkspaceTab::Psct { "seg-tab-btn active" } else { "seg-tab-btn" },
                                onclick: move |_| {
                                    active_query.set(None);
                                    workspace_tab.set(WorkspaceTab::Psct);
                                },
                                span { "Effect Breakdown" }
                                if effect_count > 0 {
                                    span { class: "seg-badge", "{effect_count}" }
                                }
                            }
                            button {
                                r#type: "button",
                                id: "tab-board",
                                role: "tab",
                                class: if current_tab == WorkspaceTab::Board { "seg-tab-btn active" } else { "seg-tab-btn" },
                                onclick: move |_| {
                                    active_query.set(None);
                                    workspace_tab.set(WorkspaceTab::Board);
                                },
                                span { "Board Playthrough" }
                                if !visual_steps.is_empty() {
                                    span { class: "seg-badge", "{visual_steps.len()}" }
                                }
                            }
                            button {
                                r#type: "button",
                                id: "tab-matches",
                                role: "tab",
                                class: if current_tab == WorkspaceTab::Matches { "seg-tab-btn active" } else { "seg-tab-btn" },
                                onclick: move |_| workspace_tab.set(WorkspaceTab::Matches),
                                span { "Related Cards" }
                                if total_req_matches > 0 {
                                    span { class: "seg-badge", "{total_req_matches}" }
                                }
                            }
                            if current_tab == WorkspaceTab::Studio {
                                button {
                                    r#type: "button",
                                    id: "tab-custom",
                                    role: "tab",
                                    class: "seg-tab-btn active",
                                    onclick: move |_| workspace_tab.set(WorkspaceTab::Studio),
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
                                active_step_idx,
                                active_step_range,
                                active_conjunction,
                                active_query,
                                is_playing,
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
                                                "{st.subject_label}"
                                            }
                                        }
                                    }
                                    div { class: "compact-step-actions",
                                        button {
                                            r#type: "button",
                                            class: "filter-chip",
                                            onclick: move |_| {
                                                workspace_tab.set(WorkspaceTab::Board);
                                            },
                                            "Board Playthrough ↗"
                                        }
                                        if total_req_matches > 0 {
                                            button {
                                                r#type: "button",
                                                class: "filter-chip",
                                                onclick: move |_| {
                                                    workspace_tab.set(WorkspaceTab::Matches);
                                                },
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
                                active_step_idx,
                                active_step_range,
                                active_query,
                                is_playing,
                                div {}
                            }
                        }

                        // Pane 3: Related & Searchable Cards
                        div {
                            class: if show_matches_pane { "workspace-pane" } else { "workspace-pane workspace-pane-hidden" },
                            RequirementDrawerView {
                                current_card_id: current_card.id,
                                card_index,
                                card_requirements: resolved_requirements,
                                active_query,
                                is_visible: show_matches_pane && !overlay_is_open,
                                on_select_card: select_corpus_card,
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
                                        button {
                                            key: "preset-{preset.key}",
                                            r#type: "button",
                                            class: "filter-chip",
                                            "data-sandbox-preset": "{preset.key}",
                                            onclick: move |_| {
                                                active_mode.set(ActiveMode::Sandbox);
                                                let idx_p = card_index();
                                                apply_sandbox_preset(
                                                    preset,
                                                    &idx_p,
                                                    &mut editor_card,
                                                    &mut active_step_idx,
                                                    &mut active_step_range,
                                                    &mut active_query,
                                                    &mut is_playing,
                                                );
                                            },
                                            "{preset.label}"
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
                                            let idx_in = card_index();
                                            let mut updated = editor_card();
                                            updated.desc = new_desc;
                                            let cur = active_step_idx().unwrap_or(0);
                                            sync_step_signals_for_card(
                                                &updated,
                                                &idx_in,
                                                cur,
                                                &mut active_step_idx,
                                                &mut active_step_range,
                                            );
                                            editor_card.set(updated);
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
                                                editor_card.write().name = evt.value();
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
                                                    let mut card = editor_card.write();
                                                    card.card_type = CardType::from_bits_truncate(bits);
                                                    if card.card_type.is_pendulum() && card.left_scale() == 0 {
                                                        let lv = card.level_or_rank().max(1);
                                                        card.level = (8 << 24) | (8 << 16) | (lv as u32);
                                                    }
                                                }
                                            },
                                            for &(bits , label) in FRAME_OPTIONS {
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
                                                    editor_card.write().attribute = Attribute::from_bits_truncate(bits);
                                                }
                                            },
                                            for &(bits , label) in ATTRIBUTE_OPTIONS {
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
                                                    editor_card.write().race = Race::from_bits_truncate(bits);
                                                }
                                            },
                                            for &(bits , label) in RACE_OPTIONS {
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
                                                    let mut card = editor_card.write();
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
                                                    editor_card.write().atk = val;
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
                                                    editor_card.write().def = val;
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
                                                        let mut card = editor_card.write();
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
                                                        let mut card = editor_card.write();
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
                                    for &(marker , sym , title_str) in LINK_MARKER_BUTTONS {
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
                                                        let mut card = editor_card.write();
                                                        toggle_card_link_marker(&mut card, marker, true);
                                                    },
                                                    "{sym}"
                                                }
                                            }
                                        }
                                    }
                                }

                                div { class: "studio-footer-actions",
                                    button {
                                        class: "primary-btn",
                                        id: "compile-custom-btn",
                                        r#type: "button",
                                        onclick: move |_| {
                                            is_playing.set(false);
                                            let idx_btn = card_index();
                                            let c = editor_card();
                                            sync_step_signals_for_card(
                                                &c,
                                                &idx_btn,
                                                0,
                                                &mut active_step_idx,
                                                &mut active_step_range,
                                            );
                                            workspace_tab.set(WorkspaceTab::Psct);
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
