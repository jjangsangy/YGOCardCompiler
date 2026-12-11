mod cdb;
mod pack;

pub use crate::cdb::{
    load_cards_from_cdb, load_cards_from_cdbs, load_cdb_aliases, load_cdb_aliases_from_cdbs,
};
pub use crate::pack::{
    compute_card_content_hash, compute_synthetic_popularity_ranks,
    compute_synthetic_popularity_ranks_with_flags, diff_and_migrate_cards, ensure_ygo_misc_cache,
    fetch_url_bytes, is_valid_webp_container, pack_missing_artworks,
    parse_and_merge_mdm_meta_pages, parse_and_merge_ym_pop_json, parse_mdm_meta_cache_json,
    parse_mdm_pop_ranks_json, parse_ym_pop_cache_json, read_pack_slice, sync_popularity_sidecar,
    sync_popularity_sidecar_with_corpus, sync_psct_cohorts, sync_release_dates, verify_range_slice,
    AssetManifest, CachedMdmMetaEntry, CachedYmPopEntry, SyncDiffReport, YgoBanlistInfo,
    YgoCardMiscRow, YgoImageEntry, YgoMiscEntry, YgoMiscResponse, YgoPriceEntry,
    MAX_PACK_CHUNK_BYTES,
};

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use ygo_psct_core::compile_card;
use ygo_psct_core::db::{ArchetypeEntry, CardIndex};
use ygo_psct_core::types::CardData;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCardChange {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMigratedCard {
    pub old_id: u32,
    pub new_id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRunSummary {
    pub prev_card_count: usize,
    pub card_count: usize,
    pub prev_archetype_count: usize,
    pub archetype_count: usize,
    pub added_count: usize,
    pub updated_count: usize,
    pub migrated_count: usize,
    pub added_cards: Vec<SyncCardChange>,
    pub updated_cards: Vec<SyncCardChange>,
    pub migrated_prerelease: Vec<SyncMigratedCard>,
    pub release_dates_count: usize,
    pub popularity_ranks_count: usize,
    pub index_bytes: usize,
    pub has_card_changes: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn build_sync_run_summary(
    index: &CardIndex,
    manifest: &AssetManifest,
    diff: &SyncDiffReport,
    prev_card_count: usize,
    prev_archetype_count: usize,
    pop_ranked_count: usize,
    index_bytes: usize,
) -> SyncRunSummary {
    let mut added_cards: Vec<SyncCardChange> = diff
        .added_ids
        .iter()
        .map(|&id| SyncCardChange {
            id,
            name: index
                .get_card(id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("Card #{id}")),
        })
        .collect();
    added_cards.sort_by_key(|c| c.id);

    let mut updated_cards: Vec<SyncCardChange> = diff
        .updated_ids
        .iter()
        .map(|&id| SyncCardChange {
            id,
            name: index
                .get_card(id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("Card #{id}")),
        })
        .collect();
    updated_cards.sort_by_key(|c| c.id);

    let mut migrated_prerelease: Vec<SyncMigratedCard> = diff
        .migrated_prerelease
        .iter()
        .map(|(old_id, new_id, name)| SyncMigratedCard {
            old_id: *old_id,
            new_id: *new_id,
            name: name.clone(),
        })
        .collect();
    migrated_prerelease.sort_by_key(|m| (m.new_id, m.old_id));

    let has_card_changes = !added_cards.is_empty()
        || !updated_cards.is_empty()
        || !migrated_prerelease.is_empty()
        || prev_card_count != manifest.card_count
        || prev_archetype_count != manifest.archetype_count;

    SyncRunSummary {
        prev_card_count,
        card_count: manifest.card_count,
        prev_archetype_count,
        archetype_count: manifest.archetype_count,
        added_count: added_cards.len(),
        updated_count: updated_cards.len(),
        migrated_count: migrated_prerelease.len(),
        added_cards,
        updated_cards,
        migrated_prerelease,
        release_dates_count: manifest.release_dates.len(),
        popularity_ranks_count: pop_ranked_count,
        index_bytes,
        has_card_changes,
    }
}

fn load_archetypes_from_sources(
    strings_conf_path: Option<&Path>,
    strings_delta_path: Option<&Path>,
) -> Result<Vec<ArchetypeEntry>, Box<dyn std::error::Error>> {
    let conf_path = strings_conf_path.ok_or(
        "Missing strings.conf input: pass --strings-conf <PATH> or place data/strings.conf",
    )?;
    let base_raw = fs::read_to_string(conf_path).map_err(|e| {
        format!(
            "Failed to read strings.conf at {}: {e}",
            conf_path.display()
        )
    })?;
    let delta_raw = strings_delta_path.and_then(|p| fs::read_to_string(p).ok());
    Ok(ygo_psct_core::archetype::parse_strings_conf_layered(
        &base_raw,
        delta_raw.as_deref(),
    ))
}

/// Loads the card corpus from CDB inputs, or from `--cards-json` when no CDB
/// inputs are given. `--cards-json` is an alternative corpus source and is not
/// combined with CDB inputs.
fn load_cards_from_sources(
    cards_cdb_paths: &[PathBuf],
    cards_json_path: Option<&Path>,
) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    if !cards_cdb_paths.is_empty() {
        load_cards_from_cdbs(cards_cdb_paths)
    } else if let Some(json_path) = cards_json_path {
        let raw = fs::read_to_string(json_path)
            .map_err(|e| format!("Failed to read cards JSON at {}: {e}", json_path.display()))?;
        Ok(serde_json::from_str(&raw)?)
    } else {
        Err(
            "Missing card corpus input: pass --cdb <PATH>, --cdb-dir <DIR>, or --cards-json <PATH>, or place data/cards.cdb"
                .into(),
        )
    }
}

/// Discovers the deterministic `--cdb-dir` input set: `cards.cdb` plus every
/// `release-*.cdb`, sorted by filename. Other `*.cdb` files (pre-release,
/// rush/skills, goat, unofficial) are ignored.
fn discover_cdb_dir(dir: &Path) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let cards_path = dir.join("cards.cdb");
    if !cards_path.is_file() {
        return Err(format!(
            "--cdb-dir {} is missing the required cards.cdb file",
            dir.display()
        )
        .into());
    }

    let mut inputs = vec![cards_path];
    let mut releases: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read --cdb-dir {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_release_cdb_filename(path))
        .collect();
    releases.sort();
    inputs.extend(releases);
    Ok(inputs)
}

fn is_release_cdb_filename(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("release-") && name.ends_with(".cdb"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let _ = run_sync_assets_args(&args)?;
    Ok(())
}

fn run_sync_assets_args(args: &[String]) -> Result<SyncRunSummary, Box<dyn std::error::Error>> {
    let mut output_dir = PathBuf::from("web/public/data");
    let mut strings_conf_path: Option<PathBuf> = None;
    let mut strings_delta_path: Option<PathBuf> = None;
    let mut cards_cdb_paths: Vec<PathBuf> = Vec::new();
    let mut cards_cdb_dirs: Vec<PathBuf> = Vec::new();
    let mut cards_json_path: Option<PathBuf> = None;
    let mut art_dir: Option<PathBuf> = None;
    let mut summary_json_path: Option<PathBuf> = None;
    let mut skip_art = false;
    let mut force_offline = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--output-dir" | "--out-dir" if i + 1 < args.len() => {
                output_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--strings-conf" | "--strings" if i + 1 < args.len() => {
                strings_conf_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--strings-delta" if i + 1 < args.len() => {
                strings_delta_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--cdb" | "--cards-cdb" if i + 1 < args.len() => {
                cards_cdb_paths.push(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--cdb-dir" if i + 1 < args.len() => {
                cards_cdb_dirs.push(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--cards-json" if i + 1 < args.len() => {
                cards_json_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--art-dir" if i + 1 < args.len() => {
                art_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--summary-json" if i + 1 < args.len() => {
                summary_json_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--skip-art" => {
                skip_art = true;
                i += 1;
            }
            "--offline" | "--no-network" => {
                force_offline = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    if skip_art {
        art_dir = None;
    }

    for dir in &cards_cdb_dirs {
        cards_cdb_paths.extend(discover_cdb_dir(dir)?);
    }
    if cards_cdb_paths.is_empty()
        && cards_json_path.is_none()
        && Path::new("data/cards.cdb").exists()
    {
        cards_cdb_paths.push(PathBuf::from("data/cards.cdb"));
    }
    if strings_conf_path.is_none() && Path::new("data/strings.conf").exists() {
        strings_conf_path = Some(PathBuf::from("data/strings.conf"));
    }
    if strings_delta_path.is_none() && Path::new("data/strings-delta.conf").exists() {
        strings_delta_path = Some(PathBuf::from("data/strings-delta.conf"));
    }

    fs::create_dir_all(&output_dir)?;

    let manifest_path = output_dir.join("manifest.json");
    let pack0_path = output_dir.join("art-0.pack");
    if pack0_path.exists() {
        let _ = fs::remove_file(&pack0_path);
    }

    let mut manifest: AssetManifest = if manifest_path.exists() {
        let content = fs::read_to_string(&manifest_path)?;
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        AssetManifest {
            version: 7,
            ..Default::default()
        }
    };

    if manifest.version < 7 {
        let _ = fs::remove_file(&pack0_path);
        manifest.art_pointers.clear();
        manifest.prerelease_name_art.clear();
        manifest.chunk_count = 0;
        manifest.version = 7;
    }

    let prev_card_count = manifest.card_count;
    let prev_archetype_count = manifest.archetype_count;

    let archetypes =
        load_archetypes_from_sources(strings_conf_path.as_deref(), strings_delta_path.as_deref())?;

    let mut cards = load_cards_from_sources(&cards_cdb_paths, cards_json_path.as_deref())?;

    for card in &mut cards {
        if art_dir.is_none() {
            card.art = None;
        } else if let Some(ptr) = card.art {
            if ptr.length <= 2048 {
                card.art = None;
            }
        }
    }

    let cdb_aliases: HashMap<u32, u32> = if cards_cdb_paths.is_empty() {
        HashMap::new()
    } else {
        load_cdb_aliases_from_cdbs(&cards_cdb_paths).unwrap_or_default()
    };

    let allow_network = !cards_cdb_paths.is_empty() && !force_offline;
    let diff = diff_and_migrate_cards(&mut cards, &mut manifest);
    sync_release_dates(
        &mut cards,
        &mut manifest,
        &diff,
        Path::new("data/mdm-release-cache.json"),
        allow_network,
    );
    let ygo_misc_cache_path = Path::new("data/ygo-misc-cache.json");
    ensure_ygo_misc_cache(ygo_misc_cache_path, allow_network);
    sync_psct_cohorts(&mut cards, &mut manifest, ygo_misc_cache_path);
    let pop_ranked_count = sync_popularity_sidecar_with_corpus(
        &cards,
        &cdb_aliases,
        &output_dir,
        Path::new("data/mdm-pop-cache.json"),
        Path::new("data/mdm-meta-cache.json"),
        Path::new("data/ym-pop-cache.json"),
        ygo_misc_cache_path,
        allow_network,
    )
    .unwrap_or(0);
    let newly_packed = if art_dir.is_some() {
        pack_missing_artworks(
            &mut cards,
            &mut manifest,
            &output_dir,
            art_dir.as_deref(),
            MAX_PACK_CHUNK_BYTES,
        )?
    } else {
        manifest.art_pointers.clear();
        manifest.chunk_count = 0;
        0
    };

    let index = CardIndex::from_cards_and_archetypes(cards, archetypes);
    for card in index.cards() {
        let doc = compile_card(card, Some(&index));
        if doc.reconstruct() != card.desc {
            return Err(format!(
                "Automated Parser Gate FAILED: Lossless round-trip mismatch on card {} ({})",
                card.id, card.name
            )
            .into());
        }
        if let Some(ptr) = card.art {
            if !verify_range_slice(&output_dir, card.id, ptr)? {
                return Err(format!(
                    "Automated Art Pack Gate FAILED: Range slice verification failed on card {}",
                    card.id
                )
                .into());
            }
        }
    }

    let index_bytes = index.to_bincode_bytes()?;
    let index_path = output_dir.join("cards-index.bin");
    fs::write(&index_path, &index_bytes)?;

    manifest.version = manifest.version.max(6);
    manifest.card_count = index.cards().len();
    manifest.archetype_count = index.archetypes().len();
    fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    let summary = build_sync_run_summary(
        &index,
        &manifest,
        &diff,
        prev_card_count,
        prev_archetype_count,
        pop_ranked_count,
        index_bytes.len(),
    );

    if let Some(ref summary_path) = summary_json_path {
        if let Some(parent) = summary_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(summary_path, serde_json::to_string_pretty(&summary)?)?;
    }

    println!(
        "sync-assets complete: {} cards from {} CDB input(s), {} archetypes, {} added, {} updated, {} pre-release migrated, {} release dates, {} popularity ranks, {} artworks packed into {} chunk(s). Wrote {} ({} bytes).",
        manifest.card_count,
        cards_cdb_paths.len(),
        manifest.archetype_count,
        diff.added_ids.len(),
        diff.updated_ids.len(),
        diff.migrated_prerelease.len(),
        manifest.release_dates.len(),
        pop_ranked_count,
        newly_packed,
        manifest.chunk_count,
        index_path.display(),
        index_bytes.len()
    );

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::types::{ArtPointer, Attribute, CardType, Race};

    #[test]
    fn migrates_prerelease_9_digit_id_to_official_8_digit_passcode() {
        let mut manifest = AssetManifest::default();
        let pre_card = CardData {
            id: 101204001,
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
            desc: "Pre-release text.".to_string(),
            art: Some(ArtPointer {
                chunk_id: 2,
                offset: 4096,
                length: 14200,
            }),
            release_date: 0,
        };

        let mut batch1 = vec![pre_card.clone()];
        diff_and_migrate_cards(&mut batch1, &mut manifest);
        manifest
            .art_pointers
            .insert(101204001, pre_card.art.unwrap());
        manifest.prerelease_name_art.insert(
            pre_card.name.to_ascii_lowercase(),
            (101204001, pre_card.art.unwrap()),
        );

        let official_card = CardData {
            id: 97631303,
            art: None,
            desc: "Official TCG PSCT text.".to_string(),
            ..pre_card
        };
        let mut batch2 = vec![official_card];
        let report = diff_and_migrate_cards(&mut batch2, &mut manifest);

        assert_eq!(
            report.migrated_prerelease,
            vec![(101204001, 97631303, "Magicians' Souls".to_string())]
        );
        assert_eq!(
            batch2[0].art,
            Some(ArtPointer {
                chunk_id: 2,
                offset: 4096,
                length: 14200,
            })
        );
    }

    #[test]
    fn leaves_art_pointers_empty_when_art_source_dir_is_missing() {
        let tmp_dir = std::env::temp_dir().join(format!("ygo_pack_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let mut manifest = AssetManifest {
            version: 7,
            ..Default::default()
        };
        let mut cards = vec![CardData {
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
            desc: "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY.".to_string(),
            art: None,
            release_date: 0,
        }];

        let packed = pack_missing_artworks(
            &mut cards,
            &mut manifest,
            &tmp_dir,
            None,
            MAX_PACK_CHUNK_BYTES,
        )
        .expect("no local artworks packed when art_source_dir is missing");
        assert_eq!(packed, 0);
        assert!(cards[0].art.is_none());
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn serializes_manifest_keys_in_deterministic_sorted_order() {
        let mut manifest = AssetManifest {
            version: 7,
            card_count: 3,
            archetype_count: 2,
            chunk_count: 1,
            ..Default::default()
        };

        // Insert u32 keys in non-sorted order, including 2000 vs 10000 where numeric order (2000 < 10000)
        // differs from lexicographical string order ("10000" < "2000").
        manifest.content_hashes.insert(89631139, 111);
        manifest.content_hashes.insert(10000, 222);
        manifest.content_hashes.insert(2000, 333);

        let ptr_a = ArtPointer {
            chunk_id: 0,
            offset: 0,
            length: 4096,
        };
        let ptr_b = ArtPointer {
            chunk_id: 0,
            offset: 4096,
            length: 4096,
        };
        let ptr_c = ArtPointer {
            chunk_id: 0,
            offset: 8192,
            length: 4096,
        };
        manifest.art_pointers.insert(89631139, ptr_a);
        manifest.art_pointers.insert(10000, ptr_b);
        manifest.art_pointers.insert(2000, ptr_c);

        // Insert String keys in non-sorted order
        manifest
            .prerelease_name_art
            .insert("zeta reticulant".to_string(), (101000003, ptr_a));
        manifest
            .prerelease_name_art
            .insert("abyss actor - extras".to_string(), (101000001, ptr_b));
        manifest
            .prerelease_name_art
            .insert("magicians' souls".to_string(), (101000002, ptr_c));

        let json_first = serde_json::to_string_pretty(&manifest).expect("serialize manifest #1");
        let roundtrip: AssetManifest =
            serde_json::from_str(&json_first).expect("deserialize manifest");
        let json_second = serde_json::to_string_pretty(&roundtrip).expect("serialize manifest #2");
        assert_eq!(json_first, json_second);

        let content_hashes_section = json_first
            .split("\"content_hashes\": {")
            .nth(1)
            .and_then(|s| s.split("},").next())
            .expect("content_hashes section in JSON");
        let content_hash_keys: Vec<&str> = content_hashes_section
            .lines()
            .filter_map(|line| line.trim().split(':').next())
            .map(|k| k.trim_matches('"'))
            .filter(|k| !k.is_empty())
            .collect();
        assert_eq!(content_hash_keys, vec!["2000", "10000", "89631139"]);

        let art_pointers_section = json_first
            .split("\"art_pointers\": {")
            .nth(1)
            .and_then(|s| s.split("\"prerelease_name_art\"").next())
            .expect("art_pointers section in JSON");
        let pos_2000 = art_pointers_section
            .find("\"2000\":")
            .expect("2000 in art_pointers");
        let pos_10000 = art_pointers_section
            .find("\"10000\":")
            .expect("10000 in art_pointers");
        let pos_89631139 = art_pointers_section
            .find("\"89631139\":")
            .expect("89631139 in art_pointers");
        assert!(pos_2000 < pos_10000 && pos_10000 < pos_89631139);

        let prerelease_section = json_first
            .split("\"prerelease_name_art\": {")
            .nth(1)
            .and_then(|s| s.split("\"release_dates\"").next())
            .expect("prerelease_name_art section in JSON");
        let pos_abyss = prerelease_section
            .find("\"abyss actor - extras\":")
            .expect("abyss actor - extras in prerelease_name_art");
        let pos_magicians = prerelease_section
            .find("\"magicians' souls\":")
            .expect("magicians' souls in prerelease_name_art");
        let pos_zeta = prerelease_section
            .find("\"zeta reticulant\":")
            .expect("zeta reticulant in prerelease_name_art");
        assert!(pos_abyss < pos_magicians && pos_magicians < pos_zeta);
    }

    #[test]
    fn sync_popularity_sidecar_preserves_existing_sidecar_when_cache_and_network_unavailable() {
        let tmp_dir =
            std::env::temp_dir().join(format!("ygo_pop_sidecar_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        let sidecar_path = tmp_dir.join("popularity.bin");
        let seeded_entries = vec![
            (23434538u32, 1u16),
            (14558127u32, 2u16),
            (24224830u32, 3u16),
        ];
        let seeded_bytes = ygo_psct_core::db::encode_popularity_sidecar(&seeded_entries);
        fs::write(&sidecar_path, &seeded_bytes).expect("write initial popularity.bin");

        let missing_cache = tmp_dir.join("missing-mdm-pop-cache.json");
        let count = sync_popularity_sidecar(&tmp_dir, &missing_cache, false)
            .expect("sync_popularity_sidecar should succeed");
        assert_eq!(count, 3);

        let preserved_bytes = fs::read(&sidecar_path).expect("read preserved popularity.bin");
        let decoded = ygo_psct_core::db::decode_popularity_sidecar(&preserved_bytes)
            .expect("decode preserved popularity.bin");
        assert_eq!(decoded.len(), 3);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn compute_synthetic_popularity_ranks_resolves_alt_arts_and_ranks_100_percent_of_cards() {
        let cards = vec![
            CardData {
                id: 81439173,
                alias: 0,
                conditional_alias: None,
                name: "Foolish Burial".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Send 1 monster from your Deck to the GY.".to_string(),
                art: None,
                release_date: 3000,
            },
            CardData {
                id: 5405694,
                alias: 0,
                conditional_alias: None,
                name: "Black Luster Soldier".to_string(),
                card_type: CardType::MONSTER | CardType::RITUAL,
                atk: 3000,
                def: 2500,
                level: 8,
                race: Race::WARRIOR,
                attribute: Attribute::EARTH,
                setcode: 0x10cf,
                desc: "You can Ritual Summon this card with \"Black Luster Ritual\".".to_string(),
                art: None,
                release_date: 1200,
            },
            CardData {
                id: 101305001,
                alias: 0,
                conditional_alias: None,
                name: "New OCG Pre-Release Monster".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1800,
                def: 1000,
                level: 4,
                race: Race::CYBERSE,
                attribute: Attribute::LIGHT,
                setcode: 0,
                desc: "If this card is Normal Summoned: Draw 1 card.".to_string(),
                art: None,
                release_date: 65000,
            },
        ];

        // 81439174 is alt-art Foolish Burial in MDM (#63); 5405695 is promo alt-art Black Luster Soldier (#2722)
        let mdm_entries = vec![(81439174u32, 63u16), (5405695u32, 2722u16)];
        let mut cdb_aliases = HashMap::new();
        cdb_aliases.insert(81439174u32, 81439173u32);

        let ygo_rows = vec![
            YgoCardMiscRow {
                id: Some(81439173),
                name: Some("Foolish Burial".to_string()),
                banlist_info: None,
                card_images: vec![
                    YgoImageEntry { id: 81439173 },
                    YgoImageEntry { id: 81439174 },
                ],
                card_prices: Vec::new(),
                misc_info: vec![YgoMiscEntry {
                    views: 1_500_000,
                    viewsweek: 8_000,
                    upvotes: 120,
                    staple: Some("Yes".to_string()),
                    beta_id: None,
                    ..Default::default()
                }],
            },
            YgoCardMiscRow {
                id: Some(5405694),
                name: Some("Black Luster Soldier".to_string()),
                banlist_info: None,
                card_images: vec![YgoImageEntry { id: 5405694 }, YgoImageEntry { id: 5405695 }],
                card_prices: Vec::new(),
                misc_info: vec![YgoMiscEntry {
                    views: 400_000,
                    viewsweek: 900,
                    upvotes: 45,
                    staple: None,
                    beta_id: None,
                    ..Default::default()
                }],
            },
            YgoCardMiscRow {
                id: Some(99887766),
                name: Some("New OCG Pre-Release Monster".to_string()),
                banlist_info: None,
                card_images: vec![YgoImageEntry { id: 99887766 }],
                card_prices: Vec::new(),
                misc_info: vec![YgoMiscEntry {
                    views: 25_000,
                    viewsweek: 1_200,
                    upvotes: 10,
                    staple: None,
                    beta_id: Some(101305001),
                    ..Default::default()
                }],
            },
        ];

        let ranks =
            compute_synthetic_popularity_ranks(&cards, &mdm_entries, &[], &cdb_aliases, &ygo_rows);
        assert_eq!(ranks.len(), 3);
        let rank_map: HashMap<u32, u16> = ranks.into_iter().collect();
        assert_eq!(rank_map.get(&81439173), Some(&1));
        assert_eq!(rank_map.get(&5405694), Some(&2));
        assert_eq!(rank_map.get(&101305001), Some(&3));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn pure_rust_http_fetch_and_sqlite_reader_have_zero_external_binary_dependencies() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let expected_payload = br#"[{"konamiID":"81439174","popRank":63}]"#;

        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = stream.read(&mut req_buf);
                let req_str = String::from_utf8_lossy(&req_buf);
                assert!(
                    req_str
                        .to_ascii_lowercase()
                        .contains("user-agent: ygocardcompiler-sync-assets"),
                    "Pure-Rust HTTP client must send User-Agent header, got: {req_str}"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected_payload.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(expected_payload);
            }
        });

        let url = format!("http://{addr}/test-mdm-pop.json");
        let bytes = fetch_url_bytes(&url).expect("fetch_url_bytes over loopback");
        server.join().expect("server thread");

        let parsed = parse_mdm_pop_ranks_json(&bytes).expect("parse fetched JSON");
        assert_eq!(parsed, vec![(81439174, 63)]);

        // Also verify pure-Rust rusqlite reader on an in-memory/temp SQLite database
        let tmp_db =
            std::env::temp_dir().join(format!("ygo_pure_sqlite_test_{}.cdb", std::process::id()));
        let _ = fs::remove_file(&tmp_db);
        {
            let conn = rusqlite::Connection::open(&tmp_db).expect("create temp cdb");
            conn.execute_batch(
                "CREATE TABLE datas (id INTEGER PRIMARY KEY, ot INTEGER, alias INTEGER, setcode INTEGER, type INTEGER, atk INTEGER, def INTEGER, level INTEGER, race INTEGER, attribute INTEGER, category INTEGER);
                 CREATE TABLE texts (id INTEGER PRIMARY KEY, name TEXT, desc TEXT);
                 INSERT INTO datas VALUES (81439173, 3, 0, 0, 2, 0, 0, 0, 0, 0, 0);
                 INSERT INTO texts VALUES (81439173, 'Foolish Burial', 'Send 1 monster from your Deck to the GY.');
                 INSERT INTO datas VALUES (81439174, 3, 81439173, 0, 2, 0, 0, 0, 0, 0, 0);
                 INSERT INTO texts VALUES (81439174, 'Foolish Burial', 'Send 1 monster from your Deck to the GY.');",
            )
            .expect("seed temp cdb");
        }
        let loaded_cards = load_cards_from_cdb(&tmp_db).expect("load_cards_from_cdb via rusqlite");
        assert_eq!(loaded_cards.len(), 1);
        assert_eq!(loaded_cards[0].id, 81439173);
        let loaded_aliases = load_cdb_aliases(&tmp_db).expect("load_cdb_aliases via rusqlite");
        assert_eq!(loaded_aliases.get(&81439174), Some(&81439173));
        let _ = fs::remove_file(&tmp_db);
    }

    #[test]
    fn sync_assets_requires_real_corpus_and_strings_conf_sources() {
        let missing_arch_err = load_archetypes_from_sources(None, None)
            .expect_err("missing strings.conf must error without falling back to demo archetypes");
        assert!(missing_arch_err.to_string().contains("strings.conf"));

        let missing_cards_err = load_cards_from_sources(&[], None).expect_err(
            "missing cards.cdb/cards.json must error without falling back to demo cards",
        );
        assert!(missing_cards_err.to_string().contains("cards.cdb"));
    }

    #[test]
    fn build_sync_run_summary_reports_added_updated_and_unchanged_runs() {
        let mut manifest = AssetManifest {
            version: 7,
            card_count: 1,
            archetype_count: 1,
            ..Default::default()
        };
        let initial_card = CardData {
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
        };
        let mut batch1 = vec![initial_card.clone()];
        let _ = diff_and_migrate_cards(&mut batch1, &mut manifest);

        // Simulate a weekly release with 1 brand-new card and 1 errata update
        let mut updated_dm = initial_card.clone();
        updated_dm.desc =
            "The ultimate wizard in terms of attack and defense (errata).".to_string();
        let new_card = CardData {
            id: 101309001,
            alias: 0,
            conditional_alias: None,
            name: "Dark Magician of Weekly Releases".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 2500,
            def: 2100,
            level: 7,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0x10a2,
            desc: "If this card is Special Summoned: You can draw 1 card.".to_string(),
            art: None,
            release_date: 0,
        };
        let mut batch2 = vec![updated_dm, new_card];
        let diff2 = diff_and_migrate_cards(&mut batch2, &mut manifest);
        let index2 = CardIndex::from_cards_and_archetypes(
            batch2,
            vec![ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            }],
        );
        manifest.card_count = index2.cards().len();
        manifest.archetype_count = index2.archetypes().len();

        let summary = build_sync_run_summary(&index2, &manifest, &diff2, 1, 1, 2, 12345);
        assert!(summary.has_card_changes);
        assert_eq!(summary.prev_card_count, 1);
        assert_eq!(summary.card_count, 2);
        assert_eq!(summary.added_count, 1);
        assert_eq!(summary.updated_count, 1);
        assert_eq!(summary.added_cards[0].id, 101309001);
        assert_eq!(
            summary.added_cards[0].name,
            "Dark Magician of Weekly Releases"
        );
        assert_eq!(summary.updated_cards[0].id, 46986414);

        // Re-running with identical cards reports zero changes
        let mut batch3: Vec<CardData> = index2.cards().to_vec();
        let diff3 = diff_and_migrate_cards(&mut batch3, &mut manifest);
        let unchanged = build_sync_run_summary(&index2, &manifest, &diff3, 2, 1, 2, 12345);
        assert!(!unchanged.has_card_changes);
        assert_eq!(unchanged.added_count, 0);
        assert_eq!(unchanged.updated_count, 0);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_assets_cli_handles_new_card_release_and_writes_summary_json() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ygo_sync_assets_cli_release_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        let cdb_path = tmp_dir.join("cards.cdb");
        let strings_path = tmp_dir.join("strings.conf");
        let strings_delta_path = tmp_dir.join("strings-delta.conf");
        let out_dir = tmp_dir.join("out");
        let summary_path = tmp_dir.join("sync-summary.json");

        fs::write(
            &strings_path,
            "!setname 0x10a2 Dark Magician\n!setname 0x09fe Weekly Release\n",
        )
        .expect("write strings.conf");
        fs::write(&strings_delta_path, "").expect("write empty strings-delta.conf");

        {
            let conn = rusqlite::Connection::open(&cdb_path).expect("create temp cdb");
            conn.execute_batch(
                "CREATE TABLE datas (id INTEGER PRIMARY KEY, ot INTEGER, alias INTEGER, setcode INTEGER, type INTEGER, atk INTEGER, def INTEGER, level INTEGER, race INTEGER, attribute INTEGER, category INTEGER);
                 CREATE TABLE texts (id INTEGER PRIMARY KEY, name TEXT, desc TEXT);
                 INSERT INTO datas VALUES (46986414, 3, 0, 4258, 17, 2500, 2100, 7, 2, 32, 0);
                 INSERT INTO texts VALUES (46986414, 'Dark Magician', 'The ultimate wizard in terms of attack and defense.');",
            )
            .expect("seed initial cdb");
        }

        let cli_args = || -> Vec<String> {
            vec![
                "sync-assets".to_string(),
                "--offline".to_string(),
                "--cdb".to_string(),
                cdb_path.to_str().unwrap().to_string(),
                "--strings-conf".to_string(),
                strings_path.to_str().unwrap().to_string(),
                "--strings-delta".to_string(),
                strings_delta_path.to_str().unwrap().to_string(),
                "--output-dir".to_string(),
                out_dir.to_str().unwrap().to_string(),
                "--summary-json".to_string(),
                summary_path.to_str().unwrap().to_string(),
            ]
        };

        // Run 1: initial sync
        let summary1 = run_sync_assets_args(&cli_args()).expect("sync-assets #1");
        let persisted1: SyncRunSummary =
            serde_json::from_str(&fs::read_to_string(&summary_path).expect("read summary #1"))
                .expect("parse summary #1");
        assert_eq!(summary1, persisted1);
        assert_eq!(summary1.card_count, 1);
        assert_eq!(summary1.added_count, 1);
        assert!(summary1.has_card_changes);
        assert!(out_dir.join("cards-index.bin").exists());
        assert!(out_dir.join("manifest.json").exists());

        // Run 2: inject a newly released 9-digit pre-release card + errata update on Dark Magician
        {
            let conn = rusqlite::Connection::open(&cdb_path).expect("reopen cdb");
            conn.execute_batch(
                "INSERT INTO datas VALUES (101399001, 1, 0, 2558, 33, 2100, 1800, 6, 2, 32, 0);
                 INSERT INTO texts VALUES (101399001, 'Weekly Release Magician', 'If this card is Normal or Special Summoned: You can add 1 \"Dark Magician\" from your Deck to your hand. You can only use this effect of \"Weekly Release Magician\" once per turn.');
                 UPDATE texts SET desc = 'The ultimate wizard in terms of attack and defense. (Updated)' WHERE id = 46986414;",
            )
            .expect("inject new cards");
        }

        let summary2 = run_sync_assets_args(&cli_args()).expect("sync-assets #2");
        let persisted2: SyncRunSummary =
            serde_json::from_str(&fs::read_to_string(&summary_path).expect("read summary #2"))
                .expect("parse summary #2");
        assert_eq!(summary2, persisted2);
        assert!(summary2.has_card_changes);
        assert_eq!(summary2.prev_card_count, 1);
        assert_eq!(summary2.card_count, 2);
        assert_eq!(summary2.added_count, 1);
        assert_eq!(summary2.updated_count, 1);
        assert_eq!(summary2.added_cards[0].id, 101399001);
        assert_eq!(summary2.added_cards[0].name, "Weekly Release Magician");
        assert_eq!(summary2.updated_cards[0].id, 46986414);

        // Run 3: identical CDB must be idempotent (zero changes, byte-identical manifest.json)
        let manifest_before = fs::read_to_string(out_dir.join("manifest.json")).unwrap();
        let summary3 = run_sync_assets_args(&cli_args()).expect("sync-assets #3");
        assert!(!summary3.has_card_changes);
        assert_eq!(summary3.added_count, 0);
        assert_eq!(summary3.updated_count, 0);
        let manifest_after = fs::read_to_string(out_dir.join("manifest.json")).unwrap();
        assert_eq!(manifest_before, manifest_after);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn cdb_dir_discovers_cards_and_release_files_and_ignores_other_cdbs() {
        let tmp_dir =
            std::env::temp_dir().join(format!("ygo_cdb_dir_discovery_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");

        for name in [
            "cards.cdb",
            "release-betb.cdb",
            "release-alin.cdb",
            "prerelease-betb-en.cdb",
            "cards-rush.cdb",
            "cards-skills.cdb",
            "cards-skills-unofficial.cdb",
            "goat-entries.cdb",
            "cards-unofficial.cdb",
        ] {
            fs::write(tmp_dir.join(name), b"").expect("write placeholder cdb");
        }

        let discovered = discover_cdb_dir(&tmp_dir).expect("discover cdb inputs");
        let names: Vec<String> = discovered
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["cards.cdb", "release-alin.cdb", "release-betb.cdb"]
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn cdb_dir_without_cards_cdb_errors() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "ygo_cdb_dir_missing_cards_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp dir");
        fs::write(tmp_dir.join("release-betb.cdb"), b"").expect("write release cdb");

        let error = discover_cdb_dir(&tmp_dir).expect_err("missing cards.cdb must error");
        assert!(
            error.to_string().contains("cards.cdb"),
            "error must mention cards.cdb, got: {error}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
