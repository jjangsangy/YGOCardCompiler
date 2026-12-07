use serde::{Deserialize, Serialize};
use std::collections::btree_map::Entry as BTreeEntry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use std::time::SystemTime;
use ygo_psct_core::db::{
    decode_popularity_sidecar, encode_popularity_sidecar_with_flags, BanlistStatus, CardMetaFlags,
    MasterDuelRarity,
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

fn deserialize_optional_pop_rank<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(val) = val else {
        return Ok(None);
    };
    let parsed = match val {
        serde_json::Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                (u > 0 && u < 100_000).then_some(u as u32)
            } else if let Some(f) = n.as_f64() {
                // YuGiOhMeta/MDM APIs emit JS Number.MAX_VALUE (`1.7976931348623157e+308`)
                // for unranked formats.
                (f.is_finite() && (1.0..100_000.0).contains(&f) && f.fract() == 0.0)
                    .then_some(f as u32)
            } else {
                None
            }
        }
        serde_json::Value::String(s) => s
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&u| u > 0 && u < 100_000)
            .map(|u| u as u32),
        _ => None,
    };
    Ok(parsed)
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct MdmPopRow {
    #[serde(rename = "konamiID")]
    konami_id: Option<serde_json::Value>,
    #[serde(rename = "popRank", deserialize_with = "deserialize_optional_pop_rank")]
    pop_rank: Option<u32>,
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct YmPopRow {
    #[serde(rename = "konamiID")]
    konami_id: Option<serde_json::Value>,
    name: Option<String>,
    #[serde(
        rename = "tcgPopRank",
        deserialize_with = "deserialize_optional_pop_rank"
    )]
    tcg_pop_rank: Option<u32>,
    #[serde(
        rename = "ocgPopRank",
        deserialize_with = "deserialize_optional_pop_rank"
    )]
    ocg_pop_rank: Option<u32>,
    #[serde(rename = "deckTypesTCG", deserialize_with = "deserialize_null_default")]
    deck_types_tcg: Vec<serde_json::Value>,
    #[serde(rename = "genesysPoints")]
    genesys_points: Option<u32>,
}

/// Slim projected YuGiOhMeta popularity entry cached in `data/ym-pop-cache.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedYmPopEntry {
    #[serde(default)]
    pub konami_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tcg_pop_rank: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocg_pop_rank: Option<u16>,
    #[serde(default)]
    pub tcg_deck_count: u16,
    #[serde(default)]
    pub genesys_points: u16,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct MdmMetaRow {
    #[serde(rename = "konamiID")]
    konami_id: Option<serde_json::Value>,
    name: Option<String>,
    rarity: Option<String>,
    #[serde(rename = "banStatus")]
    ban_status: Option<String>,
    release: Option<String>,
}

/// Slim projected Master Duel metadata entry cached in `data/mdm-meta-cache.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedMdmMetaEntry {
    #[serde(default)]
    pub konami_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub md_available: bool,
    #[serde(default)]
    pub md_ban: u8,
    #[serde(default)]
    pub md_rarity: u8,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoImageEntry {
    #[serde(default)]
    pub id: u32,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct YgoPriceEntry {
    #[serde(default)]
    pub tcgplayer_price: Option<String>,
    #[serde(default)]
    pub cardmarket_price: Option<String>,
}

fn parse_positive_finite_price(raw: Option<&str>) -> Option<f64> {
    let val = raw?.trim().parse::<f64>().ok()?;
    (val.is_finite() && val > 0.0).then_some(val)
}

impl YgoPriceEntry {
    /// Returns the best positive finite market price (`tcgplayer_price` primary,
    /// falling back to `cardmarket_price`).
    pub fn effective_market_price(&self) -> Option<f64> {
        parse_positive_finite_price(self.tcgplayer_price.as_deref())
            .or_else(|| parse_positive_finite_price(self.cardmarket_price.as_deref()))
    }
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
    #[serde(default)]
    pub formats: Vec<String>,
    #[serde(default)]
    pub md_rarity: Option<String>,
}

impl YgoMiscEntry {
    /// Returns `true` when `formats` is empty (unspecified) or explicitly lists `"TCG"`
    /// (exact ASCII case-insensitive match), gating TCG marketplace price signals away from
    /// non-TCG collector import listings (e.g. OCG-only vanillas or Speed Duel skills).
    pub fn is_tcg_legal_or_unspecified(&self) -> bool {
        self.formats.is_empty() || self.formats.iter().any(|f| f.eq_ignore_ascii_case("TCG"))
    }

    /// Returns `true` when `formats` explicitly lists `"Master Duel"` (exact ASCII case-insensitive match).
    pub fn is_master_duel_format(&self) -> bool {
        self.formats
            .iter()
            .any(|f| f.eq_ignore_ascii_case("Master Duel"))
    }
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
    pub card_prices: Vec<YgoPriceEntry>,
    #[serde(default)]
    pub misc_info: Vec<YgoMiscEntry>,
}

impl YgoCardMiscRow {
    /// Returns the best positive finite market price across `card_prices`.
    pub fn effective_market_price(&self) -> Option<f64> {
        self.card_prices
            .iter()
            .find_map(YgoPriceEntry::effective_market_price)
    }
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

#[inline]
fn min_nonzero_u16(a: u16, b: u16) -> u16 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (x, y) => x.min(y),
    }
}

#[inline]
fn min_nonzero_opt_u16(a: Option<u16>, b: Option<u16>) -> Option<u16> {
    let merged = min_nonzero_u16(a.unwrap_or(0), b.unwrap_or(0));
    (merged > 0).then_some(merged)
}

fn merge_cached_ym_entry(dst: &mut CachedYmPopEntry, src: CachedYmPopEntry) {
    if dst.konami_id == 0 {
        dst.konami_id = src.konami_id;
    }
    if dst.name.is_none() {
        dst.name = src.name;
    }
    dst.tcg_pop_rank = min_nonzero_opt_u16(dst.tcg_pop_rank, src.tcg_pop_rank);
    dst.ocg_pop_rank = min_nonzero_opt_u16(dst.ocg_pop_rank, src.ocg_pop_rank);
    dst.tcg_deck_count = dst.tcg_deck_count.max(src.tcg_deck_count);
    dst.genesys_points = dst.genesys_points.max(src.genesys_points);
}

fn ym_pop_row_to_cached_entry(row: YmPopRow) -> Option<CachedYmPopEntry> {
    let konami_id = row
        .konami_id
        .as_ref()
        .and_then(parse_konami_id)
        .unwrap_or(0);
    let name = row
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let tcg_pop_rank = row
        .tcg_pop_rank
        .filter(|&r| r > 0)
        .map(|r| r.min(u16::MAX as u32) as u16);
    let ocg_pop_rank = row
        .ocg_pop_rank
        .filter(|&r| r > 0)
        .map(|r| r.min(u16::MAX as u32) as u16);
    let tcg_deck_count = row.deck_types_tcg.len().min(u16::MAX as usize) as u16;
    let genesys_points = row.genesys_points.unwrap_or(0).min(u16::MAX as u32) as u16;

    if konami_id == 0 && name.is_none() {
        return None;
    }
    if tcg_pop_rank.is_none()
        && ocg_pop_rank.is_none()
        && tcg_deck_count == 0
        && genesys_points == 0
    {
        return None;
    }

    Some(CachedYmPopEntry {
        konami_id,
        name,
        tcg_pop_rank,
        ocg_pop_rank,
        tcg_deck_count,
        genesys_points,
    })
}

fn merge_cached_ym_entries(
    entries: impl IntoIterator<Item = CachedYmPopEntry>,
) -> Vec<CachedYmPopEntry> {
    let mut by_id: BTreeMap<u32, CachedYmPopEntry> = BTreeMap::new();
    let mut name_to_id: HashMap<String, u32> = HashMap::new();
    let mut name_only_pending: Vec<(String, CachedYmPopEntry)> = Vec::new();

    for mut entry in entries {
        entry.tcg_pop_rank = entry.tcg_pop_rank.filter(|&r| r > 0);
        entry.ocg_pop_rank = entry.ocg_pop_rank.filter(|&r| r > 0);
        if let Some(ref mut name) = entry.name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                entry.name = None;
            } else if trimmed.len() != name.len() {
                *name = trimmed.to_string();
            }
        }
        if entry.konami_id == 0 && entry.name.is_none() {
            continue;
        }
        if entry.tcg_pop_rank.is_none()
            && entry.ocg_pop_rank.is_none()
            && entry.tcg_deck_count == 0
            && entry.genesys_points == 0
        {
            continue;
        }

        if entry.konami_id > 0 {
            if let Some(ref n) = entry.name {
                name_to_id
                    .entry(n.to_ascii_lowercase())
                    .or_insert(entry.konami_id);
            }
            match by_id.entry(entry.konami_id) {
                BTreeEntry::Occupied(mut occ) => merge_cached_ym_entry(occ.get_mut(), entry),
                BTreeEntry::Vacant(vac) => {
                    vac.insert(entry);
                }
            }
        } else if let Some(ref n) = entry.name {
            name_only_pending.push((n.to_ascii_lowercase(), entry));
        }
    }

    let mut by_lower_name: BTreeMap<String, CachedYmPopEntry> = BTreeMap::new();
    for (lower, entry) in name_only_pending {
        if let Some(&existing_id) = name_to_id.get(&lower) {
            if let Some(cur) = by_id.get_mut(&existing_id) {
                merge_cached_ym_entry(cur, entry);
            }
        } else {
            match by_lower_name.entry(lower) {
                BTreeEntry::Occupied(mut occ) => merge_cached_ym_entry(occ.get_mut(), entry),
                BTreeEntry::Vacant(vac) => {
                    vac.insert(entry);
                }
            }
        }
    }

    let mut merged = Vec::with_capacity(by_id.len() + by_lower_name.len());
    merged.extend(by_id.into_values());
    merged.extend(by_lower_name.into_values());
    merged
}

/// Parses and merges upstream YuGiOhMeta TCG and OCG popularity JSON arrays into deterministic,
/// slim projected `CachedYmPopEntry` rows (merged by `konamiID`, or normalized lowercase `name`
/// when `konamiID` is absent, keeping min non-zero ranks and max deck count / genesys points).
pub fn parse_and_merge_ym_pop_json(
    tcg_bytes: Option<&[u8]>,
    ocg_bytes: Option<&[u8]>,
) -> Result<Vec<CachedYmPopEntry>, serde_json::Error> {
    let tcg_rows: Vec<YmPopRow> = match tcg_bytes {
        Some(bytes) => serde_json::from_slice(bytes)?,
        None => Vec::new(),
    };
    let ocg_rows: Vec<YmPopRow> = match ocg_bytes {
        Some(bytes) => serde_json::from_slice(bytes)?,
        None => Vec::new(),
    };

    Ok(merge_cached_ym_entries(
        tcg_rows
            .into_iter()
            .chain(ocg_rows)
            .filter_map(ym_pop_row_to_cached_entry),
    ))
}

/// Parses a compact cached `data/ym-pop-cache.json` payload into `CachedYmPopEntry` records.
pub fn parse_ym_pop_cache_json(
    json_bytes: &[u8],
) -> Result<Vec<CachedYmPopEntry>, serde_json::Error> {
    let mut entries: Vec<CachedYmPopEntry> = serde_json::from_slice(json_bytes)?;
    for entry in &mut entries {
        entry.tcg_pop_rank = entry.tcg_pop_rank.filter(|&r| r > 0);
        entry.ocg_pop_rank = entry.ocg_pop_rank.filter(|&r| r > 0);
        if let Some(ref mut name) = entry.name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                entry.name = None;
            } else if trimmed.len() != name.len() {
                *name = trimmed.to_string();
            }
        }
    }
    Ok(entries)
}

fn merge_cached_mdm_meta_entry(dst: &mut CachedMdmMetaEntry, src: CachedMdmMetaEntry) {
    if dst.konami_id == 0 {
        dst.konami_id = src.konami_id;
    }
    if dst.name.is_none() {
        dst.name = src.name;
    }
    dst.md_available |= src.md_available;
    let dst_ban = BanlistStatus::from_bits(dst.md_ban);
    let src_ban = BanlistStatus::from_bits(src.md_ban);
    dst.md_ban = dst_ban.most_restrictive(src_ban) as u8;
    let dst_rarity = MasterDuelRarity::from_bits(dst.md_rarity);
    let src_rarity = MasterDuelRarity::from_bits(src.md_rarity);
    dst.md_rarity = dst_rarity.max(src_rarity) as u8;
}

