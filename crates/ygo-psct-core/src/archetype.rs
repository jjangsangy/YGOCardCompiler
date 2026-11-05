#[cfg(not(target_arch = "wasm32"))]
use crate::db::{is_negative_or_excluded_card_reference, is_restriction_self_reference};
#[cfg(not(target_arch = "wasm32"))]
use crate::lexer::ProtectionMap;
use crate::query::contains_ignore_ascii_case;
use crate::types::{CardData, CardType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;

/// Maximum number of 16-bit setcode slots packed inside a 64-bit `CardData::setcode`.
pub const MAX_SETCODE_SLOTS: usize = 4;

/// 12-bit base archetype mask in YGOPro/EDOPro 16-bit setcodes.
pub const SETCODE_BASE_MASK: u16 = 0x0FFF;

/// 4-bit sub-archetype extension mask in YGOPro/EDOPro 16-bit setcodes.
pub const SETCODE_SUB_MASK: u16 = 0xF000;

/// Archetype or series entry parsed from `!setname 0x... <name>` in `strings.conf` / `strings-delta.conf`
/// or discovered from PSCT central-card mentions (`setcode == 0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchetypeEntry {
    pub setcode: u16,
    pub name: String,
}

/// Decodes a 64-bit packed `setcode` into up to 4 non-zero 16-bit setcode slots without heap allocation.
#[inline]
pub const fn unpack_setcodes(raw: u64) -> ([u16; MAX_SETCODE_SLOTS], usize) {
    let mut slots = [0u16; MAX_SETCODE_SLOTS];
    let mut len = 0usize;
    let mut shift = 0usize;
    while shift < MAX_SETCODE_SLOTS {
        let part = ((raw >> (shift * 16)) & 0xFFFF) as u16;
        if part != 0 {
            slots[len] = part;
            len += 1;
        }
        shift += 1;
    }
    (slots, len)
}

/// Checks whether a single 16-bit `part` slot matches a 16-bit `target` setcode
/// using YGOPro/EDOPro's 12-bit base archetype + 4-bit sub-archetype bitmask rule:
/// - Filtering for a base archetype `0x0abc` (`target & 0xF000 == 0`) matches `0x0abc`, `0x1abc`, `0x2abc`, `0x3abc`, etc.
/// - Filtering for a sub-archetype `0x1abc` matches `0x1abc`, `0x3abc`, etc. where all sub-bits in `target` are set.
#[inline]
pub const fn setcode_slot_matches(part: u16, target: u16) -> bool {
    if part == 0 || target == 0 {
        return false;
    }
    // OCG base/sub-setcode collision guards:
    // - `0x004f` (`Dark Lucius`) shares 12-bit base `0x04f` with `0x104f` (`/Assault Mode`)
    // - `0x0178` (`Barian`) shares 12-bit base `0x178` with `0x2178` (`Battleguard`)
    if target == 0x004f || target == 0x0178 {
        return part == target;
    }
    let part_base = part & SETCODE_BASE_MASK;
    let target_base = target & SETCODE_BASE_MASK;
    let part_sub = part & SETCODE_SUB_MASK;
    let target_sub = target & SETCODE_SUB_MASK;
    part_base == target_base && (part_sub & target_sub) == target_sub
}

/// Checks whether a 64-bit packed `setcode` matches a 16-bit `target` setcode across any of its 4 slots.
#[inline]
pub const fn packed_setcode_matches(raw: u64, target: u16) -> bool {
    if raw == 0 || target == 0 {
        return false;
    }
    let mut shift = 0usize;
    while shift < MAX_SETCODE_SLOTS {
        let part = ((raw >> (shift * 16)) & 0xFFFF) as u16;
        if setcode_slot_matches(part, target) {
            return true;
        }
        shift += 1;
    }
    false
}

/// Returns `true` if `target` is a sub-archetype (`(target & 0xF000) != 0`), `raw` does NOT match `target`,
/// and `raw` carries a sibling sub-archetype sharing the same 12-bit base `(target & 0x0FFF)`
/// (e.g., `0x6008 Evil HERO` vs `0x3008 Elemental HERO`, or `0x10a2 Dark Magician` vs `0x30a2 Dark Magician Girl`).
#[inline]
pub const fn has_conflicting_sibling_subcode(raw: u64, target: u16) -> bool {
    if raw == 0 || target == 0 || (target & SETCODE_SUB_MASK) == 0 {
        return false;
    }
    if packed_setcode_matches(raw, target) {
        return false;
    }
    let target_base = target & SETCODE_BASE_MASK;
    let mut shift = 0usize;
    while shift < MAX_SETCODE_SLOTS {
        let part = ((raw >> (shift * 16)) & 0xFFFF) as u16;
        if part != 0 && (part & SETCODE_BASE_MASK) == target_base && (part & SETCODE_SUB_MASK) != 0
        {
            return true;
        }
        shift += 1;
    }
    false
}

/// Returns `true` if `sc` falls in EDOPro's anime/custom setcode ranges (`>= 0x0500`, `0x0600`, `0x0601`, `0x0316`).
#[inline]
pub const fn is_unofficial_or_anime_setcode(sc: u16) -> bool {
    (sc & SETCODE_BASE_MASK) >= 0x0500
        || sc == 0x0600
        || sc == 0x0601
        || sc == 0x0316
        || sc == 0x40ec
        || sc == 0x4016
}

/// Zero-allocation ASCII case-insensitive prefix check.
#[inline]
pub fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack.len() >= prefix.len()
        && haystack.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Zero-allocation ASCII case-insensitive word-bounded substring check.
/// Ensures `needle` is not embedded inside a longer alphabetic word (e.g. `"Horus"` inside `"Chorus"`
/// or `"Scrap"` inside `"Skyscraper"`).
#[inline]
pub fn contains_word_bounded_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    let first_is_alpha = n[0].is_ascii_alphabetic();
    let last_is_alpha = n[n.len() - 1].is_ascii_alphabetic();
    let end = h.len() - n.len();
    for i in 0..=end {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            let left_ok = !first_is_alpha || i == 0 || !h[i - 1].is_ascii_alphabetic();
            let right_ok =
                !last_is_alpha || i + n.len() == h.len() || !h[i + n.len()].is_ascii_alphabetic();
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

/// Invokes `f` with an ASCII-lowercased `&str` using a stack buffer for strings `<= 96` bytes
/// to avoid heap allocations in hot lookup paths.
#[inline]
pub(crate) fn with_ascii_lowercase<R, F: FnOnce(&str) -> R>(s: &str, f: F) -> R {
    const STACK_CAP: usize = 96;
    let bytes = s.as_bytes();
    if bytes.len() <= STACK_CAP {
        let mut buf = [0u8; STACK_CAP];
        for (dst, &src) in buf[..bytes.len()].iter_mut().zip(bytes.iter()) {
            *dst = src.to_ascii_lowercase();
        }
        // Safety: ASCII lowercasing preserves valid UTF-8 byte boundaries.
        let lower_str = std::str::from_utf8(&buf[..bytes.len()]).unwrap_or(s);
        f(lower_str)
    } else {
        let owned = s.to_ascii_lowercase();
        f(&owned)
    }
}

/// Resolved metadata and precomputed card membership for a single canonical archetype or series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedArchetype {
    /// Canonical display name (e.g., `"Dark Magician"`, `"Shining Sarcophagus"`, `"Blue-Eyes"`).
    pub name: String,
    /// Precomputed ASCII-lowercased name.
    pub name_lower: String,
    /// Primary 16-bit EDOPro setcode (`0` if defined purely by PSCT central-card/name membership).
    pub primary_setcode: u16,
    /// All active 16-bit EDOPro setcodes associated with this archetype name.
    pub setcodes: Vec<u16>,
    /// Central/anchor card passcodes (`id`s) discovered for this archetype.
    pub anchor_card_ids: Vec<u32>,
    /// Sorted list of all non-Token card IDs belonging to this archetype or its direct PSCT support.
    /// Enables O(log M) zero-allocation membership checks via `binary_search`.
    pub member_card_ids: Vec<u32>,
    /// Sorted list of additional card IDs that count as mechanical archetype members for `CardQuery::Archetype`
    /// (e.g., cards whose 64-bit `setcode` overflowed 4 16-bit slots in `cards.cdb`, or English name-matched
    /// sub-archetype cards whose `setcode` in `cards.cdb` was unpopulated).
    pub extra_mechanical_ids: Vec<u32>,
}

impl ResolvedArchetype {
    /// Checks whether a card (`card_id`, `card_name`, `card_setcode`) belongs to this archetype.
    /// Uses O(log M) `binary_search` over precomputed `member_card_ids`, with live setcode/name fallback
    /// for custom or unindexed cards (e.g., Custom Card Studio `99999999`).
    #[inline]
    pub fn matches_card_raw(&self, card_id: u32, card_name: &str, card_setcode: u64) -> bool {
        if card_id != 0
            && card_id != 99999999
            && self.member_card_ids.binary_search(&card_id).is_ok()
        {
            return true;
        }
        if !(card_id == 91420202 && self.primary_setcode == 0x003f)
            && self
                .setcodes
                .iter()
                .any(|&sc| sc != 0 && packed_setcode_matches(card_setcode, sc))
        {
            return true;
        }
        if card_id != 0 && card_id != 99999999 && !self.member_card_ids.is_empty() {
            return false;
        }
        if !self.setcodes.is_empty()
            && self
                .setcodes
                .iter()
                .all(|&sc| has_conflicting_sibling_subcode(card_setcode, sc))
        {
            return false;
        }
        if self.setcodes.is_empty() || card_id == 99999999 || card_id == 0 {
            if self.name_lower == "\"c\"" {
                return card_name.contains("\"C\"");
            }
            if self.name.len() < 3 {
                return card_name.eq_ignore_ascii_case(&self.name);
            }
            return contains_word_bounded_ignore_ascii_case(card_name, &self.name);
        }
        false
    }
}

