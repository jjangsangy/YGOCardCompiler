//! Rate limiter (`<= 15` cards/second) for `images.ygoprodeck.com` card artwork fetches
//! and `<= 256` active card download budget / pagination helpers for explorer and similar cards views.

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

/// Maximum card artwork requests permitted per 1-second (1000 ms) sliding window.
/// YGOProDeck bans clients exceeding 20 req/s; we enforce a strict 15 cards/second limit.
pub const MAX_ARTWORK_CARDS_PER_SECOND: usize = 15;

/// Sliding window duration in milliseconds (1 second).
pub const RATE_LIMIT_WINDOW_MS: u64 = 1000;

/// Minimum spacing in milliseconds between consecutive artwork requests (`ceil(1000 / 15) = 67ms`).
pub const MIN_REQUEST_SPACING_MS: u64 = 67;

/// Hard page-wide cap: the UI queues at most 256 card artwork downloads at a time (`1` Hero +
/// `144` across up to 6 Related Cards sections = `145 <= 256`).
pub const MAX_PAGE_DOWNLOAD_CARDS: usize = 256;

/// Default page size for the Card Database Explorer overlay modal (`30` cards per page:
/// 5 full rows of 6 or 6 full rows of 5 for balanced catalog browsing).
pub const EXPLORER_MODAL_PAGE_SIZE: usize = 30;

/// Default page size for each related card section in the drawer (`24` cards per section:
/// 6 full rows of 4 or 4 full rows of 6).
pub const DEFAULT_SIMILAR_CARDS_PAGE_SIZE: usize = 24;

/// Maximum total card budget across all sections in the Related Cards drawer (`144`),
/// allowing up to 6 sections of 24 cards each (`1 Hero + 144 Drawer = 145 <= 256`).
pub const MAX_DRAWER_TOTAL_CARDS: usize = 144;

/// Minimum width in CSS pixels of a card tile in `.mdm-card-grid` and `.requirement-pills`
/// (`grid-template-columns: repeat(auto-fill, minmax(156px, 1fr))`).
pub const CARD_GRID_MIN_TILE_WIDTH_PX: f64 = 156.0;

/// Grid gap in CSS pixels between card tiles (`0.9rem` at `16px` root font size = `14.4px`).
pub const CARD_GRID_GAP_PX: f64 = 14.4;

/// Vertical height in CSS pixels of a single desktop card tile row (`112px` art + meta + borders).
pub const CARD_GRID_ROW_HEIGHT_PX: f64 = 186.0;

/// Maximum viewport width in CSS pixels for the compact tablet / mobile landscape grid breakpoint (`<= 860px`).
pub const COMPACT_GRID_MAX_WIDTH_PX: f64 = 860.0;

/// Maximum viewport height in CSS pixels for the compact mobile landscape grid breakpoint (`<= 520px`).
pub const COMPACT_GRID_MAX_HEIGHT_PX: f64 = 520.0;

/// Compact tablet (`<= 860px` width and `> 520px` height) CSS Grid minimum card tile width (`minmax(112px, 1fr)`).
pub const COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX: f64 = 112.0;

/// Compact tablet (`<= 860px` width and `> 520px` height) CSS Grid gap (`0.5rem` = `8.0px`).
pub const COMPACT_CARD_GRID_GAP_PX: f64 = 8.0;

/// Compact tablet (`<= 860px` width and `> 520px` height) CSS Grid row height (`76px` art + compact meta + borders).
pub const COMPACT_CARD_GRID_ROW_HEIGHT_PX: f64 = 130.0;

/// Landscape mobile (`<= 520px` height) CSS Grid gap (`0.4rem` = `6.4px`).
pub const LANDSCAPE_CARD_GRID_GAP_PX: f64 = 6.4;

/// Landscape mobile (`<= 520px` height) CSS Grid row height (`48px` art + 1-line compact meta + borders = `~84px`).
pub const LANDSCAPE_CARD_GRID_ROW_HEIGHT_PX: f64 = 86.0;

/// Maximum viewport width in CSS pixels for the small mobile portrait grid breakpoint (`<= 480px`).
pub const SMALL_MOBILE_GRID_MAX_WIDTH_PX: f64 = 480.0;

/// Ultra-compact mobile portrait (`<= 480px`) CSS Grid minimum card tile width (`minmax(98px, 1fr)`).
pub const SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX: f64 = 98.0;

