use crate::app::{AppContext, Route, WorkspaceTab};
use crate::bridge::{
    focus_and_seed_modal_search_input, focus_input_with_select, focus_modal_grid_tile,
    is_active_element_editable, read_modal_grid_focus_state, restore_expanded_section_dialog_focus,
    sleep_ms,
};
use crate::components::card_hover_preview::{clear_hover_card_signal, HoveredCardState};
use crate::components::card_tile::{CardListLoadingView, CardTileVariant, CardTileView};
use crate::components::filter_panel::{CardFilterPanelView, PoolCapabilities};
use crate::components::requirement_drawer::{
    resolve_section_page_cards, vec_set, CachedSectionFilteredCards, SectionPageDisplay,
    SectionPoolOwner,
};
use crate::search_debounce::{SectionSearchDebounceList, SEARCH_DEBOUNCE_MS};
use crate::shortcuts::{is_type_to_search_char, step_grid_focus, GridDirection, GridFocusStep};
use crate::CardSummary;
use dioxus::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::{CardSearchFilter, CardSortField};
use ygo_psct_core::rate_limiter::{GridTiling, MAX_PAGE_DOWNLOAD_CARDS};

/// Boundary page jump command dispatched from the global shortcut bridge to an open
/// `ExpandedSectionModalView` (e.g., when focus dropped outside `#expanded-section-dialog`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpandedPageJump {
    First,
    Last,
}

/// Identifies which workspace tab owns the expanded section modal so routing,
/// ARIA/DOM scope prefixes, and focus restoration target the right trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandedSectionOrigin {
    RelatedCards,
    Archetype,
}

impl ExpandedSectionOrigin {
    #[inline]
    pub const fn scope_prefix(self) -> &'static str {
        match self {
            Self::RelatedCards => "modal-drawer",
            Self::Archetype => "modal-archetype",
        }
    }

    #[inline]
    pub const fn trigger_attr_name(self) -> &'static str {
        match self {
            Self::RelatedCards => "data-expand-section",
            Self::Archetype => "data-expand-archetype",
        }
    }

    #[inline]
    pub const fn workspace_tab(self) -> WorkspaceTab {
        match self {
            Self::RelatedCards => WorkspaceTab::Matches,
            Self::Archetype => WorkspaceTab::Archetype,
        }
    }

    #[inline]
    pub const fn kind_slug(self) -> &'static str {
        match self {
            Self::RelatedCards => "related",
            Self::Archetype => "archetype",
        }
    }
}

/// Pointer-identity wrapper around the per-section filtered card cache so
/// `ExpandedSectionModalView` can share the parent's `RefCell` cache without
/// borrowing or deep-comparing cached card slices during Dioxus prop diffing.
#[derive(Clone)]
pub(crate) struct SharedSectionFilterCache(
    pub(crate) Rc<RefCell<Vec<Option<CachedSectionFilteredCards>>>>,
);

impl SharedSectionFilterCache {
    #[inline]
    pub(crate) fn new() -> Self {
        Self(Rc::new(RefCell::new(Vec::new())))
    }

    #[inline]
    pub(crate) fn inner(&self) -> &RefCell<Vec<Option<CachedSectionFilteredCards>>> {
        &self.0
    }
}

impl PartialEq for SharedSectionFilterCache {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Validates whether an expanded section modal index remains open given tab visibility,
/// global Card Browser overlay state, section count, optional focused-section filter,
/// and whether the target section's unfiltered pool is non-empty.
#[inline]
pub(crate) fn resolve_valid_expanded_section(
    expanded_section: Option<usize>,
    is_visible: bool,
    browse_overlay_open: bool,
    section_count: usize,
    active_focus: Option<usize>,
    target_pool_non_empty: bool,
) -> Option<usize> {
    if !is_visible || browse_overlay_open {
        return None;
    }
    let idx = expanded_section?;
    if idx >= section_count || !target_pool_non_empty {
        return None;
    }
    if let Some(focus_idx) = active_focus {
        if focus_idx != idx {
            return None;
        }
    }
    Some(idx)
}

/// Clamps the expanded modal page size so `1 Hero + modal_page_size <= MAX_PAGE_DOWNLOAD_CARDS`.
#[inline]
pub(crate) fn effective_modal_page_size(modal_tiling: GridTiling) -> usize {
    modal_tiling
        .per_page
        .clamp(1, MAX_PAGE_DOWNLOAD_CARDS.saturating_sub(1))
}

/// Returns `true` only when inline drawer section tiles should actively load artwork.
/// Pauses inline artwork requests whenever the tab is hidden, an expanded section modal is
/// open, or the global Card Browser overlay is open so total page requests stay within
/// `MAX_PAGE_DOWNLOAD_CARDS`.
#[inline]
pub(crate) fn should_load_inline_section_artwork(
    is_visible: bool,
    active_expanded_section: Option<usize>,
    browse_overlay_open: bool,
) -> bool {
    is_visible && active_expanded_section.is_none() && !browse_overlay_open
}

/// Returns `true` only when the inline `CardFilterPanelView` for `section_idx` should be mounted.
/// Skips mounting the obscured inline filter panel while that section is expanded in
/// `ExpandedSectionModalView` so modal pagination never clones/scans or diffs a duplicate hidden
/// filter panel behind the backdrop.
#[inline]
pub(crate) fn should_mount_inline_filter_panel(
    is_filter_open: bool,
    active_expanded_section: Option<usize>,
    section_idx: usize,
) -> bool {
    is_filter_open && active_expanded_section != Some(section_idx)
}

/// Flushes any pending debounced search for `section_idx` and resets its pagination anchor to `0`
/// when a pending draft query is committed. Returns `true` iff a pending search was flushed.
///
/// Called across every expanded-modal dismissal and lifecycle-invalidation path so unmounting
/// `ExpandedSectionModalView` (which drops its component-scoped debounce task) never leaves the
/// parent inline section permanently locked in `is_pending == true`.
#[inline]
pub(crate) fn flush_pending_section_search(
    searches: &mut SectionSearchDebounceList,
    anchors: &mut Vec<usize>,
    section_idx: usize,
) -> bool {
    if searches.is_pending(section_idx) && searches.flush_now(section_idx) {
        vec_set(anchors, section_idx, 0);
        true
    } else {
        false
    }
}

/// Signal wrapper around `flush_pending_section_search` that guards writes with `.peek()` so
/// non-pending dismissals and invalidations never trigger unnecessary Dioxus signal notifications.
#[inline]
pub(crate) fn flush_pending_section_search_signals(
    mut section_searches: Signal<SectionSearchDebounceList>,
    mut section_anchors: Signal<Vec<usize>>,
    section_idx: usize,
) -> bool {
    if section_searches.peek().is_pending(section_idx) {
        flush_pending_section_search(
            &mut section_searches.write(),
            &mut section_anchors.write(),
            section_idx,
        )
    } else {
        false
    }
}

/// Memoizes `(SectionPoolOwner, Rc<[CardSummary]>, PoolCapabilities)` by pointer identity
/// (`SectionPoolOwner::ptr_eq`) so modal pagination, search, and sort re-renders reuse the exact
/// `Rc<[CardSummary]>` and `PoolCapabilities` without cloning card slices or rescanning capabilities.
#[derive(Clone, Default)]
pub(crate) struct MemoizedPoolMetadata {
    cached: Option<(SectionPoolOwner, Rc<[CardSummary]>, PoolCapabilities)>,
}

impl MemoizedPoolMetadata {
    #[inline]
    pub(crate) fn new() -> Self {
        Self { cached: None }
    }

