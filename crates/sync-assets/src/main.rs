mod cdb;
mod pack;

pub use crate::cdb::{load_cards_from_cdb, load_cdb_aliases};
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

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use ygo_psct_core::compile_card;
use ygo_psct_core::db::{ArchetypeEntry, CardIndex};
use ygo_psct_core::types::CardData;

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

fn load_cards_from_sources(
    cards_cdb_path: Option<&Path>,
    cards_json_path: Option<&Path>,
) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    if let Some(cdb_path) = cards_cdb_path {
        load_cards_from_cdb(cdb_path)
    } else if let Some(json_path) = cards_json_path {
        let raw = fs::read_to_string(json_path)
            .map_err(|e| format!("Failed to read cards JSON at {}: {e}", json_path.display()))?;
        Ok(serde_json::from_str(&raw)?)
    } else {
        Err(
            "Missing card corpus input: pass --cdb <PATH> or --cards-json <PATH>, or place data/cards.cdb"
                .into(),
        )
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let mut output_dir = PathBuf::from("web/public/data");
    let mut strings_conf_path: Option<PathBuf> = None;
    let mut strings_delta_path: Option<PathBuf> = None;
    let mut cards_cdb_path: Option<PathBuf> = None;
    let mut cards_json_path: Option<PathBuf> = None;
    let mut art_dir: Option<PathBuf> = None;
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

    let archetypes =
        load_archetypes_from_sources(strings_conf_path.as_deref(), strings_delta_path.as_deref())?;

    let mut cards = load_cards_from_sources(cards_cdb_path.as_deref(), cards_json_path.as_deref())?;

    for card in &mut cards {
        if art_dir.is_none() {
            card.art = None;
        } else if let Some(ptr) = card.art {
            if ptr.length <= 2048 {
                card.art = None;
            }
        }
    }

    let cdb_aliases: HashMap<u32, u32> = if let Some(ref cdb_path) = cards_cdb_path {
        load_cdb_aliases(cdb_path).unwrap_or_default()
    } else {
        HashMap::new()
    };

    let allow_network = cards_cdb_path.is_some() && !force_offline;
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

        let missing_cards_err = load_cards_from_sources(None, None).expect_err(
            "missing cards.cdb/cards.json must error without falling back to demo cards",
        );
        assert!(missing_cards_err.to_string().contains("cards.cdb"));
    }
}
