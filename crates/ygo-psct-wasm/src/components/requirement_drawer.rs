use crate::app::{AppContext, Route, WorkspaceTab};
use crate::bridge::{
    focus_expanded_section_modal, focus_inline_section_control,
    restore_expanded_section_trigger_focus, sleep_ms,
};
use crate::components::card_hover_preview::{clear_hover_card_signal, HoveredCardState};
use crate::components::card_tile::{CardListLoadingView, CardTileVariant, CardTileView};
use crate::components::expanded_section_modal::{
    flush_pending_section_search_signals, resolve_valid_expanded_section,
    should_load_inline_section_artwork, should_mount_inline_filter_panel, ExpandedSectionModalView,
    ExpandedSectionOrigin, SharedSectionFilterCache,
};
use crate::components::filter_panel::{CardFilterPanelView, PoolCapabilities};
use crate::components::ActiveRequirementQuery;
use crate::search_debounce::{SectionSearchDebounceList, SEARCH_DEBOUNCE_MS};
use crate::{CardSummary, ResolvedRequirementSet};
use dioxus::prelude::*;
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
pub use ygo_psct_core::pool_filter::{
    filter_similar_cards, filter_similar_cards_refs, filter_similar_cards_with_facets,
};
use ygo_psct_core::query::{CardSearchFilter, CardSortField};
use ygo_psct_core::rate_limiter::{
    compute_explorer_grid_tiling, compute_grid_columns, compute_inline_expanded_drawer_tilings,
    compute_retiled_page, paginate_items, GridTiling, InlineExpandedSectionPlan, CARD_GRID_GAP_PX,
    CARD_GRID_MIN_TILE_WIDTH_PX, DEFAULT_DRAWER_GRID_WIDTH_PX, DEFAULT_EXPLORER_GRID_WIDTH_PX,
    DEFAULT_VIEWPORT_HEIGHT_PX, MAX_DRAWER_TOTAL_CARDS, MAX_INLINE_EXPANDED_DRAWER_CARDS,
    MAX_PAGE_DOWNLOAD_CARDS,
};
pub use ygo_psct_core::requirements::{
    expand_requirements_for_drawer, extract_primary_archetype_setcode, format_friendly_group_title,
    friendly_ruling_tip, query_mentions_archetype_or_setcode,
};
use ygo_psct_core::types::CardData;

#[inline]
pub(crate) fn vec_set<T: Default>(vec: &mut Vec<T>, idx: usize, val: T) {
    if idx >= vec.len() {
        vec.resize_with(idx + 1, T::default);
    }
    vec[idx] = val;
}