/// Pre-resolved archetype filter handle that can be evaluated across 14,000+ cards with zero allocations.
#[derive(Debug, Clone)]
pub enum PreparedArchetypeFilter<'a> {
    /// No archetype filter is active.
    None,
    /// Resolved to a single canonical archetype or series.
    Single(&'a ResolvedArchetype),
    /// Resolved to multiple prefix/substring-matched or multi-selected archetypes (logical OR).
    Multi(Vec<&'a ResolvedArchetype>),
    /// Unregistered archetype string; falls back to case-insensitive card name/setcode matching.
    Fallback(&'a str),
    /// Combined resolved archetypes and fallback query strings (logical OR).
    Mixed {
        archetypes: Vec<&'a ResolvedArchetype>,
        fallbacks: Vec<&'a str>,
    },
}

impl<'a> PreparedArchetypeFilter<'a> {
    #[inline]
    pub fn is_active(&self) -> bool {
        !matches!(self, PreparedArchetypeFilter::None)
    }

    #[inline]
    pub fn matches_card(&self, card: &CardData) -> bool {
        self.matches_raw(card.id, &card.name, card.setcode)
    }

    #[inline]
    pub fn matches_raw(&self, card_id: u32, card_name: &str, card_setcode: u64) -> bool {
        match self {
            PreparedArchetypeFilter::None => true,
            PreparedArchetypeFilter::Single(arch) => {
                arch.matches_card_raw(card_id, card_name, card_setcode)
            }
            PreparedArchetypeFilter::Multi(archs) => archs
                .iter()
                .any(|arch| arch.matches_card_raw(card_id, card_name, card_setcode)),
            PreparedArchetypeFilter::Fallback(q) => contains_ignore_ascii_case(card_name, q),
            PreparedArchetypeFilter::Mixed {
                archetypes,
                fallbacks,
            } => {
                archetypes
                    .iter()
                    .any(|arch| arch.matches_card_raw(card_id, card_name, card_setcode))
                    || fallbacks
                        .iter()
                        .any(|q| contains_ignore_ascii_case(card_name, q))
            }
        }
    }
}

/// Centralized, precomputed archetype discovery and membership engine.
#[derive(Debug, Clone, Default)]
pub struct ArchetypeRegistry {
    resolved: Vec<ResolvedArchetype>,
    by_lower_name: HashMap<String, usize>,
    by_setcode: HashMap<u16, Vec<usize>>,
}

impl ArchetypeRegistry {
    /// Reconstructs an `ArchetypeRegistry` in O(A) from precomputed `ResolvedArchetype` entries
    /// (deserialized from `CardIndexSnapshot`) without re-scanning or re-tokenizing card descriptions.
    pub fn from_resolved(resolved: Vec<ResolvedArchetype>) -> Self {
        let mut by_lower_name = HashMap::with_capacity(resolved.len());
        let mut by_setcode: HashMap<u16, Vec<usize>> = HashMap::new();
        for (idx, arch) in resolved.iter().enumerate() {
            by_lower_name.insert(arch.name_lower.clone(), idx);
            for &sc in &arch.setcodes {
                if sc != 0 {
                    by_setcode.entry(sc).or_default().push(idx);
                }
            }
        }
        Self {
            resolved,
            by_lower_name,
            by_setcode,
        }
    }

    /// Lightweight `ArchetypeRegistry` builder for the small built-in starter index on `wasm32`
    /// before `cards-index.bin` (which carries precomputed `resolved_archetypes`) finishes loading.
    #[cfg(target_arch = "wasm32")]
    pub fn build_minimal(cards: &[CardData], archetypes: &[ArchetypeEntry]) -> Self {
        let mut resolved: Vec<ResolvedArchetype> = Vec::with_capacity(archetypes.len());
        for arch in archetypes {
            let trimmed = arch.name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let name_lower = trimmed.to_ascii_lowercase();
            let mut member_card_ids: Vec<u32> = cards
                .iter()
                .filter(|c| {
                    !c.card_type.contains(CardType::TOKEN)
                        && ((arch.setcode != 0 && packed_setcode_matches(c.setcode, arch.setcode))
                            || contains_word_bounded_ignore_ascii_case(&c.name, trimmed))
                })
                .map(|c| c.id)
                .collect();
            member_card_ids.sort_unstable();
            member_card_ids.dedup();
            resolved.push(ResolvedArchetype {
                name: trimmed.to_string(),
                name_lower,
                primary_setcode: arch.setcode,
                setcodes: if arch.setcode != 0 {
                    vec![arch.setcode]
                } else {
                    Vec::new()
                },
                anchor_card_ids: Vec::new(),
                member_card_ids,
                extra_mechanical_ids: Vec::new(),
            });
        }
        resolved.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
        Self::from_resolved(resolved)
    }

    /// Builds the centralized `ArchetypeRegistry` from `cards`, reconciled `archetypes`, `name_to_id`,
    /// and `mentions_index`, discovering PSCT central-card series (such as `"Shining Sarcophagus"`,
    /// `"Fallen of Albaz"`, `"Visas Starfrost"`, `"Adventurer"`, `"Flame Swordsman"`, `"Skull Servant"`,
    /// `"Umi"`, etc.) and precomputing full card membership for every archetype.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build(
        cards: &[CardData],
        mut archetypes: Vec<ArchetypeEntry>,
        name_to_id: &HashMap<String, u32>,
        mentions_index: &HashMap<u32, HashSet<u32>>,
    ) -> (Vec<ArchetypeEntry>, Self) {
        if cards.is_empty() && archetypes.is_empty() {
            return (archetypes, Self::default());
        }

        let mut card_by_id: HashMap<u32, &CardData> = HashMap::with_capacity(cards.len());
        let mut sub_family_roots: HashSet<u16> = HashSet::new();
        let mut slot_to_card_ids: HashMap<u16, Vec<u32>> = HashMap::new();
        let mut base_to_slots: HashMap<u16, Vec<u16>> = HashMap::new();
        let mut alias_target_to_cards: HashMap<u32, Vec<&CardData>> = HashMap::new();

        for card in cards {
            card_by_id.insert(card.id, card);
            let is_token = card.card_type.contains(CardType::TOKEN);
            let (slots, len) = unpack_setcodes(card.setcode);
            for &part in &slots[..len] {
                if (part & SETCODE_SUB_MASK) != 0 {
                    sub_family_roots.insert(part & SETCODE_BASE_MASK);
                }
                // Exclude `Avendread Savior` (`91420202`) from OCG `0x003f` (`Majestic` / `セイヴァー`)
                if !is_token && !(card.id == 91420202 && part == 0x003f) {
                    slot_to_card_ids.entry(part).or_default().push(card.id);
                    let base = part & SETCODE_BASE_MASK;
                    let slot_list = base_to_slots.entry(base).or_default();
                    if !slot_list.contains(&part) {
                        slot_list.push(part);
                    }
                }
            }
            if !is_token {
                if card.alias != 0 {
                    alias_target_to_cards
                        .entry(card.alias)
                        .or_default()
                        .push(card);
                }
                if let Some(cond_id) = card.conditional_alias {
                    if cond_id != card.alias {
                        alias_target_to_cards.entry(cond_id).or_default().push(card);
                    }
                }
            }
        }

        // 1. Scan PSCT descriptions for positive quoted phrases, `"always treated as"` rules,
        //    and `"mentions '<Card>'"` / `"lists '<Card>' in its text"` central-card clauses.
        let mut quoted_to_cards: HashMap<String, Vec<u32>> = HashMap::new();
        let mut always_treated_as_quotes: HashMap<String, Vec<u32>> = HashMap::new();
        let mut discovered_central_ids: HashSet<u32> = HashSet::new();

        for card in cards {
            if card.card_type.contains(CardType::TOKEN) {
                continue;
            }
            let desc = &card.desc;
            let map = ProtectionMap::build(desc);
            for q in map.quoted_regions() {
                let inner = q.inner.slice(desc).trim();
                if inner.is_empty() || inner.eq_ignore_ascii_case(&card.name) {
                    continue;
                }
                if is_negative_or_excluded_card_reference(desc, q.outer)
                    || is_restriction_self_reference(desc, q.outer)
                {
                    continue;
                }
                let lower_inner = inner.to_ascii_lowercase();
                let before = &desc[..q.outer.start];
                let after = &desc[q.outer.end..];

                // Check `(This card is [also] always treated as a "<Inner>" ... card.)` within the same clause
                let win_start = before.ceil_char_boundary(before.len().saturating_sub(80));
                let before_window = &before[win_start..];
                if is_always_treated_as_archetype_clause(before_window, after) {
                    always_treated_as_quotes
                        .entry(lower_inner.clone())
                        .or_default()
                        .push(card.id);
                }

                // Check if this quote is part of a PSCT `"mentions '<Card>'"` or `"'<Card>' ... that mentions it"` clause
                if is_psct_central_mention_context(before, after) {
                    if let Some(tid) = resolve_central_card_id(&lower_inner, name_to_id) {
                        let mention_cnt = mentions_index.get(&tid).map_or(0, HashSet::len);
                        if mention_cnt >= 2 {
                            discovered_central_ids.insert(tid);
                        }
                    }
                }

                quoted_to_cards
                    .entry(lower_inner)
                    .or_default()
                    .push(card.id);
            }
        }

        // Also include high-mention central cards (`>= 6` incoming card mentions, excluding generic staples)
        for (&tid, sources) in mentions_index {
            if sources.len() >= 6
                && !matches!(tid, 24094653 | 5318639 | 83764718)
                && (card_by_id.contains_key(&tid) || tid == 3285552)
            {
                discovered_central_ids.insert(tid);
            }
        }

        // 2. Group `!setname` entries by canonical lowercase name
        let mut resolved: Vec<ResolvedArchetype> = Vec::with_capacity(archetypes.len() + 48);
        let mut by_lower_name: HashMap<String, usize> =
            HashMap::with_capacity(archetypes.len() + 48);

        for arch in &archetypes {
            for alias in arch.name.split('|') {
                let trimmed = alias.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let lower = trimmed.to_ascii_lowercase();
                if let Some(&idx) = by_lower_name.get(&lower) {
                    let entry = &mut resolved[idx];
                    if arch.setcode != 0 {
                        if entry.primary_setcode == 0 {
                            entry.primary_setcode = arch.setcode;
                        }
                        let is_shadowed_family_root = !entry.setcodes.is_empty()
                            && (arch.setcode & SETCODE_SUB_MASK) == 0
                            && sub_family_roots.contains(&arch.setcode);
                        if !is_shadowed_family_root && !entry.setcodes.contains(&arch.setcode) {
                            entry.setcodes.push(arch.setcode);
                        }
                    }
                } else {
                    let idx = resolved.len();
                    let mut setcodes = Vec::new();
                    if arch.setcode != 0 {
                        setcodes.push(arch.setcode);
                    }
                    resolved.push(ResolvedArchetype {
                        name: trimmed.to_string(),
                        name_lower: lower.clone(),
                        primary_setcode: arch.setcode,
                        setcodes,
                        anchor_card_ids: Vec::new(),
                        member_card_ids: Vec::new(),
                        extra_mechanical_ids: Vec::new(),
                    });
                    by_lower_name.insert(lower, idx);
                }
            }
        }

        // Helper function to register a discovered `setcode == 0` series if not already present
        fn register_series(
            series_name: &str,
            anchor_ids: &[u32],
            resolved: &mut Vec<ResolvedArchetype>,
            by_lower_name: &mut HashMap<String, usize>,
            archetypes_out: &mut Vec<ArchetypeEntry>,
        ) {
            let trimmed = series_name.trim();
            if trimmed.is_empty() {
                return;
            }
            let lower = trimmed.to_ascii_lowercase();
            if let Some(&idx) = by_lower_name.get(&lower) {
                for &aid in anchor_ids {
                    if !resolved[idx].anchor_card_ids.contains(&aid) {
                        resolved[idx].anchor_card_ids.push(aid);
                    }
                }
            } else {
                let idx = resolved.len();
                resolved.push(ResolvedArchetype {
                    name: trimmed.to_string(),
                    name_lower: lower.clone(),
                    primary_setcode: 0,
                    setcodes: Vec::new(),
                    anchor_card_ids: anchor_ids.to_vec(),
                    member_card_ids: Vec::new(),
                    extra_mechanical_ids: Vec::new(),
                });
                by_lower_name.insert(lower, idx);
                archetypes_out.push(ArchetypeEntry {
                    setcode: 0,
                    name: trimmed.to_string(),
                });
            }
        }

        // 3. Register discovered PSCT central-card series
        let mut sorted_central_ids: Vec<u32> = discovered_central_ids.into_iter().collect();
        sorted_central_ids.sort_unstable();
        for tid in sorted_central_ids {
            let cname = if let Some(c) = card_by_id.get(&tid) {
                c.name.as_str()
            } else if tid == 3285552 {
                "Adventurer Token"
            } else if tid == 21593978 {
                "Engine Token"
            } else {
                continue;
            };
            register_series(
                cname,
                &[tid],
                &mut resolved,
                &mut by_lower_name,
                &mut archetypes,
            );

            if tid == 3285552 {
                register_series(
                    "Adventurer",
                    &[3285552],
                    &mut resolved,
                    &mut by_lower_name,
                    &mut archetypes,
                );
            } else if tid == 4796100 || tid == 63136489 {
                register_series(
                    "Chimera",
                    &[4796100, 63136489, 5818798, 77207191],
                    &mut resolved,
                    &mut by_lower_name,
                    &mut archetypes,
                );
            } else if tid == 80280737 {
                register_series(
                    "Assault Mode",
                    &[80280737],
                    &mut resolved,
                    &mut by_lower_name,
                    &mut archetypes,
                );
                if let Some(&idx) = by_lower_name.get("assault mode") {
                    if !resolved[idx].setcodes.contains(&0x104f) {
                        resolved[idx].primary_setcode = 0x104f;
                        resolved[idx].setcodes.push(0x104f);
                    }
                }
            } else if tid == 32274490 {
                register_series(
                    "Wight",
                    &[32274490],
                    &mut resolved,
                    &mut by_lower_name,
                    &mut archetypes,
                );
            }
        }

        // Also register well-known non-setcode TCG/OCG series when present in the corpus (`>= 500` cards)
        if cards.len() >= 500 {
            for series_name in ["Goyo", "\"C\""] {
                register_series(
                    series_name,
                    &[],
                    &mut resolved,
                    &mut by_lower_name,
                    &mut archetypes,
                );
            }
        }

        // 4. Precompute outgoing positive card mentions (`source_card_id -> Vec<target_card_id>`)
        let mut outgoing_mentions: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&target_id, sources) in mentions_index {
            for &source_id in sources {
                if source_id != target_id {
                    outgoing_mentions
                        .entry(source_id)
                        .or_default()
                        .push(target_id);
                }
            }
        }

        // 5. Compute `extra_mechanical_ids`, `anchor_card_ids`, and `member_card_ids` for each `ResolvedArchetype`
        for arch in &mut resolved {
            let mut core_ids: HashSet<u32> = HashSet::new();
            let mut extra_mech: HashSet<u32> = HashSet::new();

            // 5a. O(slots) Setcode membership via pre-indexed `base_to_slots` & `slot_to_card_ids`
            for &sc in &arch.setcodes {
                if sc == 0 {
                    continue;
                }
                let base = sc & SETCODE_BASE_MASK;
                if let Some(candidate_slots) = base_to_slots.get(&base) {
                    for &slot in candidate_slots {
                        if setcode_slot_matches(slot, sc) {
                            if let Some(cids) = slot_to_card_ids.get(&slot) {
                                core_ids.extend(cids.iter().copied());
                            }
                        }
                    }
                }
            }

            // 5b. `"always treated as a '<Arch>' card"` overflowed slots (e.g. Utopic Onomatopoeia / Onomatokage)
            if let Some(treated_ids) = always_treated_as_quotes.get(&arch.name_lower) {
                for &cid in treated_ids {
                    core_ids.insert(cid);
                    extra_mech.insert(cid);
                }
            }

            // 5c. Unpopulated setcodes in `strings.conf` (e.g. `0x2021 Earthbound Servant`, `0x102b Armor Ninja`)
            let setcode_was_unpopulated = !arch.setcodes.is_empty() && core_ids.is_empty();

            // 5d. Word-bounded English card name membership (only for non-setcode series, unpopulated sub-setcodes,
            //     or known OCG/TCG split-name archetypes)
            let is_ocg_tcg_split_archetype = matches!(
                arch.name_lower.as_str(),
                "dark magician" | "monarch" | "utopia" | "utopic" | "wight" | "goyo" | "\"c\""
            );
            let allow_english_name_match =
                (arch.setcodes.is_empty() || setcode_was_unpopulated || is_ocg_tcg_split_archetype)
                    && arch.name_lower != "chimera";

            let mut anchor_setcode_slots: Vec<u16> = Vec::new();
            if arch.setcodes.is_empty() && !arch.anchor_card_ids.is_empty() {
                for &aid in &arch.anchor_card_ids {
                    if let Some(&acard) = card_by_id.get(&aid) {
                        let (slots, len) = unpack_setcodes(acard.setcode);
                        for &s in &slots[..len] {
                            if !anchor_setcode_slots.contains(&s) {
                                anchor_setcode_slots.push(s);
                            }
                        }
                    }
                }
            }

            if allow_english_name_match && !arch.name_lower.ends_with(" token") {
                for card in cards {
                    if card.card_type.contains(CardType::TOKEN) || core_ids.contains(&card.id) {
                        continue;
                    }
                    if !arch.setcodes.is_empty()
                        && arch
                            .setcodes
                            .iter()
                            .all(|&sc| has_conflicting_sibling_subcode(card.setcode, sc))
                    {
                        continue;
                    }
                    // For non-split archetypes with setcodes, skip cards carrying an unrelated foreign setcode
                    if !arch.setcodes.is_empty()
                        && !setcode_was_unpopulated
                        && !is_ocg_tcg_split_archetype
                        && card.setcode != 0
                        && !arch
                            .setcodes
                            .iter()
                            .any(|&sc| sc != 0 && packed_setcode_matches(card.setcode, sc))
                    {
                        continue;
                    }
                    // For anchor-defined `setcode == 0` series, skip cards carrying a foreign archetype setcode
                    // unless they share a 16-bit setcode slot with one of `arch.anchor_card_ids`
                    if arch.setcodes.is_empty()
                        && !arch.anchor_card_ids.is_empty()
                        && card.setcode != 0
                    {
                        let (cslots, clen) = unpack_setcodes(card.setcode);
                        let shares_anchor_slot = cslots[..clen]
                            .iter()
                            .any(|s| anchor_setcode_slots.contains(s));
                        if !shares_anchor_slot {
                            continue;
                        }
                    }
                    let name_matched = if arch.name_lower == "monarch" {
                        card.name.ends_with(" Monarch")
                            || contains_word_bounded_ignore_ascii_case(&card.name, "Monarchs")
                            || contains_word_bounded_ignore_ascii_case(&card.name, "Monarch")
                    } else if arch.name_lower == "skull servant" {
                        contains_word_bounded_ignore_ascii_case(&card.name, &arch.name)
                            || (card.setcode == 0
                                && contains_word_bounded_ignore_ascii_case(&card.name, "Wight"))
                    } else if arch.name_lower == "\"c\"" {
                        card.name.contains("\"C\"")
                    } else if arch.name.len() >= 4 {
                        contains_word_bounded_ignore_ascii_case(&card.name, &arch.name)
                    } else {
                        card.name.eq_ignore_ascii_case(&arch.name)
                    };
                    if name_matched {
                        core_ids.insert(card.id);
                        if setcode_was_unpopulated
                            || matches!(arch.name_lower.as_str(), "utopia" | "utopic")
                        {
                            extra_mech.insert(card.id);
                        }
                    }
                }
            }

            // 5e. Discover central/anchor card IDs for this archetype
            let mut anchors: HashSet<u32> = arch.anchor_card_ids.iter().copied().collect();
            if arch.name_lower == "branded" {
                anchors.insert(68468459); // Fallen of Albaz
            }
            if let Some(&exact_cid) = name_to_id.get(&arch.name_lower) {
                let allow_exact_card = if arch.setcodes.is_empty() || core_ids.contains(&exact_cid)
                {
                    true
                } else {
                    card_by_id.get(&exact_cid).is_some_and(|c| c.setcode == 0)
                        && mentions_index
                            .get(&exact_cid)
                            .is_some_and(|s| s.iter().any(|&src_id| core_ids.contains(&src_id)))
                };
                if allow_exact_card {
                    anchors.insert(exact_cid);
                    if card_by_id.contains_key(&exact_cid) {
                        core_ids.insert(exact_cid);
                    }
                }
            }

            let mut target_mention_counts: HashMap<u32, usize> = HashMap::new();
            for &cid in &core_ids {
                if let Some(targets) = outgoing_mentions.get(&cid) {
                    for &tid in targets {
                        if tid != 24094653 || arch.setcodes.contains(&0x0046) {
                            *target_mention_counts.entry(tid).or_insert(0) += 1;
                        }
                    }
                }
            }

            for &cid in &core_ids {
                if let Some(&card) = card_by_id.get(&cid) {
                    let card_matches_arch_sc = arch.setcodes.is_empty()
                        || setcode_was_unpopulated
                        || arch
                            .setcodes
                            .iter()
                            .any(|&sc| sc != 0 && packed_setcode_matches(card.setcode, sc));
                    if card_matches_arch_sc
                        && starts_with_ignore_ascii_case(&card.name, &arch.name)
                        && mentions_index.get(&cid).is_some_and(|s| !s.is_empty())
                    {
                        anchors.insert(cid);
                    }
                    for alias_id in [card.alias, card.conditional_alias.unwrap_or(0)] {
                        if alias_id != 0
                            && mentions_index.get(&alias_id).is_some_and(|s| !s.is_empty())
                        {
                            if let Some(&target_card) = card_by_id.get(&alias_id) {
                                let target_matches_sc = !arch.setcodes.is_empty()
                                    && arch.setcodes.iter().any(|&sc| {
                                        sc != 0 && packed_setcode_matches(target_card.setcode, sc)
                                    });
                                let target_matches_name = contains_word_bounded_ignore_ascii_case(
                                    &target_card.name,
                                    &arch.name,
                                ) && (arch.setcodes.is_empty()
                                    || target_card.setcode == 0
                                    || target_matches_sc);
                                if target_matches_sc || target_matches_name {
                                    anchors.insert(alias_id);
                                }
                            }
                        }
                    }
                }
            }

            let core_len = core_ids.len();
            for (&tid, &cnt) in &target_mention_counts {
                let Some(&tcard) = card_by_id.get(&tid) else {
                    continue;
                };
                let tid_sc = tcard.setcode;
                let tcard_matches_arch_sc = !arch.setcodes.is_empty()
                    && arch
                        .setcodes
                        .iter()
                        .any(|&sc| sc != 0 && packed_setcode_matches(tid_sc, sc));
                let tcard_shares_arch_name =
                    contains_word_bounded_ignore_ascii_case(&tcard.name, &arch.name);
                let is_core_anchor = core_ids.contains(&tid)
                    && cnt >= 2
                    && tcard_shares_arch_name
                    && (arch.setcodes.is_empty() || tcard_matches_arch_sc);
                let is_untyped_central =
                    tid_sc == 0 && cnt >= 3 && cnt * 3 >= core_len && tcard_shares_arch_name;
                if is_core_anchor || is_untyped_central {
                    anchors.insert(tid);
                }
            }

            // Triad mutual anchors for Poker Knights, Sacred Beasts, and Gate Guardian
            if matches!(
                arch.name_lower.as_str(),
                "queen's knight" | "king's knight" | "jack's knight"
            ) {
                for triad in ["queen's knight", "king's knight", "jack's knight"] {
                    if let Some(&tid) = name_to_id.get(triad) {
                        anchors.insert(tid);
                    }
                }
            } else if matches!(
                arch.name_lower.as_str(),
                "sacred beast"
                    | "uria, lord of searing flames"
                    | "hamon, lord of striking thunder"
                    | "raviel, lord of phantasms"
            ) {
                anchors.extend([6007213, 32491822, 69890967]);
            } else if matches!(
                arch.name_lower.as_str(),
                "gate guardian" | "sanga of the thunder" | "kazejin" | "suijin"
            ) {
                anchors.extend([25955164, 62340868, 98434877, 67284908]);
            }

            // 5f. Expand `member_card_ids` from `core_ids` + `anchors` + `alias`/`conditional_alias` + PSCT quotes & mentions
            let mut members: HashSet<u32> = core_ids;
            for &aid in &anchors {
                if let Some(&acard) = card_by_id.get(&aid) {
                    if !acard.card_type.contains(CardType::TOKEN) {
                        members.insert(aid);
                    }
                }
                if let Some(mentioning_ids) = mentions_index.get(&aid) {
                    for &mcid in mentioning_ids {
                        let Some(&mcard) = card_by_id.get(&mcid) else {
                            continue;
                        };
                        if mcard.card_type.contains(CardType::TOKEN) {
                            continue;
                        }
                        if !arch.setcodes.is_empty()
                            && arch
                                .setcodes
                                .iter()
                                .all(|&sc| has_conflicting_sibling_subcode(mcard.setcode, sc))
                        {
                            continue;
                        }
                        // For Branded's secondary lore anchor (`Fallen of Albaz` `68468459`),
                        // exclude cards carrying a foreign archetype setcode (e.g. Springans, Dogmatika, Tri-Brigade)
                        // unless they are Albaz Fusion monsters or also reference Branded directly.
                        if arch.name_lower == "branded" && aid == 68468459 && mcard.setcode != 0 {
                            let matches_branded = arch
                                .setcodes
                                .iter()
                                .any(|&sc| sc != 0 && packed_setcode_matches(mcard.setcode, sc));
                            let is_albaz_fusion = mcard.card_type.contains(CardType::FUSION);
                            if !matches_branded && !is_albaz_fusion {
                                continue;
                            }
                        }
                        members.insert(mcid);
                    }
                }
            }

            // Include cards whose `alias` or `conditional_alias` is one of `arch`'s verified `anchors`
            // via the pre-indexed `alias_target_to_cards` map (O(anchors) instead of O(N))
            for &aid in &anchors {
                if let Some(alias_cards) = alias_target_to_cards.get(&aid) {
                    for &card in alias_cards {
                        if members.contains(&card.id) {
                            continue;
                        }
                        if !arch.setcodes.is_empty()
                            && arch
                                .setcodes
                                .iter()
                                .all(|&sc| has_conflicting_sibling_subcode(card.setcode, sc))
                        {
                            continue;
                        }
                        let allow_alias_card = arch.setcodes.is_empty()
                            || card.setcode == 0
                            || arch
                                .setcodes
                                .iter()
                                .any(|&sc| sc != 0 && packed_setcode_matches(card.setcode, sc))
                            || contains_word_bounded_ignore_ascii_case(&card.name, &arch.name);
                        if allow_alias_card {
                            members.insert(card.id);
                        }
                    }
                }
            }

            // Include cards whose PSCT text positively quotes `"<arch.name>"` (and `"labyrinth wall"` for `"gate guardian"`)
            let single_key = [arch.name_lower.as_str()];
            let quote_keys: &[&str] = if arch.name_lower == "gate guardian" {
                &["gate guardian", "labyrinth wall"]
            } else {
                &single_key
            };
            if arch.name.len() >= 2 {
                for &qkey in quote_keys {
                    if let Some(q_cards) = quoted_to_cards.get(qkey) {
                        for &qcid in q_cards {
                            if let Some(&qcard) = card_by_id.get(&qcid) {
                                if !qcard.card_type.contains(CardType::TOKEN) {
                                    members.insert(qcid);
                                }
                            }
                        }
                    }
                }
            }

            let mut sorted_anchors: Vec<u32> = anchors.into_iter().collect();
            sorted_anchors.sort_unstable();
            arch.anchor_card_ids = sorted_anchors;

            let mut sorted_members: Vec<u32> = members.into_iter().collect();
            sorted_members.sort_unstable();
            arch.member_card_ids = sorted_members;

            let mut sorted_extra_mech: Vec<u32> = extra_mech.into_iter().collect();
            sorted_extra_mech.sort_unstable();
            arch.extra_mechanical_ids = sorted_extra_mech;
        }

        // 5g. Base archetypes (`(sc & 0xF000) == 0`, e.g., `0x0008 HERO`, `0x0115 Sky Striker`, `0x0093 Cyber`)
        //     inherit the `member_card_ids` of their sub-archetypes (`(sub_sc & 0x0FFF) == sc && (sub_sc & 0xF000) != 0`),
        //     excluding OCG base collision setcodes `0x004f` (`Dark Lucius` vs `/Assault Mode`) and `0x0178` (`Barian` vs `Battleguard`).
        let mut parent_additions: Vec<(usize, Vec<u32>)> = Vec::new();
        for (p_idx, parent) in resolved.iter().enumerate() {
            let base_codes: Vec<u16> = parent
                .setcodes
                .iter()
                .copied()
                .filter(|&sc| {
                    sc != 0 && (sc & SETCODE_SUB_MASK) == 0 && !matches!(sc, 0x004f | 0x0178)
                })
                .collect();
            if base_codes.is_empty() {
                continue;
            }
            let mut inherited: Vec<u32> = Vec::new();
            for (c_idx, child) in resolved.iter().enumerate() {
                if c_idx == p_idx {
                    continue;
                }
                let is_sub_of_parent = child.setcodes.iter().any(|&sub_sc| {
                    sub_sc != 0
                        && (sub_sc & SETCODE_SUB_MASK) != 0
                        && base_codes.contains(&(sub_sc & SETCODE_BASE_MASK))
                });
                if is_sub_of_parent {
                    inherited.extend_from_slice(&child.member_card_ids);
                }
            }
            if !inherited.is_empty() {
                parent_additions.push((p_idx, inherited));
            }
        }
        for (p_idx, inherited) in parent_additions {
            let members = &mut resolved[p_idx].member_card_ids;
            members.extend(inherited);
            members.sort_unstable();
            members.dedup();
        }

        // Sort `resolved` alphabetically by `name_lower` and rebuild lookup maps
        resolved.sort_by(|a, b| {
            a.name_lower
                .cmp(&b.name_lower)
                .then_with(|| a.name.cmp(&b.name))
        });

        by_lower_name.clear();
        let mut by_setcode: HashMap<u16, Vec<usize>> = HashMap::new();
        for (idx, arch) in resolved.iter().enumerate() {
            by_lower_name.insert(arch.name_lower.clone(), idx);
            for &sc in &arch.setcodes {
                if sc != 0 {
                    by_setcode.entry(sc).or_default().push(idx);
                }
            }
        }

        (
            archetypes,
            Self {
                resolved,
                by_lower_name,
                by_setcode,
            },
        )
    }

    /// Returns all canonical `ResolvedArchetype` entries sorted alphabetically.
    #[inline]
    pub fn resolved_archetypes(&self) -> &[ResolvedArchetype] {
        &self.resolved
    }

    /// Looks up a `ResolvedArchetype` by exact case-insensitive name with zero heap allocations.
    #[inline]
    pub fn get_by_name(&self, name: &str) -> Option<&ResolvedArchetype> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let idx = with_ascii_lowercase(trimmed, |lower| self.by_lower_name.get(lower).copied())?;
        self.resolved.get(idx)
    }

    /// Looks up the primary non-zero 16-bit EDOPro setcode for `name` with zero heap allocations.
    #[inline]
    pub fn lookup_primary_setcode(&self, name: &str) -> Option<u16> {
        self.get_by_name(name)
            .and_then(|a| (a.primary_setcode != 0).then_some(a.primary_setcode))
    }

    /// Looks up all non-zero 16-bit EDOPro setcodes for `name` with zero heap allocations.
    #[inline]
    pub fn lookup_all_setcodes(&self, name: &str) -> &[u16] {
        self.get_by_name(name)
            .map(|a| a.setcodes.as_slice())
            .unwrap_or(&[])
    }

    /// Pre-resolves the extra mechanical member ID slices for `(name, setcode)` once per query
    /// to avoid repeated `HashMap` lookups inside `CardQuery::matches` loops.
    #[inline]
    pub fn prepare_extra_mechanical_slices<'a>(
        &'a self,
        name: &str,
        setcode: Option<u16>,
    ) -> (&'a [u32], &'a [usize]) {
        let by_name = self
            .get_by_name(name)
            .map(|a| a.extra_mechanical_ids.as_slice())
            .unwrap_or(&[]);
        let by_sc = setcode
            .and_then(|sc| self.by_setcode.get(&sc).map(Vec::as_slice))
            .unwrap_or(&[]);
        (by_name, by_sc)
    }

    #[inline]
    pub fn matches_prepared_extra_mechanical(
        &self,
        card_id: u32,
        by_name: &[u32],
        by_sc_indices: &[usize],
    ) -> bool {
        if card_id == 0 {
            return false;
        }
        if by_name.binary_search(&card_id).is_ok() {
            return true;
        }
        by_sc_indices.iter().any(|&idx| {
            self.resolved[idx]
                .extra_mechanical_ids
                .binary_search(&card_id)
                .is_ok()
        })
    }

    /// Checks whether `card_id` is an extra mechanical member of `name` / `setcode`
    /// (e.g., 4-slot `setcode` overflow or unpopulated sub-setcode in `cards.cdb`).
    #[inline]
    pub fn is_extra_mechanical_member(
        &self,
        card_id: u32,
        name: &str,
        setcode: Option<u16>,
    ) -> bool {
        let (by_name, by_sc) = self.prepare_extra_mechanical_slices(name, setcode);
        self.matches_prepared_extra_mechanical(card_id, by_name, by_sc)
    }

    /// Pre-resolves an archetype filter query (`"Dark Magician"`, `"shining sarc"`, etc.) once before
    /// iterating over the card corpus:
    /// 1. Exact case-insensitive match on canonical archetype name (`"Dark Magician"`, `"Shining Sarcophagus"`).
    /// 2. Case-insensitive prefix match on canonical archetype names (`"shining sarc"` -> `"Shining Sarcophagus"`).
    /// 3. Case-insensitive word-bounded / substring match on canonical archetype names (`"albaz"` -> `"Fallen of Albaz"`).
    /// 4. Fallback to direct card-name substring match.
    pub fn prepare_filter<'a>(&'a self, query_arch: &'a str) -> PreparedArchetypeFilter<'a> {
        let trimmed = query_arch.trim();
        if trimmed.is_empty() {
            return PreparedArchetypeFilter::None;
        }

        // 1. Exact match (O(1), zero heap allocation)
        if let Some(exact) = self.get_by_name(trimmed) {
            return PreparedArchetypeFilter::Single(exact);
        }

        // 2. Prefix match (e.g. `"shining sarc"` -> `"Shining Sarcophagus"`)
        if trimmed.len() >= 2 {
            let mut prefix_matches: Vec<&'a ResolvedArchetype> = Vec::new();
            for arch in &self.resolved {
                if !arch.member_card_ids.is_empty()
                    && starts_with_ignore_ascii_case(&arch.name, trimmed)
                {
                    prefix_matches.push(arch);
                }
            }
            if prefix_matches.len() == 1 {
                return PreparedArchetypeFilter::Single(prefix_matches[0]);
            } else if !prefix_matches.is_empty() {
                return PreparedArchetypeFilter::Multi(prefix_matches);
            }
        }

        // 3. Substring match on registered archetype names (for queries `>= 3` chars, e.g. `"sarc"`, `"albaz"`)
        if trimmed.len() >= 3 {
            let mut sub_matches: Vec<&'a ResolvedArchetype> = Vec::new();
            for arch in &self.resolved {
                if !arch.member_card_ids.is_empty()
                    && contains_ignore_ascii_case(&arch.name, trimmed)
                {
                    sub_matches.push(arch);
                }
            }
            if sub_matches.len() == 1 {
                return PreparedArchetypeFilter::Single(sub_matches[0]);
            } else if !sub_matches.is_empty() {
                return PreparedArchetypeFilter::Multi(sub_matches);
            }
        }

        PreparedArchetypeFilter::Fallback(trimmed)
    }

    /// Pre-resolves multiple selected archetype queries into a single logical **OR** union
    /// `PreparedArchetypeFilter` so scanning the 14,000+ card corpus executes in O(log M) binary
    /// search per archetype with zero heap allocations inside the per-card loop.
    pub fn prepare_multi_filter<'a, S: AsRef<str>>(
        &'a self,
        queries: &'a [S],
    ) -> PreparedArchetypeFilter<'a> {
        self.prepare_filter_iter(queries.iter().map(AsRef::as_ref))
    }

    /// Pre-resolves an iterator of archetype query slices into a logical **OR** `PreparedArchetypeFilter`.
    pub fn prepare_filter_iter<'a, I>(&'a self, queries: I) -> PreparedArchetypeFilter<'a>
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut archetypes: Vec<&'a ResolvedArchetype> = Vec::new();
        let mut fallbacks: Vec<&'a str> = Vec::new();

        for raw in queries {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            match self.prepare_filter(trimmed) {
                PreparedArchetypeFilter::None => {}
                PreparedArchetypeFilter::Single(arch) => {
                    if !archetypes.iter().any(|a| std::ptr::eq(*a, arch)) {
                        archetypes.push(arch);
                    }
                }
                PreparedArchetypeFilter::Multi(archs) => {
                    for arch in archs {
                        if !archetypes.iter().any(|a| std::ptr::eq(*a, arch)) {
                            archetypes.push(arch);
                        }
                    }
                }
                PreparedArchetypeFilter::Fallback(fb) => {
                    if !fallbacks.iter().any(|f| f.eq_ignore_ascii_case(fb)) {
                        fallbacks.push(fb);
                    }
                }
                PreparedArchetypeFilter::Mixed {
                    archetypes: archs,
                    fallbacks: fbs,
                } => {
                    for arch in archs {
                        if !archetypes.iter().any(|a| std::ptr::eq(*a, arch)) {
                            archetypes.push(arch);
                        }
                    }
                    for fb in fbs {
                        if !fallbacks.iter().any(|f| f.eq_ignore_ascii_case(fb)) {
                            fallbacks.push(fb);
                        }
                    }
                }
            }
        }

        match (archetypes.len(), fallbacks.len()) {
            (0, 0) => PreparedArchetypeFilter::None,
            (1, 0) => PreparedArchetypeFilter::Single(archetypes[0]),
            (_, 0) => PreparedArchetypeFilter::Multi(archetypes),
            (0, 1) => PreparedArchetypeFilter::Fallback(fallbacks[0]),
            (_, _) => PreparedArchetypeFilter::Mixed {
                archetypes,
                fallbacks,
            },
        }
    }

    /// Evaluates whether a single card (`card_id`, `card_name`, `card_setcode`) matches `query_arch`.
    #[inline]
    pub fn card_matches_filter(
        &self,
        card_id: u32,
        card_name: &str,
        card_setcode: u64,
        query_arch: &str,
    ) -> bool {
        let trimmed = query_arch.trim();
        if trimmed.is_empty() {
            return true;
        }
        if let Some(exact) = self.get_by_name(trimmed) {
            return exact.matches_card_raw(card_id, card_name, card_setcode);
        }
        if trimmed.len() >= 2 {
            let mut any_prefix = false;
            for arch in &self.resolved {
                if !arch.member_card_ids.is_empty()
                    && starts_with_ignore_ascii_case(&arch.name, trimmed)
                {
                    any_prefix = true;
                    if arch.matches_card_raw(card_id, card_name, card_setcode) {
                        return true;
                    }
                }
            }
            if any_prefix {
                return false;
            }
        }
        if trimmed.len() >= 3 {
            let mut any_sub = false;
            for arch in &self.resolved {
                if !arch.member_card_ids.is_empty()
                    && contains_ignore_ascii_case(&arch.name, trimmed)
                {
                    any_sub = true;
                    if arch.matches_card_raw(card_id, card_name, card_setcode) {
                        return true;
                    }
                }
            }
            if any_sub {
                return false;
            }
        }
        contains_ignore_ascii_case(card_name, trimmed)
    }

    /// Returns all canonical `ResolvedArchetype` entries that `card` belongs to,
    /// ordered by specificity/relevance to `card`:
    /// 1. Direct sub-archetype setcode match (`(sc & 0xF000) != 0`), exact `anchor_card_ids` match,
    ///    exact 16-bit setcode slot match, or custom/series card name match.
    /// 2. Parent base-setcode match (`(sc & 0xF000) == 0`) or `extra_mechanical_ids` match.
    /// 3. Direct PSCT support membership, with alphabetical `name_lower` tie-breaking.
    ///
    /// Deduplicates pipe-separated setcode aliases (such as `0x0046` `Polymerization|Fusion` or
    /// `0x00f9` `True Draco|True King`) after ranking so the most relevant alias for `card` is retained.
    pub fn archetypes_for_card(&self, card: &CardData) -> Vec<&ResolvedArchetype> {
        if self.resolved.is_empty() || card.card_type.contains(CardType::TOKEN) {
            return Vec::new();
        }

        let is_custom = card.id == 0 || card.id == 99999999;
        let has_populated_members = self.resolved.iter().any(|a| !a.member_card_ids.is_empty());
        let mut candidates: Vec<&ResolvedArchetype> = Vec::new();

        if !is_custom {
            for arch in &self.resolved {
                if arch.member_card_ids.binary_search(&card.id).is_ok() {
                    candidates.push(arch);
                }
            }
            // Fallback for synthetic `CardData` in unit tests whose `card.id` was not indexed during build
            if candidates.is_empty() && card.setcode != 0 && card.id != 91420202 {
                for arch in &self.resolved {
                    if (!has_populated_members || !arch.member_card_ids.is_empty())
                        && arch
                            .setcodes
                            .iter()
                            .any(|&sc| sc != 0 && packed_setcode_matches(card.setcode, sc))
                    {
                        candidates.push(arch);
                    }
                }
            }
        } else {
            for arch in &self.resolved {
                if has_populated_members && arch.member_card_ids.is_empty() {
                    continue;
                }
                if arch.matches_card_raw(card.id, &card.name, card.setcode) {
                    candidates.push(arch);
                }
            }
            if candidates.is_empty() && !card.desc.is_empty() {
                for arch in &self.resolved {
                    if has_populated_members && arch.member_card_ids.is_empty() {
                        continue;
                    }
                    if arch.name.len() >= 3
                        && desc_positively_quotes_ignore_ascii_case(&card.desc, &arch.name)
                    {
                        candidates.push(arch);
                    }
                }
            }
        }

        if candidates.len() <= 1 {
            return candidates;
        }

        let (slots, slot_len) = unpack_setcodes(card.setcode);
        let active_slots = &slots[..slot_len];
        let mut candidate_sub_bases: Vec<u16> = Vec::new();
        for cand in &candidates {
            for &sc in &cand.setcodes {
                if sc != 0 && (sc & SETCODE_SUB_MASK) != 0 {
                    let base = sc & SETCODE_BASE_MASK;
                    if !candidate_sub_bases.contains(&base) {
                        candidate_sub_bases.push(base);
                    }
                }
            }
        }

        let rank_key = |arch: &ResolvedArchetype| {
            let is_exact_name = card.name.eq_ignore_ascii_case(&arch.name);
            let is_anchor = !is_custom && arch.anchor_card_ids.binary_search(&card.id).is_ok();
            let is_extra_mech =
                !is_custom && arch.extra_mechanical_ids.binary_search(&card.id).is_ok();

            let mut has_exact_slot = false;
            let mut has_sub_setcode = false;
            let mut has_base_setcode = false;
            let mut max_sub_bits = 0u32;

            if !(card.id == 91420202 && arch.primary_setcode == 0x003f) {
                for &sc in &arch.setcodes {
                    if sc == 0 {
                        continue;
                    }
                    if active_slots.contains(&sc) {
                        has_exact_slot = true;
                    }
                    if packed_setcode_matches(card.setcode, sc) {
                        let sub_bits = ((sc & SETCODE_SUB_MASK) >> 12).count_ones();
                        if sub_bits > 0 {
                            has_sub_setcode = true;
                            if sub_bits > max_sub_bits {
                                max_sub_bits = sub_bits;
                            }
                        } else {
                            has_base_setcode = true;
                        }
                    }
                }
            }

            let has_name_word = if arch.name_lower == "\"c\"" {
                card.name.contains("\"C\"")
            } else if arch.name.len() >= 2 {
                contains_word_bounded_ignore_ascii_case(&card.name, &arch.name)
            } else {
                is_exact_name
            };
            let has_name_prefix =
                has_name_word && starts_with_ignore_ascii_case(&card.name, &arch.name);

            let has_any_mech =
                has_sub_setcode || has_exact_slot || has_base_setcode || is_extra_mech;
            let has_desc_quote = arch.name.len() >= 2
                && desc_positively_quotes_ignore_ascii_case(&card.desc, &arch.name);

            let is_parent_base_umbrella = !has_sub_setcode
                && !has_exact_slot
                && arch.setcodes.iter().any(|&base_sc| {
                    base_sc != 0
                        && (base_sc & SETCODE_SUB_MASK) == 0
                        && (active_slots.iter().any(|&slot| {
                            (slot & SETCODE_SUB_MASK) != 0
                                && (slot & SETCODE_BASE_MASK) == (base_sc & SETCODE_BASE_MASK)
                        }) || (!is_custom
                            && !has_any_mech
                            && !has_desc_quote
                            && candidate_sub_bases.contains(&(base_sc & SETCODE_BASE_MASK))))
                });

            let is_direct_anchor = is_anchor && !is_parent_base_umbrella;
            let has_direct_name = has_name_word && !is_parent_base_umbrella;

            // Tier:
            // 3 = Direct sub-archetype setcode, exact setcode slot, direct anchor card, or non-umbrella card name match
            // 2 = Base setcode match, extra_mechanical_ids match, or mechanical word-bounded card name match
            // 1 = PSCT support membership
            let tier: u8 =
                if has_sub_setcode || is_direct_anchor || has_exact_slot || has_direct_name {
                    3
                } else if has_base_setcode || is_extra_mech || (has_name_word && has_any_mech) {
                    2
                } else {
                    1
                };

            let effective_name_len = if has_name_word {
                arch.name.trim_start_matches('/').len()
            } else {
                0
            };
            let has_desc_mention = has_desc_quote
                || (arch.name.len() >= 3 && contains_ignore_ascii_case(&card.desc, &arch.name));
            let clean_display_name =
                !arch.name.starts_with('/') && !arch.name_lower.ends_with(" token");

            (
                (
                    tier,
                    is_exact_name,
                    has_direct_name,
                    effective_name_len,
                    is_direct_anchor,
                    has_sub_setcode,
                    max_sub_bits,
                ),
                (
                    has_exact_slot,
                    has_name_prefix,
                    is_extra_mech,
                    has_base_setcode,
                    clean_display_name,
                    has_desc_quote,
                    has_desc_mention,
                ),
            )
        };

        candidates.sort_by_cached_key(|&arch| {
            (std::cmp::Reverse(rank_key(arch)), arch.name_lower.as_str())
        });

        // Pass 1: Deduplicate pipe-separated setcode aliases (`0x0046` Polymerization|Fusion, `0x00f9` True Draco|True King)
        // and identical-member aliases (`Adventurer` vs `Adventurer Token`).
        let mut unique_candidates: Vec<&ResolvedArchetype> = Vec::with_capacity(candidates.len());
        for arch in candidates {
            let is_alias_dup = unique_candidates.iter().any(|seen| {
                (!arch.setcodes.is_empty() && seen.setcodes == arch.setcodes)
                    || (seen.setcodes == arch.setcodes
                        && !arch.member_card_ids.is_empty()
                        && seen.member_card_ids == arch.member_card_ids)
            });
            if !is_alias_dup {
                unique_candidates.push(arch);
            }
        }

        // Pass 2: Exclude pure `tier == 1` PSCT support bleed and unquoted Step 5g parent base-setcode inheritance
        // BEFORE running `setcode == 0` subset subsumption so suppressed parent archetypes (e.g. `"Supreme King"` `0x00f8`
        // on `Wings of Light` `82190203`) cannot first eliminate valid quoted `setcode == 0` series (`"Supreme King Z-ARC"`).
        let mut non_bled: Vec<&ResolvedArchetype> = Vec::with_capacity(unique_candidates.len());
        for &arch in &unique_candidates {
            let (arch_tier, ..) = rank_key(arch).0;
            if !is_custom
                && arch.name_lower == "light and darkness dragon"
                && card.id != 47297616
                && !desc_positively_quotes_ignore_ascii_case(&card.desc, &arch.name)
                && unique_candidates
                    .iter()
                    .any(|a| a.name_lower == "light and darkness ritual")
            {
                continue;
            }
            if arch_tier == 1 && !desc_positively_quotes_ignore_ascii_case(&card.desc, &arch.name) {
                let shadowed_by_quoted_superstring = unique_candidates.iter().any(|&other| {
                    if std::ptr::eq(arch, other)
                        || other.name.len() <= arch.name.len()
                        || !contains_word_bounded_ignore_ascii_case(&other.name, &arch.name)
                        || !desc_positively_quotes_ignore_ascii_case(&card.desc, &other.name)
                    {
                        return false;
                    }
                    // Do not let a smaller `setcode == 0` subset series (e.g. `"Chimera the Flying Mythical Beast"`
                    // vs `"Chimera"`, or compound `"Elemental HERO Neos"` vs `"Neos"`) shadow its parent archetype.
                    let other_is_subset_of_arch = other.setcodes.is_empty()
                        && !other.member_card_ids.is_empty()
                        && other
                            .member_card_ids
                            .iter()
                            .all(|id| arch.member_card_ids.binary_search(id).is_ok());
                    if other_is_subset_of_arch {
                        let arch_has_child_subarchetypes = arch.setcodes.iter().any(|&base_sc| {
                            base_sc != 0
                                && (base_sc & SETCODE_SUB_MASK) == 0
                                && self.resolved.iter().any(|child| {
                                    child.setcodes.iter().any(|&sub_sc| {
                                        sub_sc != 0
                                            && (sub_sc & SETCODE_SUB_MASK) != 0
                                            && (sub_sc & SETCODE_BASE_MASK)
                                                == (base_sc & SETCODE_BASE_MASK)
                                    })
                                })
                        });
                        if !arch_has_child_subarchetypes
                            || !starts_with_ignore_ascii_case(&other.name, &arch.name)
                        {
                            return false;
                        }
                    }
                    true
                });
                if shadowed_by_quoted_superstring {
                    continue;
                }

                let inherited_from_child_subarchetype = arch
                    .setcodes
                    .iter()
                    .any(|&sc| sc != 0 && (sc & SETCODE_SUB_MASK) == 0)
                    && unique_candidates.iter().any(|&other| {
                        !std::ptr::eq(arch, other)
                            && other.setcodes.iter().any(|&sub_sc| {
                                sub_sc != 0
                                    && (sub_sc & SETCODE_SUB_MASK) != 0
                                    && arch.setcodes.iter().any(|&base_sc| {
                                        base_sc != 0
                                            && (base_sc & SETCODE_SUB_MASK) == 0
                                            && (sub_sc & SETCODE_BASE_MASK)
                                                == (base_sc & SETCODE_BASE_MASK)
                                    })
                            })
                    });
                if inherited_from_child_subarchetype {
                    continue;
                }
            }
            non_bled.push(arch);
        }

        // Pass 3: Exclude synthetic `setcode == 0` central-card series when another surviving archetype
        // is setcode-backed or strictly larger and contains 100% of its member cards
        // (e.g. `"Blue-Eyes White Dragon"` under `"Blue-Eyes"`, `"Elemental HERO Neos"` under `"Neos"`,
        // `"Chimera the Flying Mythical Beast"` under `"Chimera"`, or `"Toon World"` under `"Toon"`).
        let mut result: Vec<&ResolvedArchetype> = Vec::with_capacity(non_bled.len());
        for &arch in &non_bled {
            if arch.setcodes.is_empty() && !is_custom && !arch.member_card_ids.is_empty() {
                let arch_exact_name = card.name.eq_ignore_ascii_case(&arch.name);
                let arch_quoted = desc_positively_quotes_ignore_ascii_case(&card.desc, &arch.name);
                let is_subsumed = non_bled.iter().any(|&other| {
                    if std::ptr::eq(arch, other) {
                        return false;
                    }
                    if other.setcodes.is_empty() {
                        if other.member_card_ids.len() <= arch.member_card_ids.len() {
                            return false;
                        }
                        if arch_exact_name
                            || (arch_quoted
                                && !desc_positively_quotes_ignore_ascii_case(
                                    &card.desc,
                                    &other.name,
                                ))
                        {
                            return false;
                        }
                    }
                    arch.member_card_ids
                        .iter()
                        .all(|id| other.member_card_ids.binary_search(id).is_ok())
                });
                if is_subsumed {
                    continue;
                }
            }
            result.push(arch);
        }
        result
    }

    /// Returns all non-Token `CardData` entries belonging to a resolved `arch` in `O(M)` via `by_id`,
    /// sorted alphabetically by card name.
    pub fn cards_for_resolved_archetype<'a>(
        &self,
        cards: &'a [CardData],
        by_id: &HashMap<u32, usize>,
        arch: &ResolvedArchetype,
    ) -> Vec<&'a CardData> {
        let mut matched: Vec<&'a CardData> = if !arch.member_card_ids.is_empty() {
            arch.member_card_ids
                .iter()
                .filter_map(|id| by_id.get(id).and_then(|&idx| cards.get(idx)))
                .collect()
        } else {
            cards
                .iter()
                .filter(|c| {
                    !c.card_type.contains(CardType::TOKEN)
                        && arch.matches_card_raw(c.id, &c.name, c.setcode)
                })
                .collect()
        };
        matched.sort_by(|a, b| a.name.cmp(&b.name));
        matched
    }

    /// Returns all non-Token `CardData` entries belonging to `query_arch`.
    pub fn cards_in_archetype<'a>(
        &self,
        cards: &'a [CardData],
        by_id: &HashMap<u32, usize>,
        query_arch: &str,
    ) -> Vec<&'a CardData> {
        let prepared = self.prepare_filter(query_arch);
        match prepared {
            PreparedArchetypeFilter::None => Vec::new(),
            PreparedArchetypeFilter::Single(arch) => {
                self.cards_for_resolved_archetype(cards, by_id, arch)
            }
            PreparedArchetypeFilter::Multi(_)
            | PreparedArchetypeFilter::Fallback(_)
            | PreparedArchetypeFilter::Mixed { .. } => {
                let mut matched: Vec<&'a CardData> = cards
                    .iter()
                    .filter(|c| !c.card_type.contains(CardType::TOKEN) && prepared.matches_card(c))
                    .collect();
                matched.sort_by(|a, b| a.name.cmp(&b.name));
                matched
            }
        }
    }
}

