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

/// Default page size for the Card Browser overlay modal (`30` cards per page:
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

/// Minimum number of rows per page in the Card Browser modal (`#card-list`) (`1`).
pub const MIN_EXPLORER_GRID_ROWS: usize = 1;

/// Maximum rows per section in the Related Cards and Archetype drawers so narrow column counts
/// (`1..=4` cols) never explode to 8..24 vertical rows per section.
pub const MAX_SECTION_GRID_ROWS: usize = 4;

/// Maximum inline card tiles allowed across all active drawer sections combined (`255`),
/// reserving `1` slot for the Hero card so `1 + total_inline_cards <= MAX_PAGE_DOWNLOAD_CARDS` (`256`).
pub const MAX_INLINE_EXPANDED_DRAWER_CARDS: usize = MAX_PAGE_DOWNLOAD_CARDS - 1;

/// Upper bound on rows for a single inline-expanded section (`8`) so massive categories
/// (e.g., all Dragon monsters) expand to a practical 2x–3x height (`1->3`, `2->6`, `3->8`, `4->8`)
/// without creating a massive scrollable wall.
pub const MAX_INLINE_EXPANDED_SECTION_ROWS: usize = 8;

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

/// Computes the screen-size-aware `GridTiling` for the Card Browser modal (`#card-list`)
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

/// Resolved binary inline-expansion tiling plan for a single visible drawer section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineExpandedSectionPlan {
    /// Default collapsed `GridTiling` for this section (before inline expansion).
    pub base_tiling: GridTiling,
    /// Effective `GridTiling` after applying binary inline expansion and enforcing the page-wide
    /// artwork download budget (`1 Hero + sum(effective_tiling.per_page) <= MAX_PAGE_DOWNLOAD_CARDS`).
    pub effective_tiling: GridTiling,
    /// Effective additional rows granted above `base_tiling.rows`.
    pub extra_rows: usize,
    /// Whether this section is currently toggled to its inline-expanded state (`Collapse` shown).
    pub is_expanded: bool,
    /// Whether the drawer has at least one expandable extra row available across the expanded set
    /// (`extra_budget_rows >= 1 && max_extra_per_section >= 1`). Independent of whether sibling
    /// sections are currently expanded so a collapsed sibling with overflow cards never loses its
    /// `Expand` strip.
    pub drawer_can_expand: bool,
}

impl InlineExpandedSectionPlan {
    /// Returns `true` when this collapsed section can be expanded inline: it is currently
    /// collapsed, the drawer has expandable row headroom, and `match_count` exceeds
    /// `base_tiling.per_page`.
    ///
    /// Mutually exclusive with `is_expanded`: always returns `false` when `self.is_expanded` is
    /// `true`.
    #[inline]
    pub const fn can_expand(self, match_count: usize) -> bool {
        !self.is_expanded && self.drawer_can_expand && match_count > self.base_tiling.per_page
    }

    /// Returns `true` when the bottom inline `Expand` / `Collapse` strip should be rendered:
    /// - When `is_expanded` is `true`, always shows `Collapse` (even if filtered down).
    /// - When `is_expanded` is `false`, shows `Expand` iff `can_expand(match_count)` is `true`.
    #[inline]
    pub const fn should_show_controls(self, match_count: usize) -> bool {
        self.is_expanded || self.can_expand(match_count)
    }
}