/// Ultra-compact mobile portrait (`<= 480px`) CSS Grid gap (`0.4rem` = `6.4px`).
pub const SMALL_MOBILE_CARD_GRID_GAP_PX: f64 = 6.4;

/// Ultra-compact mobile portrait (`<= 480px`) CSS Grid row height (`68px` art + compact meta + borders).
pub const SMALL_MOBILE_CARD_GRID_ROW_HEIGHT_PX: f64 = 118.0;

/// Alias for compact mobile grid minimum tile width (`112.0px`).
pub const MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX: f64 = COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX;

/// Alias for compact mobile grid gap (`8.0px`).
pub const MOBILE_CARD_GRID_GAP_PX: f64 = COMPACT_CARD_GRID_GAP_PX;

/// Alias for compact mobile grid row height (`130.0px`).
pub const MOBILE_CARD_GRID_ROW_HEIGHT_PX: f64 = COMPACT_CARD_GRID_ROW_HEIGHT_PX;

/// Minimum number of rows per page in the Card Database Explorer modal (`#card-list`) (`1`).
pub const MIN_EXPLORER_GRID_ROWS: usize = 1;

/// Maximum rows per section in the Related Cards and Archetype drawers so narrow column counts
/// (`1..=4` cols) never explode to 8..24 vertical rows per section.
pub const MAX_SECTION_GRID_ROWS: usize = 4;

/// Default desktop inner width in CSS pixels for the Explorer modal grid (`#card-list`).
pub const DEFAULT_EXPLORER_GRID_WIDTH_PX: f64 = 1246.0;

/// Default desktop inner available height in CSS pixels for the Explorer modal grid (`#card-list`).
pub const DEFAULT_VIEWPORT_HEIGHT_PX: f64 = 575.0;

/// Default desktop inner width in CSS pixels for the right-stage drawer grids (`.requirement-pills`).
pub const DEFAULT_DRAWER_GRID_WIDTH_PX: f64 = 874.0;

/// Returns the `images.ygoprodeck.com` cropped artwork URL for a valid card Passcode.
pub fn ygoprodeck_cropped_art_url(card_id: u32) -> Option<String> {
    if card_id == 0 || card_id == 99999999 {
        return None;
    }
    // Map ProjectIgnis Token IDs not hosted directly under cards_cropped to their canonical YGOProDeck artwork ID
    let resolved_id = match card_id {
        3285552 => 3285551,
        id => id,
    };
    Some(format!(
        "https://images.ygoprodeck.com/images/cards_cropped/{resolved_id}.jpg"
    ))
}

