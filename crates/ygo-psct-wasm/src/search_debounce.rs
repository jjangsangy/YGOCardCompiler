/// Short debounce interval (ms) for card-grid text search inputs so rapid typing
/// updates `<input>` text immediately while deferring 14,139-card corpus filtering,
/// router/sessionStorage writes, `CardTileView` DOM rebuilds, and transient artwork fetches.
pub const SEARCH_DEBOUNCE_MS: u32 = 200;

#[inline]
fn replace_str_buf(buf: &mut String, next: &str) {
    if buf != next {
        buf.clear();
        buf.push_str(next);
    }
}

/// Pure-Rust debounce state machine for route-synchronized card search (`AppShell`).
///
///Separates immediate `<input>` echo (`draft_query`) from expensive corpus filtering and
/// router/session persistence (`committed_query`), tracks a monotonic `seq` generation token
/// to cancel stale timers, and distinguishes self-originated route commits from external
/// browser navigation (Back/Forward, cold load `/browse?q=...`, modal close).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDebounceState {
    draft_query: String,
    committed_query: String,
    last_observed_route_query: String,
    last_observed_route_page: usize,
    pending_route_commit: Option<(String, usize)>,
    was_overlay_open: bool,
    seq: u64,
}

impl SearchDebounceState {
    pub fn new(overlay_is_open: bool, initial_query: &str, initial_requested_page: usize) -> Self {
        Self {
            draft_query: initial_query.to_string(),
            committed_query: initial_query.to_string(),
            last_observed_route_query: initial_query.to_string(),
            last_observed_route_page: if overlay_is_open {
                initial_requested_page
            } else {
                0
            },
            pending_route_commit: None,
            was_overlay_open: overlay_is_open,
            seq: 0,
        }
    }

    #[inline]
    pub fn draft_query(&self) -> &str {
        &self.draft_query
    }

    #[inline]
    pub fn committed_query(&self) -> &str {
        &self.committed_query
    }

    #[inline]
    pub fn seq(&self) -> u64 {
        self.seq
    }

    #[inline]
    pub fn is_pending(&self) -> bool {
        self.draft_query != self.committed_query
    }

    /// Records a user keystroke/paste/backspace immediately into `draft_query` and increments `seq`.
    ///
    /// Returns `Some(seq)` if `draft_query != committed_query` (caller should spawn a debounce timer),
    /// or `None` if typing brought `draft_query` back to `committed_query` (prior timers are still
    /// invalidated by the `seq` bump, and `is_pending()` becomes `false` immediately).
    pub fn edit(&mut self, next_draft: &str) -> Option<u64> {
        replace_str_buf(&mut self.draft_query, next_draft);
        self.seq = self.seq.wrapping_add(1);
        if self.draft_query != self.committed_query {
            Some(self.seq)
        } else {
            None
        }
    }

    /// Read-only check allowing async timer tasks to inspect via `Signal::peek()` before calling
    /// `Signal::write()`, avoiding unnecessary Dioxus re-renders for cancelled/stale tokens.
    #[inline]
    pub fn can_commit(&self, token: u64) -> bool {
        self.seq == token && self.draft_query != self.committed_query
    }

    /// Commits `draft_query` into `committed_query` if `token` still matches the latest `seq`
    /// and a diff is pending, returning the newly committed query string.
    pub fn commit_if_current(&mut self, token: u64) -> Option<String> {
        if !self.can_commit(token) {
            return None;
        }
        replace_str_buf(&mut self.committed_query, &self.draft_query);
        self.update_pending_route_commit();
        Some(self.committed_query.clone())
    }

    /// Immediately flushes `draft_query` into `committed_query` (e.g. `Enter` keypress or facet click)
    /// and bumps `seq` to invalidate any in-flight timer. Returns `Some(committed)` iff `committed_query`
    /// actually changed.
    pub fn flush_now(&mut self) -> Option<String> {
        self.seq = self.seq.wrapping_add(1);
        if self.draft_query == self.committed_query {
            return None;
        }
        replace_str_buf(&mut self.committed_query, &self.draft_query);
        self.update_pending_route_commit();
        Some(self.committed_query.clone())
    }

