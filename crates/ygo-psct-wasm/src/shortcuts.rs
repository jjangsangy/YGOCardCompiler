//! Single source of truth for keyboard shortcuts across YGOCardCompiler:
//! - Declarative shortcut registry powering the `?` Shortcuts Modal
//! - Pure Rust shortcut dispatch & precedence resolution (zero allocations)
//! - Pure 2D clamped grid-navigation index math for Card Browser & Expanded Section Modal

use crate::app::{Route, WorkspaceTab};

/// Modifier bitmask flags passed across the JS/WASM boundary (`storage-cache.ts` <-> `app.rs`).
pub const MOD_CTRL: u32 = 1 << 0;
pub const MOD_META: u32 = 1 << 1;
pub const MOD_ALT: u32 = 1 << 2;
pub const MOD_SHIFT: u32 = 1 << 3;

/// Live DOM context bitmask flags passed across the JS/WASM boundary.
pub const DOM_FLAG_ACTIVE_EDITABLE: u32 = 1 << 0;
pub const DOM_FLAG_IN_MODAL_SEARCH: u32 = 1 << 1;
pub const DOM_FLAG_IS_CARD_TILE: u32 = 1 << 2;
pub const DOM_FLAG_EXPANDED_SECTION_OPEN: u32 = 1 << 3;
pub const DOM_FLAG_HOVER_PREVIEW_VISIBLE: u32 = 1 << 4;
pub const DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL: u32 = 1 << 5;

/// Context groups displayed inside the Keyboard Shortcuts modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutContext {
    Global,
    CardBrowser,
    CardWorkspace,
    BoardPlaythrough,
    CustomCardStudio,
}

impl ShortcutContext {
    pub const ALL: &'static [Self] = &[
        Self::Global,
        Self::CardBrowser,
        Self::CardWorkspace,
        Self::BoardPlaythrough,
        Self::CustomCardStudio,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::CardBrowser => "Card Browser & Full View",
            Self::CardWorkspace => "Card Workspace",
            Self::BoardPlaythrough => "Board Playthrough",
            Self::CustomCardStudio => "Custom Card Studio",
        }
    }

    pub const fn subtitle(self) -> Option<&'static str> {
        match self {
            Self::CardBrowser => {
                Some("Start typing while focused on a card tile to jump back to search.")
            }
            _ => None,
        }
    }

    pub const fn id_slug(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::CardBrowser => "card-browser",
            Self::CardWorkspace => "card-workspace",
            Self::BoardPlaythrough => "board-playthrough",
            Self::CustomCardStudio => "custom-card-studio",
        }
    }
}

/// Stable identifier for every documented keyboard shortcut entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutActionId {
    GlobalSearch,
    GlobalToggleShortcuts,
    GlobalDismiss,
    ModalFlushSearch,
    ModalEnterGrid,
    ModalGridNavigate,
    ModalOpenCard,
    ModalPageTurn,
    ModalPageFirstLast,
    ModalFocusSearch,
    ModalClose,
    WorkspaceTabMatches,
    WorkspaceTabArchetype,
    WorkspaceTabBoard,
    WorkspaceTabStudio,
    WorkspaceToggleTimingGuide,
    WorkspaceOpenMentions,
    WorkspaceExpandSection,
    BoardPlayPause,
    BoardPrevNextStep,
    BoardFirstLastStep,
    BoardSwitchBranch,
    StudioViewRelated,
    StudioBlurField,
}

impl ShortcutActionId {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::GlobalSearch => "global-search",
            Self::GlobalToggleShortcuts => "global-toggle-shortcuts",
            Self::GlobalDismiss => "global-dismiss",
            Self::ModalFlushSearch => "modal-flush-search",
            Self::ModalEnterGrid => "modal-enter-grid",
            Self::ModalGridNavigate => "modal-grid-navigate",
            Self::ModalOpenCard => "modal-open-card",
            Self::ModalPageTurn => "modal-page-turn",
            Self::ModalPageFirstLast => "modal-page-first-last",
            Self::ModalFocusSearch => "modal-focus-search",
            Self::ModalClose => "modal-close",
            Self::WorkspaceTabMatches => "workspace-tab-matches",
            Self::WorkspaceTabArchetype => "workspace-tab-archetype",
            Self::WorkspaceTabBoard => "workspace-tab-board",
            Self::WorkspaceTabStudio => "workspace-tab-studio",
            Self::WorkspaceToggleTimingGuide => "workspace-toggle-timing-guide",
            Self::WorkspaceOpenMentions => "workspace-open-mentions",
            Self::WorkspaceExpandSection => "workspace-expand-section",
            Self::BoardPlayPause => "board-play-pause",
            Self::BoardPrevNextStep => "board-prev-next-step",
            Self::BoardFirstLastStep => "board-first-last-step",
            Self::BoardSwitchBranch => "board-switch-branch",
            Self::StudioViewRelated => "studio-view-related",
            Self::StudioBlurField => "studio-blur-field",
        }
    }
}

/// Declarative metadata for a single row in the Keyboard Shortcuts modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutSpec {
    pub id: ShortcutActionId,
    pub context: ShortcutContext,
    /// One or more alternative key chords (each chord is rendered as `<kbd>` caps joined by `+`).
    pub chords: &'static [&'static [&'static str]],
    /// Separator rendered between alternative chords (`"or"` or `"/"`).
    pub chord_joiner: &'static str,
    pub description: &'static str,
}

