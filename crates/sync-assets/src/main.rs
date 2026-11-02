mod cdb;
mod pack;

pub use crate::cdb::load_cards_from_cdb;
pub use crate::pack::{
    compute_card_content_hash, diff_and_migrate_cards, is_valid_webp_container,
    pack_missing_artworks, parse_mdm_pop_ranks_json, read_pack_slice, sync_popularity_sidecar,
    sync_release_dates, verify_range_slice, AssetManifest, SyncDiffReport, MAX_PACK_CHUNK_BYTES,
};

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use ygo_psct_core::compile_card;
use ygo_psct_core::db::{ArchetypeEntry, CardIndex};
use ygo_psct_core::types::CardData;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let mut output_dir = PathBuf::from("web/public/data");
    let mut strings_conf_path: Option<PathBuf> = None;
    let mut strings_delta_path: Option<PathBuf> = None;
    let mut cards_cdb_path: Option<PathBuf> = None;
    let mut cards_json_path: Option<PathBuf> = None;
    let mut art_dir: Option<PathBuf> = None;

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
                cards_cdb_path = Some(PathBuf::from(&args[i + 1]));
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
            _ => {
                i += 1;
            }
        }
    }

    if cards_cdb_path.is_none() && cards_json_path.is_none() && Path::new("data/cards.cdb").exists()
    {
        cards_cdb_path = Some(PathBuf::from("data/cards.cdb"));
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

    let demo = CardIndex::builtin_demo_index();
    let archetypes: Vec<ArchetypeEntry> = if let Some(conf_path) = strings_conf_path {
        let base_raw = fs::read_to_string(conf_path)?;
        let delta_raw = strings_delta_path
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok());
        let mut parsed =
            ygo_psct_core::archetype::parse_strings_conf_layered(&base_raw, delta_raw.as_deref());
        let existing_names: HashSet<String> =
            parsed.iter().map(|a| a.name.to_ascii_lowercase()).collect();
        for d_arch in demo.archetypes() {
            if !existing_names.contains(&d_arch.name.to_ascii_lowercase()) {
                parsed.push(d_arch.clone());
            }
        }
        parsed
    } else {
        demo.archetypes().to_vec()
    };

    let mut cards: Vec<CardData> = if let Some(ref cdb_path) = cards_cdb_path {
        load_cards_from_cdb(cdb_path)?
    } else if let Some(json_path) = cards_json_path {
        let raw = fs::read_to_string(json_path)?;
        serde_json::from_str(&raw)?
    } else {
        demo.cards().to_vec()
    };

    for card in &mut cards {
        if art_dir.is_none() {
            card.art = None;
        } else if let Some(ptr) = card.art {
            if ptr.length <= 2048 {
                card.art = None;
            }
        }
    }

    let allow_network = cards_cdb_path.is_some();
    let diff = diff_and_migrate_cards(&mut cards, &mut manifest);
    sync_release_dates(
        &mut cards,
        &mut manifest,
        &diff,
        Path::new("data/mdm-release-cache.json"),
        allow_network,
    );
    let pop_ranked_count = sync_popularity_sidecar(
        &output_dir,
        Path::new("data/mdm-pop-cache.json"),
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

    println!(
        "sync-assets complete: {} cards, {} archetypes, {} added, {} updated, {} pre-release migrated, {} release dates, {} popularity ranks, {} artworks packed into {} chunk(s). Wrote {} ({} bytes).",
        manifest.card_count,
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

    Ok(())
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
}
