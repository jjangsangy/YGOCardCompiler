use crate::archetype::with_ascii_lowercase;
pub use crate::archetype::{
    ArchetypeEntry, ArchetypeRegistry, PreparedArchetypeFilter, ResolvedArchetype,
};
use crate::fuzzy::{score_name, PreparedQuery, SearchEntry};
use crate::ner::{annotate_document, GazetteerEntry, NerEngine};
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

/// Official TCG/OCG Forbidden & Limited List status for a card.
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
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::Unlimited => "unlimited",
            Self::Forbidden => "forbidden",
            Self::Limited => "limited",
            Self::SemiLimited => "semi-limited",
        }
    }
}

/// Bit-packed 1-byte card metadata trailer in `popularity.bin` (`M2-A`):
/// - bits `0..2`: `tcg_ban` (`BanlistStatus`)
/// - bits `2..4`: `ocg_ban` (`BanlistStatus`)
/// - bit `4`: `is_staple`
/// - bits `5..7`: `psct_cohort` (`PsctCohort`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CardMetaFlags(pub u8);

impl CardMetaFlags {
    #[inline]
    pub const fn new(tcg_ban: BanlistStatus, ocg_ban: BanlistStatus, is_staple: bool) -> Self {
        let mut bits = (tcg_ban as u8 & 0b11) | ((ocg_ban as u8 & 0b11) << 2);
        if is_staple {
            bits |= 1 << 4;
        }
        Self(bits)
    }

    #[inline]
    pub const fn with_psct_cohort(self, cohort: PsctCohort) -> Self {
        Self((self.0 & !(0b11 << 5)) | (((cohort as u8) & 0b11) << 5))
    }

    #[inline]
    pub const fn tcg_ban(self) -> BanlistStatus {
        BanlistStatus::from_bits(self.0 & 0b11)
    }

    #[inline]
    pub const fn ocg_ban(self) -> BanlistStatus {
        BanlistStatus::from_bits((self.0 >> 2) & 0b11)
    }

    #[inline]
    pub const fn is_staple(self) -> bool {
        (self.0 & (1 << 4)) != 0
    }