/// Computes per-section binary inline-expanded `GridTiling` plans across all `active_sections`
/// visible in a drawer, capping each expanded section to a comfortable 2x–3x vertical height
/// (`expanded_target_rows = (base_tiling.rows * 3).min(MAX_INLINE_EXPANDED_SECTION_ROWS)`) while
/// respecting the hard page-wide artwork budget
/// (`1 Hero + sum(effective_tiling.per_page) <= MAX_PAGE_DOWNLOAD_CARDS`).
///
/// - `expanded_flags` holds each visible section's binary toggle (`false` = collapsed at
///   `base_tiling`, `true` = expanded); missing trailing entries default to `false`.
/// - `section_match_counts` holds each visible section's filtered card count so a small expanded
///   section only claims the rows it actually needs (`ceil(match_count / cols)`) and never hoards
///   budget rows needed by larger expanded sibling sections; missing trailing entries default to
///   requesting up to `expanded_target_rows`.
/// - When multiple expanded sections collectively need more extra rows than the remaining
///   page-wide inline budget, extra rows are distributed fairly via water-filling so no section
///   starves another and `1 Hero + sum(effective_tiling.per_page) <= MAX_PAGE_DOWNLOAD_CARDS`
///   always holds.
/// - Collapsed sections always retain `drawer_can_expand` whenever `extra_budget_rows >= 1` and
///   `max_extra_per_section >= 1` so expanding one section never hides a sibling's `Expand` strip.
pub fn compute_inline_expanded_drawer_tilings(
    cols: usize,
    active_sections: usize,
    expanded_flags: &[bool],
    section_match_counts: &[usize],
    max_drawer_budget: usize,
    max_total_inline_budget: usize,
) -> Vec<InlineExpandedSectionPlan> {
    let sections = active_sections.max(1);
    let inline_budget = max_total_inline_budget.clamp(1, MAX_INLINE_EXPANDED_DRAWER_CARDS);
    let effective_cols = cols.clamp(1, inline_budget);
    let effective_drawer_budget = max_drawer_budget.min(inline_budget);
    let base_tiling =
        compute_tiled_section_page_size(effective_cols, sections, effective_drawer_budget);

    let base_total_cards = sections.saturating_mul(base_tiling.per_page);
    let extra_budget_cards = inline_budget.saturating_sub(base_total_cards);
    let extra_budget_rows = extra_budget_cards / effective_cols;
    let expanded_target_rows = base_tiling
        .rows
        .saturating_mul(3)
        .min(MAX_INLINE_EXPANDED_SECTION_ROWS);
    let max_extra_per_section = expanded_target_rows.saturating_sub(base_tiling.rows);
    let drawer_can_expand = extra_budget_rows > 0 && max_extra_per_section > 0;

    let any_expanded = expanded_flags.iter().take(sections).any(|&flag| flag);
    if !any_expanded || !drawer_can_expand {
        return (0..sections)
            .map(|idx| InlineExpandedSectionPlan {
                base_tiling,
                effective_tiling: base_tiling,
                extra_rows: 0,
                is_expanded: expanded_flags.get(idx).copied().unwrap_or(false),
                drawer_can_expand,
            })
            .collect();
    }

    let mut requested = Vec::with_capacity(sections);
    let mut total_requested = 0usize;
    for idx in 0..sections {
        let is_expanded = expanded_flags.get(idx).copied().unwrap_or(false);
        let req = if is_expanded {
            let needed_rows = match section_match_counts.get(idx).copied() {
                Some(count) => count.div_ceil(effective_cols),
                None => expanded_target_rows,
            };
            needed_rows
                .saturating_sub(base_tiling.rows)
                .min(max_extra_per_section)
        } else {
            0
        };
        requested.push(req);
        total_requested = total_requested.saturating_add(req);
    }

    let granted = if total_requested <= extra_budget_rows {
        requested
    } else {
        let mut granted = vec![0usize; sections];
        let mut remaining = extra_budget_rows;
        while remaining > 0 {
            let mut active = 0usize;
            let mut min_deficit = usize::MAX;
            for idx in 0..sections {
                if granted[idx] < requested[idx] {
                    active += 1;
                    let deficit = requested[idx] - granted[idx];
                    if deficit < min_deficit {
                        min_deficit = deficit;
                    }
                }
            }
            if active == 0 {
                break;
            }
            let full_round = active.saturating_mul(min_deficit);
            if remaining >= full_round {
                for idx in 0..sections {
                    if granted[idx] < requested[idx] {
                        granted[idx] += min_deficit;
                    }
                }
                remaining -= full_round;
            } else {
                let share = remaining / active;
                let mut rem = remaining % active;
                for idx in 0..sections {
                    if granted[idx] < requested[idx] {
                        let add = share + usize::from(rem > 0);
                        rem = rem.saturating_sub(1);
                        granted[idx] += add;
                    }
                }
                remaining = 0;
            }
        }
        granted
    };

    let mut plans = Vec::with_capacity(sections);
    for (idx, extra_rows) in granted.into_iter().enumerate() {
        let is_expanded = expanded_flags.get(idx).copied().unwrap_or(false);
        let effective_tiling = GridTiling::new(effective_cols, base_tiling.rows + extra_rows);
        plans.push(InlineExpandedSectionPlan {
            base_tiling,
            effective_tiling,
            extra_rows,
            is_expanded,
            drawer_can_expand,
        });
    }
    plans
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_inline_expanded_tiling_obeys_hard_page_budget_and_mutual_exclusivity() {
        for cols in 1..=10 {
            for active_sections in 1..=12 {
                let counts = vec![300usize; active_sections];
                let collapsed = compute_inline_expanded_drawer_tilings(
                    cols,
                    active_sections,
                    &[],
                    &counts,
                    MAX_DRAWER_TOTAL_CARDS,
                    MAX_INLINE_EXPANDED_DRAWER_CARDS,
                );
                assert_eq!(collapsed.len(), active_sections);

                let expected_base =
                    compute_tiled_section_page_size(cols, active_sections, MAX_DRAWER_TOTAL_CARDS);
                for plan in &collapsed {
                    assert_eq!(plan.base_tiling, expected_base);
                    assert_eq!(plan.effective_tiling, expected_base);
                    assert_eq!(plan.extra_rows, 0);
                    assert!(!plan.is_expanded);
                    assert!(plan.drawer_can_expand);
                    assert!(plan.can_expand(300));
                    assert!(plan.should_show_controls(300));
                }
                let collapsed_total: usize =
                    collapsed.iter().map(|p| p.effective_tiling.per_page).sum();
                assert!(
                    collapsed_total < MAX_PAGE_DOWNLOAD_CARDS,
                    "collapsed budget overflow for cols={cols}, sections={active_sections}: 1 + {collapsed_total}"
                );

                // Expanding section 0 never hides sibling panels' Expand bars and never breaches <= 256
                let mut single_expanded = vec![false; active_sections];
                single_expanded[0] = true;
                let single_plans = compute_inline_expanded_drawer_tilings(
                    cols,
                    active_sections,
                    &single_expanded,
                    &counts,
                    MAX_DRAWER_TOTAL_CARDS,
                    MAX_INLINE_EXPANDED_DRAWER_CARDS,
                );
                let total_single: usize = single_plans
                    .iter()
                    .map(|p| p.effective_tiling.per_page)
                    .sum();
                assert!(
                    total_single < MAX_PAGE_DOWNLOAD_CARDS,
                    "1 Hero + {total_single} inline cards exceeded {MAX_PAGE_DOWNLOAD_CARDS} (cols={cols}, sections={active_sections})"
                );
                let expected_target_rows = expected_base
                    .rows
                    .saturating_mul(3)
                    .min(MAX_INLINE_EXPANDED_SECTION_ROWS);
                assert!(single_plans[0].is_expanded);
                assert!(
                    !single_plans[0].can_expand(300),
                    "Expanded section must NEVER report can_expand == true (mutually exclusive)"
                );
                assert!(single_plans[0].should_show_controls(300));
                assert_eq!(
                    single_plans[0].effective_tiling.rows, expected_target_rows,
                    "Single expanded massive section must hit exact 2x-3x target rows (cols={cols}, sections={active_sections})"
                );
                assert!(single_plans[0].effective_tiling.rows >= expected_base.rows * 2);
                assert!(single_plans[0].effective_tiling.rows <= expected_base.rows * 3);
                assert!(single_plans[0].effective_tiling.rows <= MAX_INLINE_EXPANDED_SECTION_ROWS);
                for sibling in &single_plans[1..] {
                    assert_eq!(sibling.effective_tiling, expected_base);
                    assert!(!sibling.is_expanded);
                    assert!(
                        sibling.can_expand(300),
                        "Collapsed sibling must KEEP its Expand bar even when panel 0 is expanded (cols={cols}, sections={active_sections})"
                    );
                    assert!(sibling.should_show_controls(300));
                }

                // Expanding ALL sections simultaneously never breaches 1 + total <= MAX_PAGE_DOWNLOAD_CARDS
                let all_flags = vec![true; active_sections];
                let all_expanded = compute_inline_expanded_drawer_tilings(
                    cols,
                    active_sections,
                    &all_flags,
                    &counts,
                    MAX_DRAWER_TOTAL_CARDS,
                    MAX_INLINE_EXPANDED_DRAWER_CARDS,
                );
                let total_all: usize = all_expanded
                    .iter()
                    .map(|p| p.effective_tiling.per_page)
                    .sum();
                assert!(
                    total_all < MAX_PAGE_DOWNLOAD_CARDS,
                    "all-expanded multi-section drawer exceeded budget: 1 + {total_all} > {MAX_PAGE_DOWNLOAD_CARDS} (cols={cols}, sections={active_sections})"
                );
                for plan in &all_expanded {
                    assert!(plan.is_expanded);
                    assert!(!plan.can_expand(300));
                    assert!(plan.should_show_controls(300));
                    assert!(plan.effective_tiling.rows >= expected_base.rows);
                    assert!(plan.effective_tiling.rows <= expected_target_rows);
                    assert!(plan.effective_tiling.rows <= MAX_INLINE_EXPANDED_SECTION_ROWS);
                    assert_eq!(
                        plan.effective_tiling.per_page,
                        plan.effective_tiling.cols * plan.effective_tiling.rows
                    );
                }
            }
        }

        // Explicit 2x-3x cap verification on massive categories (e.g., 809 Dragon monsters)
        assert_eq!(MAX_INLINE_EXPANDED_SECTION_ROWS, 8);
        let massive_cases = [
            // (cols, sections, expected_base_rows, expected_expanded_rows, expected_expanded_per_page)
            (9, 1, 2, 6, 54), // 9-col ultrawide: 18 -> 54 (3.0x, never 24 rows / 216 cards)
            (10, 1, 2, 6, 60), // 10-col: 20 -> 60 (3.0x)
            (8, 1, 3, 8, 64), // 8-col: 24 -> 64 (2.67x)
            (7, 1, 3, 8, 56), // 7-col: 21 -> 56 (2.67x)
            (6, 1, 4, 8, 48), // 6-col desktop: 24 -> 48 (2.0x)
            (5, 1, 4, 8, 40), // 5-col desktop: 20 -> 40 (2.0x)
            (4, 1, 4, 8, 32), // 4-col desktop (1440x900): 16 -> 32 (2.0x)
            (9, 9, 1, 3, 27), // Cramped 9-section 9-col drawer: 9 -> 27 (3.0x)
        ];
        for (cols, sections, exp_base_rows, exp_rows, exp_per_page) in massive_cases {
            let mut flags = vec![false; sections];
            flags[0] = true;
            let counts = vec![809usize; sections];
            let plan = compute_inline_expanded_drawer_tilings(
                cols,
                sections,
                &flags,
                &counts,
                MAX_DRAWER_TOTAL_CARDS,
                MAX_INLINE_EXPANDED_DRAWER_CARDS,
            )[0];
            assert_eq!(
                plan.base_tiling.rows, exp_base_rows,
                "cols={cols}, sections={sections}"
            );
            assert_eq!(
                plan.effective_tiling.rows, exp_rows,
                "cols={cols}, sections={sections}"
            );
            assert_eq!(
                plan.effective_tiling.per_page, exp_per_page,
                "cols={cols}, sections={sections}"
            );
        }
    }

    #[test]
    fn multi_panel_independence_and_fair_water_filling_without_hoarding() {
        // Wide 9-col desktop, 3 sections (e.g., Elemental HERO Neos: 147, 46, 259 cards).
        // Base = 2 rows * 9 = 18/sec (54 total). Target expanded = 6 rows (3.0x = 54/sec, +4 extra).
        let counts = [147, 46, 259];

        // 1. Expand only section 2 (259 cards): expands to 6 rows (54/page = 3x, not 216!).
        //    Collapsed siblings 0 and 1 MUST STILL report can_expand == true!
        let only_s2 = compute_inline_expanded_drawer_tilings(
            9,
            3,
            &[false, false, true],
            &counts,
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(only_s2[2].effective_tiling.rows, 6);
        assert_eq!(only_s2[2].effective_tiling.per_page, 54);
        assert!(only_s2[2].is_expanded && !only_s2[2].can_expand(259));
        assert!(!only_s2[0].is_expanded && only_s2[0].can_expand(147));
        assert!(!only_s2[1].is_expanded && only_s2[1].can_expand(46));
        assert_eq!(
            only_s2
                .iter()
                .map(|p| p.effective_tiling.per_page)
                .sum::<usize>(),
            90
        );

        // 2. Expand ALL 3 sections simultaneously: all 3 comfortably fit at 6 rows (54/page each,
        //    total = 162 <= 255), showing all 46 cards of section 1 and 54/page of sections 0 & 2.
        let all_three = compute_inline_expanded_drawer_tilings(
            9,
            3,
            &[true, true, true],
            &counts,
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        for (idx, &count) in counts.iter().enumerate() {
            assert_eq!(all_three[idx].extra_rows, 4);
            assert_eq!(all_three[idx].effective_tiling.rows, 6);
            assert_eq!(all_three[idx].effective_tiling.per_page, 54);
            assert!(all_three[idx].is_expanded && !all_three[idx].can_expand(count));
        }
        assert_eq!(
            all_three
                .iter()
                .map(|p| p.effective_tiling.per_page)
                .sum::<usize>(),
            162
        );

        // 3. Fair water-filling under tight page budget: 5 massive sections at 9 cols.
        //    Base = 5 * 18 = 90 cards. Spare = 255 - 90 = 165 cards -> 18 extra rows.
        //    Each requests +4 extra rows (20 total > 18) -> fairly split [4, 4, 4, 3, 3] = 252 <= 255.
        let five_massive = compute_inline_expanded_drawer_tilings(
            9,
            5,
            &[true; 5],
            &[800; 5],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        let extras: Vec<usize> = five_massive.iter().map(|p| p.extra_rows).collect();
        assert_eq!(extras, vec![4, 4, 4, 3, 3]);
        let total_five: usize = five_massive
            .iter()
            .map(|p| p.effective_tiling.per_page)
            .sum();
        assert_eq!(total_five, 252);
        assert!(total_five < MAX_PAGE_DOWNLOAD_CARDS);

        // 4. Collapsing section 4 immediately frees budget so sections 0..=3 all hit full +4 rows (54/page)
        //    while collapsed section 4 retains its Expand bar.
        let after_collapse = compute_inline_expanded_drawer_tilings(
            9,
            5,
            &[true, true, true, true, false],
            &[800; 5],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        for plan in &after_collapse[..4] {
            assert_eq!(plan.extra_rows, 4);
            assert_eq!(plan.effective_tiling.per_page, 54);
        }
        assert_eq!(after_collapse[4].extra_rows, 0);
        assert!(!after_collapse[4].is_expanded && after_collapse[4].can_expand(800));
    }

    #[test]
    fn small_expanded_panel_does_not_hoard_unused_rows_from_large_sibling() {
        // 6 cols, 2 sections -> base = 4 rows * 6 = 24/sec, target = 8 rows (2x, +4 extra).
        // Section 0 has 30 cards (needs 5 rows = +1 extra row), Section 1 has 200 cards (capped at +4).
        let plans = compute_inline_expanded_drawer_tilings(
            6,
            2,
            &[true, true],
            &[30, 200],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(plans[0].extra_rows, 1);
        assert_eq!(plans[0].effective_tiling.per_page, 30);
        assert_eq!(plans[1].extra_rows, 4);
        assert_eq!(plans[1].effective_tiling.per_page, 48);

        // Under tight water-filling (5 sections at 9 cols: 18 spare rows total):
        // Section 0 only has 25 cards (needs 3 rows = +1 extra) so it does NOT hoard rows from
        // the 4 large Dragon siblings, allowing all 4 large siblings to claim their full +4 rows (54/page).
        let tight = compute_inline_expanded_drawer_tilings(
            9,
            5,
            &[true; 5],
            &[25, 800, 800, 800, 800],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert_eq!(tight[0].extra_rows, 1);
        assert_eq!(tight[0].effective_tiling.per_page, 27);
        for plan in &tight[1..] {
            assert_eq!(plan.extra_rows, 4);
            assert_eq!(plan.effective_tiling.per_page, 54);
        }

        // Even when expanded panel 0 is filtered down to 5 cards (<= 24 base), it releases all
        // extra rows (0 extra) while remaining `is_expanded == true` so Collapse stays accessible.
        let filtered = compute_inline_expanded_drawer_tilings(
            6,
            2,
            &[true, true],
            &[5, 200],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        );
        assert!(filtered[0].is_expanded);
        assert_eq!(filtered[0].extra_rows, 0);
        assert!(!filtered[0].can_expand(5));
        assert!(filtered[0].should_show_controls(5));
        assert_eq!(filtered[1].extra_rows, 4);
    }

    #[test]
    fn inline_expand_control_visibility_boundary_conditions() {
        // Desktop single section: 5 cols * 4 rows = 20 cards/page collapsed
        let collapsed = compute_inline_expanded_drawer_tilings(
            5,
            1,
            &[false],
            &[100],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        assert_eq!(collapsed.base_tiling.per_page, 20);
        assert!(!collapsed.is_expanded);

        // Hidden when collapsed and all matching cards fit in default collapsed page size
        for count in [0, 1, 10, 19, 20] {
            assert!(!collapsed.can_expand(count));
            assert!(
                !collapsed.should_show_controls(count),
                "Expand bar must be omitted when collapsed and match_count={count} <= base per_page=20"
            );
        }

        // Shown as soon as match_count exceeds collapsed page size
        assert!(collapsed.can_expand(21));
        assert!(collapsed.should_show_controls(21));

        // Expanded in a single click: grows 2x (4 -> 8 rows = 40/page) and shows ONLY Collapse
        let expanded = compute_inline_expanded_drawer_tilings(
            5,
            1,
            &[true],
            &[100],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        assert!(expanded.is_expanded);
        assert_eq!(expanded.effective_tiling.rows, 8);
        assert_eq!(expanded.effective_tiling.per_page, 40);
        for count in [0, 5, 20, 35, 100, 500] {
            assert!(
                !expanded.can_expand(count),
                "Expanded section must never also allow Expand (count={count})"
            );
            assert!(
                expanded.should_show_controls(count),
                "Expanded section must always keep Collapse visible (count={count})"
            );
        }
    }

    #[test]
    fn place_preserving_pagination_retiling_across_inline_expand_and_collapse() {
        let items: Vec<u32> = (1..=200).collect();
        let cols = 5;
        let collapsed = compute_inline_expanded_drawer_tilings(
            cols,
            1,
            &[false],
            &[items.len()],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];
        let expanded = compute_inline_expanded_drawer_tilings(
            cols,
            1,
            &[true],
            &[items.len()],
            MAX_DRAWER_TOTAL_CARDS,
            MAX_INLINE_EXPANDED_DRAWER_CARDS,
        )[0];

        assert_eq!(collapsed.effective_tiling.per_page, 20);
        assert_eq!(expanded.effective_tiling.per_page, 40);

        // Navigate to Page 3 when collapsed (cards 41..=60, anchor_idx = 40)
        let mut state = TiledPaginationState::new(collapsed.effective_tiling.per_page);
        state.navigate_to_page(2, items.len());
        assert_eq!(state.anchor_idx, 40);
        let anchor_card = items[state.anchor_idx];

        // Expand inline in one click (20 -> 40, 2x): page contains anchor_card
        let page_expanded = state.retile(expanded.effective_tiling.per_page, items.len());
        let slice_expanded =
            paginate_items(&items, page_expanded, expanded.effective_tiling.per_page);
        assert!(slice_expanded.items.contains(&anchor_card));

        // Collapse back (40 -> 20): lands cleanly back on original Page 3 starting at anchor_card
        let page_collapsed = state.retile(collapsed.effective_tiling.per_page, items.len());
        assert_eq!(page_collapsed, 2);
        let slice_collapsed =
            paginate_items(&items, page_collapsed, collapsed.effective_tiling.per_page);
        assert_eq!(slice_collapsed.items[0], anchor_card);
        assert_eq!(slice_collapsed.display_start, 41);
        assert_eq!(slice_collapsed.display_end, 60);
    }
}