fn mdm_meta_row_to_cached_entry(row: MdmMetaRow) -> Option<CachedMdmMetaEntry> {
    let konami_id = row
        .konami_id
        .as_ref()
        .and_then(parse_konami_id)
        .unwrap_or(0);
    let name = row
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if konami_id == 0 && name.is_none() {
        return None;
    }
    let md_rarity = row
        .rarity
        .as_deref()
        .map(MasterDuelRarity::from_mdm_str)
        .unwrap_or(MasterDuelRarity::None);
    let md_ban = row
        .ban_status
        .as_deref()
        .map(BanlistStatus::from_mdm_str)
        .unwrap_or(BanlistStatus::Unlimited);
    let has_release = row
        .release
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let md_available = has_release || md_rarity != MasterDuelRarity::None;

    if !md_available && md_ban == BanlistStatus::Unlimited && md_rarity == MasterDuelRarity::None {
        return None;
    }

    Some(CachedMdmMetaEntry {
        konami_id,
        name,
        md_available,
        md_ban: md_ban as u8,
        md_rarity: md_rarity as u8,
    })
}

/// Parses and merges paginated Master Duel Meta card metadata JSON payloads
/// (`fields=konamiID,name,rarity,banStatus,release`) into deterministic, slim projected
/// `CachedMdmMetaEntry` rows.
///
/// Duplicate/stub rows sharing a `konamiID` (or normalized lowercase `name` when `konamiID` is
/// absent) never overwrite populated fields: `md_available` is OR-merged (`release.is_some() ||
/// rarity != None`), `md_rarity` keeps the highest tier (`UR > SR > R > N`), and `md_ban` keeps
/// the most restrictive status (`Forbidden > Limited > SemiLimited > Unlimited`).
pub fn parse_and_merge_mdm_meta_pages(pages: &[&[u8]]) -> Vec<CachedMdmMetaEntry> {
    let mut by_id: BTreeMap<u32, CachedMdmMetaEntry> = BTreeMap::new();
    let mut name_to_id: HashMap<String, u32> = HashMap::new();
    let mut name_only_pending: Vec<(String, CachedMdmMetaEntry)> = Vec::new();

    for page in pages {
        let Ok(rows) = serde_json::from_slice::<Vec<MdmMetaRow>>(page) else {
            continue;
        };
        for row in rows {
            let Some(entry) = mdm_meta_row_to_cached_entry(row) else {
                continue;
            };
            if entry.konami_id > 0 {
                if let Some(ref n) = entry.name {
                    name_to_id
                        .entry(n.to_ascii_lowercase())
                        .or_insert(entry.konami_id);
                }
                match by_id.entry(entry.konami_id) {
                    BTreeEntry::Occupied(mut occ) => {
                        merge_cached_mdm_meta_entry(occ.get_mut(), entry)
                    }
                    BTreeEntry::Vacant(vac) => {
                        vac.insert(entry);
                    }
                }
            } else if let Some(ref n) = entry.name {
                name_only_pending.push((n.to_ascii_lowercase(), entry));
            }
        }
    }

    let mut by_lower_name: BTreeMap<String, CachedMdmMetaEntry> = BTreeMap::new();
    for (lower, entry) in name_only_pending {
        if let Some(&existing_id) = name_to_id.get(&lower) {
            if let Some(cur) = by_id.get_mut(&existing_id) {
                merge_cached_mdm_meta_entry(cur, entry);
            }
        } else {
            match by_lower_name.entry(lower) {
                BTreeEntry::Occupied(mut occ) => merge_cached_mdm_meta_entry(occ.get_mut(), entry),
                BTreeEntry::Vacant(vac) => {
                    vac.insert(entry);
                }
            }
        }
    }

    let mut merged = Vec::with_capacity(by_id.len() + by_lower_name.len());
    merged.extend(by_id.into_values());
    merged.extend(by_lower_name.into_values());
    merged
}

/// Parses a compact cached `data/mdm-meta-cache.json` payload into `CachedMdmMetaEntry` records.
pub fn parse_mdm_meta_cache_json(
    json_bytes: &[u8],
) -> Result<Vec<CachedMdmMetaEntry>, serde_json::Error> {
    let mut entries: Vec<CachedMdmMetaEntry> = serde_json::from_slice(json_bytes)?;
    for entry in &mut entries {
        if let Some(ref mut name) = entry.name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                entry.name = None;
            } else if trimmed.len() != name.len() {
                *name = trimmed.to_string();
            }
        }
        entry.md_ban = BanlistStatus::from_bits(entry.md_ban) as u8;
        entry.md_rarity = MasterDuelRarity::from_bits(entry.md_rarity) as u8;
    }
    Ok(entries)
}

#[derive(Debug, Clone, Copy, Default)]
struct ResolvedMdmMeta {
    md_available: bool,
    md_ban: BanlistStatus,
    md_rarity: MasterDuelRarity,
}

impl ResolvedMdmMeta {
    #[inline]
    fn from_cached(entry: &CachedMdmMetaEntry) -> Self {
        Self {
            md_available: entry.md_available,
            md_ban: BanlistStatus::from_bits(entry.md_ban),
            md_rarity: MasterDuelRarity::from_bits(entry.md_rarity),
        }
    }