/// Canonical shortcut registry shared by the Shortcuts Modal and verified by unit tests.
pub const SHORTCUT_REGISTRY: &[ShortcutSpec] = &[
    // Global
    ShortcutSpec {
        id: ShortcutActionId::GlobalSearch,
        context: ShortcutContext::Global,
        chords: &[&["/"], &["Ctrl/⌘", "K"]],
        chord_joiner: "or",
        description: "Open or focus context-aware search",
    },
    ShortcutSpec {
        id: ShortcutActionId::GlobalToggleShortcuts,
        context: ShortcutContext::Global,
        chords: &[&["?"]],
        chord_joiner: "/",
        description: "Toggle keyboard shortcuts",
    },
    ShortcutSpec {
        id: ShortcutActionId::GlobalDismiss,
        context: ShortcutContext::Global,
        chords: &[&["Esc"]],
        chord_joiner: "/",
        description: "Blur field, close modal, hide preview, or clear filter",
    },
    // Card Browser & Full View (strictly ZERO printable/single-char or Shift+<key> shortcuts)
    ShortcutSpec {
        id: ShortcutActionId::ModalFlushSearch,
        context: ShortcutContext::CardBrowser,
        chords: &[&["Enter"]],
        chord_joiner: "/",
        description: "Run search immediately (while typing)",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalEnterGrid,
        context: ShortcutContext::CardBrowser,
        chords: &[&["↓"]],
        chord_joiner: "/",
        description: "Move from search input to first card",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalGridNavigate,
        context: ShortcutContext::CardBrowser,
        chords: &[&["←"], &["→"], &["↑"], &["↓"]],
        chord_joiner: "",
        description: "Move across card grid (↑ top row returns to search)",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalOpenCard,
        context: ShortcutContext::CardBrowser,
        chords: &[&["Enter"]],
        chord_joiner: "/",
        description: "Open focused card (in card grid)",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalPageTurn,
        context: ShortcutContext::CardBrowser,
        chords: &[&["PgUp"], &["PgDn"]],
        chord_joiner: "/",
        description: "Previous / Next page",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalPageFirstLast,
        context: ShortcutContext::CardBrowser,
        chords: &[&["Home"], &["End"]],
        chord_joiner: "/",
        description: "First / Last page (in card grid)",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalFocusSearch,
        context: ShortcutContext::CardBrowser,
        chords: &[&["Ctrl/⌘", "K"]],
        chord_joiner: "/",
        description: "Focus and select search input",
    },
    ShortcutSpec {
        id: ShortcutActionId::ModalClose,
        context: ShortcutContext::CardBrowser,
        chords: &[&["Esc"]],
        chord_joiner: "/",
        description: "Close browser or full view",
    },
    // Card Workspace
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceTabMatches,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["1"]],
        chord_joiner: "/",
        description: "Related Cards tab",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceTabArchetype,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["2"]],
        chord_joiner: "/",
        description: "Archetype tab",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceTabBoard,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["3"]],
        chord_joiner: "/",
        description: "Board Playthrough tab",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceTabStudio,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["4"]],
        chord_joiner: "/",
        description: "Custom Card tab",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceToggleTimingGuide,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["T"]],
        chord_joiner: "/",
        description: "Toggle Timing Words Guide",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceOpenMentions,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["M"]],
        chord_joiner: "/",
        description: "Cards mentioning this card",
    },
    ShortcutSpec {
        id: ShortcutActionId::WorkspaceExpandSection,
        context: ShortcutContext::CardWorkspace,
        chords: &[&["X"]],
        chord_joiner: "/",
        description: "Open active card list in full view",
    },
    // Board Playthrough
    ShortcutSpec {
        id: ShortcutActionId::BoardPlayPause,
        context: ShortcutContext::BoardPlaythrough,
        chords: &[&["Space"]],
        chord_joiner: "/",
        description: "Play / Pause step animation",
    },
    ShortcutSpec {
        id: ShortcutActionId::BoardPrevNextStep,
        context: ShortcutContext::BoardPlaythrough,
        chords: &[&["←"], &["→"]],
        chord_joiner: "/",
        description: "Previous / Next step (across effects)",
    },
    ShortcutSpec {
        id: ShortcutActionId::BoardFirstLastStep,
        context: ShortcutContext::BoardPlaythrough,
        chords: &[&["Home"], &["End"]],
        chord_joiner: "/",
        description: "Jump to first / last step frame",
    },
    ShortcutSpec {
        id: ShortcutActionId::BoardSwitchBranch,
        context: ShortcutContext::BoardPlaythrough,
        chords: &[&["Shift", "1–9"]],
        chord_joiner: "/",
        description: "Jump to effect or branch option",
    },
    // Custom Card Studio
    ShortcutSpec {
        id: ShortcutActionId::StudioViewRelated,
        context: ShortcutContext::CustomCardStudio,
        chords: &[&["Ctrl/⌘", "Enter"]],
        chord_joiner: "/",
        description: "Jump to Related Cards",
    },
    ShortcutSpec {
        id: ShortcutActionId::StudioBlurField,
        context: ShortcutContext::CustomCardStudio,
        chords: &[&["Esc"]],
        chord_joiner: "/",
        description: "Leave active form field",
    },
];

/// Iterates over all documented shortcuts belonging to `ctx` without heap allocation.
pub fn shortcuts_for_context(ctx: ShortcutContext) -> impl Iterator<Item = &'static ShortcutSpec> {
    SHORTCUT_REGISTRY
        .iter()
        .filter(move |spec| spec.context == ctx)
}

/// 2D spatial navigation direction inside a card tile grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Deterministic outcome of a 2D spatial navigation key press in Grid Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridFocusStep {
    FocusTile(usize),
    ReturnToSearch,
    Stay,
}

/// Computes the next 2D spatial tile index for a card grid of `total_items` tiles arranged in
/// `cols` columns per row.
///
/// Invariants:
/// - `ArrowUp` on the top row (`row == 0`) or an empty grid returns `ReturnToSearch`.
/// - `ArrowLeft` / `ArrowRight` clamp strictly at row start/end (and at the final tile on partial
///   last rows), never wrapping across rows or auto-paging.
/// - `ArrowDown` moves to the same column on the next row, clamping to `total_items - 1` when the
///   next row is a partial final row; on the last row it returns `Stay`.
#[inline]
pub const fn step_grid_focus(
    current_idx: usize,
    total_items: usize,
    cols: usize,
    dir: GridDirection,
) -> GridFocusStep {
    if total_items == 0 {
        return match dir {
            GridDirection::Up => GridFocusStep::ReturnToSearch,
            GridDirection::Left | GridDirection::Right | GridDirection::Down => GridFocusStep::Stay,
        };
    }

    let safe_cols = if cols == 0 { 1 } else { cols };
    let idx = if current_idx >= total_items {
        total_items - 1
    } else {
        current_idx
    };
    let row = idx / safe_cols;
    let col = idx % safe_cols;

    match dir {
        GridDirection::Left => {
            if col == 0 {
                GridFocusStep::Stay
            } else {
                GridFocusStep::FocusTile(idx - 1)
            }
        }
        GridDirection::Right => {
            if col + 1 >= safe_cols || idx + 1 >= total_items {
                GridFocusStep::Stay
            } else {
                GridFocusStep::FocusTile(idx + 1)
            }
        }
        GridDirection::Up => {
            if row == 0 {
                GridFocusStep::ReturnToSearch
            } else {
                GridFocusStep::FocusTile(idx - safe_cols)
            }
        }
        GridDirection::Down => {
            let next_row_start = (row + 1).saturating_mul(safe_cols);
            if next_row_start >= total_items {
                GridFocusStep::Stay
            } else {
                let target = idx + safe_cols;
                if target < total_items {
                    GridFocusStep::FocusTile(target)
                } else {
                    GridFocusStep::FocusTile(total_items - 1)
                }
            }
        }
    }
}

/// Active top-level workspace view relevant for context-scoped keyboard shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveWorkspaceView {
    Home,
    CardMatches,
    CardArchetype,
    CardBoard,
    CustomStudio,
    Other,
}

impl ActiveWorkspaceView {
    pub fn from_route(route: &Route, fallback_tab: WorkspaceTab, is_card_not_found: bool) -> Self {
        if is_card_not_found {
            return Self::Other;
        }
        match route {
            Route::Home { .. } => Self::Home,
            Route::Bootcamp { .. }
            | Route::BootcampChapter { .. }
            | Route::BootcampLesson { .. }
            | Route::NotFound { .. } => Self::Other,
            Route::Card { .. } | Route::CardMatchesPreset { .. } => Self::CardMatches,
            Route::Studio { .. } | Route::StudioPreset { .. } => Self::CustomStudio,
            Route::CardTab { tab, .. } => Self::from_workspace_tab(*tab),
            Route::Browse { .. } => Self::from_workspace_tab(fallback_tab),
        }
    }

    pub const fn from_workspace_tab(tab: WorkspaceTab) -> Self {
        match tab {
            WorkspaceTab::Matches => Self::CardMatches,
            WorkspaceTab::Archetype => Self::CardArchetype,
            WorkspaceTab::Board => Self::CardBoard,
            WorkspaceTab::Studio => Self::CustomStudio,
        }
    }

    pub const fn is_card_workspace(self) -> bool {
        matches!(
            self,
            Self::CardMatches | Self::CardArchetype | Self::CardBoard | Self::CustomStudio
        )
    }
}