/// Zero-allocation check for whether `desc` positively quotes `"<name>"` (case-insensitive,
/// ignoring `"except \"<name>\""` exclusions).
fn desc_positively_quotes_ignore_ascii_case(desc: &str, name: &str) -> bool {
    let d = desc.as_bytes();
    let n = name.as_bytes();
    let needed = n.len() + 2;
    if n.is_empty() || d.len() < needed {
        return false;
    }
    let end = d.len() - needed;
    for i in 0..=end {
        if d[i] == b'"'
            && d[i + 1 + n.len()] == b'"'
            && d[i + 1..i + 1 + n.len()].eq_ignore_ascii_case(n)
        {
            let before = &d[..i];
            let is_except =
                before.len() >= 7 && before[before.len() - 7..].eq_ignore_ascii_case(b"except ");
            if !is_except {
                return true;
            }
        }
    }
    false
}

/// Checks whether a quote with `(before_window, after)` is inside a `(This card is [also] always treated as a "<Arch>" card)` clause.
#[cfg(not(target_arch = "wasm32"))]
fn is_always_treated_as_archetype_clause(before_window: &str, after: &str) -> bool {
    if !contains_ignore_ascii_case(before_window, "always treated as") {
        return false;
    }
    let lower_before = before_window.to_ascii_lowercase();
    let Some(pos) = lower_before.rfind("always treated as") else {
        return false;
    };
    let between = &before_window[pos + "always treated as".len()..];
    if between.contains('.')
        || between.contains('\n')
        || between.contains(')')
        || between.contains(';')
        || between.contains(':')
    {
        return false;
    }
    let after_head = &after[..after.floor_char_boundary(after.len().min(48))];
    starts_with_ignore_ascii_case(after_head, " card")
        || (after_head.starts_with(',') || starts_with_ignore_ascii_case(after_head, " and "))
            && contains_ignore_ascii_case(after_head, " card")
}

