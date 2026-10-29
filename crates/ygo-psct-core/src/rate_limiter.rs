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
/// `12` Featured Cards Dock + `144` across up to 6 Related Cards sections = `157 <= 256`).
pub const MAX_PAGE_DOWNLOAD_CARDS: usize = 256;

/// Default page size for the Card Database Explorer overlay modal (`30` cards per page:
/// 5 full rows of 6 or 6 full rows of 5 for balanced catalog browsing).
pub const EXPLORER_MODAL_PAGE_SIZE: usize = 30;

/// Default page size for each related card section in the drawer (`24` cards per section:
/// 6 full rows of 4 or 4 full rows of 6).
pub const DEFAULT_SIMILAR_CARDS_PAGE_SIZE: usize = 24;

/// Number of featured showcase cards displayed in the Quick Showcase Dock (`12` cards:
/// 2 full rows of 6).
pub const QUICK_DOCK_PAGE_SIZE: usize = 12;

/// Maximum total card budget across all sections in the Related Cards drawer (`144`),
/// allowing up to 6 sections of 24 cards each (`1 Hero + 12 Dock + 144 Drawer = 157 <= 256`).
pub const MAX_DRAWER_TOTAL_CARDS: usize = 144;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_throttles_bursts_to_at_most_15_cards_per_second() {
        let mut limiter = ArtworkRateLimiter::default();
        let card_ids: Vec<u32> = (1..=45).map(|i| 10000000 + i).collect();
        let schedule = limiter.schedule_burst(&card_ids, 0);

        assert_eq!(schedule.len(), 45);
        assert!(limiter.max_observed_in_window() <= 15);

        // Verify that in EVERY 1000ms sliding window `[t_start, t_start + 1000)`, at most 15 requests occur
        for &(_, t_start) in &schedule {
            let count_in_1s_window = schedule
                .iter()
                .filter(|&&(_, t)| t >= t_start && t < t_start + 1000)
                .count();
            assert!(
                count_in_1s_window <= 15,
                "Rate limit violated: {count_in_1s_window} requests in 1s window starting at {t_start}ms"
            );
        }

        // Verify minimum spacing >= 67ms between consecutive requests
        for pair in schedule.windows(2) {
            let delta = pair[1].1 - pair[0].1;
            assert!(
                delta >= MIN_REQUEST_SPACING_MS,
                "Expected >= {}ms between requests, got {}ms",
                MIN_REQUEST_SPACING_MS,
                delta
            );
        }
    }

    #[test]
    fn rate_limiter_cancels_queued_requests_on_navigation_or_page_change() {
        let mut limiter = ArtworkRateLimiter::default();
        for cid in 1..=10 {
            assert!(limiter.enqueue(cid, "similar-page-1", 100));
        }
        assert_eq!(limiter.pending_count(), 10);

        // First request at t=100ms is dispatched immediately
        let first_batch = limiter.drain_ready(100);
        assert_eq!(first_batch.len(), 1);
        assert_eq!(first_batch[0].card_id, 1);
        assert_eq!(limiter.pending_count(), 9);

        // User navigates to page 2 at t=110ms -> cancel all remaining "similar-page-1" requests
        let cancelled = limiter.cancel_context("similar-page-1");
        assert_eq!(cancelled, 9);
        assert_eq!(limiter.pending_count(), 0);
        assert_eq!(limiter.total_cancelled(), 9);
    }

    #[test]
    fn pagination_enforces_hard_20_card_limit_and_section_budgets() {
        let cards: Vec<u32> = (1..=600).collect();

        // Even if caller asks for page_size = 500, paginate_items clamps to MAX_PAGE_DOWNLOAD_CARDS (256)
        let page0 = paginate_items(&cards, 0, 500);
        assert_eq!(page0.page_size, MAX_PAGE_DOWNLOAD_CARDS);
        assert_eq!(page0.items.len(), 256);
        assert_eq!(page0.total_pages, 3);
        assert!(!page0.has_prev);
        assert!(page0.has_next);

        let page2 = paginate_items(&cards, 2, MAX_PAGE_DOWNLOAD_CARDS);
        assert_eq!(page2.items.len(), 88);
        assert_eq!(page2.display_start, 513);
        assert_eq!(page2.display_end, 600);
        assert!(page2.has_prev);
        assert!(!page2.has_next);

        // Explorer modal page size (30) paginates cleanly into 30-card pages
        let explorer_p0 = paginate_items(&cards, 0, EXPLORER_MODAL_PAGE_SIZE);
        assert_eq!(explorer_p0.page_size, 30);
        assert_eq!(explorer_p0.items.len(), 30);
        assert_eq!(explorer_p0.total_pages, 20);

        // Up to 6 active sections in the Related & Similar Cards drawer each receive a full 24 cards/page
        for num_sections in 1..=6 {
            let per_sec = compute_section_page_size(num_sections, MAX_DRAWER_TOTAL_CARDS);
            assert_eq!(per_sec, DEFAULT_SIMILAR_CARDS_PAGE_SIZE);
            assert_eq!(per_sec, 24);
        }

        // Multi-section budget calculation keeps total drawer cards <= 144 (so 1 hero + 18 dock + 144 drawer = 163 <= 256)
        for num_sections in 1..=8 {
            let per_sec = compute_section_page_size(num_sections, MAX_DRAWER_TOTAL_CARDS);
            assert!(per_sec * num_sections <= MAX_DRAWER_TOTAL_CARDS);
            assert!(1 + QUICK_DOCK_PAGE_SIZE + per_sec * num_sections <= MAX_PAGE_DOWNLOAD_CARDS);
        }
    }

    #[test]
    fn cached_cards_bypass_rate_limiter_with_zero_wait_even_when_window_is_saturated() {
        let mut limiter = ArtworkRateLimiter::default();

        // Pre-cache Odd-Eyes Pendulum Dragon (#16178681) and Dark Magician (#46986414)
        limiter.mark_cached(16178681);
        limiter.mark_cached(46986414);
        assert!(limiter.is_cached(16178681));
        assert!(limiter.is_cached(46986414));

        // Saturate the 1-second window with 15 actual network requests (1000..1015)
        let network_ids: Vec<u32> = (1..=15).map(|i| 50000000 + i).collect();
        let net_schedule = limiter.schedule_burst(&network_ids, 0);
        assert_eq!(net_schedule.len(), 15);
        let saturated_time_ms = net_schedule.last().unwrap().1; // 14 * 67 = 938ms
        assert_eq!(limiter.active_in_window(saturated_time_ms), 15);
        assert_eq!(limiter.total_dispatched(), 15);

        // An uncached 16th network card at `saturated_time_ms` MUST wait for the 1000ms window to open
        let uncached_wait_ms = limiter.wait_ms_for_card(89631139, saturated_time_ms);
        assert!(
            uncached_wait_ms > 0,
            "Uncached card must be rate-limited when 15 requests are in the active 1s window"
        );
        assert_eq!(
            limiter.try_acquire_for_card(89631139, saturated_time_ms),
            Err(uncached_wait_ms)
        );

        // Meanwhile, cached cards MUST return wait_ms == 0 and resolve immediately at `saturated_time_ms`
        // without consuming any rate-limiter window slots or advancing total_dispatched!
        assert_eq!(limiter.wait_ms_for_card(16178681, saturated_time_ms), 0);
        assert_eq!(limiter.wait_ms_for_card(46986414, saturated_time_ms), 0);
        assert_eq!(
            limiter.try_acquire_for_card(16178681, saturated_time_ms),
            Ok(true)
        );
        assert_eq!(
            limiter.try_acquire_for_card(46986414, saturated_time_ms),
            Ok(true)
        );
        assert!(!limiter.enqueue(16178681, "hero-stage", saturated_time_ms));
        assert_eq!(limiter.pending_count(), 0);
        assert_eq!(limiter.total_dispatched(), 15);
        assert_eq!(limiter.active_in_window(saturated_time_ms), 15);
        assert_eq!(limiter.total_cache_hits(), 3);

        // Re-requesting all 15 now-cached network cards in a burst at `saturated_time_ms`
        // resolves every single one at `saturated_time_ms` (0ms wait) and consumes 0 network slots!
        let cached_burst = limiter.schedule_burst(&network_ids, saturated_time_ms);
        assert_eq!(cached_burst.len(), 15);
        for &(cid, dispatch_ms) in &cached_burst {
            assert_eq!(
                dispatch_ms, saturated_time_ms,
                "Cached card {cid} should resolve immediately with 0ms wait"
            );
        }
        assert_eq!(limiter.total_dispatched(), 15);
        assert_eq!(limiter.total_cache_hits(), 3 + 15);
    }
}