/// Borrowed representation of a `KeyboardEvent` for zero-allocation resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput<'a> {
    pub key: &'a str,
    pub code: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
    pub shift: bool,
}

impl<'a> KeyInput<'a> {
    #[inline]
    pub const fn from_bits(key: &'a str, code: &'a str, mods_bits: u32) -> Self {
        Self {
            key,
            code,
            ctrl: (mods_bits & MOD_CTRL) != 0,
            meta: (mods_bits & MOD_META) != 0,
            alt: (mods_bits & MOD_ALT) != 0,
            shift: (mods_bits & MOD_SHIFT) != 0,
        }
    }
}

/// Complete UI overlay/focus snapshot needed to resolve a keyboard shortcut deterministically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutUiState {
    pub shortcuts_modal_open: bool,
    pub expanded_section_open: bool,
    pub card_browser_open: bool,
    pub hover_preview_visible: bool,
    pub has_active_inline_query: bool,
    pub active_element_editable: bool,
    pub active_element_in_modal_search: bool,
    pub active_element_is_card_tile: bool,
    pub active_element_interactive_control: bool,
    pub view: ActiveWorkspaceView,
}

/// Pure resolved action returned by [`resolve_shortcut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCommand {
    None,
    BlurActiveElement,
    CloseShortcutsModal,
    ToggleShortcutsModal,
    DismissHoverPreview,
    CloseExpandedSectionModal,
    CloseCardBrowser,
    ClearActiveInlineQuery,
    FocusExpandedSectionSearch { select_all: bool },
    OpenOrFocusCardBrowser { select_all: bool },
    ModalPagePrev,
    ModalPageNext,
    ModalPageFirst,
    ModalPageLast,
    ModalEnterGrid,
    ModalTypeToSearch(char),
    SwitchWorkspaceTab(WorkspaceTab),
    ToggleTimingWordsGuide,
    OpenCardMentions,
    ExpandActiveSection,
    BoardTogglePlayPause,
    BoardPrevStep,
    BoardNextStep,
    BoardFirstStep,
    BoardLastStep,
    BoardSelectBranch(usize),
    StudioViewRelatedCards,
}

/// Returns `Some(ch)` if `key_str` is a single printable non-space character eligible for
/// Grid Mode type-to-search recovery (e.g., `"a"`, `"D"`, `"3"`, `"/"`, `"?"`, `"-"`).
#[inline]
pub fn is_type_to_search_char(key_str: &str) -> Option<char> {
    let mut chars = key_str.chars();
    let ch = chars.next()?;
    if chars.next().is_some() || ch.is_control() || ch == ' ' {
        return None;
    }
    Some(ch)
}

/// Returns `Some(ch)` when `input` is an unmodified (no Ctrl/Meta/Alt) printable character that
/// should refocus the modal search input and insert `ch`.
#[inline]
pub fn extract_type_to_search_char(input: &KeyInput<'_>) -> Option<char> {
    if input.ctrl || input.meta || input.alt {
        return None;
    }
    is_type_to_search_char(input.key)
}

/// Returns `true` when `key_str` is a non-digit navigation key (such as Windows/Linux NumLock-off
/// `Numpad1` = `"End"` or `Numpad4` = `"ArrowLeft"`) so physical `Numpad*` codes never hijack
/// navigation keys.
#[inline]
fn is_navigation_key(key_str: &str) -> bool {
    matches!(
        key_str,
        "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "ArrowUp"
            | "ArrowDown"
            | "Clear"
            | "Insert"
            | "Delete"
    )
}

/// Parses `1`–`4` into the corresponding [`WorkspaceTab`], supporting top-row digits (`"1"`–`"4"` /
/// `"Digit1"`–`"Digit4"`), numpad digits (`"Numpad1"`–`"Numpad4"` when NumLock is active), and
/// keyboard layouts that require `Shift` to produce ASCII digits (`key == "1".."4"` when
/// `allow_shifted_digit_key` is `true`, e.g., non-Board workspace views on AZERTY).
#[inline]
fn parse_workspace_tab_digit(
    input: &KeyInput<'_>,
    allow_shifted_digit_key: bool,
) -> Option<WorkspaceTab> {
    if input.ctrl || input.meta || input.alt {
        return None;
    }
    if !input.shift || allow_shifted_digit_key {
        match input.key {
            "1" => return Some(WorkspaceTab::Matches),
            "2" => return Some(WorkspaceTab::Archetype),
            "3" => return Some(WorkspaceTab::Board),
            "4" => return Some(WorkspaceTab::Studio),
            _ => {}
        }
    }
    if input.shift || is_navigation_key(input.key) {
        return None;
    }
    match input.code {
        "Digit1" | "Numpad1" => Some(WorkspaceTab::Matches),
        "Digit2" | "Numpad2" => Some(WorkspaceTab::Archetype),
        "Digit3" | "Numpad3" => Some(WorkspaceTab::Board),
        "Digit4" | "Numpad4" => Some(WorkspaceTab::Studio),
        _ => None,
    }
}

/// Parses `Shift+1..9` into a 0-based branch tab index (`0..=8`), supporting both physical
/// `KeyboardEvent.code` (`"Digit1"`..`"Digit9"`, `"Numpad1"`..`"Numpad9"`) and shifted US key
/// symbols (`"!"`..`"("`).
#[inline]
fn parse_shift_digit_1_to_9(input: &KeyInput<'_>) -> Option<usize> {
    if !input.shift || input.ctrl || input.meta || input.alt {
        return None;
    }
    if !is_navigation_key(input.key) {
        match input.code {
            "Digit1" | "Numpad1" => return Some(0),
            "Digit2" | "Numpad2" => return Some(1),
            "Digit3" | "Numpad3" => return Some(2),
            "Digit4" | "Numpad4" => return Some(3),
            "Digit5" | "Numpad5" => return Some(4),
            "Digit6" | "Numpad6" => return Some(5),
            "Digit7" | "Numpad7" => return Some(6),
            "Digit8" | "Numpad8" => return Some(7),
            "Digit9" | "Numpad9" => return Some(8),
            _ => {}
        }
    }
    match input.key {
        "1" | "!" => Some(0),
        "2" | "@" => Some(1),
        "3" | "#" => Some(2),
        "4" | "$" => Some(3),
        "5" | "%" => Some(4),
        "6" | "^" => Some(5),
        "7" | "&" => Some(6),
        "8" | "*" => Some(7),
        "9" | "(" => Some(8),
        _ => None,
    }
}