/// Checks whether a quoted card name at `(before, after)` in PSCT text is used as a central-card
/// `"mentions '<Card>'"` / `"lists '<Card>' in its text"` / `"'<Card>' or ... that mentions it"` anchor.
#[cfg(not(target_arch = "wasm32"))]
fn is_psct_central_mention_context(before: &str, after: &str) -> bool {
    let tail_start = before.ceil_char_boundary(before.len().saturating_sub(48));
    let head_end = after.floor_char_boundary(after.len().min(56));
    let before_tail = &before[tail_start..];
    let after_head = &after[..head_end];
    if contains_ignore_ascii_case(before_tail, "mentions")
        || contains_ignore_ascii_case(before_tail, "mention")
        || contains_ignore_ascii_case(before_tail, "lists")
        || contains_ignore_ascii_case(before_tail, "list")
    {
        return true;
    }
    if contains_ignore_ascii_case(after_head, "mentions it")
        || contains_ignore_ascii_case(after_head, "mention it")
        || contains_ignore_ascii_case(after_head, "in its text")
    {
        return true;
    }
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_central_card_id(lower_name: &str, name_to_id: &HashMap<String, u32>) -> Option<u32> {
    if let Some(&id) = name_to_id.get(lower_name) {
        return Some(id);
    }
    match lower_name {
        "adventurer token" => Some(3285552),
        "engine token" => Some(21593978),
        _ => None,
    }
}

/// Parses `!setname 0x... <name>` lines from ProjectIgnis `strings.conf`,
/// splitting pipe-separated aliases (such as `0x46 Polymerization|Fusion` and `0xf9 True Draco|True King`)
/// and applying EDOPro `DataManager::LoadStrings` (`LocaleStringHelper::SetMain`) override semantics
/// so later `!setname` declarations for the same 16-bit setcode (e.g. from `DeltaBagooska`) replace earlier ones.
pub fn parse_strings_conf(conf_text: &str) -> Vec<ArchetypeEntry> {
    let mut entries: Vec<ArchetypeEntry> = Vec::new();
    for line in conf_text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("!setname ") {
            let rest = rest.trim_start();
            let mut parts = rest.splitn(2, char::is_whitespace);
            let (Some(hex_part), Some(name_part)) = (parts.next(), parts.next()) else {
                continue;
            };
            let hex_clean = hex_part
                .strip_prefix("0x")
                .or_else(|| hex_part.strip_prefix("0X"))
                .unwrap_or(hex_part);
            let Ok(setcode) = u16::from_str_radix(hex_clean, 16) else {
                continue;
            };
            // Strip optional trailing tab/comment in strings.conf (e.g. `0x10a2 Dark Magician\t...`)
            let clean_name = name_part.split('\t').next().unwrap_or(name_part).trim();
            if clean_name.is_empty() {
                continue;
            }
            // EDOPro `SetMain` semantics: a later `!setname 0xXXXX <name>` overrides any previous mapping for `0xXXXX`
            entries.retain(|e| e.setcode != setcode);
            for alias in clean_name.split('|') {
                let alias_trimmed = alias.trim();
                if !alias_trimmed.is_empty() {
                    entries.push(ArchetypeEntry {
                        setcode,
                        name: alias_trimmed.to_string(),
                    });
                }
            }
        }
    }
    entries
}

