use crate::archetype::with_ascii_lowercase;
pub use crate::archetype::{
    ArchetypeEntry, ArchetypeRegistry, PreparedArchetypeFilter, ResolvedArchetype,
};
use crate::fuzzy::{match_tier_name, score_name, MatchTier, PreparedQuery, SearchEntry};
use crate::ner::{annotate_document, GazetteerEntry, NerEngine};
use crate::pool_filter::PoolCapabilities;
use crate::query::{
    cmp_card_names_ascii_insensitive, compare_sortable_cards, contains_ignore_ascii_case,
    CardQuery, CardSearchFilter, CardSortField, SortDirection, SortableCard,
};
use crate::splitter::split_card_text;
pub use crate::types::{
    ArtPointer, Attribute, Block, CardData, CardDocument, CardType, EngineCategory, EntitySpan,
    LinkMarkers, PsctCohort, Race,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Resolves the workspace root directory from `crates/ygo-psct-core`.
pub fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

/// Magic 4-byte header for `/data/popularity.bin` sidecar files.
pub const POPULARITY_SIDECAR_MAGIC: &[u8; 4] = b"YPOP";

/// Format version for `/data/popularity.bin`.
pub const POPULARITY_SIDECAR_VERSION: u16 = 1;

/// Current binary format version for `CardIndexSnapshot` (`cards-index.bin`).
/// Bump whenever `CardIndexSnapshot`, `CardData`, `ArchetypeEntry`, or `ResolvedArchetype` fields change.
pub const CARD_INDEX_SNAPSHOT_VERSION: u32 = 3;

/// Official Yu-Gi-Oh! Master Duel card crafting rarity tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum MasterDuelRarity {
    #[default]
    None = 0,
    Normal = 1,
    Rare = 2,
    SuperRare = 3,
    UltraRare = 4,
}

impl MasterDuelRarity {
    #[inline]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0b111 {
            1 => Self::Normal,
            2 => Self::Rare,
            3 => Self::SuperRare,
            4 => Self::UltraRare,
            _ => Self::None,
        }
    }

    #[inline]
    pub fn from_mdm_str(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("UR") {
            Self::UltraRare
        } else if trimmed.eq_ignore_ascii_case("SR") {
            Self::SuperRare
        } else if trimmed.eq_ignore_ascii_case("R") {
            Self::Rare
        } else if trimmed.eq_ignore_ascii_case("N") {
            Self::Normal
        } else {
            Self::None
        }
    }

    #[inline]
    pub fn from_ygoprodeck_str(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("Ultra Rare") {
            Self::UltraRare
        } else if trimmed.eq_ignore_ascii_case("Super Rare") {
            Self::SuperRare
        } else if trimmed.eq_ignore_ascii_case("Rare") {
            Self::Rare
        } else if trimmed.eq_ignore_ascii_case("Common") {
            Self::Normal
        } else {
            Self::None
        }
    }

    #[inline]
    pub const fn short_label(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Normal => Some("N"),
            Self::Rare => Some("R"),
            Self::SuperRare => Some("SR"),
            Self::UltraRare => Some("UR"),
        }
    }

    #[inline]
    pub const fn full_label(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Normal => Some("Normal"),
            Self::Rare => Some("Rare"),
            Self::SuperRare => Some("Super Rare"),
            Self::UltraRare => Some("Ultra Rare"),
        }
    }

    #[inline]
    pub const fn css_slug(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Normal => Some("n"),
            Self::Rare => Some("r"),
            Self::SuperRare => Some("sr"),
            Self::UltraRare => Some("ur"),
        }
    }

    #[inline]
    pub const fn tooltip_label(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Normal => Some("Master Duel Rarity: Normal (N)"),
            Self::Rare => Some("Master Duel Rarity: Rare (R)"),
            Self::SuperRare => Some("Master Duel Rarity: Super Rare (SR)"),
            Self::UltraRare => Some("Master Duel Rarity: Ultra Rare (UR)"),
        }
    }
}

/// Official TCG/OCG/Master Duel Forbidden & Limited List status for a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum BanlistStatus {
    #[default]
    Unlimited = 0,
    Forbidden = 1,
    Limited = 2,
    SemiLimited = 3,
}

impl BanlistStatus {
    #[inline]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            1 => Self::Forbidden,
            2 => Self::Limited,
            3 => Self::SemiLimited,
            _ => Self::Unlimited,
        }
    }

    #[inline]
    pub const fn restriction_rank(self) -> u8 {
        match self {
            Self::Unlimited => 0,
            Self::SemiLimited => 1,
            Self::Limited => 2,
            Self::Forbidden => 3,
        }
    }

    #[inline]
    pub const fn most_restrictive(self, other: Self) -> Self {
        if self.restriction_rank() >= other.restriction_rank() {
            self
        } else {
            other
        }
    }

    #[inline]
    pub fn from_ygoprodeck_str(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("forbidden") {
            Self::Forbidden
        } else if trimmed.eq_ignore_ascii_case("limited") {
            Self::Limited
        } else if trimmed.eq_ignore_ascii_case("semi-limited") {
            Self::SemiLimited
        } else {
            Self::Unlimited
        }
    }

    #[inline]
    pub fn from_mdm_str(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("forbidden") {
            Self::Forbidden
        } else if trimmed.eq_ignore_ascii_case("limited 1")
            || trimmed.eq_ignore_ascii_case("limited")
        {
            Self::Limited
        } else if trimmed.eq_ignore_ascii_case("limited 2")
            || trimmed.eq_ignore_ascii_case("semi-limited")
        {
            Self::SemiLimited
        } else {
            Self::Unlimited
        }
    }

    #[inline]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Unlimited => "Unlimited",
            Self::Forbidden => "Forbidden",
            Self::Limited => "Limited 1",
            Self::SemiLimited => "Semi-Limited 2",
        }
    }

    #[inline]
    pub const fn tcg_badge_label(self) -> &'static str {
        match self {
            Self::Unlimited => "TCG Unlimited",
            Self::Forbidden => "TCG Forbidden",
            Self::Limited => "TCG Limited 1",
            Self::SemiLimited => "TCG Semi-Limited 2",
        }
    }

    #[inline]
    pub const fn ocg_badge_label(self) -> &'static str {
        match self {
            Self::Unlimited => "OCG Unlimited",
            Self::Forbidden => "OCG Forbidden",
            Self::Limited => "OCG Limited 1",
            Self::SemiLimited => "OCG Semi-Limited 2",
        }
    }

    #[inline]
    pub const fn md_badge_label(self) -> &'static str {
        match self {
            Self::Unlimited => "MD Unlimited",
            Self::Forbidden => "MD Forbidden",
            Self::Limited => "MD Limited 1",
            Self::SemiLimited => "MD Semi-Limited 2",
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::Unlimited => "unlimited",
            Self::Forbidden => "forbidden",
            Self::Limited => "limited",
            Self::SemiLimited => "semi-limited",
        }
    }
}

/// Bit-packed 2-byte card metadata trailer in `popularity.bin` (`M2-B`, backward-compatible low byte):
/// - bits `0..2`: `tcg_ban` (`BanlistStatus`)
/// - bits `2..4`: `ocg_ban` (`BanlistStatus`)
/// - bit `4`: `is_staple` (`bool`)
/// - bits `5..7`: `psct_cohort` (`PsctCohort`)
/// - bit `7`: `md_available` (`bool`)
/// - bits `8..10`: `md_ban` (`BanlistStatus`)
/// - bits `10..13`: `md_rarity` (`MasterDuelRarity`)
/// - bits `13..16`: reserved (`0`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CardMetaFlags(pub u16);

impl CardMetaFlags {
    #[inline]
    pub const fn new(tcg_ban: BanlistStatus, ocg_ban: BanlistStatus, is_staple: bool) -> Self {
        let mut bits = ((tcg_ban as u16) & 0b11) | (((ocg_ban as u16) & 0b11) << 2);
        if is_staple {
            bits |= 1 << 4;
        }
        Self(bits)
    }

    #[inline]
    pub const fn with_psct_cohort(self, cohort: PsctCohort) -> Self {
        Self((self.0 & !(0b11u16 << 5)) | (((cohort as u16) & 0b11) << 5))
    }

    #[inline]
    pub const fn with_master_duel(
        self,
        available: bool,
        md_ban: BanlistStatus,
        md_rarity: MasterDuelRarity,
    ) -> Self {
        let cleared = self.0 & !(0b11_1111_u16 << 7);
        let avail_bit = if available { 1u16 << 7 } else { 0 };
        let ban_bits = ((md_ban as u16) & 0b11) << 8;
        let rarity_bits = ((md_rarity as u16) & 0b111) << 10;
        Self(cleared | avail_bit | ban_bits | rarity_bits)
    }

    #[inline]
    pub const fn tcg_ban(self) -> BanlistStatus {
        BanlistStatus::from_bits((self.0 & 0b11) as u8)
    }

    #[inline]
    pub const fn ocg_ban(self) -> BanlistStatus {
        BanlistStatus::from_bits(((self.0 >> 2) & 0b11) as u8)
    }

    #[inline]
    pub const fn is_staple(self) -> bool {
        (self.0 & (1 << 4)) != 0
    }

    #[inline]
    pub const fn psct_cohort(self) -> PsctCohort {
        PsctCohort::from_bits(((self.0 >> 5) & 0b11) as u8)
    }

    #[inline]
    pub const fn is_md_available(self) -> bool {
        (self.0 & (1 << 7)) != 0
    }

    #[inline]
    pub const fn md_ban(self) -> BanlistStatus {
        BanlistStatus::from_bits(((self.0 >> 8) & 0b11) as u8)
    }

    #[inline]
    pub const fn md_rarity(self) -> MasterDuelRarity {
        MasterDuelRarity::from_bits(((self.0 >> 10) & 0b111) as u8)
    }

    /// Fills any unset fields on `self` from `fallback` using structured per-field semantics
    /// (never raw bitwise OR across multi-bit enums).
    #[inline]
    pub const fn fill_missing_from(self, fallback: Self) -> Self {
        let tcg_ban = match self.tcg_ban() {
            BanlistStatus::Unlimited => fallback.tcg_ban(),
            other => other,
        };
        let ocg_ban = match self.ocg_ban() {
            BanlistStatus::Unlimited => fallback.ocg_ban(),
            other => other,
        };
        let is_staple = self.is_staple() || fallback.is_staple();
        let cohort = if ((self.0 >> 5) & 0b11) != 0 {
            self.psct_cohort()
        } else {
            fallback.psct_cohort()
        };
        let md_available = self.is_md_available() || fallback.is_md_available();
        let md_ban = match self.md_ban() {
            BanlistStatus::Unlimited => fallback.md_ban(),
            other => other,
        };
        let md_rarity = match self.md_rarity() {
            MasterDuelRarity::None => fallback.md_rarity(),
            other => other,
        };
        Self::new(tcg_ban, ocg_ban, is_staple)
            .with_psct_cohort(cohort)
            .with_master_duel(md_available, md_ban, md_rarity)
    }
}

/// Encodes `(card_id, pop_rank)` pairs into a compact 6-bytes-per-entry binary sidecar (`popularity.bin`).
pub fn encode_popularity_sidecar(entries: &[(u32, u16)]) -> Vec<u8> {
    let mut sorted: Vec<(u32, u16)> = entries
        .iter()
        .copied()
        .filter(|&(id, rank)| id > 0 && rank > 0)
        .collect();
    sorted.sort_unstable_by_key(|&(id, rank)| (id, rank));
    sorted.dedup_by_key(|&mut (id, _)| id);

    let count = sorted.len().min(u16::MAX as usize);
    let mut buf = Vec::with_capacity(8 + count * 6);
    buf.extend_from_slice(POPULARITY_SIDECAR_MAGIC);
    buf.extend_from_slice(&POPULARITY_SIDECAR_VERSION.to_le_bytes());
    buf.extend_from_slice(&(count as u16).to_le_bytes());
    for &(card_id, pop_rank) in &sorted[..count] {
        buf.extend_from_slice(&card_id.to_le_bytes());
        buf.extend_from_slice(&pop_rank.to_le_bytes());
    }
    buf
}

