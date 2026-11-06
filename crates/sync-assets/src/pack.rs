use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use std::time::SystemTime;
use ygo_psct_core::db::{
    decode_popularity_sidecar, encode_popularity_sidecar_with_flags, BanlistStatus, CardMetaFlags,
};
use ygo_psct_core::query::cmp_card_names_ascii_insensitive;
use ygo_psct_core::types::{
    classify_psct_cohort, min_nonzero_release_days, parse_iso_date_days_since_1999, ArtPointer,
    Attribute, CardData, CardType, PRERELEASE_DATE_DAYS,
};

/// Maximum size of a single `art-{n}.pack` file (64 MB) to stay safely under GitHub Pages' 100 MB limit.
pub const MAX_PACK_CHUNK_BYTES: u32 = 64 * 1024 * 1024;

/// 24-hour TTL in seconds for local Master Duel Meta cache files in `data/`.
pub const MDM_CACHE_TTL_SECS: u64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AssetManifest {
    pub version: u32,
    pub card_count: usize,
    pub archetype_count: usize,
    pub chunk_count: u8,
    /// Maps `card_id` -> 64-bit content hash for incremental errata detection.
    pub content_hashes: BTreeMap<u32, u64>,
    /// Maps `card_id` -> `ArtPointer` so existing packed art offsets are never re-downloaded.
    pub art_pointers: BTreeMap<u32, ArtPointer>,
    /// Maps normalized lowercase card name -> `(old_prerelease_id, ArtPointer)` for 9-digit -> 8-digit migration.
    pub prerelease_name_art: BTreeMap<String, (u32, ArtPointer)>,
    /// Maps `card_id` -> earliest official release date as `u16` days since `1999-01-01`.
    #[serde(default)]
    pub release_dates: BTreeMap<u32, u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncDiffReport {
    pub added_ids: Vec<u32>,
    pub updated_ids: Vec<u32>,
    pub migrated_prerelease: Vec<(u32, u32, String)>,
}

/// Computes a deterministic 64-bit FNV-1a hash of a card's metadata and PSCT text.
pub fn compute_card_content_hash(card: &CardData) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    feed(&card.id.to_le_bytes());
    feed(&card.alias.to_le_bytes());
    feed(card.name.as_bytes());
    feed(&card.card_type.bits().to_le_bytes());
    feed(&card.atk.to_le_bytes());
    feed(&card.def.to_le_bytes());
    feed(&(card.level & 0xFFFF_00FF).to_le_bytes());
    feed(&card.race.bits().to_le_bytes());
    feed(&card.attribute.bits().to_le_bytes());
    feed(&card.setcode.to_le_bytes());
    feed(card.desc.as_bytes());
    hash
}

/// Diffs incoming cards against the previous `AssetManifest` and migrates 9-digit pre-release
/// IDs (`> 100_000_000`) to official 8-digit Passcodes (`<= 99_999_999`) when names match.
pub fn diff_and_migrate_cards(
    cards: &mut [CardData],
    manifest: &mut AssetManifest,
) -> SyncDiffReport {
    let mut added_ids = Vec::new();
    let mut updated_ids = Vec::new();
    let mut migrated_prerelease = Vec::new();

    for card in cards.iter_mut() {
        let new_hash = compute_card_content_hash(card);
        let lower_name = card.name.to_ascii_lowercase();

        match manifest.content_hashes.get(&card.id).copied() {
            None => {
                if card.id <= 99_999_999 {
                    if let Some((old_pre_id, old_art)) =
                        manifest.prerelease_name_art.remove(&lower_name)
                    {
                        card.art = Some(old_art);
                        manifest.art_pointers.remove(&old_pre_id);
                        manifest.content_hashes.remove(&old_pre_id);
                        manifest.release_dates.remove(&old_pre_id);
                        manifest.art_pointers.insert(card.id, old_art);
                        migrated_prerelease.push((old_pre_id, card.id, card.name.clone()));
                    }
                }
                added_ids.push(card.id);
            }
            Some(old_hash) if old_hash != new_hash => {
                updated_ids.push(card.id);
            }
            Some(_) => {}
        }

        if card.art.is_none() {
            if let Some(&existing_ptr) = manifest.art_pointers.get(&card.id) {
                if existing_ptr.length > 2048 {
                    card.art = Some(existing_ptr);
                } else {
                    manifest.art_pointers.remove(&card.id);
                }
            }
        }

        manifest.content_hashes.insert(card.id, new_hash);
    }

    SyncDiffReport {
        added_ids,
        updated_ids,
        migrated_prerelease,
    }
}