    #[inline]
    fn merge(&mut self, other: Self) {
        self.md_available |= other.md_available;
        self.md_ban = self.md_ban.most_restrictive(other.md_ban);
        self.md_rarity = self.md_rarity.max(other.md_rarity);
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct ResolvedYmMetrics {
    tcg_pop_rank: u16,
    ocg_pop_rank: u16,
    tcg_deck_count: u16,
    genesys_points: u16,
}

impl ResolvedYmMetrics {
    #[inline]
    fn merge(&mut self, entry: &CachedYmPopEntry) {
        self.tcg_pop_rank = min_nonzero_u16(self.tcg_pop_rank, entry.tcg_pop_rank.unwrap_or(0));
        self.ocg_pop_rank = min_nonzero_u16(self.ocg_pop_rank, entry.ocg_pop_rank.unwrap_or(0));
        self.tcg_deck_count = self.tcg_deck_count.max(entry.tcg_deck_count);
        self.genesys_points = self.genesys_points.max(entry.genesys_points);
    }
}

#[inline]
fn tournament_rank_score(rank: u16) -> f64 {
    if rank > 0 {
        1_000_000.0 / (1.0 + (rank as f64 - 1.0) * 0.015)
    } else {
        0.0
    }
}

#[inline]
fn dominance_blended_meta_score(mdm_rank: u16, ym: ResolvedYmMetrics) -> f64 {
    let tcg_score = if ym.tcg_pop_rank > 0 {
        tournament_rank_score(ym.tcg_pop_rank) + (ym.tcg_deck_count.min(50) as f64) * 3_000.0
    } else {
        0.0
    };
    let mdm_score = tournament_rank_score(mdm_rank);
    let ocg_score = tournament_rank_score(ym.ocg_pop_rank);

    let primary_max = tcg_score.max(mdm_score);
    let primary_mean = 0.5 * (tcg_score + mdm_score);
    0.65 * primary_max + 0.35 * primary_mean + 0.10 * ocg_score
}

/// Computes 100%-coverage dense synthetic popularity ranks (`1..=N`) for all `cards` by combining:
/// 1. Multi-format tournament rankings from YuGiOhMeta (`tcgPopRank`, `ocgPopRank`, `deckTypesTCG`, `genesysPoints`)
///    and Master Duel Meta (`popRank`) using a Format Dominance Blend,
/// 2. Full-corpus YGOPRODeck `misc=yes` metrics (`viewsweek`, `views`, `staple`, `upvotes`, `banlist_info`,
///    and recency/activity-gated `card_prices`),
/// 3. Deterministic tie-breaking by `release_date` descending, ASCII case-insensitive `name` ascending, `id` ascending.
pub fn compute_synthetic_popularity_ranks(
    cards: &[CardData],
    mdm_entries: &[(u32, u16)],
    ym_entries: &[CachedYmPopEntry],
    cdb_aliases: &HashMap<u32, u32>,
    ygo_rows: &[YgoCardMiscRow],
) -> Vec<(u32, u16)> {
    compute_synthetic_popularity_ranks_with_flags(
        cards,
        mdm_entries,
        &[],
        ym_entries,
        cdb_aliases,
        ygo_rows,
    )
    .into_iter()
    .map(|(id, rank, _)| (id, rank))
    .collect()
}

/// Computes 100%-coverage dense synthetic popularity ranks (`1..=N`) plus bit-packed `CardMetaFlags` (`u16`, `M2-B`)
/// for all `cards` from YuGiOhMeta TCG/OCG popularity, MDM `popRank`, MDM card metadata (`data/mdm-meta-cache.json`),
/// and YGOPRODeck `misc=yes` (including fallback Master Duel availability & rarity).
pub fn compute_synthetic_popularity_ranks_with_flags(
    cards: &[CardData],
    mdm_entries: &[(u32, u16)],
    mdm_meta_entries: &[CachedMdmMetaEntry],
    ym_entries: &[CachedYmPopEntry],
    cdb_aliases: &HashMap<u32, u32>,
    ygo_rows: &[YgoCardMiscRow],
) -> Vec<(u32, u16, u16)> {
    if cards.is_empty() {
        if ym_entries.is_empty() {
            return mdm_entries
                .iter()
                .copied()
                .filter(|&(id, rank)| id > 0 && rank > 0)
                .map(|(id, rank)| (id, rank, 0u16))
                .collect();
        }
        let mut mdm_map: HashMap<u32, u16> = HashMap::with_capacity(mdm_entries.len());
        for &(id, rank) in mdm_entries {
            if id > 0 && rank > 0 {
                mdm_map
                    .entry(id)
                    .and_modify(|cur| *cur = (*cur).min(rank))
                    .or_insert(rank);
            }
        }
        let mut ym_map: HashMap<u32, ResolvedYmMetrics> = HashMap::with_capacity(ym_entries.len());
        for entry in ym_entries {
            if entry.konami_id > 0 {
                ym_map.entry(entry.konami_id).or_default().merge(entry);
            }
        }
        let mut all_ids: Vec<u32> = mdm_map
            .keys()
            .copied()
            .chain(ym_map.keys().copied())
            .collect();
        all_ids.sort_unstable();
        all_ids.dedup();
        let mut scored: Vec<(u32, f64)> = all_ids
            .into_iter()
            .filter_map(|id| {
                let mdm_rank = mdm_map.get(&id).copied().unwrap_or(0);
                let ym = ym_map.get(&id).copied().unwrap_or_default();
                let score = dominance_blended_meta_score(mdm_rank, ym)
                    + (ym.genesys_points as f64) * 2_500.0;
                (score > 0.0).then_some((id, score))
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        return scored
            .into_iter()
            .enumerate()
            .map(|(idx, (id, _))| (id, (idx + 1).min(u16::MAX as usize) as u16, 0u16))
            .collect();
    }

    let mut card_ids: HashSet<u32> = HashSet::with_capacity(cards.len());
    let mut card_canonical_by_id: HashMap<u32, u32> = HashMap::new();
    let mut max_release_date: u16 = 0;
    for c in cards {
        card_ids.insert(c.id);
        let canon = c.canonical_id();
        if canon != c.id {
            card_canonical_by_id.insert(c.id, canon);
        }
        if let Some(d) = c.effective_release_date() {
            if d < PRERELEASE_DATE_DAYS && d > max_release_date {
                max_release_date = d;
            }
        }
    }
    let recent_cutoff = max_release_date.saturating_sub(730);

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

    let mut ym_by_id: HashMap<u32, ResolvedYmMetrics> = HashMap::with_capacity(ym_entries.len());
    let mut card_id_by_lower_name: Option<HashMap<String, u32>> = None;
    for entry in ym_entries {
        let raw_id = entry.konami_id;
        let resolved_id = if raw_id > 0 && card_ids.contains(&raw_id) {
            Some(raw_id)
        } else if let Some(&canon) = (raw_id > 0)
            .then(|| alt_to_canonical.get(&raw_id))
            .flatten()
            .filter(|&&c| card_ids.contains(&c))
        {
            Some(canon)
        } else if raw_id > 1 && card_ids.contains(&(raw_id - 1)) {
            Some(raw_id - 1)
        } else {
            entry
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|name| {
                    let map = card_id_by_lower_name.get_or_insert_with(|| {
                        let mut m = HashMap::with_capacity(cards.len());
                        for c in cards {
                            let trimmed = c.name.trim();
                            if !trimmed.is_empty() {
                                m.entry(trimmed.to_ascii_lowercase()).or_insert(c.id);
                            }
                        }
                        m
                    });
                    map.get(&name.to_ascii_lowercase()).copied()
                })
        };

        if let Some(canon_id) = resolved_id {
            ym_by_id.entry(canon_id).or_default().merge(entry);
        }
    }

    let mut mdm_meta_by_id: HashMap<u32, ResolvedMdmMeta> =
        HashMap::with_capacity(mdm_meta_entries.len());
    for entry in mdm_meta_entries {
        let raw_id = entry.konami_id;
        let resolved_id = if raw_id > 0 && card_ids.contains(&raw_id) {
            Some(raw_id)
        } else if let Some(&canon) = (raw_id > 0)
            .then(|| alt_to_canonical.get(&raw_id))
            .flatten()
            .filter(|&&c| card_ids.contains(&c))
        {
            Some(canon)
        } else if raw_id > 1 && card_ids.contains(&(raw_id - 1)) {
            Some(raw_id - 1)
        } else {
            entry
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|name| {
                    let map = card_id_by_lower_name.get_or_insert_with(|| {
                        let mut m = HashMap::with_capacity(cards.len());
                        for c in cards {
                            let trimmed = c.name.trim();
                            if !trimmed.is_empty() {
                                m.entry(trimmed.to_ascii_lowercase()).or_insert(c.id);
                            }
                        }
                        m
                    });
                    map.get(&name.to_ascii_lowercase()).copied()
                })
        };

        if let Some(target_id) = resolved_id {
            let meta = ResolvedMdmMeta::from_cached(entry);
            mdm_meta_by_id
                .entry(target_id)
                .and_modify(|cur| cur.merge(meta))
                .or_insert(meta);
            if let Some(&canon_id) = card_canonical_by_id.get(&target_id) {
                if canon_id != target_id {
                    mdm_meta_by_id
                        .entry(canon_id)
                        .and_modify(|cur| cur.merge(meta))
                        .or_insert(meta);
                }
            }
        }
    }

    let mut scores: Vec<f64> = Vec::with_capacity(cards.len());
    let mut flags_per_card: Vec<u16> = Vec::with_capacity(cards.len());
    for c in cards {
        let mdm_rank = mdm_ranks.get(&c.id).copied().unwrap_or(0);
        let ym = ym_by_id.get(&c.id).copied().unwrap_or_default();
        let meta_score = dominance_blended_meta_score(mdm_rank, ym);
        let genesys_bonus = (ym.genesys_points as f64) * 2_500.0;

        let is_recent = match c.effective_release_date() {
            Some(d) if d == PRERELEASE_DATE_DAYS => true,
            Some(d) if max_release_date > 0 => d >= recent_cutoff,
            _ => false,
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

        let (ygo_score, base_flags, ygo_md_fallback) = if let Some(row_idx) = matched_row {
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
            let banlist_bonus = match tcg_ban {
                BanlistStatus::Limited => 25_000.0,
                BanlistStatus::SemiLimited => 10_000.0,
                BanlistStatus::Forbidden | BanlistStatus::Unlimited => 0.0,
            };
            if let Some(misc) = row.misc_info.first() {
                let is_staple = misc
                    .staple
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("yes"));
                let price_bonus =
                    if (misc.viewsweek >= 50 || is_recent) && misc.is_tcg_legal_or_unspecified() {
                        row.effective_market_price()
                            .map_or(0.0, |p| (1.0 + p).ln() * 8_000.0)
                    } else {
                        0.0
                    };
                let score = (misc.viewsweek as f64) * 45.0
                    + (misc.views as f64) * 0.12
                    + if is_staple { 150_000.0 } else { 0.0 }
                    + (misc.upvotes as f64) * 200.0
                    + banlist_bonus
                    + price_bonus;
                let ygo_md_rarity = misc
                    .md_rarity
                    .as_deref()
                    .map(MasterDuelRarity::from_ygoprodeck_str)
                    .unwrap_or(MasterDuelRarity::None);
                let ygo_md_available =
                    misc.is_master_duel_format() || ygo_md_rarity != MasterDuelRarity::None;
                (
                    score,
                    CardMetaFlags::new(tcg_ban, ocg_ban, is_staple),
                    (ygo_md_available, ygo_md_rarity),
                )
            } else {
                let price_bonus = if is_recent {
                    row.effective_market_price()
                        .map_or(0.0, |p| (1.0 + p).ln() * 8_000.0)
                } else {
                    0.0
                };
                (
                    banlist_bonus + price_bonus,
                    CardMetaFlags::new(tcg_ban, ocg_ban, false),
                    (false, MasterDuelRarity::None),
                )
            }
        } else {
            (
                0.0,
                CardMetaFlags::default(),
                (false, MasterDuelRarity::None),
            )
        };

        let mut resolved_mdm: Option<ResolvedMdmMeta> = mdm_meta_by_id.get(&c.id).copied();
        let canon = c.canonical_id();
        if canon != c.id {
            if let Some(&canon_mdm) = mdm_meta_by_id.get(&canon) {
                match &mut resolved_mdm {
                    Some(cur) => cur.merge(canon_mdm),
                    None => resolved_mdm = Some(canon_mdm),
                }
            }
        }

        let (md_available, md_ban, md_rarity) = if let Some(mdm) = resolved_mdm {
            (mdm.md_available, mdm.md_ban, mdm.md_rarity)
        } else {
            (
                ygo_md_fallback.0,
                BanlistStatus::Unlimited,
                ygo_md_fallback.1,
            )
        };

        scores.push(meta_score + genesys_bonus + ygo_score);
        flags_per_card.push(
            base_flags
                .with_psct_cohort(c.psct_cohort())
                .with_master_duel(md_available, md_ban, md_rarity)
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

/// Ensures the 24h-cached YGOPRODeck `misc=yes` payload (`data/ygo-misc-cache.json`) is populated
/// when `allow_network` is true so both `sync_psct_cohorts` and `sync_popularity_sidecar_with_corpus`
/// can read it on fresh checkouts/CI runners.
pub fn ensure_ygo_misc_cache(ygo_misc_cache_path: &Path, allow_network: bool) {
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

fn read_ym_cache_file(ym_cache_path: &Path) -> std::io::Result<Vec<CachedYmPopEntry>> {
    if ym_cache_path.exists() {
        let raw = fs::read(ym_cache_path)?;
        Ok(parse_ym_pop_cache_json(&raw).unwrap_or_default())
    } else {
        Ok(Vec::new())
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum YmFeedKind {
    Tcg,
    Ocg,
}

fn parse_ym_feed_entries(bytes: Option<&[u8]>) -> Option<Vec<CachedYmPopEntry>> {
    bytes
        .and_then(|raw| serde_json::from_slice::<Vec<YmPopRow>>(raw).ok())
        .map(|rows| {
            rows.into_iter()
                .filter_map(ym_pop_row_to_cached_entry)
                .collect::<Vec<_>>()
        })
        .filter(|entries| !entries.is_empty())
}

fn overlay_fresh_ym_entry(
    dst: &mut CachedYmPopEntry,
    fresh: CachedYmPopEntry,
    fresh_feed: YmFeedKind,
) {
    if fresh.konami_id > 0 {
        dst.konami_id = fresh.konami_id;
    }
    if fresh.name.is_some() {
        dst.name = fresh.name;
    }
    match fresh_feed {
        YmFeedKind::Tcg => {
            dst.tcg_pop_rank = fresh.tcg_pop_rank;
            dst.tcg_deck_count = fresh.tcg_deck_count;
            if fresh.ocg_pop_rank.is_some() {
                dst.ocg_pop_rank = fresh.ocg_pop_rank;
            }
        }
        YmFeedKind::Ocg => {
            dst.ocg_pop_rank = fresh.ocg_pop_rank;
            if fresh.tcg_pop_rank.is_some() {
                dst.tcg_pop_rank = fresh.tcg_pop_rank;
            }
            if fresh.tcg_deck_count > 0 {
                dst.tcg_deck_count = fresh.tcg_deck_count;
            }
        }
    }
    dst.genesys_points = fresh.genesys_points;
}

/// Combines stale on-disk YuGiOhMeta entries with a single succeeded fresh feed (`fresh_feed`):
/// strips fields owned by `fresh_feed` from stale entries first so dropped cards do not retain
/// obsolete ranks/deck counts, then overlays `fresh` entries onto matched stale cards (letting
/// fresh feed metrics and `genesys_points` override stale values instead of taking min/max).
fn overlay_fresh_ym_feed_onto_stale(
    stale_entries: Vec<CachedYmPopEntry>,
    fresh_entries: Vec<CachedYmPopEntry>,
    fresh_feed: YmFeedKind,
) -> Vec<CachedYmPopEntry> {
    let stripped_stale = merge_cached_ym_entries(stale_entries.into_iter().filter_map(
        |mut entry| match fresh_feed {
            YmFeedKind::Tcg => {
                entry.tcg_pop_rank = None;
                entry.tcg_deck_count = 0;
                entry.ocg_pop_rank.is_some_and(|r| r > 0).then_some(entry)
            }
            YmFeedKind::Ocg => {
                entry.ocg_pop_rank = None;
                entry.tcg_pop_rank.is_some_and(|r| r > 0).then_some(entry)
            }
        },
    ));
    let fresh_merged = merge_cached_ym_entries(fresh_entries);

    let mut by_id: BTreeMap<u32, CachedYmPopEntry> = BTreeMap::new();
    let mut name_to_id: HashMap<String, u32> = HashMap::new();
    let mut by_lower_name: BTreeMap<String, CachedYmPopEntry> = BTreeMap::new();
    let mut fresh_touched_ids: HashSet<u32> = HashSet::new();

    for entry in stripped_stale {
        if entry.konami_id > 0 {
            if let Some(ref n) = entry.name {
                name_to_id
                    .entry(n.to_ascii_lowercase())
                    .or_insert(entry.konami_id);
            }
            by_id.insert(entry.konami_id, entry);
        } else if let Some(ref n) = entry.name {
            by_lower_name.insert(n.to_ascii_lowercase(), entry);
        }
    }

    for fresh in fresh_merged {
        if fresh.konami_id > 0 {
            let id = fresh.konami_id;
            let fresh_lower = fresh.name.as_deref().map(str::to_ascii_lowercase);
            if let Some(existing) = by_id.get_mut(&id) {
                if let Some(ref lower) = fresh_lower {
                    if let Some(stale_named) = by_lower_name.remove(lower) {
                        merge_cached_ym_entry(existing, stale_named);
                    }
                }
                if fresh_touched_ids.contains(&id) {
                    merge_cached_ym_entry(existing, fresh);
                } else {
                    overlay_fresh_ym_entry(existing, fresh, fresh_feed);
                    fresh_touched_ids.insert(id);
                }
                if let Some(lower) = fresh_lower {
                    name_to_id.insert(lower, id);
                }
            } else if let Some(mut existing) = fresh_lower
                .as_ref()
                .and_then(|lower| by_lower_name.remove(lower))
            {
                overlay_fresh_ym_entry(&mut existing, fresh, fresh_feed);
                if let Some(lower) = fresh_lower {
                    name_to_id.insert(lower, id);
                }
                by_id.insert(id, existing);
                fresh_touched_ids.insert(id);
            } else {
                if let Some(lower) = fresh_lower {
                    name_to_id.entry(lower).or_insert(id);
                }
                by_id.insert(id, fresh);
                fresh_touched_ids.insert(id);
            }
        } else if let Some(lower) = fresh.name.as_deref().map(str::to_ascii_lowercase) {
            if let Some(&existing_id) = name_to_id.get(&lower) {
                if let Some(existing) = by_id.get_mut(&existing_id) {
                    if fresh_touched_ids.contains(&existing_id) {
                        merge_cached_ym_entry(existing, fresh);
                    } else {
                        overlay_fresh_ym_entry(existing, fresh, fresh_feed);
                        fresh_touched_ids.insert(existing_id);
                    }
                }
            } else if let Some(existing) = by_lower_name.get_mut(&lower) {
                overlay_fresh_ym_entry(existing, fresh, fresh_feed);
            } else {
                by_lower_name.insert(lower, fresh);
            }
        }
    }

    let mut merged = Vec::with_capacity(by_id.len() + by_lower_name.len());
    merged.extend(by_id.into_values());
    merged.extend(by_lower_name.into_values());
    merged
}

/// Parses fetched YuGiOhMeta TCG and OCG JSON payloads independently once each and resolves the
/// effective `CachedYmPopEntry` list for the current run:
/// - When BOTH feeds succeed and project to non-empty valid entries, persists the complete
///   TCG+OCG snapshot to `ym_cache_path`.
/// - On partial failure (only one feed yields non-empty valid entries, while the other is absent,
///   invalid JSON, `[]`, or contains zero valid entries), leaves any existing stale `ym_cache_path`
///   untouched on disk (preserving its mtime so retries are not suppressed for 24h) and overlays
///   the succeeded feed onto stale on-disk entries in memory.
/// - When neither feed yields valid entries, falls back to reading any existing `ym_cache_path`.
fn resolve_ym_pop_entries(
    ym_cache_path: &Path,
    tcg_bytes: Option<&[u8]>,
    ocg_bytes: Option<&[u8]>,
) -> std::io::Result<Vec<CachedYmPopEntry>> {
    let tcg_entries = parse_ym_feed_entries(tcg_bytes);
    let ocg_entries = parse_ym_feed_entries(ocg_bytes);

    match (tcg_entries, ocg_entries) {
        (Some(tcg), Some(ocg)) => {
            let merged = merge_cached_ym_entries(tcg.into_iter().chain(ocg));
            if !merged.is_empty() {
                if let Some(parent) = ym_cache_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Ok(serialized) = serde_json::to_string(&merged) {
                    let _ = fs::write(ym_cache_path, serialized);
                }
                return Ok(merged);
            }
            read_ym_cache_file(ym_cache_path)
        }
        (Some(fresh_tcg), None) => {
            let stale_entries = read_ym_cache_file(ym_cache_path)?;
            Ok(overlay_fresh_ym_feed_onto_stale(
                stale_entries,
                fresh_tcg,
                YmFeedKind::Tcg,
            ))
        }
        (None, Some(fresh_ocg)) => {
            let stale_entries = read_ym_cache_file(ym_cache_path)?;
            Ok(overlay_fresh_ym_feed_onto_stale(
                stale_entries,
                fresh_ocg,
                YmFeedKind::Ocg,
            ))
        }
        (None, None) => read_ym_cache_file(ym_cache_path),
    }
}

fn read_mdm_meta_cache_file(
    mdm_meta_cache_path: &Path,
) -> std::io::Result<Vec<CachedMdmMetaEntry>> {
    if mdm_meta_cache_path.exists() {
        let raw = fs::read(mdm_meta_cache_path)?;
        Ok(parse_mdm_meta_cache_json(&raw).unwrap_or_default())
    } else {
        Ok(Vec::new())
    }
}

/// Fetches or reads cached MDM `popRank` (`data/mdm-pop-cache.json`), Master Duel Meta
/// banlist/availability/rarity (`data/mdm-meta-cache.json`), YuGiOhMeta TCG/OCG
/// popularity (`data/ym-pop-cache.json`), and full-corpus YGOPRODeck `misc=yes` metadata
/// (`data/ygo-misc-cache.json`, 24h TTL) and writes the 100%-coverage compact binary sidecar
/// `web/public/data/popularity.bin` in `YPOP` v1 + `M2-B` format (8 bytes/card).
#[allow(clippy::too_many_arguments)]
pub fn sync_popularity_sidecar_with_corpus(
    cards: &[CardData],
    cdb_aliases: &HashMap<u32, u32>,
    output_dir: &Path,
    mdm_cache_path: &Path,
    mdm_meta_cache_path: &Path,
    ym_cache_path: &Path,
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

    let mdm_meta_entries = if allow_network
        && !is_cache_file_fresh(mdm_meta_cache_path, MDM_CACHE_TTL_SECS)
    {
        let mut raw_pages: Vec<Vec<u8>> = Vec::new();
        let mut completed_cleanly = true;
        for page in 1..=6 {
            let url = format!(
                    "https://www.masterduelmeta.com/api/v1/cards?limit=3000&page={page}&fields=konamiID,name,rarity,banStatus,release"
                );
            let Some(bytes) = fetch_url_bytes(&url) else {
                completed_cleanly = false;
                break;
            };
            let Ok(rows) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) else {
                completed_cleanly = false;
                break;
            };
            let row_count = rows.len();
            if row_count == 0 {
                break;
            }
            raw_pages.push(bytes);
            if row_count < 3000 {
                break;
            }
        }
        if completed_cleanly && !raw_pages.is_empty() {
            let page_slices: Vec<&[u8]> = raw_pages.iter().map(Vec::as_slice).collect();
            let merged = parse_and_merge_mdm_meta_pages(&page_slices);
            if !merged.is_empty() {
                if let Some(parent) = mdm_meta_cache_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Ok(serialized) = serde_json::to_string(&merged) {
                    let _ = fs::write(mdm_meta_cache_path, serialized);
                }
                merged
            } else {
                read_mdm_meta_cache_file(mdm_meta_cache_path)?
            }
        } else {
            read_mdm_meta_cache_file(mdm_meta_cache_path)?
        }
    } else {
        read_mdm_meta_cache_file(mdm_meta_cache_path)?
    };

    let ym_entries = if allow_network && !is_cache_file_fresh(ym_cache_path, MDM_CACHE_TTL_SECS) {
        let tcg_url =
            "https://www.yugiohmeta.com/api/v1/cards?tcgPopRank%5B%24lt%5D=100000&limit=3000";
        let ocg_url =
            "https://www.yugiohmeta.com/api/v1/cards?ocgPopRank%5B%24lt%5D=100000&limit=3000";
        let tcg_bytes = fetch_url_bytes(tcg_url);
        let ocg_bytes = fetch_url_bytes(ocg_url);
        resolve_ym_pop_entries(ym_cache_path, tcg_bytes.as_deref(), ocg_bytes.as_deref())?
    } else {
        read_ym_cache_file(ym_cache_path)?
    };

    ensure_ygo_misc_cache(ygo_misc_cache_path, allow_network);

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
    if mdm_entries.is_empty()
        && mdm_meta_entries.is_empty()
        && ym_entries.is_empty()
        && ygo_rows.is_empty()
        && sidecar_path.exists()
    {
        if let Ok(existing_bytes) = fs::read(&sidecar_path) {
            if let Ok(existing_entries) = decode_popularity_sidecar(&existing_bytes) {
                return Ok(existing_entries.len());
            }
        }
    }

    let entries = compute_synthetic_popularity_ranks_with_flags(
        cards,
        &mdm_entries,
        &mdm_meta_entries,
        &ym_entries,
        cdb_aliases,
        &ygo_rows,
    );

    let sidecar_bytes = encode_popularity_sidecar_with_flags(&entries);
    fs::write(sidecar_path, sidecar_bytes)?;
    Ok(entries.len())
}

/// Fetches or reads cached MDM `popRank` (`data/mdm-pop-cache.json`), sibling MDM card metadata
/// (`data/mdm-meta-cache.json`), sibling YuGiOhMeta (`data/ym-pop-cache.json`), and sibling
/// YGOPRODeck (`data/ygo-misc-cache.json`) caches (24h TTL) and writes the compact binary sidecar
/// `web/public/data/popularity.bin`.
pub fn sync_popularity_sidecar(
    output_dir: &Path,
    cache_path: &Path,
    allow_network: bool,
) -> std::io::Result<usize> {
    let empty_aliases = HashMap::new();
    let parent = cache_path.parent().unwrap_or_else(|| Path::new("data"));
    let default_mdm_meta_cache = parent.join("mdm-meta-cache.json");
    let default_ym_cache = parent.join("ym-pop-cache.json");
    let default_ygo_cache = parent.join("ygo-misc-cache.json");
    sync_popularity_sidecar_with_corpus(
        &[],
        &empty_aliases,
        output_dir,
        cache_path,
        &default_mdm_meta_cache,
        &default_ym_cache,
        &default_ygo_cache,
        allow_network,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::db::{
        decode_popularity_sidecar_with_flags, encode_popularity_sidecar_with_flags,
    };
    use ygo_psct_core::types::{PsctCohort, Race};

    fn make_card(id: u32, name: &str, release_date: u16) -> CardData {
        CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 1500,
            def: 1500,
            level: 4,
            race: Race::WARRIOR,
            attribute: Attribute::LIGHT,
            setcode: 0,
            desc: "If this card is Normal Summoned: Draw 1 card.".to_string(),
            art: None,
            release_date,
        }
    }

    #[test]
    fn ym_pop_json_merges_tcg_ocg_by_id_and_name_and_roundtrips_compact_cache() {
        let tcg_json = br#"[
            {
                "konamiID": "14558127",
                "name": "Ash Blossom & Joyous Spring",
                "tcgPopRank": 5,
                "deckTypesTCG": [{"name": "Snake-Eye"}, {"name": "Yubel"}, {"name": "Tenpai"}],
                "genesysPoints": 10,
                "extraIgnoredField": {"nested": [1, 2, 3]}
            },
            {
                "konamiID": 14558127,
                "name": "Ash Blossom & Joyous Spring",
                "tcgPopRank": 2,
                "deckTypesTCG": [{"name": "A"}],
                "genesysPoints": 15
            },
            {
                "konamiID": null,
                "name": "  Dominus Impulse  ",
                "tcgPopRank": 12,
                "deckTypesTCG": ["Deck1", "Deck2"],
                "genesysPoints": 5
            },
            {
                "konamiID": "",
                "name": "   ",
                "tcgPopRank": 1
            },
            {
                "konamiID": "99999999",
                "name": "Zero Signal Card",
                "tcgPopRank": 0,
                "ocgPopRank": 0,
                "deckTypesTCG": null,
                "genesysPoints": 0
            }
        ]"#;

        let ocg_json = br#"[
            {
                "konamiID": 14558127,
                "name": "Ash Blossom & Joyous Spring",
                "ocgPopRank": 3,
                "deckTypesTCG": null,
                "genesysPoints": 8
            },
            {
                "konamiID": null,
                "name": "dominus impulse",
                "tcgPopRank": 8,
                "ocgPopRank": 4,
                "deckTypesTCG": ["D1", "D2", "D3", "D4"],
                "genesysPoints": 20
            },
            {
                "konamiID": "80181649",
                "name": "Case of K9",
                "ocgPopRank": 7
            },
            {
                "name": "case of k9",
                "tcgPopRank": 14,
                "genesysPoints": 3
            }
        ]"#;

        let merged = parse_and_merge_ym_pop_json(Some(tcg_json), Some(ocg_json))
            .expect("merge valid TCG+OCG payloads");

        assert_eq!(
            merged.len(),
            3,
            "zero-signal and empty rows must be omitted"
        );

        let ash = merged
            .iter()
            .find(|e| e.konami_id == 14558127)
            .expect("Ash Blossom merged by konamiID");
        assert_eq!(ash.tcg_pop_rank, Some(2));
        assert_eq!(ash.ocg_pop_rank, Some(3));
        assert_eq!(ash.tcg_deck_count, 3);
        assert_eq!(ash.genesys_points, 15);

        let k9 = merged
            .iter()
            .find(|e| e.konami_id == 80181649)
            .expect("name-only row merged into ID-bearing row");
        assert_eq!(k9.tcg_pop_rank, Some(14));
        assert_eq!(k9.ocg_pop_rank, Some(7));
        assert_eq!(k9.genesys_points, 3);

        let dominus = merged
            .iter()
            .find(|e| e.konami_id == 0)
            .expect("name-only rows merged case-insensitively");
        assert_eq!(dominus.name.as_deref(), Some("Dominus Impulse"));
        assert_eq!(dominus.tcg_pop_rank, Some(8));
        assert_eq!(dominus.ocg_pop_rank, Some(4));
        assert_eq!(dominus.tcg_deck_count, 4);
        assert_eq!(dominus.genesys_points, 20);

        // Compact cache JSON round-trip
        let cache_bytes = serde_json::to_vec(&merged).expect("serialize compact cache");
        let roundtripped = parse_ym_pop_cache_json(&cache_bytes).expect("parse compact cache JSON");
        assert_eq!(roundtripped, merged);
    }

    #[test]
    fn ym_pop_json_treats_js_max_value_sentinel_ranks_as_unranked() {
        let tcg_json = br#"[
            {
                "konamiID": "65711558",
                "name": "Ancient Warriors Oath - Double Dragon Lords",
                "tcgPopRank": 365,
                "ocgPopRank": 1.7976931348623157e+308,
                "deckTypesTCG": ["Toon Tri-Brigade"]
            }
        ]"#;
        let ocg_json = br#"[
            {
                "konamiID": "57312333",
                "name": "Amazoness Call",
                "tcgPopRank": 1.7976931348623157e+308,
                "ocgPopRank": 122,
                "deckTypesTCG": []
            }
        ]"#;

        let merged = parse_and_merge_ym_pop_json(Some(tcg_json), Some(ocg_json))
            .expect("parse payloads containing JS Number.MAX_VALUE sentinel ranks");
        assert_eq!(merged.len(), 2);

        let ddl = merged
            .iter()
            .find(|e| e.konami_id == 65711558)
            .expect("TCG-only card preserved");
        assert_eq!(ddl.tcg_pop_rank, Some(365));
        assert_eq!(ddl.ocg_pop_rank, None);
        assert_eq!(ddl.tcg_deck_count, 1);

        let amazoness = merged
            .iter()
            .find(|e| e.konami_id == 57312333)
            .expect("OCG-only card preserved");
        assert_eq!(amazoness.tcg_pop_rank, None);
        assert_eq!(amazoness.ocg_pop_rank, Some(122));
        assert_eq!(amazoness.tcg_deck_count, 0);
    }

    #[test]
    fn ygo_card_misc_row_deserializes_prices_banlist_and_formats_defensively() {
        let payload = br#"{
            "data": [
                {
                    "id": 1001,
                    "name": "Primary TCGPlayer Card",
                    "banlist_info": { "ban_tcg": "Limited", "ban_ocg": "Semi-Limited" },
                    "card_prices": [{ "tcgplayer_price": "42.50", "cardmarket_price": "38.00" }],
                    "misc_info": [{ "views": 100, "viewsweek": 80, "formats": ["TCG", "OCG"] }]
                },
                {
                    "id": 1002,
                    "name": "Cardmarket Fallback Card",
                    "card_prices": [{ "tcgplayer_price": "0.00", "cardmarket_price": "19.75" }],
                    "misc_info": [{ "formats": ["tcg", "Master Duel"] }]
                },
                {
                    "id": 1003,
                    "name": "Invalid Prices Card",
                    "card_prices": [
                        { "tcgplayer_price": "NaN", "cardmarket_price": "inf" },
                        { "tcgplayer_price": "-5.0", "cardmarket_price": "0" },
                        { "tcgplayer_price": "not-a-number", "cardmarket_price": "" }
                    ],
                    "misc_info": [{ "formats": ["OCG", "Master Duel"] }]
                }
            ]
        }"#;

        let resp: YgoMiscResponse =
            serde_json::from_slice(payload).expect("deserialize enriched YgoMiscResponse");
        assert_eq!(resp.data.len(), 3);

        let r1 = &resp.data[0];
        assert_eq!(r1.effective_market_price(), Some(42.50));
        assert_eq!(
            r1.banlist_info.as_ref().and_then(|b| b.ban_tcg.as_deref()),
            Some("Limited")
        );
        assert_eq!(
            r1.banlist_info.as_ref().and_then(|b| b.ban_ocg.as_deref()),
            Some("Semi-Limited")
        );
        assert!(r1.misc_info[0].is_tcg_legal_or_unspecified());

        let r2 = &resp.data[1];
        assert_eq!(r2.effective_market_price(), Some(19.75));
        assert!(r2.misc_info[0].is_tcg_legal_or_unspecified());

        let r3 = &resp.data[2];
        assert_eq!(r3.effective_market_price(), None);
        assert!(!r3.misc_info[0].is_tcg_legal_or_unspecified());
    }

    #[test]
    fn dominance_blend_lets_top_tcg_only_outrank_mid_mdm_and_dual_format_outrank_single() {
        let cards = vec![
            make_card(1001, "Dual Format Staple", 9000),
            make_card(1002, "Top TCG Only Staple", 9000),
            make_card(1003, "Top MDM Only Staple", 9000),
            make_card(1004, "Mid Tier MDM Card", 9000),
        ];

        let mdm_entries = vec![(1001u32, 10u16), (1003u32, 10u16), (1004u32, 80u16)];
        let ym_entries = vec![
            CachedYmPopEntry {
                konami_id: 1001,
                tcg_pop_rank: Some(10),
                ..Default::default()
            },
            CachedYmPopEntry {
                konami_id: 1002,
                tcg_pop_rank: Some(10),
                ..Default::default()
            },
        ];

        let ranked = compute_synthetic_popularity_ranks(
            &cards,
            &mdm_entries,
            &ym_entries,
            &HashMap::new(),
            &[],
        );
        let rank_of = |id: u32| -> u16 {
            ranked
                .iter()
                .find(|&&(cid, _)| cid == id)
                .map(|&(_, r)| r)
                .expect("card must be ranked")
        };

        assert!(
            rank_of(1001) < rank_of(1002) && rank_of(1001) < rank_of(1003),
            "dual-format staple must outrank equivalent-rank single-format cards: {ranked:?}"
        );
        assert!(
            rank_of(1002) < rank_of(1004),
            "top TCG-only card must outrank mid-tier MDM card: {ranked:?}"
        );
    }

    #[test]
    fn ym_multistage_resolution_handles_aliases_card_images_minus_one_prerelease_and_collisions() {
        let cards = vec![
            make_card(81439173, "Alias Resolved Card", 8000),
            make_card(5405694, "Image Resolved Card", 8000),
            make_card(30000010, "Minus One Alt Art Card", 8000),
            make_card(101305099, "Pre-Release OCG Ace", PRERELEASE_DATE_DAYS),
            make_card(40000001, "Unranked Filler", 8000),
        ];

        let mut cdb_aliases = HashMap::new();
        cdb_aliases.insert(81439174u32, 81439173u32);

        let ygo_rows = vec![YgoCardMiscRow {
            id: Some(5405694),
            name: Some("Image Resolved Card".to_string()),
            card_images: vec![YgoImageEntry { id: 5405694 }, YgoImageEntry { id: 5405999 }],
            ..Default::default()
        }];

        // Multiple YM entries resolving to 81439173 (direct + alias) must merge min non-zero ranks & max deck/genesys.
        let ym_entries = vec![
            CachedYmPopEntry {
                konami_id: 81439173,
                tcg_pop_rank: Some(40),
                tcg_deck_count: 5,
                genesys_points: 2,
                ..Default::default()
            },
            CachedYmPopEntry {
                konami_id: 81439174, // resolves via cdb_aliases -> 81439173
                tcg_pop_rank: Some(5),
                ocg_pop_rank: Some(12),
                tcg_deck_count: 25,
                genesys_points: 10,
                ..Default::default()
            },
            CachedYmPopEntry {
                konami_id: 5405999, // resolves via card_images -> 5405694
                tcg_pop_rank: Some(20),
                ..Default::default()
            },
            CachedYmPopEntry {
                konami_id: 30000011, // resolves via raw_id - 1 -> 30000010
                tcg_pop_rank: Some(35),
                ..Default::default()
            },
            CachedYmPopEntry {
                konami_id: 77777777, // 8-digit passcode not yet migrated in corpus; falls back to lowercase name
                name: Some("pre-release ocg ace".to_string()),
                ocg_pop_rank: Some(3),
                ..Default::default()
            },
        ];

        let ranked =
            compute_synthetic_popularity_ranks(&cards, &[], &ym_entries, &cdb_aliases, &ygo_rows);
        let rank_of = |id: u32| -> u16 {
            ranked
                .iter()
                .find(|&&(cid, _)| cid == id)
                .map(|&(_, r)| r)
                .expect("card must be ranked")
        };

        assert_eq!(rank_of(81439173), 1, "merged best rank #5 + decks must win");
        assert!(rank_of(5405694) < rank_of(30000010));
        assert!(
            rank_of(101305099) < rank_of(40000001),
            "OCG-only pre-release card resolved by name must outrank unranked filler"
        );
    }

    #[test]
    fn price_signal_is_deterministically_gated_by_activity_recency_and_tcg_format() {
        // Corpus max non-prerelease release_date = 9000 -> recent_cutoff = 8270.
        let cards = vec![
            make_card(1, "Active Vintage Expensive", 1000),
            make_card(2, "Active Vintage Cheap", 1000),
            make_card(3, "Inactive Vintage Collector", 1000),
            make_card(4, "Inactive Vintage Baseline", 1000),
            make_card(5, "Recent Low-View Expensive", 8800),
            make_card(6, "Recent Low-View Cheap", 8800),
            make_card(7, "Active Non-TCG Import", 9000),
            make_card(8, "Active Non-TCG Baseline", 9000),
        ];

        let ygo_rows = vec![
            // Pair 1: vintage, viewsweek >= 50 -> price boost applies
            YgoCardMiscRow {
                id: Some(1),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: Some("90.00".to_string()),
                    cardmarket_price: None,
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 60,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(2),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: Some("0.20".to_string()),
                    cardmarket_price: None,
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 60,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            // Pair 2: vintage (1000 < 8270), viewsweek < 50 -> $500 collector price must NOT inflate it above slightly higher viewsweek baseline
            YgoCardMiscRow {
                id: Some(3),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: Some("500.00".to_string()),
                    cardmarket_price: None,
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 10,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(4),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: Some("0.10".to_string()),
                    cardmarket_price: None,
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 15,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            // Pair 3: recent (8800 >= 8270), viewsweek < 50 -> price boost still applies via recency gate
            YgoCardMiscRow {
                id: Some(5),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: None,
                    cardmarket_price: Some("65.00".to_string()),
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 10,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(6),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: Some("0.10".to_string()),
                    cardmarket_price: None,
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 10,
                    formats: vec!["TCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            // Pair 4: OCG-only non-TCG card must not get TCG market price boost
            YgoCardMiscRow {
                id: Some(7),
                card_prices: vec![YgoPriceEntry {
                    tcgplayer_price: None,
                    cardmarket_price: Some("80.00".to_string()),
                }],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 60,
                    formats: vec!["OCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(8),
                card_prices: vec![],
                misc_info: vec![YgoMiscEntry {
                    viewsweek: 61,
                    formats: vec!["OCG".to_string()],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];

        let ranked_a =
            compute_synthetic_popularity_ranks(&cards, &[], &[], &HashMap::new(), &ygo_rows);
        // Shift all corpus release dates by +2000 days: relative recency is identical, proving zero wall-clock dependence.
        let shifted_cards: Vec<CardData> = cards
            .iter()
            .map(|c| {
                let mut cloned = c.clone();
                cloned.release_date += 2000;
                cloned
            })
            .collect();
        let ranked_b = compute_synthetic_popularity_ranks(
            &shifted_cards,
            &[],
            &[],
            &HashMap::new(),
            &ygo_rows,
        );
        assert_eq!(
            ranked_a, ranked_b,
            "recency gating must be corpus-relative and deterministic"
        );

        let rank_of = |id: u32| -> u16 {
            ranked_a
                .iter()
                .find(|&&(cid, _)| cid == id)
                .map(|&(_, r)| r)
                .expect("card must be ranked")
        };

        assert!(
            rank_of(1) < rank_of(2),
            "active expensive card must beat active cheap card"
        );
        assert!(
            rank_of(4) < rank_of(3),
            "low-activity vintage collector card must not be inflated by price"
        );
        assert!(
            rank_of(5) < rank_of(6),
            "recent expensive card (cardmarket fallback) must beat recent cheap card"
        );
        assert!(
            rank_of(8) < rank_of(7),
            "OCG-only non-TCG format card must not receive TCG marketplace price boost"
        );
    }

    #[test]
    fn tcg_banlist_and_genesys_bonuses_apply_correctly_including_without_ygo_row() {
        let cards = vec![
            make_card(101, "Card A Limited", 8000),
            make_card(102, "Card B Semi-Limited", 8000),
            // Bracket Forbidden (103, "Card D...") between two zero-activity Unlimited cards
            // (104, "Card C..." and 106, "Card E...") so any positive OR negative Forbidden bonus
            // breaks the tie-breaker ordering and fails the test.
            make_card(103, "Card D Forbidden", 8000),
            make_card(104, "Card C Unlimited", 8000),
            make_card(105, "Card F Genesys Only No YGO Row", 8000),
            make_card(106, "Card E Unlimited", 8000),
        ];

        let ym_entries = vec![CachedYmPopEntry {
            konami_id: 105,
            genesys_points: 12, // 12 * 2_500 = 30_000 (> Limited's 25_000)
            ..Default::default()
        }];

        let ygo_rows = vec![
            YgoCardMiscRow {
                id: Some(101),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Limited".to_string()),
                    ban_ocg: None,
                }),
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(102),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Semi-Limited".to_string()),
                    ban_ocg: None,
                }),
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(103),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Forbidden".to_string()),
                    ban_ocg: None,
                }),
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(104),
                banlist_info: None,
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(106),
                banlist_info: None,
                ..Default::default()
            },
        ];

        let ranked = compute_synthetic_popularity_ranks(
            &cards,
            &[],
            &ym_entries,
            &HashMap::new(),
            &ygo_rows,
        );
        let ordered_ids: Vec<u32> = ranked.iter().map(|&(id, _)| id).collect();
        // 105 (30_000) > 101 (25_000) > 102 (10_000) > 104 (0, "Card C...") > 103 (0, "Card D...") > 106 (0, "Card E...")
        assert_eq!(ordered_ids, vec![105, 101, 102, 104, 103, 106]);
    }

    #[test]
    fn dense_ranks_and_all_card_meta_flags_roundtrip_through_ypop_v1_m2a_sidecar() {
        let mut c1 = make_card(11111111, "Limited Staple Modern", 9000);
        c1.set_psct_cohort(PsctCohort::ModernPsct);
        let mut c2 = make_card(22222222, "Forbidden Legacy Card", 1000);
        c2.set_psct_cohort(PsctCohort::LegacyPrePsct);
        let mut c3 = make_card(33333333, "Semi-Limited Early PSCT", 4500);
        c3.set_psct_cohort(PsctCohort::EarlyPsct);

        let cards = vec![c1, c2, c3];
        let ygo_rows = vec![
            YgoCardMiscRow {
                id: Some(11111111),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Limited".to_string()),
                    ban_ocg: Some("Semi-Limited".to_string()),
                }),
                misc_info: vec![YgoMiscEntry {
                    staple: Some("Yes".to_string()),
                    viewsweek: 500,
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(22222222),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Forbidden".to_string()),
                    ban_ocg: Some("Forbidden".to_string()),
                }),
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(33333333),
                banlist_info: Some(YgoBanlistInfo {
                    ban_tcg: Some("Semi-Limited".to_string()),
                    ban_ocg: None,
                }),
                ..Default::default()
            },
        ];

        let ranked = compute_synthetic_popularity_ranks_with_flags(
            &cards,
            &[],
            &[],
            &[],
            &HashMap::new(),
            &ygo_rows,
        );
        assert_eq!(ranked.len(), 3);
        let mut seen_ranks: Vec<u16> = ranked.iter().map(|&(_, r, _)| r).collect();
        seen_ranks.sort_unstable();
        assert_eq!(seen_ranks, vec![1, 2, 3]);

        let bytes = encode_popularity_sidecar_with_flags(&ranked);
        assert_eq!(
            bytes.len(),
            8 + 3 * 8,
            "YPOP v1 + M2-B must be 8 + 8*N bytes"
        );

        let decoded =
            decode_popularity_sidecar_with_flags(&bytes).expect("decode YPOP v1 + M2-B sidecar");
        let by_id: HashMap<u32, (u16, CardMetaFlags)> = decoded
            .into_iter()
            .map(|(id, rank, f)| (id, (rank, CardMetaFlags(f))))
            .collect();

        let (_, f1) = by_id[&11111111];
        assert_eq!(f1.tcg_ban(), BanlistStatus::Limited);
        assert_eq!(f1.ocg_ban(), BanlistStatus::SemiLimited);
        assert!(f1.is_staple());
        assert_eq!(f1.psct_cohort(), PsctCohort::ModernPsct);

        let (_, f2) = by_id[&22222222];
        assert_eq!(f2.tcg_ban(), BanlistStatus::Forbidden);
        assert_eq!(f2.ocg_ban(), BanlistStatus::Forbidden);
        assert!(!f2.is_staple());
        assert_eq!(f2.psct_cohort(), PsctCohort::LegacyPrePsct);

        let (_, f3) = by_id[&33333333];
        assert_eq!(f3.tcg_ban(), BanlistStatus::SemiLimited);
        assert_eq!(f3.ocg_ban(), BanlistStatus::Unlimited);
        assert!(!f3.is_staple());
        assert_eq!(f3.psct_cohort(), PsctCohort::EarlyPsct);
    }

    #[test]
    fn offline_fallback_preserves_existing_sidecar_and_handles_empty_corpus_gracefully() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ygo_pop_offline_fallback_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        let sidecar_path = tmp_dir.join("popularity.bin");
        let seeded = vec![(14558127u32, 1u16, 0x15u16), (23434538u32, 2u16, 0x03u16)];
        let seeded_bytes = encode_popularity_sidecar_with_flags(&seeded);
        fs::write(&sidecar_path, &seeded_bytes).expect("seed popularity.bin");

        let cards = vec![make_card(14558127, "Ash Blossom & Joyous Spring", 8000)];
        let count = sync_popularity_sidecar_with_corpus(
            &cards,
            &HashMap::new(),
            &tmp_dir,
            &tmp_dir.join("missing-mdm.json"),
            &tmp_dir.join("missing-mdm-meta.json"),
            &tmp_dir.join("missing-ym.json"),
            &tmp_dir.join("missing-ygo.json"),
            false,
        )
        .expect("offline sync with all caches missing must succeed");
        assert_eq!(count, 2);
        assert_eq!(
            fs::read(&sidecar_path).expect("read preserved bytes"),
            seeded_bytes,
            "existing popularity.bin must remain byte-for-byte untouched"
        );
        let _ = fs::remove_dir_all(&tmp_dir);

        // Empty corpus graceful fallback: MDM-only and MDM + YuGiOhMeta
        let mdm_only = compute_synthetic_popularity_ranks_with_flags(
            &[],
            &[(200, 2), (100, 1)],
            &[],
            &[],
            &HashMap::new(),
            &[],
        );
        assert_eq!(mdm_only, vec![(200, 2, 0), (100, 1, 0)]);

        let combined = compute_synthetic_popularity_ranks_with_flags(
            &[],
            &[(100, 10)],
            &[],
            &[
                CachedYmPopEntry {
                    konami_id: 100,
                    tcg_pop_rank: Some(10),
                    ..Default::default()
                },
                CachedYmPopEntry {
                    konami_id: 200,
                    tcg_pop_rank: Some(10),
                    ..Default::default()
                },
            ],
            &HashMap::new(),
            &[],
        );
        assert_eq!(combined, vec![(100, 1, 0), (200, 2, 0)]);
    }

    #[test]
    fn empty_corpus_fallback_excludes_zero_signal_ym_entries() {
        let ym_entries = vec![
            // Zero-signal: no ranks, no genesys points
            CachedYmPopEntry {
                konami_id: 901,
                name: Some("Zero Signal Card".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: Some(0),
                tcg_deck_count: 0,
                genesys_points: 0,
            },
            // Zero-score: deck count alone without tcg_pop_rank produces 0.0 score
            CachedYmPopEntry {
                konami_id: 902,
                name: Some("Deck Count Only No Rank".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: None,
                tcg_deck_count: 15,
                genesys_points: 0,
            },
            // Positive signal via Genesys points only
            CachedYmPopEntry {
                konami_id: 903,
                genesys_points: 5,
                ..Default::default()
            },
            // Positive signal via OCG rank only
            CachedYmPopEntry {
                konami_id: 904,
                ocg_pop_rank: Some(2),
                ..Default::default()
            },
        ];

        let ranked = compute_synthetic_popularity_ranks_with_flags(
            &[],
            &[(905, 1), (906, 0)], // 906 has zero MDM rank -> excluded
            &[],
            &ym_entries,
            &HashMap::new(),
            &[],
        );
        let ranked_ids: Vec<u32> = ranked.iter().map(|&(id, _, _)| id).collect();
        assert_eq!(
            ranked_ids,
            vec![905, 904, 903],
            "zero-score YM rows (901, 902) and zero-rank MDM rows (906) must be excluded"
        );
        let ranks: Vec<u16> = ranked.iter().map(|&(_, r, _)| r).collect();
        assert_eq!(ranks, vec![1, 2, 3]);
    }

    #[test]
    fn ym_cache_preserves_stale_file_on_partial_failure_and_persists_only_complete_snapshots() {
        let tmp_dir =
            std::env::temp_dir().join(format!("ygo_ym_partial_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        // 1) Partial failure when no cache exists on disk (including HTTP 200 empty `[]` on the
        //    other feed): returns fresh entries in memory, but does NOT create an incomplete cache.
        let missing_cache = tmp_dir.join("no-prior-ym-cache.json");
        let fresh_tcg_only = br#"[{"konamiID": 1001, "name": "TCG Fresh Only", "tcgPopRank": 3}]"#;
        let in_mem_only =
            resolve_ym_pop_entries(&missing_cache, Some(fresh_tcg_only), None).expect("resolve");
        assert_eq!(in_mem_only.len(), 1);
        assert_eq!(in_mem_only[0].konami_id, 1001);
        assert_eq!(in_mem_only[0].tcg_pop_rank, Some(3));
        assert!(
            !missing_cache.exists(),
            "partial failure must not create an incomplete cache file that suppresses retries for 24h"
        );

        let empty_ocg_only =
            resolve_ym_pop_entries(&missing_cache, Some(fresh_tcg_only), Some(b"[]"))
                .expect("resolve with empty OCG array");
        assert_eq!(empty_ocg_only.len(), 1);
        assert!(
            !missing_cache.exists(),
            "HTTP 200 empty array on OCG feed must not create an incomplete cache file"
        );

        let fresh_ocg_only = br#"[{"konamiID": 1002, "name": "OCG Fresh Only", "ocgPopRank": 4}]"#;
        let empty_tcg_only =
            resolve_ym_pop_entries(&missing_cache, Some(b"[]"), Some(fresh_ocg_only))
                .expect("resolve with empty TCG array");
        assert_eq!(empty_tcg_only.len(), 1);
        assert!(
            !missing_cache.exists(),
            "HTTP 200 empty array on TCG feed must not create an incomplete cache file"
        );

        // 2) Partial failure when a complete stale TCG+OCG cache exists on disk:
        //    must preserve on-disk bytes & mtime untouched while overlaying fresh metrics over
        //    stale ones (never letting obsolete better stale ranks/deck counts/genesys shadow fresh).
        let stale_cache = tmp_dir.join("stale-ym-cache.json");
        let stale_snapshot = vec![
            CachedYmPopEntry {
                konami_id: 2001,
                name: Some("Dual Card".to_string()),
                tcg_pop_rank: Some(5),
                ocg_pop_rank: Some(3),
                tcg_deck_count: 10,
                genesys_points: 50,
            },
            CachedYmPopEntry {
                konami_id: 2002,
                name: Some("OCG Only Card".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: Some(2),
                tcg_deck_count: 0,
                genesys_points: 0,
            },
            CachedYmPopEntry {
                konami_id: 2005,
                name: Some("TCG Only Card".to_string()),
                tcg_pop_rank: Some(7),
                ocg_pop_rank: None,
                tcg_deck_count: 8,
                genesys_points: 0,
            },
            CachedYmPopEntry {
                konami_id: 2006,
                name: Some("Dual Dropped Card".to_string()),
                tcg_pop_rank: Some(9),
                ocg_pop_rank: Some(6),
                tcg_deck_count: 4,
                genesys_points: 20,
            },
            CachedYmPopEntry {
                konami_id: 2007,
                name: Some("TCG Only Genesys Card".to_string()),
                tcg_pop_rank: Some(11),
                ocg_pop_rank: None,
                tcg_deck_count: 5,
                genesys_points: 35,
            },
            CachedYmPopEntry {
                konami_id: 2008,
                name: Some("OCG Only Genesys+Deck Card".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: Some(8),
                tcg_deck_count: 3,
                genesys_points: 25,
            },
            CachedYmPopEntry {
                konami_id: 2009,
                name: Some("OCG Only Deck Ghost Card".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: Some(12),
                tcg_deck_count: 4,
                genesys_points: 0,
            },
        ];
        let stale_bytes = serde_json::to_vec(&stale_snapshot).expect("serialize stale snapshot");
        fs::write(&stale_cache, &stale_bytes).expect("write stale cache");
        let stale_mtime = fs::metadata(&stale_cache)
            .expect("read stale metadata")
            .modified()
            .expect("read stale mtime");

        // 2a) TCG succeeds, OCG fails (invalid JSON):
        //     - Dual card 2001 worsens TCG rank (5 -> 40), shrinks deck count (10 -> 2), lowers genesys (50 -> 15),
        //       while preserving stale OCG rank (3).
        //     - TCG-only card 2005 dropped from fresh TCG -> removed completely.
        //     - Dual card 2006 dropped from fresh TCG -> stale TCG rank/deck count cleared, stale OCG rank (6) preserved.
        //     - Stale OCG-only card 2002 preserved.
        //     - New TCG card 2003 added.
        let partial_tcg = br#"[
            {"konamiID": 2001, "name": "Dual Card", "tcgPopRank": 40, "deckTypesTCG": ["a", "b"], "genesysPoints": 15},
            {"konamiID": 2003, "name": "New TCG Card", "tcgPopRank": 1}
        ]"#;
        let invalid_ocg = b"{not-valid-json";
        let merged_tcg_partial =
            resolve_ym_pop_entries(&stale_cache, Some(partial_tcg), Some(invalid_ocg))
                .expect("partial TCG resolve");

        assert_eq!(
            fs::read(&stale_cache).expect("re-read stale cache"),
            stale_bytes,
            "partial TCG failure must not overwrite complete stale cache on disk"
        );
        assert_eq!(
            fs::metadata(&stale_cache)
                .expect("re-read stale metadata")
                .modified()
                .expect("re-read stale mtime"),
            stale_mtime,
            "partial TCG failure must not bump mtime of stale cache"
        );

        let by_id_tcg: HashMap<u32, CachedYmPopEntry> = merged_tcg_partial
            .into_iter()
            .map(|e| (e.konami_id, e))
            .collect();
        assert_eq!(by_id_tcg.len(), 6);
        assert!(
            !by_id_tcg.contains_key(&2005),
            "dropped TCG-only card must not retain stale TCG rank"
        );
        assert!(
            !by_id_tcg.contains_key(&2007),
            "dropped TCG-only card with genesys_points > 0 must be evicted when TCG refreshes"
        );
        assert_eq!(by_id_tcg[&2001].tcg_pop_rank, Some(40));
        assert_eq!(by_id_tcg[&2001].ocg_pop_rank, Some(3));
        assert_eq!(by_id_tcg[&2001].tcg_deck_count, 2);
        assert_eq!(by_id_tcg[&2001].genesys_points, 15);
        assert_eq!(by_id_tcg[&2002].ocg_pop_rank, Some(2));
        assert_eq!(by_id_tcg[&2003].tcg_pop_rank, Some(1));
        assert_eq!(by_id_tcg[&2006].tcg_pop_rank, None);
        assert_eq!(by_id_tcg[&2006].tcg_deck_count, 0);
        assert_eq!(by_id_tcg[&2006].ocg_pop_rank, Some(6));
        assert_eq!(by_id_tcg[&2006].genesys_points, 20);
        assert_eq!(by_id_tcg[&2008].tcg_pop_rank, None);
        assert_eq!(by_id_tcg[&2008].tcg_deck_count, 0);
        assert_eq!(by_id_tcg[&2008].ocg_pop_rank, Some(8));
        assert_eq!(by_id_tcg[&2009].tcg_pop_rank, None);
        assert_eq!(by_id_tcg[&2009].tcg_deck_count, 0);
        assert_eq!(by_id_tcg[&2009].ocg_pop_rank, Some(12));

        // 2b) OCG succeeds, TCG fails (empty JSON array `[]`):
        //     - Existing stale cache must remain byte-for-byte & mtime untouched.
        //     - Dual card 2001 worsens OCG rank (3 -> 35) and drops genesys to 0 (50 -> 0),
        //       while preserving stale TCG rank (5) and deck count (10).
        //     - OCG-only card 2002 dropped from fresh OCG -> removed completely.
        //     - Dual card 2006 dropped from fresh OCG -> stale OCG rank cleared, stale TCG rank (9) & deck count (4) preserved.
        //     - Stale TCG-only card 2005 preserved.
        //     - New OCG card 2004 added.
        let partial_ocg = br#"[
            {"konamiID": 2001, "name": "Dual Card", "ocgPopRank": 35, "genesysPoints": 0},
            {"konamiID": 2004, "name": "Fresh OCG Card", "ocgPopRank": 1}
        ]"#;
        let merged_ocg_partial =
            resolve_ym_pop_entries(&stale_cache, Some(b"[]"), Some(partial_ocg))
                .expect("partial OCG resolve with empty TCG array");

        assert_eq!(
            fs::read(&stale_cache).expect("re-read stale cache after empty TCG"),
            stale_bytes,
            "HTTP 200 empty TCG array must not overwrite complete stale cache on disk"
        );
        assert_eq!(
            fs::metadata(&stale_cache)
                .expect("re-read stale metadata after empty TCG")
                .modified()
                .expect("re-read stale mtime after empty TCG"),
            stale_mtime,
            "HTTP 200 empty TCG array must not bump mtime of stale cache"
        );

        let by_id_ocg: HashMap<u32, CachedYmPopEntry> = merged_ocg_partial
            .into_iter()
            .map(|e| (e.konami_id, e))
            .collect();
        assert_eq!(by_id_ocg.len(), 5);
        assert!(
            !by_id_ocg.contains_key(&2002),
            "dropped OCG-only card must not retain stale OCG rank"
        );
        assert!(
            !by_id_ocg.contains_key(&2008),
            "dropped OCG-only card with genesys_points/tcg_deck_count > 0 must be evicted when OCG refreshes"
        );
        assert!(
            !by_id_ocg.contains_key(&2009),
            "dropped OCG-only card with tcg_deck_count > 0 must be evicted when OCG refreshes"
        );
        assert_eq!(by_id_ocg[&2001].tcg_pop_rank, Some(5));
        assert_eq!(by_id_ocg[&2001].tcg_deck_count, 10);
        assert_eq!(by_id_ocg[&2001].ocg_pop_rank, Some(35));
        assert_eq!(by_id_ocg[&2001].genesys_points, 0);
        assert_eq!(by_id_ocg[&2004].ocg_pop_rank, Some(1));
        assert_eq!(by_id_ocg[&2005].tcg_pop_rank, Some(7));
        assert_eq!(by_id_ocg[&2005].tcg_deck_count, 8);
        assert_eq!(by_id_ocg[&2006].tcg_pop_rank, Some(9));
        assert_eq!(by_id_ocg[&2006].tcg_deck_count, 4);
        assert_eq!(by_id_ocg[&2006].ocg_pop_rank, None);
        assert_eq!(by_id_ocg[&2006].genesys_points, 20);
        assert_eq!(by_id_ocg[&2007].tcg_pop_rank, Some(11));
        assert_eq!(by_id_ocg[&2007].tcg_deck_count, 5);
        assert_eq!(by_id_ocg[&2007].ocg_pop_rank, None);
        assert_eq!(by_id_ocg[&2007].genesys_points, 35);

        // 2c) TCG succeeds with valid rows, OCG returns `[]` (or payload with zero valid entries):
        //     must also keep stale cache untouched on disk.
        let zero_valid_ocg = br#"[{"konamiID": 9999, "name": "No Signal Row"}]"#;
        let _ = resolve_ym_pop_entries(&stale_cache, Some(partial_tcg), Some(b"[]"))
            .expect("empty OCG array partial resolve");
        let _ = resolve_ym_pop_entries(&stale_cache, Some(partial_tcg), Some(zero_valid_ocg))
            .expect("zero-valid OCG partial resolve");
        assert_eq!(
            fs::read(&stale_cache).expect("re-read stale cache after empty/zero-valid OCG"),
            stale_bytes
        );
        assert_eq!(
            fs::metadata(&stale_cache)
                .expect("re-read stale metadata after empty/zero-valid OCG")
                .modified()
                .expect("re-read stale mtime after empty/zero-valid OCG"),
            stale_mtime
        );

        // 3) Both feeds fail (invalid JSON + None, or both `[]`): stale cache stays untouched and is returned from disk
        let fallback_both_failed = resolve_ym_pop_entries(&stale_cache, Some(b"not json"), None)
            .expect("fallback resolve");
        assert_eq!(fallback_both_failed, stale_snapshot);
        let fallback_both_empty = resolve_ym_pop_entries(&stale_cache, Some(b"[]"), Some(b"[]"))
            .expect("fallback both empty resolve");
        assert_eq!(fallback_both_empty, stale_snapshot);
        assert_eq!(
            fs::read(&stale_cache).expect("re-read stale cache"),
            stale_bytes
        );

        // 4) Both feeds succeed and parse into non-empty valid lists: cache file IS updated on disk
        let valid_ocg = br#"[{"konamiID": 2004, "name": "Fresh OCG Card", "ocgPopRank": 1}]"#;
        let complete = resolve_ym_pop_entries(&stale_cache, Some(partial_tcg), Some(valid_ocg))
            .expect("complete resolve");
        assert_eq!(complete.len(), 3);
        let persisted = parse_ym_pop_cache_json(
            &fs::read(&stale_cache).expect("read persisted complete cache"),
        )
        .expect("parse persisted cache");
        assert_eq!(persisted, complete);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn ym_partial_overlay_handles_id_and_name_only_collisions_without_clobbering_or_leaking() {
        // 1) Fresh-onto-fresh clobbering:
        //    Stale has (1001, "Card A") with stale OCG rank 7 and stale genesys 50.
        //    Fresh TCG has BOTH an ID-only entry (1001, rank 2, decks 12, genesys 20)
        //    and a name-only entry ("Card A", rank 15, decks 3, genesys 5).
        //    Both fresh entries must combine via min non-zero rank / max deck count & genesys
        //    rather than the second fresh entry clobbering the first.
        let stale_linked = vec![CachedYmPopEntry {
            konami_id: 1001,
            name: Some("Card A".to_string()),
            tcg_pop_rank: Some(10),
            ocg_pop_rank: Some(7),
            tcg_deck_count: 6,
            genesys_points: 50,
        }];
        let fresh_id_better = vec![
            CachedYmPopEntry {
                konami_id: 1001,
                name: None,
                tcg_pop_rank: Some(2),
                ocg_pop_rank: None,
                tcg_deck_count: 12,
                genesys_points: 20,
            },
            CachedYmPopEntry {
                konami_id: 0,
                name: Some("card a".to_string()),
                tcg_pop_rank: Some(15),
                ocg_pop_rank: None,
                tcg_deck_count: 3,
                genesys_points: 5,
            },
        ];
        let merged_id_better = overlay_fresh_ym_feed_onto_stale(
            stale_linked.clone(),
            fresh_id_better,
            YmFeedKind::Tcg,
        );
        assert_eq!(merged_id_better.len(), 1);
        assert_eq!(merged_id_better[0].konami_id, 1001);
        assert_eq!(merged_id_better[0].name.as_deref(), Some("Card A"));
        assert_eq!(merged_id_better[0].tcg_pop_rank, Some(2));
        assert_eq!(merged_id_better[0].ocg_pop_rank, Some(7));
        assert_eq!(merged_id_better[0].tcg_deck_count, 12);
        assert_eq!(merged_id_better[0].genesys_points, 20);

        // Symmetric check: when the name-only fresh entry carries the better fresh metrics,
        // combining must still take min non-zero rank and max deck count / genesys while
        // overriding stale genesys (50 -> 30).
        let fresh_name_better = vec![
            CachedYmPopEntry {
                konami_id: 1001,
                name: None,
                tcg_pop_rank: Some(15),
                ocg_pop_rank: None,
                tcg_deck_count: 3,
                genesys_points: 5,
            },
            CachedYmPopEntry {
                konami_id: 0,
                name: Some("Card A".to_string()),
                tcg_pop_rank: Some(1),
                ocg_pop_rank: None,
                tcg_deck_count: 20,
                genesys_points: 30,
            },
        ];
        let merged_name_better =
            overlay_fresh_ym_feed_onto_stale(stale_linked, fresh_name_better, YmFeedKind::Tcg);
        assert_eq!(merged_name_better.len(), 1);
        assert_eq!(merged_name_better[0].konami_id, 1001);
        assert_eq!(merged_name_better[0].tcg_pop_rank, Some(1));
        assert_eq!(merged_name_better[0].ocg_pop_rank, Some(7));
        assert_eq!(merged_name_better[0].tcg_deck_count, 20);
        assert_eq!(merged_name_better[0].genesys_points, 30);

        // 2) Unlinked stale duplicate leak:
        //    Stale has BOTH an ID-only entry (1001, ocg_pop_rank: 9) AND a name-only entry
        //    ("Card A", ocg_pop_rank: 2). Fresh TCG carries both (1001, "Card A", tcg_pop_rank: 3).
        //    The stale name-only entry must be removed from `by_lower_name` and merged into 1001
        //    so `ocg_pop_rank: Some(2)` is preserved and no duplicate name-only entry leaks.
        let stale_unlinked_tcg_refresh = vec![
            CachedYmPopEntry {
                konami_id: 1001,
                name: None,
                tcg_pop_rank: None,
                ocg_pop_rank: Some(9),
                tcg_deck_count: 0,
                genesys_points: 10,
            },
            CachedYmPopEntry {
                konami_id: 0,
                name: Some("Card A".to_string()),
                tcg_pop_rank: None,
                ocg_pop_rank: Some(2),
                tcg_deck_count: 0,
                genesys_points: 30,
            },
        ];
        let fresh_both_tcg = vec![CachedYmPopEntry {
            konami_id: 1001,
            name: Some("Card A".to_string()),
            tcg_pop_rank: Some(3),
            ocg_pop_rank: None,
            tcg_deck_count: 4,
            genesys_points: 15,
        }];
        let merged_unlinked_tcg = overlay_fresh_ym_feed_onto_stale(
            stale_unlinked_tcg_refresh,
            fresh_both_tcg,
            YmFeedKind::Tcg,
        );
        assert_eq!(
            merged_unlinked_tcg.len(),
            1,
            "stale name-only entry must be unified into 1001 without leaking a duplicate"
        );
        assert_eq!(merged_unlinked_tcg[0].konami_id, 1001);
        assert_eq!(merged_unlinked_tcg[0].name.as_deref(), Some("Card A"));
        assert_eq!(merged_unlinked_tcg[0].tcg_pop_rank, Some(3));
        assert_eq!(merged_unlinked_tcg[0].ocg_pop_rank, Some(2));
        assert_eq!(merged_unlinked_tcg[0].tcg_deck_count, 4);
        assert_eq!(merged_unlinked_tcg[0].genesys_points, 15);

        // Same unlinked stale unification under OCG refresh:
        // stale ID-only (2001, tcg: 9, decks: 2) + stale name-only ("Card B", tcg: 2, decks: 8)
        // unified by fresh OCG (2001, "Card B", ocg: 4, genesys: 0).
        let stale_unlinked_ocg_refresh = vec![
            CachedYmPopEntry {
                konami_id: 2001,
                name: None,
                tcg_pop_rank: Some(9),
                ocg_pop_rank: None,
                tcg_deck_count: 2,
                genesys_points: 40,
            },
            CachedYmPopEntry {
                konami_id: 0,
                name: Some("Card B".to_string()),
                tcg_pop_rank: Some(2),
                ocg_pop_rank: None,
                tcg_deck_count: 8,
                genesys_points: 10,
            },
        ];
        let fresh_both_ocg = vec![CachedYmPopEntry {
            konami_id: 2001,
            name: Some("Card B".to_string()),
            tcg_pop_rank: None,
            ocg_pop_rank: Some(4),
            tcg_deck_count: 0,
            genesys_points: 0,
        }];
        let merged_unlinked_ocg = overlay_fresh_ym_feed_onto_stale(
            stale_unlinked_ocg_refresh,
            fresh_both_ocg,
            YmFeedKind::Ocg,
        );
        assert_eq!(merged_unlinked_ocg.len(), 1);
        assert_eq!(merged_unlinked_ocg[0].konami_id, 2001);
        assert_eq!(merged_unlinked_ocg[0].name.as_deref(), Some("Card B"));
        assert_eq!(merged_unlinked_ocg[0].tcg_pop_rank, Some(2));
        assert_eq!(merged_unlinked_ocg[0].tcg_deck_count, 8);
        assert_eq!(merged_unlinked_ocg[0].ocg_pop_rank, Some(4));
        assert_eq!(merged_unlinked_ocg[0].genesys_points, 0);
    }

    #[test]
    fn mdm_meta_pages_merge_stub_rows_prebanned_unobtainable_and_alt_art_cleanly() {
        // Page 1: real rows + stub rows in both orders (stub before real AND stub after real)
        let page1 = br#"[
            {
                "konamiID": "23434538",
                "name": "Maxx \"C\"",
                "rarity": "UR",
                "banStatus": "Limited 1",
                "release": "2022-01-19T06:00:00.000Z"
            },
            {
                "konamiID": "23434538",
                "name": "Maxx \"C\"",
                "banStatus": null
            },
            {
                "konamiID": "14558127",
                "name": "Ash Blossom & Joyous Spring",
                "banStatus": null
            },
            {
                "konamiID": "14558127",
                "name": "Ash Blossom & Joyous Spring",
                "rarity": "UR",
                "release": "2022-01-19T06:00:00.000Z"
            },
            {
                "konamiID": "91869203",
                "name": "Amazoness Archer",
                "banStatus": "Forbidden"
            },
            {
                "konamiID": "55144522",
                "name": "Pot of Greed",
                "rarity": "UR",
                "banStatus": "Forbidden",
                "release": "2022-01-19T06:01:00.000Z"
            }
        ]"#;

        // Page 2: alt-art partial row + lower-tier duplicate that must not downgrade UR + unreleased stub
        let page2 = br#"[
            {
                "konamiID": "23434538",
                "name": "Maxx \"C\"",
                "rarity": "R",
                "banStatus": "Limited 2"
            },
            {
                "konamiID": "94145021",
                "name": "Droll & Lock Bird",
                "rarity": "SR",
                "banStatus": "Limited 2",
                "release": "2022-01-19T06:00:00.000Z"
            },
            {
                "konamiID": "94145022",
                "name": "Droll & Lock Bird",
                "banStatus": "Limited 2"
            },
            {
                "konamiID": "18144506",
                "name": "Harpie's Feather Duster",
                "banStatus": "Limited 1"
            },
            {
                "konamiID": "18144507",
                "name": "Harpie's Feather Duster",
                "rarity": "UR",
                "banStatus": "Limited 1",
                "release": "2022-01-19T06:00:00.000Z"
            },
            {
                "konamiID": "77777777",
                "name": "Unreleased OCG Only Card",
                "banStatus": null
            }
        ]"#;

        let merged = parse_and_merge_mdm_meta_pages(&[page1.as_slice(), page2.as_slice()]);
        let serialized = serde_json::to_vec(&merged).expect("serialize mdm meta cache");
        let roundtripped = parse_mdm_meta_cache_json(&serialized).expect("parse mdm meta cache");
        assert_eq!(roundtripped, merged);

        let by_id: HashMap<u32, CachedMdmMetaEntry> =
            merged.iter().map(|e| (e.konami_id, e.clone())).collect();
        assert!(
            !by_id.contains_key(&77777777),
            "unreleased empty stub rows must be omitted from slim cache"
        );

        let maxx = &by_id[&23434538];
        assert!(maxx.md_available);
        assert_eq!(
            BanlistStatus::from_bits(maxx.md_ban),
            BanlistStatus::Limited
        );
        assert_eq!(
            MasterDuelRarity::from_bits(maxx.md_rarity),
            MasterDuelRarity::UltraRare
        );

        let ash = &by_id[&14558127];
        assert!(ash.md_available);
        assert_eq!(
            BanlistStatus::from_bits(ash.md_ban),
            BanlistStatus::Unlimited
        );
        assert_eq!(
            MasterDuelRarity::from_bits(ash.md_rarity),
            MasterDuelRarity::UltraRare
        );

        // Pre-banned unobtainable (Amazoness Archer) vs craftable forbidden (Pot of Greed)
        let archer = &by_id[&91869203];
        assert!(!archer.md_available);
        assert_eq!(
            BanlistStatus::from_bits(archer.md_ban),
            BanlistStatus::Forbidden
        );
        assert_eq!(
            MasterDuelRarity::from_bits(archer.md_rarity),
            MasterDuelRarity::None
        );

        let pot = &by_id[&55144522];
        assert!(pot.md_available);
        assert_eq!(
            BanlistStatus::from_bits(pot.md_ban),
            BanlistStatus::Forbidden
        );
        assert_eq!(
            MasterDuelRarity::from_bits(pot.md_rarity),
            MasterDuelRarity::UltraRare
        );

        // Now verify full corpus resolution including alt-art propagation & YGOPRODeck fallback
        let mut droll_alt = make_card(94145022, "Droll & Lock Bird", 8500);
        droll_alt.alias = 94145021;
        let cards = vec![
            make_card(91869203, "Amazoness Archer", 1000),
            make_card(55144522, "Pot of Greed", 1000),
            make_card(94145021, "Droll & Lock Bird", 5000),
            droll_alt,
            make_card(18144506, "Harpie's Feather Duster", 1000),
            make_card(88888888, "YGOPRODeck Fallback Only Card", 9000),
            make_card(77777777, "Unreleased OCG Only Card", 9500),
        ];

        // YGOPRODeck has stale SR for Amazoness Archer (must NOT override MDM's md_available=false)
        // and fallback Rare + "Master Duel" format for 88888888 (missed by MDM).
        let ygo_rows = vec![
            YgoCardMiscRow {
                id: Some(91869203),
                misc_info: vec![YgoMiscEntry {
                    formats: vec!["TCG".to_string(), "Master Duel".to_string()],
                    md_rarity: Some("Super Rare".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(88888888),
                misc_info: vec![YgoMiscEntry {
                    formats: vec!["TCG".to_string(), "Master Duel".to_string()],
                    md_rarity: Some("Rare".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            YgoCardMiscRow {
                id: Some(77777777),
                misc_info: vec![YgoMiscEntry {
                    formats: vec!["OCG".to_string()],
                    md_rarity: None,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];

        let ranked = compute_synthetic_popularity_ranks_with_flags(
            &cards,
            &[],
            &merged,
            &[],
            &HashMap::new(),
            &ygo_rows,
        );
        let flags_by_id: HashMap<u32, CardMetaFlags> = ranked
            .into_iter()
            .map(|(id, _, f)| (id, CardMetaFlags(f)))
            .collect();

        // Amazoness Archer stays pre-banned unavailable (MDM authoritative over YGOPRODeck)
        let f_archer = flags_by_id[&91869203];
        assert!(!f_archer.is_md_available());
        assert_eq!(f_archer.md_ban(), BanlistStatus::Forbidden);
        assert_eq!(f_archer.md_rarity(), MasterDuelRarity::None);

        // Pot of Greed is craftable Forbidden UR
        let f_pot = flags_by_id[&55144522];
        assert!(f_pot.is_md_available());
        assert_eq!(f_pot.md_ban(), BanlistStatus::Forbidden);
        assert_eq!(f_pot.md_rarity(), MasterDuelRarity::UltraRare);

        // Droll alt-art 94145022 inherits availability & SR from canonical 94145021
        let f_droll_alt = flags_by_id[&94145022];
        assert!(f_droll_alt.is_md_available());
        assert_eq!(f_droll_alt.md_ban(), BanlistStatus::SemiLimited);
        assert_eq!(f_droll_alt.md_rarity(), MasterDuelRarity::SuperRare);

        // Harpie's Feather Duster 18144506 inherits UR & availability from MDM alt-art 18144507 (raw_id - 1)
        let f_hfd = flags_by_id[&18144506];
        assert!(f_hfd.is_md_available());
        assert_eq!(f_hfd.md_ban(), BanlistStatus::Limited);
        assert_eq!(f_hfd.md_rarity(), MasterDuelRarity::UltraRare);

        // YGOPRODeck fallback populates cards missed by MDM
        let f_fallback = flags_by_id[&88888888];
        assert!(f_fallback.is_md_available());
        assert_eq!(f_fallback.md_ban(), BanlistStatus::Unlimited);
        assert_eq!(f_fallback.md_rarity(), MasterDuelRarity::Rare);

        // OCG-only unreleased card stays Not in MD
        let f_unreleased = flags_by_id[&77777777];
        assert!(!f_unreleased.is_md_available());
        assert_eq!(f_unreleased.md_ban(), BanlistStatus::Unlimited);
        assert_eq!(f_unreleased.md_rarity(), MasterDuelRarity::None);
    }
}