    /// Immediately sets both `draft_query` and `committed_query` to `query` (e.g. `✕ Reset`),
    /// advancing `seq` to cancel any in-flight timer so `is_pending()` is `false`.
    pub fn set_immediate(&mut self, query: &str) {
        self.seq = self.seq.wrapping_add(1);
        replace_str_buf(&mut self.draft_query, query);
        replace_str_buf(&mut self.committed_query, query);
        self.update_pending_route_commit();
    }

    /// Returns `true` when `sync_from_route` needs to mutate internal route-tracking state,
    /// allowing callers to avoid `Signal::write()` during steady-state renders.
    #[inline]
    pub fn needs_route_sync(
        &self,
        overlay_is_open: bool,
        route_query: &str,
        requested_page: usize,
    ) -> bool {
        self.was_overlay_open != overlay_is_open
            || self
                .pending_route_commit
                .as_ref()
                .is_some_and(|(q, p)| q == route_query && *p == requested_page)
            || route_query != self.last_observed_route_query
            || (self.was_overlay_open
                && overlay_is_open
                && requested_page != self.last_observed_route_page)
    }

    /// Synchronizes state with Dioxus Router transitions without clobbering active typing or
    /// triggering loading flashes on Browser Back/Forward, cold loads, or modal close/reopen.
    pub fn sync_from_route(
        &mut self,
        overlay_is_open: bool,
        route_query: &str,
        requested_page: usize,
    ) {
        let was_open = self.was_overlay_open;
        let closing_overlay = was_open && !overlay_is_open;
        let opening_overlay = !was_open && overlay_is_open;
        self.was_overlay_open = overlay_is_open;

        if closing_overlay {
            self.pending_route_commit = None;
            replace_str_buf(&mut self.last_observed_route_query, route_query);
            self.last_observed_route_page = 0;
            replace_str_buf(&mut self.draft_query, route_query);
            replace_str_buf(&mut self.committed_query, route_query);
            self.seq = self.seq.wrapping_add(1);
            return;
        }

        if self
            .pending_route_commit
            .as_ref()
            .is_some_and(|(q, p)| q == route_query && *p == requested_page)
        {
            self.pending_route_commit = None;
            replace_str_buf(&mut self.last_observed_route_query, route_query);
            self.last_observed_route_page = if overlay_is_open { requested_page } else { 0 };
            return;
        }

        if opening_overlay && route_query == self.last_observed_route_query {
            self.last_observed_route_page = requested_page;
            return;
        }

        if route_query != self.last_observed_route_query
            || (was_open && overlay_is_open && requested_page != self.last_observed_route_page)
        {
            self.pending_route_commit = None;
            replace_str_buf(&mut self.last_observed_route_query, route_query);
            self.last_observed_route_page = if overlay_is_open { requested_page } else { 0 };
            replace_str_buf(&mut self.draft_query, route_query);
            replace_str_buf(&mut self.committed_query, route_query);
            self.seq = self.seq.wrapping_add(1);
        }
    }