/// Formats the drawer subtitle's per-page summary from resolved per-section tiling plans.
/// Returns `"{n} per page"` when all visible sections share the same page size, or
/// `"{min}–{max} per page"` when one or more sections are expanded inline.
pub(crate) fn format_drawer_per_page_summary(plans: &[InlineExpandedSectionPlan]) -> String {
    let mut min_pp = usize::MAX;
    let mut max_pp = 0usize;
    for plan in plans {
        let pp = plan.effective_tiling.per_page;
        if pp < min_pp {
            min_pp = pp;
        }
        if pp > max_pp {
            max_pp = pp;
        }
    }
    if min_pp > max_pp {
        return "0 per page".to_string();
    }
    if min_pp == max_pp {
        format!("{min_pp} per page")
    } else {
        format!("{min_pp}–{max_pp} per page")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InlineFocusHandoffTarget {
    pub(crate) primary_attr: &'static str,
    pub(crate) fallback_attr: &'static str,
}

/// Resolves the focus-handoff target when clicking inline `Expand` toggles the section open,
/// unmounting `Expand` and mounting `Collapse` so focus and `X` stay scoped to this section.
#[inline]
pub(crate) const fn resolve_inline_expand_focus_handoff(
    origin: ExpandedSectionOrigin,
) -> InlineFocusHandoffTarget {
    let (primary_attr, fallback_attr) = match origin {
        ExpandedSectionOrigin::RelatedCards => {
            ("data-inline-collapse-section", "data-expand-section")
        }
        ExpandedSectionOrigin::Archetype => {
            ("data-inline-collapse-archetype", "data-expand-archetype")
        }
    };
    InlineFocusHandoffTarget {
        primary_attr,
        fallback_attr,
    }
}

/// Resolves the focus-handoff target when clicking inline `Collapse` unmounts the `Collapse`
/// button: prefers the section's `Expand` button if it will be rendered, otherwise its `Full View`
/// trigger so keyboard flow and `X` stay scoped to the active section.
#[inline]
pub(crate) const fn resolve_inline_collapse_focus_handoff(
    origin: ExpandedSectionOrigin,
    plan: InlineExpandedSectionPlan,
    match_count: usize,
) -> InlineFocusHandoffTarget {
    let (expand_attr, full_view_attr) = match origin {
        ExpandedSectionOrigin::RelatedCards => {
            ("data-inline-expand-section", "data-expand-section")
        }
        ExpandedSectionOrigin::Archetype => {
            ("data-inline-expand-archetype", "data-expand-archetype")
        }
    };
    if plan.drawer_can_expand && match_count > plan.base_tiling.per_page {
        InlineFocusHandoffTarget {
            primary_attr: expand_attr,
            fallback_attr: full_view_attr,
        }
    } else {
        InlineFocusHandoffTarget {
            primary_attr: full_view_attr,
            fallback_attr: full_view_attr,
        }
    }
}

#[derive(Clone)]
pub(crate) enum SectionPoolOwner {
    RequirementSets(Rc<[ResolvedRequirementSet]>, usize),
    SummarySlice(Rc<[CardSummary]>),
}

impl SectionPoolOwner {
    #[inline]
    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::RequirementSets(a, a_idx), Self::RequirementSets(b, b_idx)) => {
                a_idx == b_idx && Rc::ptr_eq(a, b)
            }
            (Self::SummarySlice(a), Self::SummarySlice(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    #[inline]
    pub(crate) fn cards(&self) -> &[CardSummary] {
        match self {
            Self::RequirementSets(sets, idx) => {
                sets.get(*idx).map(|s| s.cards.as_slice()).unwrap_or(&[])
            }
            Self::SummarySlice(cards) => cards,
        }
    }

    #[inline]
    pub(crate) fn to_summary_rc(&self) -> Rc<[CardSummary]> {
        match self {
            Self::RequirementSets(sets, idx) => sets
                .get(*idx)
                .map(|s| Rc::from(s.cards.as_slice()))
                .unwrap_or_else(|| Rc::from(&[][..])),
            Self::SummarySlice(cards) => Rc::clone(cards),
        }
    }
}

impl PartialEq for SectionPoolOwner {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other)
    }
}

pub(crate) struct CachedSectionFilteredCards {
    pool_owner: SectionPoolOwner,
    pool_len: usize,
    index: Rc<CardIndex>,
    index_len: usize,
    popularity_epoch: usize,
    query: String,
    filter: CardSearchFilter,
    matched: Rc<[CardSummary]>,
}

impl CachedSectionFilteredCards {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn matches_key(
        &self,
        pool_owner: &SectionPoolOwner,
        pool_len: usize,
        idx_rc: &Rc<CardIndex>,
        index_len: usize,
        popularity_epoch: usize,
        committed_query: &str,
        entry_filter: &CardSearchFilter,
    ) -> bool {
        self.pool_owner.ptr_eq(pool_owner)
            && self.pool_len == pool_len
            && Rc::ptr_eq(&self.index, idx_rc)
            && self.index_len == index_len
            && self.popularity_epoch == popularity_epoch
            && self.query == committed_query
            && self.filter == *entry_filter
    }
}

pub(crate) struct SectionPageDisplay {
    pub(crate) match_count: usize,
    pub(crate) current_page: usize,
    pub(crate) total_pages: usize,
    pub(crate) has_prev: bool,
    pub(crate) has_next: bool,
    pub(crate) range_start: usize,
    pub(crate) range_end: usize,
    pub(crate) visible_cards: Vec<CardSummary>,
}

fn pending_pagination_metrics(
    count: usize,
    anchor_idx: usize,
    section_page_size: usize,
) -> SectionPageDisplay {
    let page_size = section_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    if count == 0 {
        return SectionPageDisplay {
            match_count: 0,
            current_page: 0,
            total_pages: 1,
            has_prev: false,
            has_next: false,
            range_start: 0,
            range_end: 0,
            visible_cards: Vec::new(),
        };
    }
    let requested_page = compute_retiled_page(anchor_idx, page_size, count);
    let total_pages = count.div_ceil(page_size);
    let page = requested_page.min(total_pages.saturating_sub(1));
    let start = page * page_size;
    let end = (start + page_size).min(count);
    SectionPageDisplay {
        match_count: count,
        current_page: page,
        total_pages,
        has_prev: false,
        has_next: false,
        range_start: start + 1,
        range_end: end,
        visible_cards: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_section_match_count(
    pool_owner: SectionPoolOwner,
    sec_idx: usize,
    committed_query: &str,
    is_search_pending: bool,
    entry_filter: &CardSearchFilter,
    has_entry_facets: bool,
    has_entry_sort: bool,
    idx_rc: &Rc<CardIndex>,
    popularity_epoch: usize,
    filter_cache: &std::cell::RefCell<Vec<Option<CachedSectionFilteredCards>>>,
) -> usize {
    let pool = pool_owner.cards();
    let pool_len = pool.len();
    let unfiltered = committed_query.trim().is_empty() && !has_entry_facets && !has_entry_sort;
    if unfiltered {
        return pool_len;
    }
    let index_len = idx_rc.cards().len();
    if is_search_pending {
        return filter_cache
            .borrow()
            .get(sec_idx)
            .and_then(|opt| opt.as_ref())
            .filter(|c| {
                c.matches_key(
                    &pool_owner,
                    pool_len,
                    idx_rc,
                    index_len,
                    popularity_epoch,
                    committed_query,
                    entry_filter,
                )
            })
            .map(|c| c.matched.len())
            .unwrap_or(pool_len);
    }

    let mut cache_borrow = filter_cache.borrow_mut();
    if sec_idx >= cache_borrow.len() {
        cache_borrow.resize_with(sec_idx + 1, || None);
    }
    if let Some(hit) = cache_borrow[sec_idx].as_ref().filter(|c| {
        c.matches_key(
            &pool_owner,
            pool_len,
            idx_rc,
            index_len,
            popularity_epoch,
            committed_query,
            entry_filter,
        )
    }) {
        return hit.matched.len();
    }

    let computed: Rc<[CardSummary]> =
        filter_similar_cards_refs(pool, committed_query, entry_filter, Some(idx_rc))
            .into_iter()
            .cloned()
            .collect::<Vec<CardSummary>>()
            .into();
    let len = computed.len();
    cache_borrow[sec_idx] = Some(CachedSectionFilteredCards {
        pool_owner,
        pool_len,
        index: Rc::clone(idx_rc),
        index_len,
        popularity_epoch,
        query: committed_query.to_string(),
        filter: entry_filter.clone(),
        matched: computed,
    });
    len
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_section_page_cards(
    pool_owner: SectionPoolOwner,
    sec_idx: usize,
    committed_query: &str,
    is_search_pending: bool,
    entry_filter: &CardSearchFilter,
    has_entry_facets: bool,
    has_entry_sort: bool,
    anchor_idx: usize,
    section_page_size: usize,
    idx_rc: &Rc<CardIndex>,
    popularity_epoch: usize,
    filter_cache: &std::cell::RefCell<Vec<Option<CachedSectionFilteredCards>>>,
) -> SectionPageDisplay {
    let pool = pool_owner.cards();
    let pool_len = pool.len();
    let index_len = idx_rc.cards().len();
    let unfiltered = committed_query.trim().is_empty() && !has_entry_facets && !has_entry_sort;
    if is_search_pending {
        let count = if unfiltered {
            pool_len
        } else {
            filter_cache
                .borrow()
                .get(sec_idx)
                .and_then(|opt| opt.as_ref())
                .filter(|c| {
                    c.matches_key(
                        &pool_owner,
                        pool_len,
                        idx_rc,
                        index_len,
                        popularity_epoch,
                        committed_query,
                        entry_filter,
                    )
                })
                .map(|c| c.matched.len())
                .unwrap_or(pool_len)
        };
        return pending_pagination_metrics(count, anchor_idx, section_page_size);
    }

    if unfiltered {
        let requested_page = compute_retiled_page(anchor_idx, section_page_size, pool_len);
        let page_slice = paginate_items(pool, requested_page, section_page_size);
        return SectionPageDisplay {
            match_count: pool_len,
            current_page: page_slice.page,
            total_pages: page_slice.total_pages,
            has_prev: page_slice.has_prev,
            has_next: page_slice.has_next,
            range_start: page_slice.display_start,
            range_end: page_slice.display_end,
            visible_cards: page_slice.items,
        };
    }

    let matched: Rc<[CardSummary]> = {
        let mut cache_borrow = filter_cache.borrow_mut();
        if sec_idx >= cache_borrow.len() {
            cache_borrow.resize_with(sec_idx + 1, || None);
        }
        if let Some(hit) = cache_borrow[sec_idx].as_ref().filter(|c| {
            c.matches_key(
                &pool_owner,
                pool_len,
                idx_rc,
                index_len,
                popularity_epoch,
                committed_query,
                entry_filter,
            )
        }) {
            hit.matched.clone()
        } else {
            let computed: Rc<[CardSummary]> =
                filter_similar_cards_refs(pool, committed_query, entry_filter, Some(idx_rc))
                    .into_iter()
                    .cloned()
                    .collect::<Vec<CardSummary>>()
                    .into();
            cache_borrow[sec_idx] = Some(CachedSectionFilteredCards {
                pool_owner,
                pool_len,
                index: Rc::clone(idx_rc),
                index_len,
                popularity_epoch,
                query: committed_query.to_string(),
                filter: entry_filter.clone(),
                matched: computed.clone(),
            });
            computed
        }
    };

    let count = matched.len();
    let requested_page = compute_retiled_page(anchor_idx, section_page_size, count);
    let page_slice = paginate_items(&matched, requested_page, section_page_size);
    SectionPageDisplay {
        match_count: count,
        current_page: page_slice.page,
        total_pages: page_slice.total_pages,
        has_prev: page_slice.has_prev,
        has_next: page_slice.has_next,
        range_start: page_slice.display_start,
        range_end: page_slice.display_end,
        visible_cards: page_slice.items,
    }
}

struct CachedExpandedRequirements {
    card_id: u32,
    reqs: Rc<[ResolvedRequirementSet]>,
    index: Rc<CardIndex>,
    index_len: usize,
    popularity_epoch: usize,
    active_query: Option<ActiveRequirementQuery>,
    expanded: Rc<[ResolvedRequirementSet]>,
}

#[component]
pub fn RequirementDrawerView(
    current_card_id: u32,
    card_index: Signal<Rc<CardIndex>>,
    card_requirements: Rc<[ResolvedRequirementSet]>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    search_query: String,
    is_visible: bool,
    #[props(default)] drawer_cols: Option<usize>,
    #[props(default)] modal_tiling: Option<GridTiling>,
    #[props(default)] browse_overlay_open: bool,
    #[props(default)] popularity_epoch: usize,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_anchors = use_signal(Vec::<usize>::new);
    let mut section_searches = use_signal(SectionSearchDebounceList::new);
    let mut section_filters = use_signal(Vec::<CardSearchFilter>::new);
    let mut section_filter_open = use_signal(Vec::<bool>::new);
    let mut section_reset_epochs = use_signal(Vec::<usize>::new);
    let mut section_inline_expanded = use_signal(Vec::<bool>::new);
    let mut expanded_section = use_signal(|| None::<usize>);
    let section_filter_cache = use_hook(SharedSectionFilterCache::new);
    let last_context =
        use_hook(|| Rc::new(std::cell::RefCell::new((current_card_id, None::<String>))));
    let expanded_cache =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<CachedExpandedRequirements>)));

    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let app_ctx = try_use_context::<AppContext>();
    let active_req = active_query();
    let active_label = active_req.as_ref().map(|r| r.label.clone());

    let context_changed = {
        let prev = last_context.borrow();
        prev.0 != current_card_id || prev.1 != active_label
    };
    if context_changed {
        *last_context.borrow_mut() = (current_card_id, active_label);
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
        if expanded_section.peek().is_some() {
            expanded_section.set(None);
        }
        if !section_anchors.peek().is_empty() {
            section_anchors.write().clear();
        }
        if !section_searches.peek().is_empty() {
            section_searches.write().reset_all();
        }
        section_filter_cache.inner().borrow_mut().clear();
        if !section_filters.peek().is_empty() {
            section_filters.write().clear();
        }
        if !section_filter_open.peek().is_empty() {
            section_filter_open.write().clear();
        }
        if !section_reset_epochs.peek().is_empty() {
            section_reset_epochs.write().clear();
        }
        if !section_inline_expanded.peek().is_empty() {
            section_inline_expanded.write().clear();
        }
    }

    let idx_rc = card_index();
    let index_len = idx_rc.cards().len();
    let expanded_requirements: Rc<[ResolvedRequirementSet]> = if active_req.is_some() {
        let mut cache_borrow = expanded_cache.borrow_mut();
        let hit = cache_borrow.as_ref().and_then(|c| {
            if c.card_id == current_card_id
                && Rc::ptr_eq(&c.reqs, &card_requirements)
                && Rc::ptr_eq(&c.index, &idx_rc)
                && c.index_len == index_len
                && c.popularity_epoch == popularity_epoch
                && c.active_query == active_req
            {
                Some(c.expanded.clone())
            } else {
                None
            }
        });
        if let Some(cached) = hit {
            cached
        } else {
            let computed: Rc<[ResolvedRequirementSet]> = Rc::from(expand_requirements_for_drawer(
                current_card_id,
                &card_requirements,
                active_req.as_ref(),
                &idx_rc,
            ));
            *cache_borrow = Some(CachedExpandedRequirements {
                card_id: current_card_id,
                reqs: Rc::clone(&card_requirements),
                index: Rc::clone(&idx_rc),
                index_len,
                popularity_epoch,
                active_query: active_req.clone(),
                expanded: computed.clone(),
            });
            computed
        }
    } else {
        if expanded_cache.borrow().is_some() {
            *expanded_cache.borrow_mut() = None;
        }
        card_requirements
    };
    if section_filter_cache.inner().borrow().len() > expanded_requirements.len() {
        section_filter_cache
            .inner()
            .borrow_mut()
            .truncate(expanded_requirements.len());
    }

    let raw_expanded = expanded_section();
    let target_non_empty = raw_expanded
        .and_then(|idx| expanded_requirements.get(idx))
        .is_some_and(|s| !s.cards.is_empty());
    let active_expanded_idx = resolve_valid_expanded_section(
        raw_expanded,
        is_visible,
        browse_overlay_open,
        expanded_requirements.len(),
        None,
        target_non_empty,
    );
    if let (Some(prev_idx), None) = (raw_expanded, active_expanded_idx) {
        flush_pending_section_search_signals(section_searches, section_anchors, prev_idx);
        expanded_section.set(None);
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
    }
    let resolved_modal_tiling = modal_tiling.unwrap_or_else(|| {
        compute_explorer_grid_tiling(DEFAULT_EXPLORER_GRID_WIDTH_PX, DEFAULT_VIEWPORT_HEIGHT_PX)
    });
    let allow_inline_artwork =
        should_load_inline_section_artwork(is_visible, active_expanded_idx, browse_overlay_open);

    let group_count = expanded_requirements.len().max(1);
    let resolved_cols = drawer_cols.unwrap_or_else(|| {
        compute_grid_columns(
            DEFAULT_DRAWER_GRID_WIDTH_PX,
            CARD_GRID_MIN_TILE_WIDTH_PX,
            CARD_GRID_GAP_PX,
        )
    });
    let section_match_counts: Vec<usize> = {
        let searches = section_searches.read();
        let filters = section_filters.read();
        let default_filter = CardSearchFilter::default();
        expanded_requirements
            .iter()
            .enumerate()
            .map(|(set_idx, _)| {
                let committed = searches.committed_query(set_idx);
                let is_pending = searches.is_pending(set_idx);
                let entry_filter = filters.get(set_idx).unwrap_or(&default_filter);
                let has_facets = entry_filter.total_active_filter_count() > 0;
                let has_sort = entry_filter.has_non_default_sort();
                resolve_section_match_count(
                    SectionPoolOwner::RequirementSets(Rc::clone(&expanded_requirements), set_idx),
                    set_idx,
                    committed,
                    is_pending,
                    entry_filter,
                    has_facets,
                    has_sort,
                    &idx_rc,
                    popularity_epoch,
                    section_filter_cache.inner(),
                )
            })
            .collect()
    };
    let section_plans = {
        let inline_expanded = section_inline_expanded.read();
        compute_inline_expanded_drawer_tilings(
            resolved_cols,
            group_count,
            &inline_expanded,
            &section_match_counts,
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )
    };
    let per_page_summary = format_drawer_per_page_summary(&section_plans);

    rsx! {
        div { class: "requirement-drawer",
            div { class: "drawer-header",
                div { class: "drawer-title-row",
                    div {
                        h3 { "Related & Searchable Cards" }
                        span { class: "drawer-subtitle", id: "drawer-subtitle",
                            "Cards that work with or can be searched by this effect ({per_page_summary})."
                        }
                    }
                    if active_req.is_some() {
                        Link {
                            to: Route::CardTab {
                                card_id: current_card_id,
                                tab: WorkspaceTab::Matches,
                                q: search_query.clone(),
                            },
                            class: "filter-chip",
                            id: "show-all-effect-cards-link",
                            onclick: move |_| {
                                active_query.set(None);
                                section_anchors.write().clear();
                                section_inline_expanded.write().clear();
                            },
                            "Show all cards for this effect"
                        }
                    }
                }
            }

            div {
                id: "requirement-sets-container",
                class: "requirement-sets-container",
                if expanded_requirements.is_empty() {
                    div { class: "requirement-set-box",
                        div { class: "requirement-rule-note",
                            "This card has a general effect and does not require a specific card name or archetype."
                        }
                    }
                } else {
                    for (set_idx , set) in expanded_requirements.iter().enumerate() {
                        {
                            let friendly_title = format_friendly_group_title(&set.label);
                            let tip_opt = friendly_ruling_tip(&set.query, &set.rule_note);
                            let total_unfiltered = set.cards.len();
                            let (draft_search_val, committed_search_val, is_search_pending) = {
                                let searches = section_searches.read();
                                (
                                    searches.draft_query(set_idx).to_string(),
                                    searches.committed_query(set_idx).to_string(),
                                    searches.is_pending(set_idx),
                                )
                            };
                            let entry_filter = section_filters
                                .read()
                                .get(set_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_facet_count = entry_filter.total_active_filter_count();
                            let has_entry_facets = entry_facet_count > 0;
                            let has_entry_sort = entry_filter.has_non_default_sort();
                            let (sec_sort_field, sec_sort_dir) = entry_filter.effective_sort();
                            let is_filter_open = section_filter_open
                                .read()
                                .get(set_idx)
                                .copied()
                                .unwrap_or(false);

                            let section_plan = section_plans[set_idx];
                            let section_tiling = section_plan.effective_tiling;
                            let section_page_size = section_tiling.per_page;
                            let anchor_idx = section_anchors.read().get(set_idx).copied().unwrap_or(0);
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
                                SectionPoolOwner::RequirementSets(
                                    Rc::clone(&expanded_requirements),
                                    set_idx,
                                ),
                                set_idx,
                                &committed_search_val,
                                is_search_pending,
                                &entry_filter,
                                has_entry_facets,
                                has_entry_sort,
                                anchor_idx,
                                section_page_size,
                                &idx_rc,
                                popularity_epoch,
                                section_filter_cache.inner(),
                            );
                            let count_word = if match_count == 1 { "card" } else { "cards" };
                            let total_count_word = if total_unfiltered == 1 { "card" } else { "cards" };
                            let show_inline_expand_footer =
                                section_plan.should_show_controls(match_count);

                            rsx! {
                                div {
                                    key: "req-set-{set_idx}-{friendly_title}",
                                    class: "requirement-set-box",
                                    "data-similar-section": "{set_idx}",
                                    "data-inline-expanded": "{section_plan.is_expanded}",
                                    div { class: "requirement-set-header",
                                        div { class: "requirement-set-title",
                                            "{friendly_title} "
                                            span { class: "req-match-count",
                                                if committed_search_val.trim().is_empty() && !has_entry_facets {
                                                    "({match_count} {count_word})"
                                                } else {
                                                    "({match_count} of {total_unfiltered} {total_count_word})"
                                                }
                                            }
                                        }
                                        if total_unfiltered > 0 {
                                            div { class: "requirement-set-header-actions",
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip section-expand-btn",
                                                    "data-expand-section": "{set_idx}",
                                                    "aria-label": "Open {friendly_title} card list in Full View",
                                                    title: "Open in Full View (X)",
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        expanded_section.set(Some(set_idx));
                                                        focus_expanded_section_modal();
                                                    },
                                                    span { class: "section-expand-icon", "aria-hidden": "true", "⤢" }
                                                    span { "Full View" }
                                                }
                                            }
                                        }
                                    }

                                    // Per-section search, sort, filter toggle & pagination toolbar
                                    div {
                                        class: "similar-cards-toolbar",
                                        "data-section-toolbar": "{set_idx}",
                                        div { class: "similar-search-wrap",
                                            input {
                                                r#type: "search",
                                                class: "similar-search-input",
                                                "data-similar-search": "{set_idx}",
                                                autocomplete: "off",
                                                autocorrect: "off",
                                                autocapitalize: "off",
                                                spellcheck: "false",
                                                placeholder: "Filter {friendly_title} by name...",
                                                value: "{draft_search_val}",
                                                onkeydown: move |evt| {
                                                    if evt.key() == Key::Enter {
                                                        evt.prevent_default();
                                                        if section_searches.peek().is_pending(set_idx)
                                                            && section_searches.write().flush_now(set_idx)
                                                        {
                                                            vec_set(&mut section_anchors.write(), set_idx, 0);
                                                        }
                                                    }
                                                },
                                                oninput: move |evt| {
                                                    let val = evt.value();
                                                    let token_opt =
                                                        section_searches.write().edit(set_idx, &val);
                                                    if let Some(token) = token_opt {
                                                        spawn(async move {
                                                            sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                                            if !section_searches
                                                                .peek()
                                                                .can_commit(set_idx, token)
                                                            {
                                                                return;
                                                            }
                                                            let did_commit = section_searches
                                                                .write()
                                                                .commit_if_current(set_idx, token);
                                                            if did_commit {
                                                                vec_set(
                                                                    &mut section_anchors.write(),
                                                                    set_idx,
                                                                    0,
                                                                );
                                                            }
                                                        });
                                                    }
                                                },
                                            }
                                            if !draft_search_val.is_empty() || !committed_search_val.is_empty() {
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn similar-search-clear",
                                                    onclick: move |_| {
                                                        section_searches.write().set_immediate(set_idx, "");
                                                        vec_set(&mut section_anchors.write(), set_idx, 0);
                                                    },
                                                    "Clear"
                                                }
                                            }
                                            div { class: "mdm-sort-controls-wrap",
                                                select {
                                                    class: "mdm-facet-select mdm-sort-select",
                                                    "data-similar-sort": "{set_idx}",
                                                    "data-sort-select": "section-{set_idx}",
                                                    "aria-label": "Sort {friendly_title} cards by",
                                                    value: "{sec_sort_field.code()}",
                                                    onchange: move |evt| {
                                                        if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                                            if let Some(ctx) = app_ctx {
                                                                ctx.request_popularity_load();
                                                            }
                                                            if section_searches.peek().is_pending(set_idx) {
                                                                section_searches.write().flush_now(set_idx);
                                                            }
                                                            let mut next_f = section_filters.read().get(set_idx).cloned().unwrap_or_default();
                                                            next_f.set_sort_field(next_field);
                                                            vec_set(&mut section_filters.write(), set_idx, next_f);
                                                            vec_set(&mut section_anchors.write(), set_idx, 0);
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
                                                    class: "pagination-btn mdm-sort-dir-btn",
                                                    "data-similar-sort-dir": "{set_idx}",
                                                    "data-sort-dir-toggle": "section-{set_idx}",
                                                    "data-sort-dir": "{sec_sort_dir.code()}",
                                                    title: "Toggle ascending / descending sort order",
                                                    onclick: move |_| {
                                                        if let Some(ctx) = app_ctx {
                                                            ctx.request_popularity_load();
                                                        }
                                                        if section_searches.peek().is_pending(set_idx) {
                                                            section_searches.write().flush_now(set_idx);
                                                        }
                                                        let mut next_f = section_filters.read().get(set_idx).cloned().unwrap_or_default();
                                                        next_f.toggle_sort_direction();
                                                        vec_set(&mut section_filters.write(), set_idx, next_f);
                                                        vec_set(&mut section_anchors.write(), set_idx, 0);
                                                    },
                                                    "{sec_sort_dir.button_label()}"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: if is_filter_open || has_entry_facets {
                                                    "filter-chip mdm-filter-toggle-btn active"
                                                } else {
                                                    "filter-chip mdm-filter-toggle-btn"
                                                },
                                                "data-section-filter-toggle": "{set_idx}",
                                                "aria-expanded": "{is_filter_open}",
                                                onclick: move |_| {
                                                    vec_set(&mut section_filter_open.write(), set_idx, !is_filter_open);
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
                                            if has_entry_facets || has_entry_sort {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip mdm-reset-chip",
                                                    "data-section-filter-reset": "{set_idx}",
                                                    onclick: move |_| {
                                                        if section_searches.peek().is_pending(set_idx) {
                                                            section_searches.write().flush_now(set_idx);
                                                        }
                                                        vec_set(&mut section_filters.write(), set_idx, CardSearchFilter::default());
                                                        let next_ep = section_reset_epochs.read().get(set_idx).copied().unwrap_or(0) + 1;
                                                        vec_set(&mut section_reset_epochs.write(), set_idx, next_ep);
                                                        vec_set(&mut section_anchors.write(), set_idx, 0);
                                                    },
                                                    "✕ Reset"
                                                }
                                            }
                                        }
                                        div {
                                            class: "similar-pagination-controls",
                                            "data-similar-pagination": "{set_idx}",
                                            onkeydown: move |evt| {
                                                let mods = evt.modifiers();
                                                if is_search_pending
                                                    || mods.ctrl()
                                                    || mods.meta()
                                                    || mods.alt()
                                                    || mods.shift()
                                                {
                                                    return;
                                                }
                                                match evt.key() {
                                                    Key::PageUp if current_page > 0 => {
                                                        evt.prevent_default();
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            set_idx,
                                                            (current_page - 1) * section_page_size,
                                                        );
                                                    }
                                                    Key::PageDown if has_next => {
                                                        evt.prevent_default();
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            set_idx,
                                                            (current_page + 1) * section_page_size,
                                                        );
                                                    }
                                                    _ => {}
                                                }
                                            },
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-prev",
                                                "data-page-action": "prev",
                                                disabled: is_search_pending || !has_prev,
                                                onclick: move |_| {
                                                    if !is_search_pending && current_page > 0 {
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            set_idx,
                                                            (current_page - 1) * section_page_size,
                                                        );
                                                    }
                                                },
                                                "‹ Prev"
                                            }
                                            span {
                                                class: "pagination-info",
                                                "data-page-current": "{current_page + 1}",
                                                "data-page-total": "{total_pages}",
                                                "data-page-size": "{section_page_size}",
                                                "data-anchor-index": "{anchor_idx}",
                                                "Page {current_page + 1} / {total_pages}"
                                                span {
                                                    class: "pagination-range-detail",
                                                    " ({range_start}–{range_end} of {match_count})"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-next",
                                                "data-page-action": "next",
                                                disabled: is_search_pending || !has_next,
                                                onclick: move |_| {
                                                    if !is_search_pending && has_next {
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            set_idx,
                                                            (current_page + 1) * section_page_size,
                                                        );
                                                    }
                                                },
                                                "Next ›"
                                            }
                                        }
                                    }

                                    // Unified Single-Click Multi-Faceted Filter Panel
                                    if should_mount_inline_filter_panel(
                                        is_filter_open,
                                        active_expanded_idx,
                                        set_idx,
                                    ) {
                                        {
                                            let pool_caps = PoolCapabilities::from_summaries(&set.cards);
                                            let sec_reset_ep = section_reset_epochs.read().get(set_idx).copied().unwrap_or(0);
                                            let section_pool_cards: Rc<[CardSummary]> = Rc::from(set.cards.as_slice());
                                            rsx! {
                                                CardFilterPanelView {
                                                    filter: entry_filter.clone(),
                                                    section_idx: Some(set_idx),
                                                    capabilities: pool_caps,
                                                    card_index: Some(card_index),
                                                    pool_cards: Some(section_pool_cards),
                                                    reset_epoch: sec_reset_ep,
                                                    on_change: move |next_filter: CardSearchFilter| {
                                                        if section_searches.peek().is_pending(set_idx) {
                                                            section_searches.write().flush_now(set_idx);
                                                        }
                                                        vec_set(&mut section_filters.write(), set_idx, next_filter);
                                                        vec_set(&mut section_anchors.write(), set_idx, 0);
                                                    },
                                                }
                                            }
                                        }
                                    }

                                    if let Some(tip) = tip_opt {
                                        div { class: "ruling-tip-banner",
                                            "{tip}"
                                        }
                                    }

                                    div {
                                        class: "requirement-pills",
                                        "aria-busy": "{is_search_pending}",
                                        "data-grid-cols": "{section_tiling.cols}",
                                        "data-grid-rows": "{section_tiling.rows}",
                                        "data-page-size": "{section_page_size}",
                                        "data-anchor-index": "{anchor_idx}",
                                        onkeydown: move |evt| {
                                            let mods = evt.modifiers();
                                            if is_search_pending
                                                || mods.ctrl()
                                                || mods.meta()
                                                || mods.alt()
                                                || mods.shift()
                                            {
                                                return;
                                            }
                                            match evt.key() {
                                                Key::PageUp if current_page > 0 => {
                                                    evt.prevent_default();
                                                    vec_set(
                                                        &mut section_anchors.write(),
                                                        set_idx,
                                                        (current_page - 1) * section_page_size,
                                                    );
                                                }
                                                Key::PageDown if has_next => {
                                                    evt.prevent_default();
                                                    vec_set(
                                                        &mut section_anchors.write(),
                                                        set_idx,
                                                        (current_page + 1) * section_page_size,
                                                    );
                                                }
                                                _ => {}
                                            }
                                        },
                                        if is_search_pending {
                                            CardListLoadingView {}
                                        } else if visible_cards.is_empty() {
                                            span { class: "req-empty-note", "No matching cards found for this filter." }
                                        } else {
                                            for c in visible_cards {
                                                {
                                                    let cid = c.id;
                                                    let q_for_pill = search_query.clone();
                                                    rsx! {
                                                        CardTileView {
                                                            key: "req-pill-{cid}",
                                                            card: c,
                                                            variant: CardTileVariant::RequirementPill,
                                                            load_artwork: allow_inline_artwork,
                                                            to: Route::CardTab {
                                                                card_id: cid,
                                                                tab: WorkspaceTab::Matches,
                                                                q: q_for_pill,
                                                            },
                                                            on_select: move |id| {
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

                                    if show_inline_expand_footer {
                                        div {
                                            class: "section-inline-expand-bar",
                                            "data-inline-expand-bar": "{set_idx}",
                                            if section_plan.is_expanded {
                                                button {
                                                    r#type: "button",
                                                    class: "section-inline-collapse-btn",
                                                    "data-inline-collapse-section": "{set_idx}",
                                                    "aria-label": "Collapse {friendly_title} back to {section_plan.base_tiling.per_page} cards per page",
                                                    title: "Collapse back to {section_plan.base_tiling.per_page} per page",
                                                    disabled: is_search_pending,
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        vec_set(
                                                            &mut section_inline_expanded.write(),
                                                            set_idx,
                                                            false,
                                                        );
                                                        let target =
                                                            resolve_inline_collapse_focus_handoff(
                                                                ExpandedSectionOrigin::RelatedCards,
                                                                section_plan,
                                                                match_count,
                                                            );
                                                        focus_inline_section_control(
                                                            target.primary_attr,
                                                            set_idx,
                                                            target.fallback_attr,
                                                        );
                                                    },
                                                    span { class: "section-inline-expand-icon", "aria-hidden": "true", "▴" }
                                                    span { "Collapse" }
                                                }
                                            } else {
                                                button {
                                                    r#type: "button",
                                                    class: "section-inline-expand-btn",
                                                    "data-inline-expand-section": "{set_idx}",
                                                    "aria-label": "Expand {friendly_title} inline to show more cards",
                                                    title: "Expand inline to show more cards",
                                                    disabled: is_search_pending,
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        vec_set(
                                                            &mut section_inline_expanded.write(),
                                                            set_idx,
                                                            true,
                                                        );
                                                        let target =
                                                            resolve_inline_expand_focus_handoff(
                                                                ExpandedSectionOrigin::RelatedCards,
                                                            );
                                                        focus_inline_section_control(
                                                            target.primary_attr,
                                                            set_idx,
                                                            target.fallback_attr,
                                                        );
                                                    },
                                                    span { class: "section-inline-expand-icon", "aria-hidden": "true", "▾" }
                                                    span { "Expand" }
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
        if let Some(exp_idx) = active_expanded_idx {
            if let Some(exp_set) = expanded_requirements.get(exp_idx) {
                {
                    let exp_title = format_friendly_group_title(&exp_set.label);
                    let exp_placeholder = format!("Filter {exp_title} by name...");
                    let exp_tip = friendly_ruling_tip(&exp_set.query, &exp_set.rule_note);
                    rsx! {
                        ExpandedSectionModalView {
                            origin: ExpandedSectionOrigin::RelatedCards,
                            section_idx: exp_idx,
                            title: exp_title,
                            search_placeholder: exp_placeholder,
                            ruling_tip: exp_tip,
                            pool_owner: SectionPoolOwner::RequirementSets(
                                Rc::clone(&expanded_requirements),
                                exp_idx,
                            ),
                            card_index,
                            popularity_epoch,
                            search_query: search_query.clone(),
                            current_card_id,
                            modal_tiling: resolved_modal_tiling,
                            section_anchors,
                            section_searches,
                            section_filters,
                            section_filter_open,
                            section_reset_epochs,
                            section_filter_cache: section_filter_cache.clone(),
                            on_close: move |restore_focus: bool| {
                                flush_pending_section_search_signals(
                                    section_searches,
                                    section_anchors,
                                    exp_idx,
                                );
                                if let Some(sig) = hovered_card {
                                    clear_hover_card_signal(sig);
                                }
                                expanded_section.set(None);
                                if restore_focus {
                                    restore_expanded_section_trigger_focus(
                                        ExpandedSectionOrigin::RelatedCards.trigger_attr_name(),
                                        exp_idx,
                                    );
                                }
                            },
                            on_select_card,
                        }
                    }
                }
            }
        }
    }
}

/// Precomputed archetype membership section with cached `Rc<[CardSummary]>` and `PoolCapabilities`
/// so rendering, filtering, and paginating archetype members require zero full-slice clones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedArchetypeSection {
    pub name: String,
    pub primary_setcode: u16,
    pub setcodes: Vec<u16>,
    pub is_direct_member: bool,
    pub cards: Rc<[CardSummary]>,
    pub capabilities: PoolCapabilities,
}

/// Resolves all archetypes that `card` belongs to via `ygo_psct_core::requirements` and wraps
/// each group with UI `Rc` storage and `PoolCapabilities` for the `WorkspaceTab::Archetype` view.
pub fn build_resolved_archetype_sections(
    card: &CardData,
    idx: &CardIndex,
) -> Vec<ResolvedArchetypeSection> {
    ygo_psct_core::requirements::build_resolved_archetype_groups(card, idx)
        .into_iter()
        .map(|group| {
            let capabilities = PoolCapabilities::from_summaries(&group.cards);
            ResolvedArchetypeSection {
                name: group.name,
                primary_setcode: group.primary_setcode,
                setcodes: group.setcodes,
                is_direct_member: group.is_direct_member,
                cards: Rc::from(group.cards),
                capabilities,
            }
        })
        .collect()
}

#[component]
pub fn ArchetypeMembershipView(
    current_card_id: u32,
    current_card_name: String,
    card_index: Signal<Rc<CardIndex>>,
    archetype_sections: Rc<[ResolvedArchetypeSection]>,
    search_query: String,
    is_visible: bool,
    #[props(default)] drawer_cols: Option<usize>,
    #[props(default)] modal_tiling: Option<GridTiling>,
    #[props(default)] browse_overlay_open: bool,
    #[props(default)] popularity_epoch: usize,
    #[props(default)] on_select_card: Option<EventHandler<u32>>,
) -> Element {
    let mut section_anchors = use_signal(Vec::<usize>::new);
    let mut section_searches = use_signal(SectionSearchDebounceList::new);
    let mut section_filters = use_signal(Vec::<CardSearchFilter>::new);
    let mut section_filter_open = use_signal(Vec::<bool>::new);
    let mut section_reset_epochs = use_signal(Vec::<usize>::new);
    let mut section_inline_expanded = use_signal(Vec::<bool>::new);
    let mut expanded_section = use_signal(|| None::<usize>);
    let section_filter_cache = use_hook(SharedSectionFilterCache::new);
    let mut focused_archetype = use_signal(|| None::<usize>);
    let last_card_context = use_hook(|| {
        Rc::new(std::cell::RefCell::new((
            current_card_id,
            current_card_name.clone(),
        )))
    });

    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();
    let app_ctx = try_use_context::<AppContext>();

    let card_context_changed = {
        let prev = last_card_context.borrow();
        prev.0 != current_card_id || prev.1 != current_card_name
    };
    if card_context_changed {
        *last_card_context.borrow_mut() = (current_card_id, current_card_name.clone());
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
        if expanded_section.peek().is_some() {
            expanded_section.set(None);
        }
        if focused_archetype.peek().is_some() {
            focused_archetype.set(None);
        }
        if !section_anchors.peek().is_empty() {
            section_anchors.write().clear();
        }
        if !section_searches.peek().is_empty() {
            section_searches.write().reset_all();
        }
        section_filter_cache.inner().borrow_mut().clear();
        if !section_filters.peek().is_empty() {
            section_filters.write().clear();
        }
        if !section_filter_open.peek().is_empty() {
            section_filter_open.write().clear();
        }
        if !section_reset_epochs.peek().is_empty() {
            section_reset_epochs.write().clear();
        }
        if !section_inline_expanded.peek().is_empty() {
            section_inline_expanded.write().clear();
        }
    }

    let idx_rc = card_index();
    let total_archetypes = archetype_sections.len();
    if section_filter_cache.inner().borrow().len() > total_archetypes {
        section_filter_cache
            .inner()
            .borrow_mut()
            .truncate(total_archetypes);
    }
    let active_focus = focused_archetype().filter(|&idx| idx < total_archetypes);
    let raw_expanded = expanded_section();
    let target_non_empty = raw_expanded
        .and_then(|idx| archetype_sections.get(idx))
        .is_some_and(|s| !s.cards.is_empty());
    let active_expanded_idx = resolve_valid_expanded_section(
        raw_expanded,
        is_visible,
        browse_overlay_open,
        total_archetypes,
        active_focus,
        target_non_empty,
    );
    if let (Some(prev_idx), None) = (raw_expanded, active_expanded_idx) {
        flush_pending_section_search_signals(section_searches, section_anchors, prev_idx);
        expanded_section.set(None);
        if let Some(sig) = hovered_card {
            clear_hover_card_signal(sig);
        }
    }
    let resolved_modal_tiling = modal_tiling.unwrap_or_else(|| {
        compute_explorer_grid_tiling(DEFAULT_EXPLORER_GRID_WIDTH_PX, DEFAULT_VIEWPORT_HEIGHT_PX)
    });
    let allow_inline_artwork =
        should_load_inline_section_artwork(is_visible, active_expanded_idx, browse_overlay_open);
    let visible_group_count = if active_focus.is_some() {
        1
    } else {
        total_archetypes.max(1)
    };
    let resolved_cols = drawer_cols.unwrap_or_else(|| {
        compute_grid_columns(
            DEFAULT_DRAWER_GRID_WIDTH_PX,
            CARD_GRID_MIN_TILE_WIDTH_PX,
            CARD_GRID_GAP_PX,
        )
    });
    let visible_match_counts: Vec<usize> = {
        let searches = section_searches.read();
        let filters = section_filters.read();
        let default_filter = CardSearchFilter::default();
        archetype_sections
            .iter()
            .enumerate()
            .filter(|(idx, _)| active_focus.is_none_or(|f| f == *idx))
            .map(|(sec_idx, arch_sec)| {
                let committed = searches.committed_query(sec_idx);
                let is_pending = searches.is_pending(sec_idx);
                let entry_filter = filters.get(sec_idx).unwrap_or(&default_filter);
                let has_facets = entry_filter.total_active_filter_count() > 0;
                let has_sort = entry_filter.has_non_default_sort();
                resolve_section_match_count(
                    SectionPoolOwner::SummarySlice(Rc::clone(&arch_sec.cards)),
                    sec_idx,
                    committed,
                    is_pending,
                    entry_filter,
                    has_facets,
                    has_sort,
                    &idx_rc,
                    popularity_epoch,
                    section_filter_cache.inner(),
                )
            })
            .collect()
    };
    let section_plans = {
        let inline_expanded = section_inline_expanded.read();
        let focused_flag =
            active_focus.map(|idx| inline_expanded.get(idx).copied().unwrap_or(false));
        let active_flags: &[bool] = match focused_flag.as_ref() {
            Some(flag) => std::slice::from_ref(flag),
            None => &inline_expanded,
        };
        compute_inline_expanded_drawer_tilings(
            resolved_cols,
            visible_group_count,
            active_flags,
            &visible_match_counts,
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )
    };
    let per_page_summary = format_drawer_per_page_summary(&section_plans);

    let subtitle_text = if total_archetypes == 0 {
        "Generic card — does not belong to a specific archetype or series.".to_string()
    } else if total_archetypes == 1 {
        let first = &archetype_sections[0];
        let c_word = if first.cards.len() == 1 {
            "card"
        } else {
            "cards"
        };
        format!(
            "Belongs to the \"{}\" archetype ({} {}, {}).",
            first.name,
            first.cards.len(),
            c_word,
            per_page_summary
        )
    } else if let Some(f_idx) = active_focus {
        let focused = &archetype_sections[f_idx];
        format!(
            "Viewing \"{}\" ({} of {} archetypes, {}).",
            focused.name,
            f_idx + 1,
            total_archetypes,
            per_page_summary
        )
    } else {
        format!("Belongs to {total_archetypes} archetypes ({per_page_summary}).")
    };

    rsx! {
        div {
            id: "archetype-membership-drawer",
            class: "requirement-drawer archetype-membership-drawer",
            div { class: "drawer-header",
                div { class: "drawer-title-row",
                    div {
                        h3 { "Archetype Membership" }
                        span {
                            class: "drawer-subtitle",
                            id: "archetype-drawer-subtitle",
                            "{subtitle_text}"
                        }
                    }
                    if active_focus.is_some() && total_archetypes > 1 {
                        button {
                            r#type: "button",
                            class: "filter-chip",
                            id: "show-all-archetypes-btn",
                            onclick: move |_| {
                                if section_searches.peek().has_any_pending() {
                                    let mut anchors = section_anchors.write();
                                    section_searches.write().flush_all_pending(|idx| {
                                        vec_set(&mut anchors, idx, 0);
                                    });
                                }
                                focused_archetype.set(None);
                            },
                            "Show all {total_archetypes} archetypes"
                        }
                    }
                }

                if !archetype_sections.is_empty() {
                    div {
                        class: "archetype-summary-chips",
                        id: "archetype-summary-chips",
                        role: "toolbar",
                        "aria-label": "Matched Archetypes",
                        if total_archetypes > 1 {
                            button {
                                r#type: "button",
                                class: if active_focus.is_none() {
                                    "filter-chip archetype-summary-chip active"
                                } else {
                                    "filter-chip archetype-summary-chip"
                                },
                                "data-archetype-chip": "all",
                                onclick: move |_| {
                                    if section_searches.peek().has_any_pending() {
                                        let mut anchors = section_anchors.write();
                                        section_searches.write().flush_all_pending(|idx| {
                                            vec_set(&mut anchors, idx, 0);
                                        });
                                    }
                                    focused_archetype.set(None);
                                },
                                span { class: "archetype-chip-name", "All Archetypes" }
                                span { class: "archetype-chip-count", "{total_archetypes}" }
                            }
                        }
                        for (chip_idx , arch_sec) in archetype_sections.iter().enumerate() {
                            {
                                let is_chip_active = if total_archetypes == 1 {
                                    true
                                } else {
                                    active_focus == Some(chip_idx)
                                };
                                let chip_cls = if is_chip_active {
                                    "filter-chip archetype-summary-chip active"
                                } else {
                                    "filter-chip archetype-summary-chip"
                                };
                                let arch_name = arch_sec.name.clone();
                                let setcode_attr = if arch_sec.primary_setcode != 0 {
                                    format!("0x{:04x}", arch_sec.primary_setcode)
                                } else {
                                    String::new()
                                };
                                let card_cnt = arch_sec.cards.len();
                                rsx! {
                                    button {
                                        key: "arch-chip-{chip_idx}-{arch_name}",
                                        r#type: "button",
                                        class: "{chip_cls}",
                                        "data-archetype-chip": "{chip_idx}",
                                        "data-archetype-name": "{arch_name}",
                                        "data-setcode": "{setcode_attr}",
                                        onclick: move |_| {
                                            if total_archetypes > 1 {
                                                if section_searches.peek().has_any_pending() {
                                                    let mut anchors = section_anchors.write();
                                                    section_searches.write().flush_all_pending(|idx| {
                                                        vec_set(&mut anchors, idx, 0);
                                                    });
                                                }
                                                if focused_archetype() == Some(chip_idx) {
                                                    focused_archetype.set(None);
                                                } else {
                                                    focused_archetype.set(Some(chip_idx));
                                                }
                                            }
                                        },
                                        span { class: "archetype-chip-name", "{arch_name}" }
                                        span { class: "archetype-chip-count", "{card_cnt}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div {
                id: "archetype-sections-container",
                class: "requirement-sets-container archetype-sections-container",
                if archetype_sections.is_empty() {
                    div {
                        id: "archetype-empty-state",
                        class: "requirement-set-box archetype-empty-state",
                        div { class: "requirement-rule-note",
                            "This card is generic and does not belong to a specific archetype or series."
                        }
                    }
                } else {
                    for (visible_idx, (sec_idx, arch_sec)) in archetype_sections
                        .iter()
                        .enumerate()
                        .filter(|(idx, _)| active_focus.is_none_or(|f| f == *idx))
                        .enumerate()
                    {
                        {
                            let section_plan = section_plans[visible_idx];
                            let section_tiling = section_plan.effective_tiling;
                            let section_page_size = section_tiling.per_page;
                            let arch_title = format!("\"{}\" Archetype", arch_sec.name);
                            let arch_raw_name = arch_sec.name.clone();
                            let setcode_attr = if arch_sec.primary_setcode != 0 {
                                format!("0x{:04x}", arch_sec.primary_setcode)
                            } else {
                                String::new()
                            };
                            let kind_badge = if arch_sec.primary_setcode != 0 {
                                "Official Archetype"
                            } else {
                                "Card Series"
                            };
                            let role_badge = if arch_sec.is_direct_member {
                                "Direct Member"
                            } else {
                                "Support Card"
                            };
                            let total_unfiltered = arch_sec.cards.len();
                            let (draft_search_val, committed_search_val, is_search_pending) = {
                                let searches = section_searches.read();
                                (
                                    searches.draft_query(sec_idx).to_string(),
                                    searches.committed_query(sec_idx).to_string(),
                                    searches.is_pending(sec_idx),
                                )
                            };
                            let entry_filter = section_filters
                                .read()
                                .get(sec_idx)
                                .cloned()
                                .unwrap_or_default();
                            let entry_facet_count = entry_filter.total_active_filter_count();
                            let has_entry_facets = entry_facet_count > 0;
                            let has_entry_sort = entry_filter.has_non_default_sort();
                            let (sec_sort_field, sec_sort_dir) = entry_filter.effective_sort();
                            let is_filter_open = section_filter_open
                                .read()
                                .get(sec_idx)
                                .copied()
                                .unwrap_or(false);

                            let anchor_idx = section_anchors.read().get(sec_idx).copied().unwrap_or(0);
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
                                SectionPoolOwner::SummarySlice(Rc::clone(&arch_sec.cards)),
                                sec_idx,
                                &committed_search_val,
                                is_search_pending,
                                &entry_filter,
                                has_entry_facets,
                                has_entry_sort,
                                anchor_idx,
                                section_page_size,
                                &idx_rc,
                                popularity_epoch,
                                section_filter_cache.inner(),
                            );
                            let count_word = if match_count == 1 { "card" } else { "cards" };
                            let total_count_word = if total_unfiltered == 1 { "card" } else { "cards" };
                            let show_inline_expand_footer =
                                section_plan.should_show_controls(match_count);

                            rsx! {
                                div {
                                    key: "arch-sec-{sec_idx}-{arch_raw_name}",
                                    id: "archetype-section-{sec_idx}",
                                    class: "requirement-set-box archetype-section-box",
                                    "data-archetype-section": "{sec_idx}",
                                    "data-archetype-name": "{arch_raw_name}",
                                    "data-setcode": "{setcode_attr}",
                                    "data-inline-expanded": "{section_plan.is_expanded}",
                                    div { class: "requirement-set-header",
                                        div { class: "requirement-set-title",
                                            "{arch_title} "
                                            span { class: "req-match-count",
                                                if committed_search_val.trim().is_empty() && !has_entry_facets {
                                                    "({match_count} {count_word})"
                                                } else {
                                                    "({match_count} of {total_unfiltered} {total_count_word})"
                                                }
                                            }
                                        }
                                        div { class: "requirement-set-header-actions",
                                            div { class: "archetype-section-badges",
                                                span { class: "archetype-role-badge", "{role_badge}" }
                                                span { class: "archetype-code-badge", "{kind_badge}" }
                                            }
                                            if total_unfiltered > 0 {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip section-expand-btn",
                                                    "data-expand-archetype": "{sec_idx}",
                                                    "aria-label": "Open {arch_title} card list in Full View",
                                                    title: "Open in Full View (X)",
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        expanded_section.set(Some(sec_idx));
                                                        focus_expanded_section_modal();
                                                    },
                                                    span { class: "section-expand-icon", "aria-hidden": "true", "⤢" }
                                                    span { "Full View" }
                                                }
                                            }
                                        }
                                    }

                                    // Per-section search, sort, filter toggle & pagination toolbar
                                    div {
                                        class: "similar-cards-toolbar",
                                        "data-archetype-toolbar": "{sec_idx}",
                                        div { class: "similar-search-wrap",
                                            input {
                                                r#type: "search",
                                                class: "similar-search-input",
                                                "data-archetype-search": "{sec_idx}",
                                                autocomplete: "off",
                                                autocorrect: "off",
                                                autocapitalize: "off",
                                                spellcheck: "false",
                                                placeholder: "Filter {arch_raw_name} cards by name...",
                                                value: "{draft_search_val}",
                                                onkeydown: move |evt| {
                                                    if evt.key() == Key::Enter {
                                                        evt.prevent_default();
                                                        if section_searches.peek().is_pending(sec_idx)
                                                            && section_searches.write().flush_now(sec_idx)
                                                        {
                                                            vec_set(&mut section_anchors.write(), sec_idx, 0);
                                                        }
                                                    }
                                                },
                                                oninput: move |evt| {
                                                    let val = evt.value();
                                                    let token_opt =
                                                        section_searches.write().edit(sec_idx, &val);
                                                    if let Some(token) = token_opt {
                                                        spawn(async move {
                                                            sleep_ms(SEARCH_DEBOUNCE_MS).await;
                                                            if !section_searches
                                                                .peek()
                                                                .can_commit(sec_idx, token)
                                                            {
                                                                return;
                                                            }
                                                            let did_commit = section_searches
                                                                .write()
                                                                .commit_if_current(sec_idx, token);
                                                            if did_commit {
                                                                vec_set(
                                                                    &mut section_anchors.write(),
                                                                    sec_idx,
                                                                    0,
                                                                );
                                                            }
                                                        });
                                                    }
                                                },
                                            }
                                            if !draft_search_val.is_empty() || !committed_search_val.is_empty() {
                                                button {
                                                    r#type: "button",
                                                    class: "pagination-btn similar-search-clear",
                                                    onclick: move |_| {
                                                        section_searches.write().set_immediate(sec_idx, "");
                                                        vec_set(&mut section_anchors.write(), sec_idx, 0);
                                                    },
                                                    "Clear"
                                                }
                                            }
                                            div { class: "mdm-sort-controls-wrap",
                                                select {
                                                    class: "mdm-facet-select mdm-sort-select",
                                                    "data-archetype-sort": "{sec_idx}",
                                                    "data-sort-select": "archetype-{sec_idx}",
                                                    "aria-label": "Sort {arch_raw_name} cards by",
                                                    value: "{sec_sort_field.code()}",
                                                    onchange: move |evt| {
                                                        if let Some(next_field) = CardSortField::from_code(&evt.value()) {
                                                            if let Some(ctx) = app_ctx {
                                                                ctx.request_popularity_load();
                                                            }
                                                            if section_searches.peek().is_pending(sec_idx) {
                                                                section_searches.write().flush_now(sec_idx);
                                                            }
                                                            let mut next_f = section_filters.read().get(sec_idx).cloned().unwrap_or_default();
                                                            next_f.set_sort_field(next_field);
                                                            vec_set(&mut section_filters.write(), sec_idx, next_f);
                                                            vec_set(&mut section_anchors.write(), sec_idx, 0);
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
                                                    class: "pagination-btn mdm-sort-dir-btn",
                                                    "data-archetype-sort-dir": "{sec_idx}",
                                                    "data-sort-dir-toggle": "archetype-{sec_idx}",
                                                    "data-sort-dir": "{sec_sort_dir.code()}",
                                                    title: "Toggle ascending / descending sort order",
                                                    onclick: move |_| {
                                                        if let Some(ctx) = app_ctx {
                                                            ctx.request_popularity_load();
                                                        }
                                                        if section_searches.peek().is_pending(sec_idx) {
                                                            section_searches.write().flush_now(sec_idx);
                                                        }
                                                        let mut next_f = section_filters.read().get(sec_idx).cloned().unwrap_or_default();
                                                        next_f.toggle_sort_direction();
                                                        vec_set(&mut section_filters.write(), sec_idx, next_f);
                                                        vec_set(&mut section_anchors.write(), sec_idx, 0);
                                                    },
                                                    "{sec_sort_dir.button_label()}"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: if is_filter_open || has_entry_facets {
                                                    "filter-chip mdm-filter-toggle-btn active"
                                                } else {
                                                    "filter-chip mdm-filter-toggle-btn"
                                                },
                                                "data-archetype-filter-toggle": "{sec_idx}",
                                                "aria-expanded": "{is_filter_open}",
                                                onclick: move |_| {
                                                    vec_set(&mut section_filter_open.write(), sec_idx, !is_filter_open);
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
                                            if has_entry_facets || has_entry_sort {
                                                button {
                                                    r#type: "button",
                                                    class: "filter-chip mdm-reset-chip",
                                                    "data-archetype-filter-reset": "{sec_idx}",
                                                    onclick: move |_| {
                                                        if section_searches.peek().is_pending(sec_idx) {
                                                            section_searches.write().flush_now(sec_idx);
                                                        }
                                                        vec_set(&mut section_filters.write(), sec_idx, CardSearchFilter::default());
                                                        let next_ep = section_reset_epochs.read().get(sec_idx).copied().unwrap_or(0) + 1;
                                                        vec_set(&mut section_reset_epochs.write(), sec_idx, next_ep);
                                                        vec_set(&mut section_anchors.write(), sec_idx, 0);
                                                    },
                                                "✕ Reset"
                                                }
                                            }
                                        }
                                        div {
                                            class: "similar-pagination-controls",
                                            "data-archetype-pagination": "{sec_idx}",
                                            onkeydown: move |evt| {
                                                let mods = evt.modifiers();
                                                if is_search_pending
                                                    || mods.ctrl()
                                                    || mods.meta()
                                                    || mods.alt()
                                                    || mods.shift()
                                                {
                                                    return;
                                                }
                                                match evt.key() {
                                                    Key::PageUp if current_page > 0 => {
                                                        evt.prevent_default();
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            sec_idx,
                                                            (current_page - 1) * section_page_size,
                                                        );
                                                    }
                                                    Key::PageDown if has_next => {
                                                        evt.prevent_default();
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            sec_idx,
                                                            (current_page + 1) * section_page_size,
                                                        );
                                                    }
                                                    _ => {}
                                                }
                                            },
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-prev",
                                                "data-page-action": "prev",
                                                disabled: is_search_pending || !has_prev,
                                                onclick: move |_| {
                                                    if !is_search_pending && current_page > 0 {
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            sec_idx,
                                                            (current_page - 1) * section_page_size,
                                                        );
                                                    }
                                                },
                                                "‹ Prev"
                                            }
                                            span {
                                                class: "pagination-info",
                                                "data-page-current": "{current_page + 1}",
                                                "data-page-total": "{total_pages}",
                                                "data-page-size": "{section_page_size}",
                                                "data-anchor-index": "{anchor_idx}",
                                                "Page {current_page + 1} / {total_pages}"
                                                span {
                                                    class: "pagination-range-detail",
                                                    " ({range_start}–{range_end} of {match_count})"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: "pagination-btn pagination-next",
                                                "data-page-action": "next",
                                                disabled: is_search_pending || !has_next,
                                                onclick: move |_| {
                                                    if !is_search_pending && has_next {
                                                        vec_set(
                                                            &mut section_anchors.write(),
                                                            sec_idx,
                                                            (current_page + 1) * section_page_size,
                                                        );
                                                    }
                                                },
                                                "Next ›"
                                            }
                                        }
                                    }

                                    // Unified Single-Click Multi-Faceted Filter Panel
                                    if should_mount_inline_filter_panel(
                                        is_filter_open,
                                        active_expanded_idx,
                                        sec_idx,
                                    ) {
                                        {
                                            let sec_reset_ep = section_reset_epochs.read().get(sec_idx).copied().unwrap_or(0);
                                            rsx! {
                                                CardFilterPanelView {
                                                    filter: entry_filter.clone(),
                                                    section_idx: Some(sec_idx),
                                                    scope_prefix: Some("archetype"),
                                                    capabilities: arch_sec.capabilities,
                                                    card_index: Some(card_index),
                                                    pool_cards: Some(arch_sec.cards.clone()),
                                                    reset_epoch: sec_reset_ep,
                                                    on_change: move |next_filter: CardSearchFilter| {
                                                        if section_searches.peek().is_pending(sec_idx) {
                                                            section_searches.write().flush_now(sec_idx);
                                                        }
                                                        vec_set(&mut section_filters.write(), sec_idx, next_filter);
                                                        vec_set(&mut section_anchors.write(), sec_idx, 0);
                                                    },
                                                }
                                            }
                                        }
                                    }

                                    div {
                                        class: "requirement-pills",
                                        "aria-busy": "{is_search_pending}",
                                        "data-grid-cols": "{section_tiling.cols}",
                                        "data-grid-rows": "{section_tiling.rows}",
                                        "data-page-size": "{section_page_size}",
                                        "data-anchor-index": "{anchor_idx}",
                                        onkeydown: move |evt| {
                                            let mods = evt.modifiers();
                                            if is_search_pending
                                                || mods.ctrl()
                                                || mods.meta()
                                                || mods.alt()
                                                || mods.shift()
                                            {
                                                return;
                                            }
                                            match evt.key() {
                                                Key::PageUp if current_page > 0 => {
                                                    evt.prevent_default();
                                                    vec_set(
                                                        &mut section_anchors.write(),
                                                        sec_idx,
                                                        (current_page - 1) * section_page_size,
                                                    );
                                                }
                                                Key::PageDown if has_next => {
                                                    evt.prevent_default();
                                                    vec_set(
                                                        &mut section_anchors.write(),
                                                        sec_idx,
                                                        (current_page + 1) * section_page_size,
                                                    );
                                                }
                                                _ => {}
                                            }
                                        },
                                        if is_search_pending {
                                            CardListLoadingView {}
                                        } else if visible_cards.is_empty() {
                                            span { class: "req-empty-note", "No matching cards found for this filter." }
                                        } else {
                                            for c in visible_cards {
                                                {
                                                    let cid = c.id;
                                                    let q_for_pill = search_query.clone();
                                                    rsx! {
                                                        CardTileView {
                                                            key: "arch-pill-{sec_idx}-{cid}",
                                                            card: c,
                                                            variant: CardTileVariant::Drawer,
                                                            load_artwork: allow_inline_artwork,
                                                            to: Route::CardTab {
                                                                card_id: cid,
                                                                tab: WorkspaceTab::Archetype,
                                                                q: q_for_pill,
                                                            },
                                                            on_select: move |id| {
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

                                    if show_inline_expand_footer {
                                        div {
                                            class: "section-inline-expand-bar",
                                            "data-inline-expand-archetype-bar": "{sec_idx}",
                                            if section_plan.is_expanded {
                                                button {
                                                    r#type: "button",
                                                    class: "section-inline-collapse-btn",
                                                    "data-inline-collapse-archetype": "{sec_idx}",
                                                    "aria-label": "Collapse {arch_title} back to {section_plan.base_tiling.per_page} cards per page",
                                                    title: "Collapse back to {section_plan.base_tiling.per_page} per page",
                                                    disabled: is_search_pending,
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        vec_set(
                                                            &mut section_inline_expanded.write(),
                                                            sec_idx,
                                                            false,
                                                        );
                                                        let target =
                                                            resolve_inline_collapse_focus_handoff(
                                                                ExpandedSectionOrigin::Archetype,
                                                                section_plan,
                                                                match_count,
                                                            );
                                                        focus_inline_section_control(
                                                            target.primary_attr,
                                                            sec_idx,
                                                            target.fallback_attr,
                                                        );
                                                    },
                                                    span { class: "section-inline-expand-icon", "aria-hidden": "true", "▴" }
                                                    span { "Collapse" }
                                                }
                                            } else {
                                                button {
                                                    r#type: "button",
                                                    class: "section-inline-expand-btn",
                                                    "data-inline-expand-archetype": "{sec_idx}",
                                                    "aria-label": "Expand {arch_title} inline to show more cards",
                                                    title: "Expand inline to show more cards",
                                                    disabled: is_search_pending,
                                                    onclick: move |_| {
                                                        if let Some(sig) = hovered_card {
                                                            clear_hover_card_signal(sig);
                                                        }
                                                        vec_set(
                                                            &mut section_inline_expanded.write(),
                                                            sec_idx,
                                                            true,
                                                        );
                                                        let target =
                                                            resolve_inline_expand_focus_handoff(
                                                                ExpandedSectionOrigin::Archetype,
                                                            );
                                                        focus_inline_section_control(
                                                            target.primary_attr,
                                                            sec_idx,
                                                            target.fallback_attr,
                                                        );
                                                    },
                                                    span { class: "section-inline-expand-icon", "aria-hidden": "true", "▾" }
                                                    span { "Expand" }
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
        if let Some(exp_idx) = active_expanded_idx {
            if let Some(exp_arch) = archetype_sections.get(exp_idx) {
                {
                    let exp_title = format!("\"{}\" Archetype", exp_arch.name);
                    let exp_placeholder = format!("Filter {} cards by name...", exp_arch.name);
                    let exp_role_badge = if exp_arch.is_direct_member {
                        "Direct Member"
                    } else {
                        "Support Card"
                    };
                    let exp_kind_badge = if exp_arch.primary_setcode != 0 {
                        "Official Archetype"
                    } else {
                        "Card Series"
                    };
                    rsx! {
                        ExpandedSectionModalView {
                            origin: ExpandedSectionOrigin::Archetype,
                            section_idx: exp_idx,
                            title: exp_title,
                            search_placeholder: exp_placeholder,
                            role_badge: Some(exp_role_badge),
                            kind_badge: Some(exp_kind_badge),
                            precomputed_capabilities: Some(exp_arch.capabilities),
                            pool_owner: SectionPoolOwner::SummarySlice(Rc::clone(&exp_arch.cards)),
                            card_index,
                            popularity_epoch,
                            search_query: search_query.clone(),
                            current_card_id,
                            modal_tiling: resolved_modal_tiling,
                            section_anchors,
                            section_searches,
                            section_filters,
                            section_filter_open,
                            section_reset_epochs,
                            section_filter_cache: section_filter_cache.clone(),
                            on_close: move |restore_focus: bool| {
                                flush_pending_section_search_signals(
                                    section_searches,
                                    section_anchors,
                                    exp_idx,
                                );
                                if let Some(sig) = hovered_card {
                                    clear_hover_card_signal(sig);
                                }
                                expanded_section.set(None);
                                if restore_focus {
                                    restore_expanded_section_trigger_focus(
                                        ExpandedSectionOrigin::Archetype.trigger_attr_name(),
                                        exp_idx,
                                    );
                                }
                            },
                            on_select_card,
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::fuzzy::PreparedQuery;
    use ygo_psct_core::query::{compare_sortable_cards, CardQuery, CorpusCategoryFilter};
    use ygo_psct_core::rate_limiter::compute_tiled_section_page_size;
    use ygo_psct_core::types::{Attribute, CardType, Race};

    /// Builds a fast, small representative `CardIndex` cloned from `CardIndex::cached_corpus_index()`
    /// for drawer unit tests that enumerate `CardSummary` slices, mutate popularity ranks, or wrap in `Rc`.
    fn sample_drawer_subset_index() -> CardIndex {
        let full = CardIndex::cached_corpus_index();
        const SUBSET_IDS: &[u32] = &[
            46986414, // Dark Magician (Normal, 2500/2100, DARK, Lv7)
            38033121, // Dark Magician Girl
            90960358, // Toon Dark Magician Girl
            7084129,  // Magician's Rod
            97631303, // Magicians' Souls
            23020408, // Soul Servant (Quick-Play Spell)
            47222536, // Dark Magical Circle (Continuous Spell)
            43898403, // Twin Twisters (Quick-Play Spell)
            29301450, // S:P Little Knight (Link)
            90448279, // Divine Arsenal AA-ZEUS - Sky Thunder (Xyz Machine)
            84815190, // Baronne de Fleur (Synchro)
            41420027, // Solemn Judgment (Counter Trap)
            92714517, // Big Welcome Labrynth (Normal Trap)
            14558127, // Ash Blossom & Joyous Spring (Tuner)
            16195942, // Dark Rebellion Xyz Dragon (Xyz Dragon)
            74677422, // Red-Eyes Black Dragon (Lv7 DARK Dragon)
            16178681, // Odd-Eyes Pendulum Dragon (Lv7 DARK Dragon, Scale 4)
            76794549, // Astrograph Sorcerer (Pendulum, Scale 1)
            89631139, // Blue-Eyes White Dragon (Lv8 LIGHT Dragon)
            86066372, // Accesscode Talker (Link-4)
            44508094, // Stardust Dragon (Synchro)
        ];
        let cards: Vec<ygo_psct_core::types::CardData> = SUBSET_IDS
            .iter()
            .filter_map(|&id| full.get_card(id).cloned())
            .collect();
        let archetypes = vec![
            ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x30a2,
                name: "Dark Magician Girl".to_string(),
            },
            ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0xdd,
                name: "Blue-Eyes".to_string(),
            },
            ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x3b,
                name: "Red-Eyes".to_string(),
            },
            ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x17f,
                name: "Labrynth".to_string(),
            },
        ];
        CardIndex::from_cards_and_archetypes(cards, archetypes)
    }

    #[test]
    fn filter_similar_cards_fuzzy_matches_and_ranks_by_name_only() {
        let index = sample_drawer_subset_index();
        let summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // Empty query preserves original slice
        let all = filter_similar_cards(&summaries, "   ");
        assert_eq!(all.len(), summaries.len());

        // Exact & ambiguous base ranking ("dark magician" ranks "Dark Magician" #1 ahead of "Dark Magician Girl")
        let dm = filter_similar_cards(&summaries, "dark magician");
        assert!(!dm.is_empty());
        assert_eq!(dm[0].name, "Dark Magician");

        // Missing punctuation ("sp little knight" -> "S:P Little Knight", "aa zeus" -> "Divine Arsenal AA-ZEUS - Sky Thunder", "magicians rod" -> "Magician's Rod")
        let sp = filter_similar_cards(&summaries, "sp little knight");
        assert_eq!(sp[0].name, "S:P Little Knight");

        let zeus = filter_similar_cards(&summaries, "aa zeus");
        assert_eq!(zeus[0].name, "Divine Arsenal AA-ZEUS - Sky Thunder");

        let rod = filter_similar_cards(&summaries, "magicians rod");
        assert_eq!(rod[0].name, "Magician's Rod");

        let souls = filter_similar_cards(&summaries, "magician's souls");
        assert_eq!(souls[0].name, "Magicians' Souls");

        // Typo tolerance & transposition ("barone de fluer" -> "Baronne de Fleur", "solem judgement" -> "Solemn Judgment")
        let baronne = filter_similar_cards(&summaries, "barone de fluer");
        assert_eq!(baronne[0].name, "Baronne de Fleur");

        let solemn = filter_similar_cards(&summaries, "solem judgement");
        assert_eq!(solemn[0].name, "Solemn Judgment");

        // Initialism ("dmg" -> "Dark Magician Girl")
        let dmg = filter_similar_cards(&summaries, "dmg");
        assert_eq!(dmg[0].name, "Dark Magician Girl");

        // Description-only words ("excavate") must NOT match
        let desc_only = filter_similar_cards(&summaries, "excavate");
        assert!(desc_only.is_empty());

        // Faceted pre-filtering via CardSearchFilter (Xyz + Dragon, Level 7 + DARK + Dragon, Archetype)
        let xyz_dragon_facet = CardSearchFilter {
            card_type_mask: CardType::XYZ,
            race_mask: Race::DRAGON,
            ..Default::default()
        };
        let xyz_dragons =
            filter_similar_cards_with_facets(&summaries, "", &xyz_dragon_facet, Some(&index));
        assert_eq!(xyz_dragons.len(), 1);
        assert_eq!(xyz_dragons[0].name, "Dark Rebellion Xyz Dragon");

        let lv7_dark_dragon_facet = CardSearchFilter {
            level_rank_link: Some(7),
            attribute_mask: Attribute::DARK,
            race_mask: Race::DRAGON,
            ..Default::default()
        };
        let lv7_dark_dragons =
            filter_similar_cards_with_facets(&summaries, "", &lv7_dark_dragon_facet, Some(&index));
        let lv7_names: Vec<&str> = lv7_dark_dragons.iter().map(|c| c.name.as_str()).collect();
        assert!(lv7_names.contains(&"Red-Eyes Black Dragon"));
        assert!(lv7_names.contains(&"Odd-Eyes Pendulum Dragon"));
    }

    #[test]
    fn expand_requirements_for_drawer_preserves_all_groups_beyond_16() {
        let index = CardIndex::cached_corpus_index();
        let summaries: Vec<CardSummary> = index
            .cards()
            .iter()
            .take(2)
            .map(CardSummary::from)
            .collect();

        let groups: Vec<ResolvedRequirementSet> = (0..20)
            .map(|i| ResolvedRequirementSet {
                label: format!("Requirement Group #{i}"),
                rule_note: format!("Note #{i}"),
                query: CardQuery::NamedCard(1000 + i as u32),
                cards: summaries.clone(),
            })
            .collect();

        // When active_req is None, all 20 groups are returned without truncation
        let expanded_none = expand_requirements_for_drawer(46986414, &groups, None, index);
        assert_eq!(expanded_none.len(), 20);
        for (i, group) in expanded_none.iter().enumerate() {
            assert_eq!(group.label, format!("Requirement Group #{i}"));
        }

        // When active_req matches an existing group (e.g. group #18), it moves to index 0 and all 20 groups are preserved
        let active_existing = ActiveRequirementQuery {
            label: "Requirement Group #18".to_string(),
            rule_note: "Note #18".to_string(),
            query: CardQuery::NamedCard(1018),
        };
        let expanded_some =
            expand_requirements_for_drawer(46986414, &groups, Some(&active_existing), index);
        assert_eq!(expanded_some.len(), 20);
        assert_eq!(expanded_some[0].label, "Requirement Group #18");

        // When active_req is a distinct query not in `groups`, all 20 existing groups plus the active group (21 total) are returned
        let active_new = ActiveRequirementQuery {
            label: "Distinct Extra Group".to_string(),
            rule_note: "Extra Note".to_string(),
            query: CardQuery::NamedCard(46986414),
        };
        let expanded_extra =
            expand_requirements_for_drawer(46986414, &groups, Some(&active_new), index);
        assert_eq!(expanded_extra.len(), 21);
        assert_eq!(expanded_extra[0].label, "Distinct Extra Group");
    }

    #[test]
    fn expand_requirements_for_drawer_does_not_generate_popular_search_subgroups() {
        let index = sample_drawer_subset_index();
        let summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        let single_group = vec![ResolvedRequirementSet {
            label: "Resolution Filter: \"Dark Magician\" card".to_string(),
            rule_note: String::new(),
            query: CardQuery::Archetype {
                name: "Dark Magician".to_string(),
                setcode: Some(0x10a2),
            },
            cards: summaries,
        }];

        let expanded = expand_requirements_for_drawer(46986414, &single_group, None, &index);
        assert_eq!(expanded.len(), 1);
        assert!(
            !expanded.iter().any(|g| {
                g.label.contains("Level 1–4")
                    || g.label.contains("Level 5+")
                    || g.label.contains("Spells & Traps")
                    || g.label.contains("Popular")
            }),
            "Synthetic Popular Searches subgroups must not be generated"
        );
    }

    #[test]
    fn per_entry_filtering_isolates_facet_and_name_filters_between_sections() {
        let index = sample_drawer_subset_index();
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // Simulate two independent requirement entries (Entry 0 and Entry 1)
        let entry_a_cards = all_summaries.clone();
        let entry_b_cards = all_summaries.clone();

        let mut section_filters: HashMap<usize, CardSearchFilter> = HashMap::new();
        let mut section_searches: HashMap<usize, String> = HashMap::new();

        // Apply DARK + Level 7 + Dragon facet filter ONLY to Entry 0
        let mut filter_a = CardSearchFilter::default();
        assert_eq!(filter_a.active_facet_count(), 0);
        filter_a.toggle_attribute(Attribute::DARK);
        filter_a.toggle_race(Race::DRAGON);
        filter_a.level_rank_link = Some(7);
        assert_eq!(filter_a.active_facet_count(), 3);
        section_filters.insert(0, filter_a);
        section_searches.insert(0, "red-eyes".to_string());

        let resolved_filter_a = section_filters.get(&0).cloned().unwrap_or_default();
        let resolved_search_a = section_searches.get(&0).cloned().unwrap_or_default();
        let resolved_filter_b = section_filters.get(&1).cloned().unwrap_or_default();
        let resolved_search_b = section_searches.get(&1).cloned().unwrap_or_default();

        let filtered_a = filter_similar_cards_with_facets(
            &entry_a_cards,
            &resolved_search_a,
            &resolved_filter_a,
            Some(&index),
        );
        let filtered_b = filter_similar_cards_with_facets(
            &entry_b_cards,
            &resolved_search_b,
            &resolved_filter_b,
            Some(&index),
        );

        // Entry 0 is narrowed to Red-Eyes Black Dragon, while Entry 1 remains completely untouched
        assert_eq!(filtered_a.len(), 1);
        assert_eq!(filtered_a[0].name, "Red-Eyes Black Dragon");
        assert_eq!(resolved_filter_b.active_facet_count(), 0);
        assert_eq!(filtered_b.len(), entry_b_cards.len());
    }

    #[test]
    fn unified_filter_categories_frames_abilities_subtypes_scale_and_atk_def_work() {
        let index = sample_drawer_subset_index();
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // 1. Primary Trap Category filter works in both Explorer (CardIndex) and Related Cards (CardSummary)
        let mut trap_filter = CardSearchFilter::default();
        trap_filter.sanitize_for_category(CorpusCategoryFilter::Trap);
        assert_eq!(trap_filter.total_active_filter_count(), 1);
        let (exp_trap_cnt, exp_traps) = index.filter_cards("", &trap_filter, 100);
        let drawer_traps =
            filter_similar_cards_with_facets(&all_summaries, "", &trap_filter, Some(&index));
        assert!(exp_trap_cnt > 0);
        assert_eq!(exp_trap_cnt, drawer_traps.len());
        assert!(exp_traps.iter().all(|c| c.card_type.is_trap()));
        assert!(drawer_traps
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_trap()));

        // 2. Monster Frame options and Monster Ability options are disjoint
        for &(frame_flag, _) in CardSearchFilter::MONSTER_FRAME_OPTIONS {
            assert!(
                !CardSearchFilter::MONSTER_ABILITY_OPTIONS
                    .iter()
                    .any(|&(ab_flag, _)| ab_flag == frame_flag),
                "Monster Frame {:?} must not overlap with Monster Ability options",
                frame_flag
            );
        }
        assert!(CardSearchFilter::MONSTER_ABILITY_OPTIONS
            .iter()
            .any(|&(f, _)| f == CardType::TUNER));
        assert!(CardSearchFilter::MONSTER_ABILITY_OPTIONS
            .iter()
            .any(|&(f, _)| f == CardType::SPSUMMON));

        // 3. Pendulum Scale filter (Astrograph Sorcerer has Scale 1, Odd-Eyes Pendulum Dragon has Scale 4)
        let scale_4_filter = CardSearchFilter {
            scale: Some(4),
            ..Default::default()
        };
        let (scale_cnt, scale_cards) = index.filter_cards("", &scale_4_filter, 100);
        let drawer_scale =
            filter_similar_cards_with_facets(&all_summaries, "", &scale_4_filter, Some(&index));
        assert!(scale_cnt > 0);
        assert_eq!(scale_cnt, drawer_scale.len());
        assert!(scale_cards
            .iter()
            .any(|c| c.name == "Odd-Eyes Pendulum Dragon"));

        // 4. ATK / DEF range filter (Dark Magician has 2500 ATK / 2100 DEF)
        let atk_def_filter = CardSearchFilter {
            min_atk: Some(2500),
            max_atk: Some(2500),
            min_def: Some(2100),
            max_def: Some(2100),
            ..Default::default()
        };
        let (stat_cnt, stat_cards) = index.filter_cards("", &atk_def_filter, 100);
        let drawer_stat =
            filter_similar_cards_with_facets(&all_summaries, "", &atk_def_filter, Some(&index));
        assert!(stat_cnt > 0);
        assert_eq!(stat_cnt, drawer_stat.len());
        assert!(stat_cards.iter().any(|c| c.name == "Dark Magician"));

        // 5. Multi-archetype OR union and combobox option ranking work in both Explorer and Drawer
        let mut multi_arch_filter = CardSearchFilter::default();
        multi_arch_filter.add_archetype("Dark Magician");
        let (dm_cnt, _) = index.filter_cards("", &multi_arch_filter, 100);
        let drawer_dm =
            filter_similar_cards_with_facets(&all_summaries, "", &multi_arch_filter, Some(&index));
        assert!(dm_cnt > 0);
        assert_eq!(dm_cnt, drawer_dm.len());

        multi_arch_filter.add_archetype("Blue-Eyes");
        let (dm_be_cnt, dm_be_cards) = index.filter_cards("", &multi_arch_filter, 100);
        let drawer_dm_be =
            filter_similar_cards_with_facets(&all_summaries, "", &multi_arch_filter, Some(&index));
        assert!(dm_be_cnt > dm_cnt);
        assert_eq!(dm_be_cnt, drawer_dm_be.len());
        assert!(dm_be_cards.iter().any(|c| c.name == "Dark Magician"));
        assert!(dm_be_cards
            .iter()
            .any(|c| c.name == "Blue-Eyes White Dragon"));

        // Combobox option matching excludes already-selected archetypes and ranks matches cleanly
        let (_, opts_after_select) = crate::components::filter_panel::match_archetype_options(
            index.archetype_registry(),
            "Dark Magician",
            &multi_arch_filter,
            20,
        );
        assert!(
            !opts_after_select
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("Dark Magician")),
            "Already-selected archetype 'Dark Magician' should be excluded from dropdown options"
        );
    }

    #[test]
    fn build_resolved_archetype_sections_and_pagination_budget_work_for_single_multi_and_generic_cards(
    ) {
        let index = CardIndex::cached_corpus_index();

        // Single-archetype card: Dark Magician
        let dm = index.get_card(46986414).expect("Dark Magician");
        let dm_sections = build_resolved_archetype_sections(dm, index);
        assert_eq!(dm_sections.len(), 1);
        assert_eq!(dm_sections[0].name, "Dark Magician");
        assert!(dm_sections[0].is_direct_member);
        assert!(!dm_sections[0].cards.is_empty());

        // Multi-archetype card: Toon Dark Magician Girl
        let tdmg = index.get_card(90960358).expect("Toon Dark Magician Girl");
        let tdmg_sections = build_resolved_archetype_sections(tdmg, index);
        assert!(tdmg_sections.len() >= 4);
        assert_eq!(tdmg_sections[0].name, "Dark Magician Girl");
        let page_size = ygo_psct_core::rate_limiter::compute_section_page_size(
            tdmg_sections.len(),
            MAX_DRAWER_TOTAL_CARDS,
        );
        assert!(tdmg_sections.len() * page_size <= MAX_DRAWER_TOTAL_CARDS);
        for cols in 1..=7 {
            let tiled =
                compute_tiled_section_page_size(cols, tdmg_sections.len(), MAX_DRAWER_TOTAL_CARDS);
            assert_eq!(tiled.cols, cols);
            assert!(tiled.rows >= 1);
            assert_eq!(tiled.per_page, tiled.cols * tiled.rows);
            assert_eq!(tiled.per_page % tiled.cols, 0);
        }

        // Generic card: Twin Twisters
        let twin = index.get_card(43898403).expect("Twin Twisters");
        let twin_sections = build_resolved_archetype_sections(twin, index);
        assert!(twin_sections.is_empty());
    }

    #[test]
    fn requirement_drawer_supports_all_eight_sort_fields_and_popularity_tie_breaking() {
        use ygo_psct_core::query::SortDirection;
        let mut index = sample_drawer_subset_index();
        index.set_popularity_ranks(&[(29301450, 1), (14558127, 2), (92714517, 3)]);
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();

        // 1. Default empty query with Some(&index) sorts by Popularity Desc (S:P Little Knight #1, Ash Blossom #2, Big Welcome #3)
        let default_sorted = filter_similar_cards_refs(
            &all_summaries,
            "",
            &CardSearchFilter::default(),
            Some(&index),
        );
        assert_eq!(default_sorted[0].id, 29301450);
        assert_eq!(default_sorted[1].id, 14558127);
        assert_eq!(default_sorted[2].id, 92714517);

        // 2. Verify all 8 sort fields in both Desc and Asc on CardSummary slices
        for &field in CardSortField::ALL {
            let mut f = CardSearchFilter::default();
            f.set_sort_field(field);
            assert_eq!(f.effective_sort(), (field, field.default_direction()));
            let default_dir_res =
                filter_similar_cards_with_facets(&all_summaries, "", &f, Some(&index));
            assert_eq!(default_dir_res.len(), all_summaries.len());

            f.toggle_sort_direction();
            assert_eq!(
                f.effective_sort(),
                (field, field.default_direction().toggle())
            );
            let toggled_dir_res =
                filter_similar_cards_with_facets(&all_summaries, "", &f, Some(&index));
            assert_eq!(toggled_dir_res.len(), all_summaries.len());
            assert_ne!(
                default_dir_res[0].id, toggled_dir_res[0].id,
                "Toggling sort direction for {field:?} must change top card"
            );

            // Verify Spells/Traps never appear at the top of ATK, DEF, LevelRankLink, or Scale sorts in either direction
            if matches!(
                field,
                CardSortField::Atk
                    | CardSortField::Def
                    | CardSortField::LevelRankLink
                    | CardSortField::Scale
            ) {
                for res in [&default_dir_res, &toggled_dir_res] {
                    let top_ct = CardType::from_bits_truncate(res[0].card_type_bits);
                    assert!(
                        top_ct.is_monster(),
                        "Top card for {field:?} must be a monster, got {}",
                        res[0].name
                    );
                    if field == CardSortField::Def {
                        assert!(
                            !top_ct.contains(CardType::LINK),
                            "Top card for DEF sort must not be a Link monster"
                        );
                    }
                    if field == CardSortField::Scale {
                        assert!(
                            top_ct.is_pendulum(),
                            "Top card for Scale sort must be a Pendulum monster"
                        );
                    }
                }
            }
        }

        // 3. Explicit Release Date sort (Newest vs Oldest)
        let mut rel_f = CardSearchFilter::default();
        rel_f.set_sort_field(CardSortField::ReleaseDate);
        let newest = filter_similar_cards_with_facets(&all_summaries, "", &rel_f, Some(&index));
        rel_f.sort_dir = Some(SortDirection::Asc);
        let oldest = filter_similar_cards_with_facets(&all_summaries, "", &rel_f, Some(&index));
        assert!(newest[0].release_date > oldest[0].release_date);
        assert_eq!(oldest[0].name, "Dark Magician");
    }

    pub(crate) fn verify_full_corpus_related_cards_and_archetype_submenus(full_index: &CardIndex) {
        use crate::build_resolved_requirements;
        use ygo_psct_core::compile_card;
        use ygo_psct_core::query::SortDirection;

        let root = CardIndex::workspace_root();
        let mut index = full_index.clone();
        assert!(
            index.cards().len() >= 14000,
            "Expected >= 14000 cards in cards-index.bin, got {}",
            index.cards().len()
        );

        let pop_path = root.join("web/public/data/popularity.bin");
        if pop_path.exists() {
            let pop_bytes = std::fs::read(&pop_path).expect("read popularity.bin");
            let ranked = index
                .apply_popularity_sidecar_bytes(&pop_bytes)
                .expect("apply popularity.bin");
            assert!(ranked > 2000);
        }

        // Verify Related Cards (RequirementDrawerView) and Archetype Membership (ArchetypeMembershipView)
        // for representative staple/archetype cards across the full 14,139-card corpus
        type CorpusDrawerCase<'a> = (u32, usize, &'a [(&'a str, usize)]);
        let cases: &[CorpusDrawerCase<'_>] = &[
            // Big Welcome Labrynth: 3 requirement groups, "Welcome Labrynth" (>=4) & "Labrynth" (>=14) archetypes
            (92714517, 3, &[("Welcome Labrynth", 4), ("Labrynth", 14)]),
            // Toon Dark Magician Girl: 2 requirement groups, 4 archetypes
            (
                90960358,
                2,
                &[
                    ("Dark Magician Girl", 20),
                    ("Dark Magician", 60),
                    ("Magician Girl", 25),
                    ("Toon", 35),
                ],
            ),
            // Dark Magician: "Dark Magician" archetype (>=60 cards)
            (46986414, 0, &[("Dark Magician", 60)]),
            // Blue-Eyes White Dragon: "Blue-Eyes" archetype (>=50 cards)
            (89631139, 0, &[("Blue-Eyes", 50)]),
            // Branded Fusion: >= 2 requirement groups, "Branded" (>=45) & "Fallen of Albaz" (>=45)
            (
                44362883,
                2,
                &[("Branded", 45), ("Fusion", 150), ("Fallen of Albaz", 45)],
            ),
            // Elemental HERO Stratos: >= 1 requirement group (150+ HERO monsters), "Elemental HERO" (>=140) & "HERO" (>=250)
            (40044918, 1, &[("Elemental HERO", 140), ("HERO", 250)]),
            // Cyber Dragon: "Cyber Dragon" (>=30) & "Cyber" (>=110) archetypes
            (70095154, 0, &[("Cyber Dragon", 30), ("Cyber", 110)]),
            // Soul Servant: >= 4 requirement groups, 3 archetypes
            (
                23020408,
                4,
                &[
                    ("Dark Magician", 60),
                    ("Dark Magician Girl", 20),
                    ("Palladium", 3),
                ],
            ),
            // Magician's Rod: >= 3 requirement groups, "Dark Magician" archetype (>=60)
            (7084129, 3, &[("Dark Magician", 60)]),
        ];

        for &(card_id, min_req_groups, expected_archs) in cases {
            let card = index.get_card(card_id).expect("card exists in full corpus");
            let doc = compile_card(card, Some(&index));
            let reqs = build_resolved_requirements(card, &doc, &index);
            let expanded = expand_requirements_for_drawer(card.id, &reqs, None, &index);
            assert!(
                expanded.len() >= min_req_groups,
                "Card {} ({}) expected >= {min_req_groups} requirement groups, got {}",
                card.id,
                card.name,
                expanded.len()
            );

            for group in &expanded {
                assert!(
                    !group.cards.is_empty(),
                    "Requirement group '{}' on {} must not be empty",
                    group.label,
                    card.name
                );
                if group.label != "Specifically Named Cards" {
                    let default_sorted_ids: Vec<u32> = filter_similar_cards_refs(
                        &group.cards,
                        "",
                        &CardSearchFilter::default(),
                        Some(&index),
                    )
                    .into_iter()
                    .map(|c| c.id)
                    .collect();
                    let raw_ids: Vec<u32> = group.cards.iter().map(|c| c.id).collect();
                    assert_eq!(
                        raw_ids, default_sorted_ids,
                        "Requirement group '{}' on {} must be pre-sorted by default Popularity Desc for O(1) pagination",
                        group.label, card.name
                    );
                }
                for &field in CardSortField::ALL {
                    for dir in [SortDirection::Desc, SortDirection::Asc] {
                        let filter = CardSearchFilter {
                            sort_by: Some(field),
                            sort_dir: Some(dir),
                            ..Default::default()
                        };
                        let sorted_refs =
                            filter_similar_cards_refs(&group.cards, "", &filter, Some(&index));
                        assert_eq!(
                            sorted_refs.len(),
                            group.cards.len(),
                            "Sorting group '{}' on {} by ({field:?}, {dir:?}) dropped cards",
                            group.label,
                            card.name
                        );
                    }
                }
            }

            let arch_sections = build_resolved_archetype_sections(card, &index);
            assert!(
                arch_sections.len() >= expected_archs.len(),
                "Card {} ({}) expected >= {} archetype sections, got {}",
                card.id,
                card.name,
                expected_archs.len(),
                arch_sections.len()
            );

            for &(exp_name, min_cards) in expected_archs {
                let sec = arch_sections
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(exp_name))
                    .unwrap_or_else(|| {
                        panic!(
                            "Card {} ({}) missing expected archetype section '{}'",
                            card.id, card.name, exp_name
                        )
                    });
                assert!(
                    sec.cards.len() >= min_cards,
                    "Archetype section '{}' on {} expected >= {min_cards} cards, got {}",
                    sec.name,
                    card.name,
                    sec.cards.len()
                );
                let default_arch_sorted_ids: Vec<u32> = filter_similar_cards_refs(
                    &sec.cards,
                    "",
                    &CardSearchFilter::default(),
                    Some(&index),
                )
                .into_iter()
                .map(|c| c.id)
                .collect();
                let raw_arch_ids: Vec<u32> = sec.cards.iter().map(|c| c.id).collect();
                assert_eq!(
                    raw_arch_ids, default_arch_sorted_ids,
                    "Archetype section '{}' on {} must be pre-sorted by default Popularity Desc for O(1) pagination",
                    sec.name, card.name
                );

                for &field in CardSortField::ALL {
                    for dir in [SortDirection::Desc, SortDirection::Asc] {
                        let filter = CardSearchFilter {
                            sort_by: Some(field),
                            sort_dir: Some(dir),
                            ..Default::default()
                        };
                        let sorted_refs =
                            filter_similar_cards_refs(&sec.cards, "", &filter, Some(&index));
                        assert_eq!(
                            sorted_refs.len(),
                            sec.cards.len(),
                            "Sorting archetype '{}' on {} by ({field:?}, {dir:?}) dropped cards",
                            sec.name,
                            card.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dynamic_grid_tiling_and_place_preserving_retiling_invariants_across_filtered_queries() {
        use ygo_psct_core::query::CorpusCategoryFilter;
        use ygo_psct_core::rate_limiter::{
            compute_drawer_section_tiling, compute_explorer_grid_tiling,
            resolve_responsive_grid_height, resolve_responsive_grid_width, TiledPaginationState,
            MIN_EXPLORER_GRID_ROWS,
        };

        let index = sample_drawer_subset_index();
        let all_cards: Vec<CardSummary> = (0..75)
            .map(|i| {
                let mut base = CardSummary::from(&index.cards()[i % index.cards().len()]);
                base.id = 80000000 + i as u32;
                base.name = format!("{} #{}", base.name, i + 1);
                base
            })
            .collect();

        // 1. Verify Explorer & Drawer tiling across screen sizes fill every row on non-final pages
        for &(vw, vh, raw_explorer_w, raw_explorer_h, raw_drawer_w) in &[
            (1440.0, 900.0, 1225.0, 675.0, 874.0), // Desktop (7 cols explorer, 5 cols drawer)
            (1024.0, 768.0, 940.0, 540.0, 700.0),  // Laptop (5 cols explorer, 4 cols drawer)
            (844.0, 390.0, 802.0, 290.0, 780.0), // Landscape Mobile (6 cols explorer, 6 cols drawer)
            (390.0, 844.0, 359.2, 713.6, 341.2), // Portrait Mobile (3 cols explorer, 3 cols drawer)
        ] {
            let explorer_w = resolve_responsive_grid_width(raw_explorer_w, vw, vh);
            let explorer_h = resolve_responsive_grid_height(raw_explorer_h, vw, vh);
            let drawer_w = resolve_responsive_grid_width(raw_drawer_w, vw, vh);
            let exp_tiling = compute_explorer_grid_tiling(explorer_w, explorer_h);
            assert!(exp_tiling.cols >= 1 && exp_tiling.rows >= MIN_EXPLORER_GRID_ROWS);
            assert_eq!(exp_tiling.per_page, exp_tiling.cols * exp_tiling.rows);

            let drw_tiling = compute_drawer_section_tiling(drawer_w, 2, MAX_DRAWER_TOTAL_CARDS);
            assert!(drw_tiling.cols >= 1 && drw_tiling.rows >= 1);
            assert_eq!(drw_tiling.per_page, drw_tiling.cols * drw_tiling.rows);

            let page0 = paginate_items(&all_cards, 0, drw_tiling.per_page);
            assert_eq!(page0.items.len(), drw_tiling.per_page);
            assert_eq!(page0.items.len() % drw_tiling.cols, 0);

            let last_page_idx = page0.total_pages - 1;
            let last_page = paginate_items(&all_cards, last_page_idx, drw_tiling.per_page);
            let expected_rem = all_cards.len() - last_page_idx * drw_tiling.per_page;
            assert_eq!(last_page.items.len(), expected_rem);
            assert!(!last_page.has_next);
        }

        // 2. Verify place preservation on retiling vs intentional reset on filter change
        let wide_tiling = compute_drawer_section_tiling(874.0, 1, MAX_DRAWER_TOTAL_CARDS); // 5 cols * 4 rows = 20
        assert_eq!(wide_tiling.cols, 5);
        assert_eq!(wide_tiling.per_page, 20);

        let mut pag = TiledPaginationState::new(wide_tiling.per_page);
        pag.navigate_to_page(1, all_cards.len()); // Page 2 (cards 21..=40, anchor_idx = 20)
        let anchor_card_id = all_cards[pag.anchor_idx].id;

        // Resize to 3-col tablet (`drawer_w = 510.0` -> 3 cols * 4 rows = 12)
        let tablet_tiling = compute_drawer_section_tiling(510.0, 1, MAX_DRAWER_TOTAL_CARDS);
        assert_eq!(tablet_tiling.cols, 3);
        assert_eq!(tablet_tiling.rows, 4);
        assert_eq!(tablet_tiling.per_page, 12);
        let tablet_page = pag.retile(tablet_tiling.per_page, all_cards.len());
        let tablet_slice = paginate_items(&all_cards, tablet_page, tablet_tiling.per_page);
        assert!(tablet_slice.items.iter().any(|c| c.id == anchor_card_id));

        // Resize to 2-col mobile with 4 sections (`drawer_w = 340.0` -> 2 cols * 4 rows = 8)
        let mobile_tiling = compute_drawer_section_tiling(340.0, 4, MAX_DRAWER_TOTAL_CARDS);
        assert_eq!(mobile_tiling.cols, 2);
        assert_eq!(mobile_tiling.rows, 4);
        assert_eq!(mobile_tiling.per_page, 8);
        let mobile_page = pag.retile(mobile_tiling.per_page, all_cards.len());
        let mobile_slice = paginate_items(&all_cards, mobile_page, mobile_tiling.per_page);
        assert!(mobile_slice.items.iter().any(|c| c.id == anchor_card_id));

        // Resize back to wide 5-col desktop -> lands back on page 1 (anchor_idx = 20)
        let restored_page = pag.retile(wide_tiling.per_page, all_cards.len());
        assert_eq!(restored_page, 1);
        assert_eq!(pag.anchor_idx, 20);
        let restored_slice = paginate_items(&all_cards, restored_page, wide_tiling.per_page);
        assert_eq!(restored_slice.items[0].id, anchor_card_id);

        // Applying a facet filter resets pagination to page 0 / anchor 0
        let mut spell_filter = CardSearchFilter::default();
        spell_filter.sanitize_for_category(CorpusCategoryFilter::Spell);
        let filtered_spells =
            filter_similar_cards_refs(&all_cards, "", &spell_filter, Some(&index));
        assert!(!filtered_spells.is_empty() && filtered_spells.len() < all_cards.len());
        pag.reset();
        let filtered_page0 = paginate_items(&filtered_spells, pag.page, wide_tiling.per_page);
        assert_eq!(filtered_page0.page, 0);
        assert_eq!(filtered_page0.display_start, 1);
    }

    #[test]
    fn responsive_toolbar_and_facet_panel_css_invariants() {
        let drawer_src = include_str!("requirement_drawer.rs");
        let css = include_str!("../../../../web/styles.css");

        // 1. Both RequirementDrawerView and ArchetypeMembershipView wrap the verbose range detail
        // in `.pagination-range-detail` so compact toolbars render `Page X / Y` without wrapping to 3 rows.
        let range_detail_occurrences = drawer_src
            .matches("class: \"pagination-range-detail\"")
            .count();
        assert!(
            range_detail_occurrences >= 2,
            "Both RequirementDrawerView and ArchetypeMembershipView must render .pagination-range-detail (found {range_detail_occurrences})"
        );
        assert!(
            css.contains(".pagination-range-detail") && css.contains("display: none;"),
            "styles.css must hide .pagination-range-detail on compact/mobile viewports"
        );

        // 2. `.card-list.mdm-card-grid` must remain `height: auto; flex: 0 0 auto; overflow: visible;`
        // so the Explorer modal never clips card rows or develops internal scrollbars.
        assert!(
            css.contains(".card-list.mdm-card-grid {\n  height: auto;\n  flex: 0 0 auto;\n  min-height: 0;\n  overflow: visible;"),
            "styles.css must keep .card-list.mdm-card-grid non-scrolling and unclipped (flex: 0 0 auto; overflow: visible)"
        );

        // 3. Dedicated landscape mobile card tile tier (`height: 48px;` art, `-webkit-line-clamp: 1`)
        // and single-row toolbar on `(min-width: 641px) and (max-height: 520px)` with 2-row wrap on `<= 640px`.
        assert!(
            css.contains("height: 48px;") && css.contains("-webkit-line-clamp: 1;"),
            "styles.css must define the landscape mobile card tile tier (48px art wrap, 1-line clamp)"
        );
        assert!(
            css.contains("(min-width: 641px) and (max-height: 520px)")
                && css.contains("(max-width: 720px) and (min-height: 521px), (max-width: 640px)")
                && css.contains("#view-corpus .overlay-pagination-toolbar"),
            "styles.css must keep #view-corpus .overlay-pagination-toolbar single-row on >= 641px landscape and 2-row on <= 640px"
        );
        assert!(
            css.contains("max-height: min(38dvh, 120px);"),
            "styles.css must cap #explorer-facet-panel at min(38dvh, 120px) on <= 640px landscape viewports"
        );
        assert!(
            css.contains("width: 42px;") && css.contains("appearance: textfield;"),
            "styles.css must size .mdm-stat-input to 42px with spin buttons removed so placeholders are never truncated"
        );
        assert!(
            !css.contains(".workspace-seg-bar {\n  position: sticky;"),
            "styles.css must not make .workspace-seg-bar position: sticky where it can collide with .topbar"
        );

        let idx_680 = css
            .rfind("@media (max-width: 680px)")
            .expect("@media (max-width: 680px) must exist");
        let idx_520 = css
            .rfind("@media (max-height: 520px)")
            .expect("@media (max-height: 520px) must exist");
        let idx_640_520 = css
            .rfind("@media (max-width: 640px) and (max-height: 520px)")
            .expect("@media (max-width: 640px) and (max-height: 520px) must exist");
        assert!(
            idx_520 > idx_680 && idx_640_520 > idx_680,
            "@media (max-height: 520px) and @media (max-width: 640px) and (max-height: 520px) must appear after @media (max-width: 680px)"
        );

        let index_html = include_str!("../../../../web/index.html");
        assert!(
            index_html.contains("content=\"width=device-width, initial-scale=1.0\"")
                && !index_html.contains("user-scalable=no")
                && !index_html.contains("maximum-scale=1"),
            "index.html viewport meta must allow user zoom (no maximum-scale=1 or user-scalable=no)"
        );
        assert!(
            css.contains("touch-action: manipulation;"),
            "styles.css must apply touch-action: manipulation to interactive controls"
        );

        // 4. `.mdm-facet-controls-row` and `.mdm-facet-chips` must wrap (`flex-wrap: wrap; overflow-x: visible;`)
        // with compact Monster sub-facet controls (`min-width: 48px; max-width: 76px;`) so controls never clip horizontally.
        assert!(
            !css.contains(".mdm-facet-row {\n    flex-wrap: nowrap;\n    overflow-x: auto;"),
            "styles.css must not set .mdm-facet-row to flex-wrap: nowrap; overflow-x: auto"
        );
        assert!(
            css.contains("min-width: 48px;\n    max-width: 76px;")
                && css.contains(".mdm-facet-primary-row:has(.mdm-archetype-chip)"),
            "styles.css must compact Monster sub-facet selects and wrap .mdm-facet-primary-row when archetype chips are selected"
        );

        // 5. `.mdm-sort-select` must use `max-width: 136px` / `124px` / `118px` (never `86px` or `64px`)
        // so \"Sort: Popularity\" is never truncated.
        assert!(
            !css.contains("max-width: 86px") && !css.contains("max-width: 64px"),
            "styles.css must not truncate .mdm-sort-select with max-width: 86px or 64px"
        );
        assert!(
            css.contains("max-width: 136px;") && css.contains("max-width: 124px;") && css.contains("max-width: 118px;"),
            "styles.css must size .mdm-sort-select to fit 'Sort: Popularity' across all compact breakpoints"
        );

        // 6. `#duel-board-svg` must not have `min-width: 460px`, and `.workspace-grid` 2-col landscape
        // must start at `min-width: 481px` while hiding `.card-hover-preview` on mobile/compact screens.
        assert!(
            !css.contains("min-width: 460px"),
            "#duel-board-svg must scale fluidly without min-width: 460px"
        );
        assert!(
            css.contains("@media (min-width: 481px) and (max-width: 1120px) and (max-height: 520px)")
                && css.contains(".card-hover-preview.visible {\n    display: none !important;"),
            "styles.css must enable 2-column landscape layout from min-width: 481px and hide .card-hover-preview on mobile/compact viewports"
        );
    }

    #[test]
    fn mobile_touch_inputs_enforce_16px_zoom_protection() {
        let styles_raw = include_str!("../../../../web/styles.css");
        let shell_raw = include_str!("../../../../web/styles/shell.css");

        let styles_clean = strip_css_comments(styles_raw);
        let mut style_rules: Vec<ParsedCssRule<'_>> = Vec::new();
        parse_css_blocks_in_scope(&styles_clean, None, &mut style_rules);

        let shell_clean = strip_css_comments(shell_raw);
        let mut shell_rules: Vec<ParsedCssRule<'_>> = Vec::new();
        parse_css_blocks_in_scope(&shell_clean, None, &mut shell_rules);

        let coarse_media = Some("(hover: none) and (pointer: coarse)");
        let coarse_landscape_media =
            Some("(hover: none) and (pointer: coarse) and (max-height: 520px)");

        for sel in [
            ".similar-search-wrap > .similar-search-input",
            ".similar-cards-toolbar .similar-search-input",
            "#view-corpus .overlay-pagination-toolbar .similar-search-input",
            "#expanded-section-dialog .overlay-pagination-toolbar .similar-search-input",
            ".mdm-archetype-input",
            ".mdm-stat-input",
            ".mdm-range-input",
            ".custom-form input",
            ".bootcamp-hub-search-input",
            ".bootcamp-glossary-search-input",
        ] {
            let fs = find_rule_prop(&style_rules, coarse_media, sel, "font-size");
            assert_eq!(
                fs,
                Some("16px"),
                "styles.css must set font-size: 16px on `{sel}` under @media (hover: none) and (pointer: coarse) to prevent iOS Safari input auto-zoom"
            );
        }

        for sel in [
            ".similar-search-wrap > .similar-search-input",
            ".similar-cards-toolbar .similar-search-input",
            "#view-corpus .overlay-pagination-toolbar .similar-search-input",
            "#expanded-section-dialog .overlay-pagination-toolbar .similar-search-input",
        ] {
            let fs = find_rule_prop(&style_rules, coarse_landscape_media, sel, "font-size");
            assert_eq!(
                fs,
                Some("16px"),
                "styles.css must preserve font-size: 16px on `{sel}` under coarse landscape media"
            );
        }

        // Coarse touch zoom protection must appear after the compact width/height breakpoints in styles.css
        let idx_480 = styles_raw
            .rfind("@media (max-width: 480px)")
            .expect("@media (max-width: 480px) must exist");
        let idx_640_520 = styles_raw
            .rfind("@media (max-width: 640px) and (max-height: 520px)")
            .expect("@media (max-width: 640px) and (max-height: 520px) must exist");
        let idx_coarse = styles_raw
            .rfind("@media (hover: none) and (pointer: coarse) {")
            .expect("@media (hover: none) and (pointer: coarse) block must exist");
        assert!(
            idx_coarse > idx_480 && idx_coarse > idx_640_520,
            "@media (hover: none) and (pointer: coarse) must appear after compact mobile breakpoints in styles.css"
        );

        assert_eq!(
            find_rule_prop(
                &shell_rules,
                coarse_media,
                ".topbar-search-cluster .search-row input",
                "font-size",
            ),
            Some("16px"),
            "shell.css must set font-size: 16px on topbar search input under coarse touch media"
        );
        assert_eq!(
            find_rule_prop(
                &shell_rules,
                coarse_landscape_media,
                ".topbar-search-cluster .search-row input",
                "font-size",
            ),
            Some("16px"),
            "shell.css must preserve font-size: 16px on topbar search input under coarse landscape media"
        );
    }

    #[derive(Debug)]
    pub(crate) struct ParsedCssRule<'a> {
        pub(crate) media: Option<&'a str>,
        pub(crate) selectors: Vec<&'a str>,
        pub(crate) declarations: Vec<(&'a str, &'a str)>,
    }

    pub(crate) fn strip_css_comments(raw: &str) -> String {
        let bytes = raw.as_bytes();
        let mut out = String::with_capacity(raw.len());
        let mut idx = 0usize;
        while idx < bytes.len() {
            if idx + 1 < bytes.len() && bytes[idx] == b'/' && bytes[idx + 1] == b'*' {
                idx += 2;
                while idx + 1 < bytes.len() && !(bytes[idx] == b'*' && bytes[idx + 1] == b'/') {
                    idx += 1;
                }
                idx = (idx + 2).min(bytes.len());
            } else {
                let ch = raw[idx..].chars().next().unwrap();
                out.push(ch);
                idx += ch.len_utf8();
            }
        }
        out
    }

    fn split_top_level_delim(input: &str, delim: char) -> Vec<&str> {
        let mut parts = Vec::new();
        let mut paren_depth = 0i32;
        let mut bracket_depth = 0i32;
        let mut start = 0usize;
        for (idx, ch) in input.char_indices() {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = (paren_depth - 1).max(0),
                '[' => bracket_depth += 1,
                ']' => bracket_depth = (bracket_depth - 1).max(0),
                c if c == delim && paren_depth == 0 && bracket_depth == 0 => {
                    let seg = input[start..idx].trim();
                    if !seg.is_empty() {
                        parts.push(seg);
                    }
                    start = idx + ch.len_utf8();
                }
                _ => {}
            }
        }
        let tail = input[start..].trim();
        if !tail.is_empty() {
            parts.push(tail);
        }
        parts
    }

    fn split_top_level_whitespace(input: &str) -> Vec<&str> {
        let mut parts = Vec::new();
        let mut paren_depth = 0i32;
        let mut start: Option<usize> = None;
        for (idx, ch) in input.char_indices() {
            match ch {
                '(' => {
                    if start.is_none() {
                        start = Some(idx);
                    }
                    paren_depth += 1;
                }
                ')' => {
                    paren_depth = (paren_depth - 1).max(0);
                }
                c if c.is_whitespace() && paren_depth == 0 => {
                    if let Some(s) = start.take() {
                        parts.push(&input[s..idx]);
                    }
                }
                _ => {
                    if start.is_none() {
                        start = Some(idx);
                    }
                }
            }
        }
        if let Some(s) = start {
            parts.push(&input[s..]);
        }
        parts
    }

    fn parse_css_declarations(body: &str) -> Vec<(&str, &str)> {
        let mut decls = Vec::new();
        for stmt in split_top_level_delim(body, ';') {
            if let Some(colon_idx) = stmt.find(':') {
                let prop = stmt[..colon_idx].trim();
                let val = stmt[colon_idx + 1..].trim();
                if !prop.is_empty() && !val.is_empty() {
                    decls.push((prop, val));
                }
            }
        }
        decls
    }

    pub(crate) fn parse_css_blocks_in_scope<'a>(
        scope: &'a str,
        media: Option<&'a str>,
        out: &mut Vec<ParsedCssRule<'a>>,
    ) {
        let mut cursor = 0usize;
        let bytes = scope.as_bytes();
        while cursor < bytes.len() {
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor >= bytes.len() {
                break;
            }
            let header_start = cursor;
            while cursor < bytes.len() && bytes[cursor] != b'{' {
                cursor += 1;
            }
            if cursor >= bytes.len() {
                break;
            }
            let header = scope[header_start..cursor].trim();
            cursor += 1; // skip '{'
            let body_start = cursor;
            let mut depth = 1i32;
            while cursor < bytes.len() && depth > 0 {
                match bytes[cursor] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                cursor += 1;
            }
            let body_end = cursor.saturating_sub(1);
            let body = &scope[body_start..body_end];
            if let Some(rest) = header.strip_prefix("@media") {
                parse_css_blocks_in_scope(body, Some(rest.trim()), out);
            } else if !header.starts_with('@') {
                let selectors = split_top_level_delim(header, ',');
                let declarations = parse_css_declarations(body);
                out.push(ParsedCssRule {
                    media,
                    selectors,
                    declarations,
                });
            }
        }
    }

    fn eval_css_calc_expr(expr: &str, vw: f64, vh: f64, pct_base: f64) -> Option<f64> {
        let s = expr.trim();
        // Lowest precedence: top-level binary `+` or `-` (right-to-left for left-associativity)
        let mut paren_depth = 0i32;
        let indices: Vec<(usize, char)> = s.char_indices().collect();
        for pos in (0..indices.len()).rev() {
            let (idx, ch) = indices[pos];
            match ch {
                ')' => paren_depth += 1,
                '(' => paren_depth -= 1,
                '+' | '-' if paren_depth == 0 && pos > 0 => {
                    let prev = s[..idx].trim_end();
                    if !prev.is_empty() && !prev.ends_with(['+', '-', '*', '/', '(']) {
                        let lhs = eval_css_calc_expr(prev, vw, vh, pct_base)?;
                        let rhs = eval_css_calc_expr(&s[idx + ch.len_utf8()..], vw, vh, pct_base)?;
                        return Some(if ch == '+' { lhs + rhs } else { lhs - rhs });
                    }
                }
                _ => {}
            }
        }
        // Next precedence: top-level `*` or `/`
        paren_depth = 0;
        for pos in (0..indices.len()).rev() {
            let (idx, ch) = indices[pos];
            match ch {
                ')' => paren_depth += 1,
                '(' => paren_depth -= 1,
                '*' | '/' if paren_depth == 0 && pos > 0 => {
                    let lhs = eval_css_calc_expr(&s[..idx], vw, vh, pct_base)?;
                    let rhs = eval_css_calc_expr(&s[idx + ch.len_utf8()..], vw, vh, pct_base)?;
                    return if ch == '*' {
                        Some(lhs * rhs)
                    } else if rhs.abs() > 1e-12 {
                        Some(lhs / rhs)
                    } else {
                        None
                    };
                }
                _ => {}
            }
        }
        if s.starts_with('(') && s.ends_with(')') {
            return eval_css_calc_expr(&s[1..s.len() - 1], vw, vh, pct_base);
        }
        eval_css_length_px(s, vw, vh, pct_base)
    }

    fn eval_css_length_px(expr: &str, vw: f64, vh: f64, pct_base: f64) -> Option<f64> {
        let s = expr.trim();
        if let Some(inner) = s.strip_prefix("min(").and_then(|r| r.strip_suffix(')')) {
            let mut best: Option<f64> = None;
            for arg in split_top_level_delim(inner, ',') {
                let val = eval_css_calc_expr(arg, vw, vh, pct_base)?;
                best = Some(best.map_or(val, |b| b.min(val)));
            }
            return best;
        }
        if let Some(inner) = s.strip_prefix("max(").and_then(|r| r.strip_suffix(')')) {
            let mut best: Option<f64> = None;
            for arg in split_top_level_delim(inner, ',') {
                let val = eval_css_calc_expr(arg, vw, vh, pct_base)?;
                best = Some(best.map_or(val, |b| b.max(val)));
            }
            return best;
        }
        if let Some(inner) = s.strip_prefix("clamp(").and_then(|r| r.strip_suffix(')')) {
            let args = split_top_level_delim(inner, ',');
            if args.len() != 3 {
                return None;
            }
            let lo = eval_css_calc_expr(args[0], vw, vh, pct_base)?;
            let mid = eval_css_calc_expr(args[1], vw, vh, pct_base)?;
            let hi = eval_css_calc_expr(args[2], vw, vh, pct_base)?;
            return Some(mid.clamp(lo, hi));
        }
        if let Some(inner) = s.strip_prefix("calc(").and_then(|r| r.strip_suffix(')')) {
            return eval_css_calc_expr(inner, vw, vh, pct_base);
        }
        if let Some(num) = s.strip_suffix("px") {
            return num.trim().parse::<f64>().ok();
        }
        if let Some(num) = s.strip_suffix("rem") {
            return num.trim().parse::<f64>().ok().map(|v| v * 16.0);
        }
        if let Some(num) = s.strip_suffix("vmin") {
            return num
                .trim()
                .parse::<f64>()
                .ok()
                .map(|v| v * vw.min(vh) * 0.01);
        }
        if let Some(num) = s.strip_suffix("vmax") {
            return num
                .trim()
                .parse::<f64>()
                .ok()
                .map(|v| v * vw.max(vh) * 0.01);
        }
        if let Some(num) = s.strip_suffix("vw") {
            return num.trim().parse::<f64>().ok().map(|v| v * vw * 0.01);
        }
        if let Some(num) = s.strip_suffix("dvh").or_else(|| s.strip_suffix("vh")) {
            return num.trim().parse::<f64>().ok().map(|v| v * vh * 0.01);
        }
        if let Some(num) = s.strip_suffix('%') {
            return num.trim().parse::<f64>().ok().map(|v| v * pct_base * 0.01);
        }
        s.parse::<f64>().ok()
    }

    fn resolve_css_prop_px(
        rules: &[ParsedCssRule<'_>],
        media: Option<&str>,
        selector: &str,
        prop: &str,
        vw: f64,
        vh: f64,
        pct_base: f64,
    ) -> Option<f64> {
        let raw = find_rule_prop(rules, media, selector, prop)
            .or_else(|| find_rule_prop(rules, None, selector, prop))?;
        let trimmed = raw.trim();
        if let Some(var_name) = trimmed
            .strip_prefix("var(")
            .and_then(|r| r.strip_suffix(')'))
        {
            let name = split_top_level_delim(var_name, ',')[0].trim();
            let token_val = find_rule_prop(rules, media, ":root", name)
                .or_else(|| find_rule_prop(rules, None, ":root", name))?;
            eval_css_length_px(token_val, vw, vh, pct_base)
        } else {
            eval_css_length_px(trimmed, vw, vh, pct_base)
        }
    }

    fn css_tokens_eq(a: &str, b: &str) -> bool {
        a.split_whitespace().eq(b.split_whitespace())
    }

    pub(crate) fn find_rule_prop<'a>(
        rules: &'a [ParsedCssRule<'a>],
        media: Option<&str>,
        selector: &str,
        prop: &str,
    ) -> Option<&'a str> {
        rules
            .iter()
            .rev()
            .filter(|r| {
                let media_matches = match (r.media, media) {
                    (Some(rm), Some(m)) => css_tokens_eq(rm, m),
                    (None, None) => true,
                    _ => false,
                };
                media_matches && r.selectors.iter().any(|s| css_tokens_eq(s, selector))
            })
            .find_map(|r| {
                r.declarations
                    .iter()
                    .rev()
                    .find(|&&(k, _)| k == prop)
                    .map(|&(_, v)| v)
            })
    }

    fn combined_app_css() -> String {
        let home_entry = include_str!("../../../../web/home.css");
        let partials: [(&str, &str); 5] = [
            (
                "@import \"./styles/tokens.css\";",
                include_str!("../../../../web/styles/tokens.css"),
            ),
            (
                "@import \"./styles/base.css\";",
                include_str!("../../../../web/styles/base.css"),
            ),
            (
                "@import \"./styles/shell.css\";",
                include_str!("../../../../web/styles/shell.css"),
            ),
            (
                "@import \"./styles/loader.css\";",
                include_str!("../../../../web/styles/loader.css"),
            ),
            (
                "@import \"./styles/landing.css\";",
                include_str!("../../../../web/styles/landing.css"),
            ),
        ];
        let mut out = String::new();
        for line in home_entry.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (_, partial_css) = partials
                .iter()
                .find(|(directive, _)| *directive == line)
                .unwrap_or_else(|| panic!("unexpected directive in web/home.css: {line}"));
            out.push_str(partial_css);
            out.push('\n');
        }
        out.push_str(include_str!("../../../../web/styles.css"));
        out
    }

    #[test]
    fn fullscreen_hero_card_stage_and_responsive_workspace_css_invariants() {
        let combined = combined_app_css();
        let stripped = strip_css_comments(&combined);
        let mut rules = Vec::new();
        parse_css_blocks_in_scope(&stripped, None, &mut rules);

        // 1. Desktop `.workspace-grid` (`media == None`) uses a fluid full-screen ceiling (>= 2200px),
        // responsive horizontal `padding` and `gap`, and a fluid left-column track rather than 1780px / 425px.
        let ws_max_w = find_rule_prop(&rules, None, ".workspace-grid", "max-width")
            .expect("desktop .workspace-grid must declare max-width");
        assert_eq!(
            eval_css_length_px(ws_max_w, 1920.0, 1080.0, 1920.0),
            Some(1920.0),
            "desktop .workspace-grid must fill 1920px viewports without side-gutter caps"
        );
        let ws_max_3440 = eval_css_length_px(ws_max_w, 3440.0, 1440.0, 3440.0)
            .expect("evaluate .workspace-grid max-width at 3440px");
        assert!(
            ws_max_3440 >= 2200.0,
            "desktop .workspace-grid ceiling must be >= 2200px, got {ws_max_3440}"
        );

        let ws_pad = find_rule_prop(&rules, None, ".workspace-grid", "padding")
            .expect("desktop .workspace-grid must declare padding");
        let pad_tokens = split_top_level_whitespace(ws_pad);
        assert_eq!(
            pad_tokens.len(),
            2,
            "expected 2-value vertical/horizontal padding on .workspace-grid, got {ws_pad}"
        );
        let pad_h_1280 = eval_css_length_px(pad_tokens[1], 1280.0, 720.0, 1280.0)
            .expect("evaluate horizontal padding at 1280px");
        let pad_h_1920 = eval_css_length_px(pad_tokens[1], 1920.0, 1080.0, 1920.0)
            .expect("evaluate horizontal padding at 1920px");
        assert!(
            pad_h_1920 > pad_h_1280 && (20.0..=44.0).contains(&pad_h_1920),
            "desktop .workspace-grid horizontal padding must scale fluidly ({pad_h_1280} -> {pad_h_1920})"
        );

        let ws_gap = find_rule_prop(&rules, None, ".workspace-grid", "gap")
            .expect("desktop .workspace-grid must declare gap");
        let gap_1200 =
            eval_css_length_px(ws_gap, 1200.0, 800.0, 1200.0).expect("evaluate gap at 1200px");
        let gap_2560 =
            eval_css_length_px(ws_gap, 2560.0, 1440.0, 2560.0).expect("evaluate gap at 2560px");
        assert!(
            gap_2560 > gap_1200 && (20.0..=36.0).contains(&gap_2560),
            "desktop .workspace-grid gap must scale fluidly ({gap_1200} -> {gap_2560})"
        );

        let ws_cols = find_rule_prop(&rules, None, ".workspace-grid", "grid-template-columns")
            .expect("desktop .workspace-grid must declare grid-template-columns");
        let col_tracks = split_top_level_whitespace(ws_cols);
        assert_eq!(
            col_tracks.len(),
            2,
            "desktop .workspace-grid must define 2 column tracks"
        );
        assert_eq!(col_tracks[1], "minmax(0, 1fr)");
        let left_1280 = eval_css_length_px(col_tracks[0], 1280.0, 720.0, 1280.0)
            .expect("evaluate left track at 1280px");
        let left_1440 = eval_css_length_px(col_tracks[0], 1440.0, 900.0, 1440.0)
            .expect("evaluate left track at 1440px");
        let left_1920 = eval_css_length_px(col_tracks[0], 1920.0, 1080.0, 1920.0)
            .expect("evaluate left track at 1920px");
        assert!(
            (395.0..=430.0).contains(&left_1280)
                && left_1440 > left_1280 + 20.0
                && (540.0..=600.0).contains(&left_1920),
            "left hero-card column must scale fluidly from compact laptop ({left_1280}) through 1440p/1080p ({left_1440} -> {left_1920})"
        );

        // 2. Desktop `.svg-card-container` scales well past 260px on full-screen viewports while
        // clamping via `100dvh` on short laptop windows so the card never overflows vertically.
        let card_max_w = find_rule_prop(&rules, None, ".svg-card-container", "max-width")
            .expect("desktop .svg-card-container must declare max-width");
        let card_1920x1080 = eval_css_length_px(card_max_w, 1920.0, 1080.0, 522.0)
            .expect("evaluate card max-width at 1920x1080");
        let card_2560x1440 = eval_css_length_px(card_max_w, 2560.0, 1440.0, 522.0)
            .expect("evaluate card max-width at 2560x1440");
        let card_1440x900 = eval_css_length_px(card_max_w, 1440.0, 900.0, 399.0)
            .expect("evaluate card max-width at 1440x900");
        let card_1280x720 = eval_css_length_px(card_max_w, 1280.0, 720.0, 353.0)
            .expect("evaluate card max-width at 1280x720");
        let card_short_1920x620 = eval_css_length_px(card_max_w, 1920.0, 620.0, 522.0)
            .expect("evaluate card max-width at short 1920x620");

        assert!(
            card_1920x1080 >= 380.0 && card_2560x1440 >= 380.0,
            "full-screen desktop Hero Card must expand >= 380px (got 1080p={card_1920x1080}, 1440p={card_2560x1440})"
        );
        assert!(
            card_1440x900 >= 340.0 && card_1280x720 >= 300.0,
            "laptop Hero Card must remain prominent above 300px (got 1440x900={card_1440x900}, 1280x720={card_1280x720})"
        );
        assert!(
            card_short_1920x620 < card_1920x1080
                && card_short_1920x620 * (1185.0 / 813.0) <= 620.0 - 180.0,
            "height-aware dvh bound must shrink card on short viewports (got width={card_short_1920x620})"
        );

        // 3. Wide-desktop (`>= 1600px`) dossier typography/spacing refinement exists, and zero
        // resting `will-change` promotions are introduced on `.hero-card-stage` or `.svg-card-container`.
        assert!(
            find_rule_prop(
                &rules,
                Some("(min-width: 1600px) and (min-height: 521px)"),
                ".card-dossier-panel",
                "padding",
            )
            .is_some(),
            "wide-desktop @media (min-width: 1600px) and (min-height: 521px) must refine .card-dossier-panel"
        );
        assert!(
            find_rule_prop(&rules, None, ".hero-card-stage", "will-change").is_none()
                && find_rule_prop(&rules, None, ".svg-card-container", "will-change").is_none(),
            "hero stage and SVG card container must not promote idle layers with resting will-change"
        );

        // 4. Tablet (<= 1120px), side-by-side tablet (721..1120px), mobile portrait (<= 720px, <= 480px),
        // and mobile landscape (max-height: 520px) rules remain completely intact.
        assert_eq!(
            find_rule_prop(
                &rules,
                Some("(max-width: 1120px)"),
                ".workspace-grid",
                "grid-template-columns",
            ),
            Some("1fr")
        );
        let tab_card_w = find_rule_prop(
            &rules,
            Some("(max-width: 1120px)"),
            ".svg-card-container",
            "max-width",
        )
        .and_then(|v| eval_css_length_px(v, 1024.0, 768.0, 1024.0));
        assert_eq!(tab_card_w, Some(330.0));
        assert_eq!(
            find_rule_prop(
                &rules,
                Some("(min-width: 721px) and (max-width: 1120px) and (min-height: 521px)"),
                ".hero-card-stage .svg-card-container",
                "max-width",
            ),
            Some("276px")
        );
        let mob720_card_w = find_rule_prop(
            &rules,
            Some("(max-width: 720px)"),
            ".svg-card-container",
            "max-width",
        )
        .and_then(|v| eval_css_length_px(v, 390.0, 844.0, 390.0));
        assert_eq!(mob720_card_w, Some(240.0));
        let mob480_card_w = find_rule_prop(
            &rules,
            Some("(max-width: 480px)"),
            ".svg-card-container",
            "max-width",
        )
        .and_then(|v| eval_css_length_px(v, 390.0, 844.0, 390.0));
        assert_eq!(mob480_card_w, Some(240.0));
        // Landscape mobile 2-column fluid tracks (481..640px and 641..1120px)
        let land_wide_cols = find_rule_prop(
            &rules,
            Some("(min-width: 481px) and (max-width: 1120px) and (max-height: 520px)"),
            ".workspace-grid",
            "grid-template-columns",
        )
        .expect("landscape 481..1120px .workspace-grid must declare grid-template-columns");
        let land_wide_tracks = split_top_level_whitespace(land_wide_cols);
        assert_eq!(land_wide_tracks.len(), 2);
        assert_eq!(land_wide_tracks[1], "minmax(0, 1fr)");
        let land_844 = eval_css_length_px(land_wide_tracks[0], 844.0, 390.0, 844.0)
            .expect("evaluate landscape left track at 844x390");
        assert!(
            (220.0..=265.0).contains(&land_844),
            "expected roomy landscape left column at 844x390, got {land_844}"
        );

        let land_compact_cols = find_rule_prop(
            &rules,
            Some("(min-width: 481px) and (max-width: 640px) and (max-height: 520px)"),
            ".workspace-grid",
            "grid-template-columns",
        )
        .expect("landscape 481..640px .workspace-grid must declare grid-template-columns");
        let land_compact_tracks = split_top_level_whitespace(land_compact_cols);
        assert_eq!(land_compact_tracks.len(), 2);
        assert_eq!(land_compact_tracks[1], "minmax(0, 1fr)");
        let land_568 = eval_css_length_px(land_compact_tracks[0], 568.0, 320.0, 568.0)
            .expect("evaluate landscape left track at 568x320");
        assert!(
            (168.0..=192.0).contains(&land_568),
            "expected balanced compact landscape left column at 568x320, got {land_568}"
        );
    }

    #[test]
    fn landscape_dossier_typography_and_bound_column_scroll_css_invariants() {
        let combined = combined_app_css();
        let stripped = strip_css_comments(&combined);
        let mut rules = Vec::new();
        parse_css_blocks_in_scope(&stripped, None, &mut rules);

        // 1. Bound 1:1 Left & Right Column Scrolling Invariant:
        // Across EVERY rule and @media scope in web/styles.css, neither `.hero-card-stage`
        // (nor `.panel.hero-card-stage` / `.panel-left`) nor `.right-stage-container` may
        // use `position: sticky`, `position: fixed`, or an independent `overflow-y` scroll container.
        let column_selectors = [
            ".hero-card-stage",
            ".panel.hero-card-stage",
            ".panel-left",
            ".right-stage-container",
        ];
        for rule in &rules {
            if rule
                .selectors
                .iter()
                .any(|sel| column_selectors.contains(sel))
            {
                for &(prop, val) in &rule.declarations {
                    if prop == "position" {
                        assert!(
                            val != "sticky" && val != "fixed",
                            "column selector {:?} in media {:?} must not decouple document scrolling with position: {val}",
                            rule.selectors,
                            rule.media
                        );
                    }
                    if prop == "overflow-y" || prop == "overflow" {
                        assert!(
                            val != "auto" && val != "scroll",
                            "column selector {:?} in media {:?} must not create an independent vertical scroll container ({prop}: {val})",
                            rule.selectors,
                            rule.media
                        );
                    }
                }
            }
        }
        assert_eq!(
            find_rule_prop(
                &rules,
                Some("(min-width: 481px) and (max-width: 1120px) and (max-height: 520px)"),
                ".hero-card-stage",
                "position",
            ),
            Some("static"),
            "landscape .hero-card-stage must explicitly use position: static so left & right columns scroll in 1:1 lockstep"
        );
        assert_eq!(
            find_rule_prop(
                &rules,
                Some("(min-width: 481px) and (max-width: 1120px) and (max-height: 520px)"),
                ".hero-card-stage",
                "top",
            ),
            Some("auto"),
        );

        // 2. Small-Landscape Left-Column Proportions vs Right-Stage Multi-Column Grid Capacity:
        // Verify across 568x320, 640x360, 667x375, 740x360, 844x390, 932x430, and 1024x500 that
        // the left column receives sufficient width while `.right-stage-container` preserves multi-column card grids.
        let land_pad_decl = find_rule_prop(
            &rules,
            Some("(max-height: 520px)"),
            ".workspace-grid",
            "padding",
        )
        .expect("@media (max-height: 520px) .workspace-grid must declare padding");
        let land_pad_parts = split_top_level_whitespace(land_pad_decl);
        assert_eq!(land_pad_parts.len(), 2);
        let land_gap_px = find_rule_prop(
            &rules,
            Some("(max-height: 520px)"),
            ".workspace-grid",
            "gap",
        )
        .and_then(|v| eval_css_length_px(v, 844.0, 390.0, 844.0))
        .expect("evaluate landscape workspace gap");
        let land_wide_left_expr = split_top_level_whitespace(
            find_rule_prop(
                &rules,
                Some("(min-width: 481px) and (max-width: 1120px) and (max-height: 520px)"),
                ".workspace-grid",
                "grid-template-columns",
            )
            .unwrap(),
        )[0];
        let land_compact_left_expr = split_top_level_whitespace(
            find_rule_prop(
                &rules,
                Some("(min-width: 481px) and (max-width: 640px) and (max-height: 520px)"),
                ".workspace-grid",
                "grid-template-columns",
            )
            .unwrap(),
        )[0];

        for (vw, vh, min_left_px, min_grid_cols) in [
            (568.0, 320.0, 170.0, 2usize),
            (640.0, 360.0, 188.0, 3usize),
            (667.0, 375.0, 200.0, 3usize),
            (740.0, 360.0, 204.0, 3usize),
            (844.0, 390.0, 230.0, 4usize),
            (932.0, 430.0, 255.0, 5usize),
            (1024.0, 500.0, 260.0, 5usize),
        ] {
            let pad_h = eval_css_length_px(land_pad_parts[1], vw, vh, vw).unwrap() * 2.0;
            let left_expr = if vw <= 640.0 {
                land_compact_left_expr
            } else {
                land_wide_left_expr
            };
            let left_w = eval_css_length_px(left_expr, vw, vh, vw).unwrap();
            let right_w = vw - pad_h - left_w - land_gap_px;
            let pills_inner_w = right_w - 40.8;
            let cols = ((pills_inner_w + 6.4 + 1e-6) / (112.0 + 6.4)).floor() as usize;
            assert!(
                left_w >= min_left_px,
                "landscape {vw}x{vh} left column {left_w}px < expected {min_left_px}px"
            );
            assert!(
                cols >= min_grid_cols,
                "landscape {vw}x{vh} right stage ({right_w}px, pills={pills_inner_w}px) yielded {cols} cols < {min_grid_cols}"
            );
        }

        // 3. Small-Landscape Dossier Single-Column Stacking & Typography (`(max-width: 1120px) and (max-height: 520px)`):
        // Covers 721px..1120px landscape phones (844x390, 932x430) as well as <= 720px landscape phones.
        let land_dossier_media = Some("(max-width: 1120px) and (max-height: 520px)");
        for stacked_selector in [
            ".dossier-telemetry-grid",
            ".dossier-ledger-row",
            ".dossier-role-row",
            ".dossier-ruling-row",
        ] {
            assert_eq!(
                find_rule_prop(&rules, land_dossier_media, stacked_selector, "grid-template-columns"),
                Some("minmax(0, 1fr)"),
                "{stacked_selector} must stack to single-column minmax(0, 1fr) in {land_dossier_media:?}"
            );
        }
        assert_eq!(
            find_rule_prop(
                &rules,
                land_dossier_media,
                ".dossier-telemetry-cell:nth-child(odd)",
                "border-right",
            ),
            Some("none"),
            "stacked single-column .dossier-telemetry-cell must clear odd-cell border-right"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".dossier-release-date", "white-space"),
            Some("nowrap"),
            ".dossier-release-date must keep ISO YYYY-MM-DD dates on a single line (white-space: nowrap)"
        );

        let desktop_recipe_fs = resolve_css_prop_px(
            &rules,
            None,
            ".dossier-recipe-row",
            "font-size",
            1440.0,
            900.0,
            1440.0,
        )
        .expect("desktop .dossier-recipe-row font-size");
        let land_recipe_fs = resolve_css_prop_px(
            &rules,
            land_dossier_media,
            ".dossier-recipe-row",
            "font-size",
            844.0,
            390.0,
            844.0,
        )
        .expect("landscape .dossier-recipe-row font-size");
        let desktop_ban_fs = resolve_css_prop_px(
            &rules,
            None,
            ".dossier-ban-badge",
            "font-size",
            1440.0,
            900.0,
            1440.0,
        )
        .expect("desktop .dossier-ban-badge font-size");
        let land_ban_fs = resolve_css_prop_px(
            &rules,
            land_dossier_media,
            ".dossier-ban-badge",
            "font-size",
            844.0,
            390.0,
            844.0,
        )
        .expect("landscape .dossier-ban-badge font-size");
        assert!(
            land_recipe_fs < desktop_recipe_fs && land_ban_fs < desktop_ban_fs,
            "landscape dossier typography must scale down cleanly vs desktop (recipe: {land_recipe_fs} < {desktop_recipe_fs}, ban: {land_ban_fs} < {desktop_ban_fs})"
        );
        for md_sel in [".dossier-md-unavailable-badge", ".md-rarity-badge"] {
            let desktop_md_fs =
                resolve_css_prop_px(&rules, None, md_sel, "font-size", 1440.0, 900.0, 1440.0)
                    .unwrap_or_else(|| panic!("desktop {md_sel} font-size"));
            let land_md_fs = resolve_css_prop_px(
                &rules,
                land_dossier_media,
                md_sel,
                "font-size",
                844.0,
                390.0,
                844.0,
            )
            .unwrap_or_else(|| panic!("landscape {md_sel} font-size"));
            assert!(
                land_md_fs < desktop_md_fs,
                "landscape {md_sel} typography must scale down cleanly vs desktop ({land_md_fs} < {desktop_md_fs})"
            );
        }
    }

    #[test]
    fn semantic_typography_and_lore_box_uniformity_css_invariants() {
        let combined = combined_app_css();
        let stripped = strip_css_comments(&combined);
        let mut rules = Vec::new();
        parse_css_blocks_in_scope(&stripped, None, &mut rules);

        // 1. Semantic 5-step typography scale (+ hero heading) defined on `:root` using smooth fluid `clamp(...)`
        for token in [
            "--fs-hero",
            "--fs-title",
            "--fs-body",
            "--fs-ui",
            "--fs-badge",
            "--fs-label",
        ] {
            let expr = find_rule_prop(&rules, None, ":root", token)
                .unwrap_or_else(|| panic!(":root must define {token}"));
            assert!(
                expr.starts_with("clamp("),
                ":root {token} must use smooth fluid clamp(...), got {expr}"
            );
            let px_390 = eval_css_length_px(expr, 390.0, 844.0, 390.0)
                .unwrap_or_else(|| panic!("evaluate {token} at 390x844"));
            let px_844_land = eval_css_length_px(expr, 844.0, 390.0, 844.0)
                .unwrap_or_else(|| panic!("evaluate {token} at 844x390"));
            let px_1024 = eval_css_length_px(expr, 1024.0, 768.0, 1024.0)
                .unwrap_or_else(|| panic!("evaluate {token} at 1024x768"));
            let px_1920 = eval_css_length_px(expr, 1920.0, 1080.0, 1920.0)
                .unwrap_or_else(|| panic!("evaluate {token} at 1920x1080"));
            let px_3440 = eval_css_length_px(expr, 3440.0, 1440.0, 3440.0)
                .unwrap_or_else(|| panic!("evaluate {token} at 3440x1440"));
            assert!(
                (px_390 - px_844_land).abs() < 1e-6,
                "{token} must be aspect-ratio aware via vmin so 390x844 ({px_390}) and 844x390 ({px_844_land}) match without landscape bloat"
            );
            assert!(
                px_390 <= px_1024 && px_1024 <= px_1920 && px_1920 <= px_3440,
                "{token} must scale monotonically ({px_390} -> {px_1024} -> {px_1920} -> {px_3440})"
            );
        }

        // Strict ordering of the 5-step scale at desktop 1920x1080: title > body > ui > badge > label
        let eval_tok = |t: &str| {
            let e = find_rule_prop(&rules, None, ":root", t).unwrap();
            eval_css_length_px(e, 1920.0, 1080.0, 1920.0).unwrap()
        };
        assert!(eval_tok("--fs-title") > eval_tok("--fs-body"));
        assert!(eval_tok("--fs-body") > eval_tok("--fs-ui"));
        assert!(eval_tok("--fs-ui") > eval_tok("--fs-badge"));
        assert!(eval_tok("--fs-badge") > eval_tok("--fs-label"));

        // 2. Unified `--fs-*` tokens across Left Dossier and Right Inspector
        for label_sel in [
            ".telemetry-cell-label",
            ".dossier-ledger-label",
            ".dossier-role-cat-label",
            ".dossier-ruling-label",
            ".recipes-header-title",
            ".section-tag",
        ] {
            assert_eq!(
                find_rule_prop(&rules, None, label_sel, "font-size"),
                Some("var(--fs-label)"),
                "{label_sel} must use unified var(--fs-label)"
            );
        }
        for badge_sel in [
            ".dossier-era-badge",
            ".dossier-ban-badge",
            ".dossier-md-unavailable-badge",
            ".md-rarity-badge",
            ".dossier-centrality-pill",
            ".dossier-archetype-pill",
            ".dossier-role-tag",
            ".dossier-ruling-badge",
            ".legend-chip",
            ".psct-badge",
            ".psct-clause-tag",
        ] {
            assert_eq!(
                find_rule_prop(&rules, None, badge_sel, "font-size"),
                Some("var(--fs-badge)"),
                "{badge_sel} must use unified var(--fs-badge)"
            );
        }
        // Master Duel rarity emblems must run zero infinite animations and zero resting will-change,
        // and legacy .hero-card-rarity-bar / .mdm-tile-header / .md-rarity-tile rules must not exist
        for md_plate_sel in [
            ".md-rarity-badge",
            ".md-rarity-plate",
            ".md-rarity-foil",
            ".md-rarity-ur",
            ".md-rarity-sr",
            ".md-rarity-r",
            ".md-rarity-n",
        ] {
            assert_eq!(
                find_rule_prop(&rules, None, md_plate_sel, "animation"),
                None,
                "{md_plate_sel} must not run resting CSS animations"
            );
            assert_eq!(
                find_rule_prop(&rules, None, md_plate_sel, "will-change"),
                None,
                "{md_plate_sel} must not set will-change on resting elements"
            );
        }
        // WebKit/iOS Safari regression guard: .md-rarity-plate must declare definite height &
        // width (never width: auto + aspect-ratio around an in-flow <svg>) so the inline SVG
        // never inflates .md-rarity-badge to the 300px replaced-element fallback width.
        assert_eq!(
            find_rule_prop(&rules, None, ".md-rarity-plate", "height"),
            Some("var(--md-rarity-h)"),
            ".md-rarity-plate must size height from --md-rarity-h"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".md-rarity-plate", "width"),
            Some("calc(var(--md-rarity-h) * 56 / 24)"),
            ".md-rarity-plate must declare explicit calc width instead of width: auto"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".md-rarity-glyphs", "position"),
            Some("absolute"),
            ".md-rarity-glyphs must be absolutely positioned so the SVG cannot inflate flex width"
        );
        for removed_sel in [
            ".hero-card-rarity-bar",
            ".mdm-tile-header",
            ".mdm-tile-rarity-slot",
            ".md-rarity-tile",
            ".hover-card-title-row",
        ] {
            assert!(
                !rules.iter().any(|rule| rule.selectors.iter().any(|sel| sel
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | '>' | '+' | '~' | ':'))
                    .any(|tok| tok == removed_sel))),
                "removed selector {removed_sel} must not remain in web/styles.css"
            );
        }
        assert_eq!(
            find_rule_prop(
                &rules,
                Some("(prefers-reduced-motion: reduce)"),
                ".md-rarity-ur",
                "transition"
            ),
            Some("none"),
            ".md-rarity-ur must disable hover transition under prefers-reduced-motion: reduce"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".psct-inspector-body", "font-size"),
            Some("var(--fs-body)")
        );

        // 3. 100% Intra-Card Lore Box Typography Uniformity & Text-Autosizer Immunity
        assert_eq!(
            find_rule_prop(&rules, None, ".ygo-lore-box", "-webkit-text-size-adjust"),
            Some("none !important"),
            ".ygo-lore-box must disable Blink/WebKit text-size-adjust inside SVG foreignObject"
        );
        assert!(
            find_rule_prop(&rules, None, ".ygo-pendulum-lore-box", "font-size").is_some(),
            ".ygo-pendulum-lore-box must be explicitly styled alongside .ygo-pendulum-lore"
        );

        for lore_child_sel in [
            ".ygo-lore-box .psct-block",
            ".ygo-lore-box .psct-material",
            ".ygo-lore-box .psct-summon-cond",
            ".ygo-lore-box .psct-effect",
            ".ygo-lore-box .psct-effect-num",
            ".ygo-lore-box .psct-effect-body",
            ".ygo-lore-box .psct-restriction",
            ".ygo-lore-box .psct-flavor",
            ".ygo-lore-box .psct-bullet-item",
            ".ygo-lore-box .psct-condition",
            ".ygo-lore-box .psct-cost",
            ".ygo-lore-box .psct-subclause",
            ".ygo-lore-box .psct-conjunction",
            ".ygo-lore-box .psct-entity",
            ".ygo-lore-box .psct-entity-card",
            ".ygo-lore-box .psct-query-chip",
            ".ygo-lore-box .psct-badge-quick",
        ] {
            assert_eq!(
                find_rule_prop(&rules, None, lore_child_sel, "font-size"),
                Some("inherit !important"),
                "{lore_child_sel} must inherit exact .ygo-lore-box font-size"
            );
            assert_eq!(
                find_rule_prop(&rules, None, lore_child_sel, "line-height"),
                Some("inherit !important"),
                "{lore_child_sel} must inherit exact .ygo-lore-box line-height"
            );
        }

        // Across ALL rules and @media scopes, no `.ygo-lore-box ...` child rule may declare a divergent font-size
        for rule in &rules {
            for &sel in &rule.selectors {
                if sel.starts_with(".ygo-lore-box ") || sel.starts_with(".ygo-pendulum-lore-box ") {
                    for &(prop, val) in &rule.declarations {
                        if prop == "font-size" {
                            assert_eq!(
                                val, "inherit !important",
                                "divergent font-size '{val}' on '{sel}' in media {:?} breaks intra-card lore uniformity",
                                rule.media
                            );
                        }
                    }
                }
            }
        }

        // 4. Hero Overview Header Grid Decoupling, Switch Card Chip Typography, & Non-Orphaning Stat Pill
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-overview-top", "display"),
            Some("grid"),
            ".hero-overview-top must use CSS Grid so .hero-overview-badges spans full width beneath row 1"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-overview-title-group", "display"),
            Some("contents"),
            ".hero-overview-title-group must use display: contents so title and badges place cleanly into .hero-overview-top grid"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-overview-badges", "grid-column"),
            Some("1 / -1"),
            ".hero-overview-badges must span full width across both grid columns"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-overview-top .filter-chip", "font-size"),
            Some("var(--fs-ui)"),
            "Switch Card (.hero-overview-top .filter-chip) must scale on var(--fs-ui)"
        );
        for compact_media in [
            "(max-width: 1120px) and (max-height: 520px)",
            "(max-width: 680px)",
            "(max-height: 520px)",
        ] {
            assert!(
                find_rule_prop(
                    &rules,
                    Some(compact_media),
                    ".hero-overview-top .filter-chip",
                    "padding"
                )
                .is_some(),
                ".hero-overview-top .filter-chip must have compact padding in @media {compact_media}"
            );
        }
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-stat-pill", "flex-wrap"),
            Some("nowrap"),
            ".hero-stat-pill must keep Attribute orb inline with stat text"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-stat-pill > span", "min-width"),
            Some("0")
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".hero-stat-pill > span", "overflow-wrap"),
            Some("break-word")
        );
        for (compact_media, expected_orb_px) in [
            ("(max-width: 680px)", "16px"),
            ("(max-height: 520px)", "15px"),
        ] {
            assert_eq!(
                find_rule_prop(
                    &rules,
                    Some(compact_media),
                    ".hero-stat-pill .ui-attribute-orb-badge",
                    "width"
                ),
                Some(expected_orb_px),
                "Attribute orb in .hero-stat-pill must scale compactly in @media {compact_media}"
            );
        }
        for rule in &rules {
            for &sel in &rule.selectors {
                assert_ne!(
                    sel, ".hero-overview-top .tab-btn",
                    "dead selector .hero-overview-top .tab-btn must not appear in styles.css"
                );
                if sel == ".hero-stat-pill" {
                    for &(prop, val) in &rule.declarations {
                        if prop == "flex-wrap" {
                            assert_eq!(
                                val, "nowrap",
                                ".hero-stat-pill must never set flex-wrap: {val} (in media {:?}), which orphans the Attribute orb on row 1",
                                rule.media
                            );
                        }
                    }
                }
            }
        }

        // 5. Bullets-only NumberedEffect (`① ● ...`) inline in `.ygo-lore-box` & vertically aligned in `.psct-inspector-body`
        for inline_sel in [
            ".ygo-lore-box .psct-effect-bullets-only .psct-bullet-list",
            ".ygo-lore-box .psct-effect-bullets-only .psct-bullet-item:first-child",
            ".card-hover-preview .ygo-lore-box .psct-effect-bullets-only .psct-bullet-list",
            ".card-hover-preview .ygo-lore-box .psct-effect-bullets-only .psct-bullet-item:first-child",
        ] {
            assert_eq!(
                find_rule_prop(&rules, None, inline_sel, "display"),
                Some("inline !important"),
                "{inline_sel} must keep first bullet inline immediately after circled number"
            );
            assert_eq!(
                find_rule_prop(&rules, None, inline_sel, "margin"),
                Some("0 !important"),
                "{inline_sel} must eliminate standalone block margin"
            );
        }
        assert_eq!(
            find_rule_prop(
                &rules,
                None,
                ".ygo-lore-box .psct-effect-bullets-only .psct-bullet-item + .psct-bullet-item",
                "display"
            ),
            Some("block !important"),
            "subsequent bullets in .psct-effect-bullets-only must break onto their own lines"
        );
        assert_eq!(
            find_rule_prop(
                &rules,
                None,
                ".psct-inspector-body .psct-effect-bullets-only .psct-bullet-list",
                "margin-top"
            ),
            Some("0"),
            ".psct-inspector-body .psct-effect-bullets-only .psct-bullet-list must zero top margin so ① aligns with ●"
        );
        assert!(
            find_rule_prop(
                &rules,
                None,
                ".psct-inspector-body .psct-effect-bullets-only .psct-effect-num",
                "margin-top"
            )
            .is_some()
                && find_rule_prop(
                    &rules,
                    None,
                    ".psct-inspector-body .psct-effect-bullets-only .psct-bullet-item:first-child",
                    "padding-top"
                )
                .is_some(),
            ".psct-inspector-body .psct-effect-bullets-only must align .psct-effect-num and first bullet item vertically"
        );
    }

    #[test]
    fn section_filter_cache_retains_rc_against_aba_and_invalidates_on_index_or_popularity_epoch() {
        let index = Rc::new(sample_drawer_subset_index());
        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();
        assert!(all_summaries.len() >= 4);

        let filter_cache =
            std::cell::RefCell::new(Vec::<Option<CachedSectionFilteredCards>>::new());
        let default_filter = CardSearchFilter::default();

        // 1. Repeated Studio-style pool replacements (`Rc<[ResolvedRequirementSet]>` and `Rc<[CardSummary]>`)
        //    where caller drops the previous `Rc` before allocating the next one must NEVER suffer an ABA
        //    false hit because `CachedSectionFilteredCards` retains an owning `Rc` to the active pool.
        for window in all_summaries.windows(2).take(4) {
            let target_name = window[0].name.clone();
            let req_sets: Rc<[ResolvedRequirementSet]> = Rc::from(vec![ResolvedRequirementSet {
                label: "Studio Mentions".to_string(),
                rule_note: String::new(),
                query: CardQuery::NamedCard(window[0].id),
                cards: window.to_vec(),
            }]);
            let first = resolve_section_page_cards(
                SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
                0,
                &target_name,
                false,
                &default_filter,
                false,
                false,
                0,
                20,
                &index,
                0,
                &filter_cache,
            );
            assert!(
                first.visible_cards.iter().any(|c| c.id == window[0].id),
                "expected fresh pool card {} in filtered results",
                window[0].name
            );
            let cached_matched_rc = filter_cache.borrow()[0]
                .as_ref()
                .expect("cache slot 0 populated")
                .matched
                .clone();

            // Repeating with the exact same `Rc` + key must hit cache (`Rc::ptr_eq` on `matched`)
            let _second = resolve_section_page_cards(
                SectionPoolOwner::RequirementSets(req_sets, 0),
                0,
                &target_name,
                false,
                &default_filter,
                false,
                false,
                0,
                20,
                &index,
                0,
                &filter_cache,
            );
            let cached_after_hit = filter_cache.borrow()[0].as_ref().unwrap().matched.clone();
            assert!(
                Rc::ptr_eq(&cached_matched_rc, &cached_after_hit),
                "identical Rc + query + epoch must hit CachedSectionFilteredCards"
            );
            // `req_sets` is dropped at end of iteration while `filter_cache` still retains its own `Rc`!
        }

        // 2. Archetype `SummarySlice` owner + `popularity_epoch` invalidation:
        //    bumping `popularity_epoch` (e.g. after `Rc::make_mut` popularity sidecar update)
        //    invalidates the cached slice even when `pool_owner`, `query`, and `filter` are unchanged.
        let summary_rc: Rc<[CardSummary]> = Rc::from(all_summaries.clone());
        let mut pop_sort_filter = CardSearchFilter::default();
        pop_sort_filter.set_sort_field(CardSortField::Popularity);
        pop_sort_filter.toggle_sort_direction(); // non-default sort (`has_non_default_sort() == true`)

        let _ = resolve_section_page_cards(
            SectionPoolOwner::SummarySlice(Rc::clone(&summary_rc)),
            0,
            "",
            false,
            &pop_sort_filter,
            false,
            true,
            0,
            20,
            &index,
            0,
            &filter_cache,
        );
        let epoch0_matched = filter_cache.borrow()[0].as_ref().unwrap().matched.clone();

        // Same `popularity_epoch` (0) -> cache hit
        let _ = resolve_section_page_cards(
            SectionPoolOwner::SummarySlice(Rc::clone(&summary_rc)),
            0,
            "",
            false,
            &pop_sort_filter,
            false,
            true,
            0,
            20,
            &index,
            0,
            &filter_cache,
        );
        assert!(Rc::ptr_eq(
            &epoch0_matched,
            &filter_cache.borrow()[0].as_ref().unwrap().matched
        ));

        // Bumped `popularity_epoch` (1) -> cache miss & recomputation
        let _ = resolve_section_page_cards(
            SectionPoolOwner::SummarySlice(Rc::clone(&summary_rc)),
            0,
            "",
            false,
            &pop_sort_filter,
            false,
            true,
            0,
            20,
            &index,
            1,
            &filter_cache,
        );
        let epoch1_matched = filter_cache.borrow()[0].as_ref().unwrap().matched.clone();
        assert!(
            !Rc::ptr_eq(&epoch0_matched, &epoch1_matched),
            "bumping popularity_epoch must invalidate CachedSectionFilteredCards"
        );

        // Smaller `CardIndex` (`index_len` change) also invalidates cleanly
        let smaller_index = Rc::new(CardIndex::from_cards_and_archetypes(
            index.cards()[..2].to_vec(),
            Vec::new(),
        ));
        let _ = resolve_section_page_cards(
            SectionPoolOwner::SummarySlice(summary_rc),
            0,
            "",
            false,
            &pop_sort_filter,
            false,
            true,
            0,
            20,
            &smaller_index,
            1,
            &filter_cache,
        );
        let smaller_idx_matched = filter_cache.borrow()[0].as_ref().unwrap().matched.clone();
        assert!(
            !Rc::ptr_eq(&epoch1_matched, &smaller_idx_matched),
            "changing CardIndex / index_len must invalidate CachedSectionFilteredCards"
        );
    }

    #[test]
    fn filter_similar_cards_refs_enforces_match_tier_plus_strict_sort_parity_and_none_index_fallback(
    ) {
        use std::cmp::Ordering;
        use ygo_psct_core::query::SortDirection;
        use ygo_psct_core::types::{Attribute, Race};

        let make_card = |id: u32,
                         name: &str,
                         card_type: CardType,
                         atk: i32,
                         def: i32,
                         level: u32,
                         release_date: u16| CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk,
            def,
            level,
            race: if card_type.is_monster() {
                Race::DRAGON
            } else {
                Race::empty()
            },
            attribute: if card_type.is_monster() {
                Attribute::LIGHT
            } else {
                Attribute::empty()
            },
            setcode: 0,
            desc: String::new(),
            art: None,
            release_date,
        };

        let m_eff = CardType::MONSTER | CardType::EFFECT;
        let m_pend = CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM;
        let s_norm = CardType::SPELL;
        let s_qp = CardType::SPELL | CardType::QUICKPLAY;

        let cards = vec![
            make_card(32236916, "Rainbow Bridge Bifrost", s_norm, 0, 0, 0, 9200),
            make_card(10000010, "Rainbow Bridge", s_norm, 0, 0, 0, 6500),
            make_card(10000011, "Rainbow Refraction", s_qp, 0, 0, 0, 5200),
            make_card(10000012, "Rainbow Veil", s_norm, 0, 0, 0, 4100),
            make_card(10000013, "Rainbow Dragon", m_eff, 4000, 0, 10, 3500),
            make_card(
                10000014,
                "Rainbow Pendulum Seer",
                m_pend,
                1800,
                1200,
                (8u32 << 24) | (8u32 << 16) | 4,
                7800,
            ),
            make_card(
                10000015,
                "Battlewasp - Twinbow the Attacker",
                m_eff,
                1000,
                500,
                3,
                7000,
            ),
            make_card(38033121, "Dark Magician Girl", m_eff, 2000, 1700, 6, 2000),
            make_card(47325505, "Fossil Dig", s_norm, 0, 0, 0, 4800),
        ];

        let mut index = CardIndex::from_cards_and_archetypes(cards, Vec::new());
        index.set_popularity_ranks(&[
            (10000015, 5),     // Twinbow (FuzzyDist2 for "Rainbow")
            (32236916, 23),    // Rainbow Bridge Bifrost (ExactTokens — #1 popular Rainbow card)
            (10000013, 2011),  // Rainbow Dragon
            (10000010, 3814),  // Rainbow Bridge
            (10000012, 10314), // Rainbow Veil
            (10000011, 10695), // Rainbow Refraction
            (10000014, 5000),  // Rainbow Pendulum Seer
            (47325505, 50),    // Fossil Dig (FuzzyDist1 for "dmg")
            (38033121, 500),   // Dark Magician Girl (Initialism for "dmg")
        ]);

        let all_summaries: Vec<CardSummary> = index.cards().iter().map(CardSummary::from).collect();
        let spell_summaries: Vec<CardSummary> = index
            .cards()
            .iter()
            .filter(|c| c.card_type.contains(CardType::SPELL))
            .map(CardSummary::from)
            .collect();

        // 1. Default filter, explicit set_sort_field(Popularity), and post-reset_facets() match identically
        let f_default = CardSearchFilter::default();
        let mut f_explicit_pop = CardSearchFilter::default();
        f_explicit_pop.set_sort_field(CardSortField::Popularity);
        let mut f_post_reset = CardSearchFilter::default();
        f_post_reset.set_sort_field(CardSortField::Name);
        f_post_reset.reset_facets();

        let spell_def =
            filter_similar_cards_refs(&spell_summaries, "Rainbow", &f_default, Some(&index));
        let spell_exp =
            filter_similar_cards_refs(&spell_summaries, "Rainbow", &f_explicit_pop, Some(&index));
        let spell_rst =
            filter_similar_cards_refs(&spell_summaries, "Rainbow", &f_post_reset, Some(&index));
        let spell_ids: Vec<u32> = spell_def.iter().map(|c| c.id).collect();
        assert_eq!(
            spell_ids,
            spell_exp.iter().map(|c| c.id).collect::<Vec<_>>()
        );
        assert_eq!(
            spell_ids,
            spell_rst.iter().map(|c| c.id).collect::<Vec<_>>()
        );
        // Spell-scoped "Rainbow" ranks Rainbow Bridge Bifrost #1 (strictly by popularity within ExactTokens)
        assert_eq!(spell_def[0].name, "Rainbow Bridge Bifrost");
        assert_eq!(spell_def[1].name, "Rainbow Bridge");
        assert_eq!(spell_def[2].name, "Rainbow Veil");
        assert_eq!(spell_def[3].name, "Rainbow Refraction");

        // "Rainbow Bridge" ranks ExactName ("Rainbow Bridge") #1 then ExactTokens ("Rainbow Bridge Bifrost") #2
        let rb_spell =
            filter_similar_cards_refs(&spell_summaries, "Rainbow Bridge", &f_default, Some(&index));
        assert_eq!(rb_spell[0].name, "Rainbow Bridge");
        assert_eq!(rb_spell[1].name, "Rainbow Bridge Bifrost");

        // 2. Parity with CardIndex::filter_cards across Popularity (Desc/Asc) and all 7 non-Popularity fields x 2 directions
        let pq_rainbow = PreparedQuery::new("Rainbow");
        for field in [
            CardSortField::Popularity,
            CardSortField::ReleaseDate,
            CardSortField::Name,
            CardSortField::Atk,
            CardSortField::Def,
            CardSortField::LevelRankLink,
            CardSortField::Scale,
            CardSortField::Centrality,
        ] {
            for dir in [SortDirection::Desc, SortDirection::Asc] {
                let f = CardSearchFilter {
                    sort_by: Some(field),
                    sort_dir: Some(dir),
                    ..Default::default()
                };

                for query in ["", "Rainbow"] {
                    let drawer_res =
                        filter_similar_cards_refs(&all_summaries, query, &f, Some(&index));
                    let (_, core_res) = index.filter_cards(query, &f, 50);
                    let drawer_ids: Vec<u32> = drawer_res.iter().map(|c| c.id).collect();
                    let core_ids: Vec<u32> = core_res.iter().map(|c| c.id).collect();
                    assert_eq!(
                        drawer_ids, core_ids,
                        "Drawer/Core parity mismatch for ({field:?}, {dir:?}, q={query:?})"
                    );

                    // Explicitly verify monotonicity invariant on drawer output
                    for w in drawer_res.windows(2) {
                        if field == CardSortField::Popularity && !query.is_empty() {
                            let ta = index
                                .match_card_tier(w[0].id, &w[0].name, &pq_rainbow)
                                .unwrap();
                            let tb = index
                                .match_card_tier(w[1].id, &w[1].name, &pq_rainbow)
                                .unwrap();
                            assert!(ta <= tb);
                            if ta == tb {
                                assert_ne!(
                                    compare_sortable_cards(
                                        &w[0].to_sortable(Some(&index)),
                                        &w[1].to_sortable(Some(&index)),
                                        field,
                                        dir,
                                    ),
                                    Ordering::Greater
                                );
                            }
                        } else {
                            assert_ne!(
                                compare_sortable_cards(
                                    &w[0].to_sortable(Some(&index)),
                                    &w[1].to_sortable(Some(&index)),
                                    field,
                                    dir,
                                ),
                                Ordering::Greater
                            );
                        }
                    }
                }
            }
        }

        // 3. `index: None` fallback still enforces MatchTier under Popularity and strict sort under non-Popularity fields
        let none_rb = filter_similar_cards_refs(&all_summaries, "Rainbow Bridge", &f_default, None);
        assert_eq!(none_rb[0].name, "Rainbow Bridge");
        assert_eq!(none_rb[1].name, "Rainbow Bridge Bifrost");

        let none_dmg = filter_similar_cards_refs(&all_summaries, "dmg", &f_default, None);
        assert_eq!(none_dmg[0].name, "Dark Magician Girl");
        assert_eq!(none_dmg[1].name, "Fossil Dig");

        let mut f_atk = CardSearchFilter::default();
        f_atk.set_sort_field(CardSortField::Atk);
        let none_atk = filter_similar_cards_refs(&all_summaries, "Rainbow", &f_atk, None);
        assert_eq!(none_atk[0].name, "Rainbow Dragon");
        for w in none_atk.windows(2) {
            assert_ne!(
                compare_sortable_cards(
                    &w[0].to_sortable(None),
                    &w[1].to_sortable(None),
                    CardSortField::Atk,
                    SortDirection::Desc,
                ),
                Ordering::Greater
            );
        }
    }

    #[test]
    fn inline_expand_subtitle_anchor_sync_and_css_invariants() {
        use std::cell::RefCell;
        use ygo_psct_core::query::{CardCategoryFilter, CardQuery};
        use ygo_psct_core::rate_limiter::{
            compute_inline_expanded_drawer_tilings, MAX_INLINE_EXPANDED_DRAWER_CARDS,
        };

        // 1. Subtitle formatting across uniform collapsed, single expanded, and mixed multi-section drawers
        let uniform_collapsed = compute_inline_expanded_drawer_tilings(
            5,
            2,
            &[false, false],
            &[80, 80],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(
            format_drawer_per_page_summary(&uniform_collapsed),
            "20 per page"
        );

        let mixed_expanded = compute_inline_expanded_drawer_tilings(
            5,
            2,
            &[true, false],
            &[80, 80],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(
            format_drawer_per_page_summary(&mixed_expanded),
            "20–40 per page"
        );

        let single_expanded = compute_inline_expanded_drawer_tilings(
            5,
            1,
            &[true],
            &[95],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(
            format_drawer_per_page_summary(&single_expanded),
            "40 per page"
        );
        assert!(format_drawer_per_page_summary(&[]).contains("0 per page"));

        // 2. End-to-end bidirectional anchor preservation across binary inline expand/collapse and Full View modal
        let index = Rc::new(sample_drawer_subset_index());
        let cards: Vec<CardSummary> = (0..95)
            .map(|i| {
                let mut base = CardSummary::from(&index.cards()[i % index.cards().len()]);
                base.id = 90000000 + i as u32;
                base.name = format!("Sample Card {:03}", i + 1);
                base
            })
            .collect();
        let req_sets: Rc<[ResolvedRequirementSet]> = Rc::from(vec![ResolvedRequirementSet {
            label: "Monsters".to_string(),
            rule_note: String::new(),
            query: CardQuery::Category(CardCategoryFilter::Monster),
            cards,
        }]);
        let filter_cache = RefCell::new(Vec::new());
        let default_filter = CardSearchFilter::default();

        // Start collapsed (5 cols * 4 rows = 20/page) on Page 3 (anchor_idx = 40 -> card #41)
        let collapsed_plan = compute_inline_expanded_drawer_tilings(
            5,
            1,
            &[false],
            &[95],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        let mut anchor_idx = 40usize;
        let collapsed_page = resolve_section_page_cards(
            SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
            0,
            "",
            false,
            &default_filter,
            false,
            false,
            anchor_idx,
            collapsed_plan.effective_tiling.per_page,
            &index,
            0,
            &filter_cache,
        );
        let anchor_card_id = collapsed_page.visible_cards[0].id;
        assert_eq!(collapsed_page.current_page, 2);
        assert_eq!(collapsed_page.range_start, 41);
        assert_eq!(collapsed_page.range_end, 60);

        // Inline Expand in one click (4 -> 8 rows = 40/page, 2x): anchor card remains visible on Page 2 / 3
        let expanded_plan = compute_inline_expanded_drawer_tilings(
            5,
            1,
            &[true],
            &[95],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        assert_eq!(expanded_plan.effective_tiling.rows, 8);
        assert_eq!(expanded_plan.effective_tiling.per_page, 40);
        let expanded_page = resolve_section_page_cards(
            SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
            0,
            "",
            false,
            &default_filter,
            false,
            false,
            anchor_idx,
            expanded_plan.effective_tiling.per_page,
            &index,
            0,
            &filter_cache,
        );
        assert_eq!(expanded_page.total_pages, 3);
        assert_eq!(expanded_page.current_page, 1);
        assert!(expanded_page
            .visible_cards
            .iter()
            .any(|c| c.id == anchor_card_id));

        // Open Full View modal (e.g., 28/page), step Next page inside modal -> updates shared anchor_idx
        let modal_tiling = compute_explorer_grid_tiling(1246.0, 855.0);
        let modal_page_before = resolve_section_page_cards(
            SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
            0,
            "",
            false,
            &default_filter,
            false,
            false,
            anchor_idx,
            modal_tiling.per_page,
            &index,
            0,
            &filter_cache,
        );
        assert!(modal_page_before
            .visible_cards
            .iter()
            .any(|c| c.id == anchor_card_id));
        assert!(modal_page_before.has_next);
        anchor_idx = (modal_page_before.current_page + 1) * modal_tiling.per_page;
        let modal_next_first_id = req_sets[0].cards[anchor_idx].id;

        // Close Full View modal: inline expanded section preserves modal's new anchor card
        let synced_inline = resolve_section_page_cards(
            SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
            0,
            "",
            false,
            &default_filter,
            false,
            false,
            anchor_idx,
            expanded_plan.effective_tiling.per_page,
            &index,
            0,
            &filter_cache,
        );
        assert!(synced_inline
            .visible_cards
            .iter()
            .any(|c| c.id == modal_next_first_id));

        // Collapse inline back to 20/page: still contains modal_next_first_id
        let synced_collapsed = resolve_section_page_cards(
            SectionPoolOwner::RequirementSets(Rc::clone(&req_sets), 0),
            0,
            "",
            false,
            &default_filter,
            false,
            false,
            anchor_idx,
            collapsed_plan.effective_tiling.per_page,
            &index,
            0,
            &filter_cache,
        );
        assert!(synced_collapsed
            .visible_cards
            .iter()
            .any(|c| c.id == modal_next_first_id));

        // 3. CSS styling invariants for seamless full-bleed single-control Expand / Collapse footer strip
        let css = combined_app_css();
        let mut rules = Vec::new();
        parse_css_blocks_in_scope(&css, None, &mut rules);
        assert_eq!(
            find_rule_prop(&rules, None, ".requirement-set-box", "padding"),
            Some("var(--req-box-pad)"),
            ".requirement-set-box padding must be driven by --req-box-pad so the footer strip stays mathematically flush"
        );
        assert!(
            find_rule_prop(&rules, None, ".requirement-set-box", "--req-box-pad").is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-width: 680px)"),
                    ".requirement-set-box",
                    "--req-box-pad"
                )
                .is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-height: 520px)"),
                    ".requirement-set-box",
                    "--req-box-pad"
                )
                .is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-width: 480px)"),
                    ".requirement-set-box",
                    "--req-box-pad"
                )
                .is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-width: 360px)"),
                    ".requirement-set-box",
                    "--req-box-pad"
                )
                .is_some(),
            ".requirement-set-box must update --req-box-pad across every responsive breakpoint"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-expand-bar", "display"),
            Some("flex")
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-expand-bar", "padding"),
            Some("0")
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-expand-bar", "overflow"),
            Some("hidden")
        );
        assert!(
            find_rule_prop(&rules, None, ".section-inline-expand-bar", "margin")
                .is_some_and(|v| v.contains("calc(var(--req-box-pad) * -1)")),
            ".section-inline-expand-bar must bleed flush to .requirement-set-box left/right/bottom edges via --req-box-pad"
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-expand-btn", "width"),
            Some("100%")
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-collapse-btn", "width"),
            Some("100%")
        );
        assert_eq!(
            find_rule_prop(&rules, None, ".section-inline-expand-btn", "border"),
            Some("0")
        );
        assert!(
            find_rule_prop(
                &rules,
                None,
                ".section-inline-expand-btn + .section-inline-collapse-btn",
                "border-left"
            )
            .is_none(),
            "Mutually exclusive binary Expand/Collapse strip must NOT include dual-button split-bar divider CSS"
        );
        assert!(
            find_rule_prop(&rules, None, ".section-inline-expand-btn", "will-change").is_none()
                && find_rule_prop(&rules, None, ".section-inline-collapse-btn", "will-change")
                    .is_none()
                && find_rule_prop(&rules, None, ".section-inline-expand-bar", "animation")
                    .is_none(),
            "Inline expand strip must not introduce resting will-change or idle animations"
        );
        assert!(
            find_rule_prop(
                &rules,
                None,
                ".section-inline-expand-btn:focus-visible",
                "outline"
            )
            .is_some()
                && find_rule_prop(
                    &rules,
                    None,
                    ".section-inline-collapse-btn:focus-visible",
                    "outline"
                )
                .is_some()
                && find_rule_prop(
                    &rules,
                    None,
                    ".section-inline-expand-btn:focus-visible",
                    "outline-offset"
                ) == Some("-2px")
                && find_rule_prop(
                    &rules,
                    None,
                    ".section-inline-collapse-btn:focus-visible",
                    "outline-offset"
                ) == Some("-2px"),
            "Inline expand and collapse strips must define inset :focus-visible outlines without clipping"
        );
        assert!(
            find_rule_prop(
                &rules,
                Some("(max-width: 860px), (max-height: 520px)"),
                ".section-inline-expand-btn",
                "padding"
            )
            .is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-height: 520px)"),
                    ".section-inline-expand-btn",
                    "padding"
                )
                .is_some()
                && find_rule_prop(
                    &rules,
                    Some("(max-width: 480px)"),
                    ".section-inline-expand-btn",
                    "padding"
                )
                .is_some(),
            "Inline expand strip must define responsive segment padding across tablet, landscape, and mobile breakpoints"
        );
    }

    #[test]
    fn inline_expand_and_collapse_focus_handoff_preserves_active_section_scope() {
        use ygo_psct_core::rate_limiter::{
            compute_inline_expanded_drawer_tilings, MAX_INLINE_EXPANDED_DRAWER_CARDS,
        };

        // Binary Expand ALWAYS unmounts Expand and mounts Collapse -> hands off focus to Collapse
        assert_eq!(
            resolve_inline_expand_focus_handoff(ExpandedSectionOrigin::RelatedCards),
            InlineFocusHandoffTarget {
                primary_attr: "data-inline-collapse-section",
                fallback_attr: "data-expand-section",
            }
        );
        assert_eq!(
            resolve_inline_expand_focus_handoff(ExpandedSectionOrigin::Archetype),
            InlineFocusHandoffTarget {
                primary_attr: "data-inline-collapse-archetype",
                fallback_attr: "data-expand-archetype",
            }
        );

        // Collapse when match_count > base per_page -> prefers Expand with Full View fallback
        let expanded = compute_inline_expanded_drawer_tilings(
            4,
            2,
            &[true, false],
            &[50, 80],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        assert_eq!(
            resolve_inline_collapse_focus_handoff(
                ExpandedSectionOrigin::RelatedCards,
                expanded,
                50,
            ),
            InlineFocusHandoffTarget {
                primary_attr: "data-inline-expand-section",
                fallback_attr: "data-expand-section",
            }
        );
        assert_eq!(
            resolve_inline_collapse_focus_handoff(ExpandedSectionOrigin::Archetype, expanded, 50),
            InlineFocusHandoffTarget {
                primary_attr: "data-inline-expand-archetype",
                fallback_attr: "data-expand-archetype",
            }
        );

        // Collapse when filtered down to <= base per_page -> targets Full View directly
        assert_eq!(
            resolve_inline_collapse_focus_handoff(
                ExpandedSectionOrigin::RelatedCards,
                expanded,
                16,
            ),
            InlineFocusHandoffTarget {
                primary_attr: "data-expand-section",
                fallback_attr: "data-expand-section",
            }
        );
        assert_eq!(
            resolve_inline_collapse_focus_handoff(ExpandedSectionOrigin::Archetype, expanded, 4),
            InlineFocusHandoffTarget {
                primary_attr: "data-expand-archetype",
                fallback_attr: "data-expand-archetype",
            }
        );
    }

    #[test]
    fn multi_panel_related_and_archetype_drawers_show_expand_bar_on_every_multi_page_panel_with_2x_3x_cap(
    ) {
        use ygo_psct_core::compile_card;
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::rate_limiter::{
            compute_inline_expanded_drawer_tilings, MAX_INLINE_EXPANDED_DRAWER_CARDS,
            MAX_INLINE_EXPANDED_SECTION_ROWS,
        };
        use ygo_psct_core::requirements::build_resolved_requirements;

        let index = CardIndex::cached_corpus_index();
        // Multi-panel Dragon & multi-archetype cards covering Related Cards and Archetype drawers
        const TEST_CARD_IDS: &[u32] = &[
            41620959, // Dragon Shrine (Dragon Monsters + Dragon Normal Monsters)
            6853254,  // Return of the Dragon Lords (Level 7/8 Dragon + Dragon Monsters)
            89943723, // Elemental HERO Neos (3 archetypes: Elemental HERO, Neos, HERO)
            16178681, // Odd-Eyes Pendulum Dragon (2 Related + 3 Archetypes: 12, 65, 54)
            37818794, // Red-Eyes Dark Dragoon (2 Related: 2 & 755 + 3 Archetypes)
            59822133, // Blue-Eyes Spirit Dragon (3 multi-page Related + 1 Archetype)
        ];

        for &card_id in TEST_CARD_IDS {
            let card = index.get_card(card_id).expect("corpus card exists");
            let doc = compile_card(card, Some(index));
            let req_sets = build_resolved_requirements(card, &doc, index);
            let arch_sections = build_resolved_archetype_sections(card, index);

            for cols in [4usize, 6, 9] {
                let expected_expanded_rows_cap = |base_rows: usize| {
                    base_rows
                        .saturating_mul(3)
                        .min(MAX_INLINE_EXPANDED_SECTION_ROWS)
                };

                // 1. Audit Related Cards panels
                if !req_sets.is_empty() {
                    let counts: Vec<usize> = req_sets.iter().map(|s| s.cards.len()).collect();
                    let collapsed = compute_inline_expanded_drawer_tilings(
                        cols,
                        counts.len(),
                        &[],
                        &counts,
                        MAX_DRAWER_TOTAL_CARDS,
                        MAX_INLINE_EXPANDED_DRAWER_CARDS,
                    );
                    for (idx, (&count, &plan)) in counts.iter().zip(&collapsed).enumerate() {
                        if count > plan.base_tiling.per_page {
                            assert!(
                                plan.should_show_controls(count),
                                "Related panel {idx} on {} ({count} cards > base {}) MUST show Expand bar at {cols} cols",
                                card.name,
                                plan.base_tiling.per_page
                            );
                        } else {
                            assert!(
                                !plan.should_show_controls(count),
                                "Single-page Related panel {idx} on {} ({count} cards <= base {}) must omit Expand bar",
                                card.name,
                                plan.base_tiling.per_page
                            );
                        }
                    }

                    // Expand each multi-page panel individually: verify 2x-3x cap AND that all
                    // collapsed multi-page siblings STILL retain their Expand bar.
                    for expand_idx in 0..counts.len() {
                        if counts[expand_idx] <= collapsed[expand_idx].base_tiling.per_page {
                            continue;
                        }
                        let mut flags = vec![false; counts.len()];
                        flags[expand_idx] = true;
                        let plans = compute_inline_expanded_drawer_tilings(
                            cols,
                            counts.len(),
                            &flags,
                            &counts,
                            MAX_DRAWER_TOTAL_CARDS,
                            MAX_INLINE_EXPANDED_DRAWER_CARDS,
                        );
                        let cap_rows =
                            expected_expanded_rows_cap(plans[expand_idx].base_tiling.rows);
                        assert!(
                            plans[expand_idx].effective_tiling.rows <= cap_rows,
                            "Expanded Related panel {expand_idx} on {} exceeded 2x-3x cap ({} > {cap_rows}) at {cols} cols",
                            card.name,
                            plans[expand_idx].effective_tiling.rows
                        );
                        assert!(
                            plans[expand_idx].is_expanded
                                && !plans[expand_idx].can_expand(counts[expand_idx])
                        );
                        for (sib_idx, (&sib_count, &sib_plan)) in
                            counts.iter().zip(&plans).enumerate()
                        {
                            if sib_idx != expand_idx && sib_count > sib_plan.base_tiling.per_page {
                                assert!(
                                    sib_plan.can_expand(sib_count)
                                        && sib_plan.should_show_controls(sib_count),
                                    "Collapsed Related sibling {sib_idx} on {} lost Expand bar when panel {expand_idx} expanded at {cols} cols",
                                    card.name
                                );
                            }
                        }
                    }
                }

                // 2. Audit Archetype panels (All Archetypes + single-focus chip)
                if !arch_sections.is_empty() {
                    let counts: Vec<usize> = arch_sections.iter().map(|s| s.cards.len()).collect();
                    let collapsed = compute_inline_expanded_drawer_tilings(
                        cols,
                        counts.len(),
                        &[],
                        &counts,
                        MAX_DRAWER_TOTAL_CARDS,
                        MAX_INLINE_EXPANDED_DRAWER_CARDS,
                    );
                    for (idx, (&count, &plan)) in counts.iter().zip(&collapsed).enumerate() {
                        if count > plan.base_tiling.per_page {
                            assert!(
                                plan.should_show_controls(count),
                                "Archetype panel {idx} on {} ({count} cards > base {}) MUST show Expand bar at {cols} cols",
                                card.name,
                                plan.base_tiling.per_page
                            );
                        } else {
                            assert!(!plan.should_show_controls(count));
                        }
                    }

                    // Single-focus chip view for each archetype section
                    for &count in &counts {
                        let focused = compute_inline_expanded_drawer_tilings(
                            cols,
                            1,
                            &[true],
                            &[count],
                            MAX_DRAWER_TOTAL_CARDS,
                            MAX_INLINE_EXPANDED_DRAWER_CARDS,
                        )[0];
                        let cap_rows = expected_expanded_rows_cap(focused.base_tiling.rows);
                        assert!(focused.effective_tiling.rows <= cap_rows);
                        if count > focused.base_tiling.per_page {
                            assert!(focused.effective_tiling.rows > focused.base_tiling.rows);
                        }
                    }
                }
            }
        }
    }
}