/// Returns the `images.ygoprodeck.com` full card image URL for a valid card Passcode.
pub fn ygoprodeck_full_art_url(card_id: u32) -> Option<String> {
    if card_id == 0 || card_id == 99999999 {
        return None;
    }
    Some(format!(
        "https://images.ygoprodeck.com/images/cards/{card_id}.jpg"
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedArtworkRequest {
    pub card_id: u32,
    pub url: String,
    pub context_key: String,
    pub enqueued_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchedArtworkRequest {
    pub card_id: u32,
    pub url: String,
    pub context_key: String,
    pub dispatched_at_ms: u64,
}

/// Strict sliding-window + leaky-bucket rate limiter governing all requests to
/// `images.ygoprodeck.com` so the application never exceeds `15` cards/second.
#[derive(Debug, Clone)]
pub struct ArtworkRateLimiter {
    max_per_second: usize,
    window_ms: u64,
    min_spacing_ms: u64,
    max_queue_size: usize,
    dispatched_timestamps_ms: VecDeque<u64>,
    last_dispatch_ms: Option<u64>,
    pending_queue: VecDeque<QueuedArtworkRequest>,
    cached_card_ids: HashSet<u32>,
    total_dispatched: usize,
    total_cache_hits: usize,
    total_cancelled: usize,
    max_observed_in_window: usize,
}

impl Default for ArtworkRateLimiter {
    fn default() -> Self {
        Self::new(
            MAX_ARTWORK_CARDS_PER_SECOND,
            RATE_LIMIT_WINDOW_MS,
            MIN_REQUEST_SPACING_MS,
            MAX_PAGE_DOWNLOAD_CARDS,
        )
    }
}

impl ArtworkRateLimiter {
    pub fn new(
        max_per_second: usize,
        window_ms: u64,
        min_spacing_ms: u64,
        max_queue_size: usize,
    ) -> Self {
        let clamped_rate = max_per_second.clamp(1, MAX_ARTWORK_CARDS_PER_SECOND);
        let clamped_queue = max_queue_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        Self {
            max_per_second: clamped_rate,
            window_ms: window_ms.max(1),
            min_spacing_ms: min_spacing_ms.max(1),
            max_queue_size: clamped_queue,
            dispatched_timestamps_ms: VecDeque::with_capacity(clamped_rate + 1),
            last_dispatch_ms: None,
            pending_queue: VecDeque::with_capacity(clamped_queue),
            cached_card_ids: HashSet::new(),
            total_dispatched: 0,
            total_cache_hits: 0,
            total_cancelled: 0,
            max_observed_in_window: 0,
        }
    }

    pub fn max_per_second(&self) -> usize {
        self.max_per_second
    }

    pub fn window_ms(&self) -> u64 {
        self.window_ms
    }

    pub fn min_spacing_ms(&self) -> u64 {
        self.min_spacing_ms
    }

    pub fn pending_count(&self) -> usize {
        self.pending_queue.len()
    }

    pub fn total_dispatched(&self) -> usize {
        self.total_dispatched
    }

    pub fn total_cache_hits(&self) -> usize {
        self.total_cache_hits
    }

    pub fn cached_count(&self) -> usize {
        self.cached_card_ids.len()
    }

    pub fn is_cached(&self, card_id: u32) -> bool {
        self.cached_card_ids.contains(&card_id)
    }

    pub fn active_in_window(&mut self, now_ms: u64) -> usize {
        self.prune_expired(now_ms);
        self.dispatched_timestamps_ms.len()
    }

    pub fn total_cancelled(&self) -> usize {
        self.total_cancelled
    }

    pub fn max_observed_in_window(&self) -> usize {
        self.max_observed_in_window
    }

    /// Prunes timestamps outside `(now_ms - window_ms, now_ms]`.
    fn prune_expired(&mut self, now_ms: u64) {
        while let Some(&oldest) = self.dispatched_timestamps_ms.front() {
            if now_ms.saturating_sub(oldest) >= self.window_ms {
                self.dispatched_timestamps_ms.pop_front();
            } else {
                break;
            }
        }
    }

    /// Computes the earliest timestamp `>= now_ms` at which the next request is allowed.
    pub fn next_available_slot_ms(&mut self, now_ms: u64) -> u64 {
        self.prune_expired(now_ms);
        let spacing_ready_ms = self
            .last_dispatch_ms
            .map(|last| last.saturating_add(self.min_spacing_ms))
            .unwrap_or(now_ms);
        let window_ready_ms = if self.dispatched_timestamps_ms.len() >= self.max_per_second {
            self.dispatched_timestamps_ms
                .front()
                .map(|&oldest| oldest.saturating_add(self.window_ms))
                .unwrap_or(now_ms)
        } else {
            now_ms
        };
        now_ms.max(spacing_ready_ms).max(window_ready_ms)
    }

    /// Returns the required wait time in milliseconds before `card_id` can be resolved at `now_ms`.
    /// Cached cards bypass the rate limiter completely (`0ms` wait, `0` window slots consumed).
    pub fn wait_ms_for_card(&mut self, card_id: u32, now_ms: u64) -> u64 {
        if card_id == 0 || card_id == 99999999 || self.cached_card_ids.contains(&card_id) {
            return 0;
        }
        self.next_available_slot_ms(now_ms).saturating_sub(now_ms)
    }

    /// Attempts to acquire a rate-limit slot immediately at `now_ms`.
    /// Returns `Ok(())` if granted, or `Err(wait_ms)` with the required delay in milliseconds.
    pub fn try_acquire_now(&mut self, now_ms: u64) -> Result<(), u64> {
        let ready_ms = self.next_available_slot_ms(now_ms);
        if ready_ms > now_ms {
            return Err(ready_ms - now_ms);
        }
        self.dispatched_timestamps_ms.push_back(now_ms);
        self.last_dispatch_ms = Some(now_ms);
        self.total_dispatched += 1;
        if self.dispatched_timestamps_ms.len() > self.max_observed_in_window {
            self.max_observed_in_window = self.dispatched_timestamps_ms.len();
        }
        Ok(())
    }

    /// Resolves `card_id` at `now_ms`, bypassing the rate limiter completely if `card_id` is already cached.
    /// - Returns `Ok(true)` immediately (`0ms` wait, `0` window slots consumed) if `card_id` is a cache hit.
    /// - Returns `Ok(false)` if `card_id` is a cache miss and a network rate-limit slot was acquired at `now_ms`.
    /// - Returns `Err(wait_ms)` if `card_id` is a cache miss and the network rate limiter requires waiting `wait_ms`.
    pub fn try_acquire_for_card(&mut self, card_id: u32, now_ms: u64) -> Result<bool, u64> {
        if self.cached_card_ids.contains(&card_id) {
            self.total_cache_hits += 1;
            self.pending_queue.retain(|req| req.card_id != card_id);
            return Ok(true);
        }
        self.try_acquire_now(now_ms)?;
        self.cached_card_ids.insert(card_id);
        Ok(false)
    }

    /// Enqueues a card artwork request under `context_key` (e.g. `"similar-set-0"`, `"explorer"`).
    /// Cached cards bypass the queue completely (`total_cache_hits` incremented, returns `false`).
    /// Enforces `max_queue_size <= MAX_PAGE_DOWNLOAD_CARDS` (`256`) by dropping the oldest queued request if full.
    pub fn enqueue(&mut self, card_id: u32, context_key: &str, now_ms: u64) -> bool {
        let Some(url) = ygoprodeck_cropped_art_url(card_id) else {
            return false;
        };
        if self.cached_card_ids.contains(&card_id) {
            self.total_cache_hits += 1;
            return false;
        }
        if self.pending_queue.iter().any(|req| req.card_id == card_id) {
            return false;
        }
        while self.pending_queue.len() >= self.max_queue_size {
            self.pending_queue.pop_front();
            self.total_cancelled += 1;
        }
        self.pending_queue.push_back(QueuedArtworkRequest {
            card_id,
            url,
            context_key: context_key.to_string(),
            enqueued_at_ms: now_ms,
        });
        true
    }

    /// Cancels all pending requests belonging to `context_key` (e.g. when a user paginates or searches).
    pub fn cancel_context(&mut self, context_key: &str) -> usize {
        let before = self.pending_queue.len();
        self.pending_queue
            .retain(|req| req.context_key != context_key);
        let removed = before.saturating_sub(self.pending_queue.len());
        self.total_cancelled += removed;
        removed
    }

    /// Cancels a single pending card request if still queued.
    pub fn cancel_card(&mut self, card_id: u32) -> bool {
        let before = self.pending_queue.len();
        self.pending_queue.retain(|req| req.card_id != card_id);
        let removed = before.saturating_sub(self.pending_queue.len());
        self.total_cancelled += removed;
        removed > 0
    }

    /// Cancels all pending requests in the queue.
    pub fn cancel_all_pending(&mut self) -> usize {
        let count = self.pending_queue.len();
        self.pending_queue.clear();
        self.total_cancelled += count;
        count
    }

    /// Marks a `card_id` as cached in memory so subsequent views do not re-fetch or rate-limit it.
    pub fn mark_cached(&mut self, card_id: u32) {
        self.cached_card_ids.insert(card_id);
        self.pending_queue.retain(|req| req.card_id != card_id);
    }

    /// Drains and dispatches any queued requests that are permitted at `now_ms`.
    /// Any request whose `card_id` is already in `cached_card_ids` is drained immediately at `now_ms`
    /// without consuming a rate-limiter slot.
    pub fn drain_ready(&mut self, now_ms: u64) -> Vec<DispatchedArtworkRequest> {
        let mut out = Vec::new();
        let mut idx = 0;
        while idx < self.pending_queue.len() {
            let cid = self.pending_queue[idx].card_id;
            if self.cached_card_ids.contains(&cid) {
                if let Some(req) = self.pending_queue.remove(idx) {
                    self.total_cache_hits += 1;
                    out.push(DispatchedArtworkRequest {
                        card_id: req.card_id,
                        url: req.url,
                        context_key: req.context_key,
                        dispatched_at_ms: now_ms,
                    });
                }
            } else if idx == 0 && self.try_acquire_now(now_ms).is_ok() {
                if let Some(req) = self.pending_queue.pop_front() {
                    self.cached_card_ids.insert(req.card_id);
                    out.push(DispatchedArtworkRequest {
                        card_id: req.card_id,
                        url: req.url,
                        context_key: req.context_key,
                        dispatched_at_ms: now_ms,
                    });
                }
            } else {
                idx += 1;
            }
        }
        out
    }

    /// Schedules a burst of `card_ids` starting at `start_ms`, returning `(card_id, dispatch_ms)`
    /// for each request.
    /// - Cached cards (`is_cached(cid) == true`) bypass the rate limiter completely and resolve
    ///   immediately at `start_ms` (`wait_ms == 0`, `0` rate-limiter slots consumed).
    /// - Uncached cards are throttled under the strict 15 cards/second network rate limit and
    ///   then marked cached.
    pub fn schedule_burst(&mut self, card_ids: &[u32], start_ms: u64) -> Vec<(u32, u64)> {
        let mut schedule = Vec::with_capacity(card_ids.len());
        let mut clock_ms = start_ms;
        for &cid in card_ids {
            if cid == 0 || cid == 99999999 {
                continue;
            }
            if self.cached_card_ids.contains(&cid) {
                self.total_cache_hits += 1;
                schedule.push((cid, start_ms));
                continue;
            }
            let slot_ms = self.next_available_slot_ms(clock_ms);
            clock_ms = slot_ms;
            let _ = self.try_acquire_now(clock_ms);
            self.cached_card_ids.insert(cid);
            schedule.push((cid, clock_ms));
        }
        schedule
    }
}

/// Paginated slice result with 1-based display indices and Prev/Next state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaginatedCards<T> {
    pub items: Vec<T>,
    pub page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
    pub display_start: usize,
    pub display_end: usize,
    pub has_prev: bool,
    pub has_next: bool,
}

/// Computes the per-section page size so that `active_sections * section_page_size <= max_total_budget`
/// and never exceeds `MAX_PAGE_DOWNLOAD_CARDS` (`256`).
pub fn compute_section_page_size(active_sections: usize, max_total_budget: usize) -> usize {
    let budget = max_total_budget.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    if active_sections <= 1 {
        budget.min(DEFAULT_SIMILAR_CARDS_PAGE_SIZE)
    } else {
        (budget / active_sections).clamp(1, DEFAULT_SIMILAR_CARDS_PAGE_SIZE)
    }
}

/// Slices `all_items` into a bounded page where `page_size` is strictly clamped to `1..=MAX_PAGE_DOWNLOAD_CARDS` (`256`).
pub fn paginate_items<T: Clone>(
    all_items: &[T],
    requested_page: usize,
    requested_page_size: usize,
) -> PaginatedCards<T> {
    let page_size = requested_page_size.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    let total_items = all_items.len();
    if total_items == 0 {
        return PaginatedCards {
            items: Vec::new(),
            page: 0,
            page_size,
            total_items: 0,
            total_pages: 1,
            display_start: 0,
            display_end: 0,
            has_prev: false,
            has_next: false,
        };
    }
    let total_pages = total_items.div_ceil(page_size);
    let page = requested_page.min(total_pages.saturating_sub(1));
    let start = page * page_size;
    let end = (start + page_size).min(total_items);
    let items = all_items[start..end].to_vec();

    PaginatedCards {
        items,
        page,
        page_size,
        total_items,
        total_pages,
        display_start: start + 1,
        display_end: end,
        has_prev: page > 0,
        has_next: page + 1 < total_pages,
    }
}

/// Screen-size-aware grid tiling parameters guaranteeing every full page completely fills
/// all columns in every row (`per_page == cols * rows`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridTiling {
    /// Number of cards per horizontal row (`>= 1`).
    pub cols: usize,
    /// Number of rows per page (`>= 1`).
    pub rows: usize,
    /// Total cards per full page (`cols * rows`, always an exact multiple of `cols`).
    pub per_page: usize,
}

impl GridTiling {
    /// Constructs a `GridTiling` from `(cols, rows)`, clamping so that `cols >= 1`, `rows >= 1`,
    /// `per_page == cols * rows`, and `per_page <= MAX_PAGE_DOWNLOAD_CARDS`.
    pub fn new(cols: usize, rows: usize) -> Self {
        let clamped_cols = cols.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        let max_rows = (MAX_PAGE_DOWNLOAD_CARDS / clamped_cols).max(1);
        let clamped_rows = rows.clamp(1, max_rows);
        Self {
            cols: clamped_cols,
            rows: clamped_rows,
            per_page: clamped_cols * clamped_rows,
        }
    }
}

/// Computes how many cards fit in a single row (`cols >= 1`) for a CSS Grid with
/// `grid-template-columns: repeat(auto-fill, minmax(min_tile_width_px, 1fr))` and `gap: gap_px`.
pub fn compute_grid_columns(container_width_px: f64, min_tile_width_px: f64, gap_px: f64) -> usize {
    if !container_width_px.is_finite() || container_width_px <= 0.0 {
        return 1;
    }
    let min_w = if min_tile_width_px.is_finite() && min_tile_width_px > 0.0 {
        min_tile_width_px
    } else {
        CARD_GRID_MIN_TILE_WIDTH_PX
    };
    let gap = if gap_px.is_finite() && gap_px >= 0.0 {
        gap_px
    } else {
        CARD_GRID_GAP_PX
    };
    let cols = ((container_width_px + gap + 1e-6) / (min_w + gap)).floor() as usize;
    cols.clamp(1, MAX_PAGE_DOWNLOAD_CARDS)
}

/// Computes how many card rows (`rows >= 1`) fit in `container_height_px` given `row_height_px` and `gap_px`.
pub fn compute_grid_rows(container_height_px: f64, row_height_px: f64, gap_px: f64) -> usize {
    if !container_height_px.is_finite() || container_height_px <= 0.0 {
        return 1;
    }
    let row_h = if row_height_px.is_finite() && row_height_px > 0.0 {
        row_height_px
    } else {
        CARD_GRID_ROW_HEIGHT_PX
    };
    let gap = if gap_px.is_finite() && gap_px >= 0.0 {
        gap_px
    } else {
        CARD_GRID_GAP_PX
    };
    let rows = ((container_height_px + gap + 1e-6) / (row_h + gap)).floor() as usize;
    rows.clamp(1, MAX_PAGE_DOWNLOAD_CARDS)
}

/// Computes `GridTiling` (`cols`, `rows`, `per_page = cols * rows`) for a container of
/// `(container_width_px, container_height_px)` and tile metrics `(min_tile_width_px, row_height_px, gap_px)`.
pub fn compute_grid_tiling(
    container_width_px: f64,
    container_height_px: f64,
    min_tile_width_px: f64,
    row_height_px: f64,
    gap_px: f64,
) -> GridTiling {
    let cols = compute_grid_columns(container_width_px, min_tile_width_px, gap_px);
    let rows = compute_grid_rows(container_height_px, row_height_px, gap_px);
    GridTiling::new(cols, rows)
}

/// Returns `(min_tile_width_px, row_height_px, gap_px)` for the active CSS Grid breakpoint
/// given `(viewport_width_px, viewport_height_px)`:
/// - Mobile landscape (`<= 520px` height): `(98.0 or 112.0, 86.0, 6.4)`
/// - Mobile portrait (`<= 480px` width and `> 520px` height): `(98.0, 118.0, 6.4)`
/// - Compact tablet (`<= 860px` width and `> 520px` height): `(112.0, 130.0, 8.0)`
/// - Desktop (`> 860px` width and `> 520px` height): `(156.0, 186.0, 14.4)`
pub fn responsive_grid_tile_metrics(
    viewport_width_px: f64,
    viewport_height_px: f64,
) -> (f64, f64, f64) {
    if viewport_height_px <= COMPACT_GRID_MAX_HEIGHT_PX {
        let min_w = if viewport_width_px <= SMALL_MOBILE_GRID_MAX_WIDTH_PX {
            SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX
        } else {
            COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX
        };
        (
            min_w,
            LANDSCAPE_CARD_GRID_ROW_HEIGHT_PX,
            LANDSCAPE_CARD_GRID_GAP_PX,
        )
    } else if viewport_width_px <= SMALL_MOBILE_GRID_MAX_WIDTH_PX {
        (
            SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX,
            SMALL_MOBILE_CARD_GRID_ROW_HEIGHT_PX,
            SMALL_MOBILE_CARD_GRID_GAP_PX,
        )
    } else if viewport_width_px <= COMPACT_GRID_MAX_WIDTH_PX {
        (
            COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX,
            COMPACT_CARD_GRID_ROW_HEIGHT_PX,
            COMPACT_CARD_GRID_GAP_PX,
        )
    } else {
        (
            CARD_GRID_MIN_TILE_WIDTH_PX,
            CARD_GRID_ROW_HEIGHT_PX,
            CARD_GRID_GAP_PX,
        )
    }
}

/// Converts a raw container width (`raw_width_px`) at viewport `(viewport_width_px, viewport_height_px)`
/// into the canonical width consumed by `compute_explorer_grid_tiling` / `compute_drawer_section_tiling`.
pub fn resolve_responsive_grid_width(
    raw_width_px: f64,
    viewport_width_px: f64,
    viewport_height_px: f64,
) -> f64 {
    let safe_w = if raw_width_px.is_finite() && raw_width_px > 0.0 {
        raw_width_px
    } else {
        CARD_GRID_MIN_TILE_WIDTH_PX
    };
    if viewport_width_px > COMPACT_GRID_MAX_WIDTH_PX
        && viewport_height_px > COMPACT_GRID_MAX_HEIGHT_PX
    {
        return safe_w.max(CARD_GRID_MIN_TILE_WIDTH_PX);
    }
    let (min_w, _row_h, gap) = responsive_grid_tile_metrics(viewport_width_px, viewport_height_px);
    let cols = compute_grid_columns(safe_w, min_w, gap);
    (cols as f64) * CARD_GRID_MIN_TILE_WIDTH_PX
        + ((cols.saturating_sub(1)) as f64) * CARD_GRID_GAP_PX
}

/// Converts a raw available grid height (`raw_height_px`) at viewport `(viewport_width_px, viewport_height_px)`
/// into the canonical height consumed by `compute_explorer_grid_tiling` without forcing rows that exceed `raw_height_px`.
pub fn resolve_responsive_grid_height(
    raw_height_px: f64,
    viewport_width_px: f64,
    viewport_height_px: f64,
) -> f64 {
    let safe_h = if raw_height_px.is_finite() && raw_height_px > 0.0 {
        raw_height_px
    } else {
        CARD_GRID_ROW_HEIGHT_PX
    };
    if viewport_width_px > COMPACT_GRID_MAX_WIDTH_PX
        && viewport_height_px > COMPACT_GRID_MAX_HEIGHT_PX
    {
        return safe_h.max(CARD_GRID_ROW_HEIGHT_PX);
    }
    let (_min_w, row_h, gap) = responsive_grid_tile_metrics(viewport_width_px, viewport_height_px);
    let rows = compute_grid_rows(safe_h, row_h, gap);
    (rows as f64) * CARD_GRID_ROW_HEIGHT_PX + ((rows.saturating_sub(1)) as f64) * CARD_GRID_GAP_PX
}

/// Computes the screen-size-aware `GridTiling` for the Card Database Explorer modal (`#card-list`)
/// given the grid's inner width (`grid_width_px`) and inner available height (`grid_height_px`).
/// Guarantees `cols >= 1`, `rows >= 1`, `per_page == cols * rows`, and when `rows > 1`,
/// `rows * CARD_GRID_ROW_HEIGHT_PX + (rows - 1) * CARD_GRID_GAP_PX <= grid_height_px`.
pub fn compute_explorer_grid_tiling(grid_width_px: f64, grid_height_px: f64) -> GridTiling {
    let cols = compute_grid_columns(grid_width_px, CARD_GRID_MIN_TILE_WIDTH_PX, CARD_GRID_GAP_PX);
    let effective_h = if !grid_height_px.is_finite() || grid_height_px <= 0.0 {
        DEFAULT_VIEWPORT_HEIGHT_PX
    } else {
        grid_height_px
    };
    let rows = compute_grid_rows(effective_h, CARD_GRID_ROW_HEIGHT_PX, CARD_GRID_GAP_PX);
    GridTiling::new(cols, rows)
}

/// Computes the screen-size-aware `GridTiling` for each section in the Related Cards or Archetype drawer
/// given `cols` (cards per row), `active_sections`, and `max_total_budget`.
/// Guarantees `cols >= 1`, `rows in 1..=MAX_SECTION_GRID_ROWS`, and `per_page == cols * rows`.
pub fn compute_tiled_section_page_size(
    cols: usize,
    active_sections: usize,
    max_total_budget: usize,
) -> GridTiling {
    let cols = cols.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    let sections = active_sections.max(1);
    let budget = max_total_budget.clamp(cols, MAX_PAGE_DOWNLOAD_CARDS);
    let max_section_cards =
        (cols * MAX_SECTION_GRID_ROWS).min(DEFAULT_SIMILAR_CARDS_PAGE_SIZE.max(cols));
    let per_sec_target = if sections <= 1 {
        budget.min(max_section_cards)
    } else {
        (budget / sections).clamp(cols, max_section_cards)
    };
    let rows = (per_sec_target / cols).clamp(1, MAX_SECTION_GRID_ROWS);
    GridTiling::new(cols, rows)
}

/// Computes the screen-size-aware `GridTiling` for a drawer section from its inner container width
/// (`drawer_grid_width_px`), `active_sections`, and `max_total_budget`.
pub fn compute_drawer_section_tiling(
    drawer_grid_width_px: f64,
    active_sections: usize,
    max_total_budget: usize,
) -> GridTiling {
    let cols = compute_grid_columns(
        drawer_grid_width_px,
        CARD_GRID_MIN_TILE_WIDTH_PX,
        CARD_GRID_GAP_PX,
    );
    compute_tiled_section_page_size(cols, active_sections, max_total_budget)
}

/// Computes the 0-based page index in a retiled grid (`new_per_page` cards per page)
/// that contains the card at `anchor_idx` within a result set of `total_items`.
///
/// Guarantees:
/// - If `total_items == 0`, returns `0`.
/// - Otherwise, for `clamped_anchor = anchor_idx.min(total_items - 1)` and
///   `per_page = new_per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS)`, returns `new_page`
///   such that `new_page * per_page <= clamped_anchor < (new_page + 1) * per_page`.
pub fn compute_retiled_page(anchor_idx: usize, new_per_page: usize, total_items: usize) -> usize {
    if total_items == 0 {
        return 0;
    }
    let per_page = new_per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    let clamped_anchor = anchor_idx.min(total_items.saturating_sub(1));
    clamped_anchor / per_page
}

/// Given a current `(current_page, old_per_page)` and a new `new_per_page`, computes
/// `(new_page, anchor_idx)` where `anchor_idx = current_page * old_per_page` (clamped if
/// `total_items > 0`) and `new_page` is the page under `new_per_page` containing `anchor_idx`.
pub fn retile_page_from_current(
    current_page: usize,
    old_per_page: usize,
    new_per_page: usize,
    total_items: usize,
) -> (usize, usize) {
    let old_size = old_per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
    let raw_anchor = current_page.saturating_mul(old_size);
    let effective_anchor = if total_items == 0 {
        0
    } else {
        raw_anchor.min(total_items - 1)
    };
    let new_page = compute_retiled_page(effective_anchor, new_per_page, total_items);
    (new_page, effective_anchor)
}

/// Tracks pagination state and the user's anchor card index (`anchor_idx`) across dynamic
/// screen-size retiling so resizing never loses the user's place in the card list,
/// including across back-and-forth resizes (`wide -> narrow -> wide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TiledPaginationState {
    /// 0-based index of the anchor card in the current filtered result list.
    /// Preserved across screen/grid resizes; updated on explicit page navigation or filter resets.
    pub anchor_idx: usize,
    /// Current 0-based page index under `per_page`.
    pub page: usize,
    /// Current dynamic page size (`cols * rows`).
    pub per_page: usize,
}

impl TiledPaginationState {
    pub fn new(per_page: usize) -> Self {
        let per_page = per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        Self {
            anchor_idx: 0,
            page: 0,
            per_page,
        }
    }

    pub fn with_initial_page(page: usize, per_page: usize) -> Self {
        let per_page = per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        Self {
            anchor_idx: page.saturating_mul(per_page),
            page,
            per_page,
        }
    }

    /// Resets pagination to the first page (`page = 0`, `anchor_idx = 0`), used when search query,
    /// facet filter, or sort order changes.
    pub fn reset(&mut self) {
        self.anchor_idx = 0;
        self.page = 0;
    }

    /// Explicitly navigates to `target_page` (e.g. via Prev/Next button or URL page change),
    /// updating `anchor_idx` to the first item of the resulting page.
    pub fn navigate_to_page(&mut self, target_page: usize, total_items: usize) -> usize {
        let clamped_page = if total_items == 0 {
            target_page
        } else {
            let total_pages = total_items.div_ceil(self.per_page);
            target_page.min(total_pages.saturating_sub(1))
        };
        self.page = clamped_page;
        self.anchor_idx = clamped_page.saturating_mul(self.per_page);
        clamped_page
    }

    /// Retiles pagination to `new_per_page` without losing the user's `anchor_idx`, returning
    /// the new 0-based page index that contains `anchor_idx`.
    pub fn retile(&mut self, new_per_page: usize, total_items: usize) -> usize {
        let per_page = new_per_page.clamp(1, MAX_PAGE_DOWNLOAD_CARDS);
        self.per_page = per_page;
        self.page = compute_retiled_page(self.anchor_idx, per_page, total_items);
        self.page
    }
}
