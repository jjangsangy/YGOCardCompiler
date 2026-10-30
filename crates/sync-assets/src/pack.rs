use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use ygo_psct_core::types::{ArtPointer, Attribute, CardData, CardType};

/// Maximum size of a single `art-{n}.pack` file (64 MB) to stay safely under GitHub Pages' 100 MB limit.
pub const MAX_PACK_CHUNK_BYTES: u32 = 64 * 1024 * 1024;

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
    feed(&card.level.to_le_bytes());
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