/// Parses layered `strings.conf` and optional `strings-delta.conf` without intermediate string concatenation when `delta_conf` is absent.
pub fn parse_strings_conf_layered(
    base_conf: &str,
    delta_conf: Option<&str>,
) -> Vec<ArchetypeEntry> {
    match delta_conf {
        Some(delta) if !delta.trim().is_empty() => {
            let mut combined = String::with_capacity(base_conf.len() + 1 + delta.len());
            combined.push_str(base_conf);
            combined.push('\n');
            combined.push_str(delta);
            parse_strings_conf(&combined)
        }
        _ => parse_strings_conf(base_conf),
    }
}

/// Parses `!counter 0x... <name>` lines from ProjectIgnis `strings.conf`.
pub fn parse_strings_conf_counters(conf_text: &str) -> Vec<String> {
    let mut counters = Vec::new();
    for line in conf_text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("!counter ") {
            let rest = rest.trim_start();
            let mut parts = rest.splitn(2, char::is_whitespace);
            let (Some(_hex_part), Some(name_part)) = (parts.next(), parts.next()) else {
                continue;
            };
            let clean_name = name_part.split('\t').next().unwrap_or(name_part).trim();
            if !clean_name.is_empty() && !clean_name.starts_with("Counter (") {
                counters.push(clean_name.to_string());
            }
        }
    }
    counters
}