    fn update_pending_route_commit(&mut self) {
        if self.committed_query != self.last_observed_route_query
            || (self.was_overlay_open && self.last_observed_route_page != 0)
        {
            match &mut self.pending_route_commit {
                Some((buf, page)) => {
                    replace_str_buf(buf, &self.committed_query);
                    *page = 0;
                }
                None => self.pending_route_commit = Some((self.committed_query.clone(), 0)),
            }
        } else {
            self.pending_route_commit = None;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SectionSearchSlot {
    draft_query: String,
    committed_query: String,
    seq: u64,
}

/// Multi-section debounce controller for per-section `.similar-search-input` bars in
/// `RequirementDrawerView` (`[data-similar-search]`) and `ArchetypeMembershipView` (`[data-archetype-search]`).
///
/// Uses a single monotonically increasing `next_seq` generator that never resets across `reset_all()`,
/// guaranteeing in-flight timers from a previous card or section context can never collide with or
/// mutate a newly selected card's sections.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionSearchDebounceList {
    slots: Vec<SectionSearchSlot>,
    next_seq: u64,
}

impl SectionSearchDebounceList {
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            next_seq: 0,
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    #[inline]
    pub fn draft_query(&self, idx: usize) -> &str {
        self.slots
            .get(idx)
            .map(|s| s.draft_query.as_str())
            .unwrap_or("")
    }

    #[inline]
    pub fn committed_query(&self, idx: usize) -> &str {
        self.slots
            .get(idx)
            .map(|s| s.committed_query.as_str())
            .unwrap_or("")
    }

    #[inline]
    pub fn is_pending(&self, idx: usize) -> bool {
        self.slots
            .get(idx)
            .is_some_and(|s| s.draft_query != s.committed_query)
    }

    #[inline]
    pub fn has_any_pending(&self) -> bool {
        self.slots
            .iter()
            .any(|s| s.draft_query != s.committed_query)
    }

    /// Updates `draft_query` for section `idx` and returns `Some(token)` if a debounce timer
    /// should be scheduled, or `None` if `draft_query == committed_query`.
    pub fn edit(&mut self, idx: usize, next_draft: &str) -> Option<u64> {
        if idx >= self.slots.len() {
            if next_draft.is_empty() {
                self.next_seq = self.next_seq.wrapping_add(1);
                return None;
            }
            self.slots.resize_with(idx + 1, SectionSearchSlot::default);
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let token = self.next_seq;
        let slot = &mut self.slots[idx];
        replace_str_buf(&mut slot.draft_query, next_draft);
        slot.seq = token;
        if slot.draft_query != slot.committed_query {
            Some(token)
        } else {
            None
        }
    }

    #[inline]
    pub fn can_commit(&self, idx: usize, token: u64) -> bool {
        self.slots
            .get(idx)
            .is_some_and(|s| s.seq == token && s.draft_query != s.committed_query)
    }

    pub fn commit_if_current(&mut self, idx: usize, token: u64) -> bool {
        if !self.can_commit(idx, token) {
            return false;
        }
        let slot = &mut self.slots[idx];
        replace_str_buf(&mut slot.committed_query, &slot.draft_query);
        true
    }

    /// Immediately flushes `draft_query -> committed_query` for section `idx` (e.g. `Enter` or facet change)
    /// and invalidates any in-flight timer for that section. Returns `true` iff `committed_query` changed.
    pub fn flush_now(&mut self, idx: usize) -> bool {
        let Some(slot) = self.slots.get_mut(idx) else {
            return false;
        };
        self.next_seq = self.next_seq.wrapping_add(1);
        slot.seq = self.next_seq;
        if slot.draft_query == slot.committed_query {
            return false;
        }
        replace_str_buf(&mut slot.committed_query, &slot.draft_query);
        true
    }

    /// Immediately sets both `draft_query` and `committed_query` for section `idx` (e.g. `.similar-search-clear`),
    /// invalidating any in-flight timer for that section.
    pub fn set_immediate(&mut self, idx: usize, query: &str) {
        if idx >= self.slots.len() {
            if query.is_empty() {
                self.next_seq = self.next_seq.wrapping_add(1);
                return;
            }
            self.slots.resize_with(idx + 1, SectionSearchSlot::default);
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let slot = &mut self.slots[idx];
        slot.seq = self.next_seq;
        replace_str_buf(&mut slot.draft_query, query);
        replace_str_buf(&mut slot.committed_query, query);
    }

    /// Flushes all pending sections immediately (e.g. when toggling archetype focus chips),
    /// invoking `on_flushed(idx)` for each section index whose `draft_query != committed_query`
    /// was committed.
    pub fn flush_all_pending(&mut self, mut on_flushed: impl FnMut(usize)) -> bool {
        let mut changed = false;
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if slot.draft_query != slot.committed_query {
                self.next_seq = self.next_seq.wrapping_add(1);
                slot.seq = self.next_seq;
                replace_str_buf(&mut slot.committed_query, &slot.draft_query);
                on_flushed(idx);
                changed = true;
            }
        }
        changed
    }

    /// Clears all section search state when switching inspected cards or requirement queries,
    /// advancing `next_seq` so timers from the previous context can never match new slots.
    pub fn reset_all(&mut self) {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_interval_is_within_short_responsive_window() {
        assert!(
            (100..=350).contains(&SEARCH_DEBOUNCE_MS),
            "SEARCH_DEBOUNCE_MS ({SEARCH_DEBOUNCE_MS}) must stay within 100..=350ms"
        );
    }

    #[test]
    fn rapid_keystroke_burst_rejects_stale_tokens_and_commits_only_latest() {
        let mut state = SearchDebounceState::new(true, "", 0);
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "");
        assert_eq!(state.committed_query(), "");

        let t1 = state.edit("d").expect("keystroke 1 should schedule timer");
        let t2 = state.edit("da").expect("keystroke 2 should schedule timer");
        let t3 = state
            .edit("dar")
            .expect("keystroke 3 should schedule timer");
        let t4 = state
            .edit("dark")
            .expect("keystroke 4 should schedule timer");

        assert!(t1 < t2 && t2 < t3 && t3 < t4);
        assert!(state.is_pending());
        assert_eq!(state.draft_query(), "dark");
        assert_eq!(state.committed_query(), "");

        // Stale timers from intermediate keystrokes must be rejected cleanly
        for stale in [t1, t2, t3] {
            assert!(!state.can_commit(stale));
            assert_eq!(state.commit_if_current(stale), None);
            assert!(state.is_pending());
            assert_eq!(state.committed_query(), "");
        }

        // Latest token commits once and transitions `is_pending()` to false
        assert!(state.can_commit(t4));
        assert_eq!(state.commit_if_current(t4), Some("dark".to_string()));
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "dark");
        assert_eq!(state.committed_query(), "dark");

        // Re-firing the already-committed token is a no-op
        assert!(!state.can_commit(t4));
        assert_eq!(state.commit_if_current(t4), None);
    }

    #[test]
    fn typing_back_to_committed_query_clears_pending_immediately_and_cancels_prior_timer() {
        let mut state = SearchDebounceState::new(true, "dark", 0);
        let t_added = state
            .edit("darkx")
            .expect("adding character should become pending");
        assert!(state.is_pending());

        // Backspace back to already-committed `"dark"` before the debounce window elapses
        let t_reverted = state.edit("dark");
        assert_eq!(
            t_reverted, None,
            "reverting to committed query needs no timer"
        );
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "dark");
        assert_eq!(state.committed_query(), "dark");

        // Earlier `"darkx"` timer must not resurrect `"darkx"` when it wakes up
        assert!(!state.can_commit(t_added));
        assert_eq!(state.commit_if_current(t_added), None);
        assert_eq!(state.draft_query(), "dark");
        assert_eq!(state.committed_query(), "dark");
    }

    #[test]
    fn immediate_flush_and_set_immediate_commit_synchronously_and_cancel_timers() {
        let mut state = SearchDebounceState::new(true, "", 0);
        let t_pending = state.edit("blue-eyes").unwrap();
        assert!(state.is_pending());

        // Pressing `Enter` flushes immediately and cancels `t_pending`
        assert_eq!(state.flush_now(), Some("blue-eyes".to_string()));
        assert!(!state.is_pending());
        assert_eq!(state.committed_query(), "blue-eyes");
        assert!(!state.can_commit(t_pending));
        assert_eq!(state.commit_if_current(t_pending), None);

        // Pressing `Enter` again when nothing is pending is a no-op
        assert_eq!(state.flush_now(), None);

        // Typing more then clicking `✕ Reset` (`set_immediate("")`) clears both and cancels timer
        let t_typing = state.edit("blue-eyes white").unwrap();
        assert!(state.is_pending());
        state.set_immediate("");
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "");
        assert_eq!(state.committed_query(), "");
        assert!(!state.can_commit(t_typing));
        assert_eq!(state.commit_if_current(t_typing), None);
    }

