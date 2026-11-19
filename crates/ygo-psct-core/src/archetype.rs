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

    /// Counts all non-Token `CardData` entries belonging to a resolved `arch` in `O(M)` via `by_id`
    /// without allocating or sorting a result `Vec`.
    pub fn count_cards_for_resolved_archetype(
        &self,
        cards: &[CardData],
        by_id: &HashMap<u32, usize>,
        arch: &ResolvedArchetype,
    ) -> usize {
        if !arch.member_card_ids.is_empty() {
            arch.member_card_ids
                .iter()
                .filter(|id| by_id.get(id).and_then(|&idx| cards.get(idx)).is_some())
                .count()
        } else {
            cards
                .iter()
                .filter(|c| {
                    !c.card_type.contains(CardType::TOKEN)
                        && arch.matches_card_raw(c.id, &c.name, c.setcode)
                })
                .count()
        }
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