    pub(crate) fn resolve(
        &mut self,
        pool_owner: &SectionPoolOwner,
        precomputed_capabilities: Option<PoolCapabilities>,
    ) -> (Rc<[CardSummary]>, PoolCapabilities) {
        if let Some((cached_owner, cached_rc, cached_caps)) = &self.cached {
            if cached_owner.ptr_eq(pool_owner) {
                return (Rc::clone(cached_rc), *cached_caps);
            }
        }
        let pool_rc = pool_owner.to_summary_rc();
        let caps =
            precomputed_capabilities.unwrap_or_else(|| PoolCapabilities::from_summaries(&pool_rc));
        self.cached = Some((pool_owner.clone(), Rc::clone(&pool_rc), caps));
        (pool_rc, caps)
    }
}

/// Returns `true` when stepping one page forward or backward lands on the pagination boundary
/// that will disable the active navigation button (`‹ Prev` at page `0`, `Next ›` at the last
/// page), requiring focus restoration onto `#expanded-section-dialog` so keyboard shortcuts keep
/// working without dropping focus to `document.body`.
#[inline]
pub(crate) fn should_restore_dialog_focus_after_page_step(
    current_page: usize,
    total_pages: usize,
    step_forward: bool,
) -> bool {
    if step_forward {
        current_page.saturating_add(2) >= total_pages
    } else {
        current_page <= 1
    }
}

/// Computes the new item anchor index when jumping to the first (`Home`) or last (`End`) page,
/// returning `None` if already on that boundary page or if `total_pages <= 1`.
#[inline]
pub(crate) const fn resolve_boundary_page_anchor(
    current_page: usize,
    total_pages: usize,
    page_size: usize,
    jump_last: bool,
) -> Option<usize> {
    if total_pages <= 1 || page_size == 0 {
        return None;
    }
    let target_page = if jump_last { total_pages - 1 } else { 0 };
    if current_page == target_page {
        return None;
    }
    Some(target_page.saturating_mul(page_size))
}

/// Shared, full-viewport overlay modal for expanding any individual card list section
/// from either the Related Cards (`RequirementDrawerView`) or Archetype (`ArchetypeMembershipView`) tab.
///
/// Binds directly to the parent's per-section state signals (`section_anchors`, `section_searches`,
/// `section_filters`, `section_filter_open`, `section_reset_epochs`, `section_filter_cache`) so
/// search text, sort order, facet filters, and card position (`anchor_idx`) stay bidirectionally
/// synchronized on expand and collapse.
#[component]
pub(crate) fn ExpandedSectionModalView(
    origin: ExpandedSectionOrigin,
    section_idx: usize,
    title: String,
    search_placeholder: String,
    #[props(default)] role_badge: Option<&'static str>,
    #[props(default)] kind_badge: Option<&'static str>,
    #[props(default)] ruling_tip: Option<String>,
    #[props(default)] precomputed_capabilities: Option<PoolCapabilities>,
    pool_owner: SectionPoolOwner,
    card_index: Signal<Rc<CardIndex>>,
    popularity_epoch: usize,
    search_query: String,
    current_card_id: u32,
    modal_tiling: GridTiling,
    mut section_anchors: Signal<Vec<usize>>,
    mut section_searches: Signal<SectionSearchDebounceList>,
    mut section_filters: Signal<Vec<CardSearchFilter>>,
    mut section_filter_open: Signal<Vec<bool>>,
    mut section_reset_epochs: Signal<Vec<usize>>,
    section_filter_cache: SharedSectionFilterCache,
    on_close: EventHandler<bool>,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let expanded_page_jump = try_use_context::<Signal<Option<ExpandedPageJump>>>();
    let app_ctx = try_use_context::<AppContext>();
    let pool_metadata_cache = use_hook(|| Rc::new(RefCell::new(MemoizedPoolMetadata::new())));
    let modal_page_meta = use_hook(|| Rc::new(Cell::new((0usize, 1usize, 1usize, false))));
    let dismiss_hover = move || {
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
    };
    let close_modal = move |restore_focus: bool| {
        flush_pending_section_search_signals(section_searches, section_anchors, section_idx);
        dismiss_hover();
        on_close.call(restore_focus);
    };

    let idx_rc = card_index();
    let total_unfiltered = pool_owner.cards().len();
    let modal_page_size = effective_modal_page_size(modal_tiling);
    let target_tab = origin.workspace_tab();
    let kind_slug = origin.kind_slug();

    let (draft_search_val, committed_search_val, is_search_pending) = {
        let searches = section_searches.read();
        (
            searches.draft_query(section_idx).to_string(),
            searches.committed_query(section_idx).to_string(),
            searches.is_pending(section_idx),
        )
    };
    let entry_filter = section_filters
        .read()
        .get(section_idx)
        .cloned()
        .unwrap_or_default();
    let entry_facet_count = entry_filter.total_active_filter_count();
    let has_entry_facets = entry_facet_count > 0;
    let has_entry_sort = entry_filter.has_non_default_sort();
    let (sec_sort_field, sec_sort_dir) = entry_filter.effective_sort();
    let is_filter_open = section_filter_open
        .read()
        .get(section_idx)
        .copied()
        .unwrap_or(false);
    let anchor_idx = section_anchors
        .read()
        .get(section_idx)
        .copied()
        .unwrap_or(0);

    let SectionPageDisplay {
        match_count,
        current_page,
        total_pages,
        has_prev,
        has_next,
        range_start,
        range_end,
        visible_cards,
    } = resolve_section_page_cards(
        pool_owner.clone(),
        section_idx,
        &committed_search_val,
        is_search_pending,
        &entry_filter,
        has_entry_facets,
        has_entry_sort,
        anchor_idx,
        modal_page_size,
        &idx_rc,
        popularity_epoch,
        section_filter_cache.inner(),
    );

    modal_page_meta.set((
        current_page,
        total_pages,
        modal_page_size,
        is_search_pending,
    ));
    let modal_page_meta_for_jump = Rc::clone(&modal_page_meta);
    use_effect(move || {
        let Some(mut jump_sig) = expanded_page_jump else {
            return;
        };
        let Some(jump) = jump_sig() else {
            return;
        };
        jump_sig.set(None);
        let (cur_p, tot_p, page_sz, pending) = modal_page_meta_for_jump.get();
        if pending {
            return;
        }
        if let Some(next_anchor) =
            resolve_boundary_page_anchor(cur_p, tot_p, page_sz, jump == ExpandedPageJump::Last)
        {
            vec_set(&mut section_anchors.write(), section_idx, next_anchor);
        }
    });

    let count_word = if match_count == 1 { "card" } else { "cards" };
    let total_count_word = if total_unfiltered == 1 {
        "card"
    } else {
        "cards"
    };
    let has_any_resettable_state = !draft_search_val.is_empty()
        || !committed_search_val.is_empty()
        || has_entry_facets
        || has_entry_sort;

    let filter_panel_data = if is_filter_open {
        let (pool_rc, caps) = pool_metadata_cache
            .borrow_mut()
            .resolve(&pool_owner, precomputed_capabilities);
        let reset_ep = section_reset_epochs
            .read()
            .get(section_idx)
            .copied()
            .unwrap_or(0);
        Some((pool_rc, caps, reset_ep))
    } else {
        None
    };

    rsx! {
        div {
            id: "expanded-section-overlay-modal",
            class: "search-overlay-backdrop expanded-section-backdrop open",
            "data-expanded-origin": "{kind_slug}",
            "data-expanded-section": "{section_idx}",
            onclick: move |_| {
                close_modal(true);
            },
            div {
                id: "expanded-section-dialog",
                class: "tab-view corpus-browser-box search-overlay-dialog expanded-section-dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "expanded-section-title",
                tabindex: "-1",
                onclick: move |evt| evt.stop_propagation(),
                onkeydown: move |evt| {
                    let mods = evt.modifiers();
                    let no_mods = !mods.ctrl() && !mods.meta() && !mods.alt() && !mods.shift();
                    if !no_mods {
                        return;
                    }
                    match evt.key() {
                        Key::PageUp => {
                            evt.prevent_default();
                            evt.stop_propagation();
                            if !is_search_pending && current_page > 0 {
                                dismiss_hover();
                                if should_restore_dialog_focus_after_page_step(
                                    current_page,
                                    total_pages,
                                    false,
                                ) && !is_active_element_editable()
                                {
                                    restore_expanded_section_dialog_focus();
                                }
                                vec_set(
                                    &mut section_anchors.write(),
                                    section_idx,
                                    (current_page - 1) * modal_page_size,
                                );
                            }
                        }
                        Key::PageDown => {
                            evt.prevent_default();
                            evt.stop_propagation();
                            if !is_search_pending && has_next {
                                dismiss_hover();
                                if should_restore_dialog_focus_after_page_step(
                                    current_page,
                                    total_pages,
                                    true,
                                ) && !is_active_element_editable()
                                {
                                    restore_expanded_section_dialog_focus();
                                }
                                vec_set(
                                    &mut section_anchors.write(),
                                    section_idx,
                                    (current_page + 1) * modal_page_size,
                                );
                            }
                        }
                        Key::Home if !is_active_element_editable() => {
                            evt.prevent_default();
                            evt.stop_propagation();
                            dismiss_hover();
                            if !is_search_pending {
                                if let Some(next_anchor) = resolve_boundary_page_anchor(
                                    current_page,
                                    total_pages,
                                    modal_page_size,
                                    false,
                                ) {
                                    restore_expanded_section_dialog_focus();
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        next_anchor,
                                    );
                                }
                            }
                        }
                        Key::End if !is_active_element_editable() => {
                            evt.prevent_default();
                            evt.stop_propagation();
                            dismiss_hover();
                            if !is_search_pending {
                                if let Some(next_anchor) = resolve_boundary_page_anchor(
                                    current_page,
                                    total_pages,
                                    modal_page_size,
                                    true,
                                ) {
                                    restore_expanded_section_dialog_focus();
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        next_anchor,
                                    );
                                }
                            }
                        }
                        Key::ArrowDown
                            if !is_search_pending
                                && !is_active_element_editable()
                                && focus_modal_grid_tile("expanded-section-card-list", 0, false) =>
                        {
                            evt.prevent_default();
                            evt.stop_propagation();
                            dismiss_hover();
                        }
                        _ => {}
                    }
                },

                div { class: "overlay-header-bar",
                    div { class: "overlay-title-cluster expanded-section-title-cluster",
                        span {
                            id: "expanded-section-title",
                            class: "browser-title",
                            "{title}"
                        }
                        span {
                            id: "expanded-section-count-badge",
                            class: "browser-count-badge",
                            if committed_search_val.trim().is_empty() && !has_entry_facets {
                                if match_count == 0 {
                                    "0 cards"
                                } else {
                                    "Showing {range_start}–{range_end} of {match_count} {count_word}"
                                }
                            } else if match_count == 0 {
                                "0 of {total_unfiltered} {total_count_word}"
                            } else {
                                "Showing {range_start}–{range_end} of {match_count} (from {total_unfiltered})"
                            }
                        }
                        if role_badge.is_some() || kind_badge.is_some() {
                            div { class: "archetype-section-badges",
                                if let Some(role) = role_badge {
                                    span { class: "archetype-role-badge", "{role}" }
                                }
                                if let Some(kind) = kind_badge {
                                    span { class: "archetype-code-badge", "{kind}" }
                                }
                            }
                        }
                    }
                    div { class: "overlay-header-controls",
                        button {
                            r#type: "button",
                            id: "close-expanded-section-modal-btn",
                            class: "overlay-close-btn",
                            onclick: move |_| {
                                close_modal(true);
                            },
                            "✕ Close"
                        }
                    }
                }

                div {
                    class: "similar-cards-toolbar overlay-pagination-toolbar",
                    "data-expanded-toolbar": "{kind_slug}-{section_idx}",
                    div { class: "similar-search-wrap",
                        input {
                            r#type: "search",
                            id: "expanded-section-search-input",
                            class: "similar-search-input",
                            "data-expanded-search": "{section_idx}",
                            autocomplete: "off",
                            autocorrect: "off",
                            autocapitalize: "off",
                            spellcheck: "false",
                            placeholder: "{search_placeholder}",
                            value: "{draft_search_val}",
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
                                        dismiss_hover();
                                        if section_searches.peek().is_pending(section_idx)
                                            && section_searches.write().flush_now(section_idx)
                                        {
                                            vec_set(&mut section_anchors.write(), section_idx, 0);
                                        }
                                    }
                                    Key::ArrowDown => {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        dismiss_hover();
                                        if !is_search_pending {
                                            focus_modal_grid_tile(
                                                "expanded-section-card-list",
                                                0,
                                                false,
                                            );
                                        }
                                    }
                                    Key::PageUp => {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        if !is_search_pending && current_page > 0 {
                                            dismiss_hover();
                                            vec_set(
                                                &mut section_anchors.write(),
                                                section_idx,
                                                (current_page - 1) * modal_page_size,
                                            );
                                        }
                                    }
                                    Key::PageDown => {
                                        evt.prevent_default();
                                        evt.stop_propagation();
                                        if !is_search_pending && has_next {
                                            dismiss_hover();
                                            vec_set(
                                                &mut section_anchors.write(),
                                                section_idx,
                                                (current_page + 1) * modal_page_size,
                                            );
                                        }
                                    }
                                    _ => {}
                                }
                            },
                            oninput: move |evt| {
                                let val = evt.value();
                                dismiss_hover();
                                let token_opt =
                                    section_searches.write().edit(section_idx, &val);
                                if let Some(token) = token_opt {
                                    spawn(async move {
                                        sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                        if !section_searches
                                            .peek()
                                            .can_commit(section_idx, token)
                                        {
                                            return;
                                        }
                                        let did_commit = section_searches
                                            .write()
                                            .commit_if_current(section_idx, token);
                                        if did_commit {
                                            vec_set(
                                                &mut section_anchors.write(),
                                                section_idx,
                                                0,
                                            );
                                        }
                                    });
                                }
                            },
                        }
                        div { class: "mdm-sort-controls-wrap",
                            select {
                                id: "expanded-section-sort-select",
                                class: "mdm-facet-select mdm-sort-select",
                                "data-sort-select": "expanded-{kind_slug}-{section_idx}",
                                "aria-label": "Sort {title} cards by",
                                value: "{sec_sort_field.code()}",
                                onchange: move |evt| {
                                    if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                        dismiss_hover();
                                        if let Some(ctx) = app_ctx {
                                            ctx.request_popularity_load();
                                        }
                                        if section_searches.peek().is_pending(section_idx) {
                                            section_searches.write().flush_now(section_idx);
                                        }
                                        let mut next_f = section_filters
                                            .read()
                                            .get(section_idx)
                                            .cloned()
                                            .unwrap_or_default();
                                        next_f.set_sort_field(next_field);
                                        vec_set(&mut section_filters.write(), section_idx, next_f);
                                        vec_set(&mut section_anchors.write(), section_idx, 0);
                                    }
                                },
                                for &field_opt in CardSortField::ALL {
                                    option {
                                        value: "{field_opt.code()}",
                                        selected: sec_sort_field == field_opt,
                                        "Sort: {field_opt.label()}"
                                    }
                                }
                            }
                            button {
                                r#type: "button",
                                id: "expanded-section-sort-dir-btn",
                                class: "pagination-btn mdm-sort-dir-btn",
                                "data-sort-dir-toggle": "expanded-{kind_slug}-{section_idx}",
                                "data-sort-dir": "{sec_sort_dir.code()}",
                                title: "Toggle ascending / descending sort order",
                                onclick: move |_| {
                                    dismiss_hover();
                                    if let Some(ctx) = app_ctx {
                                        ctx.request_popularity_load();
                                    }
                                    if section_searches.peek().is_pending(section_idx) {
                                        section_searches.write().flush_now(section_idx);
                                    }
                                    let mut next_f = section_filters
                                        .read()
                                        .get(section_idx)
                                        .cloned()
                                        .unwrap_or_default();
                                    next_f.toggle_sort_direction();
                                    vec_set(&mut section_filters.write(), section_idx, next_f);
                                    vec_set(&mut section_anchors.write(), section_idx, 0);
                                },
                                "{sec_sort_dir.button_label()}"
                            }
                        }
                        button {
                            r#type: "button",
                            id: "expanded-section-toggle-filters-btn",
                            class: if is_filter_open || has_entry_facets {
                                "filter-chip mdm-filter-toggle-btn active"
                            } else {
                                "filter-chip mdm-filter-toggle-btn"
                            },
                            "data-expanded-filter-toggle": "{section_idx}",
                            "aria-expanded": "{is_filter_open}",
                            onclick: move |_| {
                                dismiss_hover();
                                vec_set(
                                    &mut section_filter_open.write(),
                                    section_idx,
                                    !is_filter_open,
                                );
                            },
                            if is_filter_open {
                                if entry_facet_count > 0 {
                                    "Hide Filters ({entry_facet_count}) ▴"
                                } else {
                                    "Hide Filters ▴"
                                }
                            } else if entry_facet_count > 0 {
                                "Filters ({entry_facet_count}) ▾"
                            } else {
                                "Filters ▾"
                            }
                        }
                        if has_any_resettable_state {
                            button {
                                r#type: "button",
                                id: "expanded-section-reset-btn",
                                class: "filter-chip mdm-reset-chip",
                                "data-expanded-filter-reset": "{section_idx}",
                                onclick: move |_| {
                                    dismiss_hover();
                                    restore_expanded_section_dialog_focus();
                                    section_searches.write().set_immediate(section_idx, "");
                                    vec_set(
                                        &mut section_filters.write(),
                                        section_idx,
                                        CardSearchFilter::default(),
                                    );
                                    let next_ep = section_reset_epochs
                                        .read()
                                        .get(section_idx)
                                        .copied()
                                        .unwrap_or(0)
                                        + 1;
                                    vec_set(
                                        &mut section_reset_epochs.write(),
                                        section_idx,
                                        next_ep,
                                    );
                                    vec_set(&mut section_anchors.write(), section_idx, 0);
                                },
                                "✕ Reset"
                            }
                        }
                    }

                    div {
                        class: "similar-pagination-controls",
                        id: "expanded-section-pagination-controls",
                        button {
                            r#type: "button",
                            id: "expanded-section-page-prev",
                            class: "pagination-btn pagination-prev",
                            "data-page-action": "prev",
                            disabled: is_search_pending || !has_prev,
                            onclick: move |_| {
                                if !is_search_pending && current_page > 0 {
                                    dismiss_hover();
                                    if should_restore_dialog_focus_after_page_step(
                                        current_page,
                                        total_pages,
                                        false,
                                    ) {
                                        restore_expanded_section_dialog_focus();
                                    }
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        (current_page - 1) * modal_page_size,
                                    );
                                }
                            },
                            "‹ Prev"
                        }
                        span {
                            class: "pagination-info",
                            id: "expanded-section-page-info",
                            "data-page-current": "{current_page + 1}",
                            "data-page-total": "{total_pages}",
                            "data-page-size": "{modal_page_size}",
                            "data-anchor-index": "{anchor_idx}",
                            "Page {current_page + 1} / {total_pages}"
                        }
                        button {
                            r#type: "button",
                            id: "expanded-section-page-next",
                            class: "pagination-btn pagination-next",
                            "data-page-action": "next",
                            disabled: is_search_pending || !has_next,
                            onclick: move |_| {
                                if !is_search_pending && has_next {
                                    dismiss_hover();
                                    if should_restore_dialog_focus_after_page_step(
                                        current_page,
                                        total_pages,
                                        true,
                                    ) {
                                        restore_expanded_section_dialog_focus();
                                    }
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        (current_page + 1) * modal_page_size,
                                    );
                                }
                            },
                            "Next ›"
                        }
                    }
                }

                if let Some((pool_rc, caps, sec_reset_ep)) = filter_panel_data {
                    CardFilterPanelView {
                        filter: entry_filter.clone(),
                        section_idx: Some(section_idx),
                        scope_prefix: Some(origin.scope_prefix()),
                        panel_id_override: Some("expanded-section-facet-panel"),
                        modal_mode: true,
                        capabilities: caps,
                        card_index: Some(card_index),
                        pool_cards: Some(pool_rc),
                        reset_epoch: sec_reset_ep,
                        on_change: move |next_filter: CardSearchFilter| {
                            dismiss_hover();
                            if section_searches.peek().is_pending(section_idx) {
                                section_searches.write().flush_now(section_idx);
                            }
                            vec_set(&mut section_filters.write(), section_idx, next_filter);
                            vec_set(&mut section_anchors.write(), section_idx, 0);
                        },
                    }
                }

                if let Some(tip) = ruling_tip {
                    div {
                        class: "ruling-tip-banner expanded-section-ruling-tip",
                        "{tip}"
                    }
                }

                div {
                    class: "card-list mdm-card-grid",
                    id: "expanded-section-card-list",
                    role: "listbox",
                    "aria-label": "{title} Card List",
                    "aria-busy": "{is_search_pending}",
                    "data-grid-cols": "{modal_tiling.cols}",
                    "data-grid-rows": "{modal_tiling.rows}",
                    "data-page-size": "{modal_page_size}",
                    "data-anchor-index": "{anchor_idx}",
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
                                dismiss_hover();
                                if is_search_pending {
                                    return;
                                }
                                let (active_opt, total, live_cols) =
                                    read_modal_grid_focus_state("expanded-section-card-list")
                                        .unwrap_or((None, 0, modal_tiling.cols));
                                let current_idx = active_opt.unwrap_or(0);
                                let cols = if live_cols > 0 {
                                    live_cols
                                } else {
                                    modal_tiling.cols
                                };
                                match step_grid_focus(current_idx, total, cols, dir) {
                                    GridFocusStep::FocusTile(next_idx) => {
                                        focus_modal_grid_tile(
                                            "expanded-section-card-list",
                                            next_idx,
                                            false,
                                        );
                                    }
                                    GridFocusStep::ReturnToSearch => {
                                        focus_input_with_select(
                                            "expanded-section-search-input",
                                            false,
                                        );
                                    }
                                    GridFocusStep::Stay => {}
                                }
                                return;
                            }
                            if evt.key() == Key::PageUp {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if !is_search_pending && current_page > 0 {
                                    dismiss_hover();
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        (current_page - 1) * modal_page_size,
                                    );
                                    focus_modal_grid_tile("expanded-section-card-list", 0, true);
                                }
                                return;
                            }
                            if evt.key() == Key::PageDown {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if !is_search_pending && has_next {
                                    dismiss_hover();
                                    vec_set(
                                        &mut section_anchors.write(),
                                        section_idx,
                                        (current_page + 1) * modal_page_size,
                                    );
                                    focus_modal_grid_tile("expanded-section-card-list", 0, true);
                                }
                                return;
                            }
                            if evt.key() == Key::Home {
                                evt.prevent_default();
                                evt.stop_propagation();
                                dismiss_hover();
                                if !is_search_pending {
                                    if let Some(next_anchor) = resolve_boundary_page_anchor(
                                        current_page,
                                        total_pages,
                                        modal_page_size,
                                        false,
                                    ) {
                                        vec_set(
                                            &mut section_anchors.write(),
                                            section_idx,
                                            next_anchor,
                                        );
                                        focus_modal_grid_tile(
                                            "expanded-section-card-list",
                                            0,
                                            true,
                                        );
                                    }
                                }
                                return;
                            }
                            if evt.key() == Key::End {
                                evt.prevent_default();
                                evt.stop_propagation();
                                dismiss_hover();
                                if !is_search_pending {
                                    if let Some(next_anchor) = resolve_boundary_page_anchor(
                                        current_page,
                                        total_pages,
                                        modal_page_size,
                                        true,
                                    ) {
                                        vec_set(
                                            &mut section_anchors.write(),
                                            section_idx,
                                            next_anchor,
                                        );
                                        focus_modal_grid_tile(
                                            "expanded-section-card-list",
                                            0,
                                            true,
                                        );
                                    }
                                }
                                return;
                            }
                        }
                        if let Key::Character(ref s) = evt.key() {
                            if let Some(ch) = is_type_to_search_char(s) {
                                evt.prevent_default();
                                evt.stop_propagation();
                                dismiss_hover();
                                let mut next_val = section_searches
                                    .peek()
                                    .draft_query(section_idx)
                                    .to_string();
                                next_val.push(ch);
                                focus_and_seed_modal_search_input(
                                    "expanded-section-search-input",
                                    &next_val,
                                );
                                let token_opt =
                                    section_searches.write().edit(section_idx, &next_val);
                                if let Some(token) = token_opt {
                                    spawn(async move {
                                        sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                        if !section_searches
                                            .peek()
                                            .can_commit(section_idx, token)
                                        {
                                            return;
                                        }
                                        let did_commit = section_searches
                                            .write()
                                            .commit_if_current(section_idx, token);
                                        if did_commit {
                                            vec_set(
                                                &mut section_anchors.write(),
                                                section_idx,
                                                0,
                                            );
                                        }
                                    });
                                }
                            }
                        }
                    },
                    if is_search_pending {
                        CardListLoadingView {}
                    } else if visible_cards.is_empty() {
                        div { class: "card-list-empty",
                            if committed_search_val.trim().is_empty() {
                                "No matching cards found for this filter."
                            } else {
                                "No cards match \"{committed_search_val}\"."
                            }
                        }
                    } else {
                        for c in visible_cards {
                            {
                                let cid = c.id;
                                let is_selected = current_card_id == cid;
                                let q_for_tile = search_query.clone();
                                rsx! {
                                    CardTileView {
                                        key: "expanded-{kind_slug}-{section_idx}-{cid}",
                                        card: c,
                                        variant: CardTileVariant::CorpusList { is_selected },
                                        load_artwork: true,
                                        to: Route::CardTab {
                                            card_id: cid,
                                            tab: target_tab,
                                            q: q_for_tile,
                                        },
                                        on_select: move |id| {
                                            close_modal(false);
                                            if let Some(handler) = &on_select_card {
                                                handler.call(id);
                                            }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_debounce::SectionSearchDebounceList;
    use ygo_psct_core::rate_limiter::{
        compute_drawer_section_tiling, compute_explorer_grid_tiling, compute_retiled_page,
        paginate_items, MAX_DRAWER_TOTAL_CARDS, MAX_PAGE_DOWNLOAD_CARDS,
    };

    #[test]
    fn place_preserving_anchor_retiling_between_inline_and_expanded_modal() {
        let items: Vec<u32> = (1000..1125).collect();
        // Multi-section inline drawer on a 1080p desktop (e.g., 8 sections -> 2 rows of 7 = 14 cards/page)
        // vs full-viewport expanded modal (1246px wide, 855px available grid height -> 4 rows of 7 = 28 cards/page)
        let inline_tiling = compute_drawer_section_tiling(1200.0, 8, MAX_DRAWER_TOTAL_CARDS);
        let modal_tiling = compute_explorer_grid_tiling(1246.0, 855.0);
        let modal_page_size = effective_modal_page_size(modal_tiling);

        assert!(
            modal_page_size > inline_tiling.per_page,
            "expanded modal ({modal_page_size}) should display more cards per page than cramped multi-section inline drawer ({})",
            inline_tiling.per_page
        );

        // User starts on inline page 3 -> anchor_idx = 3 * inline_per_page
        let inline_anchor = 3 * inline_tiling.per_page;
        let anchor_card_id = items[inline_anchor];

        // Expanding into the modal maps anchor_idx to the modal page containing that exact card
        let modal_page = compute_retiled_page(inline_anchor, modal_page_size, items.len());
        let modal_slice = paginate_items(&items, modal_page, modal_page_size);
        assert!(
            modal_slice.items.contains(&anchor_card_id),
            "expanded modal page {modal_page} must contain inline anchor card {anchor_card_id}"
        );

        // Closing without paginating preserves the exact inline page and anchor
        let restored_inline_page =
            compute_retiled_page(inline_anchor, inline_tiling.per_page, items.len());
        assert_eq!(restored_inline_page, 3);
        let restored_inline_slice =
            paginate_items(&items, restored_inline_page, inline_tiling.per_page);
        assert_eq!(restored_inline_slice.items[0], anchor_card_id);

        // Paginating forward inside the modal advances anchor_idx to the start of the next modal page
        let next_modal_page = (modal_page + 1).min(modal_slice.total_pages.saturating_sub(1));
        let next_anchor = next_modal_page * modal_page_size;
        let next_modal_slice = paginate_items(&items, next_modal_page, modal_page_size);
        let modal_first_card = next_modal_slice.items[0];

        // Collapsing back to inline retiles cleanly so the modal page's anchor card is visible inline
        let collapsed_inline_page =
            compute_retiled_page(next_anchor, inline_tiling.per_page, items.len());
        let collapsed_inline_slice =
            paginate_items(&items, collapsed_inline_page, inline_tiling.per_page);
        assert!(
            collapsed_inline_slice.items.contains(&modal_first_card),
            "collapsed inline page {collapsed_inline_page} must contain modal anchor card {modal_first_card}"
        );

        // Also verify retiling when a short viewport modal has a smaller page size than inline
        let short_modal_size =
            effective_modal_page_size(compute_explorer_grid_tiling(1246.0, 575.0));
        let short_page = compute_retiled_page(next_anchor, short_modal_size, items.len());
        let short_slice = paginate_items(&items, short_page, short_modal_size);
        assert!(short_slice.items.contains(&modal_first_card));
    }

    #[test]
    fn retiling_handles_last_page_single_item_and_zero_result_boundaries() {
        let modal_page_size =
            effective_modal_page_size(compute_explorer_grid_tiling(1246.0, 575.0));

        // 0-result filtered query
        assert_eq!(compute_retiled_page(42, modal_page_size, 0), 0);
        let empty_slice = paginate_items::<u32>(&[], 0, modal_page_size);
        assert_eq!(empty_slice.page, 0);
        assert_eq!(empty_slice.total_pages, 1);
        assert!(!empty_slice.has_prev && !empty_slice.has_next);
        assert!(empty_slice.items.is_empty());

        // 1-result query with stale large anchor_idx
        let single = [46986414u32];
        let p_single = compute_retiled_page(99, modal_page_size, single.len());
        assert_eq!(p_single, 0);
        let single_slice = paginate_items(&single, p_single, modal_page_size);
        assert_eq!(single_slice.items, vec![46986414u32]);
        assert_eq!(single_slice.display_start, 1);
        assert_eq!(single_slice.display_end, 1);
        assert!(!single_slice.has_prev && !single_slice.has_next);

        // Last-page anchor when total items is not a multiple of page size
        let total = modal_page_size * 2 + 3;
        let items: Vec<usize> = (0..total).collect();
        let last_anchor = total - 1;
        let last_page = compute_retiled_page(last_anchor, modal_page_size, total);
        let last_slice = paginate_items(&items, last_page, modal_page_size);
        assert_eq!(last_page, 2);
        assert_eq!(last_slice.items.len(), 3);
        assert!(last_slice.items.contains(&last_anchor));
        assert!(last_slice.has_prev && !last_slice.has_next);
    }

    #[test]
    fn expanded_section_lifecycle_invalidation_and_state_sync_invariants() {
        // Valid open state when tab visible, Card Browser closed, index in bounds, pool non-empty
        assert_eq!(
            resolve_valid_expanded_section(Some(1), true, false, 3, None, true),
            Some(1)
        );
        // Valid when Archetype focus matches expanded section
        assert_eq!(
            resolve_valid_expanded_section(Some(1), true, false, 3, Some(1), true),
            Some(1)
        );
        // Auto-closes when parent tab is hidden
        assert_eq!(
            resolve_valid_expanded_section(Some(1), false, false, 3, None, true),
            None
        );
        // Auto-closes when global Card Browser modal opens
        assert_eq!(
            resolve_valid_expanded_section(Some(1), true, true, 3, None, true),
            None
        );
        // Auto-closes when section count shrinks past expanded index (e.g., active_query / card change)
        assert_eq!(
            resolve_valid_expanded_section(Some(2), true, false, 2, None, true),
            None
        );
        // Auto-closes when focused archetype switches to a different section
        assert_eq!(
            resolve_valid_expanded_section(Some(1), true, false, 3, Some(0), true),
            None
        );
        // Auto-closes when underlying unfiltered section pool is empty
        assert_eq!(
            resolve_valid_expanded_section(Some(0), true, false, 1, None, false),
            None
        );

        // Bidirectional state vectors preserve edits made while expanded across collapse
        let mut anchors = Vec::new();
        let mut searches = SectionSearchDebounceList::new();
        let mut filters = Vec::new();
        let mut filter_open = Vec::new();

        searches.set_immediate(1, "Magician");
        let mut next_filter = CardSearchFilter::default();
        next_filter.set_sort_field(CardSortField::Atk);
        vec_set(&mut filters, 1, next_filter);
        vec_set(&mut filter_open, 1, true);
        vec_set(&mut anchors, 1, 21);

        assert_eq!(searches.committed_query(1), "Magician");
        assert_eq!(filters[1].effective_sort().0, CardSortField::Atk);
        assert!(filter_open[1]);
        assert_eq!(anchors[1], 21);
    }

    #[test]
    fn expanded_modal_artwork_download_budget_respects_hard_cap() {
        assert!(should_load_inline_section_artwork(true, None, false));
        assert!(!should_load_inline_section_artwork(true, Some(0), false));
        assert!(!should_load_inline_section_artwork(true, None, true));
        assert!(!should_load_inline_section_artwork(false, None, false));

        for (w, h) in [
            (320.0, 480.0),
            (768.0, 1024.0),
            (1246.0, 575.0),
            (2400.0, 1440.0),
            (10000.0, 10000.0),
        ] {
            let tiling = compute_explorer_grid_tiling(w, h);
            let modal_page_size = effective_modal_page_size(tiling);
            assert!(modal_page_size >= 1);
            // Inline tiles pause artwork loading while expanded, so active downloads = 1 Hero + modal page
            let inline_loads_while_expanded =
                should_load_inline_section_artwork(true, Some(0), false);
            let active_when_expanded = 1
                + modal_page_size
                + if inline_loads_while_expanded {
                    MAX_DRAWER_TOTAL_CARDS
                } else {
                    0
                };
            assert!(
                active_when_expanded <= MAX_PAGE_DOWNLOAD_CARDS,
                "active artwork budget ({active_when_expanded}) must stay <= {MAX_PAGE_DOWNLOAD_CARDS} for ({w}x{h})"
            );
            let inline_loads_when_collapsed = should_load_inline_section_artwork(true, None, false);
            let active_when_inline = 1 + if inline_loads_when_collapsed {
                MAX_DRAWER_TOTAL_CARDS
            } else {
                0
            };
            assert!(active_when_inline <= MAX_PAGE_DOWNLOAD_CARDS);
        }
    }

    #[test]
    fn flushing_pending_search_on_modal_close_and_invalidation_clears_loading_state_and_resets_anchor(
    ) {
        let mut searches = SectionSearchDebounceList::new();
        let mut anchors = vec![0, 14, 28];

        // User starts typing inside expanded modal for section 2 while on page 2 (anchor = 28)
        let pending_token = searches
            .edit(2, "Dark Magician")
            .expect("non-empty edit schedules debounce token");
        assert!(searches.is_pending(2));
        assert_eq!(searches.draft_query(2), "Dark Magician");
        assert_eq!(searches.committed_query(2), "");

        // Closing or invalidating the modal before the 200ms debounce timer fires must flush
        // the pending query immediately, invalidate the stale token, and reset anchor to 0.
        assert!(flush_pending_section_search(&mut searches, &mut anchors, 2));
        assert!(
            !searches.is_pending(2),
            "parent inline section must never remain stuck in pending/loading state after modal unmount"
        );
        assert_eq!(searches.committed_query(2), "Dark Magician");
        assert!(!searches.can_commit(2, pending_token));
        assert_eq!(anchors[2], 0);
        // Unrelated section anchors remain untouched
        assert_eq!(anchors[1], 14);

        // Calling flush again when nothing is pending is a no-op and preserves anchor position
        vec_set(&mut anchors, 2, 24);
        assert!(!flush_pending_section_search(
            &mut searches,
            &mut anchors,
            2
        ));
        assert_eq!(anchors[2], 24);
        assert!(!searches.is_pending(2));
    }

    #[test]
    fn memoized_pool_metadata_reuses_rc_and_capabilities_across_renders_and_skips_obscured_inline_panel(
    ) {
        use crate::ResolvedRequirementSet;
        use ygo_psct_core::query::{CardCategoryFilter, CardQuery};
        use ygo_psct_core::types::CardType;

        let make_card = |id: u32, name: &str, card_type: CardType| CardSummary {
            id,
            name: name.to_string(),
            card_type_bits: card_type.bits(),
            attribute_bits: 0,
            race_bits: 0,
            level: 4,
            scale: None,
            atk: 1800,
            def: 1200,
            setcode: 0,
            art: None,
            release_date: 0,
        };

        let sets: Rc<[ResolvedRequirementSet]> = Rc::from(vec![
            ResolvedRequirementSet {
                label: "Monsters".to_string(),
                rule_note: String::new(),
                query: CardQuery::Category(CardCategoryFilter::Monster),
                cards: vec![make_card(1, "Alpha", CardType::MONSTER | CardType::EFFECT)],
            },
            ResolvedRequirementSet {
                label: "Spells".to_string(),
                rule_note: String::new(),
                query: CardQuery::Category(CardCategoryFilter::Spell),
                cards: vec![make_card(2, "Beta", CardType::SPELL)],
            },
        ]);

        let owner_0 = SectionPoolOwner::RequirementSets(Rc::clone(&sets), 0);
        let owner_0_clone = SectionPoolOwner::RequirementSets(Rc::clone(&sets), 0);
        let owner_1 = SectionPoolOwner::RequirementSets(Rc::clone(&sets), 1);

        let mut cache = MemoizedPoolMetadata::new();
        let (rc_first, caps_first) = cache.resolve(&owner_0, None);
        let (rc_second, caps_second) = cache.resolve(&owner_0_clone, None);
        assert!(
            Rc::ptr_eq(&rc_first, &rc_second),
            "repeated modal renders with identical SectionPoolOwner must reuse the exact Rc<[CardSummary]>"
        );
        assert_eq!(caps_first, caps_second);
        assert!(caps_first.has_monsters && !caps_first.has_spells);

        // Switching section index invalidates the memoized entry and recomputes capabilities
        let (rc_next, caps_next) = cache.resolve(&owner_1, None);
        assert!(!Rc::ptr_eq(&rc_first, &rc_next));
        assert!(caps_next.has_spells && !caps_next.has_monsters);

        // SummarySlice pools reuse the caller's Rc without copying
        let direct_slice: Rc<[CardSummary]> = Rc::from(vec![make_card(3, "Gamma", CardType::TRAP)]);
        let summary_owner = SectionPoolOwner::SummarySlice(Rc::clone(&direct_slice));
        let (rc_summary, caps_summary) = cache.resolve(&summary_owner, None);
        assert!(Rc::ptr_eq(&direct_slice, &rc_summary));
        assert!(caps_summary.has_traps && !caps_summary.has_monsters);

        // Inline filter panel skips mounting for the actively expanded section only
        assert!(!should_mount_inline_filter_panel(true, Some(2), 2));
        assert!(should_mount_inline_filter_panel(true, None, 2));
        assert!(should_mount_inline_filter_panel(true, Some(1), 2));
        assert!(!should_mount_inline_filter_panel(false, None, 2));
        assert!(!should_mount_inline_filter_panel(false, Some(2), 2));
    }

    #[test]
    fn expanded_section_modal_css_and_shared_component_invariants() {
        let css = include_str!("../../../../web/styles.css");
        let drawer_src = include_str!("requirement_drawer.rs");

        // Shared modal component is instantiated from both RequirementDrawerView and ArchetypeMembershipView
        assert_eq!(
            drawer_src.matches("ExpandedSectionModalView {").count(),
            2,
            "Both RequirementDrawerView and ArchetypeMembershipView must reuse ExpandedSectionModalView"
        );
        assert!(
            drawer_src.contains("data-expand-section")
                && drawer_src.contains("data-expand-archetype"),
            "Both Related Cards and Archetype headers must expose Full View modal trigger buttons"
        );
        assert_eq!(
            drawer_src.matches("span { \"Full View\" }").count(),
            2,
            "Both Related Cards and Archetype modal triggers must be labeled \"Full View\""
        );
        assert_eq!(
            drawer_src.matches("span { \"Expand\" }").count(),
            2,
            "Both Related Cards and Archetype bottom bars must label the inline vertical control \"Expand\""
        );
        assert_eq!(
            drawer_src.matches("span { \"Collapse\" }").count(),
            2,
            "Both Related Cards and Archetype bottom bars must provide an inline \"Collapse\" action"
        );
        assert!(
            drawer_src.contains("data-inline-expand-section")
                && drawer_src.contains("data-inline-collapse-section")
                && drawer_src.contains("data-inline-expand-archetype")
                && drawer_src.contains("data-inline-collapse-archetype"),
            "Both drawers must expose distinct inline expand/collapse attributes separate from modal triggers"
        );
        assert!(
            !drawer_src.contains("filter-chip section-inline-expand-btn")
                && !drawer_src.contains("filter-chip section-inline-collapse-btn"),
            "Inline expand/collapse footer controls must render as a seamless bottom strip without pill filter-chip chrome"
        );
        assert!(
            !css.contains(".section-inline-expand-btn + .section-inline-collapse-btn"),
            "Binary inline expand/collapse strip must never include dual-button split-bar CSS"
        );
        assert_eq!(
            drawer_src.matches("if section_plan.is_expanded {").count(),
            2,
            "Both Related Cards and Archetype footers must enforce mutually exclusive binary if/else rendering for Collapse vs Expand"
        );
        assert!(
            !drawer_src.contains("title: \"Expand to full view\""),
            "Modal trigger tooltip must not conflate Full View with inline Expand"
        );

        // Stacking context lift ensures expanded section modal paints above sticky .topbar (z-index: 100)
        // and below .card-hover-preview (z-index: 250)
        assert!(
            css.contains(".right-stage-container:has(.expanded-section-backdrop.open)"),
            "styles.css must lift .right-stage-container stacking context when expanded modal is open"
        );

        // Expanded modal mirrors responsive toolbar & facet panel rules without resting will-change/animation bloat
        assert!(
            css.contains("#expanded-section-dialog .overlay-pagination-toolbar")
                && css.contains("#expanded-section-facet-panel"),
            "styles.css must include responsive overlay toolbar and facet-panel rules for #expanded-section-dialog"
        );
        // Compact landscape mobile (`@media (max-width: 640px) and (max-height: 520px)`) must mirror all 5 toolbar rules
        let compact_landscape_header = "@media (max-width: 640px) and (max-height: 520px) {";
        let mut search_from = 0usize;
        let mut compact_toolbar_block: Option<&str> = None;
        while let Some(rel) = css[search_from..].find(compact_landscape_header) {
            let start = search_from + rel;
            let body_start = start + compact_landscape_header.len();
            let mut depth = 1usize;
            let mut end = css.len();
            for (idx, ch) in css[body_start..].char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = body_start + idx + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let block = &css[start..end];
            if block.contains("#view-corpus .overlay-pagination-toolbar") {
                compact_toolbar_block = Some(block);
                break;
            }
            search_from = end;
        }
        let compact_block = compact_toolbar_block.expect(
            "styles.css must define compact landscape media block for .overlay-pagination-toolbar",
        );
        for selector in [
            "#expanded-section-dialog .overlay-pagination-toolbar {",
            "#expanded-section-dialog .overlay-pagination-toolbar .similar-search-input {",
            "#expanded-section-dialog .overlay-pagination-toolbar .mdm-sort-select {",
            "#expanded-section-dialog .overlay-pagination-toolbar .pagination-btn {",
            "#expanded-section-dialog .overlay-pagination-toolbar .pagination-info {",
        ] {
            assert!(
                compact_block.contains(selector),
                "compact landscape media block must mirror `{selector}` for 22px mobile toolbar parity"
            );
        }
        assert!(
            !css.contains(".expanded-section-dialog {\n  will-change")
                && !css.contains(".expanded-section-backdrop {\n  will-change"),
            "expanded section modal must not promote idle layers with resting will-change"
        );
    }

    #[test]
    fn boundary_page_step_focus_restoration_triggers_only_when_button_will_disable() {
        // 2-page section: stepping from page 0 -> 1 disables Next; stepping from page 1 -> 0 disables Prev
        assert!(should_restore_dialog_focus_after_page_step(0, 2, true));
        assert!(should_restore_dialog_focus_after_page_step(1, 2, false));

        // 4-page section: middle steps keep their buttons enabled; boundary steps restore dialog focus
        assert!(!should_restore_dialog_focus_after_page_step(0, 4, true));
        assert!(!should_restore_dialog_focus_after_page_step(1, 4, true));
        assert!(should_restore_dialog_focus_after_page_step(2, 4, true));

        assert!(!should_restore_dialog_focus_after_page_step(3, 4, false));
        assert!(!should_restore_dialog_focus_after_page_step(2, 4, false));
        assert!(should_restore_dialog_focus_after_page_step(1, 4, false));
    }

    #[test]
    fn boundary_page_anchor_computes_first_and_last_page_for_home_and_end() {
        // Multi-page section (5 pages x 20 cards)
        assert_eq!(resolve_boundary_page_anchor(0, 5, 20, false), None);
        assert_eq!(resolve_boundary_page_anchor(0, 5, 20, true), Some(80));
        assert_eq!(resolve_boundary_page_anchor(2, 5, 20, false), Some(0));
        assert_eq!(resolve_boundary_page_anchor(2, 5, 20, true), Some(80));
        assert_eq!(resolve_boundary_page_anchor(4, 5, 20, false), Some(0));
        assert_eq!(resolve_boundary_page_anchor(4, 5, 20, true), None);

        // Single-page or degenerate inputs never jump
        assert_eq!(resolve_boundary_page_anchor(0, 1, 20, false), None);
        assert_eq!(resolve_boundary_page_anchor(0, 1, 20, true), None);
        assert_eq!(resolve_boundary_page_anchor(0, 0, 20, true), None);
        assert_eq!(resolve_boundary_page_anchor(0, 5, 0, true), None);
    }
}