/// Encodes `(card_id, pop_rank, meta_flags)` tuples into `popularity.bin` (`YPOP` v1 header +
/// `count * 6` rank bytes + `count * 2` little-endian `u16` `CardMetaFlags` trailer `M2-B`).
pub fn encode_popularity_sidecar_with_flags(entries: &[(u32, u16, u16)]) -> Vec<u8> {
    let mut sorted: Vec<(u32, u16, u16)> = entries
        .iter()
        .copied()
        .filter(|&(id, rank, _)| id > 0 && rank > 0)
        .collect();
    sorted.sort_unstable_by_key(|&(id, rank, _)| (id, rank));
    sorted.dedup_by_key(|&mut (id, _, _)| id);

    let count = sorted.len().min(u16::MAX as usize);
    let mut buf = Vec::with_capacity(8 + count * 8);
    buf.extend_from_slice(POPULARITY_SIDECAR_MAGIC);
    buf.extend_from_slice(&POPULARITY_SIDECAR_VERSION.to_le_bytes());
    buf.extend_from_slice(&(count as u16).to_le_bytes());
    for &(card_id, pop_rank, _) in &sorted[..count] {
        buf.extend_from_slice(&card_id.to_le_bytes());
        buf.extend_from_slice(&pop_rank.to_le_bytes());
    }
    for &(_, _, flags) in &sorted[..count] {
        buf.extend_from_slice(&flags.to_le_bytes());
    }
    buf
}

/// Decodes `/data/popularity.bin` bytes into `(card_id, pop_rank)` pairs.
pub fn decode_popularity_sidecar(bytes: &[u8]) -> Result<Vec<(u32, u16)>, String> {
    if bytes.len() >= 8 && &bytes[0..4] == POPULARITY_SIDECAR_MAGIC {
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != POPULARITY_SIDECAR_VERSION {
            return Err(format!("Unsupported popularity.bin version: {version}"));
        }
        let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        let expected_len = 8 + count * 6;
        if bytes.len() < expected_len {
            return Err(format!(
                "Truncated popularity.bin: expected at least {expected_len} bytes, got {}",
                bytes.len()
            ));
        }
        let mut out = Vec::with_capacity(count);
        for chunk in bytes[8..expected_len].as_chunks::<6>().0 {
            let id = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let rank = u16::from_le_bytes([chunk[4], chunk[5]]);
            if id > 0 && rank > 0 {
                out.push((id, rank));
            }
        }
        return Ok(out);
    }
    bincode::deserialize::<Vec<(u32, u16)>>(bytes)
        .map_err(|e| format!("Invalid popularity sidecar bytes: {e}"))
}

/// Decodes `/data/popularity.bin` bytes into `(card_id, pop_rank, meta_flags)` tuples:
/// - `bytes.len() >= 8 + count * 8`: reads 2-byte LE `u16` `M2-B` trailer.
/// - `bytes.len() >= 8 + count * 7`: reads legacy 1-byte `u8` `M2-A` trailer (zero-extended to `u16`).
/// - `bytes.len() >= 8 + count * 6`: defaults flags to `0u16`.
pub fn decode_popularity_sidecar_with_flags(bytes: &[u8]) -> Result<Vec<(u32, u16, u16)>, String> {
    if bytes.len() >= 8 && &bytes[0..4] == POPULARITY_SIDECAR_MAGIC {
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != POPULARITY_SIDECAR_VERSION {
            return Err(format!("Unsupported popularity.bin version: {version}"));
        }
        let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        let expected_len = 8 + count * 6;
        if bytes.len() < expected_len {
            return Err(format!(
                "Truncated popularity.bin: expected at least {expected_len} bytes, got {}",
                bytes.len()
            ));
        }
        let trailer_u16 = if bytes.len() >= expected_len + count * 2 {
            Some(&bytes[expected_len..expected_len + count * 2])
        } else {
            None
        };
        let trailer_u8 = if trailer_u16.is_none() && bytes.len() >= expected_len + count {
            Some(&bytes[expected_len..expected_len + count])
        } else {
            None
        };
        let mut out = Vec::with_capacity(count);
        for (i, chunk) in bytes[8..expected_len].as_chunks::<6>().0.iter().enumerate() {
            let id = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let rank = u16::from_le_bytes([chunk[4], chunk[5]]);
            let flags = if let Some(t) = trailer_u16 {
                u16::from_le_bytes([t[i * 2], t[i * 2 + 1]])
            } else if let Some(t) = trailer_u8 {
                t[i] as u16
            } else {
                0u16
            };
            if id > 0 && rank > 0 {
                out.push((id, rank, flags));
            }
        }
        return Ok(out);
    }
    let pairs = bincode::deserialize::<Vec<(u32, u16)>>(bytes)
        .map_err(|e| format!("Invalid popularity sidecar bytes: {e}"))?;
    Ok(pairs
        .into_iter()
        .map(|(id, rank)| (id, rank, 0u16))
        .collect())
}

/// Lightweight card summary used by UI grids, explorer pagination, and `RequirementDrawerView`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSummary {
    pub id: u32,
    pub name: String,
    pub card_type_bits: u32,
    pub attribute_bits: u32,
    pub race_bits: u64,
    pub level: u8,
    pub scale: Option<u8>,
    pub atk: i32,
    pub def: i32,
    pub setcode: u64,
    pub art: Option<ArtPointer>,
    #[serde(default)]
    pub release_date: u16,
}

impl From<&CardData> for CardSummary {
    fn from(c: &CardData) -> Self {
        Self {
            id: c.id,
            name: c.name.clone(),
            card_type_bits: c.card_type.bits(),
            attribute_bits: c.attribute.bits(),
            race_bits: c.race.bits(),
            level: c.level_or_rank(),
            scale: if c.card_type.is_pendulum() {
                Some(c.left_scale())
            } else {
                None
            },
            atk: c.atk,
            def: c.def,
            setcode: c.setcode,
            art: c.art,
            release_date: c.release_date,
        }
    }
}

impl CardSummary {
    #[inline]
    pub const fn has_setcode(&self, target: u16) -> bool {
        crate::archetype::packed_setcode_matches(self.setcode, target)
    }

    #[inline]
    pub fn matches_filter(&self, filter: &CardSearchFilter, index: Option<&CardIndex>) -> bool {
        if !filter.matches_full(
            self.card_type_bits,
            self.race_bits,
            self.attribute_bits,
            self.level,
            self.scale,
            self.atk,
            self.def,
        ) {
            return false;
        }
        if filter.has_archetypes() {
            return filter
                .archetypes
                .iter()
                .map(String::as_str)
                .chain(filter.archetype.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|arch| {
                    if let Some(idx) = index {
                        idx.card_matches_archetype_filter(self.id, &self.name, self.setcode, arch)
                    } else {
                        contains_ignore_ascii_case(&self.name, arch)
                    }
                });
        }
        true
    }

    #[inline]
    pub fn to_sortable(&self, index: Option<&CardIndex>) -> SortableCard<'_> {
        let (popularity_score, centrality_score, resolved_rel, name_rank) = if let Some(idx) = index
        {
            let (pop, cent, idx_rel, rank) = idx.card_sort_metrics_with_rank(self.id);
            (
                pop,
                cent,
                if self.release_date > 0 {
                    self.release_date
                } else {
                    idx_rel
                },
                rank,
            )
        } else {
            (0, 0, self.release_date, 0)
        };
        SortableCard {
            id: self.id,
            name: &self.name,
            name_rank,
            card_type: CardType::from_bits_truncate(self.card_type_bits),
            atk: self.atk,
            def: self.def,
            level: self.level,
            scale: self.scale,
            release_date: resolved_rel,
            popularity_score,
            centrality_score,
        }
    }
}

/// Serializable wire format for `cards-index.bin`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardIndexSnapshot {
    pub version: u32,
    pub ids: Vec<u32>,
    pub aliases: Vec<u32>,
    pub conditional_aliases: Vec<Option<u32>>,
    pub card_types: Vec<CardType>,
    pub atks: Vec<i32>,
    pub defs: Vec<i32>,
    pub levels: Vec<u32>,
    pub races: Vec<Race>,
    pub attributes: Vec<Attribute>,
    pub setcodes: Vec<u64>,
    pub release_dates: Vec<u16>,
    pub name_lengths: Vec<u8>,
    pub names_utf8: String,
    pub desc_lengths: Vec<u16>,
    pub descs_utf8: String,
    pub archetypes: Vec<ArchetypeEntry>,
    /// Precomputed map from `mentioned_card_id` -> sorted list of `source_card_id`s that mention it as `EntitySpan::Card`.
    pub mentions_map: Vec<(u32, Vec<u32>)>,
    /// Precomputed `ResolvedArchetype` list so `CardIndex::from_snapshot` loads in O(A) without re-tokenizing all cards.
    #[serde(default)]
    pub resolved_archetypes: Vec<ResolvedArchetype>,
}

/// In-memory card & archetype database with O(1) lookups and inverted `"mentions X"` index.
#[derive(Debug, Clone)]
pub struct CardIndex {
    cards: Vec<CardData>,
    archetypes: Vec<ArchetypeEntry>,
    archetype_registry: ArchetypeRegistry,
    by_id: HashMap<u32, usize>,
    name_to_id: HashMap<String, u32>,
    archetype_by_name: HashMap<String, u16>,
    archetype_setcodes_by_name: HashMap<String, Vec<u16>>,
    /// `mentioned_card_id` -> set of `source_card_id`s whose parsed AST contains `EntitySpan::Card { id: mentioned_card_id }`.
    mentions_index: HashMap<u32, HashSet<u32>>,
    fuzzy_entries: OnceLock<Vec<SearchEntry>>,
    corpus_capabilities: OnceLock<[PoolCapabilities; 7]>,
    /// Precomputed 1-based alphabetical name rank per card index (`1..=N`) for O(1) tie-breaking.
    name_ranks: Vec<u32>,
    /// Precomputed PSCT support centrality per card index (`incoming_mentions * 100 + outgoing_mentions`).
    centrality_scores: Vec<u32>,
    /// External `popRank` per card index (`0` = unranked, `1..=65535` = rank where 1 is most popular).
    pop_ranks: Vec<u16>,
    /// Bit-packed `CardMetaFlags` (TCG/OCG/MD banlist status + staple flag + PSCT cohort + MD availability/rarity) per card index.
    meta_flags: Vec<u16>,
    /// Precomputed popularity score per card index (pure `pop_ranks` when `> 0`, falling back to `centrality_scores` when `0`).
    popularity_scores: Vec<u64>,
    ner: NerEngine,
}

impl Default for CardIndex {
    fn default() -> Self {
        Self::from_cards_and_archetypes(Vec::new(), Vec::new())
    }
}