    #[test]
    fn route_sync_handles_cold_load_back_forward_topbar_handoff_and_self_commits() {
        // 1. Cold load onto `/browse?q=labrynth` starts settled with zero loading flash
        let mut state = SearchDebounceState::new(true, "labrynth", 0);
        assert!(!state.is_pending());
        assert!(!state.needs_route_sync(true, "labrynth", 0));

        // 2. Self-originated debounce commit sets `pending_route_commit`:
        //    - If AppShell renders before `nav.replace` lands, draft/committed are preserved.
        //    - If user types more right as `nav.replace` lands, the new draft is NOT clobbered.
        let tok = state.edit("sky striker").unwrap();
        assert_eq!(
            state.commit_if_current(tok),
            Some("sky striker".to_string())
        );

        // Pre-router-landing check: route still says `"labrynth"`
        assert!(!state.needs_route_sync(true, "labrynth", 0));
        assert_eq!(state.committed_query(), "sky striker");

        // User immediately types `" ace"` while `nav.replace("/browse?q=sky%20striker")` lands
        let tok2 = state.edit("sky striker ace").unwrap();
        assert!(state.needs_route_sync(true, "sky striker", 0));
        state.sync_from_route(true, "sky striker", 0);
        assert!(!state.needs_route_sync(true, "sky striker", 0));
        assert_eq!(state.draft_query(), "sky striker ace");
        assert_eq!(state.committed_query(), "sky striker");
        assert!(state.is_pending());
        assert!(state.can_commit(tok2));

        // 3. Browser Back navigation to `/browse?q=labrynth` overrides immediately without loading flash
        assert!(state.needs_route_sync(true, "labrynth", 0));
        state.sync_from_route(true, "labrynth", 0);
        assert!(!state.needs_route_sync(true, "labrynth", 0));
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "labrynth");
        assert_eq!(state.committed_query(), "labrynth");
        assert!(!state.can_commit(tok2));