/// Reads the byte slice `[ptr.offset .. ptr.offset + ptr.length]` from `art-{ptr.chunk_id}.pack`.
pub fn read_pack_slice(output_dir: &Path, ptr: ArtPointer) -> std::io::Result<Vec<u8>> {
    let chunk_path = output_dir.join(format!("art-{}.pack", ptr.chunk_id));
    let mut file = fs::File::open(chunk_path)?;
    file.seek(SeekFrom::Start(ptr.offset as u64))?;
    let mut buf = vec![0u8; ptr.length as usize];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// Returns `true` if `buf` is a valid multi-pixel RIFF/WEBP image container.
pub fn is_valid_webp_container(buf: &[u8]) -> bool {
    buf.len() >= 64
        && &buf[0..4] == b"RIFF"
        && &buf[8..12] == b"WEBP"
        && (&buf[12..16] == b"VP8 " || &buf[12..16] == b"VP8L" || &buf[12..16] == b"VP8X")
}

/// Verifies that reading `[ptr.offset .. ptr.offset + ptr.length]` from `art-{ptr.chunk_id}.pack`
/// returns a valid, multi-pixel RIFF/WEBP image container.
pub fn verify_range_slice(
    output_dir: &Path,
    _card_id: u32,
    ptr: ArtPointer,
) -> std::io::Result<bool> {
    let buf = read_pack_slice(output_dir, ptr)?;
    Ok(is_valid_webp_container(&buf))
}

fn resolve_effective_art_dir(art_source_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = art_source_dir {
        if dir.exists() {
            return Some(dir.to_path_buf());
        }
    }
    for candidate in ["data/art", "../../data/art"] {
        let p = Path::new(candidate);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Appends real cropped WebP card artwork blobs from `art_source_dir` (`data/art`) to
/// `art-{chunk_id}.pack`, rolling over to `art-{chunk_id + 1}.pack` whenever a chunk would
/// exceed `max_chunk_bytes` (64 MB).
pub fn pack_missing_artworks(
    cards: &mut [CardData],
    manifest: &mut AssetManifest,
    output_dir: &Path,
    art_source_dir: Option<&Path>,
    max_chunk_bytes: u32,
) -> std::io::Result<usize> {
    fs::create_dir_all(output_dir)?;

    let mut active_chunk_id = if manifest.chunk_count == 0 {
        0
    } else {
        manifest.chunk_count - 1
    };

    let effective_art_dir = resolve_effective_art_dir(art_source_dir);
    let mut packed_count = 0usize;
    let mut dedicated_pool: Vec<(CardType, Attribute, ArtPointer)> = Vec::new();

    for card in cards.iter_mut() {
        let dedicated_webp = effective_art_dir.as_ref().and_then(|src_dir| {
            let candidate = src_dir.join(format!("{}.webp", card.id));
            if candidate.exists() {
                fs::read(&candidate)
                    .ok()
                    .filter(|b| b.len() > 2048 && is_valid_webp_container(b))
            } else if card.alias > 0 {
                let alias_candidate = src_dir.join(format!("{}.webp", card.alias));
                if alias_candidate.exists() {
                    fs::read(&alias_candidate)
                        .ok()
                        .filter(|b| b.len() > 2048 && is_valid_webp_container(b))
                } else {
                    None
                }
            } else {
                None
            }
        });

        if let (Some(ptr), Some(disk_bytes)) = (card.art, dedicated_webp.as_ref()) {
            let matches_disk = disk_bytes.len() as u32 == ptr.length
                && read_pack_slice(output_dir, ptr).is_ok_and(|slice| &slice == disk_bytes);
            if matches_disk
                && ptr.length > 2048
                && verify_range_slice(output_dir, card.id, ptr).unwrap_or(false)
            {
                record_card_art_pointer(manifest, card, ptr);
                dedicated_pool.push((card.card_type, card.attribute, ptr));
                continue;
            }
        }

        if let Some(webp_bytes) = dedicated_webp {
            let ptr = append_webp_blob_to_pack(
                output_dir,
                &mut active_chunk_id,
                max_chunk_bytes,
                &webp_bytes,
            )?;
            card.art = Some(ptr);
            record_card_art_pointer(manifest, card, ptr);
            dedicated_pool.push((card.card_type, card.attribute, ptr));
            packed_count += 1;
        } else {
            card.art = None;
            manifest.art_pointers.remove(&card.id);
        }
    }

    if !dedicated_pool.is_empty() {
        for card in cards.iter_mut() {
            if card.art.is_none() {
                let ptr = select_compacted_fallback_pointer(card, &dedicated_pool);
                card.art = Some(ptr);
                record_card_art_pointer(manifest, card, ptr);
            }
        }
    }

    manifest.chunk_count = active_chunk_id + 1;
    Ok(packed_count)
}

fn record_card_art_pointer(manifest: &mut AssetManifest, card: &CardData, ptr: ArtPointer) {
    manifest.art_pointers.insert(card.id, ptr);
    if card.id > 100_000_000 {
        manifest
            .prerelease_name_art
            .insert(card.name.to_ascii_lowercase(), (card.id, ptr));
    }
}

fn select_compacted_fallback_pointer(
    card: &CardData,
    pool: &[(CardType, Attribute, ArtPointer)],
) -> ArtPointer {
    let ct = card.card_type;
    let attr = card.attribute;
    let seed = (card.id as usize).wrapping_mul(2654435761);

    let exact_matches: Vec<ArtPointer> = pool
        .iter()
        .filter(|&&(p_ct, p_attr, _)| {
            if ct.is_spell() {
                p_ct.is_spell()
            } else if ct.is_trap() {
                p_ct.is_trap()
            } else if ct.is_pendulum() {
                p_ct.is_pendulum()
            } else if ct.contains(CardType::LINK) {
                p_ct.contains(CardType::LINK)
            } else if ct.contains(CardType::XYZ) {
                p_ct.contains(CardType::XYZ)
            } else if ct.contains(CardType::SYNCHRO) {
                p_ct.contains(CardType::SYNCHRO)
            } else if ct.contains(CardType::FUSION) {
                p_ct.contains(CardType::FUSION)
            } else if ct.contains(CardType::RITUAL) {
                p_ct.contains(CardType::RITUAL)
            } else {
                p_ct.is_monster() && p_attr == attr
            }
        })
        .map(|&(_, _, ptr)| ptr)
        .collect();

    if !exact_matches.is_empty() {
        return exact_matches[seed % exact_matches.len()];
    }

    pool[seed % pool.len()].2
}

fn append_webp_blob_to_pack(
    output_dir: &Path,
    active_chunk_id: &mut u8,
    max_chunk_bytes: u32,
    webp_bytes: &[u8],
) -> std::io::Result<ArtPointer> {
    let blob_len = webp_bytes.len() as u32;
    let mut chunk_path = output_dir.join(format!("art-{}.pack", *active_chunk_id));
    let current_len = if chunk_path.exists() {
        fs::metadata(&chunk_path)?.len() as u32
    } else {
        0
    };

    let offset = if current_len > 0 && current_len.saturating_add(blob_len) > max_chunk_bytes {
        *active_chunk_id = active_chunk_id.saturating_add(1);
        chunk_path = output_dir.join(format!("art-{}.pack", *active_chunk_id));
        0
    } else {
        current_len
    };

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .read(true)
        .open(&chunk_path)?;
    file.seek(SeekFrom::End(0))?;
    file.write_all(webp_bytes)?;

    Ok(ArtPointer {
        chunk_id: *active_chunk_id,
        offset,
        length: blob_len,
    })
}

#[derive(Debug, Deserialize)]
struct MdmReleaseRow {
    #[serde(rename = "konamiID")]
    konami_id: Option<serde_json::Value>,
    release: Option<String>,
    #[serde(rename = "tcgRelease")]
    tcg_release: Option<String>,
    #[serde(rename = "ocgRelease")]
    ocg_release: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MdmPopRow {
    #[serde(rename = "konamiID")]
    konami_id: Option<serde_json::Value>,
    #[serde(rename = "popRank")]
    pop_rank: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoImageEntry {
    #[serde(default)]
    pub id: u32,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoMiscEntry {
    #[serde(default)]
    pub views: u64,
    #[serde(default)]
    pub viewsweek: u64,
    #[serde(default)]
    pub upvotes: u64,
    #[serde(default)]
    pub staple: Option<String>,
    #[serde(default)]
    pub beta_id: Option<u32>,
    #[serde(default)]
    pub tcg_date: Option<String>,
    #[serde(default)]
    pub ocg_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoBanlistInfo {
    #[serde(default)]
    pub ban_tcg: Option<String>,
    #[serde(default)]
    pub ban_ocg: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoCardMiscRow {
    #[serde(default)]
    pub id: Option<u32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub banlist_info: Option<YgoBanlistInfo>,
    #[serde(default)]
    pub card_images: Vec<YgoImageEntry>,
    #[serde(default)]
    pub misc_info: Vec<YgoMiscEntry>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoMiscResponse {
    #[serde(default)]
    pub data: Vec<YgoCardMiscRow>,
}

fn parse_konami_id(val: &serde_json::Value) -> Option<u32> {
    match val {
        serde_json::Value::String(s) => s.trim().parse::<u32>().ok().filter(|&id| id > 0),
        serde_json::Value::Number(n) => n
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&id| id > 0),
        _ => None,
    }
}

fn is_cache_file_fresh(path: &Path, ttl_secs: u64) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 16 {
        return false;
    }
    let Ok(modified) = meta.modified() else {
        return true;
    };
    let Ok(elapsed) = SystemTime::now().duration_since(modified) else {
        return true;
    };
    elapsed.as_secs() < ttl_secs
}

#[cfg(not(target_arch = "wasm32"))]
fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .timeout_write(Duration::from_secs(15))
        .redirects(5)
        .user_agent("YGOCardCompiler-sync-assets/0.1")
        .build()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_url_bytes(url: &str) -> Option<Vec<u8>> {
    let resp = http_agent()
        .get(url)
        .set("Accept", "application/json")
        .call()
        .ok()?;
    if !(200..300).contains(&resp.status()) {
        return None;
    }
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

#[cfg(target_arch = "wasm32")]
pub fn fetch_url_bytes(_url: &str) -> Option<Vec<u8>> {
    None
}

fn merge_mdm_release_rows(rows: &[MdmReleaseRow], out: &mut BTreeMap<u32, u16>) {
    for row in rows {
        let Some(id) = row.konami_id.as_ref().and_then(parse_konami_id) else {
            continue;
        };
        if let Some(days) = min_nonzero_release_days(
            row.tcg_release.as_deref(),
            row.ocg_release.as_deref(),
            row.release.as_deref(),
        ) {
            out.entry(id)
                .and_modify(|cur| {
                    if *cur == 0 || days < *cur {
                        *cur = days;
                    }
                })
                .or_insert(days);
        }
    }
}

/// Seeds `manifest.release_dates` (one-time 5-page projected MDM query cached locally in
/// `data/mdm-release-cache.json`), fetches incremental release dates for `diff.added_ids` via
/// `konamiID[%24in]=...`, and populates `card.release_date` on `cards`.
pub fn sync_release_dates(
    cards: &mut [CardData],
    manifest: &mut AssetManifest,
    diff: &SyncDiffReport,
    cache_path: &Path,
    allow_network: bool,
) {
    if manifest.release_dates.is_empty() && cache_path.exists() {
        if let Ok(raw) = fs::read_to_string(cache_path) {
            if let Ok(cached_map) = serde_json::from_str::<BTreeMap<u32, u16>>(&raw) {
                manifest.release_dates = cached_map;
            } else if let Ok(rows) = serde_json::from_str::<Vec<MdmReleaseRow>>(&raw) {
                merge_mdm_release_rows(&rows, &mut manifest.release_dates);
            }
        }
    }

    if manifest.release_dates.is_empty() && allow_network {
        for page in 1..=6 {
            let url = format!(
                "https://www.masterduelmeta.com/api/v1/cards?limit=3000&page={page}&fields=konamiID,release,tcgRelease,ocgRelease"
            );
            let Some(bytes) = fetch_url_bytes(&url) else {
                break;
            };
            let Ok(rows) = serde_json::from_slice::<Vec<MdmReleaseRow>>(&bytes) else {
                break;
            };
            if rows.is_empty() {
                break;
            }
            merge_mdm_release_rows(&rows, &mut manifest.release_dates);
            if rows.len() < 3000 {
                break;
            }
        }
        if !manifest.release_dates.is_empty() {
            if let Some(parent) = cache_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(serialized) = serde_json::to_string(&manifest.release_dates) {
                let _ = fs::write(cache_path, serialized);
            }
        }
    } else if !diff.added_ids.is_empty() && allow_network {
        let missing_ids: Vec<u32> = diff
            .added_ids
            .iter()
            .copied()
            .filter(|&id| id > 0 && id <= 99_999_999 && !manifest.release_dates.contains_key(&id))
            .collect();
        for chunk in missing_ids.chunks(100) {
            let csv = chunk
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let url = format!(
                "https://www.masterduelmeta.com/api/v1/cards?konamiID%5B%24in%5D={csv}&fields=konamiID,release,tcgRelease,ocgRelease"
            );
            if let Some(bytes) = fetch_url_bytes(&url) {
                if let Ok(rows) = serde_json::from_slice::<Vec<MdmReleaseRow>>(&bytes) {
                    merge_mdm_release_rows(&rows, &mut manifest.release_dates);
                }
            }
        }
    }

    for card in cards.iter_mut() {
        if card.id > 100_000_000 {
            card.release_date = PRERELEASE_DATE_DAYS;
        } else if let Some(&days) = manifest.release_dates.get(&card.id).filter(|&&d| d > 0) {
            card.release_date = days;
        } else if card.alias != 0 {
            if let Some(&days) = manifest.release_dates.get(&card.alias).filter(|&&d| d > 0) {
                card.release_date = days;
            }
        }
    }
}

/// Parses MDM `popRank` JSON (`[{"konamiID":"...","popRank":1}, ...]`) into sorted `(card_id, pop_rank)` pairs.
pub fn parse_mdm_pop_ranks_json(json_bytes: &[u8]) -> Result<Vec<(u32, u16)>, serde_json::Error> {
    let rows: Vec<MdmPopRow> = serde_json::from_slice(json_bytes)?;
    let mut best_by_id: BTreeMap<u32, u16> = BTreeMap::new();
    for row in rows {
        let Some(id) = row.konami_id.as_ref().and_then(parse_konami_id) else {
            continue;
        };
        let Some(raw_rank) = row.pop_rank.filter(|&r| r > 0) else {
            continue;
        };
        let rank = raw_rank.min(u16::MAX as u32) as u16;
        best_by_id
            .entry(id)
            .and_modify(|cur| {
                if rank < *cur {
                    *cur = rank;
                }
            })
            .or_insert(rank);
    }
    Ok(best_by_id.into_iter().collect())
}

/// Computes 100%-coverage dense synthetic popularity ranks (`1..=N`) for all `cards` by combining:
/// 1. Master Duel Meta `popRank` (resolving alternate-art passcodes via `cdb_aliases` and `card_images[].id -> row.id`),
/// 2. Full-corpus YGOPRODeck `misc=yes` metrics (`viewsweek`, `views`, `staple`, `upvotes`) matched across
///    `id`, `alias`, `beta_id`, `card_images[].id`, and normalized lowercase `name`,
/// 3. Tie-breaking by `release_date` descending, then case-insensitive card name ascending.
pub fn compute_synthetic_popularity_ranks(
    cards: &[CardData],
    mdm_entries: &[(u32, u16)],
    cdb_aliases: &HashMap<u32, u32>,
    ygo_rows: &[YgoCardMiscRow],
) -> Vec<(u32, u16)> {
    compute_synthetic_popularity_ranks_with_flags(cards, mdm_entries, cdb_aliases, ygo_rows)
        .into_iter()
        .map(|(id, rank, _)| (id, rank))
        .collect()
}

/// Computes 100%-coverage dense synthetic popularity ranks (`1..=N`) plus bit-packed `CardMetaFlags` (`u8`)
/// for all `cards` from MDM `popRank` and YGOPRODeck `misc=yes` (`banlist_info` + `staple`).
pub fn compute_synthetic_popularity_ranks_with_flags(
    cards: &[CardData],
    mdm_entries: &[(u32, u16)],
    cdb_aliases: &HashMap<u32, u32>,
    ygo_rows: &[YgoCardMiscRow],
) -> Vec<(u32, u16, u8)> {
    if cards.is_empty() {
        return mdm_entries
            .iter()
            .map(|&(id, rank)| (id, rank, 0u8))
            .collect();
    }

    let card_ids: HashSet<u32> = cards.iter().map(|c| c.id).collect();
    let mut alt_to_canonical: HashMap<u32, u32> = cdb_aliases.clone();

    let mut by_id: HashMap<u32, usize> = HashMap::with_capacity(ygo_rows.len());
    let mut by_beta_id: HashMap<u32, usize> = HashMap::new();
    let mut by_image_id: HashMap<u32, usize> = HashMap::with_capacity(ygo_rows.len());
    let mut by_lower_name: HashMap<String, usize> = HashMap::with_capacity(ygo_rows.len());

    for (idx, row) in ygo_rows.iter().enumerate() {
        let row_id = row.id.filter(|&id| id > 0);
        if let Some(id) = row_id {
            by_id.entry(id).or_insert(idx);
        }
        for img in &row.card_images {
            if img.id > 0 {
                by_image_id.entry(img.id).or_insert(idx);
                if let Some(canon_id) = row_id {
                    if img.id != canon_id {
                        alt_to_canonical.entry(img.id).or_insert(canon_id);
                    }
                }
            }
        }
        if let Some(beta_id) = row
            .misc_info
            .first()
            .and_then(|m| m.beta_id)
            .filter(|&id| id > 0)
        {
            by_beta_id.entry(beta_id).or_insert(idx);
        }
        if let Some(name) = row.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            by_lower_name
                .entry(name.to_ascii_lowercase())
                .or_insert(idx);
        }
    }

    let mut mdm_ranks: HashMap<u32, u16> = HashMap::with_capacity(mdm_entries.len());
    for &(raw_id, rank) in mdm_entries {
        if raw_id == 0 || rank == 0 {
            continue;
        }
        let resolved_id = if card_ids.contains(&raw_id) {
            Some(raw_id)
        } else if let Some(&canon) = alt_to_canonical
            .get(&raw_id)
            .filter(|&&c| card_ids.contains(&c))
        {
            Some(canon)
        } else if raw_id > 1 && card_ids.contains(&(raw_id - 1)) {
            Some(raw_id - 1)
        } else {
            None
        };
        if let Some(canon_id) = resolved_id {
            mdm_ranks
                .entry(canon_id)
                .and_modify(|cur| {
                    if rank < *cur {
                        *cur = rank;
                    }
                })
                .or_insert(rank);
        }
    }

    let mut scores: Vec<f64> = Vec::with_capacity(cards.len());
    let mut flags_per_card: Vec<u8> = Vec::with_capacity(cards.len());
    for c in cards {
        let mdm_score = if let Some(&r) = mdm_ranks.get(&c.id) {
            1_000_000.0 / (1.0 + (r as f64 - 1.0) * 0.015)
        } else {
            0.0
        };

        let matched_row = by_id
            .get(&c.id)
            .copied()
            .or_else(|| {
                (c.alias > 0)
                    .then(|| by_id.get(&c.alias).copied())
                    .flatten()
            })
            .or_else(|| by_beta_id.get(&c.id).copied())
            .or_else(|| {
                by_image_id.get(&c.id).copied().or_else(|| {
                    (c.alias > 0)
                        .then(|| by_image_id.get(&c.alias).copied())
                        .flatten()
                })
            })
            .or_else(|| by_lower_name.get(&c.name.to_ascii_lowercase()).copied());

        let (ygo_score, meta_flags) = if let Some(row_idx) = matched_row {
            let row = &ygo_rows[row_idx];
            let tcg_ban = row
                .banlist_info
                .as_ref()
                .and_then(|b| b.ban_tcg.as_deref())
                .map(BanlistStatus::from_ygoprodeck_str)
                .unwrap_or(BanlistStatus::Unlimited);
            let ocg_ban = row
                .banlist_info
                .as_ref()
                .and_then(|b| b.ban_ocg.as_deref())
                .map(BanlistStatus::from_ygoprodeck_str)
                .unwrap_or(BanlistStatus::Unlimited);
            if let Some(misc) = row.misc_info.first() {
                let is_staple = misc
                    .staple
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("yes"));
                let score = (misc.viewsweek as f64) * 45.0
                    + (misc.views as f64) * 0.12
                    + if is_staple { 150_000.0 } else { 0.0 }
                    + (misc.upvotes as f64) * 200.0;
                (score, CardMetaFlags::new(tcg_ban, ocg_ban, is_staple).0)
            } else {
                (0.0, CardMetaFlags::new(tcg_ban, ocg_ban, false).0)
            }
        } else {
            (0.0, 0u8)
        };

        scores.push(mdm_score + ygo_score);
        flags_per_card.push(
            CardMetaFlags(meta_flags)
                .with_psct_cohort(c.psct_cohort())
                .0,
        );
    }

    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by(|&a, &b| {
        scores[b]
            .total_cmp(&scores[a])
            .then_with(|| cards[b].release_date.cmp(&cards[a].release_date))
            .then_with(|| {
                cmp_card_names_ascii_insensitive(
                    &cards[a].name,
                    cards[a].id,
                    &cards[b].name,
                    cards[b].id,
                )
            })
    });

    let mut entries = Vec::with_capacity(cards.len());
    for (rank_zero, &card_idx) in order.iter().enumerate() {
        let rank = (rank_zero + 1).min(u16::MAX as usize) as u16;
        entries.push((cards[card_idx].id, rank, flags_per_card[card_idx]));
    }
    entries
}

/// Enriches `cards` with fallback release dates from `data/ygo-misc-cache.json` (`misc_info[0].tcg_date` / `ocg_date`)
/// and deterministically classifies and persists `PsctCohort` onto every `CardData`.
pub fn sync_psct_cohorts(
    cards: &mut [CardData],
    manifest: &mut AssetManifest,
    ygo_misc_cache_path: &Path,
) {
    let ygo_rows: Vec<YgoCardMiscRow> = if ygo_misc_cache_path.exists() {
        fs::read(ygo_misc_cache_path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<YgoMiscResponse>(&raw).ok())
            .map(|r| r.data)
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut misc_dates_by_id: HashMap<u32, (u16, u16)> = HashMap::with_capacity(ygo_rows.len());
    for row in &ygo_rows {
        let Some(misc) = row.misc_info.first() else {
            continue;
        };
        let tcg_days = misc
            .tcg_date
            .as_deref()
            .and_then(parse_iso_date_days_since_1999)
            .unwrap_or(0);
        let ocg_days = misc
            .ocg_date
            .as_deref()
            .and_then(parse_iso_date_days_since_1999)
            .unwrap_or(0);
        let earliest = match (tcg_days, ocg_days) {
            (0, o) => o,
            (t, 0) => t,
            (t, o) => t.min(o),
        };
        let latest = tcg_days.max(ocg_days);
        if earliest == 0 && latest == 0 {
            continue;
        }
        if let Some(id) = row.id.filter(|&id| id > 0) {
            misc_dates_by_id.entry(id).or_insert((earliest, latest));
        }
        if let Some(beta_id) = misc.beta_id.filter(|&id| id > 0) {
            misc_dates_by_id
                .entry(beta_id)
                .or_insert((earliest, latest));
        }
        for img in &row.card_images {
            if img.id > 0 {
                misc_dates_by_id.entry(img.id).or_insert((earliest, latest));
            }
        }
    }

    for card in cards.iter_mut() {
        let (misc_earliest, misc_latest) = misc_dates_by_id
            .get(&card.id)
            .copied()
            .or_else(|| {
                (card.alias != 0)
                    .then(|| misc_dates_by_id.get(&card.alias).copied())
                    .flatten()
            })
            .unwrap_or((0, 0));

        if card.release_date == 0 && card.id <= 100_000_000 && misc_earliest > 0 {
            card.release_date = misc_earliest;
            manifest
                .release_dates
                .entry(card.id)
                .or_insert(misc_earliest);
        }

        let first_release = card.effective_release_date().unwrap_or(misc_earliest);
        let latest_print = misc_latest.max(if first_release < PRERELEASE_DATE_DAYS {
            first_release
        } else {
            0
        });
        let cohort = classify_psct_cohort(
            card.card_type,
            &card.desc,
            first_release,
            latest_print,
            card.has_cdb_activated_prompt(),
        );
        card.set_psct_cohort(cohort);
    }
}

/// Fetches or reads cached MDM `popRank` data (`data/mdm-pop-cache.json`) and full-corpus
/// YGOPRODeck `misc=yes` metadata (`data/ygo-misc-cache.json`, 24h TTL) and writes the
/// 100%-coverage compact binary sidecar `web/public/data/popularity.bin` in `YPOP` v1 format.
pub fn sync_popularity_sidecar_with_corpus(
    cards: &[CardData],
    cdb_aliases: &HashMap<u32, u32>,
    output_dir: &Path,
    mdm_cache_path: &Path,
    ygo_misc_cache_path: &Path,
    allow_network: bool,
) -> std::io::Result<usize> {
    fs::create_dir_all(output_dir)?;

    if allow_network && !is_cache_file_fresh(mdm_cache_path, MDM_CACHE_TTL_SECS) {
        let url = "https://www.masterduelmeta.com/api/v1/cards?popRank%5B%24lt%5D=100000&limit=3000&fields=konamiID,popRank";
        if let Some(bytes) = fetch_url_bytes(url) {
            if serde_json::from_slice::<Vec<MdmPopRow>>(&bytes).is_ok() {
                if let Some(parent) = mdm_cache_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(mdm_cache_path, &bytes);
            }
        }
    }

    if allow_network && !is_cache_file_fresh(ygo_misc_cache_path, MDM_CACHE_TTL_SECS) {
        let url = "https://db.ygoprodeck.com/api/v7/cardinfo.php?misc=yes";
        if let Some(bytes) = fetch_url_bytes(url) {
            if serde_json::from_slice::<YgoMiscResponse>(&bytes).is_ok() {
                if let Some(parent) = ygo_misc_cache_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(ygo_misc_cache_path, &bytes);
            }
        }
    }

    let mdm_entries = if mdm_cache_path.exists() {
        let raw = fs::read(mdm_cache_path)?;
        parse_mdm_pop_ranks_json(&raw).unwrap_or_default()
    } else {
        Vec::new()
    };

    let ygo_rows = if ygo_misc_cache_path.exists() {
        let raw = fs::read(ygo_misc_cache_path)?;
        serde_json::from_slice::<YgoMiscResponse>(&raw)
            .map(|r| r.data)
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let sidecar_path = output_dir.join("popularity.bin");
    if mdm_entries.is_empty() && ygo_rows.is_empty() && sidecar_path.exists() {
        if let Ok(existing_bytes) = fs::read(&sidecar_path) {
            if let Ok(existing_entries) = decode_popularity_sidecar(&existing_bytes) {
                return Ok(existing_entries.len());
            }
        }
    }

    let entries = if cards.is_empty() {
        mdm_entries
            .into_iter()
            .map(|(id, rank)| (id, rank, 0u8))
            .collect()
    } else {
        compute_synthetic_popularity_ranks_with_flags(cards, &mdm_entries, cdb_aliases, &ygo_rows)
    };

    let sidecar_bytes = encode_popularity_sidecar_with_flags(&entries);
    fs::write(sidecar_path, sidecar_bytes)?;
    Ok(entries.len())
}

/// Fetches or reads cached MDM `popRank` data (`data/mdm-pop-cache.json` with 24h TTL)
/// and writes the compact binary sidecar `web/public/data/popularity.bin`.
pub fn sync_popularity_sidecar(
    output_dir: &Path,
    cache_path: &Path,
    allow_network: bool,
) -> std::io::Result<usize> {
    let empty_aliases = HashMap::new();
    let default_ygo_cache = cache_path
        .parent()
        .unwrap_or_else(|| Path::new("data"))
        .join("ygo-misc-cache.json");
    sync_popularity_sidecar_with_corpus(
        &[],
        &empty_aliases,
        output_dir,
        cache_path,
        &default_ygo_cache,
        allow_network,
    )
}