/// Pure, deterministic global keyboard shortcut resolver honoring:
/// 1. Browser safety guards (`Alt` always ignored; `Ctrl`/`Meta` only bound to `K` and Studio `Enter`)
/// 2. Layered `Escape` dismiss cascade (Shortcuts modal -> non-modal input blur -> hover preview ->
///    Expanded Section Modal -> Card Browser -> active inline entity query)
/// 3. Modal isolation (ZERO printable/single-character or `Shift+<key>` shortcuts inside Card
///    Browser or Expanded Section Modal)
/// 4. Editable input suppression outside explicitly bound `Cmd/Ctrl` shortcuts
pub fn resolve_shortcut(input: &KeyInput<'_>, state: &ShortcutUiState) -> ShortcutCommand {
    // Never intercept Alt-modified shortcuts (e.g., Alt+ArrowLeft browser Back, Option+chars).
    if input.alt {
        return ShortcutCommand::None;
    }

    // Explicitly bound Ctrl/Meta shortcuts (work even inside editable inputs).
    if input.ctrl || input.meta {
        if input.shift {
            return ShortcutCommand::None;
        }
        if input.key.eq_ignore_ascii_case("k") || input.code == "KeyK" {
            return if state.expanded_section_open {
                ShortcutCommand::FocusExpandedSectionSearch { select_all: true }
            } else {
                ShortcutCommand::OpenOrFocusCardBrowser { select_all: true }
            };
        }
        if input.key == "Enter"
            && !state.shortcuts_modal_open
            && !state.expanded_section_open
            && !state.card_browser_open
            && state.view == ActiveWorkspaceView::CustomStudio
        {
            return ShortcutCommand::StudioViewRelatedCards;
        }
        return ShortcutCommand::None;
    }

    // Layered Escape dismiss cascade.
    if input.key == "Escape" {
        if state.shortcuts_modal_open {
            return ShortcutCommand::CloseShortcutsModal;
        }
        if state.active_element_editable && !state.expanded_section_open && !state.card_browser_open
        {
            return ShortcutCommand::BlurActiveElement;
        }
        if state.hover_preview_visible {
            return ShortcutCommand::DismissHoverPreview;
        }
        if state.expanded_section_open {
            return ShortcutCommand::CloseExpandedSectionModal;
        }
        if state.card_browser_open {
            return ShortcutCommand::CloseCardBrowser;
        }
        if state.has_active_inline_query {
            return ShortcutCommand::ClearActiveInlineQuery;
        }
        return ShortcutCommand::None;
    }

    // Topmost overlay: Keyboard Shortcuts modal captures `?` to close and blocks background keys.
    if state.shortcuts_modal_open {
        if input.key == "?" {
            return ShortcutCommand::CloseShortcutsModal;
        }
        return ShortcutCommand::None;
    }

    // Card Browser & Expanded Section Modal: strict zero-printable-shortcut isolation.
    if state.expanded_section_open || state.card_browser_open {
        if !input.shift {
            if input.key == "PageUp" {
                return ShortcutCommand::ModalPagePrev;
            }
            if input.key == "PageDown" {
                return ShortcutCommand::ModalPageNext;
            }
            if !state.active_element_editable {
                if input.key == "Home" {
                    return ShortcutCommand::ModalPageFirst;
                }
                if input.key == "End" {
                    return ShortcutCommand::ModalPageLast;
                }
            }
        }
        if state.active_element_is_card_tile {
            if let Some(ch) = extract_type_to_search_char(input) {
                return ShortcutCommand::ModalTypeToSearch(ch);
            }
            return ShortcutCommand::None;
        }
        if state.active_element_in_modal_search {
            if input.key == "ArrowDown" && !input.shift {
                return ShortcutCommand::ModalEnterGrid;
            }
            return ShortcutCommand::None;
        }
        if state.active_element_editable {
            return ShortcutCommand::None;
        }
        if !input.shift {
            if input.key == "ArrowDown" {
                return ShortcutCommand::ModalEnterGrid;
            }
            if input.key == "/" {
                return if state.expanded_section_open {
                    ShortcutCommand::FocusExpandedSectionSearch { select_all: false }
                } else {
                    ShortcutCommand::OpenOrFocusCardBrowser { select_all: false }
                };
            }
        }
        return ShortcutCommand::None;
    }

    // Suppress all remaining shortcuts while typing in editable elements outside modals.
    if state.active_element_editable {
        return ShortcutCommand::None;
    }

    // Global shortcuts outside modals & editable inputs.
    if input.key == "?" {
        return ShortcutCommand::ToggleShortcutsModal;
    }
    if input.key == "/" && !input.shift {
        return ShortcutCommand::OpenOrFocusCardBrowser { select_all: false };
    }

    // Card Workspace & Board Playthrough shortcuts (inactive on Home / NotFound).
    if !state.view.is_card_workspace() {
        return ShortcutCommand::None;
    }

    // Board Playthrough: Shift+1..9 switches Modal Branch or Effect tabs.
    if state.view == ActiveWorkspaceView::CardBoard && input.shift {
        if let Some(branch_idx) = parse_shift_digit_1_to_9(input) {
            return ShortcutCommand::BoardSelectBranch(branch_idx);
        }
        return ShortcutCommand::None;
    }

    if let Some(target_tab) =
        parse_workspace_tab_digit(input, state.view != ActiveWorkspaceView::CardBoard)
    {
        return ShortcutCommand::SwitchWorkspaceTab(target_tab);
    }

    if input.shift {
        return ShortcutCommand::None;
    }

    match input.key {
        "t" | "T" => ShortcutCommand::ToggleTimingWordsGuide,
        "m" | "M" => ShortcutCommand::OpenCardMentions,
        "x" | "X"
            if matches!(
                state.view,
                ActiveWorkspaceView::CardMatches | ActiveWorkspaceView::CardArchetype
            ) =>
        {
            ShortcutCommand::ExpandActiveSection
        }
        " " if state.view == ActiveWorkspaceView::CardBoard
            && !state.active_element_interactive_control =>
        {
            ShortcutCommand::BoardTogglePlayPause
        }
        "ArrowLeft" if state.view == ActiveWorkspaceView::CardBoard => {
            ShortcutCommand::BoardPrevStep
        }
        "ArrowRight" if state.view == ActiveWorkspaceView::CardBoard => {
            ShortcutCommand::BoardNextStep
        }
        "Home" if state.view == ActiveWorkspaceView::CardBoard => ShortcutCommand::BoardFirstStep,
        "End" if state.view == ActiveWorkspaceView::CardBoard => ShortcutCommand::BoardLastStep,
        _ => {
            if input.code == "Space"
                && state.view == ActiveWorkspaceView::CardBoard
                && !state.active_element_interactive_control
            {
                ShortcutCommand::BoardTogglePlayPause
            } else {
                ShortcutCommand::None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn base_state(view: ActiveWorkspaceView) -> ShortcutUiState {
        ShortcutUiState {
            shortcuts_modal_open: false,
            expanded_section_open: false,
            card_browser_open: false,
            hover_preview_visible: false,
            has_active_inline_query: false,
            active_element_editable: false,
            active_element_in_modal_search: false,
            active_element_is_card_tile: false,
            active_element_interactive_control: false,
            view,
        }
    }

    fn key<'a>(k: &'a str) -> KeyInput<'a> {
        KeyInput {
            key: k,
            code: "",
            ctrl: false,
            meta: false,
            alt: false,
            shift: false,
        }
    }

    #[test]
    fn registry_covers_every_context_has_unique_ids_and_zero_printable_modal_shortcuts() {
        let mut seen_ids = HashSet::new();
        for &ctx in ShortcutContext::ALL {
            let entries: Vec<&ShortcutSpec> = shortcuts_for_context(ctx).collect();
            assert!(
                !entries.is_empty(),
                "ShortcutContext::{ctx:?} must have at least one documented shortcut"
            );
            for spec in entries {
                assert!(
                    seen_ids.insert(spec.id),
                    "Duplicate ShortcutActionId {:?}",
                    spec.id
                );
                assert!(!spec.chords.is_empty());
                assert!(!spec.description.trim().is_empty());

                if ctx == ShortcutContext::CardBrowser {
                    for chord in spec.chords {
                        // Modal context must NEVER register Shift+<key> or single-char ASCII letter/digit/?// shortcuts.
                        assert!(
                            !chord.contains(&"Shift"),
                            "CardBrowser must never document Shift+<key> shortcuts: {:?}",
                            spec.id
                        );
                        if chord.len() == 1 {
                            let cap = chord[0];
                            let is_forbidden_printable = cap.len() == 1
                                && cap.chars().next().is_some_and(|c| {
                                    c.is_ascii_alphanumeric() || c == '/' || c == '?'
                                });
                            assert!(
                                !is_forbidden_printable,
                                "CardBrowser must not document printable single-char shortcut `{cap}`"
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(seen_ids.len(), SHORTCUT_REGISTRY.len());

        // Modal overlay shortcuts must use "Full View" terminology so they never conflict with inline "Expand"
        assert!(
            ShortcutContext::CardBrowser.title().contains("Full View"),
            "CardBrowser shortcut group title must reference Full View: `{}`",
            ShortcutContext::CardBrowser.title()
        );
        let modal_close = SHORTCUT_REGISTRY
            .iter()
            .find(|s| s.id == ShortcutActionId::ModalClose)
            .expect("ModalClose shortcut must be registered");
        assert!(
            modal_close
                .description
                .to_ascii_lowercase()
                .contains("full view"),
            "ModalClose description must reference full view: `{}`",
            modal_close.description
        );
        let open_full_view = SHORTCUT_REGISTRY
            .iter()
            .find(|s| s.id == ShortcutActionId::WorkspaceExpandSection)
            .expect("WorkspaceExpandSection shortcut must be registered");
        assert!(
            open_full_view
                .description
                .to_ascii_lowercase()
                .contains("full view")
                && !open_full_view
                    .description
                    .to_ascii_lowercase()
                    .contains("expand"),
            "X shortcut description must reference Full View rather than inline Expand: `{}`",
            open_full_view.description
        );
    }

    #[test]
    fn grid_focus_2d_math_handles_full_rows_partial_last_row_single_col_and_empty_grids() {
        // 5-column grid with 12 items:
        // Row 0: [0, 1, 2, 3, 4]
        // Row 1: [5, 6, 7, 8, 9]
        // Row 2: [10, 11]
        assert_eq!(
            step_grid_focus(0, 12, 5, GridDirection::Left),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 12, 5, GridDirection::Right),
            GridFocusStep::FocusTile(1)
        );
        assert_eq!(
            step_grid_focus(0, 12, 5, GridDirection::Up),
            GridFocusStep::ReturnToSearch
        );
        assert_eq!(
            step_grid_focus(0, 12, 5, GridDirection::Down),
            GridFocusStep::FocusTile(5)
        );

        // Top row ArrowUp returns to search from every column
        for col in 0..5 {
            assert_eq!(
                step_grid_focus(col, 12, 5, GridDirection::Up),
                GridFocusStep::ReturnToSearch
            );
        }

        // Right edge clamps strictly on row 0 and row 1 (no row wrap, no auto-paging)
        assert_eq!(
            step_grid_focus(4, 12, 5, GridDirection::Right),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(5, 12, 5, GridDirection::Left),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(9, 12, 5, GridDirection::Right),
            GridFocusStep::Stay
        );

        // Partial last row: stepping down from col 3/4 on row 1 clamps to final item 11
        assert_eq!(
            step_grid_focus(6, 12, 5, GridDirection::Down),
            GridFocusStep::FocusTile(11)
        );
        assert_eq!(
            step_grid_focus(7, 12, 5, GridDirection::Down),
            GridFocusStep::FocusTile(11)
        );
        assert_eq!(
            step_grid_focus(9, 12, 5, GridDirection::Down),
            GridFocusStep::FocusTile(11)
        );

        // Last row clamps on Down and on Right past last item
        assert_eq!(
            step_grid_focus(10, 12, 5, GridDirection::Down),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(11, 12, 5, GridDirection::Down),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(11, 12, 5, GridDirection::Right),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(11, 12, 5, GridDirection::Left),
            GridFocusStep::FocusTile(10)
        );
        assert_eq!(
            step_grid_focus(11, 12, 5, GridDirection::Up),
            GridFocusStep::FocusTile(6)
        );

        // Single-column layout (mobile): Left/Right clamp, Up/Down step linearly
        assert_eq!(
            step_grid_focus(0, 3, 1, GridDirection::Left),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 3, 1, GridDirection::Right),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 3, 1, GridDirection::Up),
            GridFocusStep::ReturnToSearch
        );
        assert_eq!(
            step_grid_focus(0, 3, 1, GridDirection::Down),
            GridFocusStep::FocusTile(1)
        );
        assert_eq!(
            step_grid_focus(2, 3, 1, GridDirection::Down),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(2, 3, 1, GridDirection::Up),
            GridFocusStep::FocusTile(1)
        );

        // Single-row grid (fewer items than columns): Down clamps, Up returns to search
        assert_eq!(
            step_grid_focus(1, 3, 6, GridDirection::Down),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(2, 3, 6, GridDirection::Right),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(2, 3, 6, GridDirection::Up),
            GridFocusStep::ReturnToSearch
        );

        // Empty grid & degenerate cols=0
        assert_eq!(
            step_grid_focus(0, 0, 5, GridDirection::Up),
            GridFocusStep::ReturnToSearch
        );
        assert_eq!(
            step_grid_focus(0, 0, 5, GridDirection::Down),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 0, 5, GridDirection::Left),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 0, 5, GridDirection::Right),
            GridFocusStep::Stay
        );
        assert_eq!(
            step_grid_focus(0, 4, 0, GridDirection::Down),
            GridFocusStep::FocusTile(1)
        );
    }

    #[test]
    fn escape_follows_exact_layered_dismiss_cascade() {
        let esc = key("Escape");

        // 1. Shortcuts modal closes first even if everything else is open
        let mut s = ShortcutUiState {
            shortcuts_modal_open: true,
            expanded_section_open: true,
            card_browser_open: true,
            hover_preview_visible: true,
            has_active_inline_query: true,
            active_element_editable: true,
            active_element_in_modal_search: false,
            active_element_is_card_tile: false,
            active_element_interactive_control: false,
            view: ActiveWorkspaceView::CardMatches,
        };
        assert_eq!(
            resolve_shortcut(&esc, &s),
            ShortcutCommand::CloseShortcutsModal
        );

        // 2. Non-modal focused editable input blurs before dismissing workspace hover/query
        let mut studio_input = base_state(ActiveWorkspaceView::CustomStudio);
        studio_input.active_element_editable = true;
        studio_input.hover_preview_visible = true;
        studio_input.has_active_inline_query = true;
        assert_eq!(
            resolve_shortcut(&esc, &studio_input),
            ShortcutCommand::BlurActiveElement
        );

        // 3. Inside Expanded Section Modal / Card Browser, Escape does NOT just blur search input;
        //    if hover preview is visible it dismisses preview first, otherwise closes modal directly.
        s.shortcuts_modal_open = false;
        s.active_element_in_modal_search = true;
        assert_eq!(
            resolve_shortcut(&esc, &s),
            ShortcutCommand::DismissHoverPreview
        );

        s.hover_preview_visible = false;
        assert_eq!(
            resolve_shortcut(&esc, &s),
            ShortcutCommand::CloseExpandedSectionModal
        );

        s.expanded_section_open = false;
        assert_eq!(
            resolve_shortcut(&esc, &s),
            ShortcutCommand::CloseCardBrowser
        );

        // 4. Outside modals, Escape clears active inline entity query
        s.card_browser_open = false;
        s.active_element_editable = false;
        s.active_element_in_modal_search = false;
        assert_eq!(
            resolve_shortcut(&esc, &s),
            ShortcutCommand::ClearActiveInlineQuery
        );

        s.has_active_inline_query = false;
        assert_eq!(resolve_shortcut(&esc, &s), ShortcutCommand::None);
    }

    #[test]
    fn modal_enforces_zero_printable_shortcuts_and_supports_type_to_search_and_page_keys() {
        let mut browse_grid = base_state(ActiveWorkspaceView::CardMatches);
        browse_grid.card_browser_open = true;
        browse_grid.active_element_is_card_tile = true;

        // Every printable ASCII character in Grid Mode triggers type-to-search (NEVER shortcuts)
        for ch in ['a', 't', 'm', 'x', '1', '2', '3', '4', '/', '?'] {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let input = KeyInput {
                key: s,
                code: "",
                ctrl: false,
                meta: false,
                alt: false,
                shift: ch == '?',
            };
            assert_eq!(
                resolve_shortcut(&input, &browse_grid),
                ShortcutCommand::ModalTypeToSearch(ch),
                "Grid Mode must route printable `{ch}` to type-to-search recovery"
            );
        }

        // ArrowLeft/ArrowRight NEVER trigger modal pagination
        assert_eq!(
            resolve_shortcut(&key("ArrowLeft"), &browse_grid),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowRight"), &browse_grid),
            ShortcutCommand::None
        );

        // PageUp / PageDown paginate in both Grid Mode and Search Mode
        assert_eq!(
            resolve_shortcut(&key("PageUp"), &browse_grid),
            ShortcutCommand::ModalPagePrev
        );
        assert_eq!(
            resolve_shortcut(&key("PageDown"), &browse_grid),
            ShortcutCommand::ModalPageNext
        );

        // Home / End jump to first / last page in Grid Mode & dialog focus, NEVER inside editable inputs
        assert_eq!(
            resolve_shortcut(&key("Home"), &browse_grid),
            ShortcutCommand::ModalPageFirst
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &browse_grid),
            ShortcutCommand::ModalPageLast
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "Home",
                    code: "Home",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &browse_grid,
            ),
            ShortcutCommand::None
        );

        let mut browse_search = base_state(ActiveWorkspaceView::CardMatches);
        browse_search.card_browser_open = true;
        browse_search.active_element_editable = true;
        browse_search.active_element_in_modal_search = true;
        assert_eq!(
            resolve_shortcut(&key("PageUp"), &browse_search),
            ShortcutCommand::ModalPagePrev
        );
        assert_eq!(
            resolve_shortcut(&key("PageDown"), &browse_search),
            ShortcutCommand::ModalPageNext
        );
        assert_eq!(
            resolve_shortcut(&key("Home"), &browse_search),
            ShortcutCommand::None,
            "Home inside modal search input must preserve native start-of-line caret movement"
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &browse_search),
            ShortcutCommand::None,
            "End inside modal search input must preserve native end-of-line caret movement"
        );

        let mut browse_filter_input = base_state(ActiveWorkspaceView::CardMatches);
        browse_filter_input.card_browser_open = true;
        browse_filter_input.active_element_editable = true;
        assert_eq!(
            resolve_shortcut(&key("Home"), &browse_filter_input),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &browse_filter_input),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowDown"), &browse_search),
            ShortcutCommand::ModalEnterGrid
        );
        assert_eq!(
            resolve_shortcut(&key("?"), &browse_search),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("/"), &browse_search),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("1"), &browse_search),
            ShortcutCommand::None
        );

        // Dialog container inside Expanded Section Modal suppresses ?, 1-4, t, m, x, Shift+1
        let mut expanded_dialog = base_state(ActiveWorkspaceView::CardMatches);
        expanded_dialog.expanded_section_open = true;
        for forbidden in [
            "?",
            "1",
            "2",
            "3",
            "4",
            "t",
            "m",
            "x",
            " ",
            "ArrowLeft",
            "ArrowRight",
        ] {
            assert_eq!(
                resolve_shortcut(&key(forbidden), &expanded_dialog),
                ShortcutCommand::None,
                "Expanded Section Modal must not fire `{forbidden}` shortcut"
            );
        }
        assert_eq!(
            resolve_shortcut(&key("Home"), &expanded_dialog),
            ShortcutCommand::ModalPageFirst
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &expanded_dialog),
            ShortcutCommand::ModalPageLast
        );
        let mut expanded_search = expanded_dialog;
        expanded_search.active_element_editable = true;
        expanded_search.active_element_in_modal_search = true;
        assert_eq!(
            resolve_shortcut(&key("Home"), &expanded_search),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &expanded_search),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("/"), &expanded_dialog),
            ShortcutCommand::FocusExpandedSectionSearch { select_all: false }
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "k",
                    code: "KeyK",
                    ctrl: true,
                    meta: false,
                    alt: false,
                    shift: false,
                },
                &expanded_dialog,
            ),
            ShortcutCommand::FocusExpandedSectionSearch { select_all: true }
        );
    }

    #[test]
    fn workspace_board_studio_and_modifier_safety_guards_match_spec() {
        // Card Workspace shortcuts
        let matches = base_state(ActiveWorkspaceView::CardMatches);
        assert_eq!(
            resolve_shortcut(&key("1"), &matches),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Matches)
        );
        assert_eq!(
            resolve_shortcut(&key("2"), &matches),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Archetype)
        );
        assert_eq!(
            resolve_shortcut(&key("3"), &matches),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Board)
        );
        assert_eq!(
            resolve_shortcut(&key("4"), &matches),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Studio)
        );
        // Physical Digit1..Digit4 and Numpad1..Numpad4 also switch tabs (e.g., numpad or IME/AZERTY)
        for (code, expected) in [
            ("Digit1", WorkspaceTab::Matches),
            ("Digit2", WorkspaceTab::Archetype),
            ("Digit3", WorkspaceTab::Board),
            ("Digit4", WorkspaceTab::Studio),
            ("Numpad1", WorkspaceTab::Matches),
            ("Numpad2", WorkspaceTab::Archetype),
            ("Numpad3", WorkspaceTab::Board),
            ("Numpad4", WorkspaceTab::Studio),
        ] {
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: "",
                        code,
                        ctrl: false,
                        meta: false,
                        alt: false,
                        shift: false,
                    },
                    &matches,
                ),
                ShortcutCommand::SwitchWorkspaceTab(expected),
                "Code `{code}` must resolve to {expected:?}"
            );
        }
        // AZERTY shifted digit keys (`shift: true, key: "1".."4"`) work outside Board Playthrough
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "2",
                    code: "Digit2",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &matches,
            ),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Archetype)
        );
        // US QWERTY `Shift+2` (`key: "@"`) must NOT switch tabs
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "@",
                    code: "Digit2",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &matches,
            ),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&key("t"), &matches),
            ShortcutCommand::ToggleTimingWordsGuide
        );
        assert_eq!(
            resolve_shortcut(&key("m"), &matches),
            ShortcutCommand::OpenCardMentions
        );
        assert_eq!(
            resolve_shortcut(&key("x"), &matches),
            ShortcutCommand::ExpandActiveSection
        );
        assert_eq!(resolve_shortcut(&key(" "), &matches), ShortcutCommand::None);
        assert_eq!(
            resolve_shortcut(&key("ArrowLeft"), &matches),
            ShortcutCommand::None
        );

        // Expand `x` works on Archetype too, but NOT on Board or Studio
        let arch = base_state(ActiveWorkspaceView::CardArchetype);
        assert_eq!(
            resolve_shortcut(&key("x"), &arch),
            ShortcutCommand::ExpandActiveSection
        );

        let board = base_state(ActiveWorkspaceView::CardBoard);
        assert_eq!(resolve_shortcut(&key("x"), &board), ShortcutCommand::None);
        assert_eq!(
            resolve_shortcut(&key(" "), &board),
            ShortcutCommand::BoardTogglePlayPause
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowLeft"), &board),
            ShortcutCommand::BoardPrevStep
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowRight"), &board),
            ShortcutCommand::BoardNextStep
        );
        assert_eq!(
            resolve_shortcut(&key("Home"), &board),
            ShortcutCommand::BoardFirstStep
        );
        assert_eq!(
            resolve_shortcut(&key("End"), &board),
            ShortcutCommand::BoardLastStep
        );
        // NumLock-OFF Numpad1 (`key: "End", code: "Numpad1"`) & Numpad4 (`key: "ArrowLeft", code: "Numpad4"`)
        // must remain navigation keys on Board Playthrough rather than switching tabs!
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "End",
                    code: "Numpad1",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: false,
                },
                &board,
            ),
            ShortcutCommand::BoardLastStep
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "ArrowLeft",
                    code: "Numpad4",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: false,
                },
                &board,
            ),
            ShortcutCommand::BoardPrevStep
        );

        // Shift+1..9 switches Modal Branch or Effect tabs on Board across physical codes,
        // US shifted symbols, synthetic keys without code, and non-US layouts (e.g. Shift+Digit7 -> "/").
        for (i, (sym, code)) in [
            ("!", "Digit1"),
            ("@", "Digit2"),
            ("#", "Digit3"),
            ("$", "Digit4"),
            ("%", "Digit5"),
            ("^", "Digit6"),
            ("&", "Digit7"),
            ("*", "Digit8"),
            ("(", "Digit9"),
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: sym,
                        code,
                        ctrl: false,
                        meta: false,
                        alt: false,
                        shift: true,
                    },
                    &board,
                ),
                ShortcutCommand::BoardSelectBranch(i)
            );
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: sym,
                        code: "",
                        ctrl: false,
                        meta: false,
                        alt: false,
                        shift: true,
                    },
                    &board,
                ),
                ShortcutCommand::BoardSelectBranch(i)
            );
            let digit_str = (i + 1).to_string();
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: &digit_str,
                        code,
                        ctrl: false,
                        meta: false,
                        alt: false,
                        shift: true,
                    },
                    &board,
                ),
                ShortcutCommand::BoardSelectBranch(i)
            );
        }
        // German/Nordic Shift+Digit7 (`key: "/"`) must route to BoardSelectBranch(6), not search.
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "/",
                    code: "Digit7",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &board,
            ),
            ShortcutCommand::BoardSelectBranch(6)
        );
        // Shift+Numpad1 emitting navigation key "End" must NOT hijack branch switching.
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "End",
                    code: "Numpad1",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &board,
            ),
            ShortcutCommand::None
        );
        // When focus rests on an interactive button/tab (e.g. after clicking an accordion header
        // or branch tab), Shift+1..9 and ArrowLeft/ArrowRight still work while Space yields.
        let mut board_btn_focus = board;
        board_btn_focus.active_element_interactive_control = true;
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "@",
                    code: "Digit2",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &board_btn_focus,
            ),
            ShortcutCommand::BoardSelectBranch(1)
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowLeft"), &board_btn_focus),
            ShortcutCommand::BoardPrevStep
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowRight"), &board_btn_focus),
            ShortcutCommand::BoardNextStep
        );
        assert_eq!(
            resolve_shortcut(&key(" "), &board_btn_focus),
            ShortcutCommand::None
        );

        // Custom Card Studio Cmd/Ctrl+Enter works even while focused inside textarea/input
        let mut studio_editing = base_state(ActiveWorkspaceView::CustomStudio);
        studio_editing.active_element_editable = true;
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "Enter",
                    code: "Enter",
                    ctrl: true,
                    meta: false,
                    alt: false,
                    shift: false,
                },
                &studio_editing,
            ),
            ShortcutCommand::StudioViewRelatedCards
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "Enter",
                    code: "Enter",
                    ctrl: false,
                    meta: true,
                    alt: false,
                    shift: false,
                },
                &studio_editing,
            ),
            ShortcutCommand::StudioViewRelatedCards
        );
        // Cmd/Ctrl+K also works while focused in editable input
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "k",
                    code: "KeyK",
                    ctrl: false,
                    meta: true,
                    alt: false,
                    shift: false,
                },
                &studio_editing,
            ),
            ShortcutCommand::OpenOrFocusCardBrowser { select_all: true }
        );
        // Single-key shortcuts are suppressed in editable inputs
        for suppressed in ["?", "/", "1", "2", "3", "4", "t", "m", "x", " "] {
            assert_eq!(
                resolve_shortcut(&key(suppressed), &studio_editing),
                ShortcutCommand::None,
                "Editable element must suppress `{suppressed}`"
            );
        }

        // Native browser modifier shortcuts are NEVER intercepted
        for native_cmd in [
            KeyInput {
                key: "f",
                code: "KeyF",
                ctrl: false,
                meta: true,
                alt: false,
                shift: false,
            },
            KeyInput {
                key: "r",
                code: "KeyR",
                ctrl: true,
                meta: false,
                alt: false,
                shift: false,
            },
            KeyInput {
                key: "1",
                code: "Digit1",
                ctrl: false,
                meta: true,
                alt: false,
                shift: false,
            },
            KeyInput {
                key: "k",
                code: "KeyK",
                ctrl: true,
                meta: false,
                alt: false,
                shift: true,
            },
            KeyInput {
                key: "ArrowLeft",
                code: "ArrowLeft",
                ctrl: false,
                meta: false,
                alt: true,
                shift: false,
            },
            KeyInput {
                key: "k",
                code: "KeyK",
                ctrl: false,
                meta: false,
                alt: true,
                shift: false,
            },
        ] {
            assert_eq!(
                resolve_shortcut(&native_cmd, &board),
                ShortcutCommand::None,
                "Native browser shortcut {native_cmd:?} must not be intercepted"
            );
        }

        // Home page supports `/` and `?` and `Cmd/Ctrl+K`, but NOT workspace/board keys
        let home = base_state(ActiveWorkspaceView::Home);
        assert_eq!(
            resolve_shortcut(&key("/"), &home),
            ShortcutCommand::OpenOrFocusCardBrowser { select_all: false }
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "?",
                    code: "Slash",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &home,
            ),
            ShortcutCommand::ToggleShortcutsModal
        );
        for inactive_on_home in ["1", "2", "3", "4", "t", "m", "x", " ", "ArrowLeft", "Home"] {
            assert_eq!(
                resolve_shortcut(&key(inactive_on_home), &home),
                ShortcutCommand::None
            );
        }
    }

    #[test]
    fn space_shortcut_yields_to_focused_interactive_controls_on_board_playthrough() {
        let mut board_idle = base_state(ActiveWorkspaceView::CardBoard);
        assert_eq!(
            resolve_shortcut(&key(" "), &board_idle),
            ShortcutCommand::BoardTogglePlayPause
        );
        let space_code_only = KeyInput {
            key: "",
            code: "Space",
            ctrl: false,
            meta: false,
            alt: false,
            shift: false,
        };
        assert_eq!(
            resolve_shortcut(&space_code_only, &board_idle),
            ShortcutCommand::BoardTogglePlayPause
        );

        // When a <button>, <summary>, <a>, [role="button"], or [role="tab"] is focused,
        // Space must NEVER be hijacked by global BoardTogglePlayPause so native/ARIA activation works.
        board_idle.active_element_interactive_control = true;
        assert_eq!(
            resolve_shortcut(&key(" "), &board_idle),
            ShortcutCommand::None,
            "Space key must yield to focused interactive controls (e.g., Timing Words Guide summary/rows)"
        );
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: " ",
                    code: "Space",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: false,
                },
                &board_idle,
            ),
            ShortcutCommand::None
        );
        assert_eq!(
            resolve_shortcut(&space_code_only, &board_idle),
            ShortcutCommand::None
        );

        // Non-Space board & workspace shortcuts remain active while a button/summary is focused.
        assert_eq!(
            resolve_shortcut(&key("t"), &board_idle),
            ShortcutCommand::ToggleTimingWordsGuide
        );
        assert_eq!(
            resolve_shortcut(&key("ArrowRight"), &board_idle),
            ShortcutCommand::BoardNextStep
        );
        assert_eq!(
            resolve_shortcut(&key("1"), &board_idle),
            ShortcutCommand::SwitchWorkspaceTab(WorkspaceTab::Matches)
        );
    }

    #[test]
    fn board_branch_tab_shortcut_guards_overlays_editable_focus_non_us_layouts_and_zero() {
        let board = base_state(ActiveWorkspaceView::CardBoard);

        // Non-US keyboard layouts (e.g., UK Shift+2 = `"`, German Shift+3 = `§`, German Shift+7 = `/`,
        // French AZERTY Shift+1 = `1`) must still resolve via physical `Digit1..Digit9` code.
        for (idx, (sym, code)) in [
            ("1", "Digit1"),
            ("\"", "Digit2"),
            ("£", "Digit3"),
            ("§", "Digit3"),
            ("/", "Digit7"),
        ]
        .iter()
        .enumerate()
        {
            let expected = match *code {
                "Digit1" => 0,
                "Digit2" => 1,
                "Digit3" => 2,
                "Digit7" => 6,
                _ => idx,
            };
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: sym,
                        code,
                        ctrl: false,
                        meta: false,
                        alt: false,
                        shift: true,
                    },
                    &board,
                ),
                ShortcutCommand::BoardSelectBranch(expected),
                "Non-US Shift+{code} (key=`{sym}`) must resolve to BoardSelectBranch({expected})"
            );
        }

        // Shift+0 is outside 1–9 and must be a no-op.
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: ")",
                    code: "Digit0",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &board,
            ),
            ShortcutCommand::None
        );

        // Focusing a button/tab inside Board Playthrough must NOT block Shift+1..9.
        let mut board_btn_focus = board;
        board_btn_focus.active_element_interactive_control = true;
        assert_eq!(
            resolve_shortcut(
                &KeyInput {
                    key: "@",
                    code: "Digit2",
                    ctrl: false,
                    meta: false,
                    alt: false,
                    shift: true,
                },
                &board_btn_focus,
            ),
            ShortcutCommand::BoardSelectBranch(1)
        );

        // Editable inputs and modals must suppress Shift+1..9.
        let shift2 = KeyInput {
            key: "@",
            code: "Digit2",
            ctrl: false,
            meta: false,
            alt: false,
            shift: true,
        };
        let mut board_editable = board;
        board_editable.active_element_editable = true;
        assert_eq!(
            resolve_shortcut(&shift2, &board_editable),
            ShortcutCommand::None
        );

        let mut board_shortcuts_open = board;
        board_shortcuts_open.shortcuts_modal_open = true;
        assert_eq!(
            resolve_shortcut(&shift2, &board_shortcuts_open),
            ShortcutCommand::None
        );

        let mut board_browser_open = board;
        board_browser_open.card_browser_open = true;
        assert_eq!(
            resolve_shortcut(&shift2, &board_browser_open),
            ShortcutCommand::None
        );

        let mut board_expanded_open = board;
        board_expanded_open.expanded_section_open = true;
        assert_eq!(
            resolve_shortcut(&shift2, &board_expanded_open),
            ShortcutCommand::None
        );
    }

    #[test]
    fn bootcamp_routes_allow_global_shortcuts_and_suppress_workspace_shortcuts() {
        use crate::bootcamp_data::BootcampChapterKey;

        let bootcamp_routes = [
            Route::Bootcamp { q: String::new() },
            Route::BootcampChapter {
                chapter: BootcampChapterKey::Glossary,
                q: String::new(),
            },
            Route::BootcampLesson {
                chapter: BootcampChapterKey::Anatomy,
                lesson: "reading-a-monster".to_string(),
                q: String::new(),
            },
        ];

        for route in &bootcamp_routes {
            let view = ActiveWorkspaceView::from_route(route, WorkspaceTab::Board, false);
            assert_eq!(view, ActiveWorkspaceView::Other);
            let state = base_state(view);

            // Global shortcuts still dispatch normally
            assert_eq!(
                resolve_shortcut(&key("/"), &state),
                ShortcutCommand::OpenOrFocusCardBrowser { select_all: false }
            );
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: "k",
                        code: "KeyK",
                        ctrl: true,
                        meta: false,
                        alt: false,
                        shift: false,
                    },
                    &state,
                ),
                ShortcutCommand::OpenOrFocusCardBrowser { select_all: true }
            );
            assert_eq!(
                resolve_shortcut(
                    &KeyInput {
                        key: "k",
                        code: "KeyK",
                        ctrl: false,
                        meta: true,
                        alt: false,
                        shift: false,
                    },
                    &state,
                ),
                ShortcutCommand::OpenOrFocusCardBrowser { select_all: true }
            );
            assert_eq!(
                resolve_shortcut(&key("?"), &state),
                ShortcutCommand::ToggleShortcutsModal
            );

            // Global shortcuts are suppressed when typing in an editable input (e.g. Glossary search)
            let mut editable = state;
            editable.active_element_editable = true;
            assert_eq!(
                resolve_shortcut(&key("/"), &editable),
                ShortcutCommand::None
            );
            assert_eq!(
                resolve_shortcut(&key("?"), &editable),
                ShortcutCommand::None
            );
            assert_eq!(
                resolve_shortcut(&key("Escape"), &editable),
                ShortcutCommand::BlurActiveElement
            );

            // Workspace / Board / Studio shortcuts are completely suppressed on Bootcamp routes
            for suppressed in [
                " ",
                "ArrowLeft",
                "ArrowRight",
                "1",
                "2",
                "3",
                "4",
                "g",
                "m",
                "e",
                "t",
                "x",
            ] {
                assert_eq!(
                    resolve_shortcut(&key(suppressed), &state),
                    ShortcutCommand::None,
                    "key `{suppressed}` must be suppressed on {route:?}"
                );
            }
        }
    }
}