        // 4. Closing modal while a keystroke is pending cancels the timer and syncs to route `q`
        let tok_before_esc = state.edit("abandoned query").unwrap();
        assert!(state.is_pending());
        assert!(state.needs_route_sync(false, "labrynth", 0));
        state.sync_from_route(false, "labrynth", 0);
        assert!(!state.needs_route_sync(false, "labrynth", 0));
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "labrynth");
        assert_eq!(state.committed_query(), "labrynth");
        assert!(!state.can_commit(tok_before_esc));

        // 5. Topbar `#card-search-input` handoff (even onto remembered `page=2`):
        //    first character typed while closed seeds `draft_query` and opens `/browse?q=labrynth&page=2`
        //    without losing the typed character!
        let tok_handoff = state.edit("labryntha").unwrap();
        assert!(state.needs_route_sync(true, "labrynth", 2));
        state.sync_from_route(true, "labrynth", 2);
        assert!(!state.needs_route_sync(true, "labrynth", 2));
        assert!(state.is_pending());
        assert_eq!(state.draft_query(), "labryntha");
        assert_eq!(state.committed_query(), "labrynth");
        assert_eq!(
            state.commit_if_current(tok_handoff),
            Some("labryntha".to_string())
        );
        assert!(state.needs_route_sync(true, "labryntha", 0));
        state.sync_from_route(true, "labryntha", 0);
        assert!(!state.needs_route_sync(true, "labryntha", 0));
    }

    #[test]
    fn same_query_multi_page_back_forward_during_active_burst_syncs_and_cancels_timers() {
        // Start on `/browse` (`q=""`, `page=0`)
        let mut state = SearchDebounceState::new(true, "", 0);
        assert!(!state.needs_route_sync(true, "", 0));

        // Paginate forward to `/browse?q=&page=1` (`q` remains `""`)
        assert!(state.needs_route_sync(true, "", 1));
        state.sync_from_route(true, "", 1);
        assert!(!state.needs_route_sync(true, "", 1));
        assert!(!state.is_pending());

        // Type `"magician"` burst on page 1
        let t1 = state.edit("mag").unwrap();
        let t2 = state.edit("magician").unwrap();
        assert!(state.is_pending());
        assert_eq!(state.draft_query(), "magician");
        assert_eq!(state.committed_query(), "");
        // Steady-state render on `/browse?q=&page=1` must NOT trigger route sync or clobber draft
        assert!(!state.needs_route_sync(true, "", 1));

        // Invoke Browser Back (`history.back()`) to `/browse?q=&page=0` within the debounce window
        assert!(state.needs_route_sync(true, "", 0));
        state.sync_from_route(true, "", 0);
        assert!(!state.needs_route_sync(true, "", 0));
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "");
        assert_eq!(state.committed_query(), "");

        // When in-flight timers from page 1 wake up later, they must be cancelled cleanly
        for stale in [t1, t2] {
            assert!(!state.can_commit(stale));
            assert_eq!(state.commit_if_current(stale), None);
        }
        assert_eq!(state.draft_query(), "");
        assert_eq!(state.committed_query(), "");

        // Now start typing on page 0 and invoke Browser Forward (`history.forward()`) to `/browse?q=&page=1`
        let t3 = state.edit("dragon").unwrap();
        assert!(state.is_pending());
        assert!(state.needs_route_sync(true, "", 1));
        state.sync_from_route(true, "", 1);
        assert!(!state.needs_route_sync(true, "", 1));
        assert!(!state.is_pending());
        assert_eq!(state.draft_query(), "");
        assert_eq!(state.committed_query(), "");
        assert!(!state.can_commit(t3));
        assert_eq!(state.commit_if_current(t3), None);
    }

    #[test]
    fn section_debounce_list_isolates_sections_and_invalidates_across_card_resets() {
        let mut list = SectionSearchDebounceList::new();
        assert!(list.is_empty());
        assert_eq!(list.draft_query(0), "");
        assert_eq!(list.committed_query(0), "");
        assert!(!list.is_pending(0));

        // Independent typing in section 0 and section 2
        let s0_t1 = list.edit(0, "mag").unwrap();
        let s2_t1 = list.edit(2, "dragon").unwrap();
        let s0_t2 = list.edit(0, "magician").unwrap();

        assert!(list.is_pending(0));
        assert!(!list.is_pending(1));
        assert!(list.is_pending(2));
        assert_eq!(list.draft_query(0), "magician");
        assert_eq!(list.committed_query(0), "");
        assert_eq!(list.draft_query(2), "dragon");

        // Stale section 0 token fails without affecting section 2
        assert!(!list.commit_if_current(0, s0_t1));
        assert!(list.commit_if_current(2, s2_t1));
        assert!(!list.is_pending(2));
        assert_eq!(list.committed_query(2), "dragon");
        assert!(list.is_pending(0));

        // Commit section 0 latest token
        assert!(list.commit_if_current(0, s0_t2));
        assert!(!list.is_pending(0));
        assert_eq!(list.committed_query(0), "magician");

        // Clear section 0 immediately while a new edit is pending
        let s0_t3 = list.edit(0, "magician girl").unwrap();
        list.set_immediate(0, "");
        assert!(!list.is_pending(0));
        assert_eq!(list.draft_query(0), "");
        assert_eq!(list.committed_query(0), "");
        assert!(!list.commit_if_current(0, s0_t3));
        // Section 2 remains untouched
        assert_eq!(list.committed_query(2), "dragon");

        // Switching inspected card (`reset_all`) invalidates in-flight tokens and never collides
        let stale_card_a_tok = list.edit(0, "rod").unwrap();
        list.reset_all();
        assert!(list.is_empty());
        assert!(!list.can_commit(0, stale_card_a_tok));
        assert!(!list.commit_if_current(0, stale_card_a_tok));

        let card_b_tok = list.edit(0, "ash").unwrap();
        assert!(card_b_tok > stale_card_a_tok);
        assert!(!list.commit_if_current(0, stale_card_a_tok));
        assert!(list.commit_if_current(0, card_b_tok));
        assert_eq!(list.committed_query(0), "ash");
    }

    #[test]
    fn section_debounce_list_supports_enter_flush_batch_flush_and_avoids_empty_slot_growth() {
        let mut list = SectionSearchDebounceList::new();

        // Empty edits / clears on untouched high indices must not allocate slots
        assert_eq!(list.edit(8, ""), None);
        list.set_immediate(8, "");
        assert!(list.is_empty());
        assert!(!list.flush_now(8));

        // Enter (`flush_now`) commits single section and cancels its timer
        let tok0 = list.edit(0, "solemn").unwrap();
        let tok1 = list.edit(1, "ash blossom").unwrap();
        assert!(list.has_any_pending());
        assert!(list.flush_now(0));
        assert!(!list.flush_now(0));
        assert!(!list.is_pending(0));
        assert_eq!(list.committed_query(0), "solemn");
        assert!(!list.can_commit(0, tok0));
        assert!(list.is_pending(1));

        // Batch flush (`flush_all_pending`) commits only pending sections, cancels their timers,
        // and reports strictly the flushed section indices (leaving settled sections untouched)
        let tok3 = list.edit(3, "impermanence").unwrap();
        let mut flushed_indices = Vec::new();
        assert!(list.flush_all_pending(|idx| flushed_indices.push(idx)));
        assert_eq!(flushed_indices, vec![1, 3]);
        assert!(!list.flush_all_pending(|_| panic!("nothing should remain pending")));
        assert!(!list.has_any_pending());
        assert_eq!(list.committed_query(0), "solemn");
        assert_eq!(list.committed_query(1), "ash blossom");
        assert_eq!(list.committed_query(2), "");
        assert_eq!(list.committed_query(3), "impermanence");
        assert!(!list.can_commit(1, tok1));
        assert!(!list.can_commit(3, tok3));
    }
}