/// Empirically verifies and reconciles `!setname` archetype setcodes against `cards` (`datas.setcode`):
#[cfg(not(target_arch = "wasm32"))]
pub fn reconcile_archetypes_with_cards(
    cards: &mut [CardData],
    archetypes: Vec<ArchetypeEntry>,
) -> Vec<ArchetypeEntry> {
    if cards.is_empty() || archetypes.is_empty() {
        return archetypes;
    }

    let mut slot_to_cards: HashMap<u16, Vec<usize>> = HashMap::new();
    for (idx, card) in cards.iter_mut().enumerate() {
        // Strip OCG `0x003f` (`セイヴァー` = `Majestic`) from `Avendread Savior` (`91420202`, `Vendread` `0x0106`)
        if card.id == 91420202 && packed_setcode_matches(card.setcode, 0x003f) {
            card.setcode = 0x0106;
        }
        let (slots, len) = unpack_setcodes(card.setcode);
        for &part in &slots[..len] {
            slot_to_cards.entry(part).or_default().push(idx);
        }
    }

    let mut sc_aliases: HashMap<u16, Vec<String>> = HashMap::new();
    for arch in &archetypes {
        if arch.setcode == 0 {
            continue;
        }
        let list = sc_aliases.entry(arch.setcode).or_default();
        let lower = arch.name.to_ascii_lowercase();
        if !list.contains(&lower) {
            list.push(lower);
        }
    }

    let mut step1: Vec<ArchetypeEntry> = Vec::with_capacity(archetypes.len());
    let mut legacy_base_upgrades: Vec<(u16, u16, String)> = Vec::new();

    for arch in archetypes {
        let sc = arch.setcode;
        if sc == 0 {
            step1.push(arch);
            continue;
        }
        let nl = arch.name.to_ascii_lowercase();
        let exact_indices = slot_to_cards.get(&sc).map(Vec::as_slice).unwrap_or(&[]);
        let aliases = sc_aliases.get(&sc).map(Vec::as_slice).unwrap_or(&[]);
        let exact_matching_count = exact_indices
            .iter()
            .filter(|&&idx| {
                aliases.iter().any(|a| {
                    contains_ignore_ascii_case(&cards[idx].name, a)
                        || contains_ignore_ascii_case(&cards[idx].desc, a)
                })
            })
            .count();

        let mut new_sc = sc;
        if exact_indices.len() >= 2 && exact_matching_count == 0 {
            // Rule 1A: Stale/reassigned sub-archetype setcode
            let name_cards: Vec<usize> = cards
                .iter()
                .enumerate()
                .filter_map(|(i, c)| contains_ignore_ascii_case(&c.name, &nl).then_some(i))
                .collect();
            if name_cards.len() >= 2 {
                let mut slot_counts: HashMap<u16, usize> = HashMap::new();
                for &idx in &name_cards {
                    let (slots, len) = unpack_setcodes(cards[idx].setcode);
                    for &p in &slots[..len] {
                        if (p & SETCODE_BASE_MASK) == (sc & SETCODE_BASE_MASK) {
                            *slot_counts.entry(p).or_insert(0) += 1;
                        }
                    }
                }
                if slot_counts.is_empty() {
                    for &idx in &name_cards {
                        let (slots, len) = unpack_setcodes(cards[idx].setcode);
                        for &p in &slots[..len] {
                            *slot_counts.entry(p).or_insert(0) += 1;
                        }
                    }
                }
                if let Some((&best_slot, &best_cnt)) = slot_counts
                    .iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                {
                    if best_cnt * 2 >= name_cards.len() {
                        new_sc = best_slot;
                    }
                }
            }
        } else if (sc & SETCODE_SUB_MASK) == 0 && exact_indices.len() <= 1 {
            // Rule 1B: Split base setcode (e.g. `0x0066 Warrior -> 0x2066`)
            let base = sc & SETCODE_BASE_MASK;
            let mut non_matching_sub = false;
            let mut best_sub: Option<(u16, usize)> = None;
            let mut sub_slots: Vec<u16> = slot_to_cards
                .keys()
                .copied()
                .filter(|&p| (p & SETCODE_BASE_MASK) == base && (p & SETCODE_SUB_MASK) != 0)
                .collect();
            sub_slots.sort_unstable();
            for p in sub_slots {
                let p_indices = &slot_to_cards[&p];
                let p_match = p_indices
                    .iter()
                    .filter(|&&idx| contains_ignore_ascii_case(&cards[idx].name, &nl))
                    .count();
                if p_indices.len() >= 3 && (p_indices.len() - p_match) > p_match {
                    non_matching_sub = true;
                }
                if ((p >> 12) & 0xF).count_ones() == 1
                    && p_match >= 10
                    && p_match * 5 >= p_indices.len() * 4
                    && best_sub.is_none_or(|(_, best_cnt)| p_match > best_cnt)
                {
                    best_sub = Some((p, p_match));
                }
            }
            if non_matching_sub {
                if let Some((sub_sc, _)) = best_sub {
                    new_sc = sub_sc;
                    legacy_base_upgrades.push((sc, sub_sc, nl));
                }
            }
        }

        step1.push(ArchetypeEntry {
            setcode: new_sc,
            name: arch.name,
        });
    }

    for (old_base_sc, new_sub_sc, nl) in legacy_base_upgrades {
        if let Some(indices) = slot_to_cards.get(&old_base_sc) {
            for &idx in indices {
                if contains_ignore_ascii_case(&cards[idx].name, &nl) {
                    let raw = cards[idx].setcode;
                    let mut updated = 0u64;
                    for shift in 0..MAX_SETCODE_SLOTS {
                        let part = ((raw >> (shift * 16)) & 0xFFFF) as u16;
                        let repl = if part == old_base_sc {
                            new_sub_sc
                        } else {
                            part
                        };
                        updated |= (repl as u64) << (shift * 16);
                    }
                    cards[idx].setcode = updated;
                }
            }
        }
    }

    // Rule 1C: Recover unmapped official 16-bit slots for 0-card anime/unofficial entries
    let mut mapped_scs: HashSet<u16> = step1.iter().map(|e| e.setcode).collect();
    let mut official_slots: Vec<u16> = slot_to_cards
        .keys()
        .copied()
        .filter(|&p| (p & SETCODE_BASE_MASK) < 0x0500 && p != 0x0316)
        .collect();
    official_slots.sort_unstable();

    for entry in &mut step1 {
        let sc = entry.setcode;
        if sc == 0 {
            continue;
        }
        let nl = entry.name.to_ascii_lowercase();
        if ((sc & SETCODE_BASE_MASK) >= 0x0500 || sc == 0x0600)
            && !slot_to_cards.contains_key(&sc)
            && nl.len() >= 4
        {
            let mut best_unmapped: Option<(u16, usize)> = None;
            for &p in &official_slots {
                if mapped_scs.contains(&p) {
                    continue;
                }
                let p_indices = &slot_to_cards[&p];
                if p_indices.len() >= 2 {
                    let m = p_indices
                        .iter()
                        .filter(|&&idx| {
                            contains_ignore_ascii_case(&cards[idx].name, &nl)
                                || contains_ignore_ascii_case(&cards[idx].desc, &nl)
                        })
                        .count();
                    if m * 10 >= p_indices.len() * 7
                        && best_unmapped.is_none_or(|(_, best_m)| m > best_m)
                    {
                        best_unmapped = Some((p, m));
                    }
                }
            }
            if let Some((best_p, _)) = best_unmapped {
                entry.setcode = best_p;
                mapped_scs.insert(best_p);
            }
        }
    }

    // Step 2: Deduplicate (setcode, name_lower) pairs preserving order
    let mut deduped: Vec<ArchetypeEntry> = Vec::with_capacity(step1.len());
    let mut seen_pairs: HashSet<(u16, String)> = HashSet::with_capacity(step1.len());
    for entry in step1 {
        let key = (entry.setcode, entry.name.to_ascii_lowercase());
        if seen_pairs.insert(key) {
            deduped.push(entry);
        }
    }

    // Step 3: Drop shadowed anime/0-card duplicate setcodes and unpopulated anime noise (`>= 0x0500`)
    let mut by_name: HashMap<String, Vec<u16>> = HashMap::new();
    for entry in &deduped {
        by_name
            .entry(entry.name.to_ascii_lowercase())
            .or_default()
            .push(entry.setcode);
    }

    let is_full_corpus = cards.len() >= 500;

    deduped
        .into_iter()
        .filter(|entry| {
            let sc = entry.setcode;
            if sc == 0 {
                return true;
            }
            // In full corpus builds, prune unused anime/custom setcodes that are absent from `cards.cdb`
            if is_full_corpus
                && is_unofficial_or_anime_setcode(sc)
                && !slot_to_cards.contains_key(&sc)
                && !cards.iter().any(|c| c.has_setcode(sc))
            {
                return false;
            }
            let nl = entry.name.to_ascii_lowercase();
            let scs = &by_name[&nl];
            if scs.len() <= 1 {
                return true;
            }
            let has_active_official = scs.iter().any(|&other| {
                other != sc
                    && other != 0
                    && (other & SETCODE_BASE_MASK) < 0x0500
                    && other != 0x0600
                    && (slot_to_cards.contains_key(&other)
                        || cards.iter().any(|c| c.has_setcode(other)))
            });
            if has_active_official {
                let is_unofficial = is_unofficial_or_anime_setcode(sc);
                let is_empty = !cards.iter().any(|c| c.has_setcode(sc));
                let is_unsubtyped_unused_base =
                    (sc & SETCODE_SUB_MASK) == 0 && !slot_to_cards.contains_key(&sc);
                if is_unofficial || is_empty || is_unsubtyped_unused_base {
                    return false;
                }
            }
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CardIndex;
    use crate::types::{Attribute, Race};

    #[test]
    fn unpacks_64_bit_setcode_and_matches_base_and_sub_archetypes() {
        // Number C39: Utopia Ray (`0xcf107f5048`):
        // Slot 0: `0x5048` (Number C39 -> base `0x048` Number, sub `0x5000` = `0x1000` Number C | `0x4000`)
        // Slot 1: `0x107f` (Utopia -> base `0x07f` Utopic, sub `0x1000`)
        // Slot 2: `0x00cf` (Chaos -> base `0x0cf`, sub `0x0000`)
        let raw = 0x0000_00cf_107f_5048u64;
        let (slots, len) = unpack_setcodes(raw);
        assert_eq!(len, 3);
        assert_eq!(&slots[..len], &[0x5048, 0x107f, 0x00cf]);

        // Base archetype matches sub-archetype (`0x0048` Number matches `0x5048`, `0x007f` Utopic matches `0x107f`)
        assert!(packed_setcode_matches(raw, 0x0048));
        assert!(packed_setcode_matches(raw, 0x1048));
        assert!(packed_setcode_matches(raw, 0x5048));
        assert!(packed_setcode_matches(raw, 0x007f));
        assert!(packed_setcode_matches(raw, 0x107f));
        assert!(packed_setcode_matches(raw, 0x00cf));

        // Sibling sub-archetypes (`0x207f` Utopic Future, `0x2048` Number S) must NOT match
        assert!(!packed_setcode_matches(raw, 0x207f));
        assert!(!packed_setcode_matches(raw, 0x2048));
        assert!(has_conflicting_sibling_subcode(raw, 0x207f));
        assert!(!has_conflicting_sibling_subcode(raw, 0x107f));
        assert!(!has_conflicting_sibling_subcode(raw, 0x007f));

        // Dark Magician Girl (`0x30a2` = `0x10a2` Dark Magician | `0x20a2` Magician Girl)
        let dmg_sc = 0x30a2u64;
        assert!(packed_setcode_matches(dmg_sc, 0x00a2));
        assert!(packed_setcode_matches(dmg_sc, 0x10a2));
        assert!(packed_setcode_matches(dmg_sc, 0x20a2));
        assert!(packed_setcode_matches(dmg_sc, 0x30a2));
        // Dark Magician (`0x10a2`) matches `0x10a2`, but has conflicting subcode for `0x20a2` / `0x30a2`
        assert!(packed_setcode_matches(0x10a2, 0x10a2));
        assert!(!packed_setcode_matches(0x10a2, 0x20a2));
        assert!(!packed_setcode_matches(0x10a2, 0x30a2));
        assert!(has_conflicting_sibling_subcode(0x10a2, 0x30a2));
    }

    #[test]
    fn word_bounded_matching_prevents_embedded_word_false_positives() {
        assert!(contains_word_bounded_ignore_ascii_case(
            "Dark Magician of Chaos",
            "Dark Magician"
        ));
        assert!(contains_word_bounded_ignore_ascii_case(
            "Skilled Dark Magician",
            "Dark Magician"
        ));
        assert!(!contains_word_bounded_ignore_ascii_case(
            "Aqua Chorus",
            "Horus"
        ));
        assert!(!contains_word_bounded_ignore_ascii_case(
            "Skyscraper",
            "Scrap"
        ));
        assert!(contains_word_bounded_ignore_ascii_case(
            "Scrap Dragon",
            "Scrap"
        ));
    }

    #[test]
    fn layered_strings_conf_overrides_and_splits_pipe_aliases() {
        let base = "!setname 0x46 Polymerization|Fusion\n!setname 0x1066 Symphonic Warrior\n";
        let delta = "!setname 0x1066 Magnet\n!setname 0x6066 Symphonic Warrior\n";
        let entries = parse_strings_conf_layered(base, Some(delta));
        assert!(entries.contains(&ArchetypeEntry {
            setcode: 0x0046,
            name: "Polymerization".to_string()
        }));
        assert!(entries.contains(&ArchetypeEntry {
            setcode: 0x0046,
            name: "Fusion".to_string()
        }));
        assert!(entries.contains(&ArchetypeEntry {
            setcode: 0x1066,
            name: "Magnet".to_string()
        }));
        assert!(entries.contains(&ArchetypeEntry {
            setcode: 0x6066,
            name: "Symphonic Warrior".to_string()
        }));
        assert!(!entries
            .iter()
            .any(|e| e.setcode == 0x1066 && e.name == "Symphonic Warrior"));
    }

    #[test]
    fn discovers_shining_sarcophagus_and_dark_magician_support_membership() {
        let cards = vec![
            CardData {
                id: 46986414,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard in terms of attack and defense.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 7084129,
                alias: 0,
                conditional_alias: None,
                name: "Magician's Rod".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1600,
                def: 100,
                level: 3,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "When this card is Normal Summoned: You can add 1 Spell/Trap from your Deck to your hand, that mentions \"Dark Magician\".".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 1784686,
                alias: 0,
                conditional_alias: None,
                name: "The Eye of Timaeus".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0xa1,
                desc: "Target 1 \"Dark Magician\" monster you control; Fusion Summon 1 Fusion Monster from your Extra Deck that lists that monster on the field as Fusion Material.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 79791878,
                alias: 0,
                conditional_alias: None,
                name: "Shining Sarcophagus".to_string(),
                card_type: CardType::SPELL | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "During your Main Phase: You can add 1 card that mentions \"Shining Sarcophagus\" from your Deck to your hand, except \"Shining Sarcophagus\".".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 92110878,
                alias: 0,
                conditional_alias: None,
                name: "Gadget Trio".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1300,
                def: 1100,
                level: 4,
                race: Race::MACHINE,
                attribute: Attribute::EARTH,
                setcode: 0x51,
                desc: "If this card is Normal or Special Summoned: You can add 1 \"Shining Sarcophagus\" or 1 Spell/Trap that mentions it from your Deck to your hand.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 2333466,
                alias: 0,
                conditional_alias: None,
                name: "Gandora-G the Dragon of Destruction".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0xf5,
                desc: "If you control \"Shining Sarcophagus\": You can Special Summon this card from your hand. You can pay half your LP; Special Summon 1 Level 7 or lower monster that mentions \"Shining Sarcophagus\" from your Deck.".to_string(),
                art: None,
                release_date: 0,
            },
        ];
        let archetypes = vec![ArchetypeEntry {
            setcode: 0x10a2,
            name: "Dark Magician".to_string(),
        }];

        let index = CardIndex::from_cards_and_archetypes(cards, archetypes);

        // 1. "Dark Magician" filter includes Dark Magician (0x10a2), Magician's Rod (mentions DM), and The Eye of Timaeus (quotes "Dark Magician" monster)
        let (dm_cnt, dm_cards) = index.search_cards_by_name("", Some("Dark Magician"), 50);
        assert_eq!(dm_cnt, 3);
        let dm_ids: Vec<u32> = dm_cards.iter().map(|c| c.id).collect();
        assert!(dm_ids.contains(&46986414));
        assert!(dm_ids.contains(&7084129));
        assert!(dm_ids.contains(&1784686));

        // 2. "Shining Sarcophagus" is automatically discovered from PSCT and matches all 3 Shining Sarcophagus cards, even via prefix "shining sarc"
        assert!(index
            .archetype_registry()
            .get_by_name("Shining Sarcophagus")
            .is_some());
        let (ss_cnt, ss_cards) = index.search_cards_by_name("", Some("shining sarc"), 50);
        assert_eq!(ss_cnt, 3);
        let ss_ids: Vec<u32> = ss_cards.iter().map(|c| c.id).collect();
        assert!(ss_ids.contains(&79791878));
        assert!(ss_ids.contains(&92110878));
        assert!(ss_ids.contains(&2333466));
    }

    #[test]
    fn full_corpus_ground_truth_archetype_discovery_and_membership() {
        use crate::query::{CardQuery, CardSearchFilter};

        let Some(index) = CardIndex::try_cached_full_corpus_index() else {
            return;
        };

        // 1. Dark Magician (`0x10a2` + English name members + PSCT support mentioning Dark Magician / Dark Magician Girl)
        let dm_cards = index.cards_in_archetype("Dark Magician");
        assert!(
            dm_cards.len() >= 65,
            "Expected >= 65 Dark Magician cards (12 setcode + name + PSCT support), got {}",
            dm_cards.len()
        );
        let dm_names: HashSet<&str> = dm_cards.iter().map(|c| c.name.as_str()).collect();
        for expected in [
            "Dark Magician",
            "Dark Magician Girl",
            "Dark Magician the Magician of Black Magic",
            "Dark Magician of Chaos",
            "Skilled Dark Magician",
            "Toon Dark Magician",
            "The Eye of Timaeus",
            "Soul Servant",
            "Magicians' Souls",
            "Magician's Rod",
            "Eternal Soul",
            "Dark Magical Circle",
            "Illusion of Chaos",
            "Timaeus the United Dragon",
            "Secrets of Dark Magic",
            "Dark Magic Attack",
            "Thousand Knives",
            "Red-Eyes Dark Dragoon",
            "Master of Chaos",
            "Palladium Oracle Mahad",
            "Dark Magician the Dragon Knight",
            "Dark Magician the Knight of Dragon Magic",
        ] {
            assert!(
                dm_names.contains(expected),
                "Dark Magician archetype filter missing ground-truth card '{expected}'"
            );
        }
        let (dm_filter_cnt, _) = index.filter_cards(
            "",
            &CardSearchFilter {
                archetype: Some("Dark Magician".to_string()),
                ..Default::default()
            },
            200,
        );
        assert_eq!(dm_filter_cnt, dm_cards.len());

        // Mechanical `CardQuery::Archetype` for `0x10a2` still strictly returns the 12 OCG `0x10a2` cards
        let mech_dm = index.evaluate_query(&CardQuery::Archetype {
            name: "Dark Magician".to_string(),
            setcode: Some(0x10a2),
        });
        assert_eq!(mech_dm.len(), 12);

        // 2. Shining Sarcophagus (`79791878`) — PSCT central-card series discovery + prefix ("shining sarc") & substring ("sarcophagus") matching
        let ss_exact = index.cards_in_archetype("Shining Sarcophagus");
        let ss_prefix = index.cards_in_archetype("shining sarc");
        let kings_sarc = index.cards_in_archetype("King's Sarcophagus");
        let both_sarc = index.cards_in_archetype("sarcophagus");
        assert_eq!(ss_exact.len(), 14);
        assert_eq!(ss_prefix.len(), 14);
        assert_eq!(kings_sarc.len(), 7);
        assert_eq!(both_sarc.len(), 21);
        let ss_names: HashSet<&str> = ss_exact.iter().map(|c| c.name.as_str()).collect();
        for expected in [
            "Shining Sarcophagus",
            "Gandora-G the Dragon of Destruction",
            "Silent Magician Zero",
            "Silent Swordsman Zero",
            "Gadget Trio",
            "Dark Magician Girl the Magician's Apprentice",
            "Dark Magician the Magician of Black Magic",
            "Moremarshmallon",
            "Archfiend's Advent",
            "Turn Silence",
            "Ties That Bind",
            "Future Silence",
            "Dark Magic Mirror Force",
            "Stronghold the Hidden Fortress",
        ] {
            assert!(
                ss_names.contains(expected),
                "Shining Sarcophagus archetype missing ground-truth card '{expected}'"
            );
        }

        // 3. Key Meta & Classic Archetypes and Central-Card Series Ground-Truth Counts
        for (arch_query, min_expected, required_cards) in [
            (
                "Blue-Eyes",
                55usize,
                &[
                    "Blue-Eyes White Dragon",
                    "Blue-Eyes Alternative White Dragon",
                    "Blue-Eyes Jet Dragon",
                    "Blue-Eyes Chaos MAX Dragon",
                    "Bingo Machine, Go!!!",
                    "Sage with Eyes of Blue",
                    "True Light",
                    "The White Stone of Ancients",
                    "Ultimate Fusion",
                    "Wishes for Eyes of Blue",
                    "Maiden of White",
                ][..],
            ),
            (
                "HERO",
                250,
                &[
                    "Elemental HERO Neos",
                    "Elemental HERO Stratos",
                    "Destiny HERO - Plasma",
                    "Evil HERO Malicious Bane",
                    "Vision HERO Faris",
                    "Masked HERO Dark Law",
                    "Xtra HERO Cross Crusader",
                    "A Hero Lives",
                ][..],
            ),
            (
                "Elemental HERO",
                115,
                &[
                    "Elemental HERO Neos",
                    "Elemental HERO Stratos",
                    "Elemental HERO Shadow Mist",
                    "Elemental HERO Flame Wingman",
                ][..],
            ),
            (
                "Branded",
                45,
                &[
                    "Branded Fusion",
                    "Branded Opening",
                    "Branded in Red",
                    "Mirrorjade the Iceblade Dragon",
                    "Lubellion the Searing Dragon",
                    "Albion the Branded Dragon",
                    "Fallen of Albaz",
                ][..],
            ),
            (
                "Fallen of Albaz",
                45,
                &[
                    "Fallen of Albaz",
                    "Albion the Shrouded Dragon",
                    "Guiding Quem, the Virtuous",
                    "Incredible Ecclesia, the Virtuous",
                    "Blazing Cartesia, the Virtuous",
                    "Branded Fusion",
                    "Mirrorjade the Iceblade Dragon",
                ][..],
            ),
            (
                "Snake-Eye",
                13,
                &[
                    "Snake-Eye Ash",
                    "Snake-Eye Oak",
                    "Snake-Eyes Poplar",
                    "Snake-Eyes Flamberge Dragon",
                    "Original Sinful Spoils - Snake-Eye",
                ][..],
            ),
            (
                "Kashtira",
                15,
                &[
                    "Kashtira Fenrir",
                    "Kashtira Unicorn",
                    "Kashtira Arise-Heart",
                    "Pressured Planet Wraitsoth",
                    "Kashtiratheosis",
                ][..],
            ),
            (
                "Tearlaments",
                16,
                &[
                    "Tearlaments Kitkallos",
                    "Tearlaments Reinoheart",
                    "Tearlaments Kaleido-Heart",
                    "Primeval Planet Perlereino",
                ][..],
            ),
            (
                "Labrynth",
                15,
                &[
                    "Lady Labrynth of the Silver Castle",
                    "Lovely Labrynth of the Silver Castle",
                    "Big Welcome Labrynth",
                    "Welcome Labrynth",
                    "Arias the Labrynth Butler",
                ][..],
            ),
            (
                "Sky Striker",
                22,
                &[
                    "Sky Striker Ace - Raye",
                    "Sky Striker Ace - Roze",
                    "Sky Striker Ace - Kagari",
                    "Sky Striker Mobilize - Engage!",
                    "Sky Striker Mecha - Widow Anchor",
                ][..],
            ),
            (
                "Adventurer",
                15,
                &[
                    "Rite of Aramesir",
                    "Water Enchantress of the Temple",
                    "Wandering Gryphon Rider",
                    "Fateful Adventure",
                    "Dracoback, the Rideable Dragon",
                ][..],
            ),
            (
                "Visas Starfrost",
                25,
                &[
                    "Visas Starfrost",
                    "Visas Samsara",
                    "Peaceful Planet Calarium",
                    "Vicious Astraloud",
                    "Visas Amritara",
                    "Primitive Planet Reichphobia",
                ][..],
            ),
            (
                "Flame Swordsman",
                12,
                &[
                    "Flame Swordsman",
                    "Ultimate Flame Swordsman",
                    "Fighting Flame Swordsman",
                    "Fighting Flame Sword",
                    "Flame Swordsrealm",
                ][..],
            ),
            (
                "Skull Servant",
                13,
                &[
                    "Skull Servant",
                    "King of the Skull Servants",
                    "Wightbaking",
                    "Wightprince",
                    "Wightlord",
                    "Tri-Wight",
                ][..],
            ),
            (
                "Wight",
                13,
                &[
                    "Skull Servant",
                    "King of the Skull Servants",
                    "Wightbaking",
                    "Wightprince",
                    "Wightlord",
                    "Tri-Wight",
                ][..],
            ),
            (
                "Sacred Beast",
                26,
                &[
                    "Uria, Lord of Searing Flames",
                    "Hamon, Lord of Striking Thunder",
                    "Raviel, Lord of Phantasms",
                    "Armityle the Chaos Phantasm",
                    "Dark Beckoning Beast",
                    "Chaos Summoning Beast",
                    "Opening of the Spirit Gates",
                    "Fallen Paradise",
                    "Awakening of the Sacred Beasts",
                ][..],
            ),
            (
                "Gate Guardian",
                15,
                &[
                    "Gate Guardian",
                    "Gate Guardians Combined",
                    "Sanga of the Thunder",
                    "Kazejin",
                    "Suijin",
                    "Labyrinth Heavy Tank",
                    "Shadow Ghoul of the Labyrinth",
                ][..],
            ),
            (
                "Chimera",
                12,
                &[
                    "Chimera the Flying Mythical Beast",
                    "Chimera Fusion",
                    "Gazelle the King of Mythical Beasts",
                    "Berfomet",
                    "Phantom Beast Rock-Lizard",
                    "Chimera the King of Phantom Beasts",
                    "Cornfield Coatl",
                    "Mirror Swordknight",
                ][..],
            ),
            (
                "Umi",
                24,
                &[
                    "Umi",
                    "A Legendary Ocean",
                    "Ocean Dragon Lord - Kairyu-Shin",
                    "Electric Jellyfish",
                    "Sea Stealth Attack",
                ][..],
            ),
            (
                "Monarch",
                38,
                &[
                    "Caius the Shadow Monarch",
                    "Erebus the Underworld Monarch",
                    "Ehther the Heavenly Monarch",
                    "Pantheism of the Monarchs",
                    "Domain of the True Monarchs",
                    "The Monarchs Stormforth",
                ][..],
            ),
        ] {
            let matched = index.cards_in_archetype(arch_query);
            assert!(
                matched.len() >= min_expected,
                "Archetype '{arch_query}' expected >= {min_expected} cards, got {}",
                matched.len()
            );
            let names: HashSet<&str> = matched.iter().map(|c| c.name.as_str()).collect();
            for &req in required_cards {
                assert!(
                    names.contains(req),
                    "Archetype '{arch_query}' missing required card '{req}'"
                );
            }
        }

        // 4. Sub-archetype sibling isolation: Elemental HERO (`0x3008`) must not include Evil HERO (`0x6008`) or Destiny HERO (`0xc008`)
        let ehero_names: HashSet<&str> = index
            .cards_in_archetype("Elemental HERO")
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(!ehero_names.contains("Destiny HERO - Plasma"));
        assert!(!ehero_names.contains("Evil HERO Malicious Bane"));

        // 5. 4-slot 64-bit `setcode` overflow recovery (`Utopic Onomatopoeia` & `Onomatokage`)
        for arch_name in ["Zubaba", "Gagaga", "Gogogo", "Dododo", "Utopic"] {
            let names: HashSet<&str> = index
                .cards_in_archetype(arch_name)
                .into_iter()
                .map(|c| c.name.as_str())
                .collect();
            assert!(
                names.contains("Utopic Onomatopoeia"),
                "Utopic Onomatopoeia must match '{arch_name}' despite 4-slot 64-bit setcode overflow"
            );
            if arch_name != "Utopic" {
                assert!(
                    names.contains("Onomatokage"),
                    "Onomatokage must match '{arch_name}' despite 4-slot 64-bit setcode overflow"
                );
            }
        }

        // 6. Unpopulated sub-setcodes in `strings.conf` (`Earthbound Servant`, `Armor Ninja`, `Blackwing Tamer`, `Melodious Songstress`, `Cubic Seed`)
        assert_eq!(index.cards_in_archetype("Earthbound Servant").len(), 5);
        assert!(index.cards_in_archetype("Armor Ninja").len() >= 5);
        assert_eq!(index.cards_in_archetype("Blackwing Tamer").len(), 1);
        assert!(index.cards_in_archetype("Melodious Songstress").len() >= 3);
        assert!(index
            .cards_in_archetype("Cubic Seed")
            .iter()
            .any(|c| c.name == "Vijam the Cubic Seed"));

        // 7. Cross-archetype lore & alias isolation invariants
        for (arch_name, forbidden_cards) in [
            (
                "Bystial",
                &[
                    "Gung-Ho! Springans!",
                    "Springans Blast!",
                    "Dogmatika Encounter",
                    "Tri-Brigade Mercourier",
                    "Nadir Servant",
                    "Branded Fusion",
                    "Branded Expulsion",
                ][..],
            ),
            (
                "Springans",
                &[
                    "The Bystial Lubellion",
                    "Dogmatika Encounter",
                    "Tri-Brigade Mercourier",
                ][..],
            ),
            (
                "Mannadium",
                &[
                    "Tearlaments Cryme",
                    "Tearlaments Scream",
                    "Scareclaw Defanging",
                    "Scareclaw Decline",
                ][..],
            ),
            (
                "Scareclaw",
                &[
                    "Tearlaments Cryme",
                    "Tearlaments Scream",
                    "Mannadium Breakheart",
                ][..],
            ),
            (
                "Magician",
                &[
                    "Magician's Rod",
                    "Dark Magic Attack",
                    "Thousand Knives",
                    "The Eye of Timaeus",
                    "Eternal Soul",
                ][..],
            ),
            (
                "Chaos",
                &[
                    "Magician's Rod",
                    "Dark Magic Attack",
                    "Thousand Knives",
                    "The Eye of Timaeus",
                    "Eternal Soul",
                ][..],
            ),
            (
                "Kairyu-Shin",
                &["The Legendary Fisherman", "Maiden of the Aqua"][..],
            ),
            (
                "Phantasm Spiral",
                &["The Legendary Fisherman", "Maiden of the Aqua"][..],
            ),
            (
                "Sea Stealth",
                &["The Legendary Fisherman", "Maiden of the Aqua"][..],
            ),
            ("Hyperion", &["Airknight Parshath"][..]),
            ("Parshath", &["Master Hyperion"][..]),
            (
                "Cyberdark",
                &[
                    "Cyber End Dragon",
                    "Cyber Network",
                    "Cybernetic Revolution",
                    "Evolution Burst",
                    "Photon Generator Unit",
                ][..],
            ),
            (
                "Cyber",
                &[
                    "Harpie Lady",
                    "Harpie Lady 1",
                    "Birdface",
                    "Harpie Perfumer",
                    "Harpie's Feather Rest",
                    "Harpie's Pet Dragon",
                    "Triangle Ecstasy Spark",
                ][..],
            ),
            ("Mythical Beast", &["Chimera the Flying Mythical Beast"][..]),
            (
                "White Knight",
                &[
                    "White Knight of Dogmatika",
                    "Morpheus, the Dream Mirror White Knight",
                ][..],
            ),
            ("Trap Hole", &["Chaos Trap Hole"][..]),
            (
                "Dark Lucius",
                &[
                    "Assault Mode Activate",
                    "Assault Beast",
                    "Arcanite Magician/Assault Mode",
                ][..],
            ),
            (
                "Barian",
                &[
                    "Battleguard King",
                    "Battleguard Cadet",
                    "Feast of the Wild LV5",
                ][..],
            ),
            (
                "Majestic",
                &[
                    "Avendread Savior",
                    "Revendread Slayer",
                    "Vendread Scavenger",
                ][..],
            ),
            (
                "Chimera",
                &[
                    "Ancient Gear Gadjiltron Chimera",
                    "Cyberdark Chimera",
                    "DZW - Chimera Clad",
                    "Dinowrestler Chimera T Wrextle",
                    "Frightfur Chimera",
                    "Gimmick Puppet Chimera Doll",
                    "Number 5: Doom Chimera Dragon",
                    "Number C5: Chaos Chimera Dragon",
                    "Salamangreat Violet Chimera",
                    "Scrap Chimera",
                    "Vendread Chimera",
                    "Guardian Chimera",
                    "Dark Chimera",
                    "Little Chimera",
                    "Duelittle Chimera",
                    "Diplexer Chimera",
                ][..],
            ),
            ("Invocation", &["Magistus Invocation"][..]),
        ] {
            let names: HashSet<&str> = index
                .cards_in_archetype(arch_name)
                .into_iter()
                .map(|c| c.name.as_str())
                .collect();
            for &forbidden in forbidden_cards {
                assert!(
                    !names.contains(forbidden),
                    "Archetype '{arch_name}' must NOT be polluted by unrelated card '{forbidden}'"
                );
            }
        }

        // Exact-name `setcode == 0` collision guards (`Firewall` `94804055`, `Rebellion` `87567063`, `Teleport` `6795211`)
        assert!(!index
            .cards_in_archetype("Firewall")
            .iter()
            .any(|c| c.id == 94804055));
        assert!(!index
            .cards_in_archetype("Rebellion")
            .iter()
            .any(|c| c.id == 87567063));
        assert!(!index
            .cards_in_archetype("Teleport")
            .iter()
            .any(|c| c.id == 6795211));

        // OCG base/sub-setcode collision guards in `CardQuery::Archetype`
        let mech_dark_lucius = index.evaluate_query(&CardQuery::Archetype {
            name: "Dark Lucius".to_string(),
            setcode: Some(0x004f),
        });
        assert_eq!(mech_dark_lucius.len(), 3);
        let mech_barian = index.evaluate_query(&CardQuery::Archetype {
            name: "Barian".to_string(),
            setcode: Some(0x0178),
        });
        assert!(!mech_barian.iter().any(|c| c.name.contains("Battleguard")));
        let mech_majestic = index.evaluate_query(&CardQuery::Archetype {
            name: "Majestic".to_string(),
            setcode: Some(0x003f),
        });
        assert!(!mech_majestic.iter().any(|c| c.id == 91420202));

        // 7. Multi-archetype OR union filtering (`Dark Magician` [67] + `Shining Sarcophagus` [14] = 78 unique cards with 3 overlapping)
        let mut multi_dm_sarc = CardSearchFilter::default();
        assert!(!multi_dm_sarc.has_archetypes());
        assert_eq!(multi_dm_sarc.active_archetype_count(), 0);
        assert!(multi_dm_sarc.add_archetype("Dark Magician"));
        assert!(!multi_dm_sarc.add_archetype("dark magician")); // case-insensitive deduplication
        assert_eq!(multi_dm_sarc.active_archetype_count(), 1);
        let (dm_only_cnt, dm_only_cards) = index.filter_cards("", &multi_dm_sarc, 200);
        assert_eq!(dm_only_cnt, 67);

        assert!(multi_dm_sarc.add_archetype("Shining Sarcophagus"));
        assert_eq!(multi_dm_sarc.active_archetype_count(), 2);
        assert_eq!(multi_dm_sarc.active_facet_count(), 2);
        let (union_cnt, union_cards) = index.filter_cards("", &multi_dm_sarc, 200);
        let dm_id_set: HashSet<u32> = dm_only_cards.iter().map(|c| c.id).collect();
        let overlap_cnt = ss_exact
            .iter()
            .filter(|c| dm_id_set.contains(&c.id))
            .count();
        assert_eq!(overlap_cnt, 3);
        assert_eq!(
            union_cnt,
            dm_only_cnt + ss_exact.len() - overlap_cnt,
            "Dark Magician (67) OR Shining Sarcophagus (14) with 3 overlapping cards must yield 78 unique cards"
        );
        assert_eq!(union_cnt, 78);
        assert!(union_cards.iter().any(|c| c.name == "Dark Magician"));
        assert!(union_cards.iter().any(|c| c.name == "Shining Sarcophagus"));
        assert!(union_cards
            .iter()
            .any(|c| c.name == "Dark Magician the Magician of Black Magic"));

        // Removing `Dark Magician` leaves only `Shining Sarcophagus` (14 cards)
        assert!(multi_dm_sarc.remove_archetype("Dark Magician"));
        assert_eq!(multi_dm_sarc.active_archetype_count(), 1);
        let (sarc_only_cnt, _) = index.filter_cards("", &multi_dm_sarc, 200);
        assert_eq!(sarc_only_cnt, 14);

        // Disjoint multi-archetype OR union (`Labrynth` + `Branded`)
        let (lab_cnt, _) = index.filter_cards(
            "",
            &CardSearchFilter {
                archetypes: vec!["Labrynth".to_string()],
                ..Default::default()
            },
            200,
        );
        let (branded_cnt, _) = index.filter_cards(
            "",
            &CardSearchFilter {
                archetypes: vec!["Branded".to_string()],
                ..Default::default()
            },
            200,
        );
        let (lab_branded_cnt, _) = index.filter_cards(
            "",
            &CardSearchFilter {
                archetypes: vec!["Labrynth".to_string(), "Branded".to_string()],
                ..Default::default()
            },
            400,
        );
        assert!(lab_cnt >= 14 && branded_cnt >= 45);
        assert_eq!(lab_branded_cnt, lab_cnt + branded_cnt);
    }

    #[test]
    fn archetypes_for_card_resolves_single_multi_hierarchy_overflow_support_and_aliases() {
        // 1. Built-in demo index unit verification
        let demo = CardIndex::builtin_demo_index();
        let dm = demo.get_card(46986414).expect("Dark Magician");
        let dm_archs: Vec<&str> = demo
            .archetypes_for_card(dm)
            .into_iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(dm_archs, vec!["Dark Magician"]);

        let tdmg = demo.get_card(90960358).expect("Toon Dark Magician Girl");
        let tdmg_archs: Vec<&str> = demo
            .archetypes_for_card(tdmg)
            .into_iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(tdmg_archs[0], "Dark Magician Girl");
        assert!(tdmg_archs.contains(&"Dark Magician"));
        assert!(tdmg_archs.contains(&"Magician Girl"));
        assert!(tdmg_archs.contains(&"Toon"));

        let soul_servant = demo.get_card(23020408).expect("Soul Servant");
        let ss_archs: Vec<&str> = demo
            .archetypes_for_card(soul_servant)
            .into_iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(
            ss_archs,
            vec!["Dark Magician", "Dark Magician Girl", "Palladium"]
        );

        let twin_twisters = demo.get_card(43898403).expect("Twin Twisters");
        assert!(demo.archetypes_for_card(twin_twisters).is_empty());

        // Custom studio card (`id == 99999999`)
        let custom_cydra = CardData {
            id: 99999999,
            alias: 0,
            conditional_alias: None,
            name: "Cyber Dragon Sandbox".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 2100,
            def: 1600,
            level: 5,
            race: Race::MACHINE,
            attribute: Attribute::LIGHT,
            setcode: 0,
            desc: "If only your opponent controls a monster, you can Special Summon this card (from your hand).".to_string(),
            art: None,
            release_date: 0,
        };
        let custom_archs: Vec<&str> = demo
            .archetypes_for_card(&custom_cydra)
            .into_iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(custom_archs, vec!["Cyber Dragon", "Cyber"]);

        // 2. Full corpus verification against `cards-index.bin`
        let Some(index) = CardIndex::try_cached_full_corpus_index() else {
            return;
        };

        let arch_names = |card_name: &str| -> Vec<String> {
            let cid = index
                .lookup_card_id_by_name(card_name)
                .unwrap_or_else(|| panic!("missing card '{card_name}'"));
            let card = index.get_card(cid).expect("card by id");
            index
                .archetypes_for_card(card)
                .into_iter()
                .map(|a| a.name.clone())
                .collect()
        };

        // Single-archetype cards
        assert_eq!(arch_names("Dark Magician"), vec!["Dark Magician"]);
        assert_eq!(
            arch_names("Shining Sarcophagus"),
            vec!["Shining Sarcophagus"]
        );

        // Multi-slot 64-bit setcode cards
        let kt_archs = arch_names("Tearlaments Kashtira");
        assert!(kt_archs.contains(&"Kashtira".to_string()));
        assert!(kt_archs.contains(&"Tearlaments".to_string()));

        let tdmg_full = arch_names("Toon Dark Magician Girl");
        assert_eq!(
            tdmg_full,
            vec![
                "Dark Magician Girl",
                "Dark Magician",
                "Magician Girl",
                "Toon"
            ]
        );

        let poes = arch_names("Performapal Odd-Eyes Synchron");
        assert!(poes.contains(&"Performapal".to_string()));
        assert!(poes.contains(&"Odd-Eyes".to_string()));
        assert!(poes.contains(&"Synchron".to_string()));

        // Base + sub-archetype bitmask hierarchy (specific sub-archetype precedes parent base archetype)
        let stratos = arch_names("Elemental HERO Stratos");
        let ehero_pos = stratos
            .iter()
            .position(|n| n == "Elemental HERO")
            .expect("Elemental HERO present");
        let hero_pos = stratos
            .iter()
            .position(|n| n == "HERO")
            .expect("HERO present");
        assert!(
            ehero_pos < hero_pos,
            "Elemental HERO must precede HERO for Stratos, got {stratos:?}"
        );

        let cydra = arch_names("Cyber Dragon");
        let cydra_pos = cydra
            .iter()
            .position(|n| n == "Cyber Dragon")
            .expect("Cyber Dragon present");
        let cyber_pos = cydra
            .iter()
            .position(|n| n == "Cyber")
            .expect("Cyber present");
        assert!(
            cydra_pos < cyber_pos,
            "Cyber Dragon must precede Cyber, got {cydra:?}"
        );

        // 4-slot setcode overflow (`extra_mechanical_ids`)
        let onomat = arch_names("Utopic Onomatopoeia");
        for expected in ["Utopic", "Zubaba", "Gagaga", "Gogogo", "Dododo"] {
            assert!(
                onomat.iter().any(|n| n == expected),
                "Utopic Onomatopoeia missing '{expected}', got {onomat:?}"
            );
        }

        // PSCT central-card series & direct support
        let soul_serv_full = arch_names("Soul Servant");
        assert_eq!(
            soul_serv_full,
            vec!["Dark Magician", "Dark Magician Girl", "Palladium"]
        );

        let albaz = arch_names("Fallen of Albaz");
        assert_eq!(albaz[0], "Fallen of Albaz");
        assert!(albaz.contains(&"Branded".to_string()));

        // Pipe-separated alias deduplication (`0x0046` Polymerization|Fusion, `0x00f9` True Draco|True King)
        let poly = arch_names("Polymerization");
        assert!(poly.contains(&"Polymerization".to_string()));
        assert!(
            !poly.contains(&"Fusion".to_string()),
            "Pipe alias 'Fusion' must be deduplicated for Polymerization: {poly:?}"
        );

        let branded_fusion = arch_names("Branded Fusion");
        assert!(branded_fusion.contains(&"Branded".to_string()));
        assert!(branded_fusion.contains(&"Fusion".to_string()));
        assert!(
            !branded_fusion.contains(&"Polymerization".to_string()),
            "Pipe alias 'Polymerization' must be deduplicated when 'Fusion' matches Branded Fusion: {branded_fusion:?}"
        );

        let master_peace = arch_names("Master Peace, the True Dracoslaying King");
        let td_count = master_peace
            .iter()
            .filter(|n| *n == "True Draco" || *n == "True King")
            .count();
        assert_eq!(
            td_count, 1,
            "0x00f9 True Draco|True King must be deduplicated to a single section: {master_peace:?}"
        );
        assert!(master_peace.contains(&"True Draco".to_string()));

        let lithosagym = arch_names("True King Lithosagym, the Disaster");
        let tk_count = lithosagym
            .iter()
            .filter(|n| *n == "True Draco" || *n == "True King")
            .count();
        assert_eq!(
            tk_count, 1,
            "0x00f9 True Draco|True King must be deduplicated to a single section: {lithosagym:?}"
        );
        assert!(lithosagym.contains(&"True King".to_string()));

        // Generic non-archetype card
        assert!(arch_names("Twin Twisters").is_empty());

        // 3. Regression coverage for central-card subset subsumption, superstring shadowing,
        //    pipe-alias ordering, Step 5g base-setcode inheritance, and clean display aliases:
        assert_eq!(arch_names("Blue-Eyes White Dragon"), vec!["Blue-Eyes"]);
        assert_eq!(arch_names("Red-Eyes Black Dragon"), vec!["Red-Eyes"]);
        assert_eq!(arch_names("Stardust Dragon"), vec!["Stardust"]);
        assert_eq!(
            arch_names("Elemental HERO Neos"),
            vec!["Elemental HERO", "Neos", "HERO"]
        );
        assert_eq!(
            arch_names("Gate Guardian"),
            vec!["Gate Guardian", "Guardian"]
        );
        assert_eq!(
            arch_names("Opening of the Spirit Gates"),
            vec!["Sacred Beast"]
        );
        assert_eq!(
            arch_names("Astrograph Sorcerer"),
            vec![
                "Fusion Dragon",
                "Pendulum Dragon",
                "Supreme King Z-ARC",
                "Synchro Dragon",
                "Xyz Dragon"
            ]
        );
        assert_eq!(
            arch_names("Wings of Light"),
            vec![
                "Supreme King Dragon",
                "Supreme King Gate",
                "Supreme King Z-ARC"
            ]
        );
        let ladr = arch_names("Light and Darkness Ritual");
        assert_eq!(ladr[0], "Light and Darkness Ritual");
        assert!(
            !ladr.contains(&"Light and Darkness Dragon".to_string()),
            "Light and Darkness Ritual must not leak Light and Darkness Dragon: {ladr:?}"
        );
        for support_card in [
            "Magician of Dark Chaos - Black Chaos",
            "Black Luster Soldier - Soldier of Light and Darkness",
            "Celtic Mystic",
            "Chaos Magical Hats",
            "Chaos Mystic Box",
            "Griffoh",
            "Mind Shuffle",
            "Black Chaos",
            "Skull Archfiend of Chaos",
        ] {
            let support_archs = arch_names(support_card);
            assert!(
                support_archs.contains(&"Light and Darkness Ritual".to_string()),
                "{support_card} must include 'Light and Darkness Ritual': {support_archs:?}"
            );
            assert!(
                !support_archs.contains(&"Light and Darkness Dragon".to_string()),
                "{support_card} must not leak 'Light and Darkness Dragon': {support_archs:?}"
            );
        }
        assert_eq!(arch_names("True Light"), vec!["Blue-Eyes"]);
        assert_eq!(
            arch_names("Miracle Contact"),
            vec!["Elemental HERO", "Neos"]
        );
        let coatl = arch_names("Cornfield Coatl");
        assert!(
            coatl.contains(&"Chimera".to_string()),
            "Cornfield Coatl must include 'Chimera', got {coatl:?}"
        );
        assert_eq!(arch_names("Rite of Aramesir"), vec!["Adventurer"]);
        assert_eq!(
            arch_names("Stardust Dragon/Assault Mode"),
            vec!["Assault Mode", "Stardust"]
        );
        assert_eq!(arch_names("A Hero Lives"), vec!["Elemental HERO"]);
        assert_eq!(
            arch_names("Clear Wing Fast Dragon"),
            vec!["Clear Wing", "Speedroid"]
        );
        assert_eq!(arch_names("Beginning Knight"), vec!["Black Luster Soldier"]);
        assert_eq!(arch_names("Clock Tower Prison"), vec!["Destiny HERO"]);
        assert_eq!(
            arch_names("Noble Knights of the Round Table"),
            vec!["Noble Knight", "Noble", "Noble Arms"]
        );
        assert_eq!(
            arch_names("Superheavy Samurai Soulbreaker Armor"),
            vec!["Superheavy Samurai Soul", "Superheavy Samurai"]
        );
        let dmod = arch_names("Dark Magician of Destruction");
        assert_eq!(dmod[0], "Dark Magician");
        assert!(
            dmod.iter().position(|n| n == "Dark Magician")
                < dmod.iter().position(|n| n == "Magician"),
            "Dark Magician must precede Magician on Dark Magician of Destruction: {dmod:?}"
        );
        let ucm = arch_names("Ultimate Crystal Magic");
        assert_eq!(ucm[0], "Ultimate Crystal");
        assert!(
            ucm.iter().position(|n| n == "Ultimate Crystal")
                < ucm.iter().position(|n| n == "Crystal"),
            "Ultimate Crystal must precede Crystal on Ultimate Crystal Magic: {ucm:?}"
        );

        // Corpus-wide invariant: across a stratified sample of the 14,139-card corpus, a pure parent base-setcode
        // umbrella (`(base_sc & 0xF000) == 0`) must never precede its direct child sub-archetype (`(sub_sc & 0xF000) != 0`).
        for card in index.cards().iter().step_by(20) {
            let resolved = index.archetypes_for_card(card);
            if resolved.len() <= 1 {
                continue;
            }
            let (slots, slot_len) = unpack_setcodes(card.setcode);
            let active_slots = &slots[..slot_len];
            for (i, arch_i) in resolved.iter().enumerate() {
                let i_has_sub = arch_i.setcodes.iter().any(|&sc| {
                    sc != 0
                        && (sc & SETCODE_SUB_MASK) != 0
                        && packed_setcode_matches(card.setcode, sc)
                });
                let i_has_exact = arch_i
                    .setcodes
                    .iter()
                    .any(|&sc| sc != 0 && active_slots.contains(&sc));
                for arch_j in &resolved[i + 1..] {
                    if !i_has_sub && !i_has_exact {
                        let j_is_child_sub = arch_j.setcodes.iter().any(|&sub_sc| {
                            sub_sc != 0
                                && (sub_sc & SETCODE_SUB_MASK) != 0
                                && packed_setcode_matches(card.setcode, sub_sc)
                                && arch_i.setcodes.iter().any(|&base_sc| {
                                    base_sc != 0
                                        && (base_sc & SETCODE_SUB_MASK) == 0
                                        && (sub_sc & SETCODE_BASE_MASK)
                                            == (base_sc & SETCODE_BASE_MASK)
                                })
                        });
                        assert!(
                            !j_is_child_sub,
                            "Card '{}' ({}) ranked parent base archetype '{}' ahead of child sub-archetype '{}': {:?}",
                            card.name,
                            card.id,
                            arch_i.name,
                            arch_j.name,
                            resolved.iter().map(|a| &a.name).collect::<Vec<_>>()
                        );
                    }
                    let i_in_card_name = arch_i.name.len() >= 2
                        && contains_word_bounded_ignore_ascii_case(&card.name, &arch_i.name);
                    let j_in_card_name = arch_j.name.len() >= 2
                        && contains_word_bounded_ignore_ascii_case(&card.name, &arch_j.name);
                    if i_in_card_name
                        && j_in_card_name
                        && arch_j.name.trim_start_matches('/').len()
                            > arch_i.name.trim_start_matches('/').len()
                        && contains_word_bounded_ignore_ascii_case(&arch_j.name, &arch_i.name)
                    {
                        panic!(
                            "Card '{}' ({}) ranked shorter card-name match '{}' ahead of longer card-name match '{}': {:?}",
                            card.name,
                            card.id,
                            arch_i.name,
                            arch_j.name,
                            resolved.iter().map(|a| &a.name).collect::<Vec<_>>()
                        );
                    }
                }
            }
        }
    }
}