impl CardIndex {
    /// Constructs a `CardIndex` from raw cards and archetypes, automatically compiling
    /// the `LeftmostLongest` NER automaton and precomputing the ruling-accurate `mentions_index`.
    pub fn from_cards_and_archetypes(
        mut cards: Vec<CardData>,
        archetypes: Vec<ArchetypeEntry>,
    ) -> Self {
        // Detect zone-conditional name replacements (e.g., "This card's name becomes \"Cyber Dragon\" while on the field or in the GY")
        let mut temp_name_to_id: HashMap<String, u32> = HashMap::with_capacity(cards.len());
        for c in &cards {
            temp_name_to_id.insert(c.name.to_ascii_lowercase(), c.id);
        }
        for c in &mut cards {
            if c.conditional_alias.is_none() {
                c.conditional_alias = detect_conditional_alias(&c.desc, &temp_name_to_id);
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        let archetypes = Self::reconcile_archetypes_with_cards(&mut cards, archetypes);

        let (by_id, name_to_id, archetype_by_name, archetype_setcodes_by_name, ner) =
            build_lookup_tables(&cards, &archetypes);

        let mut index = Self {
            cards,
            archetypes,
            archetype_registry: ArchetypeRegistry::default(),
            by_id,
            name_to_id,
            archetype_by_name,
            archetype_setcodes_by_name,
            mentions_index: HashMap::new(),
            fuzzy_entries: OnceLock::new(),
            corpus_capabilities: OnceLock::new(),
            name_ranks: Vec::new(),
            centrality_scores: Vec::new(),
            pop_ranks: Vec::new(),
            meta_flags: Vec::new(),
            popularity_scores: Vec::new(),
            ner,
        };

        index.rebuild_mentions_index();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (archetypes, archetype_registry) = ArchetypeRegistry::build(
                &index.cards,
                index.archetypes,
                &index.name_to_id,
                &index.mentions_index,
            );
            index.archetypes = archetypes;
            index.archetype_registry = archetype_registry;
        }
        #[cfg(target_arch = "wasm32")]
        {
            index.archetype_registry =
                ArchetypeRegistry::build_minimal(&index.cards, &index.archetypes);
        }
        index.build_centrality_and_popularity();
        index
    }

    /// Reconstructs a `CardIndex` from a `CardIndexSnapshot` (loaded from `cards-index.bin`).
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    pub fn from_snapshot(mut snapshot: CardIndexSnapshot) -> Self {
        let n = snapshot
            .ids
            .len()
            .min(snapshot.aliases.len())
            .min(snapshot.conditional_aliases.len())
            .min(snapshot.card_types.len())
            .min(snapshot.atks.len())
            .min(snapshot.defs.len())
            .min(snapshot.levels.len())
            .min(snapshot.races.len())
            .min(snapshot.attributes.len())
            .min(snapshot.setcodes.len())
            .min(snapshot.release_dates.len())
            .min(snapshot.name_lengths.len())
            .min(snapshot.desc_lengths.len());
        let mut cards = Vec::with_capacity(n);
        let mut n_off = 0usize;
        let mut d_off = 0usize;
        for i in 0..n {
            let nl = snapshot.name_lengths[i] as usize;
            let dl = snapshot.desc_lengths[i] as usize;
            let n_end = n_off.saturating_add(nl);
            let d_end = d_off.saturating_add(dl);
            let name = snapshot
                .names_utf8
                .get(n_off..n_end)
                .unwrap_or("")
                .to_string();
            let desc = snapshot
                .descs_utf8
                .get(d_off..d_end)
                .unwrap_or("")
                .to_string();
            n_off = n_end;
            d_off = d_end;
            cards.push(CardData {
                id: snapshot.ids[i],
                alias: snapshot.aliases[i],
                conditional_alias: snapshot.conditional_aliases[i],
                name,
                card_type: snapshot.card_types[i],
                atk: snapshot.atks[i],
                def: snapshot.defs[i],
                level: snapshot.levels[i],
                race: snapshot.races[i],
                attribute: snapshot.attributes[i],
                setcode: snapshot.setcodes[i],
                desc,
                art: None,
                release_date: snapshot.release_dates[i],
            });
        }

        #[cfg(not(target_arch = "wasm32"))]
        if snapshot.resolved_archetypes.is_empty() {
            snapshot.archetypes =
                Self::reconcile_archetypes_with_cards(&mut cards, snapshot.archetypes);
        }
        let (by_id, name_to_id, archetype_by_name, archetype_setcodes_by_name, ner) =
            build_lookup_tables(&cards, &snapshot.archetypes);

        let mut mentions_index: HashMap<u32, HashSet<u32>> =
            HashMap::with_capacity(snapshot.mentions_map.len());
        for (target_id, sources) in snapshot.mentions_map {
            mentions_index.insert(target_id, sources.into_iter().collect());
        }

        let mut idx = Self {
            cards,
            archetypes: snapshot.archetypes,
            archetype_registry: ArchetypeRegistry::default(),
            by_id,
            name_to_id,
            archetype_by_name,
            archetype_setcodes_by_name,
            mentions_index,
            fuzzy_entries: OnceLock::new(),
            corpus_capabilities: OnceLock::new(),
            name_ranks: Vec::new(),
            centrality_scores: Vec::new(),
            pop_ranks: Vec::new(),
            meta_flags: Vec::new(),
            popularity_scores: Vec::new(),
            ner,
        };
        if idx.mentions_index.is_empty() && !idx.cards.is_empty() {
            idx.rebuild_mentions_index();
        } else if !idx.cards.is_empty() {
            for (token_id, token_needle) in [
                (3285552u32, "\"adventurer token\""),
                (21593978u32, "\"engine token\""),
            ] {
                if !idx.mentions_index.contains_key(&token_id) {
                    let mut tok_mentions = HashSet::new();
                    for c in &idx.cards {
                        if c.id != token_id && contains_ignore_ascii_case(&c.desc, token_needle) {
                            tok_mentions.insert(c.id);
                        }
                    }
                    if !tok_mentions.is_empty() {
                        idx.mentions_index.insert(token_id, tok_mentions);
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !snapshot.resolved_archetypes.is_empty() {
            idx.archetype_registry = ArchetypeRegistry::from_resolved(snapshot.resolved_archetypes);
        } else {
            let (archetypes, archetype_registry) = ArchetypeRegistry::build(
                &idx.cards,
                idx.archetypes,
                &idx.name_to_id,
                &idx.mentions_index,
            );
            idx.archetypes = archetypes;
            idx.archetype_registry = archetype_registry;
        }
        #[cfg(target_arch = "wasm32")]
        {
            idx.archetype_registry = if !snapshot.resolved_archetypes.is_empty() {
                ArchetypeRegistry::from_resolved(snapshot.resolved_archetypes)
            } else {
                ArchetypeRegistry::build_minimal(&idx.cards, &idx.archetypes)
            };
        }
        idx.build_centrality_and_popularity();
        idx
    }

    /// Exports the index to a `CardIndexSnapshot` suitable for `bincode` serialization.
    pub fn to_snapshot(&self) -> CardIndexSnapshot {
        let mut mentions_map: Vec<(u32, Vec<u32>)> = self
            .mentions_index
            .iter()
            .map(|(&target_id, set)| {
                let mut vec: Vec<u32> = set.iter().copied().collect();
                vec.sort_unstable();
                (target_id, vec)
            })
            .collect();
        mentions_map.sort_by_key(|(id, _)| *id);

        let n = self.cards.len();
        let mut ids = Vec::with_capacity(n);
        let mut aliases = Vec::with_capacity(n);
        let mut conditional_aliases = Vec::with_capacity(n);
        let mut card_types = Vec::with_capacity(n);
        let mut atks = Vec::with_capacity(n);
        let mut defs = Vec::with_capacity(n);
        let mut levels = Vec::with_capacity(n);
        let mut races = Vec::with_capacity(n);
        let mut attributes = Vec::with_capacity(n);
        let mut setcodes = Vec::with_capacity(n);
        let mut release_dates = Vec::with_capacity(n);
        let mut name_lengths = Vec::with_capacity(n);
        let mut desc_lengths = Vec::with_capacity(n);
        let total_names_bytes: usize = self.cards.iter().map(|c| c.name.len()).sum();
        let total_descs_bytes: usize = self.cards.iter().map(|c| c.desc.len()).sum();
        let mut names_utf8 = String::with_capacity(total_names_bytes);
        let mut descs_utf8 = String::with_capacity(total_descs_bytes);

        for card in &self.cards {
            ids.push(card.id);
            aliases.push(card.alias);
            conditional_aliases.push(card.conditional_alias);
            card_types.push(card.card_type);
            atks.push(card.atk);
            defs.push(card.def);
            levels.push(card.level);
            races.push(card.race);
            attributes.push(card.attribute);
            setcodes.push(card.setcode);
            release_dates.push(card.release_date);
            name_lengths.push(card.name.len() as u8);
            names_utf8.push_str(&card.name);
            desc_lengths.push(card.desc.len() as u16);
            descs_utf8.push_str(&card.desc);
        }

        CardIndexSnapshot {
            version: CARD_INDEX_SNAPSHOT_VERSION,
            ids,
            aliases,
            conditional_aliases,
            card_types,
            atks,
            defs,
            levels,
            races,
            attributes,
            setcodes,
            release_dates,
            name_lengths,
            names_utf8,
            desc_lengths,
            descs_utf8,
            archetypes: self.archetypes.clone(),
            mentions_map,
            resolved_archetypes: self.archetype_registry.resolved_archetypes().to_vec(),
        }
    }

    pub fn to_bincode_bytes(&self) -> Result<Vec<u8>, bincode::Error> {
        bincode::serialize(&self.to_snapshot())
    }

    pub fn from_bincode_bytes(bytes: &[u8]) -> Result<Self, bincode::Error> {
        if bytes.len() < 4 {
            return Err(Box::new(bincode::ErrorKind::Custom(
                "Truncated CardIndexSnapshot header".to_string(),
            )));
        }
        let header_version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if header_version != CARD_INDEX_SNAPSHOT_VERSION {
            return Err(Box::new(bincode::ErrorKind::Custom(format!(
                "Unsupported CardIndexSnapshot version {header_version} (expected {CARD_INDEX_SNAPSHOT_VERSION})"
            ))));
        }
        let snapshot: CardIndexSnapshot = bincode::deserialize(bytes)?;
        if snapshot.version != CARD_INDEX_SNAPSHOT_VERSION {
            return Err(Box::new(bincode::ErrorKind::Custom(format!(
                "Mismatched CardIndexSnapshot version {} (expected {CARD_INDEX_SNAPSHOT_VERSION})",
                snapshot.version
            ))));
        }
        Ok(Self::from_snapshot(snapshot))
    }

    fn rebuild_mentions_index(&mut self) {
        let mut mentions_map: HashMap<u32, HashSet<u32>> = HashMap::new();
        for card in &self.cards {
            let (pend_blocks, monster_blocks) = split_card_text(&card.desc, Some(card.card_type));
            let mut doc = CardDocument {
                raw_text: card.desc.clone(),
                pendulum_blocks: pend_blocks,
                monster_blocks,
                unclassified_warnings: Vec::new(),
            };
            annotate_document(&mut doc, Some(self));

            for block in doc.all_blocks() {
                let is_restriction = matches!(block, Block::RestrictionBlock { .. });
                let mut block_entities = Vec::new();
                block.collect_entities(&mut block_entities);
                for ann in block_entities {
                    match &ann.entity {
                        EntitySpan::Card { id, .. } if *id != 0 => {
                            if is_negative_or_excluded_card_reference(&doc.raw_text, ann.span) {
                                continue;
                            }
                            // Self-references inside a card's own OPT restriction ("You can only use this effect of 'X' once per turn"
                            // or "...to activate this effect of 'X'") do not count as cross-card mentions
                            if (*id == card.id || *id == card.canonical_id())
                                && (is_restriction
                                    || is_restriction_self_reference(&doc.raw_text, ann.span)
                                    || doc.raw_text[..ann.span.start.min(doc.raw_text.len())]
                                        .to_ascii_lowercase()
                                        .trim_end()
                                        .ends_with("other than"))
                            {
                                continue;
                            }
                            mentions_map.entry(*id).or_default().insert(card.id);
                            if let Some(target_card) = self.get_card(*id) {
                                let canon = target_card.canonical_id();
                                if canon != *id {
                                    mentions_map.entry(canon).or_default().insert(card.id);
                                }
                            }
                        }
                        EntitySpan::Token { name } => {
                            if let Some(token_id) = self.lookup_card_id_by_name(name) {
                                if token_id != 0 && card.id != token_id {
                                    mentions_map.entry(token_id).or_default().insert(card.id);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.mentions_index = mentions_map;
    }

    #[inline]
    fn fuzzy_entries(&self) -> &[SearchEntry] {
        self.fuzzy_entries.get_or_init(|| {
            self.cards
                .iter()
                .map(|card| {
                    let mentions_count = self
                        .mentions_index
                        .get(&card.id)
                        .map(|s| s.len())
                        .unwrap_or(0);
                    SearchEntry::new(&card.name, mentions_count)
                })
                .collect()
        })
    }

    /// Returns `true` if the lazy fuzzy search entry table has been initialized.
    #[inline]
    pub fn is_fuzzy_entries_initialized(&self) -> bool {
        self.fuzzy_entries.get().is_some()
    }

    /// Pre-warms the fuzzy search entry table if not already initialized.
    #[inline]
    pub fn warm_fuzzy_entries(&self) {
        let _ = self.fuzzy_entries();
    }

    #[inline]
    pub(crate) fn corpus_capabilities(&self) -> &[PoolCapabilities; 7] {
        self.corpus_capabilities
            .get_or_init(|| PoolCapabilities::compute_corpus_table(&self.cards))
    }

    fn build_centrality_and_popularity(&mut self) {
        let n = self.cards.len();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a_idx, &b_idx| {
            cmp_card_names_ascii_insensitive(
                &self.cards[a_idx].name,
                self.cards[a_idx].id,
                &self.cards[b_idx].name,
                self.cards[b_idx].id,
            )
        });
        let mut name_ranks = vec![0u32; n];
        for (rank_zero, &card_idx) in order.iter().enumerate() {
            name_ranks[card_idx] = (rank_zero + 1) as u32;
        }
        self.name_ranks = name_ranks;

        let mut incoming = vec![0u32; n];
        let mut outgoing = vec![0u32; n];

        for (&target_id, sources) in &self.mentions_index {
            let count = sources.len() as u32;
            if let Some(&t_idx) = self.by_id.get(&target_id) {
                incoming[t_idx] = incoming[t_idx].saturating_add(count);
            }
            for &src_id in sources {
                if let Some(&s_idx) = self.by_id.get(&src_id) {
                    outgoing[s_idx] = outgoing[s_idx].saturating_add(1);
                }
            }
        }

        // Propagate canonical incoming mentions to alias cards
        for (idx, card) in self.cards.iter().enumerate() {
            let canon = card.canonical_id();
            if canon != card.id {
                if let Some(&c_idx) = self.by_id.get(&canon) {
                    incoming[idx] = incoming[idx].max(incoming[c_idx]);
                }
            }
        }

        self.centrality_scores = (0..n)
            .map(|idx| {
                incoming[idx]
                    .saturating_mul(100)
                    .saturating_add(outgoing[idx])
            })
            .collect();
        self.pop_ranks = vec![0u16; n];
        self.meta_flags = vec![0u16; n];
        self.seed_builtin_meta_flags();
        self.popularity_scores = vec![0u64; n];
        self.recompute_all_popularity_scores();
    }

    fn seed_builtin_meta_flags(&mut self) {
        use BanlistStatus::{Forbidden, Limited, SemiLimited, Unlimited};
        use MasterDuelRarity::{SuperRare as SR, UltraRare as UR};
        const BUILTIN_DEFAULTS: &[(u32, CardMetaFlags)] = &[
            (
                55144522,
                CardMetaFlags::new(Forbidden, Forbidden, true)
                    .with_master_duel(true, Forbidden, UR),
            ), // Pot of Greed
            (
                79571449,
                CardMetaFlags::new(Forbidden, Forbidden, false)
                    .with_master_duel(true, Forbidden, UR),
            ), // Graceful Charity
            (
                23434538,
                CardMetaFlags::new(Forbidden, SemiLimited, true)
                    .with_master_duel(true, Limited, UR),
            ), // Maxx "C"
            (
                84815190,
                CardMetaFlags::new(Forbidden, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Baronne de Fleur
            (
                83764718,
                CardMetaFlags::new(Limited, Limited, true).with_master_duel(true, Limited, UR),
            ), // Monster Reborn
            (
                24224830,
                CardMetaFlags::new(Limited, SemiLimited, true)
                    .with_master_duel(true, Forbidden, UR),
            ), // Called by the Grave
            (
                18144506,
                CardMetaFlags::new(Limited, Limited, true).with_master_duel(true, Limited, UR),
            ), // Harpie's Feather Duster
            (
                14558127,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Ash Blossom & Joyous Spring
            (
                10045474,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Infinite Impermanence
            (
                97268402,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Effect Veiler
            (
                27204311,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Nibiru, the Primal Being
            (
                94145021,
                CardMetaFlags::new(Unlimited, Unlimited, true).with_master_duel(
                    true,
                    SemiLimited,
                    SR,
                ),
            ), // Droll & Lock Bird
            (
                24508238,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, SR),
            ), // D.D. Crow
            (
                65681983,
                CardMetaFlags::new(Limited, Limited, true).with_master_duel(true, Limited, UR),
            ), // Crossout Designator
            (
                54693926,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Dark Ruler No More
            (
                24299458,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Forbidden Droplet
            (
                15693423,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, SR),
            ), // Evenly Matched
            (
                12580477,
                CardMetaFlags::new(SemiLimited, SemiLimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Raigeki
            (
                32909498,
                CardMetaFlags::new(Unlimited, Forbidden, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Kashtira Fenrir
            (
                29301450,
                CardMetaFlags::new(Unlimited, Limited, true).with_master_duel(true, Unlimited, UR),
            ), // S:P Little Knight
            (
                86066372,
                CardMetaFlags::new(Unlimited, Unlimited, true)
                    .with_master_duel(true, Unlimited, UR),
            ), // Accesscode Talker
            (
                82732705,
                CardMetaFlags::new(Limited, Unlimited, false).with_master_duel(true, Limited, SR),
            ), // Skill Drain
        ];
        for &(id, flags) in BUILTIN_DEFAULTS {
            if let Some(&idx) = self.by_id.get(&id) {
                self.meta_flags[idx] = flags.0;
            }
        }
        self.propagate_alias_meta_flags();
        for idx in 0..self.cards.len() {
            let cohort = self.cards[idx].psct_cohort();
            self.meta_flags[idx] = CardMetaFlags(self.meta_flags[idx])
                .with_psct_cohort(cohort)
                .0;
        }
    }

    fn propagate_alias_meta_flags(&mut self) {
        for idx in 0..self.cards.len() {
            let canon = self.cards[idx].canonical_id();
            if canon != self.cards[idx].id {
                if let Some(&c_idx) = self.by_id.get(&canon) {
                    let cur_flags = CardMetaFlags(self.meta_flags[idx]);
                    let canon_flags = CardMetaFlags(self.meta_flags[c_idx]);
                    if cur_flags.0 == 0 {
                        self.meta_flags[idx] = canon_flags.0;
                    } else if canon_flags.0 != 0 {
                        self.meta_flags[idx] = cur_flags.fill_missing_from(canon_flags).0;
                    }
                }
            }
        }
    }

    #[inline]
    fn compute_composite_popularity_at(&self, idx: usize) -> u64 {
        let rank = self.pop_ranks[idx];
        if rank > 0 {
            (100_000u64.saturating_sub(rank as u64)) * 100_000_000
        } else {
            // Fallback only when no popularity.bin sidecar is loaded (e.g. unit tests)
            self.centrality_scores[idx] as u64
        }
    }

    fn recompute_all_popularity_scores(&mut self) {
        for idx in 0..self.cards.len() {
            self.popularity_scores[idx] = self.compute_composite_popularity_at(idx);
        }
    }

    /// Applies external `popRank` entries (`1` = most popular) and updates popularity scores.
    pub fn set_popularity_ranks(&mut self, ranks: &[(u32, u16)]) {
        self.pop_ranks.fill(0);
        for &(card_id, pop_rank) in ranks {
            if pop_rank == 0 {
                continue;
            }
            if let Some(&idx) = self.by_id.get(&card_id) {
                let cur = self.pop_ranks[idx];
                if cur == 0 || pop_rank < cur {
                    self.pop_ranks[idx] = pop_rank;
                }
            }
        }
        for idx in 0..self.cards.len() {
            let canon = self.cards[idx].canonical_id();
            if canon != self.cards[idx].id && self.pop_ranks[idx] == 0 {
                if let Some(&c_idx) = self.by_id.get(&canon) {
                    self.pop_ranks[idx] = self.pop_ranks[c_idx];
                }
            }
        }
        self.recompute_all_popularity_scores();
    }

    /// Applies external `(card_id, pop_rank, meta_flags)` entries and updates popularity scores & banlist/staple/Master Duel flags.
    pub fn set_popularity_ranks_with_flags(&mut self, entries: &[(u32, u16, u16)]) {
        self.pop_ranks.fill(0);
        let has_any_flags = entries.iter().any(|&(_, _, f)| f != 0);
        if has_any_flags {
            self.meta_flags.fill(0);
        }
        for &(card_id, pop_rank, flags) in entries {
            if pop_rank == 0 {
                continue;
            }
            if let Some(&idx) = self.by_id.get(&card_id) {
                let cur = self.pop_ranks[idx];
                let is_better_rank = cur == 0 || pop_rank < cur;
                if is_better_rank {
                    self.pop_ranks[idx] = pop_rank;
                }
                if flags != 0 {
                    let incoming = CardMetaFlags(flags);
                    let existing = CardMetaFlags(self.meta_flags[idx]);
                    if existing.0 == 0 {
                        self.meta_flags[idx] = incoming.0;
                    } else if is_better_rank {
                        // Winning rank's explicit flags take precedence; only fill unset fields from prior entry.
                        self.meta_flags[idx] = incoming.fill_missing_from(existing).0;
                    } else {
                        self.meta_flags[idx] = existing.fill_missing_from(incoming).0;
                    }
                }
            }
        }
        for idx in 0..self.cards.len() {
            let canon = self.cards[idx].canonical_id();
            if canon != self.cards[idx].id {
                if let Some(&c_idx) = self.by_id.get(&canon) {
                    if self.pop_ranks[idx] == 0 {
                        self.pop_ranks[idx] = self.pop_ranks[c_idx];
                    }
                    let cur_flags = CardMetaFlags(self.meta_flags[idx]);
                    let canon_flags = CardMetaFlags(self.meta_flags[c_idx]);
                    if cur_flags.0 == 0 {
                        self.meta_flags[idx] = canon_flags.0;
                    } else if canon_flags.0 != 0 {
                        self.meta_flags[idx] = cur_flags.fill_missing_from(canon_flags).0;
                    }
                }
            }
            if ((self.meta_flags[idx] >> 5) & 0b11) == 0 {
                let cohort = self.cards[idx].psct_cohort();
                self.meta_flags[idx] = CardMetaFlags(self.meta_flags[idx])
                    .with_psct_cohort(cohort)
                    .0;
            }
        }
        self.recompute_all_popularity_scores();
    }

    /// Decodes `/data/popularity.bin` bytes (including the `M2-B` 2-byte `u16` or legacy `M2-A` 1-byte `CardMetaFlags` trailer when present)
    /// and applies `popRank` and banlist/staple/Master Duel metadata to `self`.
    pub fn apply_popularity_sidecar_bytes(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let entries = decode_popularity_sidecar_with_flags(bytes)?;
        let count = entries.len();
        self.set_popularity_ranks_with_flags(&entries);
        Ok(count)
    }

    /// Returns the bit-packed `CardMetaFlags` (TCG/OCG/MD banlist status + staple flag + PSCT cohort + MD availability/rarity) for `card_id` in $O(1)$.
    #[inline]
    pub fn card_meta_flags(&self, card_id: u32) -> CardMetaFlags {
        self.by_id
            .get(&card_id)
            .and_then(|&idx| self.meta_flags.get(idx).copied())
            .map(CardMetaFlags)
            .unwrap_or_default()
    }

    /// Returns the `PsctCohort` (`ModernPsct`, `EarlyPsct`, `LegacyPrePsct`) for `card_id` in $O(1)$.
    #[inline]
    pub fn card_psct_cohort(&self, card_id: u32) -> PsctCohort {
        self.by_id
            .get(&card_id)
            .map(|&idx| self.cards[idx].psct_cohort())
            .unwrap_or_default()
    }

    /// Returns the number of distinct cards in the corpus whose PSCT text explicitly mentions `card_id`
    /// (resolving `canonical_id()` for alias cards) in $O(1)$ without heap allocations.
    #[inline]
    pub fn incoming_mentions_count(&self, card_id: u32) -> usize {
        let target_id = self
            .by_id
            .get(&card_id)
            .map(|&idx| self.cards[idx].canonical_id())
            .unwrap_or(card_id);
        self.mentions_index
            .get(&target_id)
            .map(HashSet::len)
            .unwrap_or(0)
    }

    /// Returns the popularity score for `card_id`.
    #[inline]
    pub fn card_popularity_score(&self, card_id: u32) -> u64 {
        self.by_id
            .get(&card_id)
            .map(|&idx| self.popularity_scores[idx])
            .unwrap_or(0)
    }

    /// Returns the precomputed PSCT support centrality score for `card_id`.
    #[inline]
    pub fn card_centrality_score(&self, card_id: u32) -> u32 {
        self.by_id
            .get(&card_id)
            .map(|&idx| self.centrality_scores[idx])
            .unwrap_or(0)
    }

    /// Returns `(popularity_score, centrality_score, release_date)` for `card_id` in a single `by_id` lookup.
    #[inline]
    pub fn card_sort_metrics(&self, card_id: u32) -> (u64, u32, u16) {
        let (pop, cent, rel, _) = self.card_sort_metrics_with_rank(card_id);
        (pop, cent, rel)
    }

    /// Returns `(popularity_score, centrality_score, release_date, name_rank)` for `card_id` in a single `by_id` lookup.
    #[inline]
    pub fn card_sort_metrics_with_rank(&self, card_id: u32) -> (u64, u32, u16, u32) {
        self.by_id
            .get(&card_id)
            .map(|&idx| {
                (
                    self.popularity_scores[idx],
                    self.centrality_scores[idx],
                    self.cards[idx].release_date,
                    self.name_ranks[idx],
                )
            })
            .unwrap_or((0, 0, 0, 0))
    }

    /// Classifies `card_id` into a coarse `MatchTier` against `query` using the precomputed
    /// `SearchEntry` in `self.fuzzy_entries` with zero heap allocations, falling back to
    /// `match_tier_name(fallback_name, query)` for unindexed custom cards.
    #[inline]
    pub fn match_card_tier(
        &self,
        card_id: u32,
        fallback_name: &str,
        query: &PreparedQuery,
    ) -> Option<MatchTier> {
        if let Some(&idx) = self.by_id.get(&card_id) {
            self.fuzzy_entries()[idx].match_tier(query)
        } else {
            match_tier_name(fallback_name, query)
        }
    }

    /// Scores `card_id` against `query` using the precomputed `SearchEntry` in `self.fuzzy_entries`
    /// with zero heap allocations, falling back to `score_name(fallback_name, query)` for unindexed custom cards.
    #[inline]
    pub fn score_card_fuzzy(
        &self,
        card_id: u32,
        fallback_name: &str,
        query: &PreparedQuery,
    ) -> Option<i32> {
        if let Some(&idx) = self.by_id.get(&card_id) {
            self.fuzzy_entries()[idx].score(query)
        } else {
            score_name(fallback_name, query)
        }
    }

    /// Returns the Layer A MDM `popRank` (`1..=65535`) for `card_id`, or `None` if unranked.
    #[inline]
    pub fn card_pop_rank(&self, card_id: u32) -> Option<u16> {
        self.by_id.get(&card_id).and_then(|&idx| {
            let r = self.pop_ranks[idx];
            if r > 0 {
                Some(r)
            } else {
                None
            }
        })
    }

    #[inline]
    fn sortable_at(&self, idx: usize) -> SortableCard<'_> {
        let c = &self.cards[idx];
        SortableCard {
            id: c.id,
            name: &c.name,
            name_rank: self.name_ranks[idx],
            card_type: c.card_type,
            atk: c.atk,
            def: c.def,
            level: c.level_or_rank(),
            scale: if c.card_type.is_pendulum() {
                Some(c.left_scale())
            } else {
                None
            },
            release_date: c.release_date,
            popularity_score: self.popularity_scores[idx],
            centrality_score: self.centrality_scores[idx],
        }
    }

    /// Searches non-Token cards by name (with optional archetype filter), returning `(total_matches, top_limit_matches)`.
    pub fn search_cards_by_name(
        &self,
        query: &str,
        archetype: Option<&str>,
        limit: usize,
    ) -> (usize, Vec<&CardData>) {
        let prepared_arch = archetype
            .map(|arch| self.archetype_registry.prepare_filter(arch))
            .unwrap_or(PreparedArchetypeFilter::None);

        self.search_cards_by_name_with_filter(query, limit, |c| prepared_arch.matches_card(c))
    }

    /// Searches non-Token cards matching a multi-faceted `CardSearchFilter` and optional fuzzy name query,
    /// always enforcing `filter.effective_sort()`:
    /// - For `CardSortField::Popularity`: sorts by `(MatchTier, compare_sortable_cards(..., Popularity, sort_dir))`.
    /// - For all other `CardSortField`s: sorts strictly by `compare_sortable_cards(..., sort_field, sort_dir)`.
    pub fn filter_cards(
        &self,
        query: &str,
        filter: &CardSearchFilter,
        limit: usize,
    ) -> (usize, Vec<&CardData>) {
        let prepared_arch = filter.prepare_archetype_filter(&self.archetype_registry);
        let (sort_field, sort_dir) = filter.effective_sort();

        if query.trim().is_empty() {
            let mut matched_indices: Vec<usize> = self
                .cards
                .iter()
                .enumerate()
                .filter_map(|(idx, card)| {
                    if !card.card_type.contains(CardType::TOKEN)
                        && filter.matches_card_with_prepared_archetype(card, &prepared_arch)
                    {
                        Some(idx)
                    } else {
                        None
                    }
                })
                .collect();
            let total = matched_indices.len();
            if limit == 0 {
                return (total, Vec::new());
            }
            let cmp = |&a_idx: &usize, &b_idx: &usize| {
                compare_sortable_cards(
                    &self.sortable_at(a_idx),
                    &self.sortable_at(b_idx),
                    sort_field,
                    sort_dir,
                )
            };
            if limit < total {
                matched_indices.select_nth_unstable_by(limit - 1, cmp);
                matched_indices.truncate(limit);
            }
            matched_indices.sort_unstable_by(cmp);
            let top = matched_indices
                .into_iter()
                .map(|idx| &self.cards[idx])
                .collect();
            return (total, top);
        }

        let prepared = PreparedQuery::new(query);
        let fuzzy_entries = self.fuzzy_entries();
        let mut matched: Vec<(MatchTier, usize)> = Vec::new();
        for (idx, entry) in fuzzy_entries.iter().enumerate() {
            let Some(tier) = entry.match_tier(&prepared) else {
                continue;
            };
            let card = &self.cards[idx];
            if card.card_type.contains(CardType::TOKEN)
                || !filter.matches_card_with_prepared_archetype(card, &prepared_arch)
            {
                continue;
            }
            matched.push((tier, idx));
        }

        let total = matched.len();
        if limit == 0 {
            return (total, Vec::new());
        }
        if sort_field == CardSortField::Popularity {
            let cmp = |&(ta, a_idx): &(MatchTier, usize), &(tb, b_idx): &(MatchTier, usize)| {
                ta.cmp(&tb).then_with(|| {
                    compare_sortable_cards(
                        &self.sortable_at(a_idx),
                        &self.sortable_at(b_idx),
                        CardSortField::Popularity,
                        sort_dir,
                    )
                })
            };
            if limit < total {
                matched.select_nth_unstable_by(limit - 1, cmp);
                matched.truncate(limit);
            }
            matched.sort_unstable_by(cmp);
        } else {
            let cmp = |&(_, a_idx): &(MatchTier, usize), &(_, b_idx): &(MatchTier, usize)| {
                compare_sortable_cards(
                    &self.sortable_at(a_idx),
                    &self.sortable_at(b_idx),
                    sort_field,
                    sort_dir,
                )
            };
            if limit < total {
                matched.select_nth_unstable_by(limit - 1, cmp);
                matched.truncate(limit);
            }
            matched.sort_unstable_by(cmp);
        }

        let top = matched
            .into_iter()
            .map(|(_, idx)| &self.cards[idx])
            .collect();
        (total, top)
    }

    /// Searches non-Token cards matching `filter` by fuzzy name scoring, returning `(total_matches, top_limit_matches)`.
    pub fn search_cards_by_name_with_filter<F>(
        &self,
        query: &str,
        limit: usize,
        filter: F,
    ) -> (usize, Vec<&CardData>)
    where
        F: Fn(&CardData) -> bool,
    {
        if query.trim().is_empty() {
            let mut matched_indices: Vec<usize> = self
                .cards
                .iter()
                .enumerate()
                .filter_map(|(idx, card)| {
                    if !card.card_type.contains(CardType::TOKEN) && filter(card) {
                        Some(idx)
                    } else {
                        None
                    }
                })
                .collect();
            let total = matched_indices.len();
            if limit == 0 {
                return (total, Vec::new());
            }
            let cmp = |&a_idx: &usize, &b_idx: &usize| {
                compare_sortable_cards(
                    &self.sortable_at(a_idx),
                    &self.sortable_at(b_idx),
                    CardSortField::Popularity,
                    SortDirection::Desc,
                )
            };
            if limit < total {
                matched_indices.select_nth_unstable_by(limit - 1, cmp);
                matched_indices.truncate(limit);
            }
            matched_indices.sort_unstable_by(cmp);
            let top = matched_indices
                .into_iter()
                .map(|idx| &self.cards[idx])
                .collect();
            return (total, top);
        }

        let prepared = PreparedQuery::new(query);
        let fuzzy_entries = self.fuzzy_entries();
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (idx, entry) in fuzzy_entries.iter().enumerate() {
            let Some(s) = entry.score(&prepared) else {
                continue;
            };
            let card = &self.cards[idx];
            if card.card_type.contains(CardType::TOKEN) || !filter(card) {
                continue;
            }
            scored.push((s, idx));
        }

        let total = scored.len();
        scored.sort_unstable_by(|&(sa, a_idx), &(sb, b_idx)| {
            sb.cmp(&sa)
                .then_with(|| self.popularity_scores[b_idx].cmp(&self.popularity_scores[a_idx]))
                .then_with(|| self.centrality_scores[b_idx].cmp(&self.centrality_scores[a_idx]))
                .then_with(|| self.name_ranks[a_idx].cmp(&self.name_ranks[b_idx]))
        });
        let top = scored
            .into_iter()
            .take(limit)
            .map(|(_, idx)| &self.cards[idx])
            .collect();
        (total, top)
    }

    #[inline]
    pub fn cards(&self) -> &[CardData] {
        &self.cards
    }

    #[inline]
    pub fn archetypes(&self) -> &[ArchetypeEntry] {
        &self.archetypes
    }

    #[inline]
    pub fn archetype_registry(&self) -> &ArchetypeRegistry {
        &self.archetype_registry
    }

    /// Returns all canonical `ResolvedArchetype` entries that `card` belongs to,
    /// ordered from most specific/direct to broadest/support, with pipe-separated
    /// setcode aliases deduplicated.
    #[inline]
    pub fn archetypes_for_card(&self, card: &CardData) -> Vec<&ResolvedArchetype> {
        self.archetype_registry.archetypes_for_card(card)
    }

    /// Returns all non-Token cards belonging to a resolved `arch` in `O(M)` via `by_id`.
    #[inline]
    pub fn cards_for_resolved_archetype(&self, arch: &ResolvedArchetype) -> Vec<&CardData> {
        self.archetype_registry
            .cards_for_resolved_archetype(&self.cards, &self.by_id, arch)
    }

    /// Counts all non-Token cards belonging to a resolved `arch` in `O(M)` without heap allocation.
    #[inline]
    pub fn count_cards_for_resolved_archetype(&self, arch: &ResolvedArchetype) -> usize {
        self.archetype_registry
            .count_cards_for_resolved_archetype(&self.cards, &self.by_id, arch)
    }

    /// Returns all non-Token cards belonging to `query_arch` (including setcode members,
    /// word-bounded name members, and direct PSCT central-card support).
    pub fn cards_in_archetype(&self, query_arch: &str) -> Vec<&CardData> {
        self.archetype_registry
            .cards_in_archetype(&self.cards, &self.by_id, query_arch)
    }

    /// Evaluates whether a card (`card_id`, `card_name`, `card_setcode`) matches `query_arch`
    /// using the centralized `ArchetypeRegistry`.
    #[inline]
    pub fn card_matches_archetype_filter(
        &self,
        card_id: u32,
        card_name: &str,
        card_setcode: u64,
        query_arch: &str,
    ) -> bool {
        self.archetype_registry
            .card_matches_filter(card_id, card_name, card_setcode, query_arch)
    }

    /// Checks whether `card_id` is an extra mechanical member of `name` / `setcode`
    /// (e.g., 4-slot `setcode` overflow or unpopulated sub-setcode in `cards.cdb`).
    #[inline]
    pub fn is_extra_mechanical_archetype_member(
        &self,
        card_id: u32,
        name: &str,
        setcode: Option<u16>,
    ) -> bool {
        self.archetype_registry
            .is_extra_mechanical_member(card_id, name, setcode)
    }

    #[inline]
    pub fn ner(&self) -> &NerEngine {
        &self.ner
    }

    pub fn get_card(&self, id: u32) -> Option<&CardData> {
        let idx = *self.by_id.get(&id)?;
        self.cards.get(idx)
    }

    pub fn lookup_card_id_by_name(&self, name: &str) -> Option<u32> {
        with_ascii_lowercase(name, |lower| {
            if let Some(&id) = self.name_to_id.get(lower) {
                return Some(id);
            }
            // Also check quoted official card names (e.g., `"A Case for K9"`, `"Infernoble Arms - Almace"`)
            let mut qbuf = [0u8; 98];
            if lower.len() + 2 <= qbuf.len() {
                qbuf[0] = b'"';
                qbuf[1..1 + lower.len()].copy_from_slice(lower.as_bytes());
                qbuf[1 + lower.len()] = b'"';
                if let Ok(quoted_str) = std::str::from_utf8(&qbuf[..lower.len() + 2]) {
                    if let Some(&id) = self.name_to_id.get(quoted_str) {
                        return Some(id);
                    }
                }
            } else {
                let quoted_lower = format!("\"{lower}\"");
                if let Some(&id) = self.name_to_id.get(&quoted_lower) {
                    return Some(id);
                }
            }
            match lower {
                "adventurer token" => return Some(3285552),
                "engine token" => return Some(21593978),
                _ => {}
            }
            let alias_target = match lower {
                "frog the jam" => Some("slime toad"),
                "null and void" => Some("muko"),
                "dark trap hole" => Some("darkfall"),
                "legendary dragon timaeus" => Some("the eye of timaeus"),
                "legendary dragon critias" => Some("the fang of critias"),
                "legendary dragon hermos" => Some("the claw of hermos"),
                "i" => Some("spirit message \"i\""),
                "n" => Some("spirit message \"n\""),
                "a" => Some("spirit message \"a\""),
                "l" => Some("spirit message \"l\""),
                _ => None,
            };
            alias_target.and_then(|target| self.name_to_id.get(target).copied())
        })
    }

    pub fn lookup_archetype_setcode(&self, name: &str) -> Option<u16> {
        with_ascii_lowercase(name.trim(), |lower| {
            self.archetype_by_name.get(lower).copied()
        })
        .or_else(|| self.ner.lookup_exact(name).and_then(|e| e.setcode))
    }

    /// Returns all YGOPro 16-bit setcodes associated with `name` (handling duplicate setname entries
    /// like `"Magician"` `0x0098`/`0x00a2` or `"Number"` `0x0048`/`0x016c`).
    pub fn lookup_all_archetype_setcodes(&self, name: &str) -> &[u16] {
        with_ascii_lowercase(name.trim(), |lower| {
            self.archetype_setcodes_by_name
                .get(lower)
                .map(Vec::as_slice)
                .unwrap_or(&[])
        })
    }

    /// Finds all non-Token cards (excluding `exclude_card_id`) whose effect description
    /// contains `needle` (case-insensitive), used for Counter and Token requirement lookups.
    pub fn find_cards_with_desc_substring(
        &self,
        needle: &str,
        exclude_card_id: u32,
    ) -> Vec<&CardData> {
        self.cards
            .iter()
            .filter(|c| {
                c.id != exclude_card_id
                    && !c.card_type.contains(CardType::TOKEN)
                    && contains_ignore_ascii_case(&c.desc, needle)
            })
            .collect()
    }

    /// Returns true if `source_card_id`'s compiled AST contains `EntitySpan::Card { id: mentioned_card_id }`.
    pub fn card_mentions(&self, source_card_id: u32, mentioned_card_id: u32) -> bool {
        self.mentions_index
            .get(&mentioned_card_id)
            .map(|set| set.contains(&source_card_id))
            .unwrap_or(false)
    }

    /// Attempts to narrow `query` to a small candidate set in O(k) time using `self.mentions_index`
    /// or `self.by_id` before falling back to a full corpus scan.
    fn narrow_query_candidates<'a>(&'a self, query: &CardQuery) -> Option<Vec<&'a CardData>> {
        match query {
            CardQuery::MentionsCard(target_id) => {
                let Some(ids) = self.mentions_index.get(target_id) else {
                    return Some(Vec::new());
                };
                Some(ids.iter().filter_map(|&id| self.get_card(id)).collect())
            }
            CardQuery::NamedCard(target_id) => {
                let mut out = Vec::new();
                if let Some(c) = self.get_card(*target_id) {
                    out.push(c);
                }
                for c in &self.cards {
                    if c.alias == *target_id && c.id != *target_id {
                        out.push(c);
                    }
                }
                Some(out)
            }
            CardQuery::Archetype { name, setcode } => {
                let arch = self.archetype_registry.get_by_name(name)?;
                if !arch.setcodes.is_empty()
                    && !arch.member_card_ids.is_empty()
                    && setcode.is_none_or(|sc| sc == 0 || arch.setcodes.contains(&sc))
                {
                    Some(
                        arch.member_card_ids
                            .iter()
                            .filter_map(|&id| self.get_card(id))
                            .collect(),
                    )
                } else {
                    None
                }
            }
            CardQuery::And(children) => {
                for child in children {
                    if let Some(cands) = self.narrow_query_candidates(child) {
                        return Some(cands);
                    }
                }
                None
            }
            CardQuery::Except(base, _) => self.narrow_query_candidates(base),
            CardQuery::Or(children) if !children.is_empty() => {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for child in children {
                    let cands = self.narrow_query_candidates(child)?;
                    for c in cands {
                        if seen.insert(c.id) {
                            out.push(c);
                        }
                    }
                }
                Some(out)
            }
            _ => None,
        }
    }

    /// Returns `true` as soon as at least one card in the index satisfies `query`,
    /// short-circuiting without scanning remaining cards or sorting.
    #[inline]
    pub fn has_any_match(&self, query: &CardQuery) -> bool {
        self.query_has_any_match(query)
    }

    /// Returns `true` as soon as at least one card in the index satisfies `query`,
    /// short-circuiting without scanning remaining cards or sorting.
    pub fn query_has_any_match(&self, query: &CardQuery) -> bool {
        let prepared = crate::query::PreparedCardQuery::prepare(query, self);
        if let Some(candidates) = self.narrow_query_candidates(query) {
            candidates.into_iter().any(|c| prepared.matches(c, self))
        } else {
            self.cards.iter().any(|c| prepared.matches(c, self))
        }
    }

    /// Returns `true` if `expected_id` is the ONLY card in the index matching `query`,
    /// short-circuiting as soon as a second matching card is encountered.
    pub fn query_is_unique_match(&self, query: &CardQuery, expected_id: u32) -> bool {
        let prepared = crate::query::PreparedCardQuery::prepare(query, self);
        let mut found_expected = false;
        for c in &self.cards {
            if prepared.matches(c, self) {
                if c.id == expected_id {
                    found_expected = true;
                } else {
                    return false;
                }
            }
        }
        found_expected
    }

    /// Evaluates a `CardQuery` against all cards in the index, returning matching cards sorted by
    /// the default `(CardSortField::Popularity, SortDirection::Desc)` order using O(1) precomputed sort tables.
    pub fn evaluate_query_by_popularity(&self, query: &CardQuery) -> Vec<&CardData> {
        let prepared = crate::query::PreparedCardQuery::prepare(query, self);
        let mut matched_indices: Vec<usize> =
            if let Some(candidates) = self.narrow_query_candidates(query) {
                candidates
                    .into_iter()
                    .filter(|c| prepared.matches(c, self))
                    .filter_map(|c| self.by_id.get(&c.id).copied())
                    .collect()
            } else {
                self.cards
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, c)| prepared.matches(c, self).then_some(idx))
                    .collect()
            };
        matched_indices.sort_unstable_by(|&a_idx, &b_idx| {
            compare_sortable_cards(
                &self.sortable_at(a_idx),
                &self.sortable_at(b_idx),
                CardSortField::Popularity,
                SortDirection::Desc,
            )
        });
        matched_indices
            .into_iter()
            .map(|idx| &self.cards[idx])
            .collect()
    }

    /// Evaluates a `CardQuery` against all cards in the index, returning matching cards sorted by name.
    pub fn evaluate_query(&self, query: &CardQuery) -> Vec<&CardData> {
        let prepared = crate::query::PreparedCardQuery::prepare(query, self);
        let mut matches: Vec<&CardData> =
            if let Some(candidates) = self.narrow_query_candidates(query) {
                candidates
                    .into_iter()
                    .filter(|c| prepared.matches(c, self))
                    .collect()
            } else {
                self.cards
                    .iter()
                    .filter(|c| prepared.matches(c, self))
                    .collect()
            };
        matches.sort_by(|a, b| a.name.cmp(&b.name));
        matches
    }

    /// Parses `!setname 0x... <name>` lines from ProjectIgnis `strings.conf`,
    /// splitting pipe-separated aliases (such as `0x46 Polymerization|Fusion` and `0xf9 True Draco|True King`)
    /// and applying EDOPro `DataManager::LoadStrings` (`LocaleStringHelper::SetMain`) override semantics
    /// so later `!setname` declarations for the same 16-bit setcode (e.g. from `DeltaBagooska`) replace earlier ones.
    pub fn parse_strings_conf(conf_text: &str) -> Vec<ArchetypeEntry> {
        crate::archetype::parse_strings_conf(conf_text)
    }

    /// Empirically verifies and reconciles `!setname` archetype setcodes against `cards` (`datas.setcode`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reconcile_archetypes_with_cards(
        cards: &mut [CardData],
        archetypes: Vec<ArchetypeEntry>,
    ) -> Vec<ArchetypeEntry> {
        crate::archetype::reconcile_archetypes_with_cards(cards, archetypes)
    }

    /// Parses `!counter 0x... <name>` lines from ProjectIgnis `strings.conf`.
    pub fn parse_strings_conf_counters(conf_text: &str) -> Vec<String> {
        crate::archetype::parse_strings_conf_counters(conf_text)
    }

    /// Resolves the workspace root directory from `crates/ygo-psct-core`.
    pub fn workspace_root() -> std::path::PathBuf {
        workspace_root()
    }

    /// Loads and caches the full 14,139-card `web/public/data/cards-index.bin` snapshot once per process.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn try_cached_full_corpus_index() -> Option<&'static Self> {
        static FULL_CORPUS_INDEX: OnceLock<Option<CardIndex>> = OnceLock::new();
        FULL_CORPUS_INDEX
            .get_or_init(|| {
                let bin_path = workspace_root().join("web/public/data/cards-index.bin");
                let bytes = std::fs::read(&bin_path).ok()?;
                Self::from_bincode_bytes(&bytes).ok()
            })
            .as_ref()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn try_cached_full_corpus_index() -> Option<&'static Self> {
        None
    }

    /// Returns a cached reference to the full corpus index loaded from `web/public/data/cards-index.bin`.
    ///
    /// Panics with an actionable message if `web/public/data/cards-index.bin` is missing or unreadable.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn cached_corpus_index() -> &'static Self {
        Self::try_cached_full_corpus_index().expect(
            "web/public/data/cards-index.bin not found — run cargo run --release -p sync-assets first",
        )
    }
}

/// Returns `true` when a quoted card span at `span` inside `raw_text` appears inside
/// a negative exclusion phrase (`except "X"`, `(except "X")`, `except a/an/the "X"`, `except "X" or "Y"`)
/// or a negative Contact Fusion reminder parenthetical (`(You do not use "Polymerization".)`).
pub fn is_negative_or_excluded_card_reference(raw_text: &str, span: crate::types::Span) -> bool {
    use crate::lexer::{tokenize_psct, Token};

    let end = span.start.min(raw_text.len());
    let start = raw_text[..end]
        .rfind(['.', ':', ';', '\n'])
        .map(|i| i + 1)
        .unwrap_or(0);
    let prefix = &raw_text[start..end];
    let prefix_lower = prefix.to_ascii_lowercase();
    if prefix_lower.trim_end().ends_with("do not use") || prefix_lower.contains("not treated as") {
        return true;
    }

    let has_direct_exclusion_phrase = [
        "except by the effect of",
        "except a monster(s) already affected by",
        "except monsters already affected by",
    ]
    .iter()
    .any(|phrase| {
        if let Some(pos) = prefix_lower.rfind(phrase) {
            let after_phrase = &prefix_lower[pos + phrase.len()..];
            !after_phrase.contains(", ")
        } else {
            false
        }
    });
    if has_direct_exclusion_phrase {
        return true;
    }

    let prefix_tokens = tokenize_psct(prefix);
    if prefix_tokens
        .last()
        .is_some_and(|t| t.tok == Token::Word && t.slice.eq_ignore_ascii_case("non-"))
    {
        return true;
    }
    let mut idx = prefix_tokens.len();
    while idx > 0 {
        let tok = &prefix_tokens[idx - 1];
        if tok.tok == Token::Except {
            return true;
        }
        if tok.slice.eq_ignore_ascii_case("than")
            && idx >= 2
            && prefix_tokens[idx - 2].slice.eq_ignore_ascii_case("other")
        {
            let between = &prefix_tokens[idx..];
            let has_comma_or = between
                .windows(2)
                .any(|w| w[0].tok == Token::Comma && w[1].tok == Token::Or);
            let between_quotes = between.iter().filter(|t| t.tok == Token::Quoted).count();
            if has_comma_or && between_quotes < 2 {
                return false;
            }
            let has_prior_quote = prefix_tokens[..idx - 2]
                .iter()
                .any(|t| t.tok == Token::Quoted);
            let inner = span.slice(raw_text).trim_matches('"').trim();
            let after_quote = &raw_text[span.end.min(raw_text.len())..];
            let is_arch = !inner.is_empty()
                && crate::ner::detect_archetype_context_with_card_check(
                    inner,
                    &raw_text[..end],
                    after_quote,
                    false,
                )
                .is_some();
            let raw_lower = raw_text.to_ascii_lowercase();
            let inner_lower = inner.to_ascii_lowercase();
            let is_self_in_text = !inner_lower.is_empty()
                && (raw_lower.contains(&format!("effect of \"{inner_lower}\""))
                    || raw_lower.contains(&format!("effects of \"{inner_lower}\""))
                    || raw_lower.contains(&format!("\"{inner_lower}\" once per turn"))
                    || raw_lower.contains(&format!("\"{inner_lower}\" per turn")));
            return has_prior_quote || is_arch || is_self_in_text;
        }
        if matches!(tok.tok, Token::Number(1)) {
            if idx >= 2 && prefix_tokens[idx - 2].tok == Token::Except {
                idx -= 1;
                continue;
            }
            break;
        }
        if tok.slice.eq_ignore_ascii_case("a")
            || tok.slice.eq_ignore_ascii_case("an")
            || tok.slice.eq_ignore_ascii_case("the")
            || tok.slice.eq_ignore_ascii_case("for")
            || matches!(
                tok.tok,
                Token::Quoted | Token::Comma | Token::Or | Token::And | Token::AndOr
            )
        {
            idx -= 1;
        } else {
            break;
        }
    }

    false
}

/// Returns `true` when a quoted card span at `span` inside `raw_text` appears inside
/// an OPT restriction phrase (`"this effect of \"...\""`, `"only use ... \"...\""`, `"activate 1 \"...\" per turn"`)
/// or a self-exclusion clause (`", except \"...\""`).
pub fn is_restriction_self_reference(raw_text: &str, span: crate::types::Span) -> bool {
    use crate::lexer::{tokenize_psct, Token};

    let end = span.start.min(raw_text.len());
    let sent_start = raw_text[..end]
        .rfind(['.', '\n'])
        .map(|i| i + 1)
        .unwrap_or(0);
    let mut start = end.saturating_sub(120).max(sent_start);
    while start < end && !raw_text.is_char_boundary(start) {
        start += 1;
    }
    let prefix = &raw_text[start..end];
    let prefix_tokens = tokenize_psct(prefix);
    let prefix_lower = prefix.to_ascii_lowercase();
    if prefix_tokens.last().is_some_and(|t| t.tok == Token::Except)
        || (prefix_tokens.len() >= 2
            && prefix_tokens[prefix_tokens.len() - 2].tok == Token::Except
            && prefix_tokens.last().is_some_and(|t| t.is_word("for")))
    {
        return true;
    }
    if prefix_tokens
        .last()
        .is_some_and(|t| t.slice.eq_ignore_ascii_case("while"))
    {
        return false;
    }

    let inner = span.slice(raw_text).trim_matches('"').trim();
    let after_quote = &raw_text[span.end.min(raw_text.len())..];
    if !inner.is_empty()
        && crate::ner::detect_archetype_context_with_card_check(
            inner,
            &raw_text[..end],
            after_quote,
            true,
        )
        .is_some()
    {
        return false;
    }

    if prefix_lower.contains("always treated as")
        || prefix_lower.contains("name is treated as")
        || prefix_lower.contains("name becomes")
        || prefix_lower.contains("names become")
        || prefix_lower.trim_end().ends_with("other than")
    {
        return true;
    }

    let s_start = span.end.min(raw_text.len());
    let sent_end = raw_text[s_start..]
        .find(['.', '\n'])
        .map(|i| s_start + i)
        .unwrap_or(raw_text.len());
    let sent_suffix_lower = raw_text[s_start..sent_end].to_ascii_lowercase();
    let clause_start = raw_text[..end]
        .rfind(['.', ':', ';', '\n'])
        .map(|i| i + 1)
        .unwrap_or(0);
    let clause_prefix_lower = raw_text[clause_start..end].to_ascii_lowercase();
    let clause_end = raw_text[s_start..]
        .find(['.', ':', ';', '\n'])
        .map(|i| s_start + i)
        .unwrap_or(raw_text.len());
    let clause_suffix_lower = raw_text[s_start..clause_end].to_ascii_lowercase();
    let is_with_this_effect = clause_suffix_lower
        .trim_start()
        .starts_with("with this effect");

    let raw_lower = raw_text.to_ascii_lowercase();
    let inner_lower = inner.to_ascii_lowercase();
    let is_self_in_text = !inner_lower.is_empty()
        && (raw_lower.contains(&format!("effect of \"{inner_lower}\""))
            || raw_lower.contains(&format!("effects of \"{inner_lower}\""))
            || raw_lower.contains(&format!("\"{inner_lower}\" once per turn"))
            || raw_lower.contains(&format!("\"{inner_lower}\" per turn")));

    let has_self_uniqueness_phrase = ["do not control", "control no", "but no", "was not"]
        .iter()
        .any(|phrase| {
            if let Some(pos) = clause_prefix_lower.rfind(phrase) {
                !clause_prefix_lower[pos + phrase.len()..].contains(", ")
            } else {
                false
            }
        });
    let window_start = end.saturating_sub(200);
    let mut w_start = window_start;
    while w_start < end && !raw_text.is_char_boundary(w_start) {
        w_start += 1;
    }
    let window_lower = raw_text[w_start..sent_end].to_ascii_lowercase();
    if has_self_uniqueness_phrase
        && (is_self_in_text
            || clause_prefix_lower.contains("but no")
            || clause_prefix_lower.contains("was not")
            || clause_suffix_lower.contains("in your monster zone")
            || window_lower.contains("special summon this card")
            || window_lower.contains("summon this card")
            || window_lower.contains("equip this card"))
    {
        return true;
    }

    if prefix_tokens.iter().any(|t| t.tok == Token::YouCanOnly) && !is_with_this_effect {
        return true;
    }

    if prefix_lower.contains("this effect of")
        || prefix_lower.contains("following effect of")
        || prefix_lower.contains("following effects of")
        || prefix_lower.contains("these effects of")
        || prefix_lower.contains("preceding effects of")
        || prefix_lower.contains("each effect of")
        || prefix_lower.contains("previous effect of")
        || prefix_lower.contains("pendulum effect of")
        || prefix_lower.contains("monster effect of")
        || prefix_lower.contains("only use")
        || prefix_lower.contains("only activate")
        || (prefix_lower.contains("only special summon") && !is_with_this_effect)
        || prefix_lower.contains("only control 1")
        || prefix_lower.contains("only be 1")
        || prefix_lower.contains("also xyz summon")
        || prefix_lower.contains("also link summon")
        || prefix_lower.contains("also synchro summon")
        || prefix_lower.contains("also fusion summon")
        || prefix_lower.contains("also pendulum summon")
    {
        return true;
    }

    let has_effect_of_prefix = prefix_lower.contains("the effect of")
        || prefix_lower.contains("the effects of")
        || prefix_lower.contains("same effect of")
        || prefix_lower.contains("by the effect of");
    let has_restriction_marker = [
        "cannot",
        "can't",
        "only",
        "per turn",
        "per duel",
        "this turn",
        "again",
    ]
    .iter()
    .any(|m| prefix_lower.contains(m) || sent_suffix_lower.contains(m));
    if has_effect_of_prefix && has_restriction_marker {
        return true;
    }

    if (clause_prefix_lower.contains("cannot ") || clause_prefix_lower.contains("can't "))
        && !clause_prefix_lower.contains("except by ")
        && !clause_prefix_lower.contains("except with ")
        && !clause_prefix_lower.contains("unless ")
    {
        return true;
    }

    let immediate_suffix = clause_suffix_lower.split(',').next().unwrap_or("");
    let suffix_has_restriction = !clause_prefix_lower.contains("must be special summoned with ")
        && (["can only", "cannot ", "can't ", "per turn", "per duel"]
            .iter()
            .any(|m| immediate_suffix.contains(m))
            || clause_suffix_lower.contains("cannot summon this card")
            || clause_suffix_lower.contains("can't summon this card"));
    if suffix_has_restriction {
        return true;
    }

    let mut s_end = (s_start + 36).min(raw_text.len());
    while s_end > s_start && !raw_text.is_char_boundary(s_end) {
        s_end -= 1;
    }
    let suffix_tokens = tokenize_psct(&raw_text[s_start..s_end]);
    match suffix_tokens.as_slice() {
        [first, ..]
            if matches!(
                first.tok,
                Token::OncePerTurn | Token::OncePerDuel | Token::EffectPerTurn
            ) =>
        {
            true
        }
        [first, second, ..]
            if first.slice.eq_ignore_ascii_case("per")
                && second.slice.eq_ignore_ascii_case("turn") =>
        {
            true
        }
        _ => false,
    }
}

#[doc(hidden)]
#[allow(clippy::type_complexity)]
pub fn build_lookup_tables(
    cards: &[CardData],
    archetypes: &[ArchetypeEntry],
) -> (
    HashMap<u32, usize>,
    HashMap<String, u32>,
    HashMap<String, u16>,
    HashMap<String, Vec<u16>>,
    NerEngine,
) {
    let mut by_id = HashMap::with_capacity(cards.len());
    let mut name_to_id = HashMap::with_capacity(cards.len());
    let mut entries: Vec<GazetteerEntry> = Vec::with_capacity(cards.len() + archetypes.len());
    let mut seen: HashMap<String, usize> = HashMap::with_capacity(cards.len() + archetypes.len());
    let mut sub_family_roots: HashSet<u16> = HashSet::new();
    for (idx, card) in cards.iter().enumerate() {
        by_id.insert(card.id, idx);
        let key = card.name.to_ascii_lowercase();
        if let std::collections::hash_map::Entry::Vacant(vacant) = name_to_id.entry(key) {
            let lower_key = vacant.key().clone();
            vacant.insert(card.id);
            let entry_idx = entries.len();
            entries.push(GazetteerEntry {
                canonical_name: card.name.clone(),
                card_id: Some(card.id),
                setcode: None,
                is_counter: false,
            });
            seen.insert(lower_key, entry_idx);
        }
        let mut raw = card.setcode;
        for _ in 0..4 {
            let part = (raw & 0xFFFF) as u16;
            if part != 0 && (part & 0xF000) != 0 {
                sub_family_roots.insert(part & 0x0FFF);
            }
            raw >>= 16;
        }
    }

    let mut archetype_by_name = HashMap::with_capacity(archetypes.len());
    let mut archetype_setcodes_by_name: HashMap<String, Vec<u16>> =
        HashMap::with_capacity(archetypes.len());
    for arch in archetypes {
        if arch.setcode == 0 {
            continue;
        }
        // Split any pipe-separated names that may already be stored in a snapshot
        for alias in arch.name.split('|') {
            let trimmed = alias.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            // Preserve the first (official) setcode rather than overwriting with later anime/duplicate setcodes
            archetype_by_name.entry(key.clone()).or_insert(arch.setcode);
            let list = archetype_setcodes_by_name.entry(key.clone()).or_default();
            let is_shadowed_family_root = !list.is_empty()
                && (arch.setcode & 0xF000) == 0
                && sub_family_roots.contains(&arch.setcode);
            if !is_shadowed_family_root && !list.contains(&arch.setcode) {
                list.push(arch.setcode);
            }
            if let Some(&existing_idx) = seen.get(&key) {
                if entries[existing_idx].setcode.is_none() {
                    entries[existing_idx].setcode = Some(arch.setcode);
                }
            } else {
                let idx = entries.len();
                entries.push(GazetteerEntry {
                    canonical_name: trimmed.to_string(),
                    card_id: None,
                    setcode: Some(arch.setcode),
                    is_counter: false,
                });
                seen.insert(key, idx);
            }
        }
    }

    let ner = build_ner_engine(entries, seen);
    (
        by_id,
        name_to_id,
        archetype_by_name,
        archetype_setcodes_by_name,
        ner,
    )
}

#[inline]
fn build_ner_engine(entries: Vec<GazetteerEntry>, seen: HashMap<String, usize>) -> NerEngine {
    NerEngine::from_entries_and_lookup(entries, seen)
}

fn detect_conditional_alias(desc: &str, name_to_id: &HashMap<String, u32>) -> Option<u32> {
    let lower = desc.to_ascii_lowercase();
    for marker in [
        "this card's name becomes \"",
        "this card's name is treated as \"",
    ] {
        if let Some(pos) = lower.find(marker) {
            let q_open = pos + marker.len() - 1;
            if let Some(q_close_rel) = desc[q_open + 1..].find('"') {
                let target_name = &desc[q_open + 1..q_open + 1 + q_close_rel];
                if let Some(&target_id) = name_to_id.get(&target_name.to_ascii_lowercase()) {
                    return Some(target_id);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_card(id: u32, alias: u32, name: &str, cohort: PsctCohort) -> CardData {
        let mut c = CardData {
            id,
            alias,
            conditional_alias: None,
            name: name.to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 0,
            def: 0,
            level: 1,
            race: Race::SPELLCASTER,
            attribute: Attribute::WIND,
            setcode: 0,
            desc: "If a card(s) is added from the Main Deck to your opponent's hand: You can send this card from your hand to the GY; apply this effect.".to_string(),
            art: None,
            release_date: 8000,
        };
        c.set_psct_cohort(cohort);
        c
    }

    #[test]
    fn card_meta_flags_u16_bit_packing_is_exhaustively_non_overlapping() {
        let bans = [
            BanlistStatus::Unlimited,
            BanlistStatus::Forbidden,
            BanlistStatus::Limited,
            BanlistStatus::SemiLimited,
        ];
        let cohorts = [
            PsctCohort::ModernPsct,
            PsctCohort::EarlyPsct,
            PsctCohort::LegacyPrePsct,
        ];
        let rarities = [
            MasterDuelRarity::None,
            MasterDuelRarity::Normal,
            MasterDuelRarity::Rare,
            MasterDuelRarity::SuperRare,
            MasterDuelRarity::UltraRare,
        ];

        for tcg in bans {
            for ocg in bans {
                for is_staple in [false, true] {
                    for cohort in cohorts {
                        for md_avail in [false, true] {
                            for md_ban in bans {
                                for md_rarity in rarities {
                                    let flags = CardMetaFlags::new(tcg, ocg, is_staple)
                                        .with_psct_cohort(cohort)
                                        .with_master_duel(md_avail, md_ban, md_rarity);
                                    assert_eq!(flags.tcg_ban(), tcg);
                                    assert_eq!(flags.ocg_ban(), ocg);
                                    assert_eq!(flags.is_staple(), is_staple);
                                    assert_eq!(flags.psct_cohort(), cohort);
                                    assert_eq!(flags.is_md_available(), md_avail);
                                    assert_eq!(flags.md_ban(), md_ban);
                                    assert_eq!(flags.md_rarity(), md_rarity);
                                    assert_eq!(
                                        flags.0 >> 13,
                                        0,
                                        "reserved bits 13..16 must remain zero"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn master_duel_parsers_and_labels_follow_exact_ascii_contracts() {
        assert_eq!(
            MasterDuelRarity::from_mdm_str("UR"),
            MasterDuelRarity::UltraRare
        );
        assert_eq!(
            MasterDuelRarity::from_mdm_str(" sr "),
            MasterDuelRarity::SuperRare
        );
        assert_eq!(MasterDuelRarity::from_mdm_str("R"), MasterDuelRarity::Rare);
        assert_eq!(
            MasterDuelRarity::from_mdm_str("N"),
            MasterDuelRarity::Normal
        );
        assert_eq!(
            MasterDuelRarity::from_mdm_str("Ultra Rare"),
            MasterDuelRarity::None
        );

        assert_eq!(
            MasterDuelRarity::from_ygoprodeck_str("Ultra Rare"),
            MasterDuelRarity::UltraRare
        );
        assert_eq!(
            MasterDuelRarity::from_ygoprodeck_str("Super Rare"),
            MasterDuelRarity::SuperRare
        );
        assert_eq!(
            MasterDuelRarity::from_ygoprodeck_str("Rare"),
            MasterDuelRarity::Rare
        );
        assert_eq!(
            MasterDuelRarity::from_ygoprodeck_str("Common"),
            MasterDuelRarity::Normal
        );
        assert_eq!(
            MasterDuelRarity::from_ygoprodeck_str("UR"),
            MasterDuelRarity::None
        );

        assert_eq!(MasterDuelRarity::UltraRare.short_label(), Some("UR"));
        assert_eq!(MasterDuelRarity::SuperRare.full_label(), Some("Super Rare"));
        assert_eq!(MasterDuelRarity::Rare.css_slug(), Some("r"));
        assert_eq!(MasterDuelRarity::None.short_label(), None);

        assert_eq!(
            BanlistStatus::from_mdm_str("Forbidden"),
            BanlistStatus::Forbidden
        );
        assert_eq!(
            BanlistStatus::from_mdm_str("Limited 1"),
            BanlistStatus::Limited
        );
        assert_eq!(
            BanlistStatus::from_mdm_str("Limited"),
            BanlistStatus::Limited
        );
        assert_eq!(
            BanlistStatus::from_mdm_str("Limited 2"),
            BanlistStatus::SemiLimited
        );
        assert_eq!(
            BanlistStatus::from_mdm_str("Semi-Limited"),
            BanlistStatus::SemiLimited
        );
        assert_eq!(
            BanlistStatus::from_mdm_str("Unlimited"),
            BanlistStatus::Unlimited
        );

        assert_eq!(BanlistStatus::Unlimited.md_badge_label(), "MD Unlimited");
        assert_eq!(BanlistStatus::Forbidden.md_badge_label(), "MD Forbidden");
        assert_eq!(BanlistStatus::Limited.md_badge_label(), "MD Limited 1");
        assert_eq!(
            BanlistStatus::SemiLimited.md_badge_label(),
            "MD Semi-Limited 2"
        );
    }

    #[test]
    fn popularity_sidecar_decodes_m2b_legacy_m2a_and_rank_only_formats() {
        let f_ash = CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, true)
            .with_psct_cohort(PsctCohort::ModernPsct)
            .with_master_duel(true, BanlistStatus::Unlimited, MasterDuelRarity::UltraRare);
        let f_maxx = CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::SemiLimited, true)
            .with_psct_cohort(PsctCohort::EarlyPsct)
            .with_master_duel(true, BanlistStatus::Limited, MasterDuelRarity::UltraRare);

        // 1) M2-B (8 + count * 8)
        let entries = vec![(14558127u32, 1u16, f_ash.0), (23434538u32, 2u16, f_maxx.0)];
        let m2b_bytes = encode_popularity_sidecar_with_flags(&entries);
        assert_eq!(m2b_bytes.len(), 8 + 2 * 8);
        assert_eq!(
            decode_popularity_sidecar_with_flags(&m2b_bytes).expect("decode M2-B"),
            entries
        );

        // 2) Legacy M2-A (8 + count * 7, 1-byte trailer zero-extended to u16)
        let mut m2a_bytes = Vec::with_capacity(8 + 2 * 7);
        m2a_bytes.extend_from_slice(POPULARITY_SIDECAR_MAGIC);
        m2a_bytes.extend_from_slice(&POPULARITY_SIDECAR_VERSION.to_le_bytes());
        m2a_bytes.extend_from_slice(&2u16.to_le_bytes());
        m2a_bytes.extend_from_slice(&14558127u32.to_le_bytes());
        m2a_bytes.extend_from_slice(&1u16.to_le_bytes());
        m2a_bytes.extend_from_slice(&23434538u32.to_le_bytes());
        m2a_bytes.extend_from_slice(&2u16.to_le_bytes());
        m2a_bytes.push((f_ash.0 & 0x7F) as u8);
        m2a_bytes.push((f_maxx.0 & 0x7F) as u8);
        let decoded_m2a = decode_popularity_sidecar_with_flags(&m2a_bytes).expect("decode M2-A");
        assert_eq!(
            decoded_m2a,
            vec![
                (14558127, 1, (f_ash.0 & 0x7F)),
                (23434538, 2, (f_maxx.0 & 0x7F)),
            ]
        );
        assert!(!CardMetaFlags(decoded_m2a[0].2).is_md_available());
        assert_eq!(
            CardMetaFlags(decoded_m2a[0].2).md_rarity(),
            MasterDuelRarity::None
        );

        // 3) Rank-only (8 + count * 6, flags default to 0u16)
        let rank_only_bytes = encode_popularity_sidecar(&[(14558127, 1), (23434538, 2)]);
        assert_eq!(rank_only_bytes.len(), 8 + 2 * 6);
        assert_eq!(
            decode_popularity_sidecar_with_flags(&rank_only_bytes).expect("decode rank-only"),
            vec![(14558127, 1, 0u16), (23434538, 2, 0u16)]
        );
    }

    #[test]
    fn set_popularity_ranks_with_flags_avoids_bitwise_or_corruption_and_propagates_canonical_md_fields(
    ) {
        let canonical = test_card(94145021, 0, "Droll & Lock Bird", PsctCohort::ModernPsct);
        let alt_art = test_card(
            94145022,
            94145021,
            "Droll & Lock Bird",
            PsctCohort::ModernPsct,
        );
        let mut index = CardIndex::from_cards_and_archetypes(vec![canonical, alt_art], Vec::new());

        // Passing two entries for the same ID with Limited (2) and Forbidden (1) must NEVER
        // bitwise-OR into SemiLimited (3); winning rank (rank 1) takes precedence.
        let winning_flags =
            CardMetaFlags::new(BanlistStatus::Limited, BanlistStatus::Unlimited, true)
                .with_master_duel(
                    true,
                    BanlistStatus::SemiLimited,
                    MasterDuelRarity::SuperRare,
                );
        let losing_flags =
            CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::Forbidden, false)
                .with_master_duel(true, BanlistStatus::Forbidden, MasterDuelRarity::Rare);
        let alt_partial_flags =
            CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, false)
                .with_master_duel(false, BanlistStatus::SemiLimited, MasterDuelRarity::None);

        index.set_popularity_ranks_with_flags(&[
            (94145021, 10, losing_flags.0),
            (94145021, 1, winning_flags.0),
            (94145022, 50, alt_partial_flags.0),
        ]);

        let canon_meta = index.card_meta_flags(94145021);
        assert_eq!(
            canon_meta.tcg_ban(),
            BanlistStatus::Limited,
            "winning rank Limited(2) must not bitwise-OR with Forbidden(1) into SemiLimited(3)"
        );
        assert_eq!(canon_meta.md_rarity(), MasterDuelRarity::SuperRare);
        assert!(canon_meta.is_md_available());

        let alt_meta = index.card_meta_flags(94145022);
        assert!(
            alt_meta.is_md_available(),
            "alt-art missing release/rarity must inherit md_available from canonical"
        );
        assert_eq!(
            alt_meta.md_rarity(),
            MasterDuelRarity::SuperRare,
            "alt-art must inherit canonical Master Duel rarity"
        );
        assert_eq!(alt_meta.md_ban(), BanlistStatus::SemiLimited);
        assert_eq!(alt_meta.tcg_ban(), BanlistStatus::Limited);
        assert!(alt_meta.is_staple());
    }
}