    #[inline]
    pub const fn psct_cohort(self) -> PsctCohort {
        PsctCohort::from_bits((self.0 >> 5) & 0b11)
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
/// `count * 6` rank bytes + `count` dense 1-byte `CardMetaFlags` trailer `M2-A`).
pub fn encode_popularity_sidecar_with_flags(entries: &[(u32, u16, u8)]) -> Vec<u8> {
    let mut sorted: Vec<(u32, u16, u8)> = entries
        .iter()
        .copied()
        .filter(|&(id, rank, _)| id > 0 && rank > 0)
        .collect();
    sorted.sort_unstable_by_key(|&(id, rank, _)| (id, rank));
    sorted.dedup_by_key(|&mut (id, _, _)| id);

    let count = sorted.len().min(u16::MAX as usize);
    let mut buf = Vec::with_capacity(8 + count * 7);
    buf.extend_from_slice(POPULARITY_SIDECAR_MAGIC);
    buf.extend_from_slice(&POPULARITY_SIDECAR_VERSION.to_le_bytes());
    buf.extend_from_slice(&(count as u16).to_le_bytes());
    for &(card_id, pop_rank, _) in &sorted[..count] {
        buf.extend_from_slice(&card_id.to_le_bytes());
        buf.extend_from_slice(&pop_rank.to_le_bytes());
    }
    for &(_, _, flags) in &sorted[..count] {
        buf.push(flags);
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

/// Decodes `/data/popularity.bin` bytes into `(card_id, pop_rank, meta_flags)` tuples,
/// reading the optional `count`-byte `M2-A` trailer when `bytes.len() >= 8 + count * 7`.
pub fn decode_popularity_sidecar_with_flags(bytes: &[u8]) -> Result<Vec<(u32, u16, u8)>, String> {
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
        let trailer = if bytes.len() >= expected_len + count {
            Some(&bytes[expected_len..expected_len + count])
        } else {
            None
        };
        let mut out = Vec::with_capacity(count);
        for (i, chunk) in bytes[8..expected_len].as_chunks::<6>().0.iter().enumerate() {
            let id = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let rank = u16::from_le_bytes([chunk[4], chunk[5]]);
            let flags = trailer.map(|t| t[i]).unwrap_or(0);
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
        .map(|(id, rank)| (id, rank, 0u8))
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
    /// Precomputed 1-based alphabetical name rank per card index (`1..=N`) for O(1) tie-breaking.
    name_ranks: Vec<u32>,
    /// Precomputed PSCT support centrality per card index (`incoming_mentions * 100 + outgoing_mentions`).
    centrality_scores: Vec<u32>,
    /// External `popRank` per card index (`0` = unranked, `1..=65535` = rank where 1 is most popular).
    pop_ranks: Vec<u16>,
    /// Bit-packed `CardMetaFlags` (TCG/OCG banlist status + staple flag) per card index (`14.1 KB` for 14k cards).
    meta_flags: Vec<u8>,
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
        self.meta_flags = vec![0u8; n];
        self.seed_builtin_meta_flags();
        self.popularity_scores = vec![0u64; n];
        self.recompute_all_popularity_scores();
    }

    fn seed_builtin_meta_flags(&mut self) {
        use BanlistStatus::{Forbidden, Limited, SemiLimited, Unlimited};
        const BUILTIN_DEFAULTS: &[(u32, CardMetaFlags)] = &[
            (55144522, CardMetaFlags::new(Forbidden, Forbidden, true)), // Pot of Greed
            (79571449, CardMetaFlags::new(Forbidden, Forbidden, false)), // Graceful Charity
            (23434538, CardMetaFlags::new(Forbidden, SemiLimited, true)), // Maxx "C"
            (84815190, CardMetaFlags::new(Forbidden, Unlimited, true)), // Baronne de Fleur
            (83764718, CardMetaFlags::new(Limited, Limited, true)),     // Monster Reborn
            (24224830, CardMetaFlags::new(Limited, SemiLimited, true)), // Called by the Grave
            (18144506, CardMetaFlags::new(Limited, Limited, true)),     // Harpie's Feather Duster
            (14558127, CardMetaFlags::new(Unlimited, Unlimited, true)), // Ash Blossom & Joyous Spring
            (10045474, CardMetaFlags::new(Unlimited, Unlimited, true)), // Infinite Impermanence
            (97268402, CardMetaFlags::new(Unlimited, Unlimited, true)), // Effect Veiler
            (27204311, CardMetaFlags::new(Unlimited, Unlimited, true)), // Nibiru, the Primal Being
            (94145021, CardMetaFlags::new(Unlimited, Unlimited, true)), // Droll & Lock Bird
            (24508238, CardMetaFlags::new(Unlimited, Unlimited, true)), // D.D. Crow
            (65681983, CardMetaFlags::new(Limited, Limited, true)),     // Crossout Designator
            (54693926, CardMetaFlags::new(Unlimited, Unlimited, true)), // Dark Ruler No More
            (24299458, CardMetaFlags::new(Unlimited, Unlimited, true)), // Forbidden Droplet
            (15693423, CardMetaFlags::new(Unlimited, Unlimited, true)), // Evenly Matched
            (12580477, CardMetaFlags::new(SemiLimited, SemiLimited, true)), // Raigeki
            (32909498, CardMetaFlags::new(Unlimited, Forbidden, true)), // Kashtira Fenrir
            (29301450, CardMetaFlags::new(Unlimited, Limited, true)),   // S:P Little Knight
            (86066372, CardMetaFlags::new(Unlimited, Unlimited, true)), // Accesscode Talker
            (82732705, CardMetaFlags::new(Limited, Unlimited, false)),  // Skill Drain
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
            if canon != self.cards[idx].id && self.meta_flags[idx] == 0 {
                if let Some(&c_idx) = self.by_id.get(&canon) {
                    self.meta_flags[idx] = self.meta_flags[c_idx];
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
            // Fallback only when no popularity.bin sidecar is loaded (e.g. builtin_demo_index unit tests)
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

    /// Applies external `(card_id, pop_rank, meta_flags)` entries and updates popularity scores & banlist/staple flags.
    pub fn set_popularity_ranks_with_flags(&mut self, entries: &[(u32, u16, u8)]) {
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
                if cur == 0 || pop_rank < cur {
                    self.pop_ranks[idx] = pop_rank;
                }
                if flags != 0 {
                    self.meta_flags[idx] |= flags;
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
                    if self.meta_flags[idx] == 0 {
                        self.meta_flags[idx] = self.meta_flags[c_idx];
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

    /// Decodes `/data/popularity.bin` bytes (including the `M2-A` 1-byte `CardMetaFlags` trailer when present)
    /// and applies `popRank` and banlist/staple metadata to `self`.
    pub fn apply_popularity_sidecar_bytes(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let entries = decode_popularity_sidecar_with_flags(bytes)?;
        let count = entries.len();
        self.set_popularity_ranks_with_flags(&entries);
        Ok(count)
    }

    /// Returns the bit-packed `CardMetaFlags` (TCG/OCG banlist status + staple flag + PSCT cohort) for `card_id` in $O(1)$.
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
    /// applying the active `CardSortField` and `SortDirection` (or fuzzy relevance with popularity tie-breaking).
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
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (idx, entry) in fuzzy_entries.iter().enumerate() {
            let Some(s) = entry.score(&prepared) else {
                continue;
            };
            let card = &self.cards[idx];
            if card.card_type.contains(CardType::TOKEN)
                || !filter.matches_card_with_prepared_archetype(card, &prepared_arch)
            {
                continue;
            }
            scored.push((s, idx));
        }

        let total = scored.len();
        if filter.has_explicit_sort() {
            scored.sort_unstable_by(|&(sa, a_idx), &(sb, b_idx)| {
                compare_sortable_cards(
                    &self.sortable_at(a_idx),
                    &self.sortable_at(b_idx),
                    sort_field,
                    sort_dir,
                )
                .then_with(|| sb.cmp(&sa))
            });
        } else {
            scored.sort_unstable_by(|&(sa, a_idx), &(sb, b_idx)| {
                sb.cmp(&sa)
                    .then_with(|| self.popularity_scores[b_idx].cmp(&self.popularity_scores[a_idx]))
                    .then_with(|| self.centrality_scores[b_idx].cmp(&self.centrality_scores[a_idx]))
                    .then_with(|| self.name_ranks[a_idx].cmp(&self.name_ranks[b_idx]))
            });
        }

        let top = scored
            .into_iter()
            .take(limit)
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

    /// Returns a cached reference to the full 14,139-card corpus index if `web/public/data/cards-index.bin`
    /// is present, or falls back to a cached reference to `Self::builtin_demo_index()`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn cached_corpus_or_demo_index() -> &'static Self {
        if let Some(full) = Self::try_cached_full_corpus_index() {
            full
        } else {
            static FALLBACK_DEMO: OnceLock<CardIndex> = OnceLock::new();
            FALLBACK_DEMO.get_or_init(Self::builtin_demo_index)
        }
    }

    /// Built-in curated card & archetype index covering all card frames (Normal, Effect, Ritual,
    /// Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap) and ruling edge cases (*The Eye of Timaeus*,
    /// *Soul Servant*, *Dark Magical Circle*, *Twin Twisters*, *Dark World Dealings*, *Cyber Dragon*,
    /// *D.D. Crow*, *Number 39: Utopia*, *Astrograf Sorcerer*, *Accesscode Talker*, etc.).
    pub fn builtin_demo_index() -> Self {
        static DEMO_INDEX: OnceLock<CardIndex> = OnceLock::new();
        DEMO_INDEX
            .get_or_init(Self::build_builtin_demo_index)
            .clone()
    }

    fn build_builtin_demo_index() -> Self {
        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x20a2,
                name: "Magician Girl".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x30a2,
                name: "Dark Magician Girl".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x62,
                name: "Toon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x1093,
                name: "Cyber Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x93,
                name: "Cyber".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x48,
                name: "Number".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x107f,
                name: "Utopia".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xb2,
                name: "U.A.".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x15,
                name: "B.E.S.".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x6,
                name: "Dark World".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x101,
                name: "Code Talker".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x98,
                name: "Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x13a,
                name: "Palladium".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x17f,
                name: "Labrynth".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x18a,
                name: "Kashtira".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x182,
                name: "Tearlaments".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2e,
                name: "Gravekeeper's".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x10f2,
                name: "Pendulum Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2073,
                name: "Xyz Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2017,
                name: "Synchro Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x1046,
                name: "Fusion Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x20f8,
                name: "Supreme King Dragon".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x99,
                name: "Odd-Eyes".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x8,
                name: "HERO".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x3008,
                name: "Elemental HERO".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x1f,
                name: "Neo-Spacian".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xcf,
                name: "Chaos".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x102,
                name: "Rokket".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xdd,
                name: "Blue-Eyes".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x3b,
                name: "Red-Eyes".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x117f,
                name: "Welcome Labrynth".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x46,
                name: "Fusion".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x9,
                name: "Neos".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xf8,
                name: "Supreme King".to_string(),
            },
        ];

        let mut cards = vec![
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
                release_date: 34,
            },
            CardData {
                id: 38033121,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician Girl".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2000,
                def: 1700,
                level: 6,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x30a2_20a2,
                desc: "Gains 300 ATK for every \"Dark Magician\" or \"Magician of Black Chaos\" in the GYs.".to_string(),
                art: None,
                release_date: 604,
            },
            CardData {
                id: 90960358,
                alias: 0,
                conditional_alias: None,
                name: "Toon Dark Magician Girl".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT | CardType::TOON | CardType::SPSUMMON,
                atk: 2000,
                def: 1700,
                level: 6,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x30a2_0062,
                desc: "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by Tributing 1 monster, while you control \"Toon World\". Gains 300 ATK for every \"Dark Magician\" or \"Magician of Black Chaos\" in the GYs.".to_string(),
                art: None,
                release_date: 1765,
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
                setcode: 0,
                desc: "(This card is also always treated as \"Legendary Dragon Timaeus\".)\nTarget 1 \"Dark Magician\" monster you control; Fusion Summon 1 Fusion Monster from your Extra Deck that mentions that monster on the field as Fusion Material, using it as the Fusion Material. You can only activate 1 \"The Eye of Timaeus\" per turn.".to_string(),
                art: None,
                release_date: 5615,
            },
            CardData {
                id: 23020408,
                alias: 0,
                conditional_alias: None,
                name: "Soul Servant".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Place 1 card on top of the Deck from your hand, Deck, or GY, that is \"Dark Magician\" or mentions \"Dark Magician\" or \"Dark Magician Girl\", except \"Soul Servant\". During your Main Phase: You can banish this card from your GY; draw cards equal to the number of \"Palladium\" monsters, \"Dark Magician\", and/or \"Dark Magician Girl\", with different names, on the field and in the GYs. You can only use this effect of \"Soul Servant\" once per turn.".to_string(),
                art: None,
                release_date: 7617,
            },
            CardData {
                id: 47222536,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magical Circle".to_string(),
                card_type: CardType::SPELL | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "When this card is activated: Look at the top 3 cards of your Deck, then you can reveal 1 of them that is \"Dark Magician\" or a Spell/Trap that mentions \"Dark Magician\", and add it to your hand, also place the remaining cards on top of your Deck in any order. If \"Dark Magician\" is Normal or Special Summoned to your field (except during the Damage Step): You can target 1 card your opponent controls; banish it. You can only use each effect of \"Dark Magical Circle\" once per turn.".to_string(),
                art: None,
                release_date: 6308,
            },
            CardData {
                id: 48680970,
                alias: 0,
                conditional_alias: None,
                name: "Eternal Soul".to_string(),
                card_type: CardType::TRAP | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Every \"Dark Magician\" in your Monster Zone is unaffected by your opponent's card effects. If this face-up card leaves the field: Destroy all monsters you control. You can only use the following effect of \"Eternal Soul\" once per turn. You can activate 1 of these effects;\n● Special Summon 1 \"Dark Magician\" from your hand or GY.\n● Add 1 \"Dark Magic Attack\" or \"Thousand Knives\" from your Deck to your hand.".to_string(),
                art: None,
                release_date: 5720,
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
                desc: "When this card is Normal Summoned: You can add 1 Spell/Trap from your Deck to your hand, that mentions \"Dark Magician\". During your opponent's turn, if you activate a Spell/Trap Card or effect while this card is in your GY (except during the Damage Step): You can Tribute 1 Spellcaster monster; add this card to your hand. You can only use each effect of \"Magician's Rod\" once per turn.".to_string(),
                art: None,
                release_date: 6308,
            },
            CardData {
                id: 97631303,
                alias: 0,
                conditional_alias: None,
                name: "Magicians' Souls".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 1,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "You can send up to 2 Spells/Traps from your hand and/or field to the GY; draw that many cards. If this card is in your hand: You can send 1 Level 6 or higher Spellcaster monster from your Deck to the GY; activate 1 of these effects;\n● Special Summon this card.\n● Send this card to the GY, then, you can Special Summon 1 \"Dark Magician\" or 1 \"Dark Magician Girl\" from your GY.\nYou can only use each effect of \"Magicians' Souls\" once per turn.".to_string(),
                art: None,
                release_date: 7617,
            },
            CardData {
                id: 37818794,
                alias: 0,
                conditional_alias: None,
                name: "Red-Eyes Dark Dragoon".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 3000,
                def: 2500,
                level: 8,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do that, this card gains 1000 ATK.".to_string(),
                art: None,
                release_date: 7660,
            },
            CardData {
                id: 43898403,
                alias: 0,
                conditional_alias: None,
                name: "Twin Twisters".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Discard 1 card, then target up to 2 Spells/Traps on the field; destroy them.".to_string(),
                art: None,
                release_date: 6133,
            },
            CardData {
                id: 74117290,
                alias: 0,
                conditional_alias: None,
                name: "Dark World Dealings".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x6,
                desc: "Each player draws 1 card, then each player discards 1 card.".to_string(),
                art: None,
                release_date: 2876,
            },
            CardData {
                id: 70095154,
                alias: 0,
                conditional_alias: None,
                name: "Cyber Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2100,
                def: 1600,
                level: 5,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0x1093,
                desc: "If only your opponent controls a monster, you can Special Summon this card (from your hand).".to_string(),
                art: None,
                release_date: 2337,
            },
            CardData {
                id: 23893227,
                alias: 0,
                conditional_alias: None,
                name: "Cyber Dragon Core".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 400,
                def: 1500,
                level: 2,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0x1093,
                desc: "When this card is Normal Summoned: Add 1 \"Cyber\" Spell/Trap from your Deck to your hand. If only your opponent controls a monster: You can banish this card from your GY; Special Summon 1 \"Cyber Dragon\" monster from your Deck. You can only use 1 \"Cyber Dragon Core\" effect per turn, and only once that turn. This card's name becomes \"Cyber Dragon\" while on the field or in the GY.".to_string(),
                art: None,
                release_date: 5454,
            },
            CardData {
                id: 84013237,
                alias: 0,
                conditional_alias: None,
                name: "Number 39: Utopia".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 4,
                race: Race::WARRIOR,
                attribute: Attribute::LIGHT,
                setcode: 0x107f_0048,
                desc: "2 Level 4 monsters\nWhen a monster declares an attack: You can detach 1 material from this card; negate the attack. If this card is targeted for an attack, while it has no material: Destroy this card.".to_string(),
                art: None,
                release_date: 4461,
            },
            CardData {
                id: 76794549,
                alias: 0,
                conditional_alias: None,
                name: "Astrograph Sorcerer".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                // Level 7, Left Scale 1, Right Scale 1
                level: 7 | (1 << 24) | (1 << 16),
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "[ Pendulum Effect ]\nDuring your Main Phase: You can destroy this card, and if you do, take 1 \"Stargazer Magician\" from your hand or Deck, and either place it in your Pendulum Zone or Special Summon it. You can only use this effect of \"Astrograph Sorcerer\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nIf a card(s) you control is destroyed by battle or card effect: You can Special Summon this card from your hand, then you can choose 1 monster in the GY, Extra Deck, or that is banished, and that was destroyed this turn, and add 1 monster with the same name from your Deck to your hand. You can banish this card you control, plus 4 monsters from your hand, field, and/or GY (1 each with \"Pendulum Dragon\", \"Xyz Dragon\", \"Synchro Dragon\", and \"Fusion Dragon\" in their names); Special Summon 1 \"Supreme King Z-ARC\" from your Extra Deck. (This is treated as a Fusion Summon.)".to_string(),
                art: None,
                release_date: 6566,
            },
            CardData {
                id: 94415058,
                alias: 0,
                conditional_alias: None,
                name: "Stargazer Magician".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 1200,
                def: 2400,
                level: 5 | (1 << 24) | (1 << 16),
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x98,
                desc: "[ Pendulum Effect ]\nIf a Pendulum Monster you control battles, your opponent cannot activate Spell Cards until the end of the Damage Step. Unless you have a \"Magician\" card or \"Odd-Eyes\" card in your other Pendulum Zone, this card's Pendulum Scale becomes 4.\n----------------------------------------\n[ Monster Effect ]\nOnce per turn, when exactly 1 other Pendulum Monster you control (and no other cards) is returned to your hand by an opponent's card effect (except during the Damage Step): You can Special Summon 1 monster from your hand with the same name as that returned to the hand.".to_string(),
                art: None,
                release_date: 5558,
            },
            CardData {
                id: 13331639,
                alias: 0,
                conditional_alias: None,
                name: "Supreme King Z-ARC".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::PENDULUM | CardType::EFFECT,
                atk: 4000,
                def: 4000,
                level: 12 | (1 << 24) | (1 << 16),
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0xf8,
                desc: "[ Pendulum Effect ]\nFusion, Synchro, and Xyz Monsters your opponent controls cannot activate their effects. Once per turn, when a card(s) is added from the Main Deck to your opponent's hand (except during the Draw Phase or the Damage Step): You can destroy that card(s).\n----------------------------------------\n[ Monster Effect ]\n4 Dragon monsters (1 Fusion, 1 Synchro, 1 Xyz, and 1 Pendulum)\nMust be Fusion Summoned. If this card is Special Summoned: Destroy all cards your opponent controls. Cannot be destroyed by your opponent's card effects. Your opponent cannot target this card with card effects. When this card destroys an opponent's monster by battle: You can Special Summon 1 \"Supreme King Dragon\" monster from your Deck or Extra Deck. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone.".to_string(),
                art: None,
                release_date: 6588,
            },
            CardData {
                id: 16178681,
                alias: 0,
                conditional_alias: None,
                name: "Odd-Eyes Pendulum Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 7 | (4 << 24) | (4 << 16),
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x10f2_0099,
                desc: "[ Pendulum Effect ]\nYou can reduce the battle damage you take from an attack involving a Pendulum Monster you control to 0. During your End Phase: You can destroy this card, and if you do, add 1 Pendulum Monster with 1500 or less ATK from your Deck to your hand. You can only use each Pendulum Effect of \"Odd-Eyes Pendulum Dragon\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nIf this card battles an opponent's monster, any battle damage this card inflicts to your opponent is doubled.".to_string(),
                art: None,
                release_date: 5587,
            },
            CardData {
                id: 16195942,
                alias: 0,
                conditional_alias: None,
                name: "Dark Rebellion Xyz Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 4,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x2073,
                desc: "2 Level 4 monsters\nYou can detach 2 materials from this card, then target 1 face-up monster your opponent controls; its ATK becomes half its current ATK, and if it does, this card gains that lost ATK.".to_string(),
                art: None,
                release_date: 5678,
            },
            CardData {
                id: 82044279,
                alias: 0,
                conditional_alias: None,
                name: "Clear Wing Synchro Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 7,
                race: Race::DRAGON,
                attribute: Attribute::WIND,
                setcode: 0x2017,
                desc: "1 Tuner + 1+ non-Tuner monsters\nOnce per turn, when another Level 5 or higher monster activates its effect on the field (Quick Effect): You can negate the activation, and if you do, destroy it. Once per turn, when a monster effect is activated that targets 1 Level 5 or higher monster on the field (and no other cards) (Quick Effect): You can negate the activation, and if you do, destroy it. If this card's effect destroys a monster, this card gains ATK equal to the destroyed monster's original ATK until the end of this turn.".to_string(),
                art: None,
                release_date: 5888,
            },
            CardData {
                id: 41209827,
                alias: 0,
                conditional_alias: None,
                name: "Starving Venom Fusion Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 2800,
                def: 2000,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x1046,
                desc: "2 DARK monsters on the field, except Tokens\nIf this card is Fusion Summoned: You can make this card gain ATK equal to 1 opponent's Special Summoned monster, until the end of this turn. Once per turn: You can target 1 Level 5 or higher monster your opponent controls; until the End Phase, this card's name becomes that monster's original name, and replace this effect with that monster's original effects. If this Fusion Summoned card is destroyed: You can destroy all your opponent's Special Summoned monsters.".to_string(),
                art: None,
                release_date: 6399,
            },
            CardData {
                id: 86066372,
                alias: 0,
                conditional_alias: None,
                name: "Accesscode Talker".to_string(),
                card_type: CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                atk: 2300,
                def: (LinkMarkers::TOP | LinkMarkers::LEFT | LinkMarkers::RIGHT | LinkMarkers::BOTTOM).bits() as i32,
                level: 4,
                race: Race::CYBERSE,
                attribute: Attribute::DARK,
                setcode: 0x101,
                desc: "2+ Effect Monsters\nYour opponent cannot activate cards or effects in response to this card's effect activations. If this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000. You can banish 1 Link Monster from your field or GY; destroy 1 card your opponent controls, also for the rest of this turn, you cannot banish monsters with that same Attribute to activate this effect of \"Accesscode Talker\".".to_string(),
                art: None,
                release_date: 7680,
            },
            CardData {
                id: 44508094,
                alias: 0,
                conditional_alias: None,
                name: "Stardust Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::WIND,
                setcode: 0,
                desc: "1 Tuner + 1+ non-Tuner monsters\nWhen a card or effect is activated that would destroy a card(s) on the field (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy it. During the End Phase, if this effect was activated this turn (and was not negated): You can Special Summon this card from your GY.".to_string(),
                art: None,
                release_date: 3395,
            },
            CardData {
                id: 55410871,
                alias: 0,
                conditional_alias: None,
                name: "Blue-Eyes Chaos MAX Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                atk: 4000,
                def: 0,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "You can Ritual Summon this card with \"Chaos Form\". Must be Ritual Summoned. Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. If this card attacks a Defense Position monster, inflict double piercing battle damage to your opponent.".to_string(),
                art: None,
                release_date: 6320,
            },
            CardData {
                id: 92714517,
                alias: 0,
                conditional_alias: None,
                name: "Big Welcome Labrynth".to_string(),
                card_type: CardType::TRAP,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x117f,
                desc: "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY, then return 1 monster you control to the hand. You can banish this card from your GY, then target 1 Fiend monster you control, or, if you control a Level 8 or higher Fiend monster, you can target 1 card your opponent controls instead; return that card to the hand. You can only use 1 \"Big Welcome Labrynth\" effect per turn, and only once that turn.".to_string(),
                art: None,
                release_date: 8688,
            },
            CardData {
                id: 81497285,
                alias: 0,
                conditional_alias: None,
                name: "Lady Labrynth of the Silver Castle".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 3000,
                def: 2900,
                level: 8,
                race: Race::FIEND,
                attribute: Attribute::DARK,
                setcode: 0x17f,
                desc: "While you control a Set card, your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. You can only use each of the following effects of \"Lady Labrynth of the Silver Castle\" once per turn. If a \"Labrynth\" card or effect or a Normal Trap Card was activated this turn, except \"Lady Labrynth of the Silver Castle\" (Quick Effect): You can Special Summon this card from your hand in Defense Position. When a Normal Trap Card is activated (Quick Effect): You can Set 1 Normal Trap with a different name directly from your Deck.".to_string(),
                art: None,
                release_date: 8597,
            },
            CardData {
                id: 41420027,
                alias: 0,
                conditional_alias: None,
                name: "Solemn Judgment".to_string(),
                card_type: CardType::TRAP | CardType::COUNTER,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "When a monster(s) would be Summoned, OR a Spell/Trap Card is activated: Pay half your LP; negate the Summon or activation, and if you do, destroy that card.".to_string(),
                art: None,
                release_date: 265,
            },
            CardData {
                id: 24224830,
                alias: 0,
                conditional_alias: None,
                name: "Called by the Grave".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Target 1 monster in your opponent's GY; banish it, and if you do, until the end of the next turn, its effects are negated, as well as the activated effects and effects on the field of monsters with the same original name.".to_string(),
                art: None,
                release_date: 6951,
            },
            CardData {
                id: 47355498,
                alias: 0,
                conditional_alias: None,
                name: "Necrovalley".to_string(),
                card_type: CardType::SPELL | CardType::FIELD,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x91,
                desc: "All \"Gravekeeper's\" monsters gain 500 ATK/DEF. Cards in the GY cannot be banished. Negate any card effect that would move a card in the GY to a different place. Negate any card effect that changes Types or Attributes in the GY.".to_string(),
                art: None,
                release_date: 1295,
            },
            CardData {
                id: 82732705,
                alias: 0,
                conditional_alias: None,
                name: "Skill Drain".to_string(),
                card_type: CardType::TRAP | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field (but their effects can still be activated).".to_string(),
                art: None,
                release_date: 1660,
            },
            CardData {
                id: 32909498,
                alias: 0,
                conditional_alias: None,
                name: "Kashtira Fenrir".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 2400,
                def: 2400,
                level: 7,
                race: Race::PSYCHIC,
                attribute: Attribute::EARTH,
                setcode: 0x18a,
                desc: "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Fenrir\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down.".to_string(),
                art: None,
                release_date: 8597,
            },
            CardData {
                id: 14558127,
                alias: 0,
                conditional_alias: None,
                name: "Ash Blossom & Joyous Spring".to_string(),
                card_type: CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
                atk: 0,
                def: 1800,
                level: 3,
                race: Race::ZOMBIE,
                attribute: Attribute::FIRE,
                setcode: 0,
                desc: "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card(s) from the Deck to the hand.\n● Special Summon a Monster Card(s) from the Deck.\n● Send a card(s) from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.".to_string(),
                art: None,
                release_date: 6588,
            },
            CardData {
                id: 92731385,
                alias: 0,
                conditional_alias: None,
                name: "Tearlaments Kitkallos".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 2300,
                def: 1200,
                level: 5,
                race: Race::AQUA,
                attribute: Attribute::DARK,
                setcode: 0x182,
                desc: "1 \"Tearlaments\" monster + 1 Aqua monster\nIf this card is Special Summoned: You can take 1 \"Tearlaments\" card from your Deck, and either add it to your hand or send it to the GY. You can target 1 monster you control; Special Summon 1 \"Tearlaments\" monster from your hand or GY, and if you do, send the targeted monster to the GY. If this card is sent to the GY by card effect: You can send the top 5 cards of your Deck to the GY. You can only use each effect of \"Tearlaments Kitkallos\" once per turn.".to_string(),
                art: None,
                release_date: 8513,
            },
            CardData {
                id: 84815190,
                alias: 0,
                conditional_alias: None,
                name: "Baronne de Fleur".to_string(),
                card_type: CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                atk: 3000,
                def: 2400,
                level: 10,
                race: Race::WARRIOR,
                attribute: Attribute::WIND,
                setcode: 0,
                desc: "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can target 1 card on the field; destroy it. Once while face-up on the field, when a card or effect is activated (Quick Effect): You can negate the activation, and if you do, destroy that card. You can only use the previous effect of \"Baronne de Fleur\" once per turn. Once per turn, during the Standby Phase: You can target 1 Level 9 or lower monster in your GY; return this card to the Extra Deck, and if you do, Special Summon that monster.".to_string(),
                art: None,
                release_date: 8178,
            },
            CardData {
                id: 90448279,
                alias: 0,
                conditional_alias: None,
                name: "Divine Arsenal AA-ZEUS - Sky Thunder".to_string(),
                card_type: CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                atk: 3000,
                def: 3000,
                level: 12,
                race: Race::MACHINE,
                attribute: Attribute::LIGHT,
                setcode: 0,
                desc: "2 Level 12 monsters\nOnce per turn, if an Xyz Monster battled this turn, you can also Xyz Summon \"Divine Arsenal AA-ZEUS - Sky Thunder\" by using 1 Xyz Monster you control as material. (Transfer its materials to this card.) (Quick Effect): You can detach 2 materials from this card; send all other cards from the field to the GY. Once per turn, if another card(s) you control is destroyed by battle or an opponent's card effect: You can attach 1 card from your hand, Deck, or Extra Deck to this card as material.".to_string(),
                art: None,
                release_date: 7890,
            },
            CardData {
                id: 29301450,
                alias: 0,
                conditional_alias: None,
                name: "S:P Little Knight".to_string(),
                card_type: CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                atk: 1600,
                def: (LinkMarkers::LEFT | LinkMarkers::RIGHT).bits() as i32,
                level: 2,
                race: Race::WARRIOR,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.".to_string(),
                art: None,
                release_date: 8968,
            },
            CardData {
                id: 84211599,
                alias: 0,
                conditional_alias: None,
                name: "Pot of Prosperity".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.".to_string(),
                art: None,
                release_date: 7974,
            },
            CardData {
                id: 3285552,
                alias: 0,
                conditional_alias: None,
                name: "Adventurer Token".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL | CardType::TOKEN,
                atk: 2000,
                def: 2000,
                level: 4,
                race: Race::FAIRY,
                attribute: Attribute::EARTH,
                setcode: 0,
                desc: "This card can be used as an \"Adventurer Token\".".to_string(),
                art: None,
                release_date: 8276,
            },
            CardData {
                id: 30208479,
                alias: 0,
                conditional_alias: None,
                name: "Magician of Black Chaos".to_string(),
                card_type: CardType::MONSTER | CardType::RITUAL,
                atk: 2800,
                def: 2600,
                level: 8,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0xcf,
                desc: "You can Ritual Summon this card with \"Black Magic Ritual\".".to_string(),
                art: None,
                release_date: 230,
            },
            CardData {
                id: 76792184,
                alias: 0,
                conditional_alias: None,
                name: "Black Magic Ritual".to_string(),
                card_type: CardType::SPELL | CardType::RITUAL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0xcf,
                desc: "This card is used to Ritual Summon \"Magician of Black Chaos\". You must also Tribute monsters from your hand or field whose total Levels equal 8 or more.".to_string(),
                art: None,
                release_date: 230,
            },
            CardData {
                id: 41735184,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magic Inheritance".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Banish 2 Spells from your GY; add 1 Spell/Trap from your Deck to your hand, that specifically lists the card \"Dark Magician\" or \"Dark Magician Girl\" in its text, except \"Dark Magic Inheritance\". You can only activate 1 \"Dark Magic Inheritance\" per turn.".to_string(),
                art: None,
                release_date: 6412,
            },
            CardData {
                id: 64655485,
                alias: 0,
                conditional_alias: None,
                name: "Elemental HERO Brave Neos".to_string(),
                card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                atk: 2500,
                def: 2000,
                level: 7,
                race: Race::WARRIOR,
                attribute: Attribute::LIGHT,
                setcode: 0x9008_3008,
                desc: "\"Elemental HERO Neos\" + 1 Level 4 or lower Effect Monster\nMust be Fusion Summoned. Gains 100 ATK for each \"Neo-Spacian\" and \"HERO\" monster in your GY. When this card destroys an opponent's monster by battle: You can add 1 Spell/Trap from your Deck to your hand that specifically lists the card \"Elemental HERO Neos\" in its text.".to_string(),
                art: None,
                release_date: 7225,
            },
            CardData {
                id: 89943723,
                alias: 0,
                conditional_alias: None,
                name: "Elemental HERO Neos".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 2500,
                def: 2000,
                level: 7,
                race: Race::WARRIOR,
                attribute: Attribute::LIGHT,
                setcode: 0x9008_3008,
                desc: "A new Elemental HERO has arrived from Neo-Space! When he initiates a Contact Fusion with a Neo-Spacian his unknown powers are unleashed.".to_string(),
                art: None,
                release_date: 2690,
            },
            CardData {
                id: 80344569,
                alias: 0,
                conditional_alias: None,
                name: "Neo-Spacian Grand Mole".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 900,
                def: 300,
                level: 3,
                race: Race::ROCK,
                attribute: Attribute::EARTH,
                setcode: 0x1f,
                desc: "At the start of the Damage Step, if this card battles an opponent's monster: You can return both the opponent's monster and this card to the hand.".to_string(),
                art: None,
                release_date: 2876,
            },
            CardData {
                id: 14088859,
                alias: 0,
                conditional_alias: None,
                name: "Neos Fusion".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x46_0009,
                desc: "Special Summon 1 Fusion Monster from your Extra Deck that lists exactly 2 monsters as material, including \"Elemental HERO Neos\", by sending those monsters from your hand, Deck, or field, ignoring its Summoning conditions. For the rest of this turn after this card resolves, you cannot Special Summon monsters. If a Fusion Monster(s) you control that lists \"Elemental HERO Neos\" as material would be destroyed by battle or card effect, or shuffled into the Extra Deck by its own effect, you can banish this card from your GY instead.".to_string(),
                art: None,
                release_date: 7225,
            },
            CardData {
                id: 15259703,
                alias: 0,
                conditional_alias: None,
                name: "Toon World".to_string(),
                card_type: CardType::SPELL | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x62,
                desc: "Activate this card by paying 1000 LP.".to_string(),
                art: None,
                release_date: 475,
            },
            CardData {
                id: 2314238,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magic Attack".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "If you control \"Dark Magician\": Destroy all Spells and Traps your opponent controls.".to_string(),
                art: None,
                release_date: 1900,
            },
            CardData {
                id: 63391643,
                alias: 0,
                conditional_alias: None,
                name: "Thousand Knives".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "If you control \"Dark Magician\": Target 1 monster your opponent controls; destroy that target.".to_string(),
                art: None,
                release_date: 980,
            },
            CardData {
                id: 74677422,
                alias: 0,
                conditional_alias: None,
                name: "Red-Eyes Black Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 2400,
                def: 2000,
                level: 7,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x3b,
                desc: "A ferocious dragon with a deadly attack.".to_string(),
                art: None,
                release_date: 160,
            },
            CardData {
                id: 89631139,
                alias: 0,
                conditional_alias: None,
                name: "Blue-Eyes White Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 3000,
                def: 2500,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::LIGHT,
                setcode: 0xdd,
                desc: "This legendary dragon is a powerful engine of destruction. Virtually invincible, very few have faced this awesome creature and lived to tell the tale.".to_string(),
                art: None,
                release_date: 64,
            },
            CardData {
                id: 21082832,
                alias: 0,
                conditional_alias: None,
                name: "Chaos Form".to_string(),
                card_type: CardType::SPELL | CardType::RITUAL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0xcf,
                desc: "This card can be used to Ritual Summon any \"Chaos\" or \"Black Luster Soldier\" Ritual Monster. You must also Tribute monsters from your hand or field and/or banish \"Blue-Eyes White Dragon\" or \"Dark Magician\" from your GY, whose total Levels exactly equal the Level of the \"Chaos\" or \"Black Luster Soldier\" Ritual Monster you Ritual Summon.".to_string(),
                art: None,
                release_date: 6320,
            },
            CardData {
                id: 60600126,
                alias: 0,
                conditional_alias: None,
                name: "Cyber Emergency".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0x93,
                desc: "Add 1 LIGHT Machine monster that cannot be Normal Summoned/Set, or 1 \"Cyber Dragon\" monster, from your Deck to your hand. If the activation of this card in its owner's possession was negated by your opponent's card effect and sent to your GY: You can discard 1 card; add this card to your hand. You can only activate 1 \"Cyber Emergency\" per turn.".to_string(),
                art: None,
                release_date: 7070,
            },
            CardData {
                id: 25554552,
                alias: 0,
                conditional_alias: None,
                name: "Rokket Loader".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1500,
                def: 1500,
                level: 4,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0x102,
                desc: "If this card is Normal or Special Summoned: You can add 1 Level 7 DARK Dragon monster from your Deck to your hand, also you cannot Special Summon from the Extra Deck for the rest of this turn, except DARK monsters. You can target 1 face-up monster on the field and declare 1 Attribute; that monster becomes that Attribute until the end of this turn. You can only use each effect of \"Rokket Loader\" once per turn.".to_string(),
                art: None,
                release_date: 9400,
            },
        ];
        for c in &mut cards {
            if c.release_date == 0 && c.id > 100_000_000 {
                c.release_date = crate::types::PRERELEASE_DATE_DAYS;
            }
        }

        Self::from_cards_and_archetypes(cards, archetypes)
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

#[allow(clippy::type_complexity)]
fn build_lookup_tables(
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

    #[test]
    fn bincode_snapshot_enforces_version_header_and_rejects_stale_v1_bytes() {
        let index = CardIndex::builtin_demo_index();
        let mut bytes = index.to_bincode_bytes().expect("serialize v3 snapshot");
        assert!(bytes.len() > 64);
        assert_eq!(
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            CARD_INDEX_SNAPSHOT_VERSION
        );
        assert_eq!(CARD_INDEX_SNAPSHOT_VERSION, 3);

        let restored = CardIndex::from_bincode_bytes(&bytes).expect("deserialize v3 snapshot");
        assert_eq!(restored.cards(), index.cards());
        assert_eq!(restored.archetypes(), index.archetypes());
        assert_eq!(
            restored.archetype_registry().resolved_archetypes(),
            index.archetype_registry().resolved_archetypes()
        );

        // Simulating a stale v1 or v2 cached IndexedDB blob must immediately fail
        for stale_ver in [1u32, 2u32] {
            bytes[0..4].copy_from_slice(&stale_ver.to_le_bytes());
            assert!(
                CardIndex::from_bincode_bytes(&bytes).is_err(),
                "from_bincode_bytes must reject stale v{stale_ver} snapshot header"
            );
        }

        // Truncated bytes must also fail cleanly
        assert!(CardIndex::from_bincode_bytes(&[3, 0]).is_err());
    }

    #[test]
    fn from_snapshot_handles_mismatched_column_lengths_and_invalid_utf8_boundaries_without_panicking(
    ) {
        let index = CardIndex::builtin_demo_index();
        let mut snap = index.to_snapshot();
        // Truncate one column and corrupt UTF-8 slice boundaries with a multi-byte character
        snap.atks.truncate(2);
        snap.names_utf8 = "①②③".to_string(); // 3-byte UTF-8 chars
        snap.name_lengths = vec![1, 2]; // mid-codepoint byte offsets
        snap.descs_utf8 = "★".to_string();
        snap.desc_lengths = vec![200, 500]; // out-of-bounds byte offsets

        let recovered = CardIndex::from_snapshot(snap);
        assert_eq!(recovered.cards().len(), 2);
        assert_eq!(recovered.cards()[0].name, "");
        assert_eq!(recovered.cards()[0].desc, "");
    }

    #[test]
    fn card_sort_metrics_and_score_card_fuzzy_use_precomputed_index_tables() {
        let mut index = CardIndex::builtin_demo_index();
        index.set_popularity_ranks(&[(46986414, 5), (89631139, 12)]);

        let (dm_pop, dm_cent, dm_rel) = index.card_sort_metrics(46986414);
        assert_eq!(dm_pop, index.card_popularity_score(46986414));
        assert_eq!(dm_cent, index.card_centrality_score(46986414));
        assert_eq!(dm_rel, 34);

        let q = PreparedQuery::new("dark magician");
        let dm_score = index
            .score_card_fuzzy(46986414, "Dark Magician", &q)
            .expect("Dark Magician matches fuzzy query");
        let dmg_score = index
            .score_card_fuzzy(38033121, "Dark Magician Girl", &q)
            .expect("Dark Magician Girl matches fuzzy query");
        assert!(dm_score > dmg_score);
    }

    #[test]
    fn popularity_score_uses_pure_pop_ranks_without_centrality_mixing_and_falls_back_when_unranked()
    {
        let mut index = CardIndex::builtin_demo_index();
        // Before loading popularity ranks, unranked cards fall back to PSCT centrality
        let dm_cent = index.card_centrality_score(46986414) as u64;
        assert!(dm_cent > 0);
        assert_eq!(index.card_popularity_score(46986414), dm_cent);

        // Once pop_ranks are set, ranked cards use pure `(100_000 - rank) * 100_000_000` with zero centrality mixed in
        index.set_popularity_ranks(&[(86066372, 1), (46986414, 2), (89631139, 5)]);
        assert_eq!(
            index.card_popularity_score(86066372),
            (100_000 - 1) * 100_000_000
        );
        assert_eq!(
            index.card_popularity_score(46986414),
            (100_000 - 2) * 100_000_000
        );
        assert_eq!(
            index.card_popularity_score(89631139),
            (100_000 - 5) * 100_000_000
        );
        // Unranked cards still fall back to centrality_scores
        assert_eq!(index.card_pop_rank(38033121), None);
        assert_eq!(
            index.card_popularity_score(38033121),
            index.card_centrality_score(38033121) as u64
        );
    }

    #[test]
    fn rc_make_mut_popularity_sidecar_mutates_in_place_without_deep_cloning() {
        use std::rc::Rc;

        let mut idx_rc = Rc::new(CardIndex::builtin_demo_index());
        assert_eq!(Rc::strong_count(&idx_rc), 1);
        let rc_ptr_before = Rc::as_ptr(&idx_rc);
        let cards_ptr_before = idx_rc.cards().as_ptr();

        let sidecar = encode_popularity_sidecar(&[(46986414, 1), (89631139, 2)]);
        let updated_sidecar = Rc::make_mut(&mut idx_rc)
            .apply_popularity_sidecar_bytes(&sidecar)
            .expect("apply sidecar in place");
        assert_eq!(updated_sidecar, 2);

        assert_eq!(
            Rc::as_ptr(&idx_rc),
            rc_ptr_before,
            "Rc::make_mut with strong_count == 1 must mutate CardIndex in place without reallocating Rc"
        );
        assert_eq!(
            idx_rc.cards().as_ptr(),
            cards_ptr_before,
            "Rc::make_mut with strong_count == 1 must not deep-clone cards vector"
        );
    }

    #[test]
    fn fuzzy_entries_are_lazily_initialized_only_on_non_empty_fuzzy_queries() {
        let index = CardIndex::builtin_demo_index();
        assert!(
            !index.is_fuzzy_entries_initialized(),
            "builtin_demo_index must not eagerly build fuzzy_entries during mount"
        );

        let snap_bytes = index.to_bincode_bytes().expect("serialize snapshot");
        let from_snap = CardIndex::from_bincode_bytes(&snap_bytes).expect("deserialize snapshot");
        assert!(
            !from_snap.is_fuzzy_entries_initialized(),
            "from_snapshot must not eagerly build fuzzy_entries during cold load"
        );

        // Empty-query filtering and sorting must NOT initialize fuzzy_entries
        let (total_all, top_all) = from_snap.filter_cards("", &CardSearchFilter::default(), 10);
        assert!(total_all >= 18);
        assert_eq!(top_all.len(), 10);
        assert!(
            !from_snap.is_fuzzy_entries_initialized(),
            "Empty search queries must not initialize fuzzy_entries"
        );

        // Non-empty fuzzy query initializes fuzzy_entries on demand and returns ranked results
        let (total_dm, top_dm) =
            from_snap.filter_cards("dark magician", &CardSearchFilter::default(), 5);
        assert!(from_snap.is_fuzzy_entries_initialized());
        assert!(total_dm >= 2);
        assert_eq!(top_dm[0].id, 46986414);

        // Background pre-warming explicitly initializes fuzzy_entries ahead of the first keystroke
        let warm_snap = CardIndex::from_bincode_bytes(&snap_bytes).expect("deserialize snapshot");
        assert!(!warm_snap.is_fuzzy_entries_initialized());
        warm_snap.warm_fuzzy_entries();
        assert!(warm_snap.is_fuzzy_entries_initialized());
    }

    #[test]
    fn shared_lookup_table_and_ner_pipeline_preserves_deduplication_and_setcodes() {
        let cards = vec![
            CardData {
                id: 46986414,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard.".to_string(),
                art: None,
                release_date: 1,
            },
            // Duplicate card name (e.g. alternate artwork / duplicate entry) must preserve first card_id
            CardData {
                id: 46986415,
                alias: 46986414,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard.".to_string(),
                art: None,
                release_date: 2,
            },
        ];
        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x05a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x017e,
                name: "Labrynth".to_string(),
            },
        ];

        let (by_id, name_to_id, archetype_by_name, _, ner) =
            build_lookup_tables(&cards, &archetypes);
        assert_eq!(by_id.get(&46986414), Some(&0));
        assert_eq!(by_id.get(&46986415), Some(&1));
        assert_eq!(name_to_id.get("dark magician"), Some(&46986414));
        assert_eq!(archetype_by_name.get("dark magician"), Some(&0x10a2));

        let dm_entry = ner
            .lookup_exact("DARK MAGICIAN")
            .expect("Dark Magician in NER gazetteer");
        assert_eq!(dm_entry.card_id, Some(46986414));
        assert_eq!(dm_entry.setcode, Some(0x10a2));

        let lab_entry = ner
            .lookup_exact("labrynth")
            .expect("Labrynth in NER gazetteer");
        assert_eq!(lab_entry.card_id, None);
        assert_eq!(lab_entry.setcode, Some(0x017e));
    }
}
