use proptest::prelude::*;
use std::collections::HashSet;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::types::{Block, EntitySpan};
use ygo_psct_core::visualizer::{ActionKind, MoveReason};
use ygo_psct_core::{compile_card, compile_card_text};

/// Verifies that leaf spans cover `0..raw_text.len()` contiguously with zero gaps or overlaps,
/// and that `doc.reconstruct()` equals `raw_text` byte-for-byte.
fn assert_strict_lossless_invariant(raw_text: &str) {
    let doc = compile_card_text(raw_text, None, None);
    let reconstructed = doc.reconstruct();
    assert_eq!(
        reconstructed, raw_text,
        "Lossless round-trip failed for input: {:?}",
        raw_text
    );

    let spans = doc.leaf_spans();
    if raw_text.is_empty() {
        assert!(spans.is_empty());
        return;
    }

    let mut expected_cursor = 0usize;
    for sp in &spans {
        assert_eq!(
            sp.start, expected_cursor,
            "Contiguity gap/overlap at byte {} in {:?}",
            expected_cursor, raw_text
        );
        assert!(sp.end >= sp.start);
        expected_cursor = sp.end;
    }
    assert_eq!(
        expected_cursor,
        raw_text.len(),
        "Leaf spans did not reach end of input in {:?}",
        raw_text
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn proptest_lossless_roundtrip_arbitrary_unicode_and_psct_punctuation(
        s in prop::collection::vec(
            prop_oneof![
                Just("\"D.D. Crow\"".to_string()),
                Just("\"Number 39: Utopia\"".to_string()),
                Just("(Quick Effect): ".to_string()),
                Just("; ".to_string()),
                Just(": ".to_string()),
                Just(". ".to_string()),
                Just("\n● ".to_string()),
                Just(", and if you do, ".to_string()),
                Just(", then ".to_string()),
                Just(", also ".to_string()),
                Just(", also, after that, ".to_string()),
                Just("[ Pendulum Effect ]\n".to_string()),
                Just("\n----------------------------------------\n[ Monster Effect ]\n".to_string()),
                Just("① ② ③ ★ ☆ ".to_string()),
                "[a-zA-Z0-9 \"'():;.,!?\n\r\t●★]{0,40}",
            ],
            0..12
        )
    ) {
        let input = s.join("");
        assert_strict_lossless_invariant(&input);
    }
}

const REPRESENTATIVE_CORPUS_CARD_IDS: &[u32] = &[
    46986414, // Dark Magician
    38033121, // Dark Magician Girl
    90960358, // Toon Dark Magician Girl
    7084129,  // Magician's Rod
    23020408, // Soul Servant
    47222536, // Dark Magical Circle
    1784686,  // The Eye of Timaeus
    41735184, // Dark Magic Inheritance
    43898403, // Twin Twisters
    74117290, // Dark World Dealings
    70095154, // Cyber Dragon
    23893227, // Cyber Dragon Core
    24508238, // D.D. Crow
    84013237, // Number 39: Utopia
    76794549, // Astrograph Sorcerer
    86066372, // Accesscode Talker
    92714517, // Big Welcome Labrynth
    37818794, // Red-Eyes Dark Dragoon
    44508094, // Stardust Dragon
    64655485, // Elemental HERO Brave Neos
    29301450, // S:P Little Knight
    84815190, // Baronne de Fleur
    14558127, // Ash Blossom & Joyous Spring
    41420027, // Solemn Judgment
    89631139, // Blue-Eyes White Dragon
    74677422, // Red-Eyes Black Dragon
    5405694,  // Black Luster Soldier
];

#[test]
fn builtin_corpus_lossless_roundtrip_and_bincode_snapshot() {
    let full = CardIndex::cached_corpus_index();
    let sample_cards: Vec<ygo_psct_core::types::CardData> = REPRESENTATIVE_CORPUS_CARD_IDS
        .iter()
        .filter_map(|&id| full.get_card(id).cloned())
        .collect();
    assert_eq!(sample_cards.len(), REPRESENTATIVE_CORPUS_CARD_IDS.len());
    let sample_archetypes = vec![
        ygo_psct_core::archetype::ArchetypeEntry {
            setcode: 0x10a2,
            name: "Dark Magician".to_string(),
        },
        ygo_psct_core::archetype::ArchetypeEntry {
            setcode: 0x13a,
            name: "Palladium".to_string(),
        },
        ygo_psct_core::archetype::ArchetypeEntry {
            setcode: 0x17f,
            name: "Labrynth".to_string(),
        },
    ];
    let index = CardIndex::from_cards_and_archetypes(sample_cards, sample_archetypes);

    for card in index.cards() {
        assert_strict_lossless_invariant(&card.desc);
        let doc = compile_card(card, Some(&index));
        assert_eq!(doc.reconstruct(), card.desc);
    }

    // Verify `cards-index.bin` bincode serialization round-trip preserves all queries
    let bytes = index.to_bincode_bytes().expect("bincode serialize");
    let restored = CardIndex::from_bincode_bytes(&bytes).expect("bincode deserialize");
    assert_eq!(restored.cards().len(), index.cards().len());
    assert_eq!(restored.archetypes().len(), index.archetypes().len());
    // The Eye of Timaeus ruling must still hold after deserializing from `cards-index.bin`
    assert!(!restored.card_mentions(1784686, 46986414));
    assert!(restored.card_mentions(23020408, 46986414));
    assert!(restored.card_mentions(47222536, 46986414));

    // Corpus cards must resolve to remote artwork URLs
    for card in restored.cards() {
        assert!(card.art.is_none());
        let url = ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url(card.id)
            .expect("Corpus card resolves to ygoprodeck URL");
        assert!(url.starts_with("https://images.ygoprodeck.com/images/cards_cropped/"));
    }
    assert_eq!(
        ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url(3285552),
        Some("https://images.ygoprodeck.com/images/cards_cropped/3285551.jpg".to_string())
    );
}

/// Counts explicit circled effect header markers (`①：`..`⑩：`) in official Japanese OCG card text.
fn count_ocg_circled_markers(ocg_text: &str) -> usize {
    const CIRCLED: &[char] = &['①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨', '⑩'];
    let chars: Vec<char> = ocg_text.chars().collect();
    let mut count = 0;
    for i in 0..chars.len() {
        if CIRCLED.contains(&chars[i]) && matches!(chars.get(i + 1), Some('：' | ':')) {
            count += 1;
        }
    }
    count
}

/// Counts `Block::NumberedEffect` blocks in compiled English TCG card text.
fn count_tcg_numbered_effects(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .filter(|b| matches!(b, Block::NumberedEffect { .. }))
        .count()
}

#[test]
fn layer3_ocg_effect_count_differential_oracle() {
    let index = CardIndex::cached_corpus_index();

    // Pairs of (card_id, official Japanese OCG text with explicit ① ② ③ markers)
    let ocg_oracle_pairs: &[(u32, &str)] = &[
        (
            7084129, // Magician's Rod (2 numbered effects + 1 OPT header)
            "このカード名の①②の効果はそれぞれ１ターンに１度しか使用できない。①：このカードが召喚に成功した時に発動できる。デッキから「ブラック・マジシャン」のカード名が記された魔法・罠カード１枚を手札に加える。②：このカードが墓地に存在する状態で、自分が相手ターンに魔法・罠カードの効果を発動した場合、自分フィールドの魔法使い族モンスター１体をリリースして発動できる。このカードを手札に加える。",
        ),
        (
            47222536, // Dark Magical Circle (2 numbered effects + 1 OPT header)
            "このカード名の①②の効果はそれぞれ１ターンに１度しか使用できない。①：このカードの発動時の効果処理として、自分のデッキの上からカードを３枚確認する。その中に「ブラック・マジシャン」のカード名が記された魔法・罠カードまたは「ブラック・マジシャン」があった場合、その１枚を相手に見せて手札に加える事ができる。残りのカードは好きな順番でデッキの上に戻す。②：自分フィールドに「ブラック・マジシャン」が召喚・特殊召喚された場合、相手フィールドのカード１枚を対象として発動できる。そのカードを除外する。",
        ),
        (
            23893227, // Cyber Dragon Core (3 numbered effects in TCG/OCG: on-summon search, GY banish summon, name becomes Cyber Dragon)
            "このカード名の①②の効果は１ターンに１度、いずれか１つしか使用できない。①：このカードが召喚した場合に発動する。デッキから「サイバー」魔法・罠カード１枚を手札に加える。②：相手フィールドにのみモンスターが存在する場合、墓地のこのカードを除外して発動できる。デッキから「サイバー・ドラゴン」モンスター１体を特殊召喚する。③：このカードのカード名は、フィールド・墓地に存在する限り「サイバー・ドラゴン」として扱う。",
        ),
        (
            44508094, // Stardust Dragon (2 numbered effects)
            "チューナー＋チューナー以外のモンスター１体以上\n①：フィールドのカードを破壊する魔法・罠・モンスターの効果が発動した時、このカードをリリースして発動できる。その発動を無効にし破壊する。②：このカードの①の効果を適用したターンのエンドフェイズに発動できる。その効果を発動するためにリリースしたこのカードを墓地から特殊召喚する。",
        ),
    ];

    for &(card_id, ocg_text) in ocg_oracle_pairs {
        let card = index
            .get_card(card_id)
            .expect("Card exists in corpus index");
        let doc = compile_card(card, Some(index));
        let tcg_count = count_tcg_numbered_effects(&doc.monster_blocks);
        let ocg_count = count_ocg_circled_markers(ocg_text);
        assert_eq!(
            tcg_count, ocg_count,
            "TCG NumberedEffect count ({}) diverged from OCG ①②③ count ({}) for {}",
            tcg_count, ocg_count, card.name
        );
    }
}

/// Static metadata extracted from a Project Ignis `CardScripts` Lua file (`c<id>.lua`)
/// without compiling Lua or C++.
#[derive(Debug, Default)]
struct LuaScriptOracle {
    listed_names: HashSet<u32>,
    listed_series: HashSet<u16>,
    categories: HashSet<String>,
}

fn parse_project_ignis_lua_metadata(lua_src: &str) -> LuaScriptOracle {
    let mut oracle = LuaScriptOracle::default();

    for line in lua_src.lines() {
        let trimmed = line.trim();
        // Match `s.listed_names={46986414, 38033121}`
        if let Some(pos) = trimmed.find("listed_names") {
            if let Some(brace_open) = trimmed[pos..].find('{') {
                if let Some(brace_close) = trimmed[pos + brace_open..].find('}') {
                    let inner = &trimmed[pos + brace_open + 1..pos + brace_open + brace_close];
                    for part in inner.split(',') {
                        if let Ok(id) = part.trim().parse::<u32>() {
                            oracle.listed_names.insert(id);
                        }
                    }
                }
            }
        }

        // Match `s.listed_series={0x10a2, 0x20a2}`
        if let Some(pos) = trimmed.find("listed_series") {
            if let Some(brace_open) = trimmed[pos..].find('{') {
                if let Some(brace_close) = trimmed[pos + brace_open..].find('}') {
                    let inner = &trimmed[pos + brace_open + 1..pos + brace_open + brace_close];
                    for part in inner.split(',') {
                        let clean = part
                            .trim()
                            .strip_prefix("0x")
                            .or_else(|| part.trim().strip_prefix("0X"))
                            .unwrap_or(part.trim());
                        if let Ok(code) = u16::from_str_radix(clean, 16) {
                            oracle.listed_series.insert(code);
                        }
                    }
                }
            }
        }

        // Match `CATEGORY_*` constants
        for token in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if token.starts_with("CATEGORY_") {
                oracle.categories.insert(token.to_string());
            }
        }
    }

    oracle
}

#[test]
fn layer3_project_ignis_cardscripts_static_metadata_oracle() {
    let index = CardIndex::cached_corpus_index();

    // Adapted from ProjectIgnis/CardScripts (c1784686.lua, c23020408.lua) — Copyright (C) 2020-2025 Project Ignis contributors (AGPL-3.0).
    let timaeus_lua = r#"
        local s,id=GetID()
        function s.initial_effect(c)
            -- Fusion Summon
            local e1=Effect.CreateEffect(c)
            e1:SetCategory(CATEGORY_SPECIAL_SUMMON+CATEGORY_FUSION_SUMMON)
            c:RegisterEffect(e1)
        end
        s.listed_series={0x10a2}
    "#;

    let soul_servant_lua = r#"
        local s,id=GetID()
        function s.initial_effect(c)
            local e1=Effect.CreateEffect(c)
            e1:SetCategory(CATEGORY_DRAW)
            c:RegisterEffect(e1)
        end
        s.listed_names={46986414, 38033121, 23020408}
        s.listed_series={0x13a}
    "#;

    // Validate The Eye of Timaeus against its Lua oracle
    let timaeus_oracle = parse_project_ignis_lua_metadata(timaeus_lua);
    let timaeus_card = index.get_card(1784686).unwrap();
    let timaeus_doc = compile_card(timaeus_card, Some(index));

    let timaeus_mentioned_ids: HashSet<u32> = timaeus_doc
        .all_entities()
        .into_iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Card { id, .. } if *id != 0 && *id != timaeus_card.id => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(timaeus_mentioned_ids, timaeus_oracle.listed_names);

    let timaeus_archetype_codes: HashSet<u16> = timaeus_doc
        .all_entities()
        .into_iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Archetype {
                setcode: Some(code),
                ..
            } => Some(*code),
            _ => None,
        })
        .collect();
    assert_eq!(timaeus_archetype_codes, timaeus_oracle.listed_series);
    assert!(timaeus_oracle
        .categories
        .contains("CATEGORY_SPECIAL_SUMMON"));
    assert!(timaeus_doc
        .all_visual_steps()
        .iter()
        .any(|st| st.move_reason == Some(MoveReason::SpecialSummon)));

    // Validate Soul Servant against its Lua oracle
    let servant_oracle = parse_project_ignis_lua_metadata(soul_servant_lua);
    let servant_card = index.get_card(23020408).unwrap();
    let servant_doc = compile_card(servant_card, Some(index));

    let servant_mentioned_ids: HashSet<u32> = servant_doc
        .all_entities()
        .into_iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Card { id, .. } if *id != 0 => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(servant_mentioned_ids, servant_oracle.listed_names);
    assert!(servant_oracle.categories.contains("CATEGORY_DRAW"));
    assert!(servant_doc
        .all_visual_steps()
        .iter()
        .any(|st| st.move_reason == Some(MoveReason::Draw)));
}

use oracle_report::repo_root;

#[test]
fn ygoprodeck_artwork_rate_limiter_and_yugilife_frames_configured_across_codebase() {
    let root = repo_root();

    // 1. Verify copyrighted static frame directory and extractor binary are completely removed
    assert!(
        !root.join("web/public/data/frames").exists(),
        "Copyrighted static frame directory web/public/data/frames must not exist"
    );
    assert!(
        !root
            .join("crates/sync-assets/src/bin/extract_frames.rs")
            .exists(),
        "Copyrighted frame extractor binary must not exist"
    );

    // 2. Verify 15 cards/second rate limiter, <= 256 page download cap, and expanded view page sizes
    assert_eq!(ygo_psct_core::rate_limiter::MAX_PAGE_DOWNLOAD_CARDS, 256);
    assert_eq!(ygo_psct_core::rate_limiter::EXPLORER_MODAL_PAGE_SIZE, 30);
    assert_eq!(
        ygo_psct_core::rate_limiter::DEFAULT_SIMILAR_CARDS_PAGE_SIZE,
        24
    );
    assert_eq!(ygo_psct_core::rate_limiter::MAX_DRAWER_TOTAL_CARDS, 144);
    for sections in 1..=6 {
        assert_eq!(
            ygo_psct_core::rate_limiter::compute_section_page_size(
                sections,
                ygo_psct_core::rate_limiter::MAX_DRAWER_TOTAL_CARDS,
            ),
            24
        );
    }

    let mut limiter = ygo_psct_core::rate_limiter::ArtworkRateLimiter::default();
    for i in 0..35u32 {
        limiter.enqueue(46986414 + i, "similar-section-0", 1);
    }
    let mut dispatched_in_1s = 0usize;
    for step in 0..100u64 {
        let now_ms = step * 10;
        dispatched_in_1s += limiter.drain_ready(now_ms).len();
    }
    assert!(
        dispatched_in_1s <= ygo_psct_core::rate_limiter::MAX_ARTWORK_CARDS_PER_SECOND,
        "Dispatched {dispatched_in_1s} requests in 1000ms, exceeding 15 cards/sec limit"
    );
    assert_eq!(dispatched_in_1s, 15);

    // 3. Verify the retained Service Worker source (`web/src/sw/service-worker.template.js`, which the
    //    build renders into `dist/sw.js`) leaves `images.ygoprodeck.com` artwork to the browser HTTP
    //    cache, migrates obsolete opaque artwork Cache Storage entries, and `art-pointer.ts`
    //    has zero redundant `new Image()` probes or dummy `new Response("cached")` text entries
    let sw_js = std::fs::read_to_string(root.join("web/src/sw/service-worker.template.js"))
        .expect("web/src/sw/service-worker.template.js must exist");
    assert!(
        sw_js.contains("images.ygoprodeck.com")
            && sw_js.contains("addEventListener(\"fetch\"")
            && sw_js.contains("cleanupObsoleteArtworkCaches")
            && sw_js.contains("ygo-ygoprodeck-artwork-v1"),
        "service-worker template must leave images.ygoprodeck.com artwork to the browser HTTP cache and migrate obsolete artwork Cache Storage"
    );
    assert!(
        !sw_js.contains("inFlightArtworkFetches"),
        "service-worker template must not coalesce or store opaque artwork fetches in Cache Storage"
    );
    for required_sw_data_token in [
        "RELEASE_DESCRIPTOR_URL",
        "runDataCatalogRevalidation",
        "ensureDataCached",
        "X-Ygo-Data-Revision",
        "X-Ygo-Data-Schema",
        "X-Ygo-Data-Source",
        "X-Ygo-Data-Persisted",
        "STATIC_ASSET_CACHE_NAME",
        "__ygo_static_rev",
        "pruneStaleStaticEntries",
    ] {
        assert!(
            sw_js.contains(required_sw_data_token),
            "service-worker template must contain release-aware data/static policy token '{required_sw_data_token}'"
        );
    }

    let art_pointer_ts = std::fs::read_to_string(root.join("web/src/art-pointer.ts"))
        .expect("web/src/art-pointer.ts must exist");
    assert!(
        !art_pointer_ts.contains("new Image()") && !art_pointer_ts.contains("new Response(\"cached\""),
        "art-pointer.ts must not use redundant new Image() probes or overwrite CacheStorage with dummy text responses"
    );
    assert!(
        art_pointer_ts.contains("cacheCheckSettled"),
        "art-pointer.ts must settle persistent CacheStorage checks before consuming rate-limiter slots"
    );
    for required_token in [
        "data-artwork-state",
        "data-loaded-card-id",
        "data-artwork-error",
        "naturalWidth > 0",
        "elementCleanup",
    ] {
        assert!(
            art_pointer_ts.contains(required_token),
            "art-pointer.ts must implement lifecycle token '{required_token}'"
        );
    }

    let styles_css =
        std::fs::read_to_string(root.join("web/styles.css")).expect("web/styles.css must exist");
    for required_css in [
        ".ygo-card-artwork-loading-overlay",
        ".mdm-facet-select.mdm-sort-select",
        "min-width: 156px;",
        "max-width: 220px;",
        ".similar-search-wrap > .similar-search-input",
        "flex: 1 1 460px;",
        "min-width: 150px;",
        ".mdm-sort-select",
        ".mdm-sort-dir-btn",
        "@keyframes ygo-art-shimmer-sweep",
        "@keyframes ygo-art-ring-spin",
        "prefers-reduced-motion: reduce",
    ] {
        assert!(
            styles_css.contains(required_css),
            "web/styles.css must define '{required_css}'"
        );
    }

    // 4. Verify Featured Cards / Quick Showcase Dock dead code and selectors are completely removed,
    //    and sync-assets has zero external CLI binary invocations (no std::process::Command, curl, or sqlite3 CLI)
    let cdb_rs = std::fs::read_to_string(root.join("crates/sync-assets/src/cdb.rs"))
        .expect("crates/sync-assets/src/cdb.rs must exist");
    assert!(
        !cdb_rs.contains("FEATURED_SHOWCASE_ORDER") && !cdb_rs.contains("featured_set"),
        "cdb.rs must not contain FEATURED_SHOWCASE_ORDER or featured_set"
    );
    let pack_rs = std::fs::read_to_string(root.join("crates/sync-assets/src/pack.rs"))
        .expect("crates/sync-assets/src/pack.rs must exist");
    let sync_main_rs = std::fs::read_to_string(root.join("crates/sync-assets/src/main.rs"))
        .expect("crates/sync-assets/src/main.rs must exist");
    for (file_label, src) in [
        ("cdb.rs", &cdb_rs),
        ("pack.rs", &pack_rs),
        ("main.rs", &sync_main_rs),
    ] {
        for forbidden_bin in [
            "std::process::Command",
            "Command::new",
            "\"curl\"",
            "\"sqlite3\"",
        ] {
            assert!(
                !src.contains(forbidden_bin),
                "crates/sync-assets/src/{file_label} must not invoke external binary '{forbidden_bin}'"
            );
        }
    }

    let app_rs = std::fs::read_to_string(root.join("crates/ygo-psct-wasm/src/app.rs"))
        .expect("crates/ygo-psct-wasm/src/app.rs must exist");
    for forbidden_app_token in [
        "QUICK_DOCK_IDS",
        "quick_dock_cards",
        "hero-quick-dock",
        "Featured Cards",
    ] {
        assert!(
            !app_rs.contains(forbidden_app_token),
            "app.rs must not contain removed Quick Dock token '{forbidden_app_token}'"
        );
    }
    assert!(
        app_rs.contains("explorer-sort-select") && app_rs.contains("explorer-sort-dir-btn"),
        "app.rs must render sort dropdown and direction toggle in the Card Browser overlay"
    );

    let rate_limiter_rs =
        std::fs::read_to_string(root.join("crates/ygo-psct-core/src/rate_limiter.rs"))
            .expect("crates/ygo-psct-core/src/rate_limiter.rs must exist");
    assert!(
        !rate_limiter_rs.contains("QUICK_DOCK_PAGE_SIZE"),
        "rate_limiter.rs must not contain QUICK_DOCK_PAGE_SIZE"
    );

    assert!(
        !art_pointer_ts.contains("quick-dock-art-wrap"),
        "art-pointer.ts must not reference .quick-dock-art-wrap"
    );

    let storage_cache_ts = std::fs::read_to_string(root.join("web/src/storage-cache.ts"))
        .expect("web/src/storage-cache.ts must exist");
    assert!(
        !storage_cache_ts.contains("quick-dock-tile")
            && !storage_cache_ts.contains("hero-quick-dock"),
        "storage-cache.ts must not reference .quick-dock-tile or .hero-quick-dock"
    );

    for forbidden_css in [
        ".hero-quick-dock",
        ".quick-dock-header",
        ".quick-dock-title",
        ".quick-dock-browse-btn",
        ".quick-dock-grid",
        ".quick-dock-tile",
        ".quick-dock-art-wrap",
        ".quick-dock-name",
        ".quick-dock-thumb",
    ] {
        assert!(
            !styles_css.contains(forbidden_css),
            "web/styles.css must not contain removed selector '{forbidden_css}'"
        );
    }

    // 5. Verify release-aware SW Cache Storage policy, binary version header validation,
    //    self-healing network retry, Gzip/Zstd decompression, migration, and popularity sidecar
    let sw_protocol_ts = std::fs::read_to_string(root.join("web/src/sw/protocol.ts"))
        .expect("web/src/sw/protocol.ts must exist");
    for required_protocol_token in [
        "export const PWA_INDEX_SNAPSHOT_VERSION = 3;",
        "export const PWA_DATA_SCHEMA_VERSION = 1;",
        "export const PWA_DATA_CACHE_NAME = \"ygo-data-v1\";",
        "export const PWA_STATIC_ASSET_CACHE_NAME = \"ygo-static-assets-v1\";",
    ] {
        assert!(
            sw_protocol_ts.contains(required_protocol_token),
            "sw/protocol.ts must contain '{required_protocol_token}'"
        );
    }
    let idb_cache_ts = std::fs::read_to_string(root.join("web/src/index-idb-cache.ts"))
        .expect("web/src/index-idb-cache.ts must exist");
    for required_idb_token in [
        "cards-index-r13-v3",
        "popularity-sidecar-v3",
        "EXPECTED_INDEX_SNAPSHOT_VERSION = PWA_INDEX_SNAPSHOT_VERSION",
        "maybeDecompressGzip",
        "DecompressionStream(\"gzip\")",
        "isValidIndexBuffer",
        "pruneStaleIndexKeys",
        "forceRefresh",
        "loadLocalPopularityWithCache",
        "loadIndexBinWithCache",
        "X-Ygo-Expected-Data-Schema",
        "X-Ygo-Expected-Index-Snapshot",
        "X-Ygo-Data-Bypass",
        "x-ygo-data-persisted",
        "isSwPersistedResponse",
        "storeNonSwFallback",
        "/data/popularity.bin",
    ] {
        assert!(
            idb_cache_ts.contains(required_idb_token),
            "index-idb-cache.ts must contain '{required_idb_token}'"
        );
    }
    assert!(
        !idb_cache_ts.contains("86_400_000")
            && !idb_cache_ts.contains("CACHE_TTL_MS")
            && !idb_cache_ts.contains("MAX_CACHE_AGE_MS"),
        "index-idb-cache.ts must use release-aware SW cache revalidation instead of TTL-only freshness forcing"
    );
    for forbidden_idb_token in [
        "db.ygoprodeck.com/api/v7/cardinfo.php",
        "staple=yes&misc=yes",
        "banlist=tcg&misc=yes",
        "loadPopularityOverlayFromNetwork",
        "fetchYgoProDeckOverlayNetwork",
    ] {
        assert!(
            !idb_cache_ts.contains(forbidden_idb_token),
            "index-idb-cache.ts must not contain removed client-side YGOPRODeck JSON fetch token '{forbidden_idb_token}'"
        );
    }
    let vite_config_ts = std::fs::read_to_string(root.join("web/vite.config.ts"))
        .expect("web/vite.config.ts must exist");
    for required_vite_token in [
        "handleDataMiddleware",
        "shouldBypassStaticWasmMiddleware",
        "getCachedZstdBuffer",
        "getCachedGzipBuffer",
        "Content-Encoding",
        "X-Raw-Content-Length",
    ] {
        assert!(
            vite_config_ts.contains(required_vite_token),
            "web/vite.config.ts must contain '{required_vite_token}'"
        );
    }
    let main_ts =
        std::fs::read_to_string(root.join("web/src/main.ts")).expect("web/src/main.ts must exist");
    let streaming_progress_ts = std::fs::read_to_string(root.join("web/src/streaming-progress.ts"))
        .expect("web/src/streaming-progress.ts must exist");
    assert!(
        main_ts.contains("forceRefresh: true")
            && main_ts.contains("mount_dioxus_app(")
            && main_ts.contains("compileWasmWithFallback")
            && streaming_progress_ts.contains("compileStreaming")
            && streaming_progress_ts.contains("wasmApi.compile("),
        "web/src/main.ts + streaming-progress.ts must pre-compile WASM via compileStreaming with ArrayBuffer fallback, hand preloaded bytes into mount_dioxus_app, and self-heal IDB decode failures with forceRefresh: true"
    );
    assert!(
        app_rs.contains("take_preloaded_card_index")
            && app_rs.contains("start_local_popularity_fetch")
            && app_rs.contains("explorer_filtered_ids")
            && app_rs.contains("card_index.write()")
            && !app_rs.contains("card_index.peek().clone()")
            && !app_rs.contains("fetch_popularity_overlay_from_network"),
        "app.rs must consume the preloaded full corpus via take_preloaded_card_index, load local popularity non-blockingly, mutate card_index in place via card_index.write(), memoize explorer_filtered_ids, and never fire background YGOPRODeck overlay fetches"
    );
}

fn verify_popularity_sidecar_full_corpus(cached_index: &CardIndex) {
    let root = repo_root();
    let pop_bin_path = root.join("web/public/data/popularity.bin");
    if pop_bin_path.exists() {
        {
            let pop_bytes = std::fs::read(&pop_bin_path).expect("read popularity.bin");
            let entries = ygo_psct_core::db::decode_popularity_sidecar(&pop_bytes)
                .expect("decode popularity.bin");
            let mut index = cached_index.clone();
            assert_eq!(
                entries.len(),
                index.cards().len(),
                "popularity.bin must cover 100% of cards in cards-index.bin ({} != {})",
                entries.len(),
                index.cards().len()
            );
            let mut ranks: Vec<u16> = entries.iter().map(|&(_, r)| r).collect();
            ranks.sort_unstable();
            let expected_ranks: Vec<u16> = (1..=entries.len() as u16).collect();
            assert_eq!(
                ranks, expected_ranks,
                "popularity.bin must assign dense 1..=N ranks to all cards"
            );
            index
                .apply_popularity_sidecar_bytes(&pop_bytes)
                .expect("apply popularity.bin to index");
            // Iconic cards whose MDM popRank is attached to an alternate-art passcode must rank in top tier
            for (card_id, card_name, max_expected_rank) in [
                (81439173u32, "Foolish Burial", 200u16),
                (18144506u32, "Harpie's Feather Duster", 500u16),
                (46986414u32, "Dark Magician", 1500u16),
                (74677422u32, "Red-Eyes Black Dragon", 2000u16),
                (83764718u32, "Monster Reborn", 2500u16),
            ] {
                let r = index.card_pop_rank(card_id).unwrap_or_else(|| {
                    panic!("{card_name} ({card_id}) must have a popularity rank")
                });
                assert!(
                    r <= max_expected_rank,
                    "{card_name} ({card_id}) expected rank <= {max_expected_rank} via alt-art resolution, got #{r}"
                );
            }
        }
    }
}

#[test]
fn single_canonical_asset_and_stylesheet_locations_have_zero_duplicates() {
    let root = repo_root();

    // Canonical locations that MUST exist
    assert!(
        root.join("web/public/data/manifest.json").exists(),
        "Canonical manifest must exist at web/public/data/manifest.json"
    );
    assert!(
        root.join("web/styles.css").exists(),
        "Canonical stylesheet must exist at web/styles.css"
    );
    assert!(
        root.join("web/src/pkg/ygo_psct_wasm.js").exists(),
        "Canonical WASM bindings must exist in web/src/pkg/"
    );

    // Removed copyrighted & duplicate locations that MUST NOT exist
    for duplicate_path in [
        "web/public/data/frames",
        "web/public/data/art-0.pack",
        "data/art",
        "web/data",
        "web/public/pkg",
        "web/src/styles.css",
        "crates/sync-assets/src/procedural_webp.rs",
    ] {
        assert!(
            !root.join(duplicate_path).exists(),
            "Duplicate path '{duplicate_path}' must not exist"
        );
    }
}

fn verify_full_14k_corpus_quote_integrity_mentions_and_move_reason_invariants(index: &CardIndex) {
    let root = repo_root();
    let bytes = std::fs::read(root.join("web/public/data/cards-index.bin"))
        .expect("web/public/data/cards-index.bin must exist");
    assert!(index.cards().len() >= 14000);

    // 1. Quote Integrity Invariant across a stratified sample + all doubled/embedded quote cards:
    //    `ProtectionMap::build` and `tokenize_psct` must produce zero empty (`""`) or trailing-whitespace
    //    corrupted quote spans across the corpus (including doubled quotes `""A Case for K9""`
    //    and long embedded quotes like `Layer 19 "Sudden Incursion! Super Quantum Black!!"` on 98349765).
    for (idx, card) in index.cards().iter().enumerate() {
        if idx % 20 != 0 && card.id != 98349765 && !card.desc.contains("\"\"") {
            continue;
        }
        let map = ygo_psct_core::lexer::ProtectionMap::build(&card.desc);
        for q in map.quoted_regions() {
            let inner = q.inner.slice(&card.desc);
            assert!(
                !inner.trim().is_empty(),
                "Card {} ({}) produced empty quoted region in ProtectionMap: {:?}",
                card.id,
                card.name,
                card.desc
            );
            assert!(
                !inner.ends_with(' '),
                "Card {} ({}) produced trailing-space corrupted quote {:?} in {:?}",
                card.id,
                card.name,
                inner,
                card.desc
            );
        }

        let tokens = ygo_psct_core::lexer::tokenize_psct(&card.desc);
        for tok in tokens
            .iter()
            .filter(|t| t.tok == ygo_psct_core::lexer::Token::Quoted)
        {
            let inner = tok.unquoted_inner();
            assert!(
                !inner.trim().is_empty(),
                "Card {} ({}) produced empty Token::Quoted in tokenize_psct",
                card.id,
                card.name
            );
            assert!(
                !inner.ends_with(' '),
                "Card {} ({}) produced trailing-space Token::Quoted {:?}",
                card.id,
                card.name,
                inner
            );
        }
    }

    // Explicitly verify card 98349765 (`Layer 19 "Sudden Incursion! Super Quantum Black!!"`)
    let card_98349765 = index.get_card(98349765).expect("98349765 in corpus");
    let toks_98349765 = ygo_psct_core::lexer::tokenize_psct(&card_98349765.desc);
    let quoted_98349765: Vec<&str> = toks_98349765
        .iter()
        .filter(|t| t.tok == ygo_psct_core::lexer::Token::Quoted)
        .map(|t| t.unquoted_inner())
        .collect();
    assert!(
        quoted_98349765.contains(&r#"Layer 19 "Sudden Incursion! Super Quantum Black!!""#),
        "Expected full embedded quote on 98349765, got {quoted_98349765:?}"
    );

    // 2. Pre-Series-11 `"specifically lists [the card] 'X' in its text"` MentionsCard Invariant:
    //    All 17 pre-Series-11 cards (and every card in the corpus using `lists [the card] "X" in its text`)
    //    must register in `index.card_mentions(source_id, target_id)`.
    let expected_mentions_pairs: &[(u32, u32, &str)] = &[
        (
            64655485,
            89943723,
            "Elemental HERO Brave Neos -> Elemental HERO Neos",
        ),
        (
            1278431,
            83104731,
            "Ancient Gear Frame -> Ancient Gear Golem",
        ),
        (
            41735184,
            46986414,
            "Dark Magic Inheritance -> Dark Magician",
        ),
        (
            41735184,
            38033121,
            "Dark Magic Inheritance -> Dark Magician Girl",
        ),
        (
            15771991,
            10000010,
            "Guardian Slime -> The Winged Dragon of Ra",
        ),
        (91500017, 15259703, "Toon Bookmark -> Toon World"),
        (39392286, 12206212, "Harpie Perfumer -> Harpie Lady Sisters"),
        (66386380, 12206212, "Harpie Oracle -> Harpie Lady Sisters"),
        (71036835, 40640057, "Kuribee -> Kuriboh"),
        (365213, 44508094, "Arrive in Light -> Stardust Dragon"),
        (39015, 80280737, "Assault Sentinel -> Assault Mode Activate"),
        (
            48589580,
            56433456,
            "Celestial Knightlord Parshath -> The Sanctuary in the Sky",
        ),
        (
            72283691,
            72283691,
            "Golden Castle of Stromberg -> Golden Castle of Stromberg",
        ),
    ];
    for &(source_id, target_id, desc) in expected_mentions_pairs {
        assert!(
            index.card_mentions(source_id, target_id),
            "MentionsCard invariant failed for {desc} ({source_id} -> {target_id})"
        );
    }

    // Corpus-wide invariant: every card whose text has `lists [the card] "X" in its text` for a known card X
    // must classify `"X"` as `EntitySpan::Card` (never `EntitySpan::Archetype`) and satisfy `card_mentions`.
    let mut verified_in_its_text_cards = 0usize;
    for card in index.cards() {
        if !card.desc.contains("in its text") {
            continue;
        }
        let doc = compile_card(card, Some(index));
        for ann in doc.all_entities() {
            let before = &card.desc[..ann.span.start];
            let after = &card.desc[ann.span.end..];
            let has_mention_marker = ygo_psct_core::lexer::tokenize_psct(before)
                .iter()
                .rev()
                .take(4)
                .any(|t| t.tok == ygo_psct_core::lexer::Token::MentionsMarker);
            if after.contains("in its text") && has_mention_marker {
                let inner = ann.span.slice(&card.desc).trim_matches('"').trim();
                if let Some(target_id) = index.lookup_card_id_by_name(inner) {
                    assert!(
                        matches!(ann.entity, EntitySpan::Card { id, .. } if id == target_id),
                        "Card {} ({}) misclassified '{}' before 'in its text' as {:?}",
                        card.id,
                        card.name,
                        inner,
                        ann.entity
                    );
                    assert!(
                        index.card_mentions(card.id, target_id),
                        "Card {} ({}) missing from mentions_index for {}",
                        card.id,
                        card.name,
                        inner
                    );
                    verified_in_its_text_cards += 1;
                }
            }
        }
    }
    assert!(
        verified_in_its_text_cards >= 17,
        "Expected at least 17 'lists ... in its text' card mentions across corpus, found {verified_in_its_text_cards}"
    );

    // 3. MoveReason, ActionKind, SubActionDetail, TacticalRoleTag, RulingCallout, & RecipeWindow Coverage Invariant:
    //    Verify all 15 `MoveReason` variants (including `Equip` and `Excavate`), all 16 `ActionKind` variants,
    //    all 48 `SubActionDetail` variants, all 49 `TacticalRoleTag` variants, all 15 `RulingCallout` variants,
    //    and all 8 `RecipeWindow` variants are emitted across the corpus.
    let expected_reasons = [
        MoveReason::Send,
        MoveReason::Discard,
        MoveReason::Tribute,
        MoveReason::Destroy,
        MoveReason::Banish,
        MoveReason::Return,
        MoveReason::AddToHand,
        MoveReason::Draw,
        MoveReason::SpecialSummon,
        MoveReason::NormalSummon,
        MoveReason::Set,
        MoveReason::Attach,
        MoveReason::Detach,
        MoveReason::Equip,
        MoveReason::Excavate,
    ];
    assert_eq!(expected_reasons.len(), 15);
    let mut seen_reasons_mask = 0u32;
    let ns_card = index.cards().iter().find(|c| {
        c.desc
            .contains("immediately after this effect resolves, Normal Summon")
    });
    let attach_card = index
        .cards()
        .iter()
        .find(|c| c.desc.contains("attach it to this card as material"));
    let equip_card = index
        .cards()
        .iter()
        .find(|c| c.desc.contains("equip it to this card"));
    let excavate_card = index
        .cards()
        .iter()
        .find(|c| c.desc.contains("excavate the top"));
    for card in ns_card
        .into_iter()
        .chain(attach_card)
        .chain(equip_card)
        .chain(excavate_card)
        .chain(
            REPRESENTATIVE_CORPUS_CARD_IDS
                .iter()
                .filter_map(|&id| index.get_card(id)),
        )
        .chain(index.cards().iter())
    {
        let doc = compile_card(card, Some(index));
        for step in doc.all_visual_steps() {
            if let Some(reason) = step.move_reason {
                seen_reasons_mask |= 1u32 << (reason as u8);
            }
        }
        if seen_reasons_mask.count_ones() == 15 {
            break;
        }
    }
    for expected_reason in expected_reasons {
        assert!(
            (seen_reasons_mask & (1u32 << (expected_reason as u8))) != 0,
            "MoveReason::{:?} was never emitted across corpus sample",
            expected_reason
        );
    }

    // 4. Corpus-Wide Setcode Provenance & Reconciliation Invariants:
    //    Every non-zero 16-bit setcode slot across all 14,141 cards in `cards-index.bin` must map to
    //    a registered archetype in `index.archetypes()`, and `0x066`-family bitmask archetypes must
    //    resolve without cross-contamination.
    let registered_setcodes: HashSet<u16> = index.archetypes().iter().map(|a| a.setcode).collect();
    let mut cdb_setcodes: HashSet<u16> = HashSet::new();
    for card in index.cards() {
        let mut raw = card.setcode;
        for _ in 0..4 {
            let part = (raw & 0xFFFF) as u16;
            if part != 0 {
                cdb_setcodes.insert(part);
            }
            raw >>= 16;
        }
    }
    assert!(
        cdb_setcodes.len() >= 615,
        "Expected at least 615 distinct 16-bit setcodes in corpus, found {}",
        cdb_setcodes.len()
    );
    for sc in &cdb_setcodes {
        assert!(
            registered_setcodes.contains(sc),
            "16-bit setcode 0x{sc:04x} present in cards.cdb is missing from index.archetypes()"
        );
    }

    assert_eq!(index.lookup_archetype_setcode("Magnet"), Some(0x1066));
    assert_eq!(index.lookup_archetype_setcode("Warrior"), Some(0x2066));
    assert_eq!(
        index.lookup_archetype_setcode("Magnet Warrior"),
        Some(0x3066)
    );
    assert_eq!(
        index.lookup_archetype_setcode("Symphonic Warrior"),
        Some(0x6066)
    );
    assert_eq!(
        index.lookup_archetype_setcode("Magnet Warrior Sigma"),
        Some(0xb066)
    );
    assert_eq!(index.lookup_archetype_setcode("Dark Tuner"), Some(0x01d5));
    assert_eq!(index.lookup_archetype_setcode("White Knight"), Some(0x01d9));
    assert_eq!(index.lookup_archetype_setcode("Dracotail"), Some(0x01c0));

    // Verify stale un-layered Distribution strings.conf is also automatically reconciled against cards
    let stale_conf = "\
!setname 0x66 Warrior
!setname 0x1066 Symphonic Warrior
!setname 0x2066 Magnet Warrior
!setname 0x534 Magnet
!setname 0x600 Dark Tuner
";
    let stale_parsed = CardIndex::parse_strings_conf(stale_conf);
    let mut cards_clone: Vec<_> = index
        .cards()
        .iter()
        .filter(|c| c.setcode != 0)
        .cloned()
        .collect();
    let reconciled = CardIndex::reconcile_archetypes_with_cards(&mut cards_clone, stale_parsed);
    let rec_map: std::collections::HashMap<String, u16> = reconciled
        .into_iter()
        .map(|a| (a.name.to_ascii_lowercase(), a.setcode))
        .collect();
    assert_eq!(rec_map.get("warrior"), Some(&0x2066));
    assert_eq!(rec_map.get("symphonic warrior"), Some(&0x6066));
    assert_eq!(rec_map.get("magnet warrior"), Some(&0x3066));
    assert_eq!(rec_map.get("magnet"), Some(&0x1066));
    assert_eq!(rec_map.get("dark tuner"), Some(&0x01d5));

    // 5. Snapshot Version Header & Archetype / Related Cards Population Invariants:
    assert_eq!(
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        ygo_psct_core::db::CARD_INDEX_SNAPSHOT_VERSION,
        "cards-index.bin header must match CARD_INDEX_SNAPSHOT_VERSION"
    );
    let mut stale_v1_header = bytes[..64].to_vec();
    stale_v1_header[0..4].copy_from_slice(&1u32.to_le_bytes());
    assert!(
        CardIndex::from_bincode_bytes(&stale_v1_header).is_err(),
        "CardIndex::from_bincode_bytes must reject stale v1 snapshot header"
    );

    for (card_id, expected_arch, min_members) in [
        (46986414u32, "Dark Magician", 60usize),
        (89631139, "Blue-Eyes", 50),
        (44362883, "Branded", 45),
        (40044918, "Elemental HERO", 140),
        (70095154, "Cyber Dragon", 30),
        (90960358, "Toon", 35),
        (92714517, "Labrynth", 14),
        (32909498, "Kashtira", 14),
        (92731385, "Tearlaments", 15),
    ] {
        let card = index.get_card(card_id).expect("staple card in corpus");
        let archs = index.archetypes_for_card(card);
        let resolved = archs
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(expected_arch))
            .unwrap_or_else(|| {
                panic!(
                    "Card {} ({}) must belong to archetype '{expected_arch}'",
                    card.id, card.name
                )
            });
        let members = index.cards_for_resolved_archetype(resolved);
        assert!(
            members.len() >= min_members,
            "Archetype '{expected_arch}' on {} expected >= {min_members} cards, got {}",
            card.name,
            members.len()
        );
    }
}

use oracle_report::{
    assert_category_watermark, build_pattern_clusters, evaluate_corpus_oracle_report,
    extract_card_oracle_masks, filter_card_records, is_cdb_quirk_allowlisted,
    load_cached_cdb_oracle, parse_bit_query, render_card_slices_markdown, render_cluster_markdown,
    render_html_dashboard, render_summary_markdown, render_updated_watermarks_rust,
    CategoryWatermark, CdbOracleEntry, CohortFilter, DiagnosticPass, GapFilter, PassDiagnostics,
    ReportCliArgs, ReportEvalOptions, CDB_QUIRK_ALLOWLIST, GOLDEN_MODERN_PSCT_REPRESENTATIVES,
};

fn assert_golden_card_oracle_bits(
    card: &ygo_psct_core::types::CardData,
    index: &CardIndex,
    oracle: &CdbOracleEntry,
    expected_rep_bit: Option<ygo_psct_core::types::EngineCategory>,
    label: &str,
) {
    use oracle_report::{is_category_lexically_feasible, RELATED_CATEGORY_BITS};
    use ygo_psct_core::gist::extract_card_gist;
    use ygo_psct_core::types::EngineCategory;

    let doc = compile_card(card, Some(index));
    let steps_ref = doc.all_visual_steps();
    let steps: Vec<_> = steps_ref.into_iter().cloned().collect();
    let gist = extract_card_gist(card, &doc, &steps);
    let masks = extract_card_oracle_masks(card, &doc, &gist);

    if let Some(rep_bit) = expected_rep_bit {
        let has_rep = if rep_bit.intersects(RELATED_CATEGORY_BITS) {
            masks.full_doc.contains(rep_bit)
        } else {
            masks.active_res.contains(rep_bit)
        };
        assert!(
            has_rep,
            "Golden {label} card {} ({}) missed its representative bit {:?}",
            card.id, card.name, rep_bit
        );
    }

    for &(bit, sys_id, name) in EngineCategory::ALL_BITS {
        if oracle.category.contains(bit)
            && !is_cdb_quirk_allowlisted(card.id, bit)
            && is_category_lexically_feasible(card, &doc, bit)
        {
            let has_tp = if bit.intersects(RELATED_CATEGORY_BITS) {
                masks.full_doc.contains(bit)
            } else {
                masks.active_res.contains(bit)
            };
            assert!(
                has_tp,
                "Golden {label} card {} ({}) missed feasible CDB bit !system {} ({})",
                card.id, card.name, sys_id, name
            );
        }
    }
}

#[test]
fn tier1_cdb_engine_oracle_and_psct_cohort_invariants() {
    use ygo_psct_core::gist::{extract_card_gist, RulingCallout};
    use ygo_psct_core::types::{EngineCategory, PsctCohort};

    let index = CardIndex::try_cached_full_corpus_index().expect("deserialize cards-index.bin");
    std::thread::scope(|s| {
        s.spawn(|| verify_popularity_sidecar_full_corpus(index));
        s.spawn(|| {
            verify_full_14k_corpus_quote_integrity_mentions_and_move_reason_invariants(index)
        });
    });
    let cdb_oracle = load_cached_cdb_oracle();
    assert!(cdb_oracle.len() >= 14_000);

    // 1. Parallel compile & evaluate across the corpus via shared oracle_report engine:
    let total = evaluate_corpus_oracle_report(index, cdb_oracle, &ReportEvalOptions::default());

    for card in index.cards() {
        assert_eq!(index.card_psct_cohort(card.id), card.psct_cohort());
    }
    assert_eq!(
        total.persisted_cohort_count, total.total_corpus_cards,
        "100% of cards in cards-index.bin must have persisted PsctCohort metadata"
    );
    assert!(
        total.cohort_counts[PsctCohort::ModernPsct as usize] >= 10_703,
        "Expected >= 10,703 ModernPsct cards, got {}",
        total.cohort_counts[PsctCohort::ModernPsct as usize]
    );
    assert!(
        total.cohort_counts[PsctCohort::EarlyPsct as usize] >= 1_598,
        "Expected >= 1,598 EarlyPsct cards, got {}",
        total.cohort_counts[PsctCohort::EarlyPsct as usize]
    );
    assert!(
        total.cohort_counts[PsctCohort::LegacyPrePsct as usize] >= 1_838,
        "Expected >= 1,838 LegacyPrePsct cards, got {}",
        total.cohort_counts[PsctCohort::LegacyPrePsct as usize]
    );

    // Verify canonical cohort examples:
    // Ash Blossom (14558127) -> ModernPsct
    assert_eq!(
        index.card_psct_cohort(14558127),
        PsctCohort::ModernPsct,
        "Ash Blossom must be ModernPsct"
    );
    // Invader of the Throne (3056267, 'FLIP: Select 1 monster on your opponent's side of the field...') -> LegacyPrePsct
    assert_eq!(
        index.card_psct_cohort(3056267),
        PsctCohort::LegacyPrePsct,
        "Invader of the Throne must be LegacyPrePsct"
    );

    // 2. Enforce Exhaustive Variant Coverage Invariants across the Corpus:
    assert_eq!(
        total.action_kinds_mask.count_ones(),
        16,
        "Expected all 16 ActionKind variants across corpus, got mask 0b{:016b}",
        total.action_kinds_mask
    );
    assert_eq!(
        total.move_reasons_mask.count_ones(),
        15,
        "Expected all 15 MoveReason variants (including Equip & Excavate) across corpus, got mask 0b{:015b}",
        total.move_reasons_mask
    );
    assert!(
        total.sub_details_mask.count_ones() >= 48,
        "Expected >= 48 SubActionDetail variants across corpus, got {}",
        total.sub_details_mask.count_ones()
    );
    assert_eq!(
        total.role_tags_mask.count_ones(),
        49,
        "Expected all 49 TacticalRoleTag variants across corpus, got {}",
        total.role_tags_mask.count_ones()
    );
    assert_eq!(
        total.callouts_mask.count_ones(),
        17,
        "Expected all 17 RulingCallout variants across corpus, got {}",
        total.callouts_mask.count_ones()
    );
    assert_eq!(
        total.windows_mask.count_ones(),
        9,
        "Expected all 9 RecipeWindow variants across corpus, got {}",
        total.windows_mask.count_ones()
    );

    // 3. Enforce Cross-Pass, Structural, Coarse-Family, 32 Fine-Bit, and Pass-Attributed Ratchet Watermarks:
    assert!(
        total.cross_pass_checked >= 10_000,
        "Expected >= 10,000 ModernPsct cards evaluated for cross-pass consistency, got {}",
        total.cross_pass_checked
    );
    assert!(total.structural_extra_deck_checked >= 1_800);
    assert!(total.structural_pendulum_checked >= 330);
    assert!(total.structural_spsummon_checked >= 220);
    assert!(total.structural_prompt_checked >= 7_300);
    total.assert_all_watermarks();

    // Verify datas.alias rule-alias ("always treated as") & conditional-alias ("name becomes") cross-checks:
    for (alias_card_id, expected_target_id) in [
        (295517u32, 22702055u32),   // A Legendary Ocean -> Umi
        (91932350u32, 76812113u32), // Harpie Lady 1 -> Harpie Lady
        (80316585u32, 76812113u32), // Cyber Harpie Lady -> Harpie Lady
    ] {
        let oracle = cdb_oracle.get(&alias_card_id).expect("alias card in CDB");
        assert_eq!(oracle.alias, expected_target_id);
        let card = index.get_card(alias_card_id).expect("alias card in index");
        assert_eq!(card.canonical_id(), expected_target_id);
        let doc = compile_card(card, Some(index));
        let steps_ref = doc.all_visual_steps();
        let steps: Vec<_> = steps_ref.into_iter().cloned().collect();
        let gist = extract_card_gist(card, &doc, &steps);
        assert!(
            gist.callouts
                .iter()
                .any(|c| matches!(c, RulingCallout::AlwaysTreatedAs { .. })),
            "Rule-aliased card {} ({}) must emit RulingCallout::AlwaysTreatedAs",
            card.id,
            card.name
        );
    }
    let core_card = index.get_card(23893227).expect("Cyber Dragon Core");
    let core_doc = compile_card(core_card, Some(index));
    let core_steps: Vec<_> = core_doc.all_visual_steps().into_iter().cloned().collect();
    let core_gist = extract_card_gist(core_card, &core_doc, &core_steps);
    assert!(
        core_gist
            .callouts
            .iter()
            .any(|c| matches!(c, RulingCallout::ConditionalAlias { .. })),
        "Cyber Dragon Core must emit RulingCallout::ConditionalAlias"
    );

    // 4. Enforce CdbQuirk Allowlist Integrity & Layer 2 100% Golden Conformance Set:
    for quirk in CDB_QUIRK_ALLOWLIST {
        assert!(
            !quirk.reason.trim().is_empty(),
            "CdbQuirk for {} must document a non-empty reason",
            quirk.card_id
        );
        assert!(
            cdb_oracle.contains_key(&quirk.card_id),
            "CdbQuirk card {} must exist in data/cards.cdb",
            quirk.card_id
        );
    }

    for &card_id in REPRESENTATIVE_CORPUS_CARD_IDS {
        let Some(card) = index.get_card(card_id) else {
            continue;
        };
        let Some(oracle) = cdb_oracle.get(&card.id) else {
            continue;
        };
        assert_golden_card_oracle_bits(card, index, oracle, None, "representative_corpus_slice");
    }

    assert_eq!(GOLDEN_MODERN_PSCT_REPRESENTATIVES.len(), 32);
    for (bit_idx, &(card_id, expected_name, expected_bit)) in
        GOLDEN_MODERN_PSCT_REPRESENTATIVES.iter().enumerate()
    {
        assert_eq!(expected_bit, EngineCategory::ALL_BITS[bit_idx].0);
        let card = index.get_card(card_id).unwrap_or_else(|| {
            panic!("Golden representative {card_id} ({expected_name}) in index")
        });
        assert_eq!(card.psct_cohort(), PsctCohort::ModernPsct);
        let oracle = cdb_oracle
            .get(&card_id)
            .expect("Golden representative in CDB oracle");
        assert!(
            oracle.category.contains(expected_bit),
            "Golden representative {} ({}) must have CDB bit {:?}",
            card.id,
            card.name,
            expected_bit
        );
        assert_golden_card_oracle_bits(
            card,
            index,
            oracle,
            Some(expected_bit),
            "ModernPsct representative",
        );
    }

    // 8. Verify oracle-report summary metrics, clusters, filters, watermark generator, and HTML output contract:
    //    (Evaluated in-memory on the already-computed report so zero extra corpus passes or disk writes happen.)
    assert!(total.overall_feasible_compliance_bps() >= 9850);
    assert!(total.full_card_compliance_pct() > 97.5);
    assert!(total.cross_pass_sync_rate_pct() > 99.5);
    assert!(total.structural_conformance_pct() > 97.0);

    let summary_md = render_summary_markdown(&total, false);
    let summary_lines = summary_md.lines().count();
    assert!(
        (25..=55).contains(&summary_lines),
        "Default --summary output must be concise (~35-45 lines), got {summary_lines} lines:\n{summary_md}"
    );
    for required_summary_token in [
        "Overall Feasible Bit Compliance",
        "Full-Card Oracle Compliance",
        "Cross-Pass Internal Sync Rate",
        "Structural & Prompt Conformance",
        "Cohort Distribution",
        "Top Highest-ROI Next Targets",
    ] {
        assert!(
            summary_md.contains(required_summary_token),
            "Executive summary must contain '{required_summary_token}'"
        );
    }

    let all_bits_md = render_summary_markdown(&total, true);
    assert!(
        all_bits_md.lines().count() >= summary_lines + 12,
        "--all-bits summary must include all 32 EngineCategory bits"
    );
    for sys_id in 1100..=1131 {
        assert!(
            all_bits_md.contains(&format!("| `{sys_id}` |")),
            "--all-bits summary must contain row for !system {sys_id}"
        );
    }

    let clusters = build_pattern_clusters(&total);
    assert!(
        !clusters.actionable_fn_clusters.is_empty(),
        "Expected non-empty actionable_fn_clusters"
    );
    let total_cross_pass_gaps = total.cross_pass_clause_to_gist_gaps
        + total.cross_pass_cost_to_callout_gaps
        + total.cross_pass_step_to_gist_gaps;
    assert_eq!(
        clusters.cross_pass_clusters.is_empty(),
        total_cross_pass_gaps == 0,
        "cross_pass_clusters emptiness must match total cross-pass gap count ({total_cross_pass_gaps})"
    );
    let cluster_md = render_cluster_markdown(&total, None, None, None);
    assert!(cluster_md.contains("Actionable FN Pattern Clusters"));
    assert!(cluster_md.contains("Cross-Pass Internal Sync Gap Clusters"));

    // Verify surgical CLI flag parsing & filtering (--pass, --bit, --gap, --limit):
    assert_eq!(
        parse_bit_query("SEND_TO_DECK").unwrap(),
        EngineCategory::SEND_TO_DECK
    );
    assert_eq!(
        parse_bit_query("1106").unwrap(),
        EngineCategory::SEND_TO_DECK
    );
    assert!(parse_bit_query("negate")
        .unwrap()
        .contains(EngineCategory::NEGATE_ACTIVATION | EngineCategory::NEGATE_EFFECT));

    let cli_pass3a = ReportCliArgs::parse_from_args([
        "oracle-report",
        "--pass",
        "3a",
        "--bit",
        "TOKEN_RELATED",
        "--limit",
        "1",
    ])
    .expect("parse --pass 3a --bit TOKEN_RELATED --limit 1");
    assert_eq!(cli_pass3a.pass_filter, Some(DiagnosticPass::Pass3aNerQuery));
    assert_eq!(cli_pass3a.bit_filter, Some(EngineCategory::TOKEN_RELATED));
    assert_eq!(cli_pass3a.limit, 1);

    let pass3a_records = filter_card_records(&total, &cli_pass3a);
    assert!(!pass3a_records.is_empty());
    for rec in &pass3a_records {
        assert!(rec
            .actionable_fns
            .iter()
            .any(|f| f.pass == DiagnosticPass::Pass3aNerQuery
                && f.bit == EngineCategory::TOKEN_RELATED));
    }
    let slice_md = render_card_slices_markdown(&pass3a_records, cli_pass3a.limit, false);
    assert!(slice_md.contains("Showing `1` of"));
    assert!(slice_md.contains("Pass 2 (Clauses)"));
    assert!(slice_md.contains("Pass 3B (VisualSteps)"));
    assert!(slice_md.contains("Pass 4 (CardGist)"));

    let cli_html_uncorrob = ReportCliArgs::parse_from_args([
        "oracle-report",
        "--cohort",
        "all",
        "--include-uncorroborated",
        "--max-cards",
        "800",
        "--html",
        "target/oracle-report/full-audit.html",
    ])
    .expect("parse --cohort all --include-uncorroborated --max-cards 800 --html");
    assert!(!cli_html_uncorrob.has_explicit_slice_query());
    assert!(
        !cli_html_uncorrob.has_slice_filters(),
        "--include-uncorroborated with --html must not trigger stdout card slices"
    );

    let cli_gap_step =
        ReportCliArgs::parse_from_args(["oracle-report", "--gap", "step", "--limit", "3"])
            .expect("parse --gap step --limit 3");
    assert_eq!(cli_gap_step.gap_filter, Some(GapFilter::Step));
    assert_eq!(cli_gap_step.cohort_filter, CohortFilter::Modern);
    let step_gap_records = filter_card_records(&total, &cli_gap_step);
    assert_eq!(
        step_gap_records.len(),
        total.cross_pass_step_to_gist_gaps,
        "--gap step filter must match cross_pass_step_to_gist_gaps"
    );
    let cli_gap_clause =
        ReportCliArgs::parse_from_args(["oracle-report", "--gap", "clause", "--limit", "3"])
            .expect("parse --gap clause --limit 3");
    assert_eq!(cli_gap_clause.gap_filter, Some(GapFilter::Clause));
    let clause_gap_records = filter_card_records(&total, &cli_gap_clause);
    assert_eq!(
        clause_gap_records.len(),
        total.cross_pass_clause_to_gist_gaps.min(3),
        "--gap clause --limit 3 must match cross_pass_clause_to_gist_gaps capped at 3"
    );

    // Verify watermark code generation & 4-space indentation:
    let wm_rust = render_updated_watermarks_rust(&total);
    assert!(wm_rust.contains("pub const COARSE_FAMILY_WATERMARKS: [CategoryWatermark; 4]"));
    assert!(wm_rust.contains("pub const FINE_BIT_WATERMARKS: [CategoryWatermark; 32]"));
    assert!(
        wm_rust.contains("pub const PASS_ACTIONABLE_FN_WATERMARKS: [(DiagnosticPass, usize); 5]")
    );
    assert!(
        wm_rust
            .contains("\n    CategoryWatermark {\n        category: EngineCategory::ANY_DESTROY,"),
        "Generated watermarks must preserve 4-space indentation on CategoryWatermark entries"
    );
    assert!(
        wm_rust.contains("\n    (DiagnosticPass::Pass1Splitter, 0),"),
        "Generated watermarks must preserve 4-space indentation on PASS_ACTIONABLE_FN_WATERMARKS entries"
    );

    // Verify self-contained HTML dashboard structure (no external CDN calls, interactive filters & matrix):
    let html_doc = render_html_dashboard(&total, &ReportCliArgs::default());
    assert!(html_doc.starts_with("<!DOCTYPE html>"));
    assert!(!html_doc.contains("https://cdn."));
    assert!(!html_doc.contains("http://"));
    for required_html_id in [
        "id=\"headline-kpis\"",
        "id=\"pattern-clusters\"",
        "id=\"compliance-matrix\"",
        "id=\"inspector-toolbar\"",
        "id=\"search-input\"",
        "id=\"filter-pass\"",
        "id=\"filter-bit\"",
        "id=\"filter-gap\"",
        "id=\"filter-status\"",
        "id=\"inspector-list\"",
        "data-cluster-id=\"",
        "data-cluster-gap=\"structural\"",
        "data-matrix-bit=\"1100,1101\"",
        "data-matrix-bit=\"1102,1103,1104\"",
        "data-matrix-bit=\"1105,1109\"",
        "data-matrix-bit=\"1116,1117\"",
        "data-card-id=\"18832779\"",
        "data-fn-bits=\"1101\" data-fn-pass-bits=\"3b:1101\"",
    ] {
        assert!(
            html_doc.contains(required_html_id),
            "Self-contained HTML dashboard must contain {required_html_id}"
        );
    }
    assert!(
        !html_doc.contains("<strong>Samples:</strong> `"),
        "HTML cluster card samples must not contain raw Markdown backticks"
    );

    // Verify post-2011 / Series 10-12 / Series 8-9 PSCT cohort classification & standalone effect compilation:
    for modern_id in [
        17749468, // Azamina (2025)
        20011655, // Beast of Talwar - The Sword Summit (2025)
        70095046, // Clear Vicious Knight (2025)
        8910240,  // Rose Papillon (2023)
        67248304, // Reverse Jar (2022)
        82243738, // Angel O1 (2020)
        67744384, // Tindangle Protector (2017)
    ] {
        let card = index.get_card(modern_id).expect("modern card present");
        assert_eq!(
            card.psct_cohort(),
            PsctCohort::ModernPsct,
            "{modern_id} ({}) must be classified as ModernPsct",
            card.name
        );
    }
    for early_id in [
        27279764, // Apoqliphort Towers
        33698022, // Black Rose Moonlight Dragon
        56619314, // D/D/D Dragon King Pendragon
        23979249, // Bujin Arasuda
        9418365,  // Bujin Hirume
    ] {
        let card = index.get_card(early_id).expect("early psct card present");
        assert_eq!(
            card.psct_cohort(),
            PsctCohort::EarlyPsct,
            "{early_id} ({}) must be classified as EarlyPsct",
            card.name
        );
    }

    // Verify Cold Feet (40383551) and Linkerbell (54635100) compile standalone "You cannot ..." into NumberedEffect + EffectRecipe:
    for eff_id in [40383551u32, 54635100] {
        let card = index.get_card(eff_id).expect("card present");
        let doc = compile_card(card, Some(index));
        assert!(
            doc.all_blocks()
                .any(|b| matches!(b, Block::NumberedEffect { .. })),
            "{eff_id} ({}) must contain a Block::NumberedEffect",
            card.name
        );
        let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = extract_card_gist(card, &doc, &steps);
        assert!(
            !gist.recipes.is_empty(),
            "{eff_id} ({}) must produce a non-empty recipes list",
            card.name
        );
    }

    // Verify genuine VisualStep / AST extraction for Gamble, Replacement Banish, Non-Effect, and Prohibition cards:
    for gamble_id in [37812118u32, 11808215, 35772782, 86767655] {
        let card = index.get_card(gamble_id).expect("gamble card present");
        let doc = compile_card(card, Some(index));
        assert!(
            doc.all_visual_steps()
                .iter()
                .any(|st| st.action == ActionKind::RollOrCoin),
            "{gamble_id} ({}) must emit ActionKind::RollOrCoin in VisualSteps",
            card.name
        );
    }
    for banish_id in [61528025u32, 94853057, 81674782, 31849106, 7608148] {
        let card = index.get_card(banish_id).expect("banish card present");
        let doc = compile_card(card, Some(index));
        assert!(
            doc.all_visual_steps()
                .iter()
                .any(|st| st.move_reason == Some(MoveReason::Banish)),
            "{banish_id} ({}) must emit MoveReason::Banish in VisualSteps",
            card.name
        );
    }
    let quiet_life = index.get_card(31980955).expect("Quiet Life present");
    let ql_doc = compile_card(quiet_life, Some(index));
    let ql_steps: Vec<_> = ql_doc.all_visual_steps().into_iter().cloned().collect();
    let ql_gist = extract_card_gist(quiet_life, &ql_doc, &ql_steps);
    let ql_masks = extract_card_oracle_masks(quiet_life, &ql_doc, &ql_gist);
    assert!(
        !ql_masks.full_doc.contains(EngineCategory::SPECIAL_SUMMON),
        "Prohibition floodgate Quiet Life (31980955) must not be falsely credited with SPECIAL_SUMMON"
    );

    // Defect 1: Verify `ygo-psct-core` has zero `referenced_mechanics` side-channel fields,
    // and Pass 3B genuinely extracts `(This is treated as a <Mechanic> Summon.)` and material-extension mechanics:
    let core_types_rs =
        std::fs::read_to_string(repo_root().join("crates/ygo-psct-core/src/types.rs"))
            .expect("read types.rs");
    let core_parser_rs =
        std::fs::read_to_string(repo_root().join("crates/ygo-psct-core/src/parser.rs"))
            .expect("read parser.rs");
    assert!(
        !core_types_rs.contains("referenced_mechanics")
            && !core_parser_rs.contains("extract_sentence_referenced_mechanics"),
        "ygo-psct-core must not contain oracle-reporting referenced_mechanics side-channel fields"
    );
    for (card_id, expected_mech) in [
        (76794549u32, ygo_psct_core::types::SummonMechanic::Fusion), // Astrograph Sorcerer
        (63748694, ygo_psct_core::types::SummonMechanic::Xyz),       // Gunkan Suship Shari Red
        (61496006, ygo_psct_core::types::SummonMechanic::Xyz),       // Abyss Shark
    ] {
        let card = index.get_card(card_id).expect("card in index");
        let doc = compile_card(card, Some(index));
        assert!(
            doc.all_visual_steps()
                .iter()
                .any(|st| st.summon_mechanic == expected_mech),
            "{card_id} ({}) must extract {:?} on a VisualStep in Pass 3B",
            card.name,
            expected_mech
        );
    }

    // Defect 2: Verify replacement floodgates, material-disposition clauses, and maintenance "but ..." sentences
    // do not get false `is_removal = true`, `NonTargetingRemoval`, or bogus `"Banish 1"` / `"Destroy 1"` recipes:
    for floodgate_id in [
        61528025u32, // Banisher of the Light
        94853057,    // Banisher of the Radiance
        81674782,    // Dimensional Fissure
        31849106,    // Different Dimension Ground
        30241314,    // Macro Cosmos
        91800273,    // Dimension Shifter
        58481572,    // Masked HERO Dark Law
        92519087,    // Virtual World Kyubi - Shenshen
        46502744,    // Retaliating "C"
    ] {
        let card = index
            .get_card(floodgate_id)
            .expect("floodgate card in index");
        let doc = compile_card(card, Some(index));
        for sent in doc.all_sentences() {
            for sub in &sent.resolution.sub_clauses {
                if sub.is_floodgate {
                    for st in &sub.visual_steps {
                        assert!(
                            !st.is_removal,
                            "Floodgate sub-clause step on {} ({}) must not set is_removal = true",
                            card.id, card.name
                        );
                    }
                }
            }
        }
    }
    for non_removal_id in [
        61528025u32, // Banisher of the Light
        94853057,    // Banisher of the Radiance
        81674782,    // Dimensional Fissure
        31849106,    // Different Dimension Ground
        30241314,    // Macro Cosmos
        91800273,    // Dimension Shifter
        92519087,    // Virtual World Kyubi - Shenshen
        46502744,    // Retaliating "C"
        72302403,    // Swords of Revealing Light
        84808313,    // Big Evolution Pill
        20720928,    // Metaphys Factor
        93130021,    // Victory Viper XX03
    ] {
        let card = index.get_card(non_removal_id).expect("card in index");
        let doc = compile_card(card, Some(index));
        let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = extract_card_gist(card, &doc, &steps);
        assert!(
            !gist
                .role_mask
                .contains(ygo_psct_core::gist::TacticalRoleTag::NonTargetingRemoval),
            "{non_removal_id} ({}) must not be falsely tagged with NonTargetingRemoval",
            card.name
        );
    }
    let shifter = index.get_card(91800273).expect("Dimension Shifter");
    let shifter_doc = compile_card(shifter, Some(index));
    let shifter_steps: Vec<_> = shifter_doc
        .all_visual_steps()
        .into_iter()
        .cloned()
        .collect();
    let shifter_gist = extract_card_gist(shifter, &shifter_doc, &shifter_steps);
    assert_eq!(
        shifter_gist.recipes[0].summary,
        "Send self from hand -> GY → Banish"
    );
    let retaliating = index.get_card(46502744).expect("Retaliating C");
    let ret_doc = compile_card(retaliating, Some(index));
    let ret_steps: Vec<_> = ret_doc.all_visual_steps().into_iter().cloned().collect();
    let ret_gist = extract_card_gist(retaliating, &ret_doc, &ret_steps);
    assert_eq!(ret_gist.recipes[0].summary, "SS self");
    let fantasy_magic = index
        .get_card(87390798)
        .expect("Abyss Script - Fantasy Magic");
    let fm_doc = compile_card(fantasy_magic, Some(index));
    let fm_steps: Vec<_> = fm_doc.all_visual_steps().into_iter().cloned().collect();
    let fm_gist = extract_card_gist(fantasy_magic, &fm_doc, &fm_steps);
    assert!(
        !fm_gist.recipes[0].summary.contains("Destroy"),
        "87390798 ({}) must not emit a bogus Destroy step from 'that battles it, but is not destroyed': {}",
        fantasy_magic.name,
        fm_gist.recipes[0].summary
    );
    for synchro_mat_id in [20050865u32, 25148255] {
        let card = index.get_card(synchro_mat_id).expect("card in index");
        let doc = compile_card(card, Some(index));
        let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = extract_card_gist(card, &doc, &steps);
        assert!(
            !gist.recipes[0].summary.contains("Banish"),
            "{synchro_mat_id} ({}) must not emit bogus Banish step in recipe: {}",
            card.name,
            gist.recipes[0].summary
        );
    }

    // Defect 3: Verify `extract_card_oracle_masks` does not smear coarse `TacticalRoleTag` unions into `full_doc`:
    let arrival = index
        .get_card(11738489)
        .expect("The Arrival Cyberse @Ignister");
    let arrival_doc = compile_card(arrival, Some(index));
    let arrival_steps: Vec<_> = arrival_doc
        .all_visual_steps()
        .into_iter()
        .cloned()
        .collect();
    let arrival_gist = extract_card_gist(arrival, &arrival_doc, &arrival_steps);
    let arrival_masks = extract_card_oracle_masks(arrival, &arrival_doc, &arrival_gist);
    assert!(arrival_masks
        .full_doc
        .contains(EngineCategory::DESTROY_MONSTER));
    assert!(
        !arrival_masks.full_doc.intersects(
            EngineCategory::DESTROY_ST
                | EngineCategory::BANISH
                | EngineCategory::SEND_TO_HAND
                | EngineCategory::SEND_TO_DECK
        ),
        "TargetingRemoval on 11738489 must not smear DESTROY_ST/BANISH/SEND_TO_HAND/SEND_TO_DECK into full_doc"
    );
    let buzzsaw = index.get_card(7150545).expect("Buzzsaw Shark");
    let buzz_doc = compile_card(buzzsaw, Some(index));
    let buzz_steps: Vec<_> = buzz_doc.all_visual_steps().into_iter().cloned().collect();
    let buzz_gist = extract_card_gist(buzzsaw, &buzz_doc, &buzz_steps);
    let buzz_masks = extract_card_oracle_masks(buzzsaw, &buzz_doc, &buzz_gist);
    assert!(buzz_masks.full_doc.contains(EngineCategory::XYZ_RELATED));
    assert!(
        !buzz_masks.full_doc.intersects(
            EngineCategory::FUSION_RELATED
                | EngineCategory::RITUAL_RELATED
                | EngineCategory::SYNCHRO_RELATED
                | EngineCategory::LINK_RELATED
        ),
        "is_material_extension on 7150545 must not smear Fusion/Ritual/Synchro/Link into full_doc"
    );
}

#[test]
fn ratchet_watermark_and_pass_diagnostic_clustering_contract() {
    use ygo_psct_core::types::{
        classify_psct_cohort, CardType, EngineCategory, PsctCohort, PSCT_DEBUT_DATE_DAYS,
        SERIES10_DEBUT_DATE_DAYS,
    };

    // 1. Verify EngineCategory 32-bit coverage (!system 1100..1131) & Coarse Family masks:
    assert_eq!(EngineCategory::ALL_BITS.len(), 32);
    let mut union_bits = 0u32;
    for (idx, &(bit, sys_id, label)) in EngineCategory::ALL_BITS.iter().enumerate() {
        assert_eq!(bit.bits(), 1u32 << idx);
        assert_eq!(sys_id, 1100 + idx as u16);
        assert_eq!(bit.display_name(), label);
        assert_eq!(bit.system_id(), Some(sys_id));
        assert_eq!(EngineCategory::from_system_id(sys_id), Some(bit));
        assert!(!bit.const_ident().is_empty());
        assert_eq!(EngineCategory::from_name(bit.const_ident()), Some(bit));
        union_bits |= bit.bits();
    }
    assert_eq!(union_bits, u32::MAX);
    assert_eq!(EngineCategory::empty().format_bits(), "None");
    assert_eq!(
        (EngineCategory::SEND_TO_DECK | EngineCategory::NEGATE_EFFECT).format_bits(),
        "Send to Deck(1106), Negate Effect(1117)"
    );
    assert_eq!(
        EngineCategory::ANY_DESTROY,
        EngineCategory::DESTROY_MONSTER | EngineCategory::DESTROY_ST
    );
    assert_eq!(
        EngineCategory::ANY_TO_GY,
        EngineCategory::DESTROY_DECK | EngineCategory::DESTROY_HAND | EngineCategory::SEND_TO_GY
    );
    assert_eq!(
        EngineCategory::ANY_TO_HAND,
        EngineCategory::SEND_TO_HAND | EngineCategory::SEARCH
    );
    assert_eq!(
        EngineCategory::ANY_NEGATE,
        EngineCategory::NEGATE_ACTIVATION | EngineCategory::NEGATE_EFFECT
    );

    // 2. Verify PsctCohort boundary conditions (Normal monsters, LegacyPrePsct markers, EarlyPsct vs ModernPsct):
    assert_eq!(
        classify_psct_cohort(
            CardType::MONSTER | CardType::NORMAL,
            "A ferocious dragon with a deadly attack.",
            100,
            100,
            false,
        ),
        PsctCohort::ModernPsct
    );
    assert_eq!(
        classify_psct_cohort(
            CardType::MONSTER | CardType::EFFECT | CardType::FLIP,
            "FLIP: Select 1 monster on your opponent's side of the field and switch control of it with this card.",
            200,
            200,
            true,
        ),
        PsctCohort::LegacyPrePsct
    );
    assert_eq!(
        classify_psct_cohort(
            CardType::SPELL,
            "Target 1 monster in your Graveyard; Special Summon it.",
            PSCT_DEBUT_DATE_DAYS + 100,
            PSCT_DEBUT_DATE_DAYS + 100,
            true,
        ),
        PsctCohort::EarlyPsct
    );
    assert_eq!(
        classify_psct_cohort(
            CardType::SPELL,
            "Target 1 monster in your GY; Special Summon it.",
            SERIES10_DEBUT_DATE_DAYS + 10,
            SERIES10_DEBUT_DATE_DAYS + 10,
            true,
        ),
        PsctCohort::ModernPsct
    );

    // 3. Verify Pass-Attributed Diagnostic Clustering & Ratchet Regression Panic Contract:
    let wm = CategoryWatermark {
        category: EngineCategory::DESTROY_MONSTER,
        name: "Destroy Monster (!system 1100)",
        min_tp: 930,
        max_actionable_fn: 2,
        min_recall_bps: 9978,
    };
    let diagnostics = PassDiagnostics {
        counts: [0, 1, 1, 1, 0],
        examples: [
            vec![],
            vec![(
                88581108,
                "True King of All Calamities".to_string(),
                "Destroy Monster",
            )],
            vec![(8102334, "Gate Blocker".to_string(), "Counter-related")],
            vec![(74294676, "Evolzar Laggia".to_string(), "Destroy Monster")],
            vec![],
        ],
    };
    // Passing watermark must not panic
    assert_category_watermark(&wm, 930, 2, &diagnostics);

    // Regressing watermark (ActionableFN = 3 > max 2) must panic with Pass-Attributed Diagnostic Cluster
    let err = std::panic::catch_unwind(|| {
        assert_category_watermark(&wm, 929, 3, &diagnostics);
    })
    .expect_err("Watermark regression must panic");
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .unwrap_or("");
    for expected_token in [
        "Oracle ratchet regression on 'Destroy Monster (!system 1100)'",
        "Pass 1 (splitter.rs)",
        "Pass 2 (parser.rs): 1 Actionable FN(s)",
        "88581108 (True King of All Calamities)",
        "Pass 3A (ner.rs/query.rs): 1 Actionable FN(s)",
        "Pass 3B (visualizer.rs): 1 Actionable FN(s)",
        "74294676 (Evolzar Laggia)",
        "Pass 4 (gist.rs): 0 Actionable FN(s)",
    ] {
        assert!(
            msg.contains(expected_token),
            "Ratchet failure message must contain '{expected_token}', got:\n{msg}"
        );
    }
}

mod tests {
    use oracle_report::*;
    use ygo_psct_core::types::EngineCategory;

    fn cached_modern_lua_zone_report() -> &'static LuaZoneOracleReport {
        static CACHED_MODERN_LUA_ZONE_REPORT: std::sync::OnceLock<LuaZoneOracleReport> =
            std::sync::OnceLock::new();
        CACHED_MODERN_LUA_ZONE_REPORT.get_or_init(|| {
            let index = ygo_psct_core::db::CardIndex::try_cached_full_corpus_index()
                .expect("deserialize cards-index.bin");
            evaluate_lua_zone_oracle_report(
                index,
                &default_lua_scripts_dir(),
                &ReportEvalOptions::default(),
            )
        })
    }

    #[test]
    fn clap_cli_parser_handles_composable_flags_and_defaults() {
        let default_args =
            ReportCliArgs::parse_from_args(["oracle-report"]).expect("default cli args");
        assert_eq!(default_args.cohort_filter, CohortFilter::Modern);
        assert_eq!(default_args.limit, 10);
        assert_eq!(default_args.max_cards, 400);
        assert!(!default_args.has_slice_filters());

        let slice_args = ReportCliArgs::parse_from_args([
            "oracle-report",
            "--pass",
            "3b",
            "--bit",
            "1106",
            "--gap",
            "step",
            "--cohort",
            "early",
            "--include-uncorroborated",
            "--limit",
            "5",
        ])
        .expect("parse slice cli args");
        assert_eq!(
            slice_args.pass_filter,
            Some(DiagnosticPass::Pass3bVisualizer)
        );
        assert_eq!(slice_args.bit_filter, Some(EngineCategory::SEND_TO_DECK));
        assert_eq!(slice_args.gap_filter, Some(GapFilter::Step));
        assert_eq!(slice_args.cohort_filter, CohortFilter::Early);
        assert!(slice_args.include_uncorroborated);
        assert_eq!(slice_args.limit, 5);
        assert!(slice_args.has_slice_filters());
    }

    #[test]
    fn askama_diagnostic_cluster_template_renders_without_html_escaping() {
        let mut diag = PassDiagnostics::default();
        diag.counts[DiagnosticPass::Pass2Parser as usize] = 1;
        diag.examples[DiagnosticPass::Pass2Parser as usize].push((
            88581108,
            "True King of All Calamities".to_string(),
            "Destroy Monster",
        ));
        let rendered = format_pass_diagnostic_cluster(&diag);
        assert!(rendered.contains("Pass 2 (parser.rs): 1 Actionable FN(s)"));
        assert!(rendered.contains("* [Destroy Monster] 88581108 (True King of All Calamities)"));
    }

    #[test]
    fn non_modern_cohort_summary_and_clusters_avoid_modern_watermark_false_regressions() {
        use ygo_psct_core::types::{CardType, PsctCohort};

        let mut report = OracleComplianceReport {
            options: ReportEvalOptions {
                cohort_filter: CohortFilter::Early,
                include_uncorroborated: false,
            },
            total_corpus_cards: 14_139,
            persisted_cohort_count: 14_139,
            cohort_counts: [10_447, 1_410, 2_282],
            cohort_evaluated_cards: 1_410,
            cohort_cards_with_cdb_tags: 1_100,
            cohort_cards_zero_actionable_fn: 1_099,
            cohort_total_cards_zero_actionable_fn: 1_409,
            action_kinds_mask: 0xFFFF,
            move_reasons_mask: 0x7FFF,
            sub_details_mask: u64::MAX,
            role_tags_mask: u64::MAX,
            callouts_mask: 0x1_FFFF,
            windows_mask: 0x1FF,
            cross_pass_checked: 1_410,
            cross_pass_zero_gap_cards: 1_409,
            cross_pass_clause_to_gist_gaps: 0,
            cross_pass_cost_to_callout_gaps: 0,
            cross_pass_step_to_gist_gaps: 1,
            structural_extra_deck_checked: 100,
            structural_extra_deck_gaps: 1,
            structural_pendulum_checked: 10,
            structural_pendulum_gaps: 0,
            structural_spsummon_checked: 20,
            structural_spsummon_gaps: 0,
            structural_prompt_checked: 800,
            structural_prompt_gaps: 0,
            tp_bits: [10; 32],
            actionable_fn_bits: [0; 32],
            uncorroborated_cdb_bits: [0; 32],
            tp_families: [25; 4],
            actionable_fn_families: [0; 4],
            pass_diagnostics: PassDiagnostics::default(),
            card_records: Vec::new(),
        };
        // Only bit 6 (Send to Deck, !system 1106) has 1 Actionable FN in EarlyPsct:
        report.actionable_fn_bits[6] = 1;
        report.pass_diagnostics.counts[DiagnosticPass::Pass3bVisualizer as usize] = 1;
        report.card_records.push(CardComplianceRecord {
            card_id: 96915510,
            card_name: "Crealtar, the Impcantation Originator".to_string(),
            desc: "Sample text".to_string(),
            cohort: PsctCohort::EarlyPsct,
            card_type: CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            cdb_category: EngineCategory::SEND_TO_DECK | EngineCategory::NEGATE_EFFECT,
            masks: CardOracleMasks {
                active_res: EngineCategory::NEGATE_EFFECT,
                full_doc: EngineCategory::NEGATE_EFFECT,
                gist_cat: EngineCategory::NEGATE_EFFECT,
            },
            matched_tp_mask: EngineCategory::NEGATE_EFFECT,
            actionable_fn_mask: EngineCategory::SEND_TO_DECK,
            uncorroborated_mask: EngineCategory::BANISH,
            allowlisted_quirk_mask: EngineCategory::empty(),
            actionable_fns: vec![ActionableFnDetail {
                bit_index: 6,
                bit: EngineCategory::SEND_TO_DECK,
                sys_id: 1106,
                bit_name: "Send to Deck",
                pass: DiagnosticPass::Pass3bVisualizer,
            }],
            cross_pass_gaps: Vec::new(),
            structural_gaps: vec![StructuralGapDetail {
                kind: GapKind::ExtraDeckMaterial,
                detail: "Extra Deck monster missing MaterialLine".to_string(),
            }],
            pass2_clause_summary: Vec::new(),
            pass3b_step_summary: Vec::new(),
            pass4_roles: Vec::new(),
            pass4_callouts: Vec::new(),
        });

        let summary = render_summary_markdown(&report, false);
        assert!(
            !summary.contains("REGRESSION"),
            "Non-Modern cohort summary must not mark lower cohort TP counts as REGRESSION:\n{summary}"
        );
        assert!(
            !summary.contains("RATCHET TIGHTEN HINT"),
            "Non-Modern cohort summary must not emit ModernPsct ratchet tighten hints:\n{summary}"
        );
        assert!(
            summary.contains("| `1106` | Send to Deck"),
            "Summary must include the non-zero Actionable FN bit 1106"
        );
        assert!(
            summary.contains("| HAS FN |"),
            "Non-Modern cohort bit with Actionable FN must display HAS FN status"
        );
        assert!(
            !summary.contains("| `1100` |"),
            "Default summary (!all_bits) on EarlyPsct must omit 0-FN bits like 1100"
        );

        let clusters = build_pattern_clusters(&report);
        assert_eq!(clusters.actionable_fn_clusters.len(), 1);
        assert!(
            clusters.actionable_fn_clusters[0]
                .cli_command_hint
                .contains("--cohort early"),
            "Non-Modern cluster CLI command hint must include --cohort early, got: {}",
            clusters.actionable_fn_clusters[0].cli_command_hint
        );

        let html = render_html_dashboard(&report, &ReportCliArgs::default());
        assert!(
            html.contains("data-cluster-gap=\"structural\""),
            "HTML dashboard must render structural clusters"
        );
        assert!(
            html.contains(
                "<strong>Samples:</strong> 96915510 (Crealtar, the Impcantation Originator)"
            ),
            "HTML cluster samples must not contain raw Markdown backticks"
        );
        assert!(
            html.contains(
                "data-bits=\"1106,1107\" data-fn-bits=\"1106\" data-fn-pass-bits=\"3b:1106\""
            ),
            "HTML card row must include only issue bits (actionable_fn | uncorroborated) in data-bits and exclude matched TP bits (1117)"
        );

        // Verify summary displays [wm ...] across all 4 structural checks and emits tighten hints on ModernPsct when improved:
        assert!(
            summary.contains("ExtraDeck gaps:")
                && summary.contains(&format!("Pendulum: `0/10` [wm `{STRUCTURAL_PENDULUM_WATERMARK}`]"))
                && summary.contains(&format!("SPSUMMON: `0/20` [wm `{STRUCTURAL_SPSUMMON_WATERMARK}`]"))
                && summary.contains(&format!("Prompts: `0/800` [wm `{STRUCTURAL_PROMPT_WATERMARK}`]")),
            "Summary must display [wm ...] consistently across all structural gap checks:\n{summary}"
        );

        let mut modern_report = report.clone();
        modern_report.options.cohort_filter = CohortFilter::Modern;
        modern_report.tp_bits = [5000; 32];
        modern_report.actionable_fn_bits = [0; 32];
        modern_report.tp_families = [5000; 4];
        modern_report.actionable_fn_families = [0; 4];
        modern_report.pass_diagnostics.counts = [0; 5];
        modern_report.cross_pass_step_to_gist_gaps = 0;
        modern_report.structural_extra_deck_gaps = 0;
        let modern_summary = render_summary_markdown(&modern_report, false);
        for expected_hint in [
            "[RATCHET TIGHTEN HINT] ANY_DESTROY:",
            "[RATCHET TIGHTEN HINT] Pass 3B (visualizer.rs) Actionable FNs improved:",
            "[RATCHET TIGHTEN HINT] Cross-Pass Clause -> Gist RoleTag/Callout:",
            "[RATCHET TIGHTEN HINT] CDB Extra Deck Type -> MaterialLine/SummonProc Block:",
        ] {
            assert!(
                modern_summary.contains(expected_hint),
                "ModernPsct summary must emit tighten hint '{expected_hint}':\n{modern_summary}"
            );
        }
    }

    #[test]
    fn category_watermark_evaluate_and_engine_category_metadata_invariants() {
        let wm = CategoryWatermark {
            category: EngineCategory::SEND_TO_DECK,
            name: "Send to Deck (!system 1106)",
            min_tp: 300,
            max_actionable_fn: 2,
            min_recall_bps: 9930,
        };

        let within = wm.evaluate(300, 2, 10, true);
        assert_eq!(within.feasible_total, 302);
        assert_eq!(within.recall_bps, 9933);
        assert!(!within.is_regression);
        assert!(within.is_tightenable);
        assert_eq!(within.status_lbl, "WITHIN WM");
        assert_eq!(within.status_cls, "badge-warn");

        let exact = wm.evaluate(300, 2, 0, true);
        assert!(!exact.is_regression);
        assert!(exact.is_tightenable); // 9933 bps > 9930 bps

        let reg = wm.evaluate(299, 3, 0, true);
        assert!(reg.is_regression);
        assert!(!reg.is_tightenable);
        assert_eq!(reg.status_lbl, "REGRESSION");
        assert_eq!(reg.status_cls, "badge-err");

        let non_modern = wm.evaluate(10, 1, 0, false);
        assert!(!non_modern.is_regression);
        assert!(!non_modern.is_tightenable);
        assert_eq!(non_modern.status_lbl, "HAS FN");
        assert_eq!(non_modern.status_cls, "badge-warn");

        let perfect = wm.evaluate(305, 0, 5, true);
        assert_eq!(perfect.recall_bps, 10_000);
        assert_eq!(perfect.status_lbl, "100% OK");
        assert_eq!(perfect.status_cls, "badge-ok");

        for &(bit, sys_id, label) in EngineCategory::ALL_BITS {
            assert_eq!(bit.system_id(), Some(sys_id));
            assert_eq!(EngineCategory::from_system_id(sys_id), Some(bit));
            assert_eq!(bit.display_name(), label);
            assert_eq!(parse_bit_query(bit.const_ident()).unwrap(), bit);
        }
        for &(fam, name) in EngineCategory::COARSE_FAMILIES {
            assert_eq!(fam.system_id(), None);
            assert_eq!(fam.display_name(), name);
            assert_eq!(fam.const_ident(), name);
            assert_eq!(parse_bit_query(name).unwrap(), fam);
        }
    }

    #[test]
    fn card_document_all_blocks_and_all_sentences_traverse_pendulum_bullets_and_trailing() {
        use ygo_psct_core::compile_card_text;
        use ygo_psct_core::types::CardType;

        let text = "[ Pendulum Effect ]\nOnce per turn: You can target 1 card on the field; destroy it.\n[ Monster Effect ]\nActivate 1 of these effects;\n● Draw 1 card. You cannot draw cards by card effects for the rest of this turn.\n● Destroy 1 monster on the field.\nYou can only use this effect of \"Sample\" once per turn.";
        let doc = compile_card_text(
            text,
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        assert_eq!(
            doc.all_blocks().count(),
            doc.pendulum_blocks.len() + doc.monster_blocks.len()
        );
        let manual_sentences: usize = doc
            .pendulum_blocks
            .iter()
            .chain(doc.monster_blocks.iter())
            .flat_map(|b| b.all_sentences())
            .count();
        assert_eq!(doc.all_sentences().count(), manual_sentences);
        assert!(doc.all_sentences().count() >= 4);
    }

    fn make_sample_card(
        id: u32,
        name: &str,
        card_type: ygo_psct_core::types::CardType,
        desc: &str,
    ) -> ygo_psct_core::types::CardData {
        use ygo_psct_core::types::{Attribute, CardData, PsctCohort, Race};
        let mut card = CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk: 2500,
            def: 2000,
            level: 8,
            race: Race::DRAGON,
            attribute: Attribute::DARK,
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 9000,
        };
        card.set_psct_cohort(PsctCohort::ModernPsct);
        card
    }

    #[test]
    fn regression_injection_defect1_card_type_polarity_drawback_and_active_res_masking() {
        use ygo_psct_core::compile_card;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Block, CardType, ClausePolarity};

        // 1. Extra Deck card_type bitflags must NOT credit FUSION_RELATED / LINK_RELATED when MaterialLine.query is wiped to None:
        let clara = make_sample_card(
            1482001,
            "Clara & Rushka, the Ventriloduo",
            CardType::MONSTER | CardType::EFFECT | CardType::LINK,
            "1 Normal Summoned/Set monster\nCannot be Link Summoned, except during Main Phase 2.",
        );
        let corpus_idx = ygo_psct_core::db::CardIndex::cached_corpus_index();
        let mut clara_doc = compile_card(&clara, Some(corpus_idx));
        let clara_steps: Vec<_> = clara_doc.all_visual_steps().into_iter().cloned().collect();
        let clara_gist = extract_card_gist(&clara, &clara_doc, &clara_steps);
        let clara_cdb = CdbOracleEntry {
            id: clara.id,
            card_type: clara.card_type,
            category: EngineCategory::LINK_RELATED,
            alias: 0,
            prompt_count: 0,
            has_str1: false,
        };
        let ok_rec =
            evaluate_compiled_card_record(&clara, &clara_doc, &clara_gist, Some(clara_cdb));
        assert!(ok_rec
            .matched_tp_mask
            .contains(EngineCategory::LINK_RELATED));
        assert!(ok_rec.actionable_fns.is_empty());
        assert!(ok_rec.structural_gaps.is_empty());

        for blk in &mut clara_doc.monster_blocks {
            if let Block::MaterialLine { query, .. } = blk {
                *query = None;
            }
        }
        let wiped_rec =
            evaluate_compiled_card_record(&clara, &clara_doc, &clara_gist, Some(clara_cdb));
        assert!(
            !wiped_rec
                .matched_tp_mask
                .contains(EngineCategory::LINK_RELATED),
            "Wiping MaterialLine.query = None must lose LINK_RELATED TP credit"
        );
        assert_eq!(wiped_rec.actionable_fns.len(), 1);
        assert_eq!(
            wiped_rec.actionable_fns[0].pass,
            DiagnosticPass::Pass3aNerQuery
        );
        assert!(
            wiped_rec
                .structural_gaps
                .iter()
                .any(|g| g.kind == GapKind::ExtraDeckMaterial),
            "Wiping MaterialLine.query = None must trigger ExtraDeckMaterial structural gap even when SummonCondition is present"
        );

        // 2. Flipping ClausePolarity::ActiveAction to ClausePolarity::Prohibition must drop full_doc & active_res and attribute to Pass2Parser:
        let raigeki = make_sample_card(
            12580477,
            "Raigeki",
            CardType::SPELL,
            "Destroy all monsters your opponent controls.",
        );
        let mut r_doc = compile_card(&raigeki, None);
        let r_steps: Vec<_> = r_doc.all_visual_steps().into_iter().cloned().collect();
        let r_gist = extract_card_gist(&raigeki, &r_doc, &r_steps);
        let r_cdb = CdbOracleEntry {
            id: raigeki.id,
            card_type: raigeki.card_type,
            category: EngineCategory::DESTROY_MONSTER,
            alias: 0,
            prompt_count: 0,
            has_str1: false,
        };
        for blk in &mut r_doc.monster_blocks {
            if let Block::NumberedEffect { sentences, .. } = blk {
                for sent in sentences {
                    for sub in &mut sent.resolution.sub_clauses {
                        sub.polarity = ClausePolarity::Prohibition;
                    }
                }
            }
        }
        let r_rec = evaluate_compiled_card_record(&raigeki, &r_doc, &r_gist, Some(r_cdb));
        assert!(!r_rec
            .masks
            .active_res
            .contains(EngineCategory::DESTROY_MONSTER));
        assert!(!r_rec
            .masks
            .full_doc
            .contains(EngineCategory::DESTROY_MONSTER));
        assert_eq!(r_rec.actionable_fns.len(), 1);
        assert_eq!(r_rec.actionable_fns[0].pass, DiagnosticPass::Pass2Parser);

        // 3. Non-negation SelfSummonDrawback (e.g. D/D Savant Thomas 41546) must not falsely credit NEGATE_EFFECT:
        let thomas = make_sample_card(
            41546,
            "D/D Savant Thomas",
            CardType::MONSTER | CardType::EFFECT,
            "You can target 1 \"D/D\" card in your Pendulum Zone; destroy that card, and if you do, Special Summon 1 Level 8 \"D/D/D\" monster from your Deck, also any battle damage your opponent takes becomes halved.",
        );
        let t_doc = compile_card(&thomas, None);
        let t_steps: Vec<_> = t_doc.all_visual_steps().into_iter().cloned().collect();
        let t_gist = extract_card_gist(&thomas, &t_doc, &t_steps);
        let t_masks = extract_card_oracle_masks(&thomas, &t_doc, &t_gist);
        assert!(
            !t_masks.full_doc.contains(EngineCategory::NEGATE_EFFECT),
            "Non-negation SelfSummonDrawback must not credit NEGATE_EFFECT"
        );

        // 4. Wiping active resolution steps on a card that also has BANISH in cost (e.g. Orcust Crescendo 703897)
        // or SPECIAL_SUMMON in trigger condition (e.g. Cyberse Gadget 645087) must NOT be masked by full_doc:
        let crescendo = make_sample_card(
            703897,
            "Orcust Crescendo",
            CardType::TRAP | CardType::COUNTER,
            "When a Spell/Trap Card, or monster effect, is activated while you control an \"Orcust\" Link Monster: Negate the activation, and if you do, banish that card. You can banish this card from your GY; add to your hand 1 of your DARK Machine monsters that is banished or in your Deck.",
        );
        let mut c_doc = compile_card(&crescendo, None);
        let c_steps: Vec<_> = c_doc.all_visual_steps().into_iter().cloned().collect();
        let c_gist = extract_card_gist(&crescendo, &c_doc, &c_steps);
        let c_cdb = CdbOracleEntry {
            id: crescendo.id,
            card_type: crescendo.card_type,
            category: EngineCategory::BANISH | EngineCategory::NEGATE_ACTIVATION,
            alias: 0,
            prompt_count: 1,
            has_str1: true,
        };
        let c_ok = evaluate_compiled_card_record(&crescendo, &c_doc, &c_gist, Some(c_cdb));
        assert!(c_ok.actionable_fns.is_empty());

        // Wipe active resolution visual_steps:
        for blk in &mut c_doc.monster_blocks {
            if let Block::NumberedEffect { sentences, .. } = blk {
                for sent in sentences {
                    for sub in &mut sent.resolution.sub_clauses {
                        sub.visual_steps.clear();
                    }
                }
            }
        }
        let c_wiped = evaluate_compiled_card_record(&crescendo, &c_doc, &c_gist, Some(c_cdb));
        assert!(
            c_wiped.masks.full_doc.contains(EngineCategory::BANISH),
            "GY banish cost still leaves BANISH in full_doc"
        );
        assert!(
            !c_wiped.masks.active_res.contains(EngineCategory::BANISH),
            "Active resolution BANISH was wiped"
        );
        assert!(
            c_wiped
                .actionable_fns
                .iter()
                .any(|f| f.bit == EngineCategory::BANISH
                    && f.pass == DiagnosticPass::Pass3bVisualizer),
            "Evaluator must catch active-resolution BANISH regression despite GY banish cost in full_doc"
        );
    }

    #[test]
    fn regression_injection_defect2_visual_step_field_wipes_caught_and_not_rewarded() {
        use ygo_psct_core::compile_card;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{AffectedItemClass, Block, CardType, NegateScope};
        use ygo_psct_core::visualizer::{ActionKind, DuelZone, MoveReason, SubActionDetail};

        // 1. AddToHand: Deck -> SEARCH only; GY -> SEND_TO_HAND only; empty from_zones -> empty() (not ANY_TO_HAND):
        let gy_rec_card = make_sample_card(
            98319530,
            "Sample GY Recovery",
            CardType::SPELL,
            "Target 1 monster in your GY; add it to your hand.",
        );
        let mut gy_doc = compile_card(&gy_rec_card, None);
        let gy_steps: Vec<_> = gy_doc.all_visual_steps().into_iter().cloned().collect();
        let gy_gist = extract_card_gist(&gy_rec_card, &gy_doc, &gy_steps);
        let gy_cdb = CdbOracleEntry {
            id: gy_rec_card.id,
            card_type: gy_rec_card.card_type,
            category: EngineCategory::SEND_TO_HAND,
            alias: 0,
            prompt_count: 1,
            has_str1: true,
        };
        let gy_ok = evaluate_compiled_card_record(&gy_rec_card, &gy_doc, &gy_gist, Some(gy_cdb));
        assert_eq!(gy_ok.masks.active_res, EngineCategory::SEND_TO_HAND);
        assert!(!gy_ok.masks.active_res.contains(EngineCategory::SEARCH));

        // Wipe from_zones on AddToHand:
        for blk in &mut gy_doc.monster_blocks {
            if let Block::NumberedEffect { sentences, .. } = blk {
                for sent in sentences {
                    for sub in &mut sent.resolution.sub_clauses {
                        sub.is_grave_banish_recovery = false;
                        for st in &mut sub.visual_steps {
                            st.from_zones.clear();
                        }
                    }
                }
            }
        }
        let gy_wiped = evaluate_compiled_card_record(&gy_rec_card, &gy_doc, &gy_gist, Some(gy_cdb));
        assert!(
            gy_wiped.masks.active_res.is_empty(),
            "Empty from_zones on AddToHand must not credit SEARCH or SEND_TO_HAND"
        );
        assert_eq!(gy_wiped.actionable_fns.len(), 1);
        assert_eq!(gy_wiped.actionable_fns[0].bit, EngineCategory::SEND_TO_HAND);

        // 2. Destroy with item_class = Unspecified and empty from_zones must NOT credit ANY_DESTROY:
        let mut destroy_st = gy_steps
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .unwrap();
        destroy_st.move_reason = Some(MoveReason::Destroy);
        destroy_st.item_class = AffectedItemClass::Unspecified;
        destroy_st.from_zones.clear();
        assert_eq!(
            step_implies_categories(&destroy_st),
            EngineCategory::empty(),
            "Destroy step with Unspecified item_class and empty from_zones must not fall back to ANY_DESTROY"
        );
        destroy_st.item_class = AffectedItemClass::AnyCard;
        assert_eq!(
            step_implies_categories(&destroy_st),
            EngineCategory::ANY_DESTROY
        );

        // 3. Return with to_zone = None must NOT credit SEND_TO_HAND | SEND_TO_DECK:
        let mut ret_st = destroy_st.clone();
        ret_st.move_reason = Some(MoveReason::Return);
        ret_st.to_zone = None;
        ret_st.sub_detail = SubActionDetail::None;
        assert_eq!(step_implies_categories(&ret_st), EngineCategory::empty());

        // 4. NegateScope mapping distinguishes NEGATE_ACTIVATION vs NEGATE_EFFECT:
        assert_eq!(
            negate_scope_categories(NegateScope::ActivationOnly),
            EngineCategory::NEGATE_ACTIVATION
        );
        assert_eq!(
            negate_scope_categories(NegateScope::Summon),
            EngineCategory::NEGATE_ACTIVATION
        );
        assert_eq!(
            negate_scope_categories(NegateScope::MonsterEffect),
            EngineCategory::NEGATE_EFFECT
        );
        assert_eq!(
            negate_scope_categories(NegateScope::BoardCardEffects),
            EngineCategory::NEGATE_EFFECT
        );
        assert_eq!(
            negate_scope_categories(NegateScope::OmniCardOrEffect),
            EngineCategory::ANY_NEGATE
        );

        // 5. PlaceInSpellTrapZone from Deck & generic Equip must not credit ANY_TO_HAND or CONTROL:
        let mut place_st = ret_st.clone();
        place_st.move_reason = Some(MoveReason::Send);
        place_st.from_zones = vec![DuelZone::Deck];
        place_st.to_zone = Some(DuelZone::SpellTrapZone);
        place_st.sub_detail = SubActionDetail::PlaceInSpellTrapZone;
        assert!(!step_implies_categories(&place_st).intersects(EngineCategory::ANY_TO_HAND));
        assert!(step_implies_categories(&place_st).contains(EngineCategory::MOVE_ZONES));

        let mut equip_st = ret_st.clone();
        equip_st.move_reason = Some(MoveReason::Equip);
        equip_st.sub_detail = SubActionDetail::None;
        assert_eq!(
            step_implies_categories(&equip_st),
            EngineCategory::MOVE_ZONES
        );

        // 6. Zeroing step.sub_detail = SubActionDetail::None on ChangeStat, ChangePosition, ChangeControl, CounterAction, RollOrCoin drops their bits:
        for (action, valid_detail, expected_bit) in [
            (
                ActionKind::ChangeStat,
                SubActionDetail::StatGain,
                EngineCategory::CHANGE_ATK_DEF,
            ),
            (
                ActionKind::ChangePosition,
                SubActionDetail::FlipFaceDown,
                EngineCategory::POSITION,
            ),
            (
                ActionKind::ChangeControl,
                SubActionDetail::TakeControl,
                EngineCategory::CONTROL,
            ),
            (
                ActionKind::CounterAction,
                SubActionDetail::PlaceCounter,
                EngineCategory::COUNTER_RELATED,
            ),
            (
                ActionKind::RollOrCoin,
                SubActionDetail::CoinToss,
                EngineCategory::GAMBLE,
            ),
        ] {
            let mut st = equip_st.clone();
            st.action = action;
            st.move_reason = None;
            st.sub_detail = valid_detail;
            assert_eq!(step_implies_categories(&st), expected_bit);
            st.sub_detail = SubActionDetail::None;
            assert_eq!(
                step_implies_categories(&st),
                EngineCategory::empty(),
                "Zeroing sub_detail on {action:?} must drop {expected_bit:?}"
            );
        }
    }

    #[test]
    fn regression_injection_defect3_and_defect4_pass_attribution_and_lexical_feasibility() {
        use ygo_psct_core::compile_card;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Block, CardType};

        // Card with an unrelated Protection clause + an ActiveAction Destroy Monster clause (like The Arrival 11738489):
        let arrival = make_sample_card(
            11738489,
            "The Arrival Cyberse @Ignister",
            CardType::MONSTER | CardType::EFFECT | CardType::LINK,
            "3+ monsters with different Attributes\nUnaffected by other cards' effects. Once per turn: You can target 1 other monster on the field; destroy it, and if you do, Special Summon 1 \"@Ignister Token\" (Cyberse/DARK/Level 1/ATK 0/DEF 0) to your zone this card points to.",
        );
        let mut doc = compile_card(&arrival, None);
        for blk in &mut doc.monster_blocks {
            if let Block::NumberedEffect { sentences, .. } = blk {
                for sent in sentences {
                    for sub in &mut sent.resolution.sub_clauses {
                        sub.visual_steps.clear();
                    }
                }
            }
        }
        let gist = extract_card_gist(&arrival, &doc, &[]);
        let masks = extract_card_oracle_masks(&arrival, &doc, &gist);
        assert_eq!(
            attribute_diagnostic_pass(&doc, EngineCategory::DESTROY_MONSTER, masks),
            DiagnosticPass::Pass3bVisualizer,
            "Unrelated Protection sub-clause must not cause ActiveAction visualizer failure to be blamed on Pass2Parser"
        );

        // Broadened lexical feasibility checks (Defect 4):
        let cases: &[(&str, EngineCategory)] = &[
            (
                "When your opponent Special Summons a monster: You can remove 2 counters; until the end of the next turn, that monster(s) cannot attack and its effects are negated.",
                EngineCategory::NEGATE_EFFECT,
            ),
            (
                "Target 2 cards on the field; destroy both.",
                EngineCategory::DESTROY_ST,
            ),
            (
                "Target 1 card in the same column; destroy that card.",
                EngineCategory::DESTROY_ST,
            ),
            (
                "If this card is sent to the GY: You can send 1 monster from your Extra Deck to the GY.",
                EngineCategory::DESTROY_DECK,
            ),
            (
                "Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from your hand or your Deck as Fusion Material.",
                EngineCategory::DESTROY_DECK,
            ),
            (
                "Special Summon 1 Link-2 monster from your GY.",
                EngineCategory::LINK_RELATED,
            ),
            (
                "Target 1 monster you control; make both this card and that monster Level 5.",
                EngineCategory::CHANGE_LEVEL_RANK,
            ),
            (
                "Target 1 WATER monster in your GY; this card's Level, also its name, become the same as that monster's.",
                EngineCategory::CHANGE_LEVEL_RANK,
            ),
            (
                "If this card attacks, it is changed to Defense Position at the end of the Battle Phase.",
                EngineCategory::POSITION,
            ),
            (
                "When a monster is destroyed by battle: The player who controlled it takes damage equal to its ATK.",
                EngineCategory::DAMAGE_LP,
            ),
            (
                "Once per turn: You can shift control of this card to your opponent.",
                EngineCategory::CONTROL,
            ),
        ];
        for &(text, bit) in cases {
            let card = make_sample_card(999999, "Feasibility Probe", CardType::SPELL, text);
            let compiled = compile_card(&card, None);
            assert!(
                is_category_lexically_feasible(&card, &compiled, bit),
                "Expected lexical feasibility for {bit:?} on text: {text}"
            );
        }
    }

    #[test]
    fn regression_injection_defect5_and_defect6_cross_pass_and_structural_gaps() {
        use ygo_psct_core::compile_card;
        use ygo_psct_core::gist::{extract_card_gist, CardGist};
        use ygo_psct_core::types::{Block, CardType};

        // 1. Cross-Pass: Dropping TacticalRoleTag on non-ActiveAction Protection/Prohibition/Unrespondable/RestrictionBlock
        // and returning multiple gaps per card without truncation:
        let complex = make_sample_card(
            888888,
            "Cross-Pass Probe",
            CardType::MONSTER | CardType::EFFECT,
            "Unaffected by other cards' effects. Once per turn: You can pay 1000 LP, then target 1 monster your opponent controls; destroy it. Your opponent cannot activate cards or effects in response to this effect's activation. You can only use this effect of \"Cross-Pass Probe\" once per turn, also you cannot Special Summon monsters for the rest of this turn.",
        );
        let mut doc = compile_card(&complex, None);
        for blk in &mut doc.monster_blocks {
            if let Block::RestrictionBlock { is_self_lock, .. } = blk {
                *is_self_lock = true;
            }
        }
        let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
        let full_gist = extract_card_gist(&complex, &doc, &steps);
        let wiped_gist = CardGist::default();

        let rec = evaluate_compiled_card_record(&complex, &doc, &wiped_gist, None);
        assert!(
            rec.cross_pass_gaps.len() >= 6,
            "Wiping CardGist must report all cross-pass gaps on the card without truncating at 1, got: {:?}",
            rec.cross_pass_gaps
        );
        for expected_missing in [
            "TacticalRoleTag::Unaffected",
            "TacticalRoleTag::Unrespondable",
            "TacticalRoleTag::SelfLock",
            "HoptUse",
            "RulingCallout::Targets",
            "RulingCallout::PayLpCost",
            "TacticalRoleTag::TargetingRemoval|NonTargetingRemoval",
        ] {
            assert!(
                rec.cross_pass_gaps
                    .iter()
                    .any(|g| g.missing_expectation == expected_missing),
                "Expected cross-pass gap for '{expected_missing}', got: {:?}",
                rec.cross_pass_gaps
            );
        }
        // With our gist.rs fix, full_gist now properly emits TacticalRoleTag::SelfLock for
        // RestrictionBlock(HardOncePerTurnUse, is_self_lock=true); stripping SelfLock from
        // full_gist must still expose the RestrictionBlock.is_self_lock cross-pass gap:
        assert!(
            full_gist
                .role_mask
                .contains(ygo_psct_core::gist::TacticalRoleTag::SelfLock),
            "full_gist must emit TacticalRoleTag::SelfLock for RestrictionBlock(is_self_lock=true)"
        );
        let mut no_self_lock_gist = full_gist.clone();
        no_self_lock_gist
            .role_mask
            .remove(ygo_psct_core::gist::TacticalRoleTag::SelfLock);
        let stripped_rec = evaluate_compiled_card_record(&complex, &doc, &no_self_lock_gist, None);
        assert!(
            stripped_rec.cross_pass_gaps.iter().any(|g| {
                g.source_summary == "RestrictionBlock.is_self_lock"
                    && g.missing_expectation == "TacticalRoleTag::SelfLock"
            }),
            "RestrictionBlock with is_self_lock=true must be checked by check_clause_to_gist_gap"
        );

        // 2. Structural: ActivatedPrompt (stripping condition/cost_or_target/bullets on NumberedEffect):
        let prompt_card = make_sample_card(
            777777,
            "Prompt Probe",
            CardType::MONSTER | CardType::EFFECT,
            "Once per turn: You can target 1 card on the field; destroy it.",
        );
        let mut p_doc = compile_card(&prompt_card, None);
        let p_cdb = CdbOracleEntry {
            id: prompt_card.id,
            card_type: prompt_card.card_type,
            category: EngineCategory::ANY_DESTROY,
            alias: 0,
            prompt_count: 1,
            has_str1: false, // e.g. prompt in str2
        };
        let p_ok =
            evaluate_compiled_card_record(&prompt_card, &p_doc, &CardGist::default(), Some(p_cdb));
        assert!(p_ok.structural_gaps.is_empty());

        for blk in &mut p_doc.monster_blocks {
            if let Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } = blk
            {
                bullets.clear();
                for s in sentences.iter_mut().chain(trailing_sentences.iter_mut()) {
                    s.condition = None;
                    s.cost_or_target = None;
                }
            }
        }
        let p_wiped =
            evaluate_compiled_card_record(&prompt_card, &p_doc, &CardGist::default(), Some(p_cdb));
        assert!(
            p_wiped
                .structural_gaps
                .iter()
                .any(|g| g.kind == GapKind::ActivatedPrompt),
            "Stripping condition/cost_or_target/bullets must trigger ActivatedPrompt structural gap"
        );

        // 3. Structural: SpSummonProc (replacing SummonCondition/InherentSummon with FlavorOrReminder even when NumberedEffect exists):
        let spsummon_card = make_sample_card(
            666666,
            "SPSUMMON Probe",
            CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON,
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by banishing 1 DARK monster from your GY. Once per turn: You can draw 1 card.",
        );
        let mut sp_doc = compile_card(&spsummon_card, None);
        let sp_cdb = CdbOracleEntry {
            id: spsummon_card.id,
            card_type: spsummon_card.card_type,
            category: EngineCategory::SPECIAL_SUMMON | EngineCategory::DRAW,
            alias: 0,
            prompt_count: 1,
            has_str1: true,
        };
        let sp_ok = evaluate_compiled_card_record(
            &spsummon_card,
            &sp_doc,
            &CardGist::default(),
            Some(sp_cdb),
        );
        assert!(sp_ok.structural_gaps.is_empty());

        for blk in &mut sp_doc.monster_blocks {
            if let Block::SummonCondition { span, leaves, .. }
            | Block::InherentSummon { span, leaves, .. } = blk
            {
                *blk = Block::FlavorOrReminder {
                    span: *span,
                    leaves: std::mem::take(leaves),
                    is_always_treated_as_rule: false,
                };
            }
        }
        let sp_wiped = evaluate_compiled_card_record(
            &spsummon_card,
            &sp_doc,
            &CardGist::default(),
            Some(sp_cdb),
        );
        assert!(
            sp_wiped
                .structural_gaps
                .iter()
                .any(|g| g.kind == GapKind::SpSummonProc),
            "Replacing SummonCondition/InherentSummon with FlavorOrReminder must trigger SpSummonProc gap even when NumberedEffect is present"
        );

        // 4. Structural: PendulumBlock (leaving only HeaderMarker in pendulum_blocks):
        let pend_card = make_sample_card(
            555555,
            "Pendulum Probe",
            CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            "[ Pendulum Effect ]\nOnce per turn: You can draw 1 card.\n[ Monster Effect ]\nOnce per turn: You can destroy 1 card on the field.",
        );
        let mut pend_doc = compile_card(&pend_card, None);
        let pend_cdb = CdbOracleEntry {
            id: pend_card.id,
            card_type: pend_card.card_type,
            category: EngineCategory::DRAW | EngineCategory::ANY_DESTROY,
            alias: 0,
            prompt_count: 2,
            has_str1: true,
        };
        let pend_ok = evaluate_compiled_card_record(
            &pend_card,
            &pend_doc,
            &CardGist::default(),
            Some(pend_cdb),
        );
        assert!(pend_ok.structural_gaps.is_empty());

        pend_doc
            .pendulum_blocks
            .retain(|b| matches!(b, Block::HeaderMarker { .. } | Block::TriviaGap { .. }));
        let pend_wiped = evaluate_compiled_card_record(
            &pend_card,
            &pend_doc,
            &CardGist::default(),
            Some(pend_cdb),
        );
        assert!(
            pend_wiped
                .structural_gaps
                .iter()
                .any(|g| g.kind == GapKind::PendulumBlock),
            "Leaving only HeaderMarker in pendulum_blocks must trigger PendulumBlock structural gap"
        );
    }

    #[test]
    fn regression_injection_defect7_watermark_assertions_and_template_completeness() {
        let valid_report = OracleComplianceReport {
            options: ReportEvalOptions::default(),
            total_corpus_cards: 14_139,
            persisted_cohort_count: 14_139,
            cohort_counts: [10_703, 1_598, 1_838],
            cohort_evaluated_cards: 10_703,
            cohort_cards_with_cdb_tags: 8_112,
            cohort_cards_zero_actionable_fn: 7_937,
            cohort_total_cards_zero_actionable_fn: 10_528,
            action_kinds_mask: 0xFFFF,
            move_reasons_mask: 0x7FFF,
            sub_details_mask: (1u64 << 48) - 1,
            role_tags_mask: (1u64 << 49) - 1,
            callouts_mask: 0x1_FFFF,
            windows_mask: 0x1FF,
            cross_pass_checked: 10_703,
            cross_pass_zero_gap_cards: 10_685,
            cross_pass_clause_to_gist_gaps: CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
            cross_pass_cost_to_callout_gaps: CROSS_PASS_COST_TO_CALLOUT_WATERMARK,
            cross_pass_step_to_gist_gaps: CROSS_PASS_STEP_TO_GIST_WATERMARK,
            structural_extra_deck_checked: 1_826,
            structural_extra_deck_gaps: STRUCTURAL_EXTRA_DECK_WATERMARK,
            structural_pendulum_checked: 347,
            structural_pendulum_gaps: STRUCTURAL_PENDULUM_WATERMARK,
            structural_spsummon_checked: 240,
            structural_spsummon_gaps: STRUCTURAL_SPSUMMON_WATERMARK,
            structural_prompt_checked: 7_627,
            structural_prompt_gaps: STRUCTURAL_PROMPT_WATERMARK,
            tp_bits: FINE_BIT_WATERMARKS.map(|wm| wm.min_tp),
            actionable_fn_bits: FINE_BIT_WATERMARKS.map(|wm| wm.max_actionable_fn),
            uncorroborated_cdb_bits: [0; 32],
            tp_families: COARSE_FAMILY_WATERMARKS.map(|wm| wm.min_tp),
            actionable_fn_families: COARSE_FAMILY_WATERMARKS.map(|wm| wm.max_actionable_fn),
            pass_diagnostics: PassDiagnostics {
                counts: PASS_ACTIONABLE_FN_WATERMARKS.map(|(_, c)| c),
                examples: Default::default(),
            },
            card_records: Vec::new(),
        };

        valid_report.assert_all_watermarks();

        // Mutating cohort_filter, persisted_cohort_count, ModernPsct count, or any of the 6 variant masks must panic:
        let mutations: &[fn(&mut OracleComplianceReport)] = &[
            |r| r.options.cohort_filter = CohortFilter::Early,
            |r| r.persisted_cohort_count = 0,
            |r| r.cohort_counts[0] = 10_702,
            |r| r.action_kinds_mask = 0x7FFF,
            |r| r.move_reasons_mask = 0x3FFF,
            |r| r.sub_details_mask = (1u64 << 47) - 1,
            |r| r.role_tags_mask = (1u64 << 48) - 1,
            |r| r.callouts_mask = 0x3FFF,
            |r| r.windows_mask = 0x7F,
        ];
        for mutate in mutations {
            let mut bad = valid_report.clone();
            mutate(&mut bad);
            assert!(
                std::panic::catch_unwind(|| bad.assert_all_watermarks()).is_err(),
                "assert_all_watermarks must panic when cohort or variant coverage regresses"
            );
        }

        let wm_rust = render_updated_watermarks_rust(&valid_report);
        for required_const in [
            "pub const CROSS_PASS_CLAUSE_TO_GIST_WATERMARK: usize =",
            "pub const CROSS_PASS_COST_TO_CALLOUT_WATERMARK: usize =",
            "pub const CROSS_PASS_STEP_TO_GIST_WATERMARK: usize =",
            "pub const STRUCTURAL_EXTRA_DECK_WATERMARK: usize =",
            "pub const STRUCTURAL_PENDULUM_WATERMARK: usize =",
            "pub const STRUCTURAL_SPSUMMON_WATERMARK: usize =",
            "pub const STRUCTURAL_PROMPT_WATERMARK: usize =",
        ] {
            assert!(
                wm_rust.contains(required_const),
                "render_updated_watermarks_rust must emit '{required_const}'"
            );
        }
    }

    #[test]
    fn lua54_symbolic_bitwise_location_evaluator_invariants() {
        use std::collections::{BTreeSet, HashMap};
        use ygo_psct_core::visualizer::DuelZone;

        let mut env = HashMap::new();
        env.insert("loc_hg".to_string(), LOC_HAND | LOC_GRAVE);

        assert_eq!(
            eval_loc_expr_str("LOCATION_HAND | LOCATION_GRAVE", &env).unwrap(),
            (LOC_HAND | LOC_GRAVE, true)
        );
        assert_eq!(
            eval_loc_expr_str("LOCATION_HAND + LOCATION_DECK", &env).unwrap(),
            (LOC_HAND | LOC_DECK, true)
        );
        assert_eq!(
            eval_loc_expr_str(
                "(LOCATION_ONFIELD | LOCATION_GRAVE) & ~LOCATION_SZONE",
                &env
            )
            .unwrap(),
            (LOC_MZONE | LOC_GRAVE, true)
        );
        assert_eq!(
            eval_loc_expr_str("loc_hg - LOCATION_HAND", &env).unwrap(),
            (LOC_GRAVE, true)
        );
        assert_eq!(eval_loc_expr_str("0x7f", &env).unwrap(), (LOC_ALL, true));
        assert_eq!(eval_loc_expr_str("0x7F", &env).unwrap(), (LOC_ALL, true));
        assert_eq!(eval_loc_expr_str("0xff", &env).unwrap(), (LOC_ALL, true));
        assert_eq!(eval_loc_expr_str("0x3ff", &env).unwrap(), (LOC_ALL, true));
        assert_eq!(eval_loc_expr_str("1", &env).unwrap(), (0, false));

        // Verify mask_to_zones and DuelZone -> CanonicalZone coarse field mapping
        assert_eq!(
            mask_to_zones(LOC_MZONE),
            BTreeSet::from([CanonicalZone::OnField])
        );
        assert_eq!(
            mask_to_zones(LOC_SZONE | LOC_FZONE),
            BTreeSet::from([CanonicalZone::OnField])
        );
        assert_eq!(
            mask_to_zones(LOC_ONFIELD),
            BTreeSet::from([CanonicalZone::OnField])
        );
        assert_eq!(
            CanonicalZone::from_duel_zone(DuelZone::MonsterZone),
            CanonicalZone::OnField
        );
        assert_eq!(
            CanonicalZone::from_duel_zone(DuelZone::SpellTrapZone),
            CanonicalZone::OnField
        );
        assert_eq!(
            CanonicalZone::from_duel_zone(DuelZone::XyzMaterial),
            CanonicalZone::XyzMaterial
        );
    }

    #[test]
    fn lua54_edopro_engine_normalizations_and_clone_inheritance_invariants() {
        use std::collections::{BTreeSet, HashMap};
        use ygo_psct_core::types::CardType;

        let global_libs = HashMap::new();
        let dummy_card = make_sample_card(
            900001,
            "Normalization Probe",
            CardType::MONSTER | CardType::EFFECT,
            "Sample text.",
        );

        // 1. Normalization #2: Spirit Elimination (aux.SpElimFilter) strips synthetic LOCATION_MZONE when LOCATION_GRAVE is set
        let sp_elim_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                local e1=Effect.CreateEffect(c)
                e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                e1:SetCategory(CATEGORY_REMOVE)
                e1:SetTarget(s.target)
                e1:SetOperation(s.activate)
                c:RegisterEffect(e1)
            end
            function s.spfilter(c)
                return c:IsMonster() and c:IsAbleToRemove() and aux.SpElimFilter(c,true)
            end
            function s.target(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                if chk==0 then return Duel.IsExistingTarget(s.spfilter,tp,LOCATION_MZONE|LOCATION_GRAVE,0,1,nil) end
                Duel.Hint(HINT_SELECTMSG,tp,HINTMSG_REMOVE)
                local g=Duel.SelectTarget(tp,s.spfilter,tp,LOCATION_MZONE|LOCATION_GRAVE,0,1,1,nil)
                Duel.SetOperationInfo(0,CATEGORY_REMOVE,g,1,0,0)
            end
            function s.activate(e,tp,eg,ep,ev,re,r,rp)
                local tc=Duel.GetFirstTarget()
                if tc and tc:IsRelateToEffect(e) then
                    Duel.Remove(tc,POS_FACEUP,REASON_EFFECT)
                end
            end
        "#;
        let sp_prof = analyze_lua_script(sp_elim_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            sp_prof.target_zones,
            BTreeSet::from([CanonicalZone::GY]),
            "aux.SpElimFilter must strip synthetic LOCATION_MZONE when LOCATION_GRAVE is set"
        );
        assert_eq!(
            sp_prof.target_controllers,
            BTreeSet::from([SimpleController::SelfControl])
        );
        assert_eq!(
            sp_prof.directed_edges,
            BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Banished)])
        );

        // 2. Normalization #3: Gate Duel.SetTargetCard on EFFECT_FLAG_CARD_TARGET
        let non_target_set_tg_card_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                local e1=Effect.CreateEffect(c)
                e1:SetCategory(CATEGORY_DESTROY)
                e1:SetTarget(s.target)
                e1:SetOperation(s.operation)
                c:RegisterEffect(e1)
            end
            function s.target(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return Duel.IsExistingMatchingCard(nil,tp,0,LOCATION_MZONE,1,nil) end
                local g=Duel.SelectMatchingCard(tp,nil,tp,0,LOCATION_MZONE,1,1,nil)
                Duel.SetTargetCard(g)
            end
            function s.operation(e,tp,eg,ep,ev,re,r,rp)
                local tc=Duel.GetFirstTarget()
                if tc then Duel.Destroy(tc,REASON_EFFECT) end
            end
        "#;
        let non_tg_prof =
            analyze_lua_script(non_target_set_tg_card_lua, &dummy_card, &global_libs).unwrap();
        assert!(
            non_tg_prof.target_zones.is_empty() && non_tg_prof.target_controllers.is_empty(),
            "Duel.SetTargetCard without EFFECT_FLAG_CARD_TARGET must not populate target_zones"
        );
        assert_eq!(
            non_tg_prof.resolution_from_zones,
            BTreeSet::from([CanonicalZone::OnField])
        );

        let card_target_set_tg_card_lua = non_target_set_tg_card_lua.replace(
            "e1:SetCategory(CATEGORY_DESTROY)",
            "e1:SetProperty(EFFECT_FLAG_CARD_TARGET)\n                e1:SetCategory(CATEGORY_DESTROY)",
        );
        let card_tg_prof =
            analyze_lua_script(&card_target_set_tg_card_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            card_tg_prof.target_zones,
            BTreeSet::from([CanonicalZone::OnField]),
            "Duel.SetTargetCard with EFFECT_FLAG_CARD_TARGET must populate target_zones"
        );
        assert_eq!(
            card_tg_prof.target_controllers,
            BTreeSet::from([SimpleController::OpponentControl])
        );

        // 3. Normalization #4: Ignore SetTargetRange(1, 0) when EFFECT_FLAG_PLAYER_TARGET is set,
        //    and inspect s.splimit (tg_fn) for c:IsLocation(LOCATION_*)
        let player_target_splimit_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                local e1=Effect.CreateEffect(c)
                e1:SetType(EFFECT_TYPE_FIELD)
                e1:SetRange(LOCATION_MZONE)
                e1:SetCode(EFFECT_CANNOT_SPECIAL_SUMMON)
                e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
                e1:SetTargetRange(1,0)
                e1:SetTarget(s.splimit)
                c:RegisterEffect(e1)
            end
            function s.splimit(e,c)
                return c:IsLocation(LOCATION_EXTRA)
            end
        "#;
        let splimit_prof =
            analyze_lua_script(player_target_splimit_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            splimit_prof.aura_scope_zones,
            BTreeSet::from([CanonicalZone::ExtraDeck]),
            "EFFECT_FLAG_PLAYER_TARGET must ignore SetTargetRange(1,0) (LOC_DECK=1) and extract LOCATION_EXTRA from s.splimit"
        );
        assert!(!splimit_prof.all_zones.contains(&CanonicalZone::Deck));

        // 4. e2 = e1:Clone() inheritance + local env bitwise expressions + 1-tp controller flip + inline closure
        let clone_and_closure_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                local loc = LOCATION_GRAVE
                local e1=Effect.CreateEffect(c)
                e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                e1:SetCategory(CATEGORY_TOHAND)
                e1:SetRange(loc)
                e1:SetCost(Cost.SelfBanish)
                e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    if chk==0 then return Duel.IsExistingTarget(nil,1-tp,LOCATION_MZONE,0,1,nil) end
                end)
                c:RegisterEffect(e1)
                local e2=e1:Clone()
                e2:SetRange(LOCATION_HAND)
                c:RegisterEffect(e2)
            end
        "#;
        let clone_prof =
            analyze_lua_script(clone_and_closure_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            clone_prof.self_activate_ranges,
            BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY])
        );
        assert_eq!(
            clone_prof.cost_zones,
            BTreeSet::from([
                CanonicalZone::Hand,
                CanonicalZone::GY,
                CanonicalZone::Banished
            ])
        );
        assert_eq!(
            clone_prof.target_zones,
            BTreeSet::from([CanonicalZone::OnField])
        );
        assert_eq!(
            clone_prof.target_controllers,
            BTreeSet::from([SimpleController::OpponentControl]),
            "1-tp player argument must flip (s_loc, o_loc) to OpponentControl"
        );
        assert!(clone_prof
            .directed_edges
            .contains(&(CanonicalZone::GY, CanonicalZone::Banished)));
        assert!(clone_prof
            .directed_edges
            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)));
        // 5. Chained FunctionCall AST traversal, Duel.GetTargetGroup, SetTargetCard private-zone masking,
        //    Cost.Choice table constructors, Cost.Reveal(LOCATION_EXTRA), and transitive helper deduplication
        let chained_and_target_masking_lua = r#"
            local s,id=GetID()
            local top_alias = aux.FaceupFilter(Card.IsLocation, LOCATION_EXTRA)
            local function bare_local_helper(c)
                return c:IsLocation(LOCATION_DECK)
            end
            function s.initial_effect(c)
                local e1=Effect.CreateEffect(c)
                e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                e1:SetCategory(CATEGORY_TOHAND)
                e1:SetRange(LOCATION_GRAVE)
                e1:SetCost(Cost.Choice({Cost.Reveal(nil, false, 1, 1, nil, LOCATION_EXTRA), 1100}, {s.chained_cost, 1101}))
                e1:SetTarget(s.target)
                e1:SetOperation(s.operation)
                c:RegisterEffect(e1)
            end
            function s.chained_cost(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return true end
                local tc=Duel.SelectMatchingCard(tp,bare_local_helper,tp,LOCATION_DECK,0,1,1,nil):GetFirst()
                Duel.SendtoGrave(tc,REASON_COST)
            end
            function s.tgfilter(c,tp)
                return c:IsLocation(LOCATION_MZONE) and c:IsPreviousLocation(LOCATION_HAND)
                    and Duel.IsExistingMatchingCard(top_alias,tp,LOCATION_DECK,0,1,nil)
            end
            function s.target(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                local ct=Duel.GetMatchingGroup( nil, tp, LOCATION_REMOVED, 0, nil ):GetClassCount(Card.GetCode)
                if chk==0 then return ct>0 and eg:IsExists(s.tgfilter,1,nil,tp) end
                local g=eg:Filter(s.tgfilter,nil,tp)
                Duel.SetTargetCard(g)
                Duel.SetOperationInfo(0,CATEGORY_SPECIAL_SUMMON,c,1,0,0)
            end
            function s.operation(e,tp,eg,ep,ev,re,r,rp)
                local tg=Duel.GetTargetGroup(aux.TRUE,tp,LOCATION_MZONE,0,nil)
            end
        "#;
        let chained_prof =
            analyze_lua_script(chained_and_target_masking_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            chained_prof.target_zones,
            BTreeSet::from([CanonicalZone::OnField]),
            "SetTargetCard must prefer public c:IsLocation(LOCATION_MZONE) over c:IsPreviousLocation(LOCATION_HAND) and strip secondary LOCATION_DECK existence checks"
        );
        assert!(
            chained_prof.cost_zones.contains(&CanonicalZone::ExtraDeck)
                && chained_prof.cost_zones.contains(&CanonicalZone::Deck)
                && chained_prof.cost_zones.contains(&CanonicalZone::GY),
            "Cost.Choice with Cost.Reveal(..., LOCATION_EXTRA) and chained SelectMatchingCard(...):GetFirst() must record ExtraDeck, Deck, and GY"
        );
        assert!(
            !chained_prof.all_zones.contains(&CanonicalZone::Banished)
                && !chained_prof
                    .resolution_from_zones
                    .contains(&CanonicalZone::Banished),
            "Chained Duel.GetMatchingGroup(...):GetClassCount(...) count query must not pollute all_zones or resolution_from_zones with Banished"
        );
        // 6. Verify Round 2 AST invariants on synthetic scripts:
        //    - Effect variable rebinding (`local e1 = Effect.CreateEffect(c)` reused across effects)
        //    - EFFECT_TYPE_GRANT + SetLabelObject unregistered granted effect propagation
        //    - Xyz overlay APIs (:GetOverlayGroup, :GetOverlayCount, Duel.CheckRemoveOverlayCard) & Xyz.AddProcedure(alterf, op)
        //    - Fusion.AddContactProc table-arg & positional forms + Stmt::LocalAssignment summon procedures
        //    - Custom cost calling aux.bfgcost, :IsPublic / Duel.ConfirmCards reveal costs, and :IsAbleToExtraAsCost
        //    - Passive EFFECT_TYPE_SINGLE + EFFECT_FLAG_SINGLE_RANGE vs EFFECT_FLAG_PLAYER_TARGET SetValue(s.aclimit)
        //    - Nested SummonProcSpec, modal SetTargetCard + SelectTarget, SelectTarget in cost_fn, ConfirmDecktop/GetDecktopGroup/EVENT_DRAW/EFFECT_DRAW_COUNT
        let round2_invariants_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                local eff=Fusion.AddProcMix(c,true,true,10000,10001)
                Fusion.AddContactProc(c,s.contactfil,s.contactop,true)
                Xyz.AddProcedure(c,nil,4,2,s.ovfilter,aux.Stringid(id,0),2,s.xyzop)

                -- Effect 1: Activated hand effect, variable e1 will be rebound below
                local e1=Effect.CreateEffect(c)
                e1:SetType(EFFECT_TYPE_IGNITION)
                e1:SetRange(LOCATION_HAND)
                e1:SetCost(s.revcost)
                e1:SetTarget(s.modal_tg(Ritual.Target({lv=8,location=LOCATION_DECK})))
                e1:SetOperation(s.decktop_op)
                c:RegisterEffect(e1)

                -- Rebind e1 to a passive single-range aura effect (must not clobber first e1 or add GY to self_activate_ranges)
                local e1=Effect.CreateEffect(c)
                e1:SetType(EFFECT_TYPE_SINGLE)
                e1:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
                e1:SetRange(LOCATION_MZONE|LOCATION_GRAVE)
                e1:SetCode(EFFECT_CHANGE_CODE)
                c:RegisterEffect(e1)

                -- Unregistered granted effect e2 attached via EFFECT_TYPE_GRANT SetLabelObject(e2)
                local e2=Effect.CreateEffect(c)
                e2:SetType(EFFECT_TYPE_QUICK_O)
                e2:SetRange(LOCATION_MZONE)
                e2:SetCost(s.grant_cost)
                local e3=Effect.CreateEffect(c)
                e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_GRANT)
                e3:SetRange(LOCATION_SZONE)
                e3:SetTargetRange(LOCATION_MZONE,0)
                e3:SetLabelObject(e2)
                c:RegisterEffect(e3)

                -- Player-target aclimit in SetValue
                local e4=Effect.CreateEffect(c)
                e4:SetType(EFFECT_TYPE_FIELD)
                e4:SetRange(LOCATION_MZONE)
                e4:SetCode(EFFECT_CANNOT_ACTIVATE)
                e4:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
                e4:SetTargetRange(0,1)
                e4:SetValue(s.aclimit)
                c:RegisterEffect(e4)
            end
            function s.contactfil(tp)
                return Duel.GetMatchingGroup(Card.IsAbleToDeckOrExtraAsCost,tp,LOCATION_ONFIELD,0,nil)
            end
            function s.contactop(g,tp)
                Duel.SendtoDeck(g,nil,SEQ_DECKSHUFFLE,REASON_COST)
            end
            function s.ovfilter(c,tp,xyzc)
                return c:IsLocation(LOCATION_MZONE) and c:GetOverlayCount()>0
            end
            function s.xyzop(e,tp,chk)
                if chk==0 then return Duel.CheckRemoveOverlayCard(tp,1,0,1,REASON_COST) end
                Duel.RemoveOverlayCard(tp,1,0,1,1,REASON_COST)
            end
            function s.revcost(e,tp,eg,ep,ev,re,r,rp,chk)
                local c=e:GetHandler()
                if chk==0 then return not c:IsPublic() end
                Duel.ConfirmCards(1-tp,c)
            end
            function s.grant_cost(e,tp,eg,ep,ev,re,r,rp,chk)
                local c=e:GetHandler()
                if chk==0 then
                    return c:IsAbleToExtraAsCost()
                        and Duel.IsExistingTarget(nil,tp,LOCATION_REMOVED,0,1,nil)
                end
                Duel.SendtoDeck(c,nil,SEQ_DECKTOP,REASON_COST)
                Duel.SelectTarget(tp,nil,tp,LOCATION_REMOVED,0,1,1,nil)
            end
            function s.modal_tg(rit_tg)
                return function(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    if chk==0 then return Duel.IsExistingTarget(nil,tp,LOCATION_GRAVE,0,1,nil) end
                    Duel.SelectTarget(tp,nil,tp,LOCATION_GRAVE,0,1,1,nil)
                end
            end
            function s.decktop_op(e,tp,eg,ep,ev,re,r,rp)
                Duel.ConfirmDecktop(tp,3)
                local g=Duel.GetDecktopGroup(tp,3)
            end
            function s.aclimit(e,re,tp)
                return re:GetActivateLocation()==LOCATION_GRAVE
            end
        "#;
        let r2_prof = analyze_lua_script(round2_invariants_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            r2_prof.self_activate_ranges,
            BTreeSet::from([CanonicalZone::Hand]),
            "Rebound e1 (passive SINGLE_RANGE) and granted e2 (is_granted_effect) must not clobber Hand or add MZONE/GY to self_activate_ranges"
        );
        assert!(
            r2_prof.aura_scope_zones.contains(&CanonicalZone::GY)
                && r2_prof.aura_scope_zones.contains(&CanonicalZone::OnField),
            "Passive SINGLE_RANGE e1 and player-target SetValue(s.aclimit) e4 must populate aura_scope_zones with OnField and GY"
        );
        assert!(
            r2_prof.cost_zones.contains(&CanonicalZone::Hand)
                && r2_prof.cost_zones.contains(&CanonicalZone::ExtraDeck)
                && r2_prof.cost_zones.contains(&CanonicalZone::XyzMaterial)
                && r2_prof
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                && r2_prof
                    .directed_edges
                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
            "Reveal (:IsPublic), IsAbleToExtraAsCost, Xyz.AddProcedure (s.xyzop CheckRemoveOverlayCard), and ContactProc must populate cost_zones and directed_edges"
        );
        assert!(
            r2_prof.target_zones.contains(&CanonicalZone::GY)
                && r2_prof.target_zones.contains(&CanonicalZone::Banished),
            "Modal target and granted effect SelectTarget in cost_fn must populate target_zones with GY and Banished"
        );
        assert!(
            r2_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                && r2_prof.all_zones.contains(&CanonicalZone::Deck),
            "Nested Ritual.Target({{location=LOCATION_DECK}}) and ConfirmDecktop/GetDecktopGroup must populate Deck"
        );

        // 7. Verify Round 3 AST & Compiler Profile invariants:
        //    - Duel.MoveToField 4th arg (index 3) destination + Duel.Summon / CATEGORY_SUMMON Hand -> OnField
        //    - aux.SpElimFilter(c, true, true) 3rd arg includemzone vs 2-arg SpElimFilter(c, true) stripping in cost/proc
        //    - Duel.SendtoDeck + CATEGORY_TOEXTRA / IsAbleToExtra -> ExtraDeck (without false Deck) vs IsAbleToDeckOrExtra -> Deck + ExtraDeck
        //    - aux.ToHandOrElse 4th arg custom oper (no false GY) & Duel.SendtoGrave(..., REASON_RULE) cleanup skip
        //    - aux.AddPersistentProcedure & custom aux.AddEquipProcedure target_zones / cost_zones
        //    - Passive EFFECT_TYPE_FIELD SetRange -> aura_scope_zones (not self_activate_ranges), dynamic effect setter isolation, and explicit_is_loc_mask with count query
        let round3_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                aux.AddPersistentProcedure(c,0,s.persfilter,CATEGORY_DISABLE,EFFECT_FLAG_DAMAGE_STEP,nil,nil,s.perscon,s.perscost,nil,s.persop)
                -- Passive EFFECT_TYPE_FIELD in hand (e.g. EFFECT_CANNOT_SUMMON)
                local e0=Effect.CreateEffect(c)
                e0:SetType(EFFECT_TYPE_FIELD)
                e0:SetRange(LOCATION_HAND)
                e0:SetCode(EFFECT_CANNOT_SUMMON)
                e0:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
                e0:SetTargetRange(1,0)
                c:RegisterEffect(e0)

                -- Effect 1: MoveToField + Summon + SpElimFilter(c,true,true) + ToHandOrElse custom 4th arg + SendtoGrave(REASON_RULE)
                local e1=Effect.CreateEffect(c)
                e1:SetCategory(CATEGORY_SUMMON+CATEGORY_TOEXTRA)
                e1:SetType(EFFECT_TYPE_IGNITION)
                e1:SetRange(LOCATION_MZONE)
                e1:SetCost(s.elim3_cost)
                e1:SetTarget(s.mtf_tg)
                e1:SetOperation(s.mtf_op)
                c:RegisterEffect(e1)

                -- Effect 3: Single trigger with c:IsLocation(LOCATION_GRAVE) + count query in condition
                local e3=Effect.CreateEffect(c)
                e3:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                e3:SetCode(EVENT_CUSTOM+id)
                e3:SetCondition(s.trigcon)
                e3:SetOperation(s.dyn_grant_op)
                c:RegisterEffect(e3)
            end
            function s.persfilter(c) return c:IsFaceup() end
            function s.perscon(e,tp,eg,ep,ev,re,r,rp) return true end
            function s.perscost(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return Duel.CheckReleaseGroupCost(tp,nil,1,false,nil,nil) end
                local g=Duel.SelectReleaseGroupCost(tp,nil,1,1,false,nil,nil)
                Duel.Release(g,REASON_COST)
            end
            function s.persop(e,tp,eg,ep,ev,re,r,rp) end
            function s.elim3_filter(c)
                return c:IsAbleToRemoveAsCost() and aux.SpElimFilter(c,false,true)
            end
            function s.elim3_cost(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return Duel.IsExistingMatchingCard(s.elim3_filter,tp,LOCATION_MZONE|LOCATION_GRAVE,0,1,nil) end
                local g=Duel.SelectMatchingCard(tp,s.elim3_filter,tp,LOCATION_MZONE|LOCATION_GRAVE,0,1,1,nil)
                Duel.Remove(g,POS_FACEUP,REASON_COST)
            end
            function s.extra_filter(c)
                return c:IsType(TYPE_FUSION) and c:IsAbleToExtra()
            end
            function s.mtf_tg(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return Duel.IsExistingMatchingCard(s.extra_filter,tp,LOCATION_GRAVE,0,1,nil) end
                Duel.SetOperationInfo(0,CATEGORY_TOEXTRA,nil,1,tp,LOCATION_GRAVE)
            end
            function s.mtf_op(e,tp,eg,ep,ev,re,r,rp)
                local tc=Duel.SelectMatchingCard(tp, nil, tp, LOCATION_DECK, 0, 1, 1, nil):GetFirst()
                if tc then
                    Duel.MoveToField(tc,tp,tp,LOCATION_SZONE,POS_FACEUP,true)
                    Duel.SendtoGrave(tc,REASON_RULE)
                end
                local sc=Duel.SelectMatchingCard(tp, nil, tp, LOCATION_HAND|LOCATION_MZONE, 0, 1, 1, nil):GetFirst()
                if sc then
                    Duel.Summon(tp,sc,true,nil)
                end
                local ec=Duel.SelectMatchingCard(tp, s.extra_filter, tp, LOCATION_GRAVE, 0, 1, 1, nil):GetFirst()
                if ec then
                    Duel.SendtoDeck(ec,nil,SEQ_DECKSHUFFLE,REASON_EFFECT)
                end
                local hc=Duel.SelectMatchingCard(tp, nil, tp, LOCATION_DECK, 0, 1, 1, nil):GetFirst()
                if hc then
                    aux.ToHandOrElse(hc,tp,aux.TRUE,function(ag) Duel.SpecialSummon(ag,0,tp,tp,false,false,POS_FACEUP) end,aux.Stringid(id,0))
                end
            end
            function s.trigcon(e,tp,eg,ep,ev,re,r,rp)
                return e:GetHandler():IsLocation(LOCATION_GRAVE)
                    and Duel.GetMatchingGroupCount(nil,tp,LOCATION_ONFIELD,0,nil)>0
            end
            function s.dyn_grant_op(e,tp,eg,ep,ev,re,r,rp)
                local c=e:GetHandler()
                local tc=Duel.GetFirstTarget()
                local ge=Effect.CreateEffect(c)
                ge:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
                ge:SetRange(LOCATION_REMOVED)
                ge:SetCost(s.inner_only_cost)
                tc:RegisterEffect(ge)
                local de=Effect.CreateEffect(c)
                de:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_O)
                de:SetRange(LOCATION_GRAVE)
                c:RegisterEffect(de)
            end
            function s.inner_only_cost(e,tp,eg,ep,ev,re,r,rp,chk)
                if chk==0 then return true end
                Duel.DiscardHand(tp,nil,1,1,REASON_COST+REASON_DISCARD)
            end
        "#;
        let r3_prof = analyze_lua_script(round3_lua, &dummy_card, &global_libs).unwrap();
        assert!(
            r3_prof.target_zones.contains(&CanonicalZone::OnField),
            "aux.AddPersistentProcedure must populate target_zones with OnField"
        );
        assert!(
            r3_prof.cost_zones.contains(&CanonicalZone::OnField)
                && r3_prof.cost_zones.contains(&CanonicalZone::GY)
                && r3_prof.cost_zones.contains(&CanonicalZone::Banished),
            "aux.SpElimFilter(c, false, true) with 3rd arg includemzone=true must preserve both OnField and GY in cost_zones"
        );
        assert!(
            r3_prof.resolution_to_zones.contains(&CanonicalZone::OnField)
                && r3_prof.resolution_to_zones.contains(&CanonicalZone::ExtraDeck)
                && r3_prof.resolution_to_zones.contains(&CanonicalZone::Hand)
                && !r3_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                && !r3_prof.resolution_to_zones.contains(&CanonicalZone::GY),
            "MoveToField/Summon -> OnField, SendtoDeck+CATEGORY_TOEXTRA -> ExtraDeck (without false Deck), and ToHandOrElse(4th arg)/SendtoGrave(REASON_RULE) must not fabricate GY in resolution_to_zones: {:?}",
            r3_prof.resolution_to_zones
        );
        assert!(
            r3_prof
                .directed_edges
                .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                && !r3_prof
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
            "Duel.Summon with LOCATION_HAND|LOCATION_MZONE (Gemini) must strip LOC_MZONE and emit Hand -> OnField without OnField -> OnField"
        );
        assert_eq!(
            r3_prof.self_activate_ranges,
            BTreeSet::from([CanonicalZone::GY]),
            "e3 (e:GetHandler():IsLocation(LOCATION_GRAVE) + count query) must populate GY, while dynamically registered ge (LOCATION_REMOVED) must not pollute self_activate_ranges"
        );
        assert!(
            r3_prof.aura_scope_zones.contains(&CanonicalZone::Hand),
            "Passive EFFECT_TYPE_FIELD in hand (e0) must populate aura_scope_zones with Hand"
        );

        // 8. Summon-origin history checks (GetSummonLocation / IsCardSummonLocation / IsSummonLocation / CHAININFO_TRIGGERING_SUMMON_LOCATION)
        //     and single-arg Auxiliary.addLizardCheck(c) must not leak historical zones, while s.pendulum_level must emit ExtraDeck -> OnField
        let summon_hist_and_lizard_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                Auxiliary.addLizardCheck(c)
                local e1=Effect.CreateEffect(c)
                e1:SetType(EFFECT_TYPE_FIELD)
                e1:SetCode(EFFECT_DISABLE)
                e1:SetRange(LOCATION_MZONE)
                e1:SetTargetRange(LOCATION_MZONE,LOCATION_MZONE)
                e1:SetTarget(s.distg)
                c:RegisterEffect(e1)
                local e2=Effect.CreateEffect(c)
                e2:SetType(EFFECT_TYPE_FIELD)
                e2:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
                e2:SetCode(EFFECT_CANNOT_ACTIVATE)
                e2:SetRange(LOCATION_MZONE)
                e2:SetTargetRange(0,1)
                e2:SetValue(s.aclimit)
                c:RegisterEffect(e2)
            end
            function s.distg(e,c)
                local sloc=c:GetSummonLocation()
                return (sloc&LOCATION_DECK)~=0 or c:GetSummonLocation()==LOCATION_EXTRA or c:IsCardSummonLocation(LOCATION_HAND)
            end
            function s.aclimit(e,re,tp)
                local rc=re:GetHandler()
                local tsloc=Duel.GetChainInfo(0,CHAININFO_TRIGGERING_SUMMON_LOCATION)
                return rc:IsOnField() and (rc:IsSummonLocation(LOCATION_EXTRA) or tsloc==LOCATION_GRAVE)
            end
        "#;
        let sh_prof =
            analyze_lua_script(summon_hist_and_lizard_lua, &dummy_card, &global_libs).unwrap();
        assert_eq!(
            sh_prof.all_zones,
            BTreeSet::from([CanonicalZone::OnField]),
            "Summon-origin history checks and Auxiliary.addLizardCheck(c) must not leak Deck, ExtraDeck, Hand, or GY into all_zones: {:?}",
            sh_prof
        );
        assert_eq!(
            sh_prof.aura_scope_zones,
            BTreeSet::from([CanonicalZone::OnField]),
            "Summon-origin history checks must not leak Deck, ExtraDeck, Hand, or GY into aura_scope_zones: {:?}",
            sh_prof.aura_scope_zones
        );

        let ed_pend_card = make_sample_card(
            900002,
            "Extra Pendulum Probe",
            CardType::MONSTER | CardType::XYZ | CardType::PENDULUM | CardType::EFFECT,
            "Sample Extra Deck Pendulum.",
        );
        let ed_pend_lua = r#"
            local s,id=GetID()
            function s.initial_effect(c)
                c:EnableReviveLimit()
                Pendulum.AddProcedure(c,false)
            end
            s.pendulum_level=7
        "#;
        let ed_pend_prof = analyze_lua_script(ed_pend_lua, &ed_pend_card, &global_libs).unwrap();
        assert!(
            ed_pend_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                && ed_pend_prof
                    .resolution_from_zones
                    .contains(&CanonicalZone::ExtraDeck)
                && ed_pend_prof
                    .resolution_to_zones
                    .contains(&CanonicalZone::OnField)
                && ed_pend_prof
                    .directed_edges
                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
            "s.pendulum_level assignment must record ExtraDeck -> OnField Pendulum Summon transition: {:?}",
            ed_pend_prof
        );
    }

    #[test]
    fn lua54_nine_dimension_profile_comparison_and_real_corpus_slice_invariants() {
        use std::collections::BTreeSet;
        use ygo_psct_core::db::CardIndex;

        let index = CardIndex::try_cached_full_corpus_index().expect("deserialize cards-index.bin");

        // Verify diff_dimension FN vs FP separation across dimensions
        let mut lua_p = CardZoneProfile::default();
        lua_p.target_zones.insert(CanonicalZone::GY);
        lua_p.target_controllers.insert(SimpleController::Either);
        lua_p
            .directed_edges
            .insert((CanonicalZone::GY, CanonicalZone::OnField));

        let mut comp_p = CardZoneProfile::default();
        comp_p.target_zones.insert(CanonicalZone::OnField);
        comp_p
            .target_controllers
            .insert(SimpleController::SelfControl);
        comp_p
            .directed_edges
            .insert((CanonicalZone::OnField, CanonicalZone::OnField));

        assert!(!lua_p.matches_dimension(&comp_p, LuaZoneDim::TargetZones));
        assert_eq!(
            CardZoneProfile::diff_dimension(&lua_p, &comp_p, LuaZoneDim::TargetZones),
            (vec!["GY".to_string()], vec!["OnField".to_string()])
        );
        assert_eq!(
            CardZoneProfile::diff_dimension(&lua_p, &comp_p, LuaZoneDim::TargetController),
            (vec!["Either".to_string()], vec!["SelfControl".to_string()])
        );
        assert_eq!(
            CardZoneProfile::diff_dimension(&lua_p, &comp_p, LuaZoneDim::DirectedEdges),
            (
                vec!["GY->OnField".to_string()],
                vec!["OnField->OnField".to_string()]
            )
        );

        // If data/card-scripts is present locally, validate a fast curated slice of real official EDOPro scripts
        let scripts_root = default_lua_scripts_dir();
        if scripts_root.join("official").exists() {
            let global_libs = load_cached_global_lua_libraries(&scripts_root);
            assert!(
                global_libs.len() >= 850,
                "Expected >= 850 global EDOPro helper summaries (including Stmt::Do and Stmt::Assignment helpers), got {}",
                global_libs.len()
            );
            for expected_global in [
                "Fusion.BanishMaterial",
                "Fusion.ShuffleMaterial",
                "Fusion.OnFieldMat",
                "Auxiliary.bfgcost",
                "aux.bfgcost",
                "Cost.SelfRelease",
                "Witchcrafter.DiscardCost",
                "Witchcrafter.TributeAndDiscardCost",
                "DragonRuler.SelfDiscardToGraveCost",
                "SForce.BanishCost",
                "Drytron.TributeCost",
                "Vernusylph.CreateSpSummonEffect",
            ] {
                assert!(
                    global_libs.contains_key(expected_global),
                    "Global library loader must extract {expected_global}"
                );
            }

            let modern_report = cached_modern_lua_zone_report();
            let official_lua_profile = |card: &ygo_psct_core::types::CardData| -> CardZoneProfile {
                if let Ok(pos) = modern_report
                    .card_records
                    .binary_search_by_key(&card.id, |r| r.card_id)
                {
                    modern_report.card_records[pos].lua_profile.clone()
                } else {
                    let src = std::fs::read_to_string(
                        scripts_root.join(format!("official/c{}.lua", card.id)),
                    )
                    .expect("official lua script");
                    analyze_lua_script(&src, card, &global_libs).expect("parse lua")
                }
            };

            // 1. Called by the Grave (24224830): targets 1 monster in opponent's GY, banishes it
            let cbtg = index.get_card(24224830).expect("Called by the Grave");
            let cbtg_lua = official_lua_profile(cbtg);
            let cbtg_cmp = analyze_compiler_profile(cbtg, index);
            assert_eq!(cbtg_lua.target_zones, BTreeSet::from([CanonicalZone::GY]));
            assert_eq!(cbtg_cmp.target_zones, BTreeSet::from([CanonicalZone::GY]));
            assert_eq!(
                cbtg_lua.target_controllers,
                BTreeSet::from([SimpleController::OpponentControl])
            );
            assert_eq!(
                cbtg_cmp.target_controllers,
                BTreeSet::from([SimpleController::OpponentControl])
            );

            // 2. Dual Avatar Feet - Armored Un-Gyo (7631534): Lua and compiler target OnField without leaking summon-origin ExtraDeck
            let un_gyo = index.get_card(7631534).expect("Armored Un-Gyo");
            let un_gyo_lua = official_lua_profile(un_gyo);
            let un_gyo_cmp = analyze_compiler_profile(un_gyo, index);
            assert_eq!(
                un_gyo_lua.target_zones,
                BTreeSet::from([CanonicalZone::OnField])
            );
            assert!(
                !un_gyo_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !un_gyo_cmp.all_zones.contains(&CanonicalZone::ExtraDeck)
            );

            // 3. Paleozoic Leanchoilia (1154611): Lua targets Banished with Either controller
            let lean = index.get_card(1154611).expect("Paleozoic Leanchoilia");
            let lean_lua = official_lua_profile(lean);
            assert_eq!(
                lean_lua.target_zones,
                BTreeSet::from([CanonicalZone::Banished])
            );
            assert_eq!(
                lean_lua.target_controllers,
                BTreeSet::from([SimpleController::Either])
            );
            assert!(
                !lean_lua.aura_scope_zones.contains(&CanonicalZone::Banished)
                    && lean_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && lean_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && lean_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c1154611 Paleozoic Leanchoilia dynamic EFFECT_LEAVE_FIELD_REDIRECT must route OnField -> Banished instead of aura_scope_zones"
            );

            // 4. Defect 1 real scripts: file-scope local location constants & 0x7f (LOC_ALL)
            for (card_id, expected_zones) in [
                (
                    33114323u32,
                    BTreeSet::from([
                        CanonicalZone::OnField,
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                    ]),
                ), // Metalsilver Armor
                (
                    14283055,
                    BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::Deck,
                        CanonicalZone::ExtraDeck,
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                        CanonicalZone::OnField,
                    ]),
                ), // Concours de Cuisine
                (
                    5829717,
                    BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::Deck,
                        CanonicalZone::ExtraDeck,
                        CanonicalZone::GY,
                        CanonicalZone::OnField,
                    ]),
                ), // Dark Magician the Knight of Dragon Magic
                (
                    33298291,
                    BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::Deck,
                        CanonicalZone::GY,
                        CanonicalZone::OnField,
                    ]),
                ), // Dances with Beasts
                (
                    38505587,
                    BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::Deck,
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                        CanonicalZone::OnField,
                    ]),
                ), // Moremarshmallon
            ] {
                let card = index.get_card(card_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.all_zones, expected_zones,
                    "File-scope local location constant resolution failed on c{card_id} ({})",
                    card.name
                );
            }
            let psi_blocker = index.get_card(29417188).expect("Psi-Blocker");
            let psi_lua = official_lua_profile(psi_blocker);
            assert!(
                psi_lua.aura_scope_zones.is_empty(),
                "0x7f in SetTargetRange(0x7f,0x7f) on c29417188 must evaluate to LOC_ALL and not leak partial aura_scope_zones"
            );

            // 5. Defect 2 real scripts: higher-order / parameterized handlers & Cost.AND combinators
            let dragondark = index.get_card(56713174).expect("Thunder Dragondark");
            let dd_lua = official_lua_profile(dragondark);
            assert!(
                dd_lua.resolution_from_zones.contains(&CanonicalZone::Deck)
                    && dd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                "s.thtg(s.dragondarkfilter) on c56713174 must resolve Deck -> Hand"
            );

            let forwarder = index
                .get_card(60238002)
                .expect("Interdimensional Matter Forwarder");
            let fwd_lua = official_lua_profile(forwarder);
            assert_eq!(
                fwd_lua.target_zones,
                BTreeSet::from([CanonicalZone::OnField]),
                "s.rmvtg(s.rmvfilter1) on c60238002 must preserve target_zones = [OnField]"
            );

            let saber_comb = index.get_card(35240714).expect("Saber Combination");
            let sc_lua = official_lua_profile(saber_comb);
            assert_eq!(
                sc_lua.resolution_from_zones,
                BTreeSet::from([CanonicalZone::Hand, CanonicalZone::Deck]),
                "s.sptg(LOCATION_HAND|LOCATION_DECK) on c35240714 must extract Hand and Deck"
            );

            let sacred_summoner = index
                .get_card(22734799)
                .expect("Summoner of the Sacred Beasts");
            let ss_lua = official_lua_profile(sacred_summoner);
            assert_eq!(
                ss_lua.resolution_from_zones,
                BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY]),
                "s.sptg(LOCATION_HAND|LOCATION_GRAVE) on c22734799 must extract Hand and GY"
            );
            assert_eq!(
                ss_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::GY,
                    CanonicalZone::Banished
                ]),
                "Cost.Discard(...) + Cost.SelfReveal + Cost.SelfBanish on c22734799 must extract Hand, GY, Banished"
            );

            let rafflesia = index.get_card(6511113).expect("Traptrix Rafflesia");
            let raf_lua = official_lua_profile(rafflesia);
            assert_eq!(
                raf_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Deck,
                    CanonicalZone::GY,
                    CanonicalZone::XyzMaterial
                ]),
                "Cost.AND(Cost.DetachFromSelf(1), s.effcost) on c6511113 must extract both XyzMaterial and Deck -> GY"
            );

            let mind_master = index.get_card(96782886).expect("Mind Master");
            let mm_lua = official_lua_profile(mind_master);
            assert_eq!(
                mm_lua.cost_zones,
                BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY]),
                "Cost.AND(Cost.PayLP(800), s.spcost) on c96782886 must extract OnField -> GY"
            );

            let batlamyus = index
                .get_card(64414267)
                .expect("Darktellarknight Batlamyus");
            let bat_lua = official_lua_profile(batlamyus);
            assert_eq!(
                bat_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::GY,
                    CanonicalZone::XyzMaterial
                ]),
                "Cost.AND(Cost.DetachFromSelf(1), Cost.Discard()) on c64414267 must extract XyzMaterial, Hand, GY"
            );

            let checkker = index.get_card(77435268).expect("Checkker");
            let chk_lua = official_lua_profile(checkker);
            assert_eq!(
                chk_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::GY,
                    CanonicalZone::Banished,
                    CanonicalZone::OnField
                ]),
                "Cost.SelfTribute + Cost.AND(Cost.SelfBanish, Cost.Discard()) on c77435268 must extract Hand, GY, Banished, OnField"
            );

            // 6. Defect 3 real scripts: multi-zone range_mask costs, ReleaseGroup signatures, s.costfilter isolation, REASON_COST in tg_fn
            let red_eyes_soul = index.get_card(6556909).expect("Red-Eyes Soul");
            let res_lua = official_lua_profile(red_eyes_soul);
            assert_eq!(
                res_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::OnField,
                    CanonicalZone::GY
                ]),
                "SetRange(LOCATION_HAND|LOCATION_MZONE) + Cost.SelfToGrave on c6556909 must include both Hand and OnField"
            );

            let rikka_princess = index.get_card(132308).expect("Rikka Princess");
            let rp_lua = official_lua_profile(rikka_princess);
            assert_eq!(
                rp_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::GY,
                    CanonicalZone::Deck,
                    CanonicalZone::OnField
                ])
            );
            assert!(
                rp_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && !rp_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                "c132308 Rikka Princess must emit OnField -> GY for tribute cost and not bogus Hand -> GY"
            );

            for field_tribute_id in [483u32, 94183877, 96540] {
                let card = index.get_card(field_tribute_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.cost_zones,
                    BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY]),
                    "c{field_tribute_id} ({}) must record cost_zones = [OnField, GY] without s.costfilter existence-check pollution",
                    card.name
                );
            }

            let cowrie = index.get_card(5993144).expect("Swallow's Cowrie");
            let cow_lua = official_lua_profile(cowrie);
            assert_eq!(
                cow_lua.cost_zones,
                BTreeSet::from([
                    CanonicalZone::Hand,
                    CanonicalZone::OnField,
                    CanonicalZone::GY
                ]),
                "SelectReleaseGroupCost with use_hand=true on c5993144 must record Hand, OnField, GY without Deck pollution"
            );

            // 7. Defect 4 real scripts: EFFECT_SPSUMMON_PROC SELF_RANGES guard & Ritual.CreateProc variable tracking
            let tzolkin = index.get_card(1686814).expect("Ultimaya Tzolkin");
            let tz_lua = official_lua_profile(tzolkin);
            assert!(
                tz_lua.self_activate_ranges.is_empty(),
                "EFFECT_SPSUMMON_PROC with SetRange(LOCATION_EXTRA) on c1686814 must not insert ExtraDeck into self_activate_ranges"
            );

            let rasenryu = index
                .get_card(410904)
                .expect("Awakening of the Possessed - Rasenryu");
            let ras_lua = official_lua_profile(rasenryu);
            assert_eq!(
                ras_lua.self_activate_ranges,
                BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY]),
                "EFFECT_SPSUMMON_PROC with SetRange(LOCATION_HAND|LOCATION_DECK) + EVENT_TO_GRAVE single trigger on c410904 must insert Hand and GY (without Deck) into self_activate_ranges"
            );
            assert!(ras_lua.all_zones.contains(&CanonicalZone::GY));

            let rehearsal = index.get_card(20448151).expect("Clown Crew Rehearsal");
            let reh_lua = official_lua_profile(rehearsal);
            assert_eq!(
                reh_lua.self_activate_ranges,
                BTreeSet::from([CanonicalZone::GY]),
                "local e2 = Ritual.CreateProc(...) followed by e2:SetRange(LOCATION_GRAVE) on c20448151 must be tracked"
            );
            assert!(
                reh_lua.cost_zones.contains(&CanonicalZone::Banished),
                "e2:SetCost(Cost.SelfBanish) on Ritual.CreateProc variable e2 on c20448151 must be tracked"
            );

            // 8. Defect 5 real scripts: pure count queries & conditional clauses do not pollute all_zones or resolution_from_zones
            let moon_gardna = index.get_card(336601).expect("Moon Gardna");
            let mg_lua = official_lua_profile(moon_gardna);
            let mg_cmp = analyze_compiler_profile(moon_gardna, index);
            assert!(
                !mg_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && !mg_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "GetFieldGroupCount in s.thtg on c336601 must not fabricate OnField -> Hand"
            );
            assert_eq!(
                mg_lua, mg_cmp,
                "c336601 Moon Gardna must match across all 9 dimensions without conditional OnField pollution"
            );

            let rikka_cmp = analyze_compiler_profile(rikka_princess, index);
            assert_eq!(
                rp_lua, rikka_cmp,
                "c132308 Rikka Princess must match across all 9 dimensions without discon LOCATION_MZONE condition pollution"
            );

            let flick_clown = index.get_card(209710).expect("Flick Clown");
            let fc_lua = official_lua_profile(flick_clown);
            let fc_cmp = analyze_compiler_profile(flick_clown, index);
            assert_eq!(
                fc_lua.all_zones,
                BTreeSet::from([CanonicalZone::Hand, CanonicalZone::Deck]),
                "c209710 Flick Clown s.drcon field/hand count condition must not pollute all_zones with OnField"
            );
            assert!(
                fc_lua.cost_zones.is_empty() && fc_cmp.cost_zones.is_empty(),
                "c209710 Flick Clown LP cost must not pollute cost_zones with OnField"
            );

            let hymnist = index.get_card(373085).expect("Firebrand Hymnist");
            let hym_lua = official_lua_profile(hymnist);
            let hym_cmp = analyze_compiler_profile(hymnist, index);
            assert_eq!(
                hym_lua.all_zones,
                BTreeSet::from([CanonicalZone::Deck, CanonicalZone::GY]),
                "c373085 Firebrand Hymnist Duel.GetFieldGroupCount(tp, 0, LOCATION_ONFIELD) count scaling must not pollute all_zones with OnField"
            );
            assert_eq!(
                hym_lua, hym_cmp,
                "c373085 Firebrand Hymnist must match across all 9 dimensions"
            );

            let hero_flash = index.get_card(191749).expect("Hero Flash!!");
            let hf_lua = official_lua_profile(hero_flash);
            assert_eq!(
                hf_lua.resolution_from_zones,
                BTreeSet::from([CanonicalZone::Deck]),
                "GetMatchingGroup for RegisterEffect in s.activate on c191749 must not pollute resolution_from_zones with OnField"
            );
            assert!(
                !hf_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c191749 must not fabricate OnField -> OnField"
            );

            let thomas = index.get_card(41546).expect("D/D Savant Thomas");
            let th_lua = official_lua_profile(thomas);
            assert_eq!(
                th_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::ExtraDeck, CanonicalZone::Hand),
                    (CanonicalZone::OnField, CanonicalZone::GY),
                    (CanonicalZone::Deck, CanonicalZone::OnField),
                ]),
                "c41546 D/D Savant Thomas must not fabricate cross-term edges Deck -> GY or OnField -> OnField"
            );
            assert!(
                th_lua.target_zones.contains(&CanonicalZone::OnField)
                    && !th_lua.target_controllers.is_empty(),
                "c41546 D/D Savant Thomas targeting LOCATION_PZONE must preserve OnField in target_zones and controller in target_controllers"
            );

            let magnum = index.get_card(43227).expect("Magnum the Reliever");
            let mag_lua = official_lua_profile(magnum);
            let mag_cmp = analyze_compiler_profile(magnum, index);
            assert!(
                mag_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                    && mag_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Hand))
                    && !mag_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                    && !mag_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Deck))
                    && !mag_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !mag_cmp.all_zones.contains(&CanonicalZone::ExtraDeck),
                "c43227 Magnum the Reliever must not fabricate cross-term edges GY -> Hand / Deck -> Deck or leak ExtraDeck"
            );

            // 9. Chained FunctionCall AST traversal (SelectMatchingCard(...):GetFirst(), GetMatchingGroup(...):GetClassCount(...))
            let tuspa = index.get_card(2089016).expect("Chronomaly Tuspa Rocket");
            let tuspa_lua = official_lua_profile(tuspa);
            let tuspa_cmp = analyze_compiler_profile(tuspa, index);
            assert!(
                tuspa_lua.cost_zones.contains(&CanonicalZone::Deck)
                    && tuspa_lua.cost_zones.contains(&CanonicalZone::ExtraDeck)
                    && tuspa_lua.cost_zones.contains(&CanonicalZone::GY)
                    && tuspa_cmp.resolution_from_zones == tuspa_lua.resolution_from_zones,
                "c2089016 Chronomaly Tuspa Rocket SelectMatchingCard(...):GetFirst() must record Deck, ExtraDeck, and GY in cost_zones without leaking into resolution_from_zones"
            );

            let chasma = index
                .get_card(4965193)
                .expect("Chasma, Dragon Ruler of Auroras");
            let chasma_lua = official_lua_profile(chasma);
            assert!(
                chasma_lua.cost_zones.contains(&CanonicalZone::Deck)
                    && chasma_lua.all_zones.contains(&CanonicalZone::Deck),
                "c4965193 Chasma must record Deck from chained SelectMatchingCard(...):GetFirst()"
            );

            let omega7 = index
                .get_card(6195332)
                .expect("Exstellarknight Constellar Ptolemy Ω7");
            let omega7_lua = official_lua_profile(omega7);
            assert!(
                !omega7_lua.all_zones.contains(&CanonicalZone::Banished),
                "c6195332 Ptolemy Ω7 GetMatchingGroup(...):GetClassCount(...) condition must not pollute all_zones with Banished"
            );

            for (chained_id, expected_zone) in [
                (9763474u32, CanonicalZone::GY),     // Haggard Lizardose
                (18859369, CanonicalZone::Hand),     // Chaos Grepher
                (24521325, CanonicalZone::Banished), // Template Skipper
            ] {
                let card = index.get_card(chained_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&expected_zone),
                    "Chained FunctionCall on c{chained_id} ({}) must record {expected_zone:?} in all_zones",
                    card.name
                );
            }

            // 10. Duel.GetTargetGroup & SetTargetCard private-zone masking + explicit_is_loc_mask priority
            let prominence = index
                .get_card(5439384)
                .expect("Birth of the Prominence Flame");
            let prom_lua = official_lua_profile(prominence);
            assert_eq!(
                prom_lua.target_zones,
                BTreeSet::from([CanonicalZone::GY]),
                "c5439384 Birth of the Prominence Flame Duel.GetTargetGroup must record target_zones = [GY] without ExtraDeck fallback"
            );

            for (set_tg_id, expected_tg_zones) in [
                (4606229u32, BTreeSet::from([CanonicalZone::GY])), // Numbers Last Hope
                (11711438, BTreeSet::from([CanonicalZone::OnField])), // Ancient Warriors Saga - Three Visits
                (22765132, BTreeSet::from([CanonicalZone::OnField])), // Performapal Call
                (60018643, BTreeSet::from([CanonicalZone::OnField])), // Cynet Codec
                (66399653, BTreeSet::from([CanonicalZone::OnField])), // Union Hangar
                (9061682, BTreeSet::from([CanonicalZone::GY])),       // Fabled Andwraith
            ] {
                let card = index.get_card(set_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.target_zones, expected_tg_zones,
                    "c{set_tg_id} ({}) SetTargetCard target_zones mismatch",
                    card.name
                );
                if set_tg_id == 11711438 {
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::GY),
                        "c11711438 Ancient Warriors Saga - Three Visits cloned effect must preserve GY: {:?}",
                        lua_prof
                    );
                }
            }

            // 11. Fusion.CreateSummonEff / SummonEffTG(params) / Ritual.CreateProc table, positional, and local params args
            for (fusion_ritual_id, expected_from_zone) in [
                (6172122u32, CanonicalZone::Deck),    // Red-Eyes Fusion
                (7394770, CanonicalZone::Deck),       // Brilliant Fusion
                (16494704, CanonicalZone::ExtraDeck), // Odd-Eyes Advent
                (2266498, CanonicalZone::Banished),   // Vendread Reunion
                (31855260, CanonicalZone::Banished),  // Myutant Cry
                (24484270, CanonicalZone::Banished), // Gem-Knight Phantom Quartz (local params table)
                (35705817, CanonicalZone::Deck),     // Ghost Fusion (positional args)
            ] {
                let card = index.get_card(fusion_ritual_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.contains(&expected_from_zone)
                        && lua_prof.all_zones.contains(&expected_from_zone),
                    "c{fusion_ritual_id} ({}) Fusion/Ritual proc must extract {expected_from_zone:?}",
                    card.name
                );
                if matches!(fusion_ritual_id, 6172122 | 7394770) {
                    assert!(
                        !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                        "c{fusion_ritual_id} ({}) Card.IsAbleToGrave must not emit bogus GY -> GY edge",
                        card.name
                    );
                }
                if fusion_ritual_id == 2266498 {
                    assert!(
                        lua_prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c2266498 Vendread Reunion customoperation Release must record OnField in resolution_from_zones alongside (OnField, GY): {:?}",
                        lua_prof
                    );
                }
                if fusion_ritual_id == 24484270 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, CanonicalZone::Deck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                        "c24484270 Gem-Knight Phantom Quartz local params Fusion.ShuffleMaterial must emit GY/Banished -> Deck"
                    );
                }
            }

            // 12. Self-handler SetOperationInfo(0, CATEGORY_*, c / e:GetHandler(), ...) & SetRange(LOCATION_DECK/EXTRA)
            for (self_move_id, expected_from) in [
                (938717u32, CanonicalZone::Hand), // Boot-Up Corporal - Command Dynamo
                (20715411, CanonicalZone::ExtraDeck), // D/D/D Zero Doom Queen Machinex
            ] {
                let card = index.get_card(self_move_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.contains(&expected_from),
                    "c{self_move_id} ({}) self-handler movement must record {expected_from:?} in resolution_from_zones",
                    card.name
                );
                if self_move_id == 938717 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c938717 Boot-Up Corporal - Command Dynamo must record (Hand, OnField), (GY, OnField), and targeted equip (OnField, OnField): {:?}",
                        lua_prof
                    );
                }
            }
            {
                let (non_self_range_id, expected_zone) = (21949879u32, CanonicalZone::ExtraDeck); // Performapal Gentrude
                let card = index.get_card(non_self_range_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&expected_zone),
                    "c{non_self_range_id} ({}) SetRange must record {expected_zone:?} in all_zones",
                    card.name
                );
            }

            // 13. Common EDOPro procedure, equip, persistent, Kaiju, Runick, Vernusylph, Malefic, and activity-counter calls
            let guardians = index.get_card(1118137).expect("Power of the Guardians");
            let guard_lua = official_lua_profile(guardians);
            assert!(
                guard_lua.all_zones.contains(&CanonicalZone::OnField),
                "c1118137 aux.AddEquipProcedure must populate all_zones with OnField"
            );

            let yaksha = index.get_card(2134346).expect("Yaksha");
            let yak_lua = official_lua_profile(yaksha);
            assert!(
                yak_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "c2134346 Spirit.AddProcedure must record OnField -> Hand"
            );

            let persistent = index.get_card(12117532).expect("Persistent procedure card");
            let pers_lua = official_lua_profile(persistent);
            assert_eq!(
                pers_lua.target_zones,
                BTreeSet::from([CanonicalZone::OnField]),
                "c12117532 aux.AddPersistentProcedure must populate target_zones = [OnField]"
            );

            let radian = index
                .get_card(28674152)
                .expect("Radian, the Multidimensional Kaiju");
            let rad_lua = official_lua_profile(radian);
            assert!(
                rad_lua.self_activate_ranges.contains(&CanonicalZone::Hand)
                    && rad_lua.cost_zones.contains(&CanonicalZone::OnField)
                    && rad_lua.cost_zones.contains(&CanonicalZone::GY),
                "c28674152 local e1,e2 = aux.AddKaijuProcedure(c) must populate Hand self-range and OnField/GY tribute cost"
            );

            let vernusylph_hills = index
                .get_card(9350312)
                .expect("Vernusylph of the Flourishing Hills");
            let vh_lua = official_lua_profile(vernusylph_hills);
            assert!(
                vh_lua.self_activate_ranges.contains(&CanonicalZone::Hand)
                    && vh_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && vh_lua.cost_zones.contains(&CanonicalZone::GY)
                    && vh_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                "c9350312 Vernusylph.AddSpSummonEffect must record Hand self-range, discard cost, and Deck -> Hand"
            );

            let malefic_ced = index.get_card(1710476).expect("Malefic Cyber End Dragon");
            let mced_lua = official_lua_profile(malefic_ced);
            assert!(
                mced_lua.cost_zones.contains(&CanonicalZone::ExtraDeck)
                    && mced_lua.cost_zones.contains(&CanonicalZone::Banished)
                    && mced_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c1710476 aux.AddMaleficSummonProcedure + EFFECT_SELF_DESTROY must record ExtraDeck/Banished cost and OnField -> GY"
            );

            let colossus = index.get_card(15291624).expect("Thunder Dragon Colossus");
            let col_lua = official_lua_profile(colossus);
            assert!(
                col_lua.all_zones.contains(&CanonicalZone::Hand)
                    && col_lua.aura_scope_zones.contains(&CanonicalZone::Hand)
                    && col_lua.aura_scope_zones.contains(&CanonicalZone::Deck)
                    && !col_lua.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)
                    && !col_lua.self_activate_ranges.contains(&CanonicalZone::Hand),
                "c15291624 EFFECT_CANNOT_TO_HAND must record Hand & Deck in aura_scope_zones/all_zones while Duel.AddCustomActivityCounter must not pollute self_activate_ranges: {:?}",
                col_lua
            );
            let act_counter_only_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    Duel.AddCustomActivityCounter(id,ACTIVITY_CHAIN,s.chainfilter)
                end
                function s.chainfilter(re,tp,cid)
                    return not (Duel.GetChainInfo(cid,CHAININFO_TRIGGERING_LOCATION)==LOCATION_HAND)
                end
            "#;
            let act_counter_prof =
                analyze_lua_script(act_counter_only_lua, colossus, &global_libs).unwrap();
            assert!(
                !act_counter_prof.all_zones.contains(&CanonicalZone::Hand)
                    && act_counter_prof.self_activate_ranges.is_empty(),
                "Duel.AddCustomActivityCounter precondition filter must not leak Hand into all_zones or self_activate_ranges: {:?}",
                act_counter_prof
            );

            // 14. Top-level local function, top-level filter alias, Cost.Choice, Cost.Reveal(LOCATION_EXTRA), Linguriboh, and symbolic SetTargetRange
            for (helper_card_id, expected_zone) in [
                (12908094u32, CanonicalZone::ExtraDeck), // top-level local function + chained SelectMatchingCard
                (21637210, CanonicalZone::OnField),      // top-level local function
                (40390147, CanonicalZone::GY),           // Cost.Choice table constructor
            ] {
                let card = index.get_card(helper_card_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&expected_zone),
                    "c{helper_card_id} ({}) must record {expected_zone:?} in all_zones",
                    card.name
                );
            }
            let linguriboh = index.get_card(24842059).expect("Linguriboh");
            let lin_lua = official_lua_profile(linguriboh);
            assert!(
                !lin_lua.all_zones.contains(&CanonicalZone::ExtraDeck),
                "c24842059 Linguriboh c:GetSummonLocation()==LOCATION_EXTRA in cost filter must not pollute all_zones with ExtraDeck"
            );

            // 15. Round 2 Defect 1 real scripts: Effect variable reuse (`e1`/`e2` rebound in same block)
            let illusion_of_chaos = index.get_card(12266229).expect("Illusion of Chaos");
            let ioc_lua = official_lua_profile(illusion_of_chaos);
            assert!(
                ioc_lua.self_activate_ranges.contains(&CanonicalZone::Hand)
                    && ioc_lua.resolution_from_zones.contains(&CanonicalZone::Deck)
                    && ioc_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && ioc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "c12266229 Illusion of Chaos rebinding e1 must preserve first e1 (Hand self-range, Deck search) and second e1 (OnField -> Hand, GY -> OnField)"
            );
            for tg_rebind_id in [32247099u32, 58004362] {
                let card = index.get_card(tg_rebind_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.contains(&CanonicalZone::GY),
                    "c{tg_rebind_id} ({}) rebinding effect variable must preserve GY in target_zones",
                    card.name
                );
            }

            // 16. Round 2 Defect 2 real scripts: EFFECT_TYPE_GRANT + SetLabelObject unregistered granted effects
            let sunny_canvas = index.get_card(89355716).expect("The Weather Sunny Canvas");
            let sc_lua = official_lua_profile(sunny_canvas);
            assert!(
                sc_lua.all_zones.contains(&CanonicalZone::Hand)
                    && sc_lua.all_zones.contains(&CanonicalZone::GY)
                    && sc_lua.self_activate_ranges.is_empty()
                    && sc_lua.aura_scope_zones.is_empty(),
                "c89355716 The Weather Sunny Canvas granted effect e2 must populate Hand and GY without adding monster MZONE to self_activate_ranges or aura_scope_zones: {:?}",
                sc_lua
            );
            let unveiling_mail = index
                .get_card(68663427)
                .expect("Reincarnation Unveiling Mail");
            let um_lua = official_lua_profile(unveiling_mail);
            assert!(
                um_lua.all_zones.contains(&CanonicalZone::Hand)
                    && um_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && um_lua.resolution_from_zones.contains(&CanonicalZone::OnField)
                    && um_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                    && um_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !um_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Hand)),
                "c68663427 Reincarnation Unveiling Mail c:GetEquipGroup() SendtoHand + XyzSummon must emit OnField -> Hand and ExtraDeck -> OnField without fabricating ExtraDeck -> Hand: {:?}",
                um_lua
            );
            let sanctuary = index.get_card(1295111).expect("Salamangreat Sanctuary");
            let sanc_lua = official_lua_profile(sanctuary);
            let sanc_cmp = analyze_compiler_profile(sanctuary, index);
            assert!(
                sanc_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && sanc_lua.aura_scope_zones.is_empty()
                    && !sanc_cmp.cost_zones.contains(&CanonicalZone::OnField),
                "c1295111 Salamangreat Sanctuary granted Link Summon effect must record ExtraDeck without ExtraDeck aura leak or OnField LP cost leak: {:?}",
                sanc_lua
            );

            // 17. Round 2 Defect 3 real scripts: Xyz overlay APIs (:GetOverlayGroup, :GetOverlayCount, CheckRemoveOverlayCard, EFFECT_TYPE_XMATERIAL) & Xyz.AddProcedure(alterf, op)
            for xyz_mat_id in [
                52159691u32, // Raider's Wing
                13486638,    // Raidraptor's Phantom Knights Claw
                82496097,    // Time Thief Bezel Ship
                84433129,    // Star Ryzeal
                25853045,    // Full Armored Black Ray Lancer
                35537251,    // Battlin' Boxer Shadow
                60158866,    // Seventh Eternity
                63992027,    // Double Cipher
                77675029,    // Exosister Karmael
            ] {
                let card = index.get_card(xyz_mat_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::XyzMaterial),
                    "c{xyz_mat_id} ({}) must record XyzMaterial in all_zones",
                    card.name
                );
                if matches!(xyz_mat_id, 52159691 | 13486638 | 82496097) {
                    assert!(
                        lua_prof.cost_zones.contains(&CanonicalZone::XyzMaterial),
                        "c{xyz_mat_id} ({}) must record XyzMaterial in cost_zones",
                        card.name
                    );
                }
            }

            // 18. Round 2 Defect 4 real scripts: Fusion.AddContactProc & Stmt::LocalAssignment summon procedures
            let abc = index.get_card(1561110).expect("ABC-Dragon Buster");
            let abc_lua = official_lua_profile(abc);
            assert!(
                abc_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && abc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && abc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                "c1561110 ABC-Dragon Buster Fusion.AddContactProc must record OnField/GY -> Banished and ExtraDeck -> OnField"
            );

            // 19. Round 2 Defect 5 real scripts: custom cost calling aux.bfgcost, reveal costs (:IsPublic / ConfirmCards), and IsAbleToExtraAsCost
            let dark_spell_regen = index.get_card(12930501).expect("Dark Spell Regeneration");
            let dsr_lua = official_lua_profile(dark_spell_regen);
            assert!(
                dsr_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !dsr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                "c12930501 Dark Spell Regeneration calling aux.bfgcost must emit GY -> Banished and not mispair Hand -> Banished"
            );
            {
                let reveal_cost_id = 2139640u32;
                let card = index.get_card(reveal_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::Hand),
                    "c{reveal_cost_id} ({}) reveal cost must record Hand in cost_zones",
                    card.name
                );
            }
            for extra_cost_id in [3779662u32, 30864377, 35014241, 42160203] {
                let card = index.get_card(extra_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::ExtraDeck),
                    "c{extra_cost_id} ({}) IsAbleToExtraAsCost / IsAbleToDeckOrExtraAsCost must record ExtraDeck in cost_zones",
                    card.name
                );
            }

            // 20. Round 2 Defect 6 real scripts: Passive SINGLE_RANGE aura vs self_activate_ranges & player-target SetValue(s.aclimit)
            let converging_wills = index.get_card(291414).expect("Converging Wills Dragon");
            let cw_lua = official_lua_profile(converging_wills);
            assert!(
                cw_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && !cw_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && cw_lua.aura_scope_zones.contains(&CanonicalZone::GY),
                "c291414 Converging Wills Dragon reveal cost + passive EFFECT_CHANGE_CODE must record Hand in cost_zones and GY in aura_scope_zones (not self_activate_ranges)"
            );
            let wizard_buster = index
                .get_card(2602411)
                .expect("Wizard Buster Destruction Sword");
            let wb_lua = official_lua_profile(wizard_buster);
            assert!(
                wb_lua.aura_scope_zones.contains(&CanonicalZone::GY),
                "c2602411 Wizard Buster Destruction Sword EFFECT_CANNOT_ACTIVATE SetValue(s.aclimit) must record GY in aura_scope_zones"
            );

            // 21. Sub-field location bits (LOCATION_PZONE, LOCATION_FZONE, LOCATION_STZONE, LOCATION_MMZONE, LOCATION_EMZONE) in target filtering
            for subfield_tg_id in [
                2359348u32, // Pendulum Area
                2368215,    // Abyss Actor - Hyper Director
                5153769,    // Majespecter Gust
                11688916,   // Solfachord Primoa
                15582767,   // Echo Oscillation
                15936370,   // Pandora's Jewelry Box
                26638543,   // Metrognome
                28720123,   // Dinomight Powerload, the Dracoslayer
            ] {
                let card = index.get_card(subfield_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.contains(&CanonicalZone::OnField)
                        && !lua_prof.target_controllers.is_empty(),
                    "c{subfield_tg_id} ({}) targeting LOCATION_PZONE/FZONE/STZONE must preserve OnField in target_zones and controller in target_controllers",
                    card.name
                );
            }

            // 22. Single-trigger (EFFECT_TYPE_SINGLE + EFFECT_TYPE_TRIGGER_O/F) implicit destination zone inference when range_mask == 0
            for (single_trig_id, expected_self_zone) in [
                (269012u32, CanonicalZone::GY),     // Mound of the Bound Creator
                (561300, CanonicalZone::GY),        // Poisonous Viper (EVENT_TO_GRAVE)
                (1047075, CanonicalZone::GY),       // Fighting Flame Swordsman
                (5177985, CanonicalZone::Banished), // Shiranui Swordmaster
                (3111207, CanonicalZone::Hand),     // Lappis Dragon
                (6311717, CanonicalZone::Hand),     // Fortune Fairy Hikari
            ] {
                let card = index.get_card(single_trig_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&expected_self_zone),
                    "c{single_trig_id} ({}) single-trigger effect must infer {expected_self_zone:?} in self_activate_ranges",
                    card.name
                );
                if single_trig_id == 3111207 {
                    assert!(
                        lua_prof.cost_zones.contains(&CanonicalZone::Hand),
                        "c3111207 Lappis Dragon reveal cost must record Hand in cost_zones"
                    );
                }
            }
            let canopic = index.get_card(1490690).expect("Canopic Protector");
            let canopic_lua = official_lua_profile(canopic);
            assert!(
                canopic_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && canopic_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && canopic_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && canopic_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c1490690 Canopic Protector single-trigger Duel.SSet(tp, c) must record GY -> OnField and OnField -> Banished"
            );

            // 23. :IsOnField, CATEGORY_LEAVE_GRAVE, equip APIs, Duel.GetFieldCard, PlaceFieldSpell/ActivateFieldSpell, ChangePosition, SetUniqueOnField, AddNormalSummonProcedure
            for is_onfield_id in [2926176u32, 11132674, 11895663, 13482262, 30271097] {
                let card = index.get_card(is_onfield_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::OnField),
                    "c{is_onfield_id} ({}) :IsOnField / Card.IsOnField must record OnField in all_zones",
                    card.name
                );
            }
            for (leave_gy_id, expected_dst) in [
                (1735088u32, CanonicalZone::XyzMaterial), // Wind-Up Zenmaintenance
                (23689428, CanonicalZone::XyzMaterial),   // Infinitrack Goliath
                (15415552, CanonicalZone::XyzMaterial),   // Mortilux Heruvur
            ] {
                let card = index.get_card(leave_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, expected_dst)),
                    "c{leave_gy_id} ({}) CATEGORY_LEAVE_GRAVE must record GY -> {expected_dst:?}",
                    card.name
                );
            }
            let bb_swordmaster = index
                .get_card(3428069)
                .expect("Buster Blader, the Destruction Swordmaster");
            let bbs_lua = official_lua_profile(bb_swordmaster);
            assert!(
                bbs_lua.target_zones == BTreeSet::from([CanonicalZone::GY])
                    && bbs_lua
                        .target_controllers
                        .contains(&SimpleController::OpponentControl)
                    && bbs_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && bbs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && bbs_lua.cost_zones.contains(&CanonicalZone::OnField)
                    && bbs_lua.cost_zones.contains(&CanonicalZone::GY)
                    && bbs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c3428069 :GetEquipGroup() + SendtoGrave(REASON_COST) and SetTargetCard must record OnField -> GY cost and GY -> OnField equip"
            );
            let fav_hero = index.get_card(11881272).expect("Favorite Hero");
            let fh_lua = official_lua_profile(fav_hero);
            assert!(
                fh_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c11881272 Favorite Hero Duel.ActivateFieldSpell must record Deck -> OnField"
            );
            let camelot = index.get_card(15635751).expect("Camelot");
            let cam_lua = official_lua_profile(camelot);
            assert!(
                cam_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c15635751 Camelot Duel.PlaceFieldSpell must record Deck -> OnField"
            );
            for onfield_api_id in [359563u32, 2220237, 4280258] {
                let card = index.get_card(onfield_api_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::OnField),
                    "c{onfield_api_id} ({}) ChangePosition / SetUniqueOnField / GetLinkedZone / AddNormalSummonProcedure must record OnField",
                    card.name
                );
            }

            // 24. Continuous non-activated SetTarget (Zoroa) & non-movement effects must not hallucinate resolution_from_zones
            let zoroa = index
                .get_card(95911373)
                .expect("Zoroa, the Magistus Conflagrant Calamity");
            let zoroa_lua = official_lua_profile(zoroa);
            assert!(
                !zoroa_lua.aura_scope_zones.contains(&CanonicalZone::OnField),
                "c95911373 Zoroa continuous EFFECT_CANNOT_TRIGGER SetTarget(s.attg) must not pollute aura_scope_zones with OnField"
            );
            for non_move_id in [111280u32, 269510, 917796, 2099841, 3259760] {
                let card = index.get_card(non_move_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.is_empty(),
                    "c{non_move_id} ({}) non-movement effect must have empty resolution_from_zones, got {:?}",
                    card.name,
                    lua_prof.resolution_from_zones
                );
                if non_move_id == 111280 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::GY),
                        "c111280 Dark Magic Expanded precondition-only GY count must not leak GY into all_zones: {:?}",
                        lua_prof
                    );
                }
            }

            // 25. Dynamic e:SetCategory / e:SetOperation inside tg_fn (Vision with Eyes of Blue, Magia Magic, Cyberdark Invasion)
            let vision = index.get_card(35659410).expect("Vision with Eyes of Blue");
            let vis_lua = official_lua_profile(vision);
            assert!(
                vis_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && vis_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "c35659410 Vision with Eyes of Blue e:SetOperation(s.spop) inside s.acttg must preserve tg_is_reveal_cost (Hand in cost_zones) and Hand -> OnField"
            );
            let magia = index
                .get_card(59080)
                .expect("Magia Magic - Thunder of Judgment");
            let magia_lua = official_lua_profile(magia);
            assert!(
                magia_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && magia_lua.cost_zones
                        == BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY]),
                "c59080 Magia Magic dynamic e:SetCategory(CATEGORY_REMOVE) in s.target must record OnField -> Banished and cost_zones = [OnField, GY]"
            );
            let invasion = index.get_card(1157683).expect("Cyberdark Invasion");
            let inv_lua = official_lua_profile(invasion);
            assert!(
                inv_lua.target_zones.contains(&CanonicalZone::OnField)
                    && inv_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && inv_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c1157683 Cyberdark Invasion dynamic e:SetCategory / e:SetProperty / e:SetOperation in s.select must record target_zones=[OnField], GY->OnField, and OnField->GY"
            );

            // 26. Round 2 Defect 7 real scripts: nested SummonProcSpec, modal SetTargetCard + SelectTarget, SelectTarget in cost_fn, GetDecktopGroup/EVENT_DRAW/EFFECT_DRAW_COUNT
            let megalith_unformed = index.get_card(69003792).expect("Megalith Unformed");
            let mu_lua = official_lua_profile(megalith_unformed);
            assert!(
                mu_lua.resolution_from_zones.contains(&CanonicalZone::Deck),
                "c69003792 Megalith Unformed nested s.target(Ritual.Target(ritparams), ...) must extract Deck"
            );
            let sg_charge = index.get_card(83533296).expect("Salamangreat Charge");
            let sgc_lua = official_lua_profile(sg_charge);
            assert_eq!(
                sgc_lua.target_zones,
                BTreeSet::from([
                    CanonicalZone::OnField,
                    CanonicalZone::GY,
                    CanonicalZone::Banished
                ]),
                "c83533296 Salamangreat Charge modal SelectTarget + SetTargetCard must combine OnField, GY, and Banished"
            );
            let wollow = index
                .get_card(45935145)
                .expect("Wollow, Founder of the Drudge Dragons");
            let wol_lua = official_lua_profile(wollow);
            assert_eq!(
                wol_lua.target_zones,
                BTreeSet::from([CanonicalZone::GY]),
                "c45935145 Wollow Duel.SelectTarget inside cost_fn must populate target_zones = [GY]"
            );
            let swee = index.get_card(5298175).expect("Fortune Fairy Swee");
            let swee_lua = official_lua_profile(swee);
            assert!(
                swee_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && swee_lua.self_activate_ranges.contains(&CanonicalZone::Hand)
                    && swee_lua.all_zones.contains(&CanonicalZone::Hand),
                "c5298175 Fortune Fairy Swee EVENT_DRAW single trigger + reveal cost must record Hand in cost_zones, self_activate_ranges, and all_zones"
            );
            for deck_draw_id in [14425515u32, 10505300] {
                let card = index.get_card(deck_draw_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::Deck),
                    "c{deck_draw_id} ({}) GetDecktopGroup / EFFECT_DRAW_COUNT must record Deck in all_zones",
                    card.name
                );
            }

            // 27. Round 3 Defect 1-7 real scripts:
            //     - Defect 1: Duel.MoveToField (args.get(3)) & Duel.Summon / SummonOrSet / CATEGORY_SUMMON
            for mtf_id in [
                7093411u32, // Crystal Beast Sapphire Pegasus
                19619755,   // Performapal Five-Rainbow Magician
                18720257,   // The Weather Forecast
                19501924,   // Pendulum Transfer
                25801745,   // Lo, the Prayers of the Voiceless Voice
            ] {
                let card = index.get_card(mtf_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_to_zones
                        .contains(&CanonicalZone::OnField),
                    "c{mtf_id} ({}) Duel.MoveToField / Duel.Summon must record OnField in resolution_to_zones",
                    card.name
                );
                if mtf_id == 7093411 {
                    assert!(
                        lua_prof.aura_scope_zones.is_empty()
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c7093411 Crystal Beast Sapphire Pegasus EFFECT_TO_GRAVE_REDIRECT_CB must emit (OnField, OnField) without aura_scope_zones: {:?}",
                        lua_prof
                    );
                }
                if mtf_id == 18720257 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c18720257 The Weather Forecast EFFECT_EXTRA_MATERIAL (LOCATION_SZONE) must emit (OnField, GY): {:?}",
                        lua_prof
                    );
                }
            }
            let throne = index.get_card(37561138).expect("Necrovalley Throne");
            let throne_lua = official_lua_profile(throne);
            assert!(
                throne_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && !throne_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Hand)),
                "c37561138 Necrovalley Throne Duel.Summon must emit Hand -> OnField and not (Hand, Hand)"
            );

            //     - Defect 2: aux.SpElimFilter 3rd arg includemzone=true vs 2-arg GY-only stripping
            for sp_elim3_id in [
                11270236u32, // Invoked Elysium
                12289247,    // Chronograph Sorcerer
                16261341,    // Sacred Arch-Airknight Parshath
                44686185,    // Secret Six Samurai - Hatsume
                55051920,    // Orcustrated Core
                58270977,    // Magistery Alchemist
                65187687,    // Skeletal Dragon Felgrand
                70238111,    // Recoded Alive
                75748977,    // XYZ-Hyper Dragon Cannon
                76794549,    // Astrograph Sorcerer
                98806751,    // Obsessive Uvualoop
            ] {
                let card = index.get_card(sp_elim3_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::OnField)
                        && (lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                            || lua_prof.target_zones.contains(&CanonicalZone::OnField)
                            || lua_prof
                                .resolution_from_zones
                                .contains(&CanonicalZone::OnField)),
                    "c{sp_elim3_id} ({}) aux.SpElimFilter with 3rd arg true must preserve OnField",
                    card.name
                );
            }
            for sp_elim2_id in [
                4538826u32, // Chaos Emperor, the Dragon of Armageddon
                4837861,    // Meklord Astro Dragon Triskelion
            ] {
                let card = index.get_card(sp_elim2_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::GY)
                        && !lua_prof.cost_zones.contains(&CanonicalZone::OnField),
                    "c{sp_elim2_id} ({}) 2-arg aux.SpElimFilter(c, true) must strip OnField from cost_zones",
                    card.name
                );
            }

            //     - Defect 3: Duel.SendtoDeck + CATEGORY_TOEXTRA / IsAbleToExtra / IsAbleToDeckOrExtra
            for extra_only_id in [
                5559570u32, // Elfnote June Pride
                6278008,    // Starry Dragon's Cycle
                7984540,    // Sunavalon Daphne
                12948099,   // Old Entity Cthugua
                24799107,   // Dragonmaid Sheou
            ] {
                let card = index.get_card(extra_only_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                        && !lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck),
                    "c{extra_only_id} ({}) Extra Deck return must record ExtraDeck and not false Deck in resolution_to_zones",
                    card.name
                );
                if extra_only_id == 24799107 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                        "c24799107 Dragonmaid Sheou EVENT_CHAINING Destroy(eg) must pair OnField -> GY without fabricating ExtraDeck -> GY: {:?}",
                        lua_prof
                    );
                }
            }
            {
                let deck_and_extra_id = 10286023u32; // Adamancipator Crystal - Dragite
                let card = index.get_card(deck_and_extra_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                        && lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                    "c10286023 Adamancipator Crystal - Dragite self GY -> Deck must not starve targeted GY -> ExtraDeck: {:?}",
                    lua_prof
                );
            }

            //     - Defect 4: aux.ToHandOrElse custom 4th arg & Duel.SendtoGrave(..., REASON_RULE)
            for no_false_gy_id in [
                2511u32,  // Labrynth Cooclock
                1322368,  // SPYRAL Double Helix
                3519195,  // Evil Assault
                4017398,  // Zexal Entrust
                1295442,  // Icejade Creation Aegirocassis
                2463794,  // Fiendsmith's Requiem
                3084730,  // Bio-Insect Armor
                14301396, // Heroic Champion - Magnum Excalibur
            ] {
                let card = index.get_card(no_false_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY),
                    "c{no_false_gy_id} ({}) ToHandOrElse(4th arg) / SendtoGrave(REASON_RULE) must not pollute resolution_to_zones with GY",
                    card.name
                );
                if no_false_gy_id == 1295442 {
                    assert!(
                        lua_prof.resolution_from_zones.contains(&CanonicalZone::Hand),
                        "c1295442 Icejade Creation Aegirocassis self-handler movement must record Hand in resolution_from_zones"
                    );
                }
                if no_false_gy_id == 1322368 {
                    let cmp_prof = analyze_compiler_profile(card, index);
                    assert!(
                        !cmp_prof.cost_zones.contains(&CanonicalZone::OnField),
                        "c1322368 SPYRAL Double Helix declare cost must not fabricate OnField in cost_zones"
                    );
                }
            }

            //     - Defect 5: aux.AddPersistentProcedure & custom aux.AddEquipProcedure
            for pers_id in [
                16278116u32, // Dragon's Bind
                17787975,    // Dimension Sphinx
                42776855,    // Follow Wing
                54175023,    // Dimension Guardian
                60162470,    // Zero Extra Link
                65433790,    // Battle Royal Mode - Joining
                89628781,    // Ninjitsu Art of Decoy
                32919136,    // Falling Down
                45247637,    // Mark of the Rose
                68427465,    // Wicked-Breaking Flamberge - Baou
            ] {
                let card = index.get_card(pers_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.contains(&CanonicalZone::OnField),
                    "c{pers_id} ({}) AddPersistentProcedure / AddEquipProcedure must record OnField in target_zones",
                    card.name
                );
            }

            //     - Defect 6: Passive EFFECT_TYPE_FIELD range, dynamic effects, and con_explicit_loc
            for passive_field_id in [
                64865u32, // Cyberse Code Magician (EFFECT_EXTRA_MATERIAL in hand)
                2347477,  // Micro Coder (EFFECT_EXTRA_MATERIAL in hand)
            ] {
                let card = index.get_card(passive_field_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.self_activate_ranges.contains(&CanonicalZone::Hand)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{passive_field_id} ({}) EFFECT_EXTRA_MATERIAL in hand must emit (Hand, GY) without polluting self_activate_ranges or aura_scope_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if passive_field_id == 64865 {
                    assert!(
                        lua_prof.self_activate_ranges.contains(&CanonicalZone::GY),
                        "c64865 Cyberse Code Magician single-trigger effect must infer GY in self_activate_ranges"
                    );
                }
            }
            assert!(
                !swee_lua
                    .self_activate_ranges
                    .contains(&CanonicalZone::Banished),
                "c5298175 Fortune Fairy Swee dynamically registered Standby Phase return must not add Banished to self_activate_ranges"
            );
            let orichalcos_sword = index.get_card(847217).expect("Orichalcos Sword of Sealing");
            let os_lua = official_lua_profile(orichalcos_sword);
            assert!(
                !os_lua.cost_zones.contains(&CanonicalZone::OnField),
                "c847217 Orichalcos Sword of Sealing outer e1:SetCost(s.descost) must not leak into granted effect e2"
            );
            let greethys = index
                .get_card(8576764)
                .expect("Gluttonous Reptolphin Greethys");
            let gr_lua = official_lua_profile(greethys);
            assert!(
                gr_lua.self_activate_ranges.contains(&CanonicalZone::GY),
                "c8576764 Gluttonous Reptolphin Greethys c:IsLocation(LOCATION_GRAVE) alongside count query must record GY in self_activate_ranges"
            );

            //     - Defect 7: analyze_compiler_profile cost-chunk & non-movement step routing
            for cost_only_id in [
                109401u32, // Dark Dimension Soldier
                2783661,   // Majesty with Eyes of Blue
            ] {
                let card = index.get_card(cost_only_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                let cmp_prof = analyze_compiler_profile(card, index);
                assert_eq!(
                    cmp_prof.resolution_from_zones, lua_prof.resolution_from_zones,
                    "c{cost_only_id} ({}) compiler profile must not leak cost_or_target zones into resolution_from_zones",
                    card.name
                );
            }
            let knuckle = index.get_card(146746).expect("Double Headed Anger Knuckle");
            let knuckle_cmp = analyze_compiler_profile(knuckle, index);
            assert!(
                !knuckle_cmp
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && !knuckle_cmp.resolution_to_zones.contains(&CanonicalZone::GY),
                "c146746 Double Headed Anger Knuckle must not leak cost_or_target OnField -> GY into resolution_from_zones or resolution_to_zones"
            );
            let over_tuning = index.get_card(613496).expect("Over Tuning");
            let ot_lua = official_lua_profile(over_tuning);
            let ot_cmp = analyze_compiler_profile(over_tuning, index);
            assert!(
                !ot_cmp
                    .resolution_from_zones
                    .contains(&CanonicalZone::ExtraDeck)
                    && ot_lua.aura_scope_zones.contains(&CanonicalZone::ExtraDeck),
                "c613496 Over Tuning prohibition sub-clause ('cannot Special Summon from the Extra Deck') must not leak into compiler resolution_from_zones and must populate Lua aura_scope_zones"
            );

            // 28. Round 4 Defect 1-6 real scripts:
            //     - Defect 1: Card.IsAbleTo* & Card.RegisterEffect excluded from global_lib_summaries and is_potential_helper_ident
            for excluded_global in [
                "Card.IsAbleToHand",
                "Card.IsAbleToDeck",
                "Card.IsAbleToExtra",
                "Card.IsAbleToGrave",
                "Card.IsAbleToRemove",
                "Card.RegisterEffect",
            ] {
                assert!(
                    !global_libs.contains_key(excluded_global),
                    "Destination-check wrapper {excluded_global} must not be inserted into global_lib_summaries"
                );
            }
            for no_banished_from_id in [3659803u32, 36484016] {
                let card = index.get_card(no_banished_from_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, CanonicalZone::Banished)),
                    "c{no_banished_from_id} ({}) Fusion.IsMonsterFilter(Card.IsAbleToRemove) must not pollute resolution_from_zones with Banished",
                    card.name
                );
            }
            let scheiren = index.get_card(572850).expect("Tearlaments Scheiren");
            let sch_lua = official_lua_profile(scheiren);
            assert!(
                sch_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && !sch_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Deck))
                    && !sch_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                "c572850 Tearlaments Scheiren must infer GY self_activate_ranges and not emit Deck->Deck or ExtraDeck->GY: {:?}",
                sch_lua
            );

            //     - Defect 2: SummonProcSpec / ContactProcSpec global body exclusion, non-initial_effect & curried calls, and inline closures
            for no_ed_to_gy_id in [
                875572u32, // Crowley, the Gifted Magistus
                1498449,   // Dracotail Faimena
                3078380,   // Timaeus the United Dragon
                3496543,   // Sinful Spoils of the White Forest
                6153210,   // Ketu Dracotail
                7375867,   // Dracotail Mululu
            ] {
                let card = index.get_card(no_ed_to_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                        && (!matches!(no_ed_to_gy_id, 875572 | 1498449 | 3078380 | 6153210)
                            || !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))),
                    "c{no_ed_to_gy_id} ({}) Fusion.SummonEff* must emit ExtraDeck -> OnField without ExtraDeck -> GY or OnField -> OnField: {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
            }
            for modal_fusion_id in [
                34813545u32, // Naturia Blessing (top-level s.fustg = Fusion.SummonEffTG)
                24220368,    // Gem-Knight Dispersion
                33099732,    // Overload Future Fusion
                54527349,    // Darklord Uprising
            ] {
                let card = index.get_card(modal_fusion_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                    "c{modal_fusion_id} ({}) must extract Fusion SummonProcSpec outside s.initial_effect",
                    card.name
                );
            }
            let nekromirror = index.get_card(36982581).expect("Gishki Nekromirror");
            let nek_lua = official_lua_profile(nekromirror);
            assert!(
                nek_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && nek_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                "c36982581 Gishki Nekromirror must extract Ritual.Target(rparams) inside s.target/s.operation"
            );
            let lad_ritual = index.get_card(33599853).expect("Light and Darkness Ritual");
            let lad_lua = official_lua_profile(lad_ritual);
            assert!(
                lad_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !lad_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                "c33599853 Light and Darkness Ritual inline extrafil/extratg closures must record GY -> Banished without (GY, GY)"
            );
            let necroquip = index.get_card(93860227).expect("Necroquip Princess");
            let nq_lua = official_lua_profile(necroquip);
            assert!(
                nq_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && nq_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c93860227 Necroquip Princess inline ContactProc closures must record Hand/OnField -> GY"
            );
            let chorozo = index.get_card(66532962).expect("Magistus Chorozo");
            let cho_lua = official_lua_profile(chorozo);
            assert!(
                cho_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && cho_lua.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "c66532962 Magistus Chorozo inline ContactProc closures + unconstrained Duel.GetAttacker() on non-SINGLE trigger must record OnField -> GY and Either"
            );

            //     - Defect 3: aux.GlobalCheck does not pollute all_zones & delayed self-activated s.regop triggers preserve GY self_activate_ranges
            for (global_check_id, cond_only_zone) in [
                (80402389u32, CanonicalZone::OnField), // Verdant Sanctuary (s.check IsPreviousLocation(LOCATION_MZONE))
                (94585852, CanonicalZone::OnField), // Pandemonium (s.regop -> s.regfilter IsPreviousLocation(LOCATION_MZONE))
            ] {
                let card = index.get_card(global_check_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&cond_only_zone),
                    "c{global_check_id} ({}) aux.GlobalCheck precondition tracker must not pollute all_zones with {cond_only_zone:?}: {:?}",
                    card.name,
                    lua_prof.all_zones
                );
            }
            for regop_gy_id in [
                293542u32, // T.G. Warwolf
                1315120,   // T.G. Striker
                1906812,   // Sprind the Irondash Dragon
                3410461,   // Alba-Lenatus the Abyss Dragon
                5087128,   // Shelrokket Dragon
                14509651,  // Curse Necrofear
                24919805,  // Ruffian Railcar
                26655293,  // Magnarokket Dragon
                31353051,  // Exploderokket Dragon
            ] {
                let card = index.get_card(regop_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY),
                    "c{regop_gy_id} ({}) delayed End Phase trigger registered via c:RegisterEffect(e1) in s.regop must record GY in self_activate_ranges",
                    card.name
                );
            }

            //     - Defect 4: EFFECT_TYPE_FLIP as activated & EFFECT_SUMMON_PROC / EFFECT_SET_PROC / EFFECT_SPSUMMON_CONDITION excluded from aura_scope_zones
            for flip_id in [
                759393u32, // Hiita the Fire Charmer
                1347977,   // Mysterious Guard
                1571945,   // White Ninja
                3900605,   // Absorbing Jar
                9076207,   // Armed Ninja
                14506878,  // DUCKER Mobile Cannon
                14618326,  // Crimson Ninja
                19327348,  // Dharc the Dark Charmer
            ] {
                let card = index.get_card(flip_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.aura_scope_zones.is_empty(),
                    "c{flip_id} ({}) EFFECT_TYPE_FLIP must be treated as activated and not pollute aura_scope_zones: {:?}",
                    card.name,
                    lua_prof.aura_scope_zones
                );
            }
            for summon_proc_id in [
                4064925u32, // Ancient Gear Advance
                6616912,    // Gabrion, the Timelord
                20720928,   // Metaphys Factor
                34137269,   // Hailon, the Timelord
                35306215,   // Condemned Darklord
                50756327,   // Crowley, the First Propheseer
                55521751,   // Floowandereeze and the Unexplored Winds
            ] {
                let card = index.get_card(summon_proc_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand),
                    "c{summon_proc_id} ({}) EFFECT_SUMMON_PROC / EFFECT_SET_PROC must not route Hand into aura_scope_zones",
                    card.name
                );
            }

            //     - Defect 5: Dynamic EFFECT_LEAVE_FIELD_REDIRECT routed to resolution_from_zones / resolution_to_zones / directed_edges
            for (redirect_id, expected_dst) in [
                (564541u32, CanonicalZone::Banished), // Totem Dragon
                (2376209, CanonicalZone::Banished),   // Paleozoic Eldonia
                (5141117, CanonicalZone::Banished),   // The Abyss Dragon Swordsoul
                (5205146, CanonicalZone::Banished),   // Infinitrack Road Roller
                (5560911, CanonicalZone::Deck),       // Destrudo the Lost Dragon's Frisson
            ] {
                let card = index.get_card(redirect_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&expected_dst)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof.resolution_to_zones.contains(&expected_dst)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, expected_dst)),
                    "c{redirect_id} ({}) dynamic EFFECT_LEAVE_FIELD_REDIRECT must route OnField -> {expected_dst:?} instead of aura_scope_zones",
                    card.name
                );
                if redirect_id == 5560911 {
                    assert!(
                        lua_prof.resolution_from_zones.contains(&CanonicalZone::GY),
                        "c5560911 Destrudo self-handler movement must record GY in resolution_from_zones"
                    );
                }
                if matches!(redirect_id, 5141117 | 5205146) {
                    assert!(
                        lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                            && !lua_prof
                                .self_activate_ranges
                                .contains(&CanonicalZone::Banished),
                        "c{redirect_id} ({}) must record GY and not Banished in self_activate_ranges: {:?}",
                        card.name,
                        lua_prof.self_activate_ranges
                    );
                }
                if redirect_id == 5141117 {
                    assert_eq!(
                        lua_prof.target_controllers,
                        BTreeSet::from([
                            SimpleController::OpponentControl,
                            SimpleController::Either,
                        ]),
                        "c5141117 The Abyss Dragon Swordsoul asymmetric SelectUnselectGroup (FZONE, FZONE|MZONE|GRAVE) must emit OpponentControl + Either"
                    );
                }
            }

            //     - Defect 6: Duel.GetLocationCount / IsPreviousLocation free-zone arguments & Duel.GetAttacker() target_controllers priority
            let gremlina = index
                .get_card(33202303)
                .expect("Earthbound Servant Geo Gremlina");
            let grem_lua = official_lua_profile(gremlina);
            assert_eq!(
                grem_lua.target_controllers,
                BTreeSet::from([
                    SimpleController::SelfControl,
                    SimpleController::OpponentControl
                ]),
                "c33202303 Earthbound Servant Geo Gremlina e2 (SelfControl) and e3 (OpponentControl via IsPreviousControler(1-tp)) must be preserved"
            );
            assert!(
                !grem_lua.all_zones.contains(&CanonicalZone::Banished)
                    && !grem_lua.target_zones.contains(&CanonicalZone::Banished),
                "c33202303 Earthbound Servant Geo Gremlina post-destruction floodgate LOCATION_REMOVED guard must not leak Banished: {:?}",
                grem_lua
            );
            for attacker_tg_id in [
                4923662u32, // Chaos Burst
                7617253,    // Rainbow Path
            ] {
                let card = index.get_card(attacker_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.target_controllers,
                    BTreeSet::from([SimpleController::OpponentControl]),
                    "c{attacker_tg_id} ({}) Duel.GetAttacker() + Duel.SetTargetCard must resolve to OpponentControl",
                    card.name
                );
            }

            // 29. Round 5 Defect 1-8 real scripts:
            //     - Defect 1: Post-SendtoDeck IsLocation(LOCATION_DECK|LOCATION_EXTRA) verification & EFFECT_SPSUMMON_CONDITION
            for post_shuffle_id in [
                581014u32, // Daigusto Emeral
                2287848,   // Vendread Revolution
                2563463,   // Wandering Gryphon Rider
                3055018,   // Obsidim, the Ashened City
                5611760,   // Rainbow Bridge of Salvation
                6798031,   // Ryzeal Cross
                10186633,  // EN Shuffle
                14816688,  // Shuffle Reborn
            ] {
                let card = index.get_card(post_shuffle_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                    "c{post_shuffle_id} ({}) post-SendtoDeck IsLocation(LOCATION_DECK|LOCATION_EXTRA) check must not fabricate ExtraDeck: {:?}",
                    card.name,
                    lua_prof.all_zones
                );
            }

            //     - Defect 2: table.unpack(params) positional SummonProcSpec & inline closures in Synchro.AddHandMaterialEffect
            let branded_banishment = index.get_card(6763530).expect("Branded Banishment");
            let bb_lua = official_lua_profile(branded_banishment);
            assert_eq!(
                bb_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::ExtraDeck, CanonicalZone::OnField),
                    (CanonicalZone::GY, CanonicalZone::OnField),
                    (CanonicalZone::OnField, CanonicalZone::Banished),
                ]),
                "c6763530 Branded Banishment table.unpack(params) must extract ExtraDeck/GY -> OnField and OnField -> Banished without Hand -> GY or (GY, GY)"
            );
            for onfield_fusion_id in [6205579u32, 7241272] {
                let card = index.get_card(onfield_fusion_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{onfield_fusion_id} ({}) table.unpack(params) with Fusion.OnFieldMat must emit OnField -> GY without Hand -> GY",
                    card.name
                );
                if onfield_fusion_id == 6205579 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                        "c6205579 Fusion Parasite must emit ExtraDeck -> OnField without ExtraDeck -> GY"
                    );
                }
                if onfield_fusion_id == 7241272 {
                    assert!(
                        lua_prof.target_zones.contains(&CanonicalZone::OnField)
                            && !lua_prof.target_controllers.is_empty(),
                        "c7241272 Curse of Dragonfire targeting LOCATION_FZONE must preserve OnField in target_zones and controller in target_controllers"
                    );
                }
            }

            //     - Defect 3: EFFECT_SUMMON_PROC / EFFECT_EXTRA_SUMMON_COUNT / AddNormalSummonProcedure Hand -> OnField & GY range
            for normal_ns_id in [
                7733560u32, // Michion, the Timelord
                33015627,   // Sandaion, the Timelord
                53008933,   // Archfiend's Advent
                38589847,   // Advance Force
                69540484,   // Kashtira Birth
                72497366,   // Sinister Yorishiro
                84808313,   // Big Evolution Pill
                3113836,    // Gem-Knight Seraphinite (EFFECT_EXTRA_SUMMON_COUNT)
                5399521,    // EFFECT_EXTRA_SUMMON_COUNT
                5795882,    // EFFECT_EXTRA_SUMMON_COUNT
                8567955,    // EFFECT_EXTRA_SUMMON_COUNT
                8910240,    // EFFECT_EXTRA_SUMMON_COUNT
                3912064,    // The Tripper Mercury (AddNormalSummonProcedure)
                5186893,    // AddNormalSummonProcedure
                6849042,    // AddNormalSummonProcedure
                10000000,   // Obelisk the Tormentor (AddNormalSummonProcedure)
            ] {
                let card = index.get_card(normal_ns_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::Hand)
                        && lua_prof.all_zones.contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && (normal_ns_id != 3113836
                            || !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)),
                    "c{normal_ns_id} ({}) Normal Summon proc/extra count must record Hand -> OnField and not pollute aura_scope_zones",
                    card.name
                );
            }
            let necroshade = index.get_card(89252153).expect("Elemental HERO Necroshade");
            let necro_lua = official_lua_profile(necroshade);
            assert!(
                !necro_lua.all_zones.contains(&CanonicalZone::GY)
                    && necro_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "c89252153 Elemental HERO Necroshade EFFECT_SUMMON_PROC with SetRange(LOCATION_GRAVE) must record Hand -> OnField without polluting all_zones with GY"
            );

            //     - Defect 4: Cost.SelfTribute / Cost.SelfRelease using self_zones (Hand / OnField)
            for self_trib_hand_id in [
                7407724u32, // Erica the Rikka Fairy
                6071005,    // Witchcrafter Marka
                14469229,   // Crystal Keeper
            ] {
                let card = index.get_card(self_trib_hand_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                        && lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{self_trib_hand_id} ({}) Cost.SelfTribute with LOCATION_HAND|LOCATION_MZONE range must record Hand & OnField in cost_zones and Hand/OnField -> GY",
                    card.name
                );
            }
            for self_trib_field_id in [
                2752099u32, // Rose Shaman
                5182107,    // Superheavy Samurai Security
                7268133,    // Performapal Life Swordsman
                14309486,   // Koa'ki Meiru Overload
                27107590,   // Time Maiden
            ] {
                let card = index.get_card(self_trib_field_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{self_trib_field_id} ({}) Cost.SelfTribute with LOCATION_MZONE range must record OnField in cost_zones and OnField -> GY",
                    card.name
                );
                if self_trib_field_id == 14309486 {
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::Hand)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                        "c14309486 Koa'ki Meiru Overload End Phase maintenance g1:Select + SendtoGrave(g, REASON_COST) must emit Hand in resolution_from_zones and (Hand, GY): {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 5: Duel.SetTargetCard IsControler / IsPreviousControler, eg:FilterSelect, and IsCanBeEffectTarget
            for (set_tg_ctrl_id, expected_ctrl) in [
                (8379983u32, SimpleController::SelfControl), // Lunalight Gold Leo
                (6374519, SimpleController::SelfControl),    // Amazement Special Show
                (9523599, SimpleController::SelfControl),    // Stack Reviver
                (23442438, SimpleController::SelfControl),   // Synchro Chase
                (25396150, SimpleController::OpponentControl), // Amazoness Hall
                (25955164, SimpleController::OpponentControl), // Sanga of the Thunder
                (62340868, SimpleController::OpponentControl), // Kazejin
            ] {
                let card = index.get_card(set_tg_ctrl_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_controllers.contains(&expected_ctrl),
                    "c{set_tg_ctrl_id} ({}) Duel.SetTargetCard must resolve {expected_ctrl:?} in target_controllers, got {:?}",
                    card.name,
                    lua_prof.target_controllers
                );
                if set_tg_ctrl_id == 6374519 {
                    assert!(
                        !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c6374519 Amazement Special Show must not fabricate (OnField, OnField)"
                    );
                }
            }
            let vanish_sage = index.get_card(51865604).expect("ZS - Vanish Sage");
            let vs_lua = official_lua_profile(vanish_sage);
            assert!(
                vs_lua.target_zones == BTreeSet::from([CanonicalZone::Banished])
                    && vs_lua
                        .target_controllers
                        .contains(&SimpleController::SelfControl),
                "c51865604 ZS - Vanish Sage eg:FilterSelect on EVENT_REMOVE must target Banished with SelfControl"
            );

            //     - Defect 6: Binary expressions with :GetPreviousLocation(), :GetSummonLocation(), and Chain.IsTriggeringLocation do not pollute all_zones
            {
                let (getter_id, cond_only_zone) = (58092907u32, CanonicalZone::ExtraDeck); // Performapal Celestial Magician
                let card = index.get_card(getter_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&cond_only_zone)
                        && lua_prof.all_zones.contains(&CanonicalZone::GY)
                        && lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{getter_id} ({}) must record EVENT_DESTROYED eg revival (GY -> OnField) and self Destroy (OnField -> GY) without ExtraDeck or (OnField, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 7: Unreferenced s.rum_xyzsummon, EVENT_REMOVE + REASON_DISCARD / LOCATION_OVERLAY clone idioms, and XyzMaterial filtering
            let disaster_leo = index
                .get_card(6165656)
                .expect("Number C88: Gimmick Puppet Disaster Leo");
            let dl_lua = official_lua_profile(disaster_leo);
            assert!(
                !dl_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !dl_lua.all_zones.contains(&CanonicalZone::Banished),
                "c6165656 Number C88 unreferenced s.rum_xyzsummon callback must not pollute all_zones with ExtraDeck or Banished: {:?}",
                dl_lua.all_zones
            );
            for discard_or_detach_clone_id in [
                16209941u32, // Danger! Chupacabra!
                26302107,    // Danger! Dogman!
                43316238,    // Danger! Bigfoot!
                43694650,    // Danger!? Jackalope?
                52350806,    // Danger! Nessie!
                70711847,    // Danger! Ogopogo!
                83518674,    // Danger! Thunderbird!
                90807199,    // Danger!? Tsuchinoko?
                99745551,    // Danger! Mothman!
                9491461,     // Gagaga Ganbara Knight (IsPreviousLocation(LOCATION_OVERLAY))
            ] {
                let card = index
                    .get_card(discard_or_detach_clone_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                        && !lua_prof
                            .self_activate_ranges
                            .contains(&CanonicalZone::Banished)
                        && (discard_or_detach_clone_id != 9491461
                            || lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)),
                    "c{discard_or_detach_clone_id} ({}) EVENT_REMOVE trigger clone for discard/detach must not fabricate Banished: {:?}",
                    card.name,
                    lua_prof.all_zones
                );
            }
            for extra_aura_only_id in [
                18027138u32, // Hippo Carnival
                28053763,    // Dragonoid Generator
                38783169,    // Squeaknight
            ] {
                let card = index.get_card(extra_aura_only_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .aura_scope_zones
                        .contains(&CanonicalZone::ExtraDeck),
                    "c{extra_aura_only_id} ({}) aux.TargetBoolFunction(Card.IsLocation, LOCATION_EXTRA) on non-activated aura must populate aura_scope_zones",
                    card.name
                );
            }

            //     - Defect 8: Duel.Destroy(..., LOCATION_REMOVED), EFFECT_SELF_DESTROY, EFFECT_DESTROY_SUBSTITUTE, Gemini.AddProcedure, and *Create*Effect rebinding
            for destroy_remove_id in [
                2333466u32, // Dinomorphia Brute
                5606466,    // D.D. Trap Hole
                17449108,   // Nobleman of Extermination
                29401950,   // Bottomless Trap Hole
                31550470,   // Escape from the Dark Dimension
            ] {
                let card = index.get_card(destroy_remove_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c{destroy_remove_id} ({}) Duel.Destroy(..., LOCATION_REMOVED) must record OnField -> Banished: {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if destroy_remove_id == 5606466 {
                    assert_eq!(
                        lua_prof.target_zones,
                        BTreeSet::from([CanonicalZone::OnField]),
                        "c5606466 (D.D. Trap Hole) must record TargetZones={{OnField}}: {:?}",
                        lua_prof
                    );
                    assert_eq!(
                        lua_prof.target_controllers,
                        BTreeSet::from([
                            SimpleController::SelfControl,
                            SimpleController::OpponentControl,
                            SimpleController::Either,
                        ]),
                        "c5606466 (D.D. Trap Hole) multi-target eg:Filter + sg1:Merge(sg2) SetTargetCard must record SelfControl, OpponentControl (EVENT_MSET GetReasonPlayer==1-tp), and Either: {:?}",
                        lua_prof.target_controllers
                    );
                }
            }
            for self_or_sub_destroy_id in [
                2333365u32, // Tyr of the Nordic Champions (EFFECT_SELF_DESTROY)
                734741,     // EFFECT_SELF_DESTROY
                1953925,    // EFFECT_SELF_DESTROY
                9433350,    // Malefic Blue-Eyes White Dragon (EFFECT_SELF_DESTROY)
                1200843,    // Mirror of Yata (EFFECT_DESTROY_SUBSTITUTE)
                14235211,   // Rider of the Storm Winds (EFFECT_DESTROY_SUBSTITUTE)
            ] {
                let card = index
                    .get_card(self_or_sub_destroy_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{self_or_sub_destroy_id} ({}) EFFECT_SELF_DESTROY / EFFECT_DESTROY_SUBSTITUTE must record OnField -> GY",
                    card.name
                );
            }
            for gemini_id in [
                3918345u32, // Magical Reflect Slime
                16146511, 39303359, 43803845,
            ] {
                let card = index.get_card(gemini_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                        && lua_prof.aura_scope_zones.contains(&CanonicalZone::GY),
                    "c{gemini_id} ({}) Gemini.AddProcedure must record OnField and GY in aura_scope_zones",
                    card.name
                );
            }

            // 30. Round 6 Defect 1-6 real scripts & synthetic invariants:
            //     - Defect 1: Cost.RemoveCounterFromSelf, Cost.RemoveCounterFromField, :RemoveCounter(..., REASON_COST), Duel.RemoveCounter(..., REASON_COST)
            for counter_cost_id in [
                5121528u32, // B.E.S. Derringer Core (Cost.RemoveCounterFromSelf)
                14553285,   // B.E.S. Blaster Cannon Core (Cost.RemoveCounterFromSelf)
                14556954,   // Barrier Formation (Cost.RemoveCounterFromSelf)
                41516133,   // B.E.S. Big Core MK-3 (Cost.RemoveCounterFromSelf)
                71413901,   // Breaker the Magical Warrior (Cost.RemoveCounterFromSelf)
                31924889,   // Arcanite Magician (Cost.RemoveCounterFromField)
                33413279,   // Explosive Magician (Cost.RemoveCounterFromField)
                1487805,    // Cosmic Slicer Zer'oll (Duel.RemoveCounter REASON_COST)
                3611830, // Endymion, the Founding Sorcerer Supreme (Duel.RemoveCounter REASON_COST)
                5640330, // Hannibal Necromancer (c:RemoveCounter REASON_COST)
                6061630, // Magical Exemplar (c:RemoveCounter REASON_COST)
                8034697, // Magical Marionette (c:RemoveCounter REASON_COST)
            ] {
                let card = index.get_card(counter_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && lua_prof.all_zones.contains(&CanonicalZone::OnField)
                        && (counter_cost_id != 3611830
                            || !lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)),
                    "c{counter_cost_id} ({}) counter removal cost must record OnField in cost_zones and all_zones: {:?}",
                    card.name,
                    lua_prof.cost_zones
                );
            }

            //     - Defect 2: Multi-source cost isolation (self_cost_actions vs from_zones) & REASON_DISCARD on Duel.SendtoGrave
            let valkyrus = index.get_card(25857246).expect("Nekroz of Valkyrus");
            let valk_lua = official_lua_profile(valkyrus);
            assert!(
                valk_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && valk_lua.cost_zones.contains(&CanonicalZone::GY)
                    && valk_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && valk_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !valk_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                "c25857246 Nekroz of Valkyrus multi-part cost must preserve Hand & GY in cost_zones, emit Hand->GY and GY->Banished, and not emit bogus (GY, GY): {:?}",
                valk_lua.directed_edges
            );
            for multi_cost_id in [
                1187243u32, // Tailwind of Gusto
                1269512,    // Full Armored Utopic Ray Lancer
                7628844,    // Battlewasp - Pin the Bullseye
                21105106,   // Nekroz of Sophia
                52653092,   // Speedroid Tri-Eyed Dice
            ] {
                let card = index.get_card(multi_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, CanonicalZone::Banished)),
                    "c{multi_cost_id} ({}) multi-source cost must not cross-pair into bogus self-loop edges: {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if matches!(multi_cost_id, 1269512 | 7628844) {
                    assert!(
                        lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                            && lua_prof.cost_zones.contains(&CanonicalZone::GY),
                        "c{multi_cost_id} ({}) Xyz.AddProcedure s.xyzop must record Hand and GY discard cost",
                        card.name
                    );
                }
            }
            let corolla = index.get_card(14108995).expect("Vernusylph Corolla");
            let corolla_lua = official_lua_profile(corolla);
            assert!(
                corolla_lua.cost_zones.is_empty()
                    && !corolla_lua.aura_scope_zones.contains(&CanonicalZone::Hand)
                    && corolla_lua.all_zones.contains(&CanonicalZone::Hand)
                    && corolla_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Hand)
                    && corolla_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::GY)
                    && corolla_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                "c14108995 Vernusylph Corolla EFFECT_COST_REPLACE must have empty cost_zones, exclude Hand from aura_scope_zones, and emit (Hand, GY): {:?}",
                corolla_lua
            );

            //     - Defect 3: GetActivateLocation, local CHAININFO_TRIGGERING_LOCATION variables, IsCardLocation/IsCardControler/IsInMainZone
            let light_stage = index.get_card(35371948).expect("Trickstar Light Stage");
            let ls_lua = official_lua_profile(light_stage);
            assert!(
                ls_lua.target_zones.contains(&CanonicalZone::OnField)
                    && ls_lua
                        .target_controllers
                        .contains(&SimpleController::OpponentControl),
                "c35371948 Trickstar Light Stage :IsCardLocation / :IsCardControler must record OnField and OpponentControl"
            );
            let spore = index.get_card(11747708).expect("Spore");
            let spore_lua = official_lua_profile(spore);
            assert!(
                spore_lua.all_zones.contains(&CanonicalZone::OnField)
                    && spore_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::OnField),
                "c11747708 Spore must parse :IsInMainZone() and record OnField"
            );
            let main_zone_cond_src = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetCondition(function(e,tp) return e:GetHandler():IsInMainZone() end)
                    c:RegisterEffect(e1)
                end
            "#;
            let main_zone_prof =
                analyze_lua_script(main_zone_cond_src, spore, &global_libs).unwrap();
            assert!(
                main_zone_prof.all_zones.is_empty(),
                ":IsInMainZone() in condition alone must not pollute all_zones"
            );

            //     - Defect 4: Spirit.AddProcedure multi-return, AddAmazementQuickEquipEffect, LizardCheck, EFFECT_EXTRA_RITUAL_MATERIAL, IceBarrierDiscardCost, and handle_effect_assignment rebinding
            let sacred_spirit = index
                .get_card(44877690)
                .expect("Sacred Spirit of the Ice Barrier");
            let ss_lua = official_lua_profile(sacred_spirit);
            assert!(
                ss_lua.target_zones.contains(&CanonicalZone::OnField)
                    && ss_lua
                        .target_controllers
                        .contains(&SimpleController::OpponentControl),
                "c44877690 Sacred Spirit of the Ice Barrier local sme,soe=Spirit.AddProcedure must preserve sme:SetTarget(s.mrettg) OnField and OpponentControl"
            );
            for spirit_id in [25415052u32, 52900000] {
                let card = index.get_card(spirit_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                    "c{spirit_id} ({}) Spirit.AddProcedure must record OnField -> Hand",
                    card.name
                );
            }
            for amazement_id in [
                30829071u32, // Amazement Ambassador Bufo
                67314110,    // Amazement Attendant Comica
            ] {
                let card = index.get_card(amazement_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.contains(&CanonicalZone::OnField)
                        && lua_prof
                            .target_controllers
                            .contains(&SimpleController::SelfControl)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{amazement_id} ({}) aux.AddAmazementQuickEquipEffect must record target_zones=[OnField], SelfControl, and OnField->OnField",
                    card.name
                );
            }
            let domain_monarchs = index
                .get_card(84171830)
                .expect("Domain of the True Monarchs");
            let dm_lua = official_lua_profile(domain_monarchs);
            assert!(
                dm_lua.aura_scope_zones.contains(&CanonicalZone::ExtraDeck),
                "c84171830 ({}) addContinuousLizardCheck must record ExtraDeck in aura_scope_zones",
                domain_monarchs.name
            );
            let tanuki = index
                .get_card(20560620)
                .expect("Emperor Tanuki's Critter Count");
            let tan_lua = official_lua_profile(tanuki);
            assert!(
                tan_lua
                    .directed_edges
                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                "c20560620 Emperor Tanuki's Critter Count EFFECT_EXTRA_RITUAL_MATERIAL with LOCATION_EXTRA must record ExtraDeck -> GY"
            );
            for ice_barrier_id in [
                50032342u32, // Strategist of the Ice Barrier
                50321796,    // Brionac, Dragon of the Ice Barrier
                56704140,    // Trishula, Zero Dragon of the Ice Barrier
                65424481,    // Georgius, Swordman of the Ice Barrier
                65749035,    // General Grunard of the Ice Barrier
                73061465,    // Spellbreaker of the Ice Barrier
            ] {
                let card = index.get_card(ice_barrier_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                        && (ice_barrier_id == 65424481
                            || !lua_prof.cost_zones.contains(&CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                    "c{ice_barrier_id} ({}) aux.IceBarrierDiscardCost must record Hand -> GY without leaking Banished or (GY, GY): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
            }

            // Synthetic test: handle_effect_assignment non-effect rebinding removes stale effect_map entry and overwrites local_env
            let rebind_src = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local loc=LOCATION_GRAVE
                    loc=LOCATION_HAND
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(loc)
                    c:RegisterEffect(e1)
                    e1=0
                end
            "#;
            let rebind_prof = analyze_lua_script(rebind_src, sacred_spirit, &global_libs).unwrap();
            assert_eq!(
                rebind_prof.self_activate_ranges,
                BTreeSet::from([CanonicalZone::Hand]),
                "Reassigning local variable `loc` must overwrite previous bitmask instead of bitwise-ORing LOCATION_GRAVE"
            );

            //     - Defect 5: eff_is_card_target (IsCanBeEffectTarget + SetTargetCard) & Extra Deck self-return via SendtoDeck(c, ...)
            let light_arena = index.get_card(63492244).expect("Trickstar Light Arena");
            let la_lua = official_lua_profile(light_arena);
            assert!(
                la_lua.target_zones.contains(&CanonicalZone::GY)
                    && la_lua
                        .target_controllers
                        .contains(&SimpleController::SelfControl)
                    && la_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                "c63492244 Trickstar Light Arena IsCanBeEffectTarget + Duel.SetTargetCard must record GY in target_zones, SelfControl in target_controllers, and GY -> OnField"
            );
            let fortune_tune = index.get_card(16259549).expect("Number 49: Fortune Tune");
            let ft_lua = official_lua_profile(fortune_tune);
            assert!(
                ft_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && ft_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && ft_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck)),
                "c16259549 Number 49: Fortune Tune Xyz self-return via Duel.SendtoDeck(c, ...) must record ExtraDeck and GY -> ExtraDeck: {:?}",
                ft_lua.directed_edges
            );

            // 31. Round 7 Defect 1-5 real scripts & synthetic invariants:
            //     - Defect 1: record_init_proc_call / handle_effect_assignment ordering, multi-LHS Effect.CreateMysteruneQPEffect,
            //       Fusion.AddProcMix table indexing, AddLavaProcedure / createContinuousLizardCheck, and Effect.GlobalEffect
            for runick_id in [
                20618850u32, // Runick Golden Droplet
                30430448,    // Runick Freezing Curses
                31562086,    // Runick Tip
                66712905,    // Runick Dispelling (local e1,e2=Effect.CreateMysteruneQPEffect)
                67835547,    // Runick Slumber
                68957034,    // Runick Flashing Fire
                93229151,    // Runick Smiting Storm
                94445733,    // Runick Destruction
            ] {
                let card = index.get_card(runick_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Banished))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                    "c{runick_id} ({}) Effect.CreateMysteruneQPEffect must preserve unique effect (Deck -> Banished) and ExtraDeck -> OnField: {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if runick_id == 66712905 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                        "c66712905 Runick Dispelling multi-LHS local e1,e2=Effect.CreateMysteruneQPEffect must preserve Hand -> GY discard"
                    );
                }
                if matches!(runick_id, 30430448 | 67835547 | 68957034 | 94445733) {
                    assert!(
                        lua_prof.target_zones.contains(&CanonicalZone::OnField),
                        "c{runick_id} ({}) Effect.CreateMysteruneQPEffect targeting effect must preserve OnField in target_zones",
                        card.name
                    );
                }
            }
            let trishula_icy = index
                .get_card(15661378)
                .expect("Trishula, the Dragon of Icy Imprisonment");
            let trish_lua = official_lua_profile(trishula_icy);
            assert!(
                trish_lua
                    .directed_edges
                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                "c15661378 Trishula ContactProc must preserve ExtraDeck -> OnField"
            );
            let hamp = index
                .get_card(33331231)
                .expect("Surgical Striker - H.A.M.P.");
            let hamp_lua = official_lua_profile(hamp);
            assert!(
                hamp_lua.all_zones.contains(&CanonicalZone::OnField),
                "c33331231 Surgical Striker - H.A.M.P. local e=aux.AddLavaProcedure must preserve OnField in all_zones"
            );
            for global_eff_id in [
                24207889u32, // There Can Be Only One (Effect.GlobalEffect)
                91027843,    // Marincess Battle Ocean (Effect.GlobalEffect)
            ] {
                let card = index.get_card(global_eff_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::OnField),
                    "c{global_eff_id} ({}) Effect.GlobalEffect() must be tracked in effect_map",
                    card.name
                );
                if global_eff_id == 24207889 {
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::GY)
                            && lua_prof
                                .resolution_from_zones
                                .contains(&CanonicalZone::OnField)
                            && lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c24207889 There Can Be Only One aux.GlobalCheck Effect.GlobalEffect() EVENT_ADJUST must emit OnField -> GY: {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 2: Activated EFFECT_FLAG_PLAYER_TARGET tg_fn excluded from aura_scope_zones & query arguments excluded from card_is_loc_mask
            for player_tg_act_id in [
                6540606u32, // Spiritual Water Art - Aoi
                6602300,    // Blaze Fenix, the Burning Bombardment Bird
                3598351,    // Evil HERO Toxic Bubble
            ] {
                let card = index.get_card(player_tg_act_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.aura_scope_zones.is_empty(),
                    "c{player_tg_act_id} ({}) activated effect with EFFECT_FLAG_PLAYER_TARGET must not pollute aura_scope_zones: {:?}",
                    card.name,
                    lua_prof.aura_scope_zones
                );
            }
            let mementomictlan = index.get_card(43338320).expect("Mementomictlan");
            let mem_lua = official_lua_profile(mementomictlan);
            assert_eq!(
                mem_lua.target_zones,
                BTreeSet::from([CanonicalZone::GY]),
                "c43338320 Mementomictlan EVENT_DESTROYED SetTargetCard + GY SelectTarget must resolve target_zones=[GY] without leaking IsPreviousLocation(LOCATION_MZONE) as OnField"
            );

            //     - Defect 3: EFFECT_COST_REPLACE & EFFECT_EXTRA_RITUAL_MATERIAL classification and base:GetHandler() REASON_REPLACE
            for cost_replace_id in [
                16471775u32, // Ursarctic Departure
                19673561,    // Witchcrafter Scroll
                25725326,    // Prank-Kids Meow-Meow-Mu
                53557529,    // Whirlwind Fur Hire
                53782828,    // S-Force Retroactive
                55049722,    // S-Force Chase
                83289866,    // Witchcrafter Bystreet
                84012625,    // Cosmic Flare
                89771220,    // Ursarctic Drytron
            ] {
                let card = index.get_card(cost_replace_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && lua_prof.resolution_from_zones.contains(&CanonicalZone::GY),
                    "c{cost_replace_id} ({}) EFFECT_COST_REPLACE in GY must record GY in self_activate_ranges & resolution_from_zones and not aura_scope_zones: self={:?}, aura={:?}, res_from={:?}",
                    card.name,
                    lua_prof.self_activate_ranges,
                    lua_prof.aura_scope_zones,
                    lua_prof.resolution_from_zones
                );
                if cost_replace_id == 53782828 {
                    assert!(
                        !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                        "c53782828 S-Force Retroactive EFFECT_EXTRA_MATERIAL must emit (Hand, GY) without Hand aura leak: {:?}",
                        lua_prof
                    );
                }
            }
            for extra_rit_self_id in [
                4141820u32, // Djinn Prognosticator of Rituals
                30492798,   // Djinn Disserere of Rituals
                33245030,   // Sphere Kuriboh
            ] {
                let card = index.get_card(extra_rit_self_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                        && lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::GY),
                    "c{extra_rit_self_id} ({}) EFFECT_EXTRA_RITUAL_MATERIAL in GY must record GY -> Banished and GY in self_activate_ranges without aura_scope_zones",
                    card.name
                );
            }
            assert!(
                !tan_lua.aura_scope_zones.contains(&CanonicalZone::ExtraDeck),
                "c20560620 Emperor Tanuki's Critter Count EFFECT_EXTRA_RITUAL_MATERIAL must not pollute aura_scope_zones with ExtraDeck"
            );

            //     - Defect 4: Candidate-counting GetMatchingGroup (:GetClassCount) vs cost / target group disambiguation
            let eva = index.get_card(40177746).expect("Eva");
            let eva_lua = official_lua_profile(eva);
            assert!(
                !eva_lua.cost_zones.contains(&CanonicalZone::Deck)
                    && !eva_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Banished)),
                "c40177746 Eva candidate-counting Duel.GetMatchingGroup on Deck must not pollute cost_zones or emit Deck -> Banished: cost={:?}, edges={:?}",
                eva_lua.cost_zones,
                eva_lua.directed_edges
            );
            let mental_tuner = index.get_card(30291086).expect("Mental Tuner");
            let mt_lua = official_lua_profile(mental_tuner);
            assert!(
                mt_lua.target_zones == BTreeSet::from([CanonicalZone::Banished])
                    && mt_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && mt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                "c30291086 Mental Tuner must target Banished only while preserving Hand in cost_zones and (Hand, Banished): {:?}",
                mt_lua
            );
            let ojamassimilation = index.get_card(2390019).expect("Ojamassimilation");
            let oja_lua = official_lua_profile(ojamassimilation);
            assert_eq!(
                oja_lua.target_zones,
                BTreeSet::from([CanonicalZone::Banished]),
                "c2390019 Ojamassimilation cost group on LOCATION_HAND|LOCATION_MZONE|LOCATION_GRAVE must not pollute target_zones"
            );

            //     - Defect 5: Ghost Knight of Jackal uses_battle_target + SetTargetCard (non-targeting GY battle revival) & Cyberdark.EquipTarget(_TG vs _NTG)
            let jackal = index.get_card(13386503).expect("Ghost Knight of Jackal");
            let jack_lua = official_lua_profile(jackal);
            assert!(
                jack_lua.target_zones.is_empty() && jack_lua.target_controllers.is_empty(),
                "c13386503 Ghost Knight of Jackal GetBattleTarget() + SetTargetCard without EFFECT_FLAG_CARD_TARGET must not fabricate target_zones or target_controllers"
            );
            assert!(
                jack_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                "c13386503 Ghost Knight of Jackal must record GY -> OnField in directed_edges"
            );
            let cyberdarkness = index.get_card(18967507).expect("Cyberdarkness Dragon");
            let cdn_lua = official_lua_profile(cyberdarkness);
            assert!(
                cdn_lua.target_zones.is_empty() && cdn_lua.target_controllers.is_empty(),
                "c18967507 Cyberdarkness Dragon Cyberdark.EquipTarget(..., false, false) must have empty target_zones and target_controllers"
            );
            for cd_tg_id in [
                3019642u32, // Cyberdark Keel
                40418351,   // Cyberdark Dragon
                41230939,   // Cyberdark Horn
                77625948,   // Cyberdark Edge
            ] {
                let card = index.get_card(cd_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.target_zones,
                    BTreeSet::from([CanonicalZone::GY]),
                    "c{cd_tg_id} ({}) Cyberdark.EquipTarget(..., true, true) must record target_zones = [GY]",
                    card.name
                );
                assert_eq!(
                    lua_prof.target_controllers,
                    BTreeSet::from([SimpleController::SelfControl]),
                    "c{cd_tg_id} ({}) Cyberdark.EquipTarget(..., true, true) must record target_controllers = [SelfControl]",
                    card.name
                );
            }

            // 32. Round 8 Defect 1-5 real scripts & invariants:
            //     - Defect 1: Target-group variable bindings (`Duel.SelectTarget` / `Duel.GetTargetGroup`),
            //       `SummonProcSpec` `extratg`, `CATEGORY_LEAVE_GRAVE`, and non-field self-loop suppression
            let galatea = index
                .get_card(30741503)
                .expect("Galatea, the Orcust Automaton");
            let gal_lua = official_lua_profile(galatea);
            assert_eq!(
                gal_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Banished, CanonicalZone::Deck),
                    (CanonicalZone::Deck, CanonicalZone::OnField),
                ]),
                "c30741503 Galatea must resolve local g=Duel.SelectTarget for SetOperationInfo and not fabricate (Deck, Deck) or (Banished, OnField)"
            );
            let empty_machine = index.get_card(9409625).expect("Empty Machine");
            let em_lua = official_lua_profile(empty_machine);
            assert_eq!(
                em_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Hand, CanonicalZone::GY),
                    (CanonicalZone::Hand, CanonicalZone::OnField),
                    (CanonicalZone::GY, CanonicalZone::Deck),
                    (CanonicalZone::Deck, CanonicalZone::Hand),
                    (CanonicalZone::Deck, CanonicalZone::OnField),
                ]),
                "c9409625 Empty Machine must not fabricate (GY, GY), (Deck, Deck), or (Hand, Hand)"
            );
            let lab_setup = index.get_card(69895264).expect("Labrynth Set-Up");
            let ls_lua2 = official_lua_profile(lab_setup);
            assert_eq!(
                ls_lua2.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::GY, CanonicalZone::Deck),
                    (CanonicalZone::Banished, CanonicalZone::Deck),
                    (CanonicalZone::Deck, CanonicalZone::OnField),
                ]),
                "c69895264 Labrynth Set-Up must not fabricate (Deck, Deck)"
            );
            let orbitael = index.get_card(44818).expect("Starry Knight Orbitael");
            let orb_lua = official_lua_profile(orbitael);
            assert!(
                orb_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && orb_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                    && !orb_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::GY))
                    && !orb_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c44818 Starry Knight Orbitael must not fabricate (Deck, GY) or (OnField, OnField): {:?}",
                orb_lua.directed_edges
            );
            let herald_pure = index.get_card(1249315).expect("Herald of Pure Light");
            let hp_lua = official_lua_profile(herald_pure);
            assert_eq!(
                hp_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::XyzMaterial, CanonicalZone::GY),
                    (CanonicalZone::GY, CanonicalZone::Hand),
                    (CanonicalZone::Hand, CanonicalZone::Deck),
                ]),
                "c1249315 Herald of Pure Light must not fabricate (Hand, Hand) or (GY, Deck)"
            );
            let trisborrel = index.get_card(3957130).expect("Trisborrel Dragon");
            let tb_lua = official_lua_profile(trisborrel);
            assert_eq!(
                tb_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Deck, CanonicalZone::Hand),
                    (CanonicalZone::OnField, CanonicalZone::GY),
                    (CanonicalZone::GY, CanonicalZone::Hand),
                ]),
                "c3957130 Trisborrel Dragon dual-target dg/hg must pair OnField->GY and GY->Hand without (GY, GY) or (OnField, Hand)"
            );
            let underroot = index.get_card(11110218).expect("Terrors of the Underroot");
            let ur_lua = official_lua_profile(underroot);
            assert_eq!(
                ur_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::GY, CanonicalZone::Banished),
                    (CanonicalZone::Banished, CanonicalZone::GY),
                ]),
                "c11110218 Terrors of the Underroot dual-target g1/g2 must pair GY->Banished and Banished->GY without (GY, GY) or (Banished, Banished)"
            );
            let multi_universe = index.get_card(885016).expect("Multi-Universe");
            let mu2_lua = official_lua_profile(multi_universe);
            assert!(
                !mu2_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                    && mu2_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished)
                    && mu2_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && mu2_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                "c885016 Multi-Universe CATEGORY_LEAVE_GRAVE on LOCATION_REMOVED|LOCATION_GRAVE must pair both GY -> OnField and Banished -> OnField without (GY, GY): {:?}",
                mu2_lua
            );
            for no_gy_loop_id in [
                14735698u32, // Nekroz Mirror
                21082832,    // Chaos Form
                13386407,    // Ravenous Vendread
                43219114,    // Majesty of the White Dragons
                45410988,    // Red-Eyes Transmigration
                60921537,    // Dogmatikamacabre
                73055622,    // Shinobird's Calling
                85327820,    // A.I.'s Ritual
                87778106,    // Recette de Poisson (Fish Recipe)
                94666032,    // Revendread Origin
            ] {
                let card = index.get_card(no_gy_loop_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                    "c{no_gy_loop_id} ({}) SummonProcSpec extratg must not emit (GY, GY): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if no_gy_loop_id == 85327820 {
                    assert_eq!(
                        lua_prof.directed_edges,
                        BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::GY),
                            (CanonicalZone::Hand, CanonicalZone::OnField),
                            (CanonicalZone::OnField, CanonicalZone::GY),
                            (CanonicalZone::GY, CanonicalZone::Banished),
                        ]),
                        "c85327820 A.I.'s Ritual extrafil GY without custom extraop must emit (GY, Banished): {:?}",
                        lua_prof
                    );
                }
                if no_gy_loop_id == 21082832 || no_gy_loop_id == 45410988 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                        "c{no_gy_loop_id} ({}) Ritual GY-banish extrafil must keep (GY, Banished): {:?}",
                        card.name,
                        lua_prof
                    );
                }
                if no_gy_loop_id == 13386407 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                            && !lua_prof
                                .resolution_to_zones
                                .contains(&CanonicalZone::Banished)
                            && lua_prof.directed_edges
                                == BTreeSet::from([
                                    (CanonicalZone::Hand, CanonicalZone::OnField),
                                    (CanonicalZone::Deck, CanonicalZone::OnField),
                                    (CanonicalZone::GY, CanonicalZone::OnField),
                                    (CanonicalZone::OnField, CanonicalZone::GY),
                                ]),
                        "c13386407 Ravenous Vendread Special Summon preview extrafil must not fabricate Banished, (GY, Banished), (Hand, GY), or (Deck, GY): {:?}",
                        lua_prof
                    );
                }
            }
            for ref_tg_id in [
                1607603u32, // Double Dai
                1665819,    // Replicard LAD
                1980574,    // Hop Ear Squadron
                23611122,   // Sudden Thunder Swamp
                4575541,    // Here There Be Dragons
                8080257,    // Flame Swordsdance
            ] {
                let card = index.get_card(ref_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Hand)),
                    "c{ref_tg_id} ({}) reference target / non-movement selection must not fabricate (OnField, OnField) or (Hand, Hand): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if ref_tg_id == 1980574 {
                    assert!(
                        lua_prof.resolution_from_zones.contains(&CanonicalZone::Hand),
                        "c1980574 Hop Ear Squadron self-handler movement must record Hand in resolution_from_zones"
                    );
                }
                if ref_tg_id == 23611122 {
                    assert_eq!(
                        lua_prof.target_zones,
                        BTreeSet::from([CanonicalZone::GY]),
                        "c23611122 Sudden Thunder Swamp EVENT_CUSTOM fed by EVENT_DESTROYED sibling tracker must resolve TargetZones=[GY]: {:?}",
                        lua_prof
                    );
                }
                if ref_tg_id == 8080257 {
                    assert!(
                        !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::Banished)),
                        "c8080257 Flame Swordsdance multi-source cost must not fabricate self-loop edges"
                    );
                }
            }
            let gate_magician = index
                .get_card(14513273)
                .expect("Supreme King Gate Magician");
            let gm_lua = official_lua_profile(gate_magician);
            assert!(
                gm_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                "c14513273 Supreme King Gate Magician must preserve Hand -> GY"
            );

            //     - Defect 2: Excluded Fusion/Ritual summon proc helpers on field effects,
            //       ReturnToField / aux.RemoveUntil, has_token, and multi-range self-Special Summon
            for no_onfield_loop_id in [
                13258285u32, // Ukiyoe-P.U.N.K. Sharakusai
                38648860,    // Elzette, Azamina of the White Forest
                70686400,    // Witchcrafter Terracottan
                844056,      // Red Arrows (ReturnToField)
                220414,      // Performapal Turn Trooper (aux.RemoveUntil)
                7293697,     // Toon World (aux.RemoveUntil)
                24434049,    // Epurrely Plump (aux.RemoveUntil)
                29301450,    // S:P Little Knight (aux.RemoveUntil)
                2819435,     // Pacifis, the Phantasm City (CATEGORY_TOKEN)
            ] {
                let card = index.get_card(no_onfield_loop_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{no_onfield_loop_id} ({}) must not fabricate (OnField, OnField): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
            }
            let dd_sprite = index.get_card(16638212).expect("D.D. Sprite");
            let dds_lua = official_lua_profile(dd_sprite);
            assert_eq!(
                dds_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Hand, CanonicalZone::OnField),
                    (CanonicalZone::Banished, CanonicalZone::OnField),
                    (CanonicalZone::OnField, CanonicalZone::Banished),
                ]),
                "c16638212 D.D. Sprite temporary banish return must emit (Banished, OnField) without fabricating (OnField, OnField)"
            );
            let daneen = index.get_card(1595137).expect("Evolved Daneen");
            let dan_lua = official_lua_profile(daneen);
            assert_eq!(
                dan_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Deck, CanonicalZone::Hand),
                    (CanonicalZone::GY, CanonicalZone::OnField),
                ]),
                "c1595137 Evolved Daneen SetRange(LOCATION_MZONE|LOCATION_GRAVE) self-Special Summon must emit GY -> OnField without (OnField, OnField)"
            );

            //     - Defect 3: On-field single triggers, summon-response traps, and battle triggers with effective_self_range_mask == 0
            for (onfield_trig_id, expected_dst) in [
                (10449150u32, CanonicalZone::Banished), // Shuttleroid
                (22610082, CanonicalZone::Deck),        // The Mask of Remnants
                (2055403, CanonicalZone::Deck),         // Time-Space Trap Hole
                (5832914, CanonicalZone::Deck),         // Toon Briefcase
                (11593137, CanonicalZone::Banished),    // Chaos Trap Hole
                (28654932, CanonicalZone::Banished),    // Deep Dark Trap Hole
                (51976476, CanonicalZone::Banished),    // Double Trap Hole
                (3167439, CanonicalZone::GY),           // Dark World Punishment
                (2671330, CanonicalZone::Hand),         // Hyper Hammerhead
                (7572887, CanonicalZone::Banished),     // D.D. Warrior Lady
                (34761062, CanonicalZone::Banished),    // Heavy Knight of the Flame
                (13945283, CanonicalZone::Hand),        // Wall of Illusion
                (15028680, CanonicalZone::Banished),    // HTS Psyhemuth
                (22837504, CanonicalZone::Hand),        // Mist Valley Soldier
                (23656668, CanonicalZone::Deck),        // Gravity Controller
                (35334193, CanonicalZone::Banished),    // S-Force Justify
                (36776089, CanonicalZone::Hand),        // Sky Cavalry Centaurea
                (37043180, CanonicalZone::Banished),    // D.D. Warrior
                (47172959, CanonicalZone::Banished),    // Yubel - The Loving Defender Forever
            ] {
                let card = index.get_card(onfield_trig_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, expected_dst)),
                    "c{onfield_trig_id} ({}) on-field trigger / summon-response trap must record OnField -> {expected_dst:?}, got from={:?}, edges={:?}",
                    card.name,
                    lua_prof.resolution_from_zones,
                    lua_prof.directed_edges
                );
                if onfield_trig_id == 2055403 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                        "c2055403 Time-Space Trap Hole GetSummonLocation check must not leak ExtraDeck"
                    );
                }
                if onfield_trig_id == 34761062 {
                    assert!(
                        lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                            && lua_prof.aura_scope_zones.contains(&CanonicalZone::GY),
                        "c34761062 Heavy Knight of the Flame Gemini.AddProcedure must record OnField and GY in aura_scope_zones"
                    );
                }
            }

            //     - Defect 4: Dark World / Fabled EVENT_TO_GRAVE discard triggers vs EVENT_BATTLE_DESTROYED without GY
            for dw_fabled_id in [
                33731070u32, // Beiige, Vanguard of Dark World
                3289027,     // Parl, Hermit of Dark World
                7623640,     // Ceruli, Guru of Dark World
                15667446,    // Latinum, Exarch of Dark World
                18282103,    // The Fabled Ganashia
                19439119,    // Fabled Krus
                25847467,    // Kahkki, Guerilla of Dark World
                32619583,    // Sillva, Warlord of Dark World
                34968834,    // Lucent, Netherlord of Dark World
                51232472,    // Gren, Tactician of Dark World
                56399890,    // The Fabled Catsith
                57630503,    // Fabled Marcosia
                60228941,    // Snoww, Unlight of Dark World
                78004197,    // Goldd, Wu-Lord of Dark World
                79126789,    // Broww, Huntsman of Dark World
                82888408,    // The Fabled Cerburrel
                90616316,    // The Fabled Peggulsus
                97651498,    // Fabled Lurrie
                99458769,    // Reign-Beaux, Overlord of Dark World
            ] {
                let card = index.get_card(dw_fabled_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && lua_prof.all_zones.contains(&CanonicalZone::GY),
                    "c{dw_fabled_id} ({}) EVENT_TO_GRAVE-only discard trigger must retain GY in self_activate_ranges and all_zones",
                    card.name
                );
            }
            for bdestroy_no_gy_id in [
                2250266u32, // Morphtronic Staplen
                12501230,   // Combat Wheel
                39000945,   // Reflection of Endymion
                71036835,   // Kuribee
                88001391,   // Zoma the Earthbound Spirit
            ] {
                let card = index.get_card(bdestroy_no_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && (bdestroy_no_gy_id != 2250266
                            || lua_prof.resolution_from_zones.is_empty()),
                    "c{bdestroy_no_gy_id} ({}) EVENT_BATTLE_DESTROYED without LOCATION_GRAVE must not hallucinate GY in self_activate_ranges",
                    card.name
                );
            }

            //     - Defect 5: Battle-target Duel.SetTargetCard OpponentControl extraction
            for battle_set_tg_id in [
                37390589u32, // Kunai with Chain (modal Duel.GetAttacker() + Duel.SelectTarget)
                41925941,    // Bark of Dark Ruler
                57115864,    // Lumenize (Duel.IsExistingMatchingCard + Duel.GetAttacker())
            ] {
                let card = index.get_card(battle_set_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .target_controllers
                        .contains(&SimpleController::OpponentControl),
                    "c{battle_set_tg_id} ({}) battle-target Duel.SetTargetCard must record OpponentControl in target_controllers, got {:?}",
                    card.name,
                    lua_prof.target_controllers
                );
            }

            // 33. Non-zonal Cost / Resolution steps & SummonCondition / InherentSummon VisualStep extraction:
            for non_zonal_cost_id in [
                1845204u32, // Instant Fusion (pay 1000 LP)
                2674965,    // Argostars - Home Stadium (pay 1000 LP)
            ] {
                let card = index.get_card(non_zonal_cost_id).expect("card in index");
                let cmp_prof = analyze_compiler_profile(card, index);
                assert!(
                    !cmp_prof.cost_zones.contains(&CanonicalZone::OnField),
                    "c{non_zonal_cost_id} ({}) non-zonal LP/Declare cost must not fabricate OnField in cost_zones: {:?}",
                    card.name,
                    cmp_prof.cost_zones
                );
            }
            for non_zonal_res_id in [
                402568u32, // Wattgiraffe (direct attack / restriction)
                900787,    // Dragunity Knight - Gae Bulg (banish from GY to gain ATK)
            ] {
                let card = index.get_card(non_zonal_res_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                let cmp_prof = analyze_compiler_profile(card, index);
                assert_eq!(
                    cmp_prof, lua_prof,
                    "c{non_zonal_res_id} ({}) non-move resolution step must not fabricate uncorroborated OnField in all_zones or aura_scope_zones",
                    card.name
                );
            }
            let drumgon = index.get_card(739444).expect("Vorticular Drumgon");
            let drum_lua = official_lua_profile(drumgon);
            let drum_cmp = analyze_compiler_profile(drumgon, index);
            assert!(
                drum_lua.all_zones.contains(&CanonicalZone::OnField)
                    && drum_cmp.all_zones.contains(&CanonicalZone::OnField)
                    && drum_lua.aura_scope_zones.contains(&CanonicalZone::OnField)
                    && drum_cmp.aura_scope_zones.contains(&CanonicalZone::OnField),
                "c739444 Vorticular Drumgon (EFFECT_DISABLE_FIELD) must agree on OnField in both all_zones and aura_scope_zones (lua={:?}, cmp={:?})",
                drum_lua.aura_scope_zones,
                drum_cmp.aura_scope_zones
            );
            let toy_knight = index.get_card(1826676).expect("Toy Knight");
            let tk_lua = official_lua_profile(toy_knight);
            let tk_cmp = analyze_compiler_profile(toy_knight, index);
            assert!(
                tk_lua.all_zones.contains(&CanonicalZone::Deck)
                    && !tk_cmp.all_zones.contains(&CanonicalZone::Deck),
                "c1826676 Toy Knight ('Cannot be Special Summoned from the Deck') Lua oracle must extract Deck in all_zones while compiler profile must not scrape raw SummonCondition tokens"
            );

            //     - Dynamic EFFECT_LEAVE_FIELD_REDIRECT pairing, Duel.SSet(tp, c), embedded Fusion BanishMaterial, pure negation, continuous trackers, Pendulum Scale activation, Flint EVENT_REMOVE clone, Penalty Game! EFFECT_DRAW_COUNT(0)
            for redirect_no_cross_id in [
                10642488u32, // Vic Viper T301
                42125140,    // Dracotail Shaulas
                49904658,    // Hrimnir the Divine Follower
                67886895,    // Deep-Eyes White Dragon, the Blue Abyss
                79755671,    // Dracotail Gulamel
                84976088,    // Background Dragon
                86289475,    // Magnet Warrior Omega Plus
                91714772,    // Orbital 7
                99199231,    // S-Force Origin
            ] {
                let card = index.get_card(redirect_no_cross_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && (redirect_no_cross_id == 99199231
                            || !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Banished)))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                    "c{redirect_no_cross_id} ({}) dynamic EFFECT_LEAVE_FIELD_REDIRECT must emit OnField -> Banished and not cross-pair GY/Hand -> Banished: {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if redirect_no_cross_id == 42125140 {
                    assert_eq!(
                        lua_prof.target_controllers,
                        BTreeSet::from([SimpleController::SelfControl, SimpleController::Either]),
                        "c42125140 Dracotail Shaulas asymmetric SelectUnselectGroup (GRAVE|ONFIELD, ONFIELD) must emit SelfControl + Either"
                    );
                }
            }
            let flint = index.get_card(75560629).expect("Flint");
            let flint_lua = official_lua_profile(flint);
            assert!(
                !flint_lua.all_zones.contains(&CanonicalZone::Banished)
                    && !flint_lua
                        .self_activate_ranges
                        .contains(&CanonicalZone::Banished)
                    && !flint_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished),
                "c75560629 Flint EVENT_REMOVE clone with CATEGORY_LEAVE_GRAVE must not leak Banished: {:?}",
                flint_lua
            );
            for sset_gy_id in [
                38363525u32, // Zombie Necronize
                65357623,    // Zombie Power Struggle
            ] {
                let card = index.get_card(sset_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                    "c{sset_gy_id} ({}) Duel.SSet(tp, c) in LOCATION_GRAVE must record GY -> OnField",
                    card.name
                );
            }
            for multi_act_id in [
                1527418u32, // Wiz, Sage Fur Hire
                52038441,   // Ghost Mourner & Moonlit Chill
                20409757,   // Timegazer Magician
                30537973,   // Predaplant Spider Orchid
            ] {
                let card = index.get_card(multi_act_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                let cmp_prof = analyze_compiler_profile(card, index);
                assert_eq!(
                    lua_prof, cmp_prof,
                    "c{multi_act_id} ({}) Lua AST and Compiler 9-dimension profiles must match",
                    card.name
                );
            }
            let penalty_game = index.get_card(967928).expect("Penalty Game!");
            let pg_lua = official_lua_profile(penalty_game);
            assert!(
                pg_lua.all_zones == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::Hand])
                    && pg_lua.aura_scope_zones
                        == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::Hand])
                    && pg_lua.directed_edges.is_empty(),
                "c967928 Penalty Game! dynamic EFFECT_CANNOT_DRAW must record Deck and Hand in all_zones and aura_scope_zones: {:?}",
                pg_lua
            );

            let elephammer = index.get_card(340002).expect("Performapal Elephammer");
            let ele_lua = official_lua_profile(elephammer);
            let ele_cmp = analyze_compiler_profile(elephammer, index);
            assert_eq!(
                ele_lua.self_activate_ranges,
                BTreeSet::from([CanonicalZone::Hand]),
                "c340002 Performapal Elephammer EFFECT_SUMMON_PROC must record Hand in self_activate_ranges"
            );
            assert_eq!(ele_lua.self_activate_ranges, ele_cmp.self_activate_ranges);
            assert_eq!(ele_lua.directed_edges, ele_cmp.directed_edges);
            assert_eq!(ele_lua.all_zones, ele_cmp.all_zones);

            let purge = index.get_card(97045737).expect("Dominus Purge");
            let purge_lua = official_lua_profile(purge);
            let purge_cmp = analyze_compiler_profile(purge, index);
            assert_eq!(
                purge_lua.resolution_from_zones,
                BTreeSet::from([CanonicalZone::OnField]),
                "c97045737 Dominus Purge Duel.IsExistingMatchingCard(Card.IsTrap, tp, LOCATION_GRAVE, ...) must not leak GY into resolution_from_zones"
            );
            assert_eq!(
                purge_lua.resolution_from_zones,
                purge_cmp.resolution_from_zones
            );
            assert_eq!(purge_lua.resolution_to_zones, purge_cmp.resolution_to_zones);
            assert_eq!(purge_lua.directed_edges, purge_cmp.directed_edges);
            assert_eq!(
                purge_lua.self_activate_ranges,
                purge_cmp.self_activate_ranges
            );

            //     - Chain Destruction (c1248895) if c:IsControler(tp) then ... else ... target_controllers = [Either]
            let chain_dest = index.get_card(1248895).expect("Chain Destruction");
            let cd_lua = official_lua_profile(chain_dest);
            let cd_cmp = analyze_compiler_profile(chain_dest, index);
            assert_eq!(
                cd_lua.target_zones,
                BTreeSet::from([CanonicalZone::OnField]),
                "c1248895 Chain Destruction must record target_zones = [OnField]"
            );
            assert_eq!(
                cd_lua.target_controllers,
                BTreeSet::from([SimpleController::Either]),
                "c1248895 Chain Destruction must record target_controllers = [Either]"
            );
            assert_eq!(
                cd_lua.target_controllers, cd_cmp.target_controllers,
                "c1248895 Chain Destruction target_controllers must match Compiler"
            );

            // 34. Round 10 Critic Defect 1-5 real scripts & invariants:
            //     - Defect 1: Single-trigger EVENT_TO_GRAVE detach effects without EVENT_REMOVE clone (c13647631 Heavy Freight Train Derricrane; c6812770 consolidated below)
            {
                let gy_detach_trig_id = 13647631u32;
                let card = index.get_card(gy_detach_trig_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && lua_prof.all_zones.contains(&CanonicalZone::GY),
                    "c{gy_detach_trig_id} ({}) EVENT_TO_GRAVE detach trigger without EVENT_REMOVE clone must retain GY in self_activate_ranges: {:?}",
                    card.name,
                    lua_prof.self_activate_ranges
                );
            }

            //     - Defect 2: Negated `not c:IsLocation(LOCATION_DECK)` ruling guards, external IsPlayerAffectedByEffect(61557074), and non-movement CATEGORY_COUNTER SetOperationInfo
            for no_neg_deck_id in [
                43583400u32, // Antialian (has Deck from Draw, but not self_activate_ranges)
                10875327,    // Earthbound Immortal Aslla piscu
                13629812,    // Ninjitsu Art of Shadow Sealing
            ] {
                let card = index.get_card(no_neg_deck_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                if no_neg_deck_id != 43583400 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                            && !lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck),
                        "c{no_neg_deck_id} ({}) `not c:IsLocation(LOCATION_DECK)` must not pollute all_zones or resolution_from_zones with Deck: {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }
            let lapauila = index.get_card(18214905).expect("Elementsaber Lapauila");
            let lap_lua = official_lua_profile(lapauila);
            assert!(
                !lap_lua.all_zones.contains(&CanonicalZone::Deck)
                    && !lap_lua.cost_zones.contains(&CanonicalZone::Deck)
                    && lap_lua.cost_zones.contains(&CanonicalZone::Hand),
                "c18214905 Elementsaber Lapauila external Palace of the Elemental Lords (61557074) branch must not pollute cost_zones or all_zones with Deck: {:?}",
                lap_lua
            );
            let bunny_ear = index.get_card(39643167).expect("Bunny Ear Enthusiast");
            let be_lua = official_lua_profile(bunny_ear);
            assert!(
                !be_lua.all_zones.contains(&CanonicalZone::Hand),
                "c39643167 Bunny Ear Enthusiast SetOperationInfo(0, CATEGORY_COUNTER, ..., LOCATION_HAND) must not pollute all_zones with Hand: {:?}",
                be_lua.all_zones
            );

            //     - Defect 3: Direct summon proc variable assignments (`is_direct_summon_proc`) & `stage2` movements / dynamic effects
            for no_proc_self_loop_id in [
                21011044u32, // Shaddoll Schism
                51476410,    // Clock Lizard
                44227727,    // Plunder Patroll Shipshape Ships Shipping
            ] {
                let card = index.get_card(no_proc_self_loop_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{no_proc_self_loop_id} ({}) Fusion.CreateSummonEff / Ritual.CreateProc variable must not fabricate (OnField, OnField): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
                if no_proc_self_loop_id == 51476410 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Banished))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                        "c51476410 Clock Lizard must not fabricate ExtraDeck -> Banished or OnField -> ExtraDeck: {:?}",
                        lua_prof
                    );
                }
            }
            let forbidden_ritual = index.get_card(12157563).expect("Forbidden Ritual Art");
            let fra_lua = official_lua_profile(forbidden_ritual);
            assert!(
                fra_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && fra_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && !fra_lua.aura_scope_zones.contains(&CanonicalZone::GY)
                    && !fra_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                "c12157563 Forbidden Ritual Art stage2 aux.DelayedOperation Duel.Destroy must record OnField -> GY and GY self_activate_ranges without aura_scope_zones or (GY, GY): {:?}",
                fra_lua
            );
            let high_ritual = index.get_card(36350300).expect("High Ritual Art");
            let hra_lua = official_lua_profile(high_ritual);
            assert!(
                hra_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::Deck)),
                "c36350300 High Ritual Art stage2 dynamic End Phase Duel.SendtoDeck must record OnField -> Deck: {:?}",
                hra_lua.directed_edges
            );

            //     - Defect 4: GetRitualMaterial / ReleaseRitualMaterial, SwapControl, and Extra Deck monster return disambiguation
            let kaleidoscope = index.get_card(51124303).expect("Nekroz Kaleidoscope");
            let kal_lua = official_lua_profile(kaleidoscope);
            assert!(
                kal_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && kal_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && kal_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY))
                    && !kal_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                "c51124303 Nekroz Kaleidoscope Duel.GetRitualMaterial + Duel.ReleaseRitualMaterial must record Hand/OnField/ExtraDeck -> GY without ExtraDeck -> OnField: {:?}",
                kal_lua.directed_edges
            );
            assert!(
                !nek_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))
                    && nek_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c36982581 Gishki Nekromirror Duel.ReleaseRitualMaterial must pair LOCATION_MZONE with GY and not fabricate (OnField, OnField): {:?}",
                nek_lua.directed_edges
            );
            let mirror_gate = index.get_card(43452193).expect("Mirror Gate");
            let mg_lua = official_lua_profile(mirror_gate);
            assert_eq!(
                mg_lua.all_zones,
                BTreeSet::from([CanonicalZone::OnField]),
                "c43452193 Mirror Gate Duel.SwapControl must record OnField in all_zones"
            );
            for extra_return_id in [
                20191720u32, // Gouki Moonsault
                29053656,    // Crimson Dragon Quetzacoatl
                81019803,    // Merry Melffys
                68223137,    // One-Kuri-Way
                23792058,    // Speedroid Hexasaucer
                66970002,    // Number C39: Utopia Ray V
                49082032,    // Resurgam Xyz
                85520170,    // Scrap-Iron Sacred Statue
                59843383,    // Shiranui Sunsaga
                16169772,    // Instant Contact
            ] {
                let card = index.get_card(extra_return_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::ExtraDeck)
                        && !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck),
                    "c{extra_return_id} ({}) Extra Deck monster return must record ExtraDeck and not pollute Deck: all={:?}, to={:?}, edges={:?}",
                    card.name,
                    lua_prof.all_zones,
                    lua_prof.resolution_to_zones,
                    lua_prof.directed_edges
                );
                if extra_return_id == 85520170 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c85520170 Scrap-Iron Sacred Statue Duel.RaiseEvent(c, EVENT_SSET) must emit (OnField, OnField): {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 5: Prohibition EFFECT_LIMIT_SUMMON_PROC (`return false` in con_fn) excluded from Normal Summon procedures
            let dododo_bot = index.get_card(19700943).expect("Dododo Bot");
            let db_lua = official_lua_profile(dododo_bot);
            assert!(
                db_lua.self_activate_ranges.is_empty()
                    && db_lua.directed_edges.is_empty()
                    && !db_lua.all_zones.contains(&CanonicalZone::Hand),
                "c19700943 Dododo Bot EFFECT_LIMIT_SUMMON_PROC returning false must not fabricate Hand -> OnField Normal Summon proc: {:?}",
                db_lua
            );

            // 35. Round 11 Critic Defect 1-6 real scripts & invariants:
            //     - Defect 1: No raw-token / chunker scraping in analyze_compiler_profile & no count-only matching_group_locs leak in analyze_lua_ast
            {
                let tgc_card = index.get_card(2339825).expect("T.G. Close");
                let tgc_lua = official_lua_profile(tgc_card);
                let tgc_cmp = analyze_compiler_profile(tgc_card, index);
                assert!(
                    tgc_cmp.self_activate_ranges.contains(&CanonicalZone::GY)
                        && !tgc_cmp
                            .self_activate_ranges
                            .contains(&CanonicalZone::Banished)
                        && tgc_lua
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && tgc_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                        && !tgc_lua
                            .self_activate_ranges
                            .contains(&CanonicalZone::Banished),
                    "c2339825 T.G. Close must record GY and not Banished in Lua/compiler self_activate_ranges: {:?}",
                    tgc_lua.self_activate_ranges
                );
            }
            for (no_cond_leak_id, forbidden_zone) in [
                (25096909u32, CanonicalZone::Hand), // Simultaneous Equation Cannons (#Duel.GetMatchingGroup count query)
                (38943357, CanonicalZone::GY),      // Spell Power Mastery (count query in GY)
                (31828916, CanonicalZone::GY),      // Machina Armored Unit
                (44676200, CanonicalZone::OnField), // Hero Barrier
                (9000988, CanonicalZone::ExtraDeck), // Summon-origin history filter
            ] {
                let card = index.get_card(no_cond_leak_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                let cmp_prof = analyze_compiler_profile(card, index);
                assert!(
                    !lua_prof.all_zones.contains(&forbidden_zone)
                        && !cmp_prof.all_zones.contains(&forbidden_zone),
                    "c{no_cond_leak_id} ({}) must not leak precondition/count/history {forbidden_zone:?} into lua or compiler all_zones: lua={:?}, cmp={:?}",
                    card.name,
                    lua_prof.all_zones,
                    cmp_prof.all_zones
                );
            }

            //     - Defect 2: apply_effect_setter overwrites inherited attributes on cloned effects (e2 = e1:Clone())
            let fairy_tail = index.get_card(19326613).expect("Once Upon a Fairy Tail");
            let ft_tail_lua = official_lua_profile(fairy_tail);
            assert_eq!(
                ft_tail_lua.self_activate_ranges,
                BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished]),
                "c19326613 Once Upon a Fairy Tail e2a (EVENT_REMOVE) and e2b=e2a:Clone() (EVENT_TO_GRAVE) must record GY and Banished in self_activate_ranges"
            );
            for cloned_gy_id in [
                79582540u32, // Ancient Warriors - Savage Don Ying
                77421977,    // A.I. Shadow
            ] {
                let card = index.get_card(cloned_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::GY),
                    "c{cloned_gy_id} ({}) cloned effect overwriting SetCode/SetCategory/SetType must preserve GY: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 3: Narrowed EVENT_REMOVE + CATEGORY_LEAVE_GRAVE skip preserves legitimate Banished triggers
            let alfred = index
                .get_card(11852093)
                .expect("D/D/D Alfred the Divine Sage King");
            let alf_lua = official_lua_profile(alfred);
            assert!(
                alf_lua
                    .self_activate_ranges
                    .contains(&CanonicalZone::Banished)
                    && alf_lua.target_zones.contains(&CanonicalZone::GY)
                    && alf_lua.target_zones.contains(&CanonicalZone::Banished)
                    && alf_lua
                        .target_controllers
                        .contains(&SimpleController::SelfControl)
                    && alf_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && alf_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                "c11852093 D/D/D Alfred EVENT_REMOVE trigger must not be skipped by CATEGORY_LEAVE_GRAVE heuristic: {:?}",
                alf_lua
            );
            let emblema = index.get_card(61950680).expect("Emblema Salvation");
            let emb_lua = official_lua_profile(emblema);
            assert!(
                emb_lua
                    .self_activate_ranges
                    .contains(&CanonicalZone::Banished),
                "c61950680 Emblema Salvation e3 (EVENT_REMOVE clone) must record Banished in self_activate_ranges"
            );

            //     - Defect 4: Deck vs ExtraDeck disambiguation (filter_is_extra_monster_only, parent_summons_extra, EFFECT_LEAVE_FIELD_REDIRECT on Extra Deck monster)
            for main_deck_send_id in [
                53829527u32, // Crystron Cluster
                85407683,    // New World Stars
                56003780,    // Salamangreat Jack Jaguar
                78661338,    // Fantastical Dragon Phantazmay
                7477101,     // Seventh Tachyon
                69757518,    // Number C5: Chaos Chimera Dragon
                11434258,    // Saryuja's Shackles
                10406322,    // Alsei, the Sylvan High Protector
                83008724,    // Gunkan Suship Catch-of-the-Day
                4215180,     // Lollipo☆Yummy
                66975205,    // Yummyusment☆Mignon
                1759808,     // Fiendish Portrait (parent_summons_extra from Deck | ExtraDeck)
            ] {
                let card = index.get_card(main_deck_send_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::ExtraDeck)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::ExtraDeck))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::ExtraDeck))
                        && (main_deck_send_id != 7477101
                            || lua_prof.cost_zones.contains(&CanonicalZone::ExtraDeck))
                        && (main_deck_send_id != 11434258
                            || (lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)))),
                    "c{main_deck_send_id} ({}) SendtoDeck must record Deck and not fabricate ExtraDeck in resolution_to_zones: to={:?}, edges={:?}",
                    card.name,
                    lua_prof.resolution_to_zones,
                    lua_prof.directed_edges
                );
            }
            let blaze = index
                .get_card(47132793)
                .expect("Blaze, Supreme Ruler of all Dragons");
            let blaze_lua = official_lua_profile(blaze);
            assert!(
                blaze_lua
                    .resolution_to_zones
                    .contains(&CanonicalZone::ExtraDeck)
                    && !blaze_lua.resolution_to_zones.contains(&CanonicalZone::Deck)
                    && blaze_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                "c47132793 Blaze (Xyz monster) EFFECT_LEAVE_FIELD_REDIRECT with LOCATION_DECKBOT on self must map to ExtraDeck: {:?}",
                blaze_lua
            );

            //     - Defect 5: Duel.MoveSequence Deck-stacking vs OnField zone move
            for deck_stack_id in [
                16693254u32, // Gishki Avance
                24140059,    // A Cat of Ill Omen
                89529919,    // Field-Commander Rahz
                96565487,    // Blizzard Warrior
                856784,      // Draw of Fate
                72957245,    // Adamancipator Signs
                82099401,    // Crystal Seer
                61587183,    // Dark Scorpion - Chick the Yellow
                26964762,    // Destiny HERO - Dark Angel
                29424328,    // Diabolos, King of the Abyss
                27995943,    // Dr. Frankenderp
                54927180,    // Fukubiki
                92362073,    // Galaxy Satellite Dragon
                23384666,    // Gizmek Taniguku, the Immobile Intellect
                18658572,    // Goblin Circus
                62200831,    // Gunkan Sushipyard Seaside Supper Spot
                82434071,    // Infernity Pawn
                16387555,    // Kewl Tune Cue
            ] {
                let card = index.get_card(deck_stack_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck)
                        && lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Deck))
                        && (deck_stack_id != 16387555
                            || (lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && lua_prof.aura_scope_zones.is_empty()
                                && lua_prof
                                    .resolution_from_zones
                                    .contains(&CanonicalZone::Hand)
                                && lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY))))
                        && (deck_stack_id != 82099401
                            || (!lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY))),
                    "c{deck_stack_id} ({}) Duel.MoveSequence Deck-stacking must record Deck -> Deck without cleanup GY leak: from={:?}, to={:?}, edges={:?}",
                    card.name,
                    lua_prof.resolution_from_zones,
                    lua_prof.resolution_to_zones,
                    lua_prof.directed_edges
                );
            }

            //     - Defect 6: Engine failure/cleanup Duel.SendtoGrave guards & uncorroborated category typos
            for self_equip_or_negate_id in [
                35877582u32, // Aiwass, the Magistus Spell Spirit
                29353756,    // ZW - Eagle Claw
                32164201,    // ZW - Pegasus Twin Saber
                2896663,     // ZW - Dragonic Halberd
                76080032,    // ZW - Unicorn Spear
                76218313,    // Dragon Buster Destruction Sword
                2830693,     // Rainbow Kuriboh
                40240595,    // Cocoon of Evolution
                83743222,    // Goddess Bow
                46354113,    // Rocket Hermos Cannon
                10960419,    // Time Magic Hammer
                58293343,    // Tyrant Burst Dragon
                34755994,    // Artemis, the Magistus Moon Maiden
                32422602,    // Ancient Warriors - Ingenious Zhuge Kong
                64454614,    // Arcana Extra Joker
                27548199,    // Borreload Savage Dragon
                21834870,    // Fists of the Unrivaled Tenyi
                47946130,    // Gouki The Giant Ogre
                84521924,    // GranSolfachord Coolia
                94919024,    // Lunalight Crimson Fox
                43944080,    // Nemleria Dream Defender - Couette
                74762582,    // Subterror Fiendess
                49725936,    // Triple Burst Dragon
                4145852,     // Zoodiac Ramram
            ] {
                let card = index
                    .get_card(self_equip_or_negate_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && (self_equip_or_negate_id != 76218313
                            || lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)),
                    "c{self_equip_or_negate_id} ({}) engine SZONE/ACTIVATE cleanup SendtoGrave must not pollute resolution_to_zones with GY: {:?}",
                    card.name,
                    lua_prof.resolution_to_zones
                );
                if self_equip_or_negate_id == 76080032 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c76080032 ZW - Unicorn Spear pure LOCATION_HAND self-equip must emit (Hand, OnField) without fabricating (OnField, OnField): {:?}",
                        lua_prof
                    );
                }
            }
            let rafale = index.get_card(38916526).expect("Rafale, Champion Fur Hire");
            let raf_lua = official_lua_profile(rafale);
            assert!(
                !raf_lua.all_zones.contains(&CanonicalZone::Banished)
                    && !raf_lua.resolution_to_zones.contains(&CanonicalZone::GY),
                "c38916526 Rafale pure negation with header typo CATEGORY_REMOVE must not leak Banished or GY"
            );
            let vampire_awakening = index.get_card(31189536).expect("Vampire Awakening");
            let va_lua = official_lua_profile(vampire_awakening);
            assert!(
                !va_lua.resolution_to_zones.contains(&CanonicalZone::Hand),
                "c31189536 Vampire Awakening uncorroborated CATEGORY_TOHAND header typo must not pollute resolution_to_zones with Hand"
            );
            let samuel = index.get_card(76213610).expect("Officiator of Doom Samuel");
            let sam_lua = official_lua_profile(samuel);
            assert!(
                !sam_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Banished, CanonicalZone::Hand)),
                "c76213610 Officiator of Doom Samuel uncorroborated SetOperationInfo CATEGORY_TOHAND typo in s.tdtg must not fabricate (Banished, Hand)"
            );
            let golden_land = index.get_card(56984514).expect("Golden Land Forever!");
            let gl_lua = official_lua_profile(golden_land);
            assert!(
                !gl_lua.all_zones.contains(&CanonicalZone::Banished)
                    && !gl_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished),
                "c56984514 Golden Land Forever! uncorroborated SetOperationInfo CATEGORY_REMOVE typo must not fabricate Banished"
            );

            // 36. Round 12 Critic Defect 1-4 regression assertions:
            //     - Defect 1: Private-zone compiler targeting FPs are surfaced (never suppressed) by analyze_compiler_profile
            {
                // Pass E3 fixed c11801343 (Garbage Collector) compiler Deck target FP (TargetZones::Deck is now 0 FP).
                let gc = index
                    .get_card(11801343)
                    .expect("Garbage Collector in index");
                let lua_prof = official_lua_profile(gc);
                let cmp_prof = analyze_compiler_profile(gc, index);
                assert!(
                    !cmp_prof.target_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof.target_zones.contains(&CanonicalZone::Deck),
                    "c11801343 ({}) must no longer emit a Deck target FP",
                    gc.name
                );
            }
            {
                // Pass D1 fixed c33760966 (Dracotail Arthalion) compiler Hand target FP (TargetZones::Hand is now 0 FP).
                let arthalion = index
                    .get_card(33760966)
                    .expect("Dracotail Arthalion in index");
                let lua_prof = official_lua_profile(arthalion);
                let cmp_prof = analyze_compiler_profile(arthalion, index);
                assert!(
                    !cmp_prof.target_zones.contains(&CanonicalZone::Hand)
                        && !lua_prof.target_zones.contains(&CanonicalZone::Hand),
                    "c33760966 (Dracotail Arthalion) must no longer emit a Hand target FP"
                );
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                    "c33760966 Dracotail Arthalion dynamic EFFECT_LEAVE_FIELD_REDIRECT must emit OnField -> Banished without GY/Hand -> Banished"
                );
            }
            // Pass B1 Rank #6 fixed c98777036 (Tragoedia) `"with the same Level the sent monster had in the hand"` Hand leak.
            {
                let tragoedia = index.get_card(98777036).expect("Tragoedia in index");
                let cmp_prof = analyze_compiler_profile(tragoedia, index);
                assert!(
                    !cmp_prof.target_zones.contains(&CanonicalZone::Hand),
                    "c98777036 (Tragoedia) must no longer leak Hand into target_zones, got {:?}",
                    cmp_prof.target_zones
                );
            }

            //     - Defect 2: FilterCount / IsExists count queries, material pool groups, and GetEquipTarget exclusion arg
            let agave = index.get_card(2411269).expect("Agave Dragon");
            let agave_lua = official_lua_profile(agave);
            assert!(
                !agave_lua.all_zones.contains(&CanonicalZone::GY),
                "c2411269 Agave Dragon FilterCount/count-only GY group must not leak GY into all_zones"
            );
            let conv_wishes = index.get_card(20007374).expect("Converging Wishes");
            let cw_lua = official_lua_profile(conv_wishes);
            assert!(
                !cw_lua.cost_zones.contains(&CanonicalZone::OnField),
                "c20007374 Converging Wishes GetEquipTarget exclusion arg must not fabricate OnField in cost_zones: {cw_lua:?}"
            );

            //     - Defect 3: Duel.XyzSummon, Duel.SortDecktop, and uncorroborated CATEGORY_SEARCH header typos
            let returnia = index.get_card(197042).expect("Exosister Returnia");
            let ret_cmp = analyze_compiler_profile(returnia, index);
            assert!(
                !ret_cmp.cost_zones.contains(&CanonicalZone::OnField),
                "c197042 Exosister Returnia non-zonal LP cost must not fabricate OnField in cost_zones: {:?}",
                ret_cmp.cost_zones
            );
            let ret_lua = official_lua_profile(returnia);
            assert!(
                ret_lua
                    .resolution_to_zones
                    .contains(&CanonicalZone::OnField)
                    && ret_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !ret_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Banished)),
                "c197042 Exosister Returnia Duel.XyzSummon must preserve ExtraDeck -> OnField: {:?}",
                ret_lua
            );
            let drone = index.get_card(4474060).expect("SPYRAL GEAR - Drone");
            let drone_lua = official_lua_profile(drone);
            assert!(
                drone_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::Deck)
                    && drone_lua.resolution_to_zones.contains(&CanonicalZone::Deck)
                    && drone_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Deck)),
                "c4474060 SPYRAL GEAR - Drone Duel.SortDecktop must emit Deck -> Deck: {:?}",
                drone_lua
            );
            for (search_typo_id, expected_src) in [
                (17979378u32, CanonicalZone::ExtraDeck), // D/D Proud Chevalier
                (37781520, CanonicalZone::GY),           // Mermail Abyssleed
            ] {
                let card = index.get_card(search_typo_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                        && lua_prof
                            .directed_edges
                            .contains(&(expected_src, CanonicalZone::Hand))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                    "c{search_typo_id} ({}) uncorroborated CATEGORY_SEARCH header typo must not fabricate Deck -> Hand: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 4: Static EFFECT_TYPE_SINGLE EFFECT_LEAVE_FIELD_REDIRECT, non-activated continuous REASON_COST, and Junk Anchor GY target source
            for static_redirect_id in [
                3806388u32, // Core of Chaos
                18940725,   // Floowandereeze & Robina
            ] {
                let card = index.get_card(static_redirect_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&CanonicalZone::Banished)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::Banished)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c{static_redirect_id} ({}) static EFFECT_TYPE_SINGLE EFFECT_LEAVE_FIELD_REDIRECT must route OnField -> Banished instead of aura_scope_zones: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for cont_reason_cost_id in [
                2525268u32, // Defender, the Magical Knight
                6283472,    // Amorphage Pride
            ] {
                let card = index.get_card(cont_reason_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.is_empty(),
                    "c{cont_reason_cost_id} ({}) non-activated continuous REASON_COST must not populate cost_zones: {:?}",
                    card.name,
                    lua_prof.cost_zones
                );
                if cont_reason_cost_id == 6283472 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c6283472 Amorphage Pride maintenance release/destroy must record OnField -> GY"
                    );
                }
            }
            let junk_anchor = index.get_card(25148255).expect("Junk Anchor");
            let ja_lua = official_lua_profile(junk_anchor);
            assert!(
                ja_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && ja_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && ja_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                "c25148255 Junk Anchor must preserve GY -> OnField and ExtraDeck -> OnField: {:?}",
                ja_lua
            );

            // 37. Round 13 Critic Defect 1-4 regression assertions:
            //     - Defect 1: Non-movement resolution/target selections (SelectMatchingCard, RandomSelect, ConfirmCards),
            //       SwapDeckAndGrave, ShuffleDeck/ShuffleExtra, GrantAdditionalPendulumSummon, and continuous NegateEffect floodgates
            for non_move_extra_id in [
                21088856u32, // Spy-C-Spy (GetFieldGroup + RandomSelect + ConfirmCards + ShuffleExtra)
                59432181,    // Fusion Tag (SelectMatchingCard + ConfirmCards)
                50366775,    // Formud Skipper (SelectMatchingCard + ConfirmCards)
                58308221,    // Extra Pendulum (Pendulum.GrantAdditionalPendulumSummon)
            ] {
                let card = index.get_card(non_move_extra_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                    "c{non_move_extra_id} ({}) must record ExtraDeck in all_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if non_move_extra_id == 58308221 {
                    assert!(
                        lua_prof.resolution_from_zones
                            == BTreeSet::from([CanonicalZone::ExtraDeck])
                            && lua_prof.resolution_to_zones
                                == BTreeSet::from([CanonicalZone::OnField])
                            && lua_prof.directed_edges
                                == BTreeSet::from([(
                                    CanonicalZone::ExtraDeck,
                                    CanonicalZone::OnField,
                                )]),
                        "c58308221 Extra Pendulum GrantAdditionalPendulumSummon(LOCATION_EXTRA) must emit (ExtraDeck, OnField): {:?}",
                        lua_prof
                    );
                }
            }
            let exchange_spirit = index.get_card(17484499).expect("Exchange of the Spirit");
            let eos_lua = official_lua_profile(exchange_spirit);
            assert!(
                eos_lua.all_zones.contains(&CanonicalZone::Deck)
                    && eos_lua.all_zones.contains(&CanonicalZone::GY)
                    && eos_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::GY))
                    && eos_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                "c17484499 Exchange of the Spirit Duel.SwapDeckAndGrave must record Deck <-> GY: {:?}",
                eos_lua
            );
            let tainted_wisdom = index.get_card(28725004).expect("Tainted Wisdom");
            let tw_lua = official_lua_profile(tainted_wisdom);
            assert!(
                tw_lua.all_zones.contains(&CanonicalZone::Deck),
                "c28725004 Tainted Wisdom Duel.ShuffleDeck must record Deck in all_zones"
            );
            for mirror_id in [
                53341729u32, // Light-Imprisoning Mirror
                99735427,    // Shadow-Imprisoning Mirror
            ] {
                let card = index.get_card(mirror_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.aura_scope_zones,
                    BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField]),
                    "c{mirror_id} ({}) continuous EVENT_CHAIN_ACTIVATING NegateEffect floodgate must record GY and OnField in aura_scope_zones",
                    card.name
                );
            }

            //     - Defect 2: merge_from sub-filter isolation (`c22283204`), ExtraDeck return via SendtoHand (`c16780318`), and fb_loc_mask LOC_EXTRA (`c77116346`)
            let gaze_timaeus = index.get_card(22283204).expect("The Gaze of Timaeus");
            let gt_lua = official_lua_profile(gaze_timaeus);
            assert!(
                gt_lua.all_zones.contains(&CanonicalZone::Deck)
                    && gt_lua.resolution_to_zones.contains(&CanonicalZone::Deck)
                    && gt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && gt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                "c22283204 The Gaze of Timaeus s.tdfilter must not inherit checks_extra_monster_type from s.spfilter: {:?}",
                gt_lua
            );
            let super_all_in = index.get_card(16780318).expect("Super All In!");
            let sai_lua = official_lua_profile(super_all_in);
            assert!(
                sai_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && sai_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && sai_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && sai_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                    && sai_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && !sai_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c16780318 Super All In! must record GY self_activate_ranges, OnField -> ExtraDeck, and post-Draw GetOperatedGroup Hand -> OnField without (OnField, OnField): {:?}",
                sai_lua
            );
            let dinomist_charge = index.get_card(77116346).expect("Dinomist Charge");
            let dc_lua = official_lua_profile(dinomist_charge);
            assert!(
                dc_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && dc_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && dc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Hand)),
                "c77116346 Dinomist Charge eg:Filter with c:IsLocation(LOCATION_EXTRA) must record ExtraDeck -> Hand: {:?}",
                dc_lua
            );

            //     - Defect 3: Multi-card costs with :AddCard(c/e:GetHandler()), SelectFusionMaterial + Release(REASON_COST), tg_is_reveal_cost on eg, and aux.RemoveUntil in cost_fn
            let grid_sweeper = index.get_card(13090893).expect("Grid Sweeper");
            let gs_lua = official_lua_profile(grid_sweeper);
            assert!(
                gs_lua.cost_zones.contains(&CanonicalZone::GY)
                    && gs_lua.cost_zones.contains(&CanonicalZone::OnField)
                    && gs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && gs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c13090893 Grid Sweeper g:AddCard(e:GetHandler()) in cost_fn must record both GY and OnField -> Banished: {:?}",
                gs_lua
            );
            let junk_collector = index.get_card(58242947).expect("Junk Collector");
            let jc_lua = official_lua_profile(junk_collector);
            assert!(
                jc_lua.cost_zones.contains(&CanonicalZone::OnField)
                    && jc_lua.cost_zones.contains(&CanonicalZone::GY)
                    && jc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && jc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c58242947 Junk Collector g:AddCard(c) in cost_fn must record both OnField and GY -> Banished: {:?}",
                jc_lua
            );
            for hex_sealed_id in [
                15717011u32, // The Light - Hex-Sealed Fusion
                52101615,    // The Dark - Hex-Sealed Fusion
                88696724,    // The Earth - Hex-Sealed Fusion
            ] {
                let card = index.get_card(hex_sealed_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && !lua_prof.cost_zones.contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                    "c{hex_sealed_id} ({}) SelectFusionMaterial + Release(REASON_COST) must record OnField -> GY cost and not ExtraDeck -> GY: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let tilted_try = index.get_card(20216608).expect("Tilted Try");
            let tt_lua = official_lua_profile(tilted_try);
            assert!(
                tt_lua.cost_zones.contains(&CanonicalZone::Hand),
                "c20216608 Tilted Try reveal cost on eg must fall back to Hand in cost_zones: {:?}",
                tt_lua
            );
            let cerynemesia = index
                .get_card(43632709)
                .expect("Cerynemesia, Mystical Beast of the Forest");
            let cer_lua = official_lua_profile(cerynemesia);
            assert!(
                !cer_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::Hand))
                    && !cer_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                    && cer_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                    && cer_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c43632709 Cerynemesia aux.RemoveUntil in cost_fn must not fabricate (Hand, Hand) or (OnField, Hand): {:?}",
                cer_lua.directed_edges
            );

            //     - Defect 4: Uncorroborated header/possible-opinfo categories, mandatory-summon/excavate full-MZONE cleanup SendtoGrave,
            //       IsPlayerAffectedByEffect on BinOp::And, and battle target controller derivation
            for uncorrob_rm_id in [
                12863633u32, // Curse of the Circle
                67231737,    // Link Bumper
                84472026,    // Ghostrick Yeti
            ] {
                let card = index.get_card(uncorrob_rm_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                        && !lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::Banished),
                    "c{uncorrob_rm_id} ({}) uncorroborated CATEGORY_REMOVE header typo must not fabricate Banished: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let cloudy_canvas = index.get_card(53956001).expect("The Weather Cloudy Canvas");
            let cc_lua = official_lua_profile(cloudy_canvas);
            assert!(
                !cc_lua.all_zones.contains(&CanonicalZone::Hand)
                    && !cc_lua.resolution_to_zones.contains(&CanonicalZone::Hand)
                    && cc_lua.aura_scope_zones.is_empty(),
                "c53956001 The Weather Cloudy Canvas uncorroborated CATEGORY_TOHAND header typo and EFFECT_TYPE_GRANT must not fabricate Hand or OnField aura: {:?}",
                cc_lua
            );
            let thunder_discharge = index.get_card(27623932).expect("Thunder Discharge");
            let td_lua = official_lua_profile(thunder_discharge);
            assert!(
                !td_lua.all_zones.contains(&CanonicalZone::Deck)
                    && td_lua.all_zones.contains(&CanonicalZone::Hand)
                    && td_lua.all_zones.contains(&CanonicalZone::GY),
                "c27623932 Thunder Discharge SetPossibleOperationInfo(CATEGORY_EQUIP, LOCATION_DECK|LOCATION_GRAVE) must be masked to op_sum.select_locs (Hand|GY): {:?}",
                td_lua
            );
            for mzone_full_cleanup_id in [
                3773196u32, // D.D. Scout Plane
                48092532,   // D.D. Survivor
                69448290,   // Mist Valley Thunderbird
                30531525,   // Enchanting Fitting Room
            ] {
                let card = index
                    .get_card(mzone_full_cleanup_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::GY)
                        && !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY),
                    "c{mzone_full_cleanup_id} ({}) mandatory-summon / excavate full-MZONE cleanup SendtoGrave must not fabricate GY: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let insect_queen = index.get_card(91512835).expect("Insect Queen");
            let iq_lua = official_lua_profile(insect_queen);
            assert!(
                !iq_lua.all_zones.contains(&CanonicalZone::Hand) && iq_lua.cost_zones.is_empty(),
                "c91512835 Insect Queen passive EFFECT_ATTACK_COST must have empty cost_zones and not pollute Hand into all_zones: {:?}",
                iq_lua
            );
            for (battle_ctrl_id, expected_ctrls) in [
                (6799227u32, BTreeSet::from([SimpleController::SelfControl])), // Half Counter
                (70479321, BTreeSet::from([SimpleController::SelfControl])), // Performapal Drummerilla
                (
                    53490455,
                    BTreeSet::from([
                        SimpleController::SelfControl,
                        SimpleController::OpponentControl,
                    ]),
                ), // Salamangreat Raccoon
                (
                    89719143,
                    BTreeSet::from([
                        SimpleController::SelfControl,
                        SimpleController::OpponentControl,
                    ]),
                ), // Final Fusion
                (
                    93895605,
                    BTreeSet::from([
                        SimpleController::SelfControl,
                        SimpleController::OpponentControl,
                    ]),
                ), // Hate Buster
            ] {
                let card = index.get_card(battle_ctrl_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_eq!(
                    lua_prof.target_controllers, expected_ctrls,
                    "c{battle_ctrl_id} ({}) battle target controller mismatch",
                    card.name
                );
            }

            // 38. Round 14 Critic Defect 1-4 regression assertions:
            //     - Defect 1: adds_self_to_group isolation from sub-callbacks/rescon, Release cost ExtraDeck filtering, and SpElimFilter/Extra-monster LOC_HAND stripping
            for no_self_onfield_cost_id in [
                18378992u32, // Malefic Selector
                35252119,    // Virtual World Beast - Jiujiu
                41933425,    // Contact Gate
                51099515,    // Ghosts From the Past
                57348141,    // Twilight Eraser (rescon AddCard + RemoveCard)
                69815951,    // Drytron Meteonis Draconids
                88504133,    // Phantom Knights' Rank-Up-Magic Force
                92269002,    // Tri-Brigade Hammer
            ] {
                let card = index
                    .get_card(no_self_onfield_cost_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && (no_self_onfield_cost_id == 57348141
                            || !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)))
                        && (no_self_onfield_cost_id != 18378992
                            || (!lua_prof.cost_zones.contains(&CanonicalZone::Deck)
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Deck, CanonicalZone::Banished)))),
                    "c{no_self_onfield_cost_id} ({}) aux.SelectUnselectGroup / rescon must not fabricate OnField/Deck in cost_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if no_self_onfield_cost_id == 88504133 {
                    assert!(
                        !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::XyzMaterial))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial)),
                        "c88504133 Phantom Knights' Rank-Up-Magic Force shadowed cost local g must not leak GY into resolution_from_zones or (GY, XyzMaterial): {:?}",
                        lua_prof
                    );
                }
            }
            for no_self_hand_cost_id in [
                14732294u32, // White Knight Lord
                84425220,    // Armed Dragon LV10 White
                19438484,    // Ilios the Black Sun Dragon
                20419926,    // Execute Protocols (IsLinkMonster + SpElimFilter on HAND|MZONE|GRAVE)
            ] {
                let card = index.get_card(no_self_hand_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                        && (no_self_hand_cost_id != 20419926
                            || lua_prof.all_zones.contains(&CanonicalZone::GY)),
                    "c{no_self_hand_cost_id} ({}) must not fabricate Hand in cost_zones or (Hand, Banished): {:?}",
                    card.name,
                    lua_prof
                );
            }
            let crossrose = index.get_card(72218246).expect("Crossrose Dragon");
            let cr_lua = official_lua_profile(crossrose);
            assert!(
                !cr_lua.cost_zones.contains(&CanonicalZone::ExtraDeck)
                    && cr_lua.cost_zones.contains(&CanonicalZone::OnField),
                "c72218246 Crossrose Dragon SelectReleaseGroupCost with ExtraDeck mg must not insert ExtraDeck into cost_zones: {:?}",
                cr_lua.cost_zones
            );

            //     - Defect 2: tg_is_reveal_cost battle-target guard (c22479888) & hand reveal cost with SetTargetCard (c60619435)
            let clay_charge = index.get_card(22479888).expect("Clay Charge");
            let clay_lua = official_lua_profile(clay_charge);
            assert!(
                !clay_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && !clay_lua.all_zones.contains(&CanonicalZone::Hand),
                "c22479888 Clay Charge face-down attack target ConfirmCards must not fabricate Hand in cost_zones or all_zones: {:?}",
                clay_lua
            );
            let giant_ballgame = index.get_card(60619435).expect("Giant Ballgame");
            let gb_lua = official_lua_profile(giant_ballgame);
            assert!(
                gb_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && gb_lua.all_zones.contains(&CanonicalZone::Hand)
                    && gb_lua.target_controllers
                        == BTreeSet::from([
                            SimpleController::SelfControl,
                            SimpleController::OpponentControl,
                        ]),
                "c60619435 Giant Ballgame must record Hand in cost_zones and split-controller target_controllers={{SelfControl, OpponentControl}}: {:?}",
                gb_lua
            );

            //     - Defect 3: Player-forced 4-arg Duel.SendtoGrave(..., REASON_RULE, PLAYER_NONE, p)
            for forced_send_id in [
                3211439u32, // Forbidden Apocrypha
                60530944,   // Battle of the Elements
                73104892,   // Maple Maiden
            ] {
                let card = index.get_card(forced_send_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{forced_send_id} ({}) player-forced Duel.SendtoGrave(..., REASON_RULE, PLAYER_NONE, p) must record OnField -> GY: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 4: Resolution edge cross-pairing & source extraction (c1329620, c2609443, c3134857, c1688285)
            let cryme = index.get_card(1329620).expect("Tearlaments Cryme");
            let cryme_lua = official_lua_profile(cryme);
            assert!(
                cryme_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && !cryme_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && cryme_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && cryme_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && !cryme_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                    && cryme_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && cryme_lua
                        .resolution_to_zones
                        .iter()
                        .all(|&tz| cryme_lua.directed_edges.iter().any(|&(_, t)| t == tz)),
                "c1329620 Tearlaments Cryme must record GY self_activate_ranges, OnField -> Deck, Hand -> GY, no ExtraDeck, and no (Hand, Deck): {:?}",
                cryme_lua
            );
            let vimana = index.get_card(2609443).expect("Chronomaly Vimana");
            let vim_lua = official_lua_profile(vimana);
            assert!(
                !vim_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && !vim_lua.resolution_to_zones.contains(&CanonicalZone::GY)
                    && !vim_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial))
                    && vim_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::XyzMaterial)),
                "c2609443 Chronomaly Vimana has_leave_grave must mark XyzMaterial as paired_to and not fabricate GY or OnField -> XyzMaterial: {:?}",
                vim_lua
            );
            let orcustrion = index.get_card(3134857).expect("Orcustrion");
            let orc_lua = official_lua_profile(orcustrion);
            assert!(
                !orc_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && !orc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && orc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Deck)),
                "c3134857 Orcustrion dynamic_effects group iteration must not fabricate OnField in resolution_from_zones or (OnField, Deck): {:?}",
                orc_lua
            );
            let pinguicula = index.get_card(1688285).expect("Traptrix Pinguicula");
            let ping_lua = official_lua_profile(pinguicula);
            assert!(
                ping_lua.all_zones.contains(&CanonicalZone::Banished)
                    && ping_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && ping_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished)
                    && ping_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::XyzMaterial))
                    && ping_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::XyzMaterial)),
                "c1688285 Traptrix Pinguicula must record GY/Banished -> XyzMaterial: {:?}",
                ping_lua
            );

            // 39. Round 15 Critic Defect 1-4 regression assertions:
            //     - Defect 1: SpElimFilter preserves LOC_HAND in cost_zones & (Hand, Banished) while c20419926 excludes Hand
            for sp_elim_hand_cost_id in [
                3040496u32, // Chaos Ruler, the Chaotic Magical Dragon
                10071151,   // Lyla, Twilightsworn Enchantress
                13298352,   // Yaguramaru the Armor Ninja
                36197902,   // World Legacy Collapse
                69248256,   // Swordsoul Grandmaster - Chixiao
                88836438,   // Spright Smashers
            ] {
                let card = index.get_card(sp_elim_hand_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                    "c{sp_elim_hand_cost_id} ({}) SpElimFilter cost with LOCATION_HAND must record Hand in cost_zones and (Hand, Banished) in directed_edges: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 2: Reference targets in GY/Banished (c5969957, c37890974, c86133013) & SetOperationInfo group/target-var pairing (c6958567, c6374519)
            let rokket_recharger = index.get_card(5969957).expect("Rokket Recharger");
            let rr_lua = official_lua_profile(rokket_recharger);
            assert!(
                !rr_lua.all_zones.contains(&CanonicalZone::Banished)
                    && !rr_lua.target_zones.contains(&CanonicalZone::Banished)
                    && !rr_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished)
                    && !rr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                "c5969957 Rokket Recharger post-destruction floodgate LOCATION_REMOVED must not leak Banished: {:?}",
                rr_lua
            );
            for ref_gy_ban_id in [
                37890974u32, // Training Fur Hire, Fur All Your Training Needs
                86133013,    // Level Resist Wall
            ] {
                let card = index.get_card(ref_gy_ban_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                        && lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY]),
                    "c{ref_gy_ban_id} ({}) post-destruction floodgate LOCATION_REMOVED must strip Banished and keep GY target: {:?}",
                    card.name,
                    lua_prof
                );
                assert_eq!(
                    lua_prof.resolution_from_zones,
                    BTreeSet::from([CanonicalZone::Deck]),
                    "c{ref_gy_ban_id} ({}) GY/Banished reference target must not leak into resolution_from_zones: {:?}",
                    card.name,
                    lua_prof
                );
                assert_eq!(
                    lua_prof.directed_edges,
                    BTreeSet::from([(CanonicalZone::Deck, CanonicalZone::OnField)]),
                    "c{ref_gy_ban_id} ({}) must only emit (Deck, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }
            {
                let no_self_onfield_edge_id = 6958567u32; // Witchcrafter Celebration
                let card = index
                    .get_card(no_self_onfield_edge_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{no_self_onfield_edge_id} ({}) SetOperationInfo group/target variable must pair directly and not fabricate (OnField, OnField): {:?}",
                    card.name,
                    lua_prof.directed_edges
                );
            }

            //     - Defect 3: SetValue(0xff) ATTRIBUTE_ALL (c81210420), CATEGORY_HANDES banish-from-hand (c26557451, c47439573), and non-movement CATEGORY_LEAVE_GRAVE (c45064756, c45702014)
            let magical_hats = index.get_card(81210420).expect("Magical Hats");
            let mh_lua = official_lua_profile(magical_hats);
            assert!(
                mh_lua.aura_scope_zones.is_empty()
                    && !mh_lua.all_zones.contains(&CanonicalZone::Hand)
                    && !mh_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !mh_lua.all_zones.contains(&CanonicalZone::Banished),
                "c81210420 Magical Hats SetValue(0xff) must not hallucinate LOC_ALL into aura_scope_zones or all_zones: {:?}",
                mh_lua
            );
            for banish_handes_id in [
                26557451u32, // Draw Discharge
                47439573,    // Heartless Drop Off
            ] {
                let card = index.get_card(banish_handes_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::GY)
                        && !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && lua_prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{banish_handes_id} ({}) banish-only CATEGORY_HANDES must emit Hand -> Banished and not fabricate GY or (Hand, GY): {:?}",
                    card.name,
                    lua_prof
                );
            }
            for dummy_leave_gy_id in [
                45064756u32, // Rebirth Judgment
                45702014,    // Elementsaber Molehu
            ] {
                let card = index.get_card(dummy_leave_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY),
                    "c{dummy_leave_gy_id} ({}) non-movement CATEGORY_LEAVE_GRAVE must not fabricate GY in resolution_from_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if dummy_leave_gy_id == 45064756 {
                    assert_eq!(
                        lua_prof.aura_scope_zones,
                        BTreeSet::from([CanonicalZone::GY]),
                        "c45064756 Rebirth Judgment SetTargetRange(LOCATION_GRAVE, LOCATION_GRAVE) must intersect s.rctg dead-branch LOCATION_MZONE out of aura_scope_zones: {:?}",
                        lua_prof
                    );
                    assert_eq!(
                        lua_prof.all_zones,
                        BTreeSet::from([CanonicalZone::GY]),
                        "c45064756 Rebirth Judgment must not fabricate OnField in all_zones: {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 4: Post-SendtoGrave IsLocation(LOCATION_GRAVE) + Reveal/eg fallback (c92447211, c22530212),
            //       EVENT_CHAINING negation triggering location (c65703851, c72648810), nested inline dynamic_effects (c17412721),
            //       and non-targeting Duel.IsExistingTarget (c28306253, c50687050)
            for hand_to_gy_id in [
                92447211u32, // Long-Tailed Black Horse
                22530212,    // Magic Hand
            ] {
                let card = index.get_card(hand_to_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{hand_to_gy_id} ({}) must record Hand in resolution_from_zones and (Hand, GY) in directed_edges: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let debunk = index.get_card(65703851).expect("Debunk");
            let deb_lua = official_lua_profile(debunk);
            assert!(
                deb_lua.resolution_from_zones.contains(&CanonicalZone::Hand)
                    && deb_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && deb_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                    && deb_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c65703851 Debunk must record Hand/GY in resolution_from_zones and Hand/GY -> Banished: {:?}",
                deb_lua
            );
            let unwavering_bond = index.get_card(72648810).expect("Unwavering Bond");
            let ub_lua = official_lua_profile(unwavering_bond);
            assert!(
                ub_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && ub_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c72648810 Unwavering Bond must record OnField in resolution_from_zones and OnField -> Banished: {:?}",
                ub_lua
            );
            let norden = index.get_card(17412721).expect("Elder Entity Norden");
            let nord_lua = official_lua_profile(norden);
            assert!(
                nord_lua.all_zones.contains(&CanonicalZone::Banished)
                    && nord_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && nord_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && !nord_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c17412721 Elder Entity Norden nested inline dynamic_effects must extract OnField -> Banished without (GY, Banished): {:?}",
                nord_lua
            );
            for non_tg_existing_id in [
                28306253u32, // Angry Burger
                50687050,    // Arktos XII - Chronochasm Vaylantz
            ] {
                let card = index.get_card(non_tg_existing_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.is_empty() && lua_prof.target_controllers.is_empty(),
                    "c{non_tg_existing_id} ({}) non-targeting Duel.IsExistingTarget must not fabricate target_zones or target_controllers: {:?}",
                    card.name,
                    lua_prof
                );
            }

            // 40. Round 16 Critic Defect 1-4 regression assertions:
            //     - Defect 1: No orphaned resolution_from_zones when all_to_paired is true, and aux.GetMMZonesPointedTo excluded
            for excluded_mmz in ["Auxiliary.GetMMZonesPointedTo", "aux.GetMMZonesPointedTo"] {
                assert!(
                    !global_libs.contains_key(excluded_mmz),
                    "{excluded_mmz} must not be inserted into global_lib_summaries"
                );
            }
            for no_orphan_from_id in [
                99674361u32, // World Legacy Succession (aux.GetMMZonesPointedTo)
                36492575,    // Marincess Sea Horse (aux.GetMMZonesPointedTo)
                78859567,    // Packet Link (aux.GetMMZonesPointedTo)
                86346363,    // Time Reloader (aux.GetMMZonesPointedTo)
                16947147,    // Speedroid Menko (ChangePosition after SpecialSummon)
                69680031, // Dogmatika Fleurdelis, the Knighted (NegateRelatedChain after SpecialSummon)
                55584558, // Purrely Delicious Memory (indestructable aura after SpecialSummon)
                15778492, // Gaming Gamer GG (name-copy after SpecialSummon)
                8775395,  // Evil Eyes Unleashed (equip target selection)
            ] {
                let card = index.get_card(no_orphan_from_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField),
                    "c{no_orphan_from_id} ({}) must not fabricate orphaned OnField in resolution_from_zones: {:?}",
                    card.name,
                    lua_prof
                );
                for &fz in &lua_prof.resolution_from_zones {
                    assert!(
                        lua_prof.directed_edges.iter().any(|&(f, _)| f == fz),
                        "c{no_orphan_from_id} ({}) resolution_from_zone {fz:?} must have an outgoing edge in directed_edges: {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }

            //     - Defect 2: No orphaned resolution_to_zones on EVENT_CHAINING negate-and-move, Pendulum MoveToField(LOCATION_PZONE),
            //       top-level EVENT_LEAVE_FIELD / FZONE maintenance destroy, Overexaggeration, and Cloudian - Poison Cloud
            for (chaining_neg_id, expected_dst) in [
                (7403341u32, CanonicalZone::Banished), // Cynet Conflict
                (34507039, CanonicalZone::Deck),       // Wiretap
                (43270827, CanonicalZone::Banished),   // Therion Cross
                (99188141, CanonicalZone::Banished),   // The Huge Revolution is Over
                (86060749, CanonicalZone::Deck),       // Stall Turn
                (42444868, CanonicalZone::Deck),       // Rebirth of Parshath
                (88926295, CanonicalZone::Deck),       // Evigishki Neremanas
            ] {
                let card = index.get_card(chaining_neg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, expected_dst)),
                    "c{chaining_neg_id} ({}) EVENT_CHAINING negate-and-move must record OnField -> {expected_dst:?}: {:?}",
                    card.name,
                    lua_prof
                );
                for &tz in &lua_prof.resolution_to_zones {
                    assert!(
                        lua_prof.directed_edges.iter().any(|&(_, t)| t == tz),
                        "c{chaining_neg_id} ({}) resolution_to_zone {tz:?} must have an incoming edge in directed_edges: {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }
            for pzone_mtf_id in [
                22070401u32,
                24070330,
                31987203,
                37491810,
                43502497,
                58074177,
                72402069,
                80896940,
                82661461,
                84569886,
                93729065,
                95568112,
                95685352,
            ] {
                let card = index.get_card(pzone_mtf_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{pzone_mtf_id} ({}) Duel.MoveToField(c, ..., LOCATION_PZONE) must record (OnField, OnField): {:?}",
                    card.name,
                    lua_prof
                );
                if pzone_mtf_id == 95685352 {
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                            && lua_prof
                                .resolution_from_zones
                                .contains(&CanonicalZone::ExtraDeck)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                        "c95685352 Dark Anthelion Dragon s.pendulum_level must record ExtraDeck -> OnField: {:?}",
                        lua_prof
                    );
                }
            }
            for (leave_or_maint_id, expected_dst) in [
                (45452224u32, CanonicalZone::Banished), // Kinka-byo (top-level EVENT_LEAVE_FIELD)
                (54631665, CanonicalZone::GY), // SPYRAL Resort (LOCATION_FZONE maintenance self-destroy)
                (83982270, CanonicalZone::GY), // Cloudian - Poison Cloud (EVENT_BATTLE_DESTROYED destroy)
            ] {
                let card = index.get_card(leave_or_maint_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, expected_dst)),
                    "c{leave_or_maint_id} ({}) must record OnField -> {expected_dst:?}: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let overexaggeration = index.get_card(96352712).expect("Overexaggeration");
            let overex_lua = official_lua_profile(overexaggeration);
            assert!(
                overex_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && overex_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "c96352712 Overexaggeration must connect both (OnField, GY) and (OnField, Hand): {:?}",
                overex_lua
            );

            //     - Defect 3: aux.RemoveUntil 8th arg skip (c39576656), initial_effect local params table (c38129297),
            //       Release LOC_GRAVE mask (c81306186), Duel.Destroy REASON_RULE skip (c75223115), and EFFECT_TYPE_SINGLE EFFECT_TO_GRAVE_REDIRECT (c28151978, c17241941)
            let crackle = index.get_card(39576656).expect("Kewl Tune Crackle");
            let crackle_lua = official_lua_profile(crackle);
            assert!(
                !crackle_lua
                    .resolution_to_zones
                    .contains(&CanonicalZone::Deck)
                    && !crackle_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && !crackle_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Deck))
                    && crackle_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Banished)),
                "c39576656 Kewl Tune Crackle aux.RemoveUntil s.retop callback must not fabricate Deck/ExtraDeck in resolution_to_zones: {:?}",
                crackle_lua
            );
            let double_interlock = index.get_card(38129297).expect("Double Interlock");
            let di_lua = official_lua_profile(double_interlock);
            assert!(
                di_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && di_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && di_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && !di_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && !di_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c38129297 Double Interlock local fusion_params/ritual_params in s.initial_effect must resolve GY -> Banished without fabricating Hand/OnField -> GY: {:?}",
                di_lua
            );
            let renewal = index.get_card(81306186).expect("Renewal of the World");
            let ren_lua = official_lua_profile(renewal);
            assert!(
                !ren_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                    && ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Banished))
                    && ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                    && ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                    && ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Hand))
                    && !ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                    && !ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && !ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                    && !ren_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c81306186 Renewal of the World chained e:GetLabelObject():GetLabelObject() must bind (Banished, OnField) and (Banished, Hand) without cross-pairing GY/OnField: {:?}",
                ren_lua
            );
            let malefic_territory = index.get_card(75223115).expect("Malefic Territory");
            let mt_terr_lua = official_lua_profile(malefic_territory);
            assert!(
                !mt_terr_lua.resolution_to_zones.contains(&CanonicalZone::GY)
                    && !mt_terr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c75223115 Malefic Territory Duel.Destroy(sg, REASON_RULE) must not fabricate GY in resolution_to_zones or (OnField, GY): {:?}",
                mt_terr_lua
            );
            for single_tg_redir_id in [
                28151978u32, // Speedroid Dominobutterfly
                17241941,    // Gigathunder Giclops
            ] {
                let card = index.get_card(single_tg_redir_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::Banished)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c{single_tg_redir_id} ({}) EFFECT_TYPE_SINGLE + EFFECT_TO_GRAVE_REDIRECT must emit OnField -> Banished instead of floodgate GY -> Banished: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 4: SetTargetCard with unrelated GetMatchingGroup (c21419436, c15216188) & uses_eg_select before paired_from (c28570310, c80193355)
            let abominator = index
                .get_card(21419436)
                .expect("Unchained Soul Rage Abominator");
            let abom_lua = official_lua_profile(abominator);
            assert!(
                abom_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && !abom_lua
                        .target_controllers
                        .contains(&SimpleController::SelfControl),
                "c21419436 Unchained Soul Rage Abominator must not hijack SelfControl from non-targeting Fiend destroy group: {:?}",
                abom_lua
            );
            let time_engine = index.get_card(15216188).expect("Time Engine");
            let te_lua = official_lua_profile(time_engine);
            assert!(
                te_lua.target_zones == BTreeSet::from([CanonicalZone::GY])
                    && !te_lua.all_zones.contains(&CanonicalZone::Banished)
                    && te_lua.target_controllers == BTreeSet::from([SimpleController::SelfControl])
                    && te_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && te_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c15216188 Time Engine must record destroyed monster target_zones={{GY}} without Banished, target_controllers={{SelfControl}}, and GY -> OnField: {:?}",
                te_lua
            );
            for eg_return_hand_id in [
                28570310u32, // Mythical Beast Garuda
                80193355,    // Dramatic Rescue
            ] {
                let card = index.get_card(eg_return_hand_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof.resolution_to_zones.contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                    "c{eg_return_hand_id} ({}) uses_eg_select return to hand alongside Hand -> OnField Special Summon must emit (OnField, Hand): {:?}",
                    card.name,
                    lua_prof
                );
            }

            // 41. Round 6 Critic Audit Fixes:
            //     - Defect 1: Revival SetTargetCard on LabelObject/eg tracker groups (c15216188, c23639291, c35129241, c42388271, c60306277)
            for (revival_tg_id, expected_tg_zones, expected_ctrl) in [
                (
                    23639291u32,
                    vec![CanonicalZone::GY],
                    SimpleController::SelfControl,
                ), // Raging Cloudian
                (
                    35129241,
                    vec![CanonicalZone::GY],
                    SimpleController::SelfControl,
                ), // Stardust Wish
                (42388271, vec![CanonicalZone::GY], SimpleController::Either), // World Legacy - "World Ark" (no controller check in s.sptg / s.spfilter)
                (
                    60306277,
                    vec![CanonicalZone::GY],
                    SimpleController::SelfControl,
                ), // Synchro Zone
                (
                    30585393,
                    vec![CanonicalZone::GY],
                    SimpleController::SelfControl,
                ), // Puzzle Reborn (floodgate LOCATION_REMOVED stripped on EVENT_DESTROYED)
                (
                    82460246,
                    vec![CanonicalZone::GY],
                    SimpleController::SelfControl,
                ), // Peaceful Planet Calarium (floodgate LOCATION_REMOVED stripped on EVENT_DESTROYED)
            ] {
                let card = index.get_card(revival_tg_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                let exp_set: BTreeSet<CanonicalZone> = expected_tg_zones.into_iter().collect();
                assert!(
                    lua_prof.target_zones == exp_set
                        && !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                        && lua_prof.target_controllers == BTreeSet::from([expected_ctrl])
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                    "c{revival_tg_id} ({}) must populate target_zones={:?} without Banished, target_controllers={{{:?}}}, and (GY, OnField): {:?}",
                    card.name,
                    exp_set,
                    expected_ctrl,
                    lua_prof
                );
            }

            //     - Defect 2: Orphaned resolution_from_zones & resolution_to_zones (Hand->Hand, Deck->Deck, read-only :Iter/aux.Next,
            //       EFFECT_EXTRA_FUSION_MATERIAL, Afterglow op_sel_slice, self_actions & SetLabelObject reveal-targets)
            for orphan_fix_id in [
                9032529u32, // Graceful Tear (Hand -> Hand)
                29654737,   // Amazoness Chain Master (Hand -> Hand)
                43528009,   // Gold Moon Coin (Hand -> Hand, Deck -> Hand)
                16605586,   // Destiny HERO - Denier (Deck -> Deck)
                31706048,   // World Legacy Survivor (Deck -> Deck)
                69522668,   // Magikey Fiend - Transfurlmine (read-only :Iter(), OnField -> GY)
                90969892,   // Tribe Drive (read-only aux.Next(g))
                43575579,   // Afterglow (GetMatchingGroup Remove + SelectMatchingCard SendtoDeck)
                63571750,   // Pharaoh's Treasure (self SendtoGrave Hand -> GY)
                93078761,   // Diced Dice (self SendtoHand/SendtoDeck OnField -> Hand/Deck)
                79015062,   // A.I. Connect (SetLabelObject + SetTargetCard Hand -> OnField/Deck)
                94467314,   // Rain of Frogs (self SSet OnField -> OnField)
                29792472,   // Yad'al-Hecahands (SSet OnField -> OnField)
                93294363, // Ib'al-Hecahands (SpecialSummon GY -> OnField; GetLocationCountFromEx guard stripped)
                22011689, // Predaplant Moray Nepenthes (Equip OnField -> OnField)
                39537362, // Ordeal of a Traveler (GetAttacker OnField -> Hand)
            ] {
                let card = index.get_card(orphan_fix_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                for &fz in &lua_prof.resolution_from_zones {
                    assert!(
                        lua_prof.directed_edges.iter().any(|&(f, _)| f == fz),
                        "c{orphan_fix_id} ({}) must not have orphaned resolution_from_zone {:?}: {:?}",
                        card.name,
                        fz,
                        lua_prof
                    );
                }
                for &tz in &lua_prof.resolution_to_zones {
                    assert!(
                        lua_prof.directed_edges.iter().any(|&(_, t)| t == tz),
                        "c{orphan_fix_id} ({}) must not have orphaned resolution_to_zone {:?}: {:?}",
                        card.name,
                        tz,
                        lua_prof
                    );
                }
                if orphan_fix_id == 93294363 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                        "c93294363 Ib'al-Hecahands GetLocationCountFromEx early-return guard must not fabricate ExtraDeck: {:?}",
                        lua_prof
                    );
                }
                if orphan_fix_id == 31706048 {
                    assert!(
                        lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                            && !lua_prof
                                .resolution_to_zones
                                .contains(&CanonicalZone::ExtraDeck)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::ExtraDeck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::ExtraDeck)),
                        "c31706048 World Legacy Survivor must record Deck and not fabricate ExtraDeck in resolution_to_zones: {:?}",
                        lua_prof
                    );
                }
            }
            for extra_fus_banish_id in [
                2344618u32, // Lunalight Masquerade
                5370235,    // Cyberdark Chimera
                72064891,   // Curse of Dragon, the Magical Knight Dragon
            ] {
                let card = index.get_card(extra_fus_banish_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::GY)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::Banished)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                        && lua_prof
                            .resolution_to_zones
                            .iter()
                            .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                    "c{extra_fus_banish_id} ({}) EFFECT_EXTRA_FUSION_MATERIAL + Fusion.BanishMaterial must emit GY -> Banished without orphaned zones or OnField -> Banished: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 3: Fabricated (OnField, OnField) self-loops across Token effects, non-SZone SpecialSummons, Ostinato stage2, and Salamangreat Charge
            for no_self_loop_id in [
                65515667u32, // Motor Kaiser
                11738489,    // The Arrival Cyberse @Ignister
                17000165,    // Reptilianne Recoil
                44052074,    // Ancient Gear Catapult
                13935001,    // Lunalight Serenade Dance
                30650147,    // Vendread Reorigin
                35514096,    // Lord British Space Fighter
                44097050,    // Mecha Phantom Beast Auroradon
                67949763,    // Corrupted Keys
                68815401,    // Wild Fire
                76524506,    // Garden Rose Flora
                87240371,    // Beetrooper Descent
                93130021,    // Victory Viper XX03
                94384774,    // Ebisu Shinsen Matsuri
                45005708,    // The Bystial Aluber
                14577226,    // Windwitch - Winter Bell
                17535764,    // Gokipole
                19024706,    // Hero Counterattack
                40551410,    // Staff Recipe
                81476402,    // Wicked Serpent Night Dragon
            ] {
                let card = index.get_card(no_self_loop_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{no_self_loop_id} ({}) must not fabricate (OnField, OnField) self-loop: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for draw_sp_id in [
                33541430u32, // Flower Cardian Moonflowerviewing
                45450218,    // Ally of Justice Omni-Weapon
            ] {
                let card = index.get_card(draw_sp_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Hand))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                        && !lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                    "c{draw_sp_id} ({}) Draw + SpecialSummon must emit Deck -> Hand and Hand -> OnField without OnField in resolution_from_zones or (OnField, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }
            let ostinato = index.get_card(9113513).expect("Ostinato");
            let ost_lua = official_lua_profile(ostinato);
            assert!(
                ost_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && ost_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && !ost_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                    && !ost_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c9113513 Ostinato stage2 must emit (GY, OnField) and (OnField, GY) without self-loops: {:?}",
                ost_lua
            );
            assert!(
                sgc_lua
                    .directed_edges
                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                    && sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                    && sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Deck))
                    && sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && !sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && !sgc_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c83533296 Salamangreat Charge must propagate rg target_var_locs from aux.SelectUnselectGroup(g, ...) without self-loop: {:?}",
                sgc_lua
            );

            //     - Defect 4: Negated IsType(TYPE_FUSION) (c44482554), engine cleanup SendtoGrave (c20644748, c82099401, c87902575),
            //       and 1-tp trailing filter arg controller flip (c43573231)
            let dracotail_pan = index.get_card(44482554).expect("Dracotail Pan");
            let dpan_lua = official_lua_profile(dracotail_pan);
            assert!(
                !dpan_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !dpan_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && dpan_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                "c44482554 Dracotail Pan negated not c:IsType(TYPE_FUSION) must not fabricate ExtraDeck: {:?}",
                dpan_lua
            );
            let spatial_collapse = index.get_card(20644748).expect("Spatial Collapse");
            let sc_lua = official_lua_profile(spatial_collapse);
            assert!(
                sc_lua.aura_scope_zones == BTreeSet::from([CanonicalZone::OnField])
                    && sc_lua.all_zones == BTreeSet::from([CanonicalZone::OnField])
                    && !sc_lua.resolution_to_zones.contains(&CanonicalZone::GY),
                "c20644748 Spatial Collapse passive EFFECT_MAX_MZONE/SZONE must record OnField in aura_scope_zones/all_zones while engine cleanup SendtoGrave must not fabricate GY: {:?}",
                sc_lua
            );
            let morpho = index.get_card(43573231).expect("Morpho Butterspy");
            let morpho_lua = official_lua_profile(morpho);
            assert!(
                morpho_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && morpho_lua.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl]),
                "c43573231 Morpho Butterspy 1-tp trailing filter arg must flip s.cfilter to OpponentControl: {:?}",
                morpho_lua
            );

            // 42. Round 7 Critic Audit Fixes:
            //     - Defect 2: GetMinGroup/GetMaxGroup target_var_locs propagation and EVENT_CUSTOM gate on uses_group_select (c90812044 Chain Summon)
            let chain_summon = index.get_card(90812044).expect("Chain Summon");
            let cs_lua = official_lua_profile(chain_summon);
            assert!(
                cs_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && cs_lua.target_controllers == BTreeSet::from([SimpleController::SelfControl])
                    && cs_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && !cs_lua.all_zones.contains(&CanonicalZone::Deck)
                    && !cs_lua.all_zones.contains(&CanonicalZone::GY)
                    && !cs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && cs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && cs_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                "c90812044 Chain Summon must resolve target_zones={{OnField}}, target_controllers={{SelfControl}}, and ExtraDeck <-> OnField without fabricating Deck or GY: {:?}",
                cs_lua
            );

            //     - Defect 3: Dynamic EFFECT_TYPE_FIELD EFFECT_TO_GRAVE_REDIRECT floodgates (c31849106, c91800273) & SetValue(LOCATION_DECKSHF) (c11448373)
            for dyn_field_gy_redir_id in [
                31849106u32, // Different Dimension Ground
                91800273,    // Dimension Shifter
            ] {
                let card = index
                    .get_card(dyn_field_gy_redir_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.aura_scope_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                        && !lua_prof.all_zones.contains(&CanonicalZone::OnField)
                        && !lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c{dyn_field_gy_redir_id} ({}) dynamic EFFECT_TYPE_FIELD EFFECT_TO_GRAVE_REDIRECT must populate aura_scope_zones={{GY, Banished}} and (GY, Banished) without fabricating OnField: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let grave_prot = index.get_card(11448373).expect("Grave Protector");
            let gp_lua = official_lua_profile(grave_prot);
            assert!(
                !gp_lua.all_zones.contains(&CanonicalZone::Banished)
                    && gp_lua.all_zones.contains(&CanonicalZone::GY)
                    && gp_lua.aura_scope_zones.is_empty()
                    && gp_lua.resolution_from_zones == BTreeSet::from([CanonicalZone::OnField])
                    && gp_lua.resolution_to_zones == BTreeSet::from([CanonicalZone::Deck])
                    && gp_lua.directed_edges
                        == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Deck)]),
                "c11448373 Grave Protector concrete-source field EFFECT_TO_GRAVE_REDIRECT (LOCATION_MZONE -> LOCATION_DECKSHF) must record GY in all_zones, leave aura_scope_zones empty, and emit (OnField, Deck): {:?}",
                gp_lua
            );

            //     - Defect 4: Resolution source/destination pairing fixes (c32302078, c31801517, temporary-banish returns, and reveal-only ConfirmCards)
            for revive_no_orphan_id in [
                32302078u32, // Dhampir Vampire Sheridan
                31801517,    // Number 62: Galaxy-Eyes Prime Photon Dragon
            ] {
                let card = index.get_card(revive_no_orphan_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                        && lua_prof
                            .resolution_to_zones
                            .iter()
                            .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                    "c{revive_no_orphan_id} ({}) must pair OnField revival from GY without orphaned resolution_to_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if revive_no_orphan_id == 32302078 {
                    assert!(
                        !lua_prof
                            .aura_scope_zones
                            .contains(&CanonicalZone::ExtraDeck)
                            && !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                            && lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                        "c32302078 Dhampir Vampire Sheridan EFFECT_XYZ_LEVEL in LOCATION_EXTRA must scope to OnField without leaking ExtraDeck: {:?}",
                        lua_prof
                    );
                }
            }
            for (temp_banish_id, expected_ret_dst) in [
                (43262273u32, CanonicalZone::Hand),   // Appointer of the Red Lotus
                (48814566, CanonicalZone::ExtraDeck), // Banquet of Millions
                (56256517, CanonicalZone::Hand),      // Ledger of Legerdemain
                (82257940, CanonicalZone::Hand),      // Gift Exchange
            ] {
                let card = index.get_card(temp_banish_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::OnField)
                        && !lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::Banished)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, expected_ret_dst)),
                    "c{temp_banish_id} ({}) delayed temporary-banish return must pair Banished -> {expected_ret_dst:?} without fabricating OnField: {:?}",
                    card.name,
                    lua_prof
                );
                if temp_banish_id == 48814566 {
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                            && !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::Deck)),
                        "c48814566 Banquet of Millions must return banished Extra Deck cards to ExtraDeck without fabricating Deck: {:?}",
                        lua_prof
                    );
                }
            }
            let psy_omega = index.get_card(74586817).expect("PSY-Framelord Omega");
            let omega_lua = official_lua_profile(psy_omega);
            assert!(
                omega_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                    && omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                    && omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Hand))
                    && omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                    && !omega_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "c74586817 PSY-Framelord Omega must emit (OnField, Banished), (Hand, Banished), (Banished, OnField), (Banished, Hand), and (GY, ExtraDeck) without (OnField, Hand): {:?}",
                omega_lua
            );
            let fus_dep = index.get_card(6498706).expect("Fusion Deployment");
            let fd_lua = official_lua_profile(fus_dep);
            assert!(
                !fd_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::ExtraDeck)
                    && !fd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && fd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && fd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c6498706 Fusion Deployment reveal-only LOCATION_EXTRA SelectMatchingCard must not pair ExtraDeck -> OnField: {:?}",
                fd_lua
            );
            let ai_meet = index.get_card(6552971).expect("A.I. Meet You");
            let aim_lua = official_lua_profile(ai_meet);
            assert!(
                aim_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && aim_lua.all_zones.contains(&CanonicalZone::Hand)
                    && aim_lua.resolution_from_zones == BTreeSet::from([CanonicalZone::Deck])
                    && aim_lua.directed_edges
                        == BTreeSet::from([(CanonicalZone::Deck, CanonicalZone::Hand)]),
                "c6552971 A.I. Meet You reveal-only LOCATION_HAND|LOCATION_EXTRA SelectMatchingCard must not pair ExtraDeck -> Hand: {:?}",
                aim_lua
            );

            // 43. Round 8 Critic Audit Fixes:
            //     - Defect 1: Duel.MoveToField sub-actions (MoveToPZone/MoveToSZone/MoveToFZone/MoveToMZone) respect REASON_COST & self vs non-self
            let move_cost_script = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_HAND)
                    e1:SetCost(s.cost)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.cost(e,tp,eg,ep,ev,re,r,rp,chk)
                    local c=e:GetHandler()
                    if chk==0 then return Duel.CheckPendulumZones(tp) end
                    Duel.MoveToField(c,tp,tp,LOCATION_PZONE,POS_FACEUP,true,REASON_COST)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    Duel.Draw(tp,1,REASON_EFFECT)
                end
            "#;
            let move_cost_prof =
                analyze_lua_script(move_cost_script, ai_meet, &global_libs).unwrap();
            assert!(
                move_cost_prof.cost_zones.contains(&CanonicalZone::Hand)
                    && move_cost_prof.cost_zones.contains(&CanonicalZone::OnField)
                    && move_cost_prof.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::Deck])
                    && move_cost_prof.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Hand])
                    && move_cost_prof
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "Duel.MoveToField(c, ..., LOCATION_PZONE, ..., REASON_COST) in SetCost must classify MoveToPZone as self_cost_actions without leaking into resolution: {:?}",
                move_cost_prof
            );

            //     - Defect 2: Parameter `c` shadowing, self-added group tracking, SpecialSummon(c), and Duel.Overlay(_, c)
            for non_self_helper_c_id in [
                4160316u32, // Centur-Ion Bonds (function s.move_to_stzone(c, hc, tp))
                8653757,    // Photon Timestop (function(c) Duel.MoveToField(c, ...) end)
            ] {
                let card = index.get_card(non_self_helper_c_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))
                        && (non_self_helper_c_id != 4160316
                            || lua_prof
                                .resolution_to_zones
                                .contains(&CanonicalZone::OnField))
                        && (non_self_helper_c_id != 8653757
                            || !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)),
                    "c{non_self_helper_c_id} ({}) shadowed formal parameter `c` must not fabricate self MoveToField or (OnField, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }
            for hand_and_gy_sp_id in [
                4145915u32, // Gimmick Puppet Fiendish Knight
                13021682,   // Starjunk Synchron
            ] {
                let card = index.get_card(hand_and_gy_sp_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::Hand)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                    "c{hand_and_gy_sp_id} ({}) self SpecialSummon(c) alongside GY target revival must emit both (Hand, OnField) and (GY, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }
            let amalthe = index.get_card(28877382).expect("DoomZ V Five - Amalthe");
            let am_lua = official_lua_profile(amalthe);
            assert!(
                am_lua
                    .directed_edges
                    .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial))
                    && am_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !am_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::XyzMaterial)),
                "c28877382 DoomZ V Five - Amalthe Duel.Overlay(sc, c+c:GetEquipGroup()) must emit (OnField, XyzMaterial) without fabricating (ExtraDeck, XyzMaterial): {:?}",
                am_lua
            );
            let magnifica = index.get_card(59242457).expect("Exosisters Magnifica");
            let mag_lua = official_lua_profile(magnifica);
            assert!(
                mag_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && mag_lua
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && !mag_lua.all_zones.contains(&CanonicalZone::Deck)
                    && mag_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial))
                    && mag_lua.resolution_to_zones.iter().all(|&tz| {
                        mag_lua.directed_edges.iter().any(|&(_, dst)| dst == tz)
                    }),
                "c59242457 Exosisters Magnifica Group.FromCards(c) + Duel.Overlay(tc, mg) must emit ExtraDeck and (OnField, XyzMaterial) without Deck or orphaned resolution_to_zones: {:?}",
                mag_lua
            );

            //     - Defect 3: Trap Monster self-summons, fb_src_zones allow_self_edge (Enneapolis), and ReturnToField (Banished -> OnField)
            for onfield_self_loop_id in [
                24440742u32, // Silhouhatte Trick
                10632284,    // Mimesis Elephant
                4904633,     // Shaddoll Core
                8522996,     // The First Monarch
                44822037,    // Angel Statue - Azurune
                46984349,    // Dwimmered Glimmer
                17621695,    // Enneapolis (LOCATION_MZONE -> LOCATION_PZONE)
            ] {
                let card = index.get_card(onfield_self_loop_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))
                        && lua_prof.resolution_to_zones.iter().all(|&tz| {
                            lua_prof.directed_edges.iter().any(|&(_, dst)| dst == tz)
                        })
                        && (onfield_self_loop_id != 44822037
                            || !lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)),
                    "c{onfield_self_loop_id} ({}) must emit (OnField, OnField) without leaving OnField orphaned in resolution_to_zones: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for return_to_field_id in [
                93717133u32, // Galaxy-Eyes Photon Dragon
                56889,       // Cross-Dimensional Duel
                15286412,    // Nordic Relic Gungnir
                43839002,    // Cynet Backdoor
                56460688,    // Different Dimension Gate
                57355219,    // Paradox Fusion
                87902575,    // Future Visions
                99092624,    // Blooming of the Darkest Rose
            ] {
                let card = index.get_card(return_to_field_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::Banished)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                        && (return_to_field_id != 93717133
                            || lua_prof
                                .target_controllers
                                .contains(&SimpleController::OpponentControl))
                        && (return_to_field_id != 87902575
                            || (!lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && !lua_prof.resolution_to_zones.contains(&CanonicalZone::GY))),
                    "c{return_to_field_id} ({}) Duel.ReturnToField on temporarily banished card must emit (Banished, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 4: REASON_COST inside SetOperation (op_fn) of activated effects must be resolution, not cost
            for (op_reason_cost_id, expected_edge, forbidden_edge) in [
                (
                    18300894u32, // Silk Bomb Moth
                    (CanonicalZone::GY, CanonicalZone::Deck),
                    Some((CanonicalZone::Hand, CanonicalZone::Deck)),
                ),
                (
                    41113025, // Diskblade Rider
                    (CanonicalZone::GY, CanonicalZone::Banished),
                    Some((CanonicalZone::OnField, CanonicalZone::Banished)),
                ),
                (
                    32335697, // Haunted Zombies
                    (CanonicalZone::GY, CanonicalZone::Banished),
                    None, // e2 legitimately hasLEAVE_FIELD_REDIRECT -> Banished
                ),
                (
                    15462014, // Hollow Giants
                    (CanonicalZone::OnField, CanonicalZone::GY),
                    None,
                ),
            ] {
                let card = index.get_card(op_reason_cost_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones.is_empty()
                        && lua_prof.directed_edges.contains(&expected_edge)
                        && forbidden_edge.is_none_or(|bad| !lua_prof.directed_edges.contains(&bad)),
                    "c{op_reason_cost_id} ({}) REASON_COST inside SetOperation of activated effect must not fabricate cost_zones or bogus edge: {:?}",
                    card.name,
                    lua_prof
                );
                if op_reason_cost_id == 15462014 {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                            && !lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck),
                        "c15462014 Hollow Giants IsSummonLocation(LOCATION_EXTRA) precondition must not leak ExtraDeck: {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 5: No con_sum controller leak in SetTargetCard, chkc_returns_false without EFFECT_FLAG_CARD_TARGET, and non-movement op_sel_slice exclusion
            for set_tg_either_id in [
                298846u32, // Trickstar Colchica
                12954226,  // Circle of the Fairies
            ] {
                let card = index.get_card(set_tg_either_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                        && lua_prof.target_controllers == BTreeSet::from([SimpleController::Either]),
                    "c{set_tg_either_id} ({}) SetTargetCard without tg_fn controller restriction must resolve target_controllers={{Either}} without leaking con_fn checks: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for no_flag_chkc_false_id in [
                29981935u32, // Bujin Torifune
                32120116,    // Enma's Judgment
                46037213,    // Guardian Tryce
            ] {
                let card = index
                    .get_card(no_flag_chkc_false_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_zones.is_empty() && lua_prof.target_controllers.is_empty(),
                    "c{no_flag_chkc_false_id} ({}) without EFFECT_FLAG_CARD_TARGET + `if chkc then return false end` must not fabricate target_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if no_flag_chkc_false_id == 32120116 {
                    assert!(
                        !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c32120116 Enma's Judgment paired GY -> Banished must not fabricate (OnField, Banished): {:?}",
                        lua_prof
                    );
                }
            }
            let chkc_false_script = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_CONTROL)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetCode(EVENT_SUMMON_SUCCESS)
                    e1:SetTarget(s.target)
                    e1:SetOperation(s.activate)
                    c:RegisterEffect(e1)
                end
                function s.target(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    if chkc then return false end
                    if chk==0 then return eg:GetFirst():IsCanBeEffectTarget(e) end
                    Duel.SetTargetCard(eg)
                end
                function s.activate(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.GetControl(tc,tp) end
                end
            "#;
            let chkc_false_prof =
                analyze_lua_script(chkc_false_script, ai_meet, &global_libs).unwrap();
            assert!(
                chkc_false_prof.target_zones.is_empty()
                    && chkc_false_prof.target_controllers.is_empty(),
                "SetTargetCard + IsCanBeEffectTarget without EFFECT_FLAG_CARD_TARGET must not infer has_card_target when `if chkc then return false end` is present: {:?}",
                chkc_false_prof
            );
            let pluto = index.get_card(24413299).expect("The Suppression Pluto");
            let pluto_lua = official_lua_profile(pluto);
            assert!(
                pluto_lua.all_zones.contains(&CanonicalZone::Hand)
                    && !pluto_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::Hand)
                    && !pluto_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && !pluto_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "c24413299 The Suppression Pluto GetFieldGroup(LOCATION_HAND) + ConfirmCards + ShuffleHand must not cross-pair Hand into movement edges: {:?}",
                pluto_lua
            );
            let ennea_reset = index.get_card(19504025).expect("Enneacraft Reset");
            let er_lua = official_lua_profile(ennea_reset);
            assert!(
                er_lua.all_zones.contains(&CanonicalZone::OnField)
                    && er_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                    && er_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && !er_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                "c19504025 Enneacraft Reset SelectMatchingCard(Card.IsNegatable) + NegateEffects must not cross-pair into (OnField, OnField): {:?}",
                er_lua
            );

            // 44. Round 9 Critic Audit Fixes:
            //     - Defect 1: Optional resolution-time negations (SelectEffectYesNo), CHAININFO_TARGET_CARDS filter isolation, and Strike Slash GetAttacker SelfControl
            for (no_neg_aura_id, has_inline_tg_self_tribute_cost) in [
                (368382u32, false), // Dinomist Brachion
                (11067666, false),  // White Wing Magician
                (84693918, true),   // Solfachord Solfegia
            ] {
                let card = index.get_card(no_neg_aura_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                    "c{no_neg_aura_id} ({}) optional EVENT_CHAIN_SOLVING negation must not fabricate OnField in aura_scope_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if has_inline_tg_self_tribute_cost {
                    assert!(
                        lua_prof.cost_zones
                            == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c{no_neg_aura_id} ({}) Cost.SelfTribute(..., 1) executed inside SetTarget without SetCost must populate cost_zones={{GY, OnField}}: {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }
            let sacred_beasts = index
                .get_card(53701259)
                .expect("Awakening of the Sacred Beasts");
            let sb_lua = official_lua_profile(sacred_beasts);
            assert!(
                sb_lua.aura_scope_zones.contains(&CanonicalZone::OnField),
                "c53701259 Awakening of the Sacred Beasts CHAININFO_TRIGGERING_LOCATION == LOCATION_MZONE must preserve OnField in aura_scope_zones: {:?}",
                sb_lua
            );
            let strike_slash = index.get_card(30643162).expect("Strike Slash");
            let ss_lua = official_lua_profile(strike_slash);
            assert!(
                ss_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && ss_lua.target_controllers == BTreeSet::from([SimpleController::SelfControl]),
                "c30643162 Strike Slash GetAttacker() + tg:IsControler(tp) + SetTargetCard(tg) must resolve to SelfControl: {:?}",
                ss_lua
            );
            let precon_isolation_script = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DRAW)
                    e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                    e1:SetCode(EVENT_TO_GRAVE)
                    e1:SetCondition(s.con)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                    local e2=Effect.CreateEffect(c)
                    e2:SetCategory(CATEGORY_REMOVE)
                    e2:SetType(EFFECT_TYPE_ACTIVATE)
                    e2:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e2:SetCode(EVENT_ATTACK_ANNOUNCE)
                    e2:SetCondition(s.atkcon)
                    e2:SetTarget(s.atktg)
                    e2:SetOperation(s.atkop)
                    c:RegisterEffect(e2)
                    local e3=Effect.CreateEffect(c)
                    e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
                    e3:SetCode(EVENT_CHAIN_SOLVING)
                    e3:SetRange(LOCATION_SZONE)
                    e3:SetCondition(s.discon)
                    e3:SetOperation(s.disop)
                    c:RegisterEffect(e3)
                end
                function s.cfilter(c,tp)
                    return c:IsLocation(LOCATION_MZONE) and c:IsControler(tp)
                end
                function s.con(e,tp,eg,ep,ev,re,r,rp)
                    return Duel.IsExistingMatchingCard(s.cfilter,tp,LOCATION_MZONE,0,1,nil,tp)
                        and Duel.IsExistingMatchingCard(Card.IsOnField,tp,LOCATION_ONFIELD,0,1,nil)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk)
                    if chk==0 then return Duel.IsPlayerCanDraw(tp,1) end
                    Duel.SetOperationInfo(0,CATEGORY_DRAW,nil,0,tp,1)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    Duel.Draw(tp,1,REASON_EFFECT)
                end
                function s.atkcon(e,tp,eg,ep,ev,re,r,rp)
                    return Duel.IsExistingMatchingCard(s.cfilter,tp,LOCATION_MZONE,0,1,nil,tp)
                end
                function s.atktg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local tg=Duel.GetAttacker()
                    if chkc then return chkc==tg end
                    if chk==0 then return tg:IsOnField() and tg:IsCanBeEffectTarget(e) end
                    Duel.SetTargetCard(tg)
                end
                function s.atkop(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc:IsRelateToEffect(e) then Duel.Remove(tc,POS_FACEUP,REASON_EFFECT) end
                end
                function s.discon(e,tp,eg,ep,ev,re,r,rp)
                    local g=Duel.GetChainInfo(ev,CHAININFO_TARGET_CARDS)
                    return g and g:IsExists(s.cfilter,1,nil,tp)
                end
                function s.disop(e,tp,eg,ep,ev,re,r,rp)
                    Duel.NegateEffect(ev)
                end
            "#;
            let precon_prof =
                analyze_lua_script(precon_isolation_script, ai_meet, &global_libs).unwrap();
            assert!(
                precon_prof.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                    && precon_prof.aura_scope_zones.is_empty()
                    && precon_prof.target_controllers == BTreeSet::from([SimpleController::Either]),
                "Shadowed filter parameter `c`, Card.IsOnField filter arg, CHAININFO_TARGET_CARDS filter, and unrelated con_fn precondition must not leak into self_activate_ranges, aura_scope_zones, or narrow unoriented battle SetTargetCard away from Either: {:?}",
                precon_prof
            );

            //     - Defect 2: CATEGORY_LEAVE_GRAVE on multi-zone GY | Banished effects (Pendulumucho, Ixeep; Multi-Universe checked above)
            for (leave_gy_multi_id, expected_dst) in [
                (18210764u32, CanonicalZone::ExtraDeck), // Pendulumucho
                (3137279, CanonicalZone::OnField),       // Ixeep, Omen of the Ghoti
            ] {
                let card = index.get_card(leave_gy_multi_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::GY)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::Banished)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, expected_dst))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, expected_dst)),
                    "c{leave_gy_multi_id} ({}) conditional CATEGORY_LEAVE_GRAVE must preserve both GY -> {expected_dst:?} and Banished -> {expected_dst:?}: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 3: Non-token field placement alongside CATEGORY_TOKEN (Rite of Aramesir, Witness of the Ancient)
            let rite = index.get_card(3285551).expect("Rite of Aramesir");
            let rite_lua = official_lua_profile(rite);
            assert!(
                rite_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::Deck)
                    && rite_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c3285551 Rite of Aramesir MoveToField(..., LOCATION_SZONE) alongside CATEGORY_TOKEN must emit Deck -> OnField: {:?}",
                rite_lua
            );
            let witness = index.get_card(54577949).expect("Witness of the Ancient");
            let wit_lua = official_lua_profile(witness);
            assert!(
                wit_lua
                    .directed_edges
                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && wit_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                "c54577949 Witness of the Ancient MoveToField from LOCATION_EXTRA|LOCATION_GRAVE alongside CATEGORY_TOKEN must emit ExtraDeck -> OnField and GY -> OnField: {:?}",
                wit_lua
            );

            //     - Defect 4: Function-local LOCATION_* bitmask variables in walk_block
            let dw_puppetry = index.get_card(30284022).expect("Dark World Puppetry");
            let dwp_lua = official_lua_profile(dw_puppetry);
            assert!(
                dwp_lua.target_zones == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                    && dwp_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && dwp_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && !dwp_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                "c30284022 Dark World Puppetry local loc=LOCATION_GRAVE|LOCATION_MZONE must pair GY -> Banished without fabricating Hand -> Banished: {:?}",
                dwp_lua
            );
            for local_loc_ex_gy_id in [
                3828844u32, // Rikka Queen Strenna
                4688231,    // Metalfoes Mithrilium
            ] {
                let card = index.get_card(local_loc_ex_gy_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                    "c{local_loc_ex_gy_id} ({}) local loc=LOCATION_EXTRA; if GetLocationCount>0 then loc=loc|LOCATION_GRAVE must emit both ExtraDeck -> OnField and GY -> OnField: {:?}",
                    card.name,
                    lua_prof
                );
            }
            let samsara = index.get_card(14391625).expect("Visas Samsara");
            let sam_lua = official_lua_profile(samsara);
            assert!(
                sam_lua.target_zones
                    == BTreeSet::from([
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                        CanonicalZone::OnField
                    ])
                    && sam_lua.target_controllers == BTreeSet::from([SimpleController::SelfControl]),
                "c14391625 Visas Samsara local loc=LOCATION_MZONE|LOCATION_REMOVED|LOCATION_GRAVE must populate target_zones: {:?}",
                sam_lua
            );
            let gate_guardians = index.get_card(8505920).expect("Gate Guardians Combined");
            let gg_lua = official_lua_profile(gate_guardians);
            assert!(
                gg_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                    && gg_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && gg_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c8505920 Gate Guardians Combined ContactProc local loc=LOCATION_HAND|LOCATION_ONFIELD|LOCATION_GRAVE (ignoring CARD_SPIRIT_ELIMINATION narrowing) must emit Hand/OnField/GY -> Banished: {:?}",
                gg_lua
            );
            let veda = index.get_card(40785230).expect("Veda Kalarcanum");
            let veda_lua = official_lua_profile(veda);
            assert!(
                veda_lua.cost_zones.contains(&CanonicalZone::Hand)
                    && veda_lua.cost_zones.contains(&CanonicalZone::OnField)
                    && veda_lua.cost_zones.contains(&CanonicalZone::GY)
                    && veda_lua.cost_zones.contains(&CanonicalZone::Banished),
                "c40785230 Veda Kalarcanum local loc=LOCATION_HAND|LOCATION_ONFIELD|LOCATION_GRAVE must populate Hand, OnField, GY, and Banished in cost_zones: {:?}",
                veda_lua
            );
            let tao_tao = index.get_card(45016904).expect("Tao Tao the Chanter");
            let tt_lua = official_lua_profile(tao_tao);
            assert!(
                tt_lua
                    .directed_edges
                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && tt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && tt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                    && tt_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                "c45016904 Tao Tao the Chanter ternary local extra_locations must emit Hand/GY/Deck/ExtraDeck -> OnField: {:?}",
                tt_lua
            );

            //     - Defect 5: EVENT_CHAINING Destroy(eg)/Remove(eg) + GetDecktopGroup + variable-bound movement pairing (Sheou & Clock Lizard checked above)
            let starlight = index.get_card(58120309).expect("Starlight Road");
            let sl_lua = official_lua_profile(starlight);
            assert_eq!(
                sl_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::OnField, CanonicalZone::GY),
                    (CanonicalZone::ExtraDeck, CanonicalZone::OnField),
                ]),
                "c58120309 Starlight Road must emit (OnField, GY) and (ExtraDeck, OnField) without ExtraDeck -> GY"
            );
            let solemn_acc = index.get_card(78114463).expect("Solemn Accusation");
            let sa_lua = official_lua_profile(solemn_acc);
            assert_eq!(
                sa_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::OnField, CanonicalZone::GY),
                    (CanonicalZone::OnField, CanonicalZone::Banished),
                    (CanonicalZone::Hand, CanonicalZone::Banished),
                    (CanonicalZone::Deck, CanonicalZone::Banished),
                ]),
                "c78114463 Solemn Accusation must emit OnField -> GY/Banished and Hand/Deck -> Banished without Hand/Deck -> GY"
            );
            let dark_brigade = index.get_card(24037702).expect("March of the Dark Brigade");
            let db_lua = official_lua_profile(dark_brigade);
            assert_eq!(
                db_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::GY, CanonicalZone::Hand),
                    (CanonicalZone::Deck, CanonicalZone::Banished),
                ]),
                "c24037702 March of the Dark Brigade Duel.GetDecktopGroup must pair Deck -> Banished and GY -> Hand without cross-product"
            );
            let duel_tower = index.get_card(43940008).expect("Duel Tower");
            let dt_lua = official_lua_profile(duel_tower);
            assert_eq!(
                dt_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Deck, CanonicalZone::Banished),
                    (CanonicalZone::Hand, CanonicalZone::OnField),
                    (CanonicalZone::OnField, CanonicalZone::GY),
                ]),
                "c43940008 Duel Tower variable-bound Remove(g) + SpecialSummonStep(sc) must not cross-pair Deck -> OnField or Hand -> Banished"
            );
            let two_for_one = index.get_card(89928517).expect("Two-for-One Team");
            let tfo_lua = official_lua_profile(two_for_one);
            assert_eq!(
                tfo_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Hand, CanonicalZone::OnField),
                    (CanonicalZone::Deck, CanonicalZone::Hand),
                    (CanonicalZone::Deck, CanonicalZone::GY),
                ]),
                "c89928517 Two-for-One Team variable-bound SpecialSummonStep + SendtoGrave must not cross-pair Hand -> GY or Deck -> OnField"
            );

            //     - Defect 6: ft > 0 single-target collapse (Artifact Ignition), SetTargetCard + c:GetControler() filter isolation (Harmonic Oscillation), and block-scoped c_is_shadowed / self_group_vars
            let art_ign = index.get_card(29223325).expect("Artifact Ignition");
            let ai_lua = official_lua_profile(art_ign);
            assert!(
                ai_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && ai_lua.target_controllers == BTreeSet::from([SimpleController::Either]),
                "c29223325 Artifact Ignition ft>0 vs else (LOCATION_ONFIELD,0) zone-count fallback must collapse to Either: {:?}",
                ai_lua
            );
            let harm_osc = index.get_card(31531170).expect("Harmonic Oscillation");
            let ho_lua = official_lua_profile(harm_osc);
            assert!(
                ho_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && ho_lua.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl])
                    && ho_lua.resolution_from_zones == BTreeSet::from([CanonicalZone::ExtraDeck])
                    && ho_lua.resolution_to_zones == BTreeSet::from([CanonicalZone::OnField])
                    && ho_lua.directed_edges
                        == BTreeSet::from([(CanonicalZone::ExtraDeck, CanonicalZone::OnField)]),
                "c31531170 Harmonic Oscillation must resolve OpponentControl target and CreateHarmonicOscillationEffect (ExtraDeck, OnField): {:?}",
                ho_lua
            );
            let branch_scope_script = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_TOHAND+CATEGORY_REMOVE)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_GRAVE)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local c=e:GetHandler()
                    if Duel.SelectYesNo(tp,94) then
                        local c=Duel.SelectMatchingCard(tp,Card.IsAbleToRemove,tp,LOCATION_DECK,0,1,1,nil):GetFirst()
                        local sg=Group.FromCards(e:GetHandler())
                        if c then Duel.Remove(c,POS_FACEUP,REASON_EFFECT) end
                    else
                        local sg=Duel.SelectMatchingCard(tp,Card.IsAbleToRemove,tp,LOCATION_EXTRA,0,1,1,nil)
                        Duel.Remove(sg,POS_FACEUP,REASON_EFFECT)
                    end
                    Duel.SendtoHand(c,nil,REASON_EFFECT)
                end
            "#;
            let branch_prof =
                analyze_lua_script(branch_scope_script, ai_meet, &global_libs).unwrap();
            assert_eq!(
                branch_prof.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Deck, CanonicalZone::Banished),
                    (CanonicalZone::ExtraDeck, CanonicalZone::Banished),
                    (CanonicalZone::GY, CanonicalZone::Hand),
                ]),
                "Branch-local `local c=...` and `local sg=Group.FromCards(e:GetHandler())` must be restored on block exit without leaking into sibling branches or subsequent statements: {:?}",
                branch_prof
            );

            //     - Defect 7: Exclude external override hook aux.WelcomeLabrynthTrapDestroyOperation (Welcome Labrynth)
            let welcome_lab = index.get_card(5380979).expect("Welcome Labrynth");
            let wl_lua = official_lua_profile(welcome_lab);
            assert!(
                !wl_lua.resolution_to_zones.contains(&CanonicalZone::GY)
                    && wl_lua.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Deck, CanonicalZone::OnField),
                            (CanonicalZone::GY, CanonicalZone::OnField),
                        ]),
                "c5380979 Welcome Labrynth must exclude aux.WelcomeLabrynthTrapDestroyOperation and not fabricate GY in resolution_to_zones or (OnField, GY): {:?}",
                wl_lua
            );

            // 45. Round 10 Critic Audit Fixes:
            //     - Defect 1: Duel.GetDecktopGroup & Duel.GetFieldCard non-movement / board-presence checks do not cross-pair into resolution_from_zones or directed_edges
            for (spyral_id, bad_dst) in [
                (20584712u32, CanonicalZone::GY),   // SPYRAL Tough
                (41091257, CanonicalZone::OnField), // SPYRAL Super Agent
                (88124568, CanonicalZone::OnField), // SPYRAL Double Agent
            ] {
                let card = index.get_card(spyral_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, bad_dst)),
                    "c{spyral_id} ({}) reveal-only Duel.GetDecktopGroup must not fabricate Deck in resolution_from_zones or (Deck, {bad_dst:?}): {:?}",
                    card.name,
                    lua_prof
                );
            }
            for (field_card_precon_id, bad_dst) in [
                (30453613u32, CanonicalZone::Hand),  // Awakening of Veidos
                (59581480, CanonicalZone::Banished), // Elfnote Tinia
                (61245403, CanonicalZone::Hand),     // Cattycorn
            ] {
                let card = index.get_card(field_card_precon_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, bad_dst))
                        && (field_card_precon_id != 61245403
                            || !lua_prof.all_zones.contains(&CanonicalZone::OnField)),
                    "c{field_card_precon_id} ({}) Duel.GetFieldCard precondition/swap must not fabricate OnField in resolution_from_zones or (OnField, {bad_dst:?}): {:?}",
                    card.name,
                    lua_prof
                );
            }
            let ghostrick_ren = index.get_card(61818176).expect("Ghostrick Renovation");
            let gr_lua = official_lua_profile(ghostrick_ren);
            assert!(
                gr_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && gr_lua.target_controllers == BTreeSet::from([SimpleController::SelfControl])
                    && gr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                "c61818176 Ghostrick Renovation Duel.GetFieldCard + SetTargetCard(tc) must preserve OnField target and OnField -> Hand: {:?}",
                gr_lua
            );

            //     - Defect 2: Pendulum.GrantAdditionalPendulumSummon / CreateAdditionalPendulumSummonEffect pair directly to OnField without cross-pairing Destroy
            let zeus_rag = index
                .get_card(30998403)
                .expect("D/D/D Sky King Zeus Ragnarok");
            let zr_lua = official_lua_profile(zeus_rag);
            assert!(
                zr_lua.all_zones.contains(&CanonicalZone::Hand)
                    && zr_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && zr_lua.resolution_from_zones.contains(&CanonicalZone::Hand)
                    && zr_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && zr_lua.resolution_to_zones.contains(&CanonicalZone::OnField)
                    && zr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && zr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !zr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && !zr_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                "c30998403 D/D/D Sky King Zeus Ragnarok Pendulum.GrantAdditionalPendulumSummon must pair (Hand, OnField) and (ExtraDeck, OnField) without leaking (Hand/ExtraDeck, GY): {:?}",
                zr_lua
            );
            let solfa_hap = index.get_card(93481594).expect("Solfachord Happiness");
            let sh_lua = official_lua_profile(solfa_hap);
            assert!(
                sh_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && sh_lua.resolution_from_zones.contains(&CanonicalZone::Hand)
                    && sh_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && sh_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && sh_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !sh_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                "c93481594 Solfachord Happiness Pendulum.GrantAdditionalPendulumSummon must emit (Hand, OnField) and (ExtraDeck, OnField): {:?}",
                sh_lua
            );

            //     - Defect 3: eval_loc_expr strips external override in negated ternary `not Duel.IsPlayerAffectedByEffect(...) and NORMAL_LOC or OVERRIDE_LOC`
            let trickstar_diff = index.get_card(63181559).expect("Trickstar Diffusion");
            let td_lua = official_lua_profile(trickstar_diff);
            assert!(
                !td_lua
                    .resolution_from_zones
                    .contains(&CanonicalZone::OnField)
                    && !td_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && td_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c63181559 Trickstar Diffusion negated CARD_SPIRIT_ELIMINATION ternary must evaluate to LOCATION_GRAVE without leaking OnField -> Banished: {:?}",
                td_lua
            );

            //     - Defect 4: Split-controller SelectUnselectGroup + SetTargetCard, single-target GetLocationCount collapse, and SetTargetCard op_infos fallback
            for split_ctrl_id in [
                45488703u32, // NT8000 - SIRIUS
                14529511,    // Mementomictlan Tecuhtlica - Creation King
                90091224,    // Dark Rebellion Xyz Dragon of the Four Heavenly Dragons
                91703676,    // Fire King Sky Burn
                3434362,     // Rustin Mammoth
                7436169,     // Trivikarma
                10065487,    // Branded Loss
                19739265,    // Sol and Luna
                54261514,    // Final Bringer of the End Times
            ] {
                let card = index.get_card(split_ctrl_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.target_controllers
                        == BTreeSet::from([
                            SimpleController::SelfControl,
                            SimpleController::OpponentControl,
                        ]),
                    "c{split_ctrl_id} ({}) split-controller SelectUnselectGroup + SetTargetCard must emit {{SelfControl, OpponentControl}} without Either: {:?}",
                    card.name,
                    lua_prof.target_controllers
                );
                if split_ctrl_id == 3434362 {
                    assert!(
                        !lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                        "c3434362 Rustin Mammoth must not fabricate Hand in cost_zones or (Hand, Banished): {:?}",
                        lua_prof
                    );
                }
                if split_ctrl_id == 10065487 {
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::Deck)
                            && lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                            && lua_prof
                                .resolution_to_zones
                                .contains(&CanonicalZone::ExtraDeck)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                        "c10065487 Branded Loss disjunctive TYPE_FUSION or IsSummonLocation(LOCATION_EXTRA) filter must emit both Deck and ExtraDeck on SendtoDeck: {:?}",
                        lua_prof
                    );
                }
            }
            let rum_admiration = index
                .get_card(96142517)
                .expect("Rank-Up-Magic Admiration of the Thousands");
            let ruma_lua = official_lua_profile(rum_admiration);
            assert_eq!(
                ruma_lua.target_controllers,
                BTreeSet::from([
                    SimpleController::SelfControl,
                    SimpleController::OpponentControl,
                    SimpleController::Either,
                ]),
                "c96142517 Rank-Up-Magic Admiration of the Thousands independent optional SetTargetCard must preserve Either alongside SelfControl and OpponentControl"
            );
            let kaiju_files = index.get_card(11163040).expect("The Kaiju Files");
            let kf_lua = official_lua_profile(kaiju_files);
            assert!(
                kf_lua.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && kf_lua.target_controllers == BTreeSet::from([SimpleController::Either]),
                "c11163040 The Kaiju Files GetLocationCount-guarded IsExistingTarget + single SelectTarget(M, M) must collapse to Either: {:?}",
                kf_lua
            );
            let spell_chronicle = index.get_card(74402414).expect("Spell Chronicle");
            let spc_lua = official_lua_profile(spell_chronicle);
            assert!(
                spc_lua.target_zones == BTreeSet::from([CanonicalZone::Banished])
                    && spc_lua.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                "c74402414 Spell Chronicle SetTargetCard(g) on GetLabelObject() with SetOperationInfo(..., tp, LOCATION_REMOVED) must resolve target_zones={{Banished}} and target_controllers={{SelfControl}}: {:?}",
                spc_lua
            );

            //     - Defect 5: aux.DelayedOperation on non-field target without parent movement inherits target zone instead of defaulting to OnField
            let legend_tickets = index.get_card(54120521).expect("The Legend of Tickets");
            let lt_lua = official_lua_profile(legend_tickets);
            assert!(
                !lt_lua.all_zones.contains(&CanonicalZone::OnField)
                    && !lt_lua
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && lt_lua.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Deck, CanonicalZone::Hand),
                            (CanonicalZone::GY, CanonicalZone::Deck),
                        ]),
                "c54120521 The Legend of Tickets DelayedOperation on GY target must emit only (GY, Deck) and (Deck, Hand) without fabricating OnField: {:?}",
                lt_lua
            );

            // 46. Adversarial Critic Round Fixes:
            //     - Defect 1: IsSummonLocation / IsCardSummonLocation / GetSummonLocation must not leak historical origin zones
            let assert_directed_edge_sources_grounded =
                |cid: u32, name: &str, prof: &CardZoneProfile| {
                    for &(fz, tz) in &prof.directed_edges {
                        assert!(
                            prof.all_zones.contains(&fz) && prof.all_zones.contains(&tz),
                            "c{cid} ({name}) directed edge ({fz:?}, {tz:?}) must be grounded in all_zones: {prof:?}"
                        );
                        assert!(
                            prof.resolution_from_zones.contains(&fz)
                                || prof.cost_zones.contains(&fz)
                                || prof.aura_scope_zones.contains(&fz),
                            "c{cid} ({name}) directed edge ({fz:?}, {tz:?}) must have {fz:?} in resolution_from_zones, cost_zones, or aura_scope_zones: {prof:?}"
                        );
                    }
                };

            for (summon_loc_id, forbid_extra_in_all, forbid_deck_in_all) in [
                (89463537u32, true, true), // Nekroz of Unicore
                (88724332, true, true),    // Night Dragolich
                (50604072, true, false),   // Crimson Blader/Assault Mode
                (53087962, false, false), // Ursarctic Septentrion (has SPSUMMON_PROC on Extra + search from Deck)
                (78917791, true, true),   // Shaman of the Tenyi
                (73082255, true, false), // The Zombie Vampire (EFFECT_XYZ_LEVEL on Extra must not leak ExtraDeck + mill from Deck)
                (21293424, true, false), // Gunkan Suship Shirauo-class Carrier
                (34379489, false, true), // Performapal Bubblebowwow (has IsPreviousLocation(LOCATION_EXTRA) on e3)
                (88851326, true, false), // Legacy of the Duelist
                (19491080, false, false), // Clown Crew Cappello
                (57847269, false, false), // Clown Crew Matinee Operatics
                (70058649, false, false), // Clown Crew Soiree Operations
                (83232904, false, false), // Clown Crew Malabarisme
                (68295149, true, true),  // Linkmail Archfiend
            ] {
                let card = index.get_card(summon_loc_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(summon_loc_id, &card.name, &lua_prof);
                assert!(
                    !lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::Deck)
                        && !lua_prof.aura_scope_zones.contains(&CanonicalZone::GY),
                    "c{summon_loc_id} ({}) IsSummonLocation check must not leak historical origin zone into aura_scope_zones: {:?}",
                    card.name,
                    lua_prof.aura_scope_zones
                );
                if forbid_extra_in_all {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                        "c{summon_loc_id} ({}) IsSummonLocation(LOCATION_EXTRA) must not leak ExtraDeck into all_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                }
                if forbid_deck_in_all {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::Deck),
                        "c{summon_loc_id} ({}) IsSummonLocation(LOCATION_DECK) must not leak Deck into all_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                }
                if summon_loc_id == 73082255 {
                    assert_eq!(
                        lua_prof.directed_edges,
                        BTreeSet::from([
                            (CanonicalZone::XyzMaterial, CanonicalZone::GY),
                            (CanonicalZone::Deck, CanonicalZone::GY),
                            (CanonicalZone::GY, CanonicalZone::OnField),
                        ]),
                        "c73082255 The Zombie Vampire CATEGORY_TOGRAVE+CATEGORY_DECKDES must not fabricate (OnField, GY): {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 2: Single-argument Auxiliary.addLizardCheck(c) is an internal Clock Lizard engine marker and must not stamp OnField/ExtraDeck
            for (fossil_id, forbid_onfield) in [
                (10040267u32, true), // Fossil Machine Skull Buggy
                (12015000, true),    // Fossil Dragon Skullgar
                (21225115, false), // Fossil Dragon Skullgios (single-trigger battler ATK/DEF swap on GetBattleTarget)
                (57157964, false), // Fossil Machine Skull Convoy (has MZONE continuous ATK debuff)
                (59531356, false), // Fossil Warrior Skull Knight (destroys monster on field)
                (83656563, false), // Fossil Machine Skull Wagon (destroys Spell/Trap on field)
                (86520461, false), // Fossil Warrior Skull Bone (has LOCATION_MZONE extra attack effect)
                (96897184, false), // Fossil Warrior Skull King (revives from GY to field)
            ] {
                let card = index.get_card(fossil_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(fossil_id, &card.name, &lua_prof);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                    "c{fossil_id} ({}) Auxiliary.addLizardCheck(c) must not fabricate ExtraDeck in all_zones: {:?}",
                    card.name,
                    lua_prof
                );
                if forbid_onfield {
                    assert!(
                        !lua_prof.all_zones.contains(&CanonicalZone::OnField),
                        "c{fossil_id} ({}) Auxiliary.addLizardCheck(c) must not fabricate OnField in all_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                }
                if fossil_id == 21225115 {
                    assert!(
                        lua_prof.all_zones == BTreeSet::from([CanonicalZone::OnField])
                            && lua_prof.aura_scope_zones.is_empty(),
                        "c21225115 Fossil Dragon Skullgios single-trigger battler ATK/DEF swap must record OnField in all_zones without aura_scope_zones: {:?}",
                        lua_prof
                    );
                }
            }

            //     - Defect 3: Delayed temporary-banish return from LOCATION_EXTRA via SendtoDeck(..., REASON_RETURN) routes Banished -> ExtraDeck
            let alba_los = index.get_card(69120785).expect("The Bystial Alba Los");
            let al_lua = official_lua_profile(alba_los);
            assert_directed_edge_sources_grounded(69120785, &alba_los.name, &al_lua);
            assert!(
                al_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && !al_lua.all_zones.contains(&CanonicalZone::Deck)
                    && al_lua
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Banished))
                    && al_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::ExtraDeck))
                    && !al_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Deck)),
                "c69120785 The Bystial Alba Los delayed Extra Deck banish return must emit (Banished, ExtraDeck) without Deck: {:?}",
                al_lua
            );

            //     - Defect 4: Extra Deck self-returns, no illegal (Hand|Deck, ExtraDeck) on SendtoDeck, and per-zone td_call_filters routing
            for self_extra_ret_id in [
                55990317u32, // Hugin the Runick Wings
                71628381,    // Multiple Piece Golem
                34206604,    // Magical Scientist (granted dynamic effect on Fusion monster)
            ] {
                let card = index.get_card(self_extra_ret_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(self_extra_ret_id, &card.name, &lua_prof);
                assert!(
                    lua_prof
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                        && !lua_prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Deck)),
                    "c{self_extra_ret_id} ({}) Extra Deck monster return must route OnField -> ExtraDeck without fabricating Deck: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for no_hand_to_extra_id in [
                51335426u32, // Link Bound
                23288411,    // Mementoal Tecuhtlica - Combined Creation
                61116514,    // Palm Ryzeal
                62076252,    // Test Bear
                91588074,    // Tierra, Source of Destruction
            ] {
                let card = index.get_card(no_hand_to_extra_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(no_hand_to_extra_id, &card.name, &lua_prof);
                assert!(
                    !lua_prof
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::ExtraDeck))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::ExtraDeck)),
                    "c{no_hand_to_extra_id} ({}) SendtoDeck must never fabricate (Hand, ExtraDeck) or (Deck, ExtraDeck): {:?}",
                    card.name,
                    lua_prof
                );
                if no_hand_to_extra_id == 51335426 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::Deck)),
                        "c51335426 Link Bound per-zone filter routing must pair (GY, ExtraDeck), (OnField, ExtraDeck), and (Hand, Deck) without (GY, Deck) or (OnField, Deck): {:?}",
                        lua_prof
                    );
                }
            }
            let ecclesia_dd = index
                .get_card(78397661)
                .expect("Ecclesia and the Dark Dragon");
            let edd_lua = official_lua_profile(ecclesia_dd);
            assert_directed_edge_sources_grounded(78397661, &ecclesia_dd.name, &edd_lua);
            assert!(
                edd_lua.target_controllers
                    == BTreeSet::from([SimpleController::SelfControl, SimpleController::Either])
                    && edd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                    && edd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::ExtraDeck))
                    && edd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && !edd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                    && !edd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Deck)),
                "c78397661 Ecclesia and the Dark Dragon must emit target_controllers {{SelfControl, Either}} and pair (GY, ExtraDeck), (Banished, ExtraDeck), and (OnField, Deck) without (GY, Deck) or (Banished, Deck): {:?}",
                edd_lua
            );

            //     - Defect 5: Extra Deck Pendulum Monsters with s.pendulum_level / c.pendulum_level emit ExtraDeck -> OnField
            for ed_pend_id in [
                3594985u32, // Majespecter Draco - Ryu
                30095833,   // Odd-Eyes Rebellion Xyz Dragon
                45627618,   // Odd-Eyes Rebellion Dragon
                67865534,   // Magician of Hope
                86238081,   // Odd-Eyes Raging Dragon
                39943352,   // Daidaratant the Ooze Giant
            ] {
                let card = index.get_card(ed_pend_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(ed_pend_id, &card.name, &lua_prof);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::OnField)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                    "c{ed_pend_id} ({}) Extra Deck Pendulum s.pendulum_level must emit ExtraDeck -> OnField: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 6: Shining Draw (c35906693) must ground (OnField, XyzMaterial) in resolution_from_zones despite equip-target stripping
            let shining_draw = index.get_card(35906693).expect("Shining Draw");
            let sd_lua = official_lua_profile(shining_draw);
            assert_directed_edge_sources_grounded(35906693, &shining_draw.name, &sd_lua);
            assert!(
                sd_lua.resolution_from_zones.contains(&CanonicalZone::OnField)
                    && sd_lua
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial)),
                "c35906693 Shining Draw must retain OnField in resolution_from_zones alongside (OnField, XyzMaterial): {:?}",
                sd_lua
            );

            //     - Defect 7: Single-trigger EVENT_DESTROYED self-revival with secondary Deck SSet (c342673 Dark Magician the Magician of Black Magic)
            let dm_black_magic = index
                .get_card(342673)
                .expect("Dark Magician the Magician of Black Magic");
            let dmbm_lua = official_lua_profile(dm_black_magic);
            assert_directed_edge_sources_grounded(342673, &dm_black_magic.name, &dmbm_lua);
            assert!(
                dmbm_lua.all_zones.contains(&CanonicalZone::GY)
                    && dmbm_lua.self_activate_ranges.contains(&CanonicalZone::GY)
                    && dmbm_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                    && dmbm_lua
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && dmbm_lua
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c342673 Dark Magician the Magician of Black Magic EVENT_DESTROYED self-revival + Deck SSet must record GY -> OnField and Deck -> OnField: {:?}",
                dmbm_lua
            );

            // 47. Round 11 Critic Audit Fixes:
            //     - Defect 1: Shadowed count/non-move GetMatchingGroup (c61976639, c9560338), read-only GetFirst/aux.Next stat loop (c70168345),
            //       and Vanquish Soul additive reveal-only hand groups (c66401502, c91073013)
            let secret_pw = index.get_card(61976639).expect("Secret Password");
            let spw_lua = official_lua_profile(secret_pw);
            assert!(
                !spw_lua.all_zones.contains(&CanonicalZone::OnField)
                    && spw_lua.resolution_from_zones == BTreeSet::from([CanonicalZone::Deck])
                    && spw_lua.directed_edges
                        == BTreeSet::from([(CanonicalZone::Deck, CanonicalZone::Hand)]),
                "c61976639 Secret Password shadowed count-only g on LOCATION_MZONE must not leak OnField: {:?}",
                spw_lua
            );
            for no_gy_pollute_id in [
                9560338u32, // Reaper of Prophecy (shadowed count-only g on LOCATION_GRAVE)
                70168345, // Dark Magic Twin Burst (read-only GetFirst + aux.Next(g) GetAttack loop)
            ] {
                let card = index.get_card(no_gy_pollute_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::GY),
                    "c{no_gy_pollute_id} ({}) precondition/stat-scaling GetMatchingGroup must not pollute all_zones with GY: {:?}",
                    card.name,
                    lua_prof
                );
            }
            for vs_reveal_id in [
                66401502u32, // Vanquish Soul Pantera
                91073013,    // Vanquish Soul Caesar Valius
            ] {
                let card = index.get_card(vs_reveal_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.cost_zones == BTreeSet::from([CanonicalZone::Hand])
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{vs_reveal_id} ({}) modal hand reveal cg1 + cg2 must record cost_zones={{Hand}} and (OnField, GY) without fabricating (Hand, GY): {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 2: Dynamic SetCategory TOEXTRA/TODECK symmetry (c30109445), IsAbleToDeck() or IsAbleToExtra() routing (c90583279),
            //       and self SendtoDeck not starving targeted GY -> ExtraDeck (c47897376)
            for td_extra_id in [
                30109445u32, // Clown Crew Dristy
                90583279,    // Yakusa, Lord of the Eight Thunders
                47897376,    // Adamancipator Crystal - Leonite
            ] {
                let card = index.get_card(td_extra_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(td_extra_id, &card.name, &lua_prof);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .iter()
                        .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                        && lua_prof
                            .resolution_to_zones
                            .iter()
                            .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                    "c{td_extra_id} ({}) must have zero orphaned resolution zones: {:?}",
                    card.name,
                    lua_prof
                );
                match td_extra_id {
                    30109445 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                        "c30109445 Clown Crew Dristy must emit (Hand, Deck), (GY, ExtraDeck), and (OnField, ExtraDeck): {:?}",
                        lua_prof
                    ),
                    90583279 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck)),
                        "c90583279 Yakusa must emit both (GY, Deck) and (GY, ExtraDeck): {:?}",
                        lua_prof
                    ),
                    47897376 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                        "c47897376 Adamancipator Crystal - Leonite must emit (GY, ExtraDeck), (OnField, ExtraDeck), and (GY, Deck): {:?}",
                        lua_prof
                    ),
                    _ => {}
                }
            }

            //     - Defect 3: Remaining EVENT_DESTROYED floodgate LOCATION_REMOVED targets (c47198668, c71782404)
            for no_floodgate_banish_id in [
                47198668u32, // D/D/D Doom King Armageddon
                71782404,    // Red-Eyes Burn
            ] {
                let card = index
                    .get_card(no_floodgate_banish_id)
                    .expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    !lua_prof.all_zones.contains(&CanonicalZone::Banished)
                        && !lua_prof.target_zones.contains(&CanonicalZone::Banished)
                        && lua_prof.target_zones.contains(&CanonicalZone::GY),
                    "c{no_floodgate_banish_id} ({}) post-destruction floodgate LOCATION_REMOVED must not leak Banished: {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 4: Single-trigger EVENT_RELEASE self-movements from GY / ExtraDeck
            for rel_revive_id in [
                13332685u32, // Ame no Habakiri no Mitsurugi
                19899073,    // Ame no Murakumo no Mitsurugi
                55397172,    // Futsu no Mitama no Mitsurugi
            ] {
                let card = index.get_card(rel_revive_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                    "c{rel_revive_id} ({}) EVENT_RELEASE self-revival must record SelfRange GY and (GY, OnField): {:?}",
                    card.name,
                    lua_prof
                );
                if rel_revive_id == 55397172 {
                    assert!(
                        !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                        "c55397172 Futsu no Mitama no Mitsurugi must not cross-pair Deck search into (Deck, OnField): {:?}",
                        lua_prof
                    );
                }
            }
            for rel_tohand_id in [
                76948970u32, // Mitsurugi no Miko, Wousu
                40041559,    // Genia of the Ring
                72237166,    // Samsara Kaiser
            ] {
                let card = index.get_card(rel_tohand_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                        && !lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                    "c{rel_tohand_id} ({}) EVENT_RELEASE self SendtoHand must record SelfRange GY and (GY, Hand) without (OnField, Hand): {:?}",
                    card.name,
                    lua_prof
                );
            }
            for rel_extra_pzone_id in [
                29251488u32, // Chef de Nouvelles
                46485778,    // Poissonniere de Nouvelles
            ] {
                let card = index.get_card(rel_extra_pzone_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert!(
                    lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::ExtraDeck)
                        && lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                    "c{rel_extra_pzone_id} ({}) EVENT_RELEASE + IsLocation(LOCATION_EXTRA) MoveToField must emit (ExtraDeck, OnField): {:?}",
                    card.name,
                    lua_prof
                );
            }

            //     - Defect 5: Self-Equip (ZW - / Bradamante) and Self-Destroy (Witch of the Black Rose)
            for (zw_id, expect_onfield_self_loop) in [
                (12927849u32, true), // SZW - Fenrir Sword (e1 revives SZone -> MZone; e2 equips Hand -> OnField)
                (87008374, false),   // ZW - Phoenix Bow (pure LOCATION_HAND self-equip)
                (2648201, true),     // ZW - Sleipnir Mail (LOCATION_HAND|LOCATION_MZONE self-equip)
                (6330307, true),     // DZW - Chimera Clad (LOCATION_HAND|LOCATION_MZONE self-equip)
                (91479482, true), // Bradamante (e1 Deck -> OnField, e2 GY -> OnField + battle target OnField -> OnField)
            ] {
                let card = index.get_card(zw_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                if zw_id == 91479482 {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c91479482 Bradamante must record (Deck, OnField), (GY, OnField), and (OnField, OnField): {:?}",
                        lua_prof
                    );
                } else {
                    assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField))
                                == expect_onfield_self_loop,
                        "c{zw_id} ({}) self-equip must record (Hand, OnField) and onfield_self_loop={expect_onfield_self_loop}: {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }
            let witch_br = index.get_card(17720747).expect("Witch of the Black Rose");
            let wbr_lua = official_lua_profile(witch_br);
            assert_eq!(
                wbr_lua.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Deck, CanonicalZone::Hand),
                    (CanonicalZone::Hand, CanonicalZone::GY),
                    (CanonicalZone::OnField, CanonicalZone::GY),
                ]),
                "c17720747 Witch of the Black Rose post-Draw SendtoGrave(tc) + Destroy(self) must emit (Deck, Hand), (Hand, GY), (OnField, GY) without stale (Deck, GY): {:?}",
                wbr_lua
            );

            //     - Defect 6: Unpaired destination fallback precedence (c4993187, c77864539, c83962752, c84305651)
            for fb_prec_id in [
                4993187u32, // W:P Fancy Ball (EVENT_CHAINING Remove(eg) from MZONE|GRAVE)
                77864539, // Meklord Factory (GY -> Hand target + Destroy attack target OnField -> GY)
                83962752, // Synchro Panic (GY -> OnField revival + 3rd Standby Phase self Destroy OnField -> GY)
                84305651, // Goyo King (modal EVENT_BATTLE_DESTROYING GY -> OnField + GetControl OnField)
            ] {
                let card = index.get_card(fb_prec_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(fb_prec_id, &card.name, &lua_prof);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .iter()
                        .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                        && lua_prof
                            .resolution_to_zones
                            .iter()
                            .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                    "c{fb_prec_id} ({}) must have zero orphaned resolution zones: {:?}",
                    card.name,
                    lua_prof
                );
                match fb_prec_id {
                    4993187 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                        "c4993187 W:P Fancy Ball must emit both (OnField, Banished) and (GY, Banished): {:?}",
                        lua_prof
                    ),
                    77864539 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c77864539 Meklord Factory must emit (GY, Hand) and (OnField, GY): {:?}",
                        lua_prof
                    ),
                    83962752 => assert!(
                        lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c83962752 Synchro Panic must resolve TargetZones=[GY] and emit (GY, OnField) and 3rd Standby Phase (OnField, GY): {:?}",
                        lua_prof
                    ),
                    84305651 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c84305651 Goyo King modal EVENT_BATTLE_DESTROYING + GetControl must emit (GY, OnField) without (OnField, OnField): {:?}",
                        lua_prof
                    ),
                    _ => {}
                }
            }

            // 48. Round 12 Critic Audit Fixes:
            //     - Defect 1: Sequential multi-step movements, :Merge(...) unions, Duel.GetOperatedGroup(), and if/elseif/else var:IsLocation(...) narrowing
            for multistep_id in [
                52553471u32, // Over Fusion (elseif cc:IsLocation(LOCATION_HAND) SendtoDeck)
                10966439, // Marshmao☆Yummy (g:Merge + if sc:IsLocation(LOCATION_GRAVE) SendtoHand else MoveToField)
                17782288, // Angelechy Problem (SendtoDeck -> IsLocation(LOCATION_EXTRA) -> SpecialSummon)
                16958382, // Malefic Paradigm Dragon (SendtoDeck -> GetOperatedGroup -> IsLocation(LOCATION_EXTRA) -> SpecialSummon)
                93729896, // Nightmare Throne (SendtoHand -> IsLocation(LOCATION_HAND) -> SpecialSummon)
                63748694, // Gunkan Suship Shari Red (SpecialSummon c+sc -> Group.FromCards(c, sc) -> Overlay)
            ] {
                let card = index.get_card(multistep_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(multistep_id, &card.name, &lua_prof);
                match multistep_id {
                    52553471 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::Deck))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Deck)),
                        "c52553471 Over Fusion elseif cc:IsLocation(LOCATION_HAND) must emit (Hand, Deck) without (Deck, Deck) or (ExtraDeck, Deck): {:?}",
                        lua_prof
                    ),
                    10966439 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::Hand))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::Hand))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                        "c10966439 Marshmao☆Yummy :Merge + IsLocation branch must not emit cross-product edges: {:?}",
                        lua_prof
                    ),
                    17782288 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                        "c17782288 Angelechy Problem two-step SendtoDeck -> ExtraDeck -> SpecialSummon must not fabricate (OnField, OnField): {:?}",
                        lua_prof
                    ),
                    16958382 => assert!(
                        lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::ExtraDeck)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::ExtraDeck))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                        "c16958382 Malefic Paradigm Dragon GetOperatedGroup + IsLocation(LOCATION_EXTRA) must emit (Banished, ExtraDeck) and (ExtraDeck, OnField) without (Banished, OnField): {:?}",
                        lua_prof
                    ),
                    93729896 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                        "c93729896 Nightmare Throne two-step SendtoHand -> SpecialSummon must originate SpecialSummon from Hand only: {:?}",
                        lua_prof
                    ),
                    63748694 => assert!(
                        lua_prof
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::XyzMaterial))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::XyzMaterial)),
                        "c63748694 Gunkan Suship Shari Red SpecialSummon c+sc before Group.FromCards + Overlay must emit (OnField, XyzMaterial) without (Hand/Deck, XyzMaterial): {:?}",
                        lua_prof
                    ),
                    _ => {}
                }
            }

            //     - Defect 2: Intrinsic zone masks on GetEquipGroup, GetEquipTarget, GetOverlayGroup, GetColumnGroup, and GetLinkedGroup/GetMutualLinkedGroup
            {
                let dummy_getter_card = make_sample_card(
                    99990048,
                    "Synthetic Zone Getter Probe",
                    ygo_psct_core::types::CardType::MONSTER
                        | ygo_psct_core::types::CardType::EFFECT,
                    "Sample text.",
                );
                let getter_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND+CATEGORY_TODECK+CATEGORY_REMOVE+CATEGORY_TOGRAVE+CATEGORY_SPECIAL_SUMMON)
                        e1:SetType(EFFECT_TYPE_IGNITION)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetCost(s.cost)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.cost(e,tp,eg,ep,ev,re,r,rp,chk)
                        local lg=Duel.GetLinkedGroup(tp,1,0):Filter(Card.IsAbleToGraveAsCost,nil)
                        if chk==0 then return #lg>0 end
                        local sg=lg:Select(tp,1,1,nil)
                        Duel.SendtoGrave(sg,REASON_COST)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        local eqc=c:GetEquipGroup():FilterSelect(tp,Card.IsAbleToHand,1,1,nil):GetFirst()
                        if eqc then Duel.SendtoHand(eqc,nil,REASON_EFFECT) end
                        local ovc=Duel.GetOverlayGroup(tp,1,0):Select(tp,1,1,nil):GetFirst()
                        if ovc then Duel.Remove(ovc,POS_FACEUP,REASON_EFFECT) end
                        local col=c:GetColumnGroup():Filter(Card.IsAbleToDeck,nil)
                        if #col>0 then Duel.SendtoDeck(col,nil,SEQ_DECKSHUFFLE,REASON_EFFECT) end
                        local exg=Duel.SelectMatchingCard(tp,Card.IsCanBeSpecialSummoned,tp,LOCATION_EXTRA,0,1,1,nil,e,0,tp,false,false)
                        if #exg>0 then Duel.SpecialSummon(exg,0,tp,tp,false,false,POS_FACEUP) end
                    end
                "#;
                let g_prof =
                    analyze_lua_script(getter_lua, &dummy_getter_card, &global_libs).unwrap();
                assert!(
                    g_prof.cost_zones.contains(&CanonicalZone::OnField)
                        && g_prof.cost_zones.contains(&CanonicalZone::GY)
                        && g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                        && g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::XyzMaterial, CanonicalZone::Banished))
                        && g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                        && g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                        && !g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Hand))
                        && !g_prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::Banished)),
                    "Intrinsic zone getters must bind directly in bound_cost_locs and bound_var_actions without cross-pairing ExtraDeck: {:?}",
                    g_prof
                );
            }

            //     - Defect 3: Modal SetOperationInfo widening guard (c69873498), modal self-action c:IsLocation narrowing (c7166709),
            //       and multi-zone reveal-only reassignment suppression (c37613663)
            for modal_reveal_id in [
                69873498u32, // Break the Seal
                7166709,     // Steel-Stringed Sacrifice
                37613663,    // Millennium Ankh
            ] {
                let card = index.get_card(modal_reveal_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(modal_reveal_id, &card.name, &lua_prof);
                match modal_reveal_id {
                    69873498 => assert!(
                        lua_prof.cost_zones
                            == BTreeSet::from([
                                CanonicalZone::Hand,
                                CanonicalZone::GY,
                                CanonicalZone::OnField,
                            ])
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::Hand))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                        "c69873498 Break the Seal modal SetOperationInfo + g+c cost must record exact cost_zones and emit (OnField, GY) without fabricating (GY, GY) or (GY, Hand): {:?}",
                        lua_prof
                    ),
                    7166709 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                        "c7166709 Steel-Stringed Sacrifice modal b3=c:IsLocation(LOCATION_GRAVE) must not cross SetRange(HAND|GRAVE) into (Hand, Banished): {:?}",
                        lua_prof
                    ),
                    37613663 => assert!(
                        !lua_prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::Deck)),
                        "c37613663 Millennium Ankh multi-zone reveal-only rg reassignment must not leak Hand into resolution_from_zones or (Hand, Deck): {:?}",
                        lua_prof
                    ),
                    _ => {}
                }
            }

            //     - Defect 4: Local Cost.* function priority & self-loop guard (c49823708) + cross-effect LabelObject / GetMaterial() revival grounding
            for cost_or_sibling_id in [
                49823708u32, // Buster Whelp of the Destruction Swordsman (local Cost.SelfTribute2)
                56562619,    // Black Dragon Ninja (LabelObject banished group SpecialSummon)
                62437430, // Different Dimension Deepsea Trench (LabelObject banished card SpecialSummon)
                39984786, // Spawn Alligator (EFFECT_MATERIAL_CHECK GetMaterial() GY SpecialSummon)
                24104865, // Alien Mother (EVENT_BATTLE_DESTROYING LabelObject GY SpecialSummon)
            ] {
                let card = index.get_card(cost_or_sibling_id).expect("card in index");
                let lua_prof = official_lua_profile(card);
                assert_directed_edge_sources_grounded(cost_or_sibling_id, &card.name, &lua_prof);
                assert!(
                    lua_prof
                        .resolution_from_zones
                        .iter()
                        .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                        && lua_prof
                            .resolution_to_zones
                            .iter()
                            .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                    "c{cost_or_sibling_id} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                    card.name,
                    lua_prof
                );
                match cost_or_sibling_id {
                    49823708 => assert!(
                        lua_prof.cost_zones.contains(&CanonicalZone::Hand)
                            && lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                            && !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::GY)),
                        "c49823708 Buster Whelp local Cost.SelfTribute2 must record Hand cost and (Hand, GY) without (GY, GY) self-loop: {:?}",
                        lua_prof
                    ),
                    56562619 | 62437430 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                        "c{cost_or_sibling_id} ({}) LabelObject banished revival must emit (Banished, OnField): {:?}",
                        card.name,
                        lua_prof
                    ),
                    39984786 | 24104865 => assert!(
                        lua_prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                        "c{cost_or_sibling_id} ({}) GetMaterial/LabelObject GY revival must emit (GY, OnField): {:?}",
                        card.name,
                        lua_prof
                    ),
                    _ => {}
                }
            }

            //     - Defect 5: Stmt::LocalFunction / Stmt::FunctionDeclaration parameter shadowing in reveal-only group/selection checks
            {
                let dummy_shadow_card = make_sample_card(
                    99990049,
                    "Synthetic Reveal Shadow Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let shadow_reveal_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND+CATEGORY_SEARCH)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetOperation(s.activate)
                        c:RegisterEffect(e1)
                    end
                    function s.activate(e,tp,eg,ep,ev,re,r,rp)
                        local rg=Duel.GetMatchingGroup(Card.IsMonster,tp,LOCATION_HAND,0,nil)
                        if #rg==0 then return end
                        Duel.Hint(HINT_SELECTMSG,tp,HINTMSG_CONFIRM)
                        local sg=rg:Select(tp,1,1,nil)
                        Duel.ConfirmCards(1-tp,sg)
                        Duel.ShuffleHand(tp)
                        local function unused_nested(rg)
                            Duel.SendtoGrave(rg,REASON_EFFECT)
                        end
                        local tg=Duel.SelectMatchingCard(tp,Card.IsAbleToHand,tp,LOCATION_DECK,0,1,1,nil)
                        if #tg>0 then
                            Duel.SendtoHand(tg,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let sh_prof =
                    analyze_lua_script(shadow_reveal_lua, &dummy_shadow_card, &global_libs)
                        .unwrap();
                assert!(
                    !sh_prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && sh_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                    "Shadowed parameter rg in Stmt::LocalFunction must not invalidate outer reveal-only group rg: {:?}",
                    sh_prof
                );
            }

            // 52. Round 17 Critic Audit Fixes:
            //     - Defect 1: Sequential post_loc (Draw/DiscardDeck/RemoveOverlayCard/Destroy/Release, SendtoDeck Hand|Deck narrowing)
            //       & GetFirstTarget/GetTargetCards/CHAININFO_TARGET_CARDS sequential tracking (c48737767, c16780318 above, c43383478, c86196216)
            {
                let marmiting = index.get_card(48737767).expect("Marmiting Captain");
                let mc_lua = official_lua_profile(marmiting);
                assert_directed_edge_sources_grounded(48737767, &marmiting.name, &mc_lua);
                assert!(
                    !mc_lua.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && mc_lua.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::Deck),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                                (CanonicalZone::Hand, CanonicalZone::OnField),
                            ]),
                    "c48737767 Marmiting Captain SendtoDeck(Hand) -> Draw -> GetOperatedGroup -> SpecialSummon must emit exact Hand<->Deck and Hand->OnField without ExtraDeck: {:?}",
                    mc_lua
                );

                for rum_id in [
                    43383478u32, // Rank-Up-Magic Raptor's Force
                    86196216,    // Rank-Up-Magic Doom Double Force
                ] {
                    let card = index.get_card(rum_id).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(rum_id, &card.name, &lua_prof);
                    assert_eq!(
                        lua_prof.directed_edges,
                        BTreeSet::from([
                            (CanonicalZone::GY, CanonicalZone::OnField),
                            (CanonicalZone::OnField, CanonicalZone::XyzMaterial),
                            (CanonicalZone::ExtraDeck, CanonicalZone::OnField),
                        ]),
                        "c{rum_id} ({}) GetFirstTarget SpecialSummon(tc) -> Overlay(sc, tc) must emit (GY, OnField), (OnField, XyzMaterial), and (ExtraDeck, OnField): {:?}",
                        card.name,
                        lua_prof
                    );
                }
            }

            //     - Defect 2: Group iterator :GetNext() and :TakeatPos preserve bound group source zone (c27870337)
            {
                let elegance = index.get_card(27870337).expect("Solfachord Elegance");
                let el_lua = official_lua_profile(elegance);
                assert_directed_edge_sources_grounded(27870337, &elegance.name, &el_lua);
                assert_eq!(
                    el_lua.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Deck, CanonicalZone::OnField),
                        (CanonicalZone::Hand, CanonicalZone::ExtraDeck),
                        (CanonicalZone::OnField, CanonicalZone::ExtraDeck),
                        (CanonicalZone::Deck, CanonicalZone::Hand),
                    ]),
                    "c27870337 Solfachord Elegance sg:GetNext() must preserve Deck source without fabricating (Hand, OnField) or (OnField, OnField): {:?}",
                    el_lua
                );
            }

            //     - Defect 3: Read-only / AddCounter / equip-recipient unpaired_from must not cross-pair when all_to_paired (c65496951, c11434258 above, c67331360, c11327848)
            {
                let disarmonia = index.get_card(65496951).expect("Vaalmonica Disarmonia");
                let dis_lua = official_lua_profile(disarmonia);
                assert_directed_edge_sources_grounded(65496951, &disarmonia.name, &dis_lua);
                assert!(
                    dis_lua.all_zones.contains(&CanonicalZone::OnField)
                        && !dis_lua
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && dis_lua.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::GY, CanonicalZone::Hand),
                                (CanonicalZone::Banished, CanonicalZone::Hand),
                            ]),
                    "c65496951 Vaalmonica Disarmonia AddCounter selection on PZONE must stay in all_zones without fabricating (OnField, Hand): {:?}",
                    dis_lua
                );

                let doll_house = index.get_card(67331360).expect("Doll House");
                let dh_lua = official_lua_profile(doll_house);
                assert_directed_edge_sources_grounded(67331360, &doll_house.name, &dh_lua);
                assert!(
                    dh_lua.target_zones == BTreeSet::from([CanonicalZone::GY])
                        && !dh_lua.resolution_from_zones.contains(&CanonicalZone::GY)
                        && dh_lua.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::OnField),
                                (CanonicalZone::OnField, CanonicalZone::XyzMaterial),
                            ]),
                    "c67331360 Doll House read-only GY SetTargetCard must not fabricate (GY, OnField): {:?}",
                    dh_lua
                );

                let diploman = index.get_card(11327848).expect("Master's Diploman");
                let dip_lua = official_lua_profile(diploman);
                assert_directed_edge_sources_grounded(11327848, &diploman.name, &dip_lua);
                assert!(
                    dip_lua.target_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                        && dip_lua.resolution_from_zones == BTreeSet::from([CanonicalZone::GY])
                        && dip_lua.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::OnField)]),
                    "c11327848 Master's Diploman secondary MZONE equip recipient must not fabricate (OnField, OnField): {:?}",
                    dip_lua
                );
            }

            //     - Defect 4: EVENT_DESTROYED / EVENT_BATTLE_DESTROYED eg post-event zones & explicit GY|Banished SetTargetCard (c58092907 above, c69228245, c62314831)
            {
                let changeraffe = index.get_card(69228245).expect("Performapal Changeraffe");
                let chg_lua = official_lua_profile(changeraffe);
                assert_directed_edge_sources_grounded(69228245, &changeraffe.name, &chg_lua);
                assert!(
                    chg_lua.all_zones.contains(&CanonicalZone::GY)
                        && chg_lua.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::OnField, CanonicalZone::GY),
                                (CanonicalZone::GY, CanonicalZone::OnField),
                            ]),
                    "c69228245 Performapal Changeraffe PZONE EVENT_BATTLE_DESTROYED eg:GetFirst() revival must emit (OnField, GY) and (GY, OnField) without (OnField, OnField): {:?}",
                    chg_lua
                );

                let amritara = index.get_card(62314831).expect("New World - Amritara");
                let am_lua = official_lua_profile(amritara);
                assert_directed_edge_sources_grounded(62314831, &amritara.name, &am_lua);
                assert!(
                    am_lua.all_zones.contains(&CanonicalZone::Banished)
                        && am_lua.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::GY, CanonicalZone::OnField),
                                (CanonicalZone::Banished, CanonicalZone::OnField),
                                (CanonicalZone::GY, CanonicalZone::Deck),
                                (CanonicalZone::Banished, CanonicalZone::Deck),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                                (CanonicalZone::OnField, CanonicalZone::Deck),
                                (CanonicalZone::GY, CanonicalZone::Hand),
                            ]),
                    "c62314831 New World - Amritara non-targeting EVENT_DESTROYED GY|Banished SetTargetCard must preserve Banished and exact edges without (Hand, OnField): {:?}",
                    am_lua
                );
            }

            //     - Defect 6: Duel.GetDecktopGroup read-only Deck presence (c31525442, c17092736, c60391791)
            //       & non-local Stmt::Assignment modal variable tracking + post_loc DiscardDeck/Destroy -> GetOperatedGroup
            {
                for decktop_look_id in [
                    31525442u32, // Zolga the Prophet
                    17092736,    // Ancient Telescope
                    60391791,    // Senri Eye
                ] {
                    let card = index.get_card(decktop_look_id).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(decktop_look_id, &card.name, &lua_prof);
                    assert!(
                        lua_prof.all_zones.contains(&CanonicalZone::Deck)
                            && !lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck),
                        "c{decktop_look_id} ({}) read-only Duel.GetDecktopGroup must record Deck in all_zones without polluting resolution_from_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                }

                let dummy_modal_assign_card = make_sample_card(
                    99990052,
                    "Synthetic Predeclared Modal & PostLoc Probe",
                    ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::MONSTER,
                    "Sample text.",
                );
                let modal_assign_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_IGNITION)
                        e1:SetRange(LOCATION_HAND|LOCATION_GRAVE)
                        e1:SetTarget(s.tg)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.tg(e,tp,eg,ep,ev,re,r,rp,chk)
                        local c=e:GetHandler()
                        local b1,b2=false,false
                        b1=c:IsLocation(LOCATION_HAND)
                        b2=c:IsLocation(LOCATION_GRAVE)
                        if chk==0 then return b1 or b2 end
                        local op=nil
                        op=Duel.SelectEffect(tp,{b1,aux.Stringid(id,0)},{b2,aux.Stringid(id,1)})
                        e:SetLabel(op)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        local op=nil
                        op=e:GetLabel()
                        if op==1 then
                            Duel.SendtoGrave(c,REASON_EFFECT)
                        elseif op==2 then
                            if Duel.DiscardDeck(tp,1,REASON_EFFECT)>0 then
                                local og=Duel.GetOperatedGroup():TakeatPos(0)
                                Duel.SendtoHand(og,nil,REASON_EFFECT)
                            end
                            Duel.Remove(c,POS_FACEUP,REASON_EFFECT)
                        end
                    end
                "#;
                let ma_prof =
                    analyze_lua_script(modal_assign_lua, &dummy_modal_assign_card, &global_libs)
                        .unwrap();
                assert_eq!(
                    ma_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Hand, CanonicalZone::GY),
                        (CanonicalZone::Deck, CanonicalZone::GY),
                        (CanonicalZone::GY, CanonicalZone::Hand),
                        (CanonicalZone::GY, CanonicalZone::Banished),
                    ]),
                    "Non-local Stmt::Assignment modal tracking and DiscardDeck -> GetOperatedGroup():TakeatPos must narrow self branches and post_loc accurately: {:?}",
                    ma_prof
                );
            }

            // 53. Round 18 Critic Audit Fixes (Defects 1-7):
            {
                for cid in [
                    5041348u32, // Draco Berserker of the Tenyi (Defect 1: EVENT_CHAINING Remove(rc) without negate)
                    98049934,   // Epurrely Beauty (Defect 1: EVENT_CHAINING Overlay(c, rc))
                    94503794, // Kerzebs, the Gaoled Glutton (Defect 1: EVENT_CHAINING Overlay(c, rc))
                    62592805, // Epurrely Noir (Defect 1: EVENT_CHAINING Overlay(c, rc) + Deck SSet)
                    12018201, // Lavalval Exlord (Defect 1: EVENT_CHAINING Destroy(rc) from HAND|MZONE)
                    42717221, // Cyberse Clock Dragon (Defect 2: CATEGORY_TOGRAVE+CATEGORY_DECKDES DiscardDeck)
                    99266988, // Chaos Space (Defect 3: uncorroborated SetOperationInfo CATEGORY_TOHAND alongside Draw)
                    54239282, // Old Mind (Defect 4: SendtoHand(c, 1-tp) must not fabricate (Hand, Hand))
                    39568067, // Fateful Adventure (Defect 5: aux.ToHandOrElse eqc + Equip arg 2 recipient)
                    32549749, // Arms Regeneration (Defect 5: modal SelectTarget + Equip arg 2 recipient)
                    22138839, // Predaplant Banksiogre (Defect 6: CheckReleaseGroup/SelectReleaseGroup use_oppo)
                    60411677, // Anubis the Last Judge (Defect 6: spsummon proc LabelObject cost + SortDeckbottom)
                    97997309, // Spellbook of Fate (Defect 6: dummy SetCost s.check=true + tg_fn IsAbleToRemoveAsCost)
                    53330789, // Vanquish Soul Trinity Burst (Defect 7: (og+tc):Iter() multi-step iterator)
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                            && lua_prof
                                .resolution_to_zones
                                .iter()
                                .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                        "c{cid} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                    match cid {
                        5041348 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Banished)]),
                            "c5041348 Draco Berserker of the Tenyi must emit (OnField, Banished): {:?}",
                            lua_prof
                        ),
                        98049934 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::XyzMaterial)]),
                            "c98049934 Epurrely Beauty must emit (OnField, XyzMaterial): {:?}",
                            lua_prof
                        ),
                        94503794 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::OnField, CanonicalZone::XyzMaterial),
                                (CanonicalZone::XyzMaterial, CanonicalZone::OnField),
                            ]),
                            "c94503794 Kerzebs must emit (OnField, XyzMaterial) and (XyzMaterial, OnField): {:?}",
                            lua_prof
                        ),
                        62592805 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Deck, CanonicalZone::XyzMaterial)),
                            "c62592805 Epurrely Noir must emit (OnField, XyzMaterial) and (Deck, OnField) without fabricating (Deck, XyzMaterial): {:?}",
                            lua_prof
                        ),
                        12018201 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                            "c12018201 Lavalval Exlord must emit (Hand, GY), (OnField, GY), and (GY, OnField): {:?}",
                            lua_prof
                        ),
                        42717221 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::GY),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                            ]),
                            "c42717221 Cyberse Clock Dragon must not fabricate (OnField, GY): {:?}",
                            lua_prof
                        ),
                        99266988 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::GY),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                                (CanonicalZone::GY, CanonicalZone::Banished),
                                (CanonicalZone::Banished, CanonicalZone::Deck),
                            ]),
                            "c99266988 Chaos Space must suppress copy-pasted SetOperationInfo(CATEGORY_TOHAND) and not fabricate (Banished, Hand): {:?}",
                            lua_prof
                        ),
                        54239282 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::GY),
                                (CanonicalZone::OnField, CanonicalZone::Hand),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                            ]),
                            "c54239282 Old Mind SendtoHand(c, 1-tp) must not fabricate (Hand, Hand): {:?}",
                            lua_prof
                        ),
                        39568067 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                                (CanonicalZone::Hand, CanonicalZone::GY),
                                (CanonicalZone::Deck, CanonicalZone::OnField),
                            ]),
                            "c39568067 Fateful Adventure must emit (Deck, OnField) without fabricating (OnField, OnField): {:?}",
                            lua_prof
                        ),
                        32549749 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([(CanonicalZone::GY, CanonicalZone::OnField)]),
                            "c32549749 Arms Regeneration must emit only (GY, OnField) without fabricating (OnField, OnField): {:?}",
                            lua_prof
                        ),
                        22138839 => assert!(
                            lua_prof.cost_zones
                                == BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY])
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::OnField, CanonicalZone::GY),
                                        (CanonicalZone::Hand, CanonicalZone::OnField),
                                    ]),
                            "c22138839 Predaplant Banksiogre use_oppo must not fabricate Hand cost or (Hand, GY): {:?}",
                            lua_prof
                        ),
                        60411677 => assert!(
                            !lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Deck, CanonicalZone::Deck))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                            "c60411677 Anubis the Last Judge must emit (GY, Deck) cost without fabricating (Hand, Deck) or (Deck, Deck): {:?}",
                            lua_prof
                        ),
                        97997309 => assert!(
                            lua_prof.cost_zones
                                == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                                && lua_prof.resolution_from_zones
                                    == BTreeSet::from([CanonicalZone::OnField])
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::GY, CanonicalZone::Banished),
                                        (CanonicalZone::OnField, CanonicalZone::Hand),
                                        (CanonicalZone::OnField, CanonicalZone::Banished),
                                    ]),
                            "c97997309 Spellbook of Fate must record cost_zones={{GY, Banished}} and exact edges: {:?}",
                            lua_prof
                        ),
                        53330789 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::OnField),
                                (CanonicalZone::OnField, CanonicalZone::Hand),
                            ]),
                            "c53330789 Vanquish Soul Trinity Burst (og+tc):Iter() must emit exact (Hand, OnField) and (OnField, Hand): {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Defect 7 AST probes:
                // (a) Duel.GetTargetCards(e):Iter() sequential SpecialSummon -> Overlay + outer loop-var shadow restoration + Overlay arg 0 recipient
                let dummy_iter_tg_card = make_sample_card(
                    99990053,
                    "Synthetic GetTargetCards Iter Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let iter_tg_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_SPECIAL_SUMMON+CATEGORY_TOHAND)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetTarget(s.tg)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        if chkc then return chkc:IsLocation(LOCATION_GRAVE) end
                        if chk==0 then return Duel.IsExistingTarget(Card.IsCanBeSpecialSummoned,tp,LOCATION_GRAVE,0,1,nil,e,0,tp,false,false) end
                        Duel.SelectTarget(tp,Card.IsCanBeSpecialSummoned,tp,LOCATION_GRAVE,0,1,2,nil,e,0,tp,false,false)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local tc=Duel.SelectMatchingCard(tp,Card.IsAbleToHand,tp,LOCATION_DECK,0,1,1,nil):GetFirst()
                        local sc=Duel.SelectMatchingCard(tp,Card.IsXyzMonster,tp,LOCATION_MZONE,0,1,1,nil):GetFirst()
                        if sc then
                            for tc in Duel.GetTargetCards(e):Iter() do
                                if Duel.SpecialSummonStep(tc,0,tp,tp,false,false,POS_FACEUP) then
                                    Duel.Overlay(sc,tc)
                                end
                            end
                            Duel.SpecialSummonComplete()
                        end
                        if tc then
                            Duel.SendtoHand(tc,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let iter_tg_prof =
                    analyze_lua_script(iter_tg_lua, &dummy_iter_tg_card, &global_libs).unwrap();
                assert_eq!(
                    iter_tg_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::GY, CanonicalZone::OnField),
                        (CanonicalZone::OnField, CanonicalZone::XyzMaterial),
                        (CanonicalZone::Deck, CanonicalZone::Hand),
                    ]),
                    "Duel.GetTargetCards(e):Iter() must track post-SpecialSummon Overlay(sc, tc) as (OnField, XyzMaterial) and restore outer shadowed tc (Deck -> Hand): {:?}",
                    iter_tg_prof
                );

                // (b) DiscardDeck + Duel.GetOperatedGroup():Filter(...):Iter() -> SpecialSummonStep
                let dummy_iter_og_card = make_sample_card(
                    99990054,
                    "Synthetic GetOperatedGroup Filter Iter Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let iter_og_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_DECKDES+CATEGORY_SPECIAL_SUMMON)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        if Duel.DiscardDeck(tp,3,REASON_EFFECT)>0 then
                            for tc in Duel.GetOperatedGroup():Filter(Card.IsLocation,nil,LOCATION_GRAVE):Iter() do
                                Duel.SpecialSummonStep(tc,0,tp,tp,false,false,POS_FACEUP)
                            end
                            Duel.SpecialSummonComplete()
                        end
                    end
                "#;
                let iter_og_prof =
                    analyze_lua_script(iter_og_lua, &dummy_iter_og_card, &global_libs).unwrap();
                assert_eq!(
                    iter_og_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Deck, CanonicalZone::GY),
                        (CanonicalZone::GY, CanonicalZone::OnField),
                    ]),
                    "DiscardDeck + Duel.GetOperatedGroup():Filter(...):Iter() must emit (Deck, GY) and (GY, OnField) without orphaned zones: {:?}",
                    iter_og_prof
                );

                // (c) BranchVarState::join_surviving must preserve var_parent_group across surviving branches
                let dummy_pg_card = make_sample_card(
                    99990055,
                    "Synthetic BranchVarState ParentGroup Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let pg_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND+CATEGORY_SPECIAL_SUMMON)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local g=Duel.SelectMatchingCard(tp,Card.IsAbleToHand,tp,LOCATION_DECK,0,1,1,nil)
                        local tc=g:GetFirst()
                        if Duel.GetLP(tp)>4000 then
                            Duel.Recover(tp,500,REASON_EFFECT)
                        else
                            local tc=nil
                        end
                        if Duel.SendtoHand(g,nil,REASON_EFFECT)>0 and tc and tc:IsLocation(LOCATION_HAND) then
                            Duel.SpecialSummon(tc,0,tp,tp,false,false,POS_FACEUP)
                        end
                    end
                "#;
                let pg_prof = analyze_lua_script(pg_lua, &dummy_pg_card, &global_libs).unwrap();
                assert_eq!(
                    pg_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Deck, CanonicalZone::Hand),
                        (CanonicalZone::Hand, CanonicalZone::OnField),
                    ]),
                    "BranchVarState::join_surviving must preserve outer tc -> g var_parent_group across inner shadowed local tc so SendtoHand(g) updates tc to Hand: {:?}",
                    pg_prof
                );
            }

            // 54. Round 19 Critic Audit Fixes (Defects 1-8):
            {
                for cid in [
                    87607094u32, // Borrel Reboot (Defect 3: Duel.RaiseEvent(rc, EVENT_SSET))
                    23002292, // Red Reboot (Defect 3: Duel.RaiseEvent(rc, EVENT_SSET) + Deck SSet)
                    33129626, // Centaur Mina (Defect 3: Duel.RaiseEvent(rc, EVENT_SSET))
                    98427577, // Scrap-Iron Scarecrow (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    50947142, // Scrap-Iron Signal (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    48497555, // Scrap-Iron Statue (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    74640994, // Subterror Final Battle (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    73575650, // Subterror Succession (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    27170599, // Ghostrick or Treat (Defect 3: Duel.RaiseEvent(c, EVENT_SSET))
                    98715423, // Gravekeeper's Trap (Defect 4: parent SetCategory(CATEGORY_TOGRAVE) + registered EVENT_DRAW dynamic_effect)
                    94821366, // Amazement Administrator Arlekino (Defect 5: not c:IsControler(tp) -> OpponentControl)
                    70088809, // Fydraulis Harmonia (Defect 6: ConfirmCards(1-tp, c) + ConfirmCards(1-tp, sg) from ExtraDeck)
                    58984738, // Dinomight Knight (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    94982447, // Dreiath III (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE + MZONE aura)
                    22499034, // Ignis Heat (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    95004025, // Majesty Maiden (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    58205203, // Mariamne Paradox (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    21377582, // Master Peace, the True Dracoslaying King (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    12800564, // Master Peace, the True Dracoverlord (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    57761191, // Metaltron XII (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    82697428, // Vision HERO Witch Raider (Defect 7: EFFECT_ADD_EXTRA_TRIBUTE)
                    37129797, // Vampire Sucker (Defect 7: EFFECT_TYPE_GRANT -> EFFECT_ADD_EXTRA_TRIBUTE)
                    61322713, // Shadow's Light (Defect 8: shared SetCost gated by SetLabel(0)/SetLabel(1))
                    30327674, // Chaos Witch (Defect 8: shared SetCost gated by SetLabel(id+1)/SetLabel(id+2) + no Banished Release)
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                            && (cid == 30327674
                                || lua_prof
                                    .resolution_to_zones
                                    .iter()
                                    .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz))),
                        "c{cid} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                    match cid {
                        87607094 | 98427577 | 50947142 | 74640994 | 27170599 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::OnField)]),
                            "c{cid} ({}) in-place RaiseEvent EVENT_SSET must emit exact (OnField, OnField): {:?}",
                            card.name,
                            lua_prof
                        ),
                        23002292 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::OnField, CanonicalZone::OnField),
                                (CanonicalZone::Deck, CanonicalZone::OnField),
                            ]),
                            "c23002292 Red Reboot must emit (OnField, OnField) and (Deck, OnField): {:?}",
                            lua_prof
                        ),
                        33129626 | 48497555 | 73575650 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                            "c{cid} ({}) in-place RaiseEvent EVENT_SSET must include (OnField, OnField): {:?}",
                            card.name,
                            lua_prof
                        ),
                        98715423 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::GY),
                                (CanonicalZone::Deck, CanonicalZone::Hand),
                            ]),
                            "c98715423 Gravekeeper's Trap parent SetCategory(CATEGORY_TOGRAVE) must not fabricate (OnField, GY): {:?}",
                            lua_prof
                        ),
                        94821366 => assert_eq!(
                            lua_prof.target_controllers,
                            BTreeSet::from([SimpleController::OpponentControl]),
                            "c94821366 Amazement Administrator Arlekino (not c:IsControler(tp)) must record only OpponentControl: {:?}",
                            lua_prof
                        ),
                        70088809 => assert_eq!(
                            lua_prof.cost_zones,
                            BTreeSet::from([CanonicalZone::Hand, CanonicalZone::ExtraDeck]),
                            "c70088809 Fydraulis Harmonia must record both Hand and ExtraDeck in cost_zones: {:?}",
                            lua_prof
                        ),
                        58984738 | 22499034 | 95004025 | 58205203 | 21377582 | 12800564
                        | 57761191 | 82697428 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof
                                    .self_activate_ranges
                                    .contains(&CanonicalZone::Hand)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c{cid} ({}) direct EFFECT_ADD_EXTRA_TRIBUTE must emit Hand self_activate_ranges, (Hand, OnField), and (OnField, GY) without polluting aura_scope_zones: {:?}",
                            card.name,
                            lua_prof
                        ),
                        94982447 => assert!(
                            lua_prof
                                .self_activate_ranges
                                .contains(&CanonicalZone::Hand)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c94982447 Dreiath III EFFECT_ADD_EXTRA_TRIBUTE must emit Hand self_activate_ranges, (Hand, OnField), and (OnField, GY): {:?}",
                            lua_prof
                        ),
                        37129797 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.self_activate_ranges.is_empty()
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c37129797 Vampire Sucker granted EFFECT_ADD_EXTRA_TRIBUTE must emit (OnField, GY) without polluting aura_scope_zones or self_activate_ranges: {:?}",
                            lua_prof
                        ),
                        61322713 => assert!(
                            lua_prof.cost_zones
                                == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                            "c61322713 Shadow's Light shared SetCost gated by SetLabel(0)/SetLabel(1) must not fabricate OnField cost or (OnField, Banished): {:?}",
                            lua_prof
                        ),
                        30327674 => assert!(
                            lua_prof.cost_zones
                                == BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY])
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Banished, CanonicalZone::GY))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c30327674 Chaos Witch shared SetCost gated by SetLabel(id+1)/SetLabel(id+2) must not fabricate Banished cost or (Banished, GY): {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Synthetic AST probes for Defects 1, 2, & 5:
                // (a) Defect 1: Wrapper-delegated op_fn (`local op = e1:GetOperation(); op(e, ...)`) with explicit SetOperationInfo must never be suppressed
                let dummy_wrap_op_card = make_sample_card(
                    99990056,
                    "Synthetic Wrapped Op SetOperationInfo Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let wrap_op_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_SPECIAL_SUMMON)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        local tg=e1:GetTarget()
                        e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                            if chk==0 then return true end
                            Duel.SetOperationInfo(0,CATEGORY_REMOVE,nil,1,tp,LOCATION_GRAVE)
                            Duel.SetOperationInfo(0,CATEGORY_SPECIAL_SUMMON,nil,1,tp,LOCATION_HAND)
                            return tg(e,tp,eg,ep,ev,re,r,rp,chk)
                        end)
                        local op=e1:GetOperation()
                        e1:SetOperation(function(e,...)
                            return op(e,...)
                        end)
                        c:RegisterEffect(e1)
                    end
                "#;
                let wrap_op_prof =
                    analyze_lua_script(wrap_op_lua, &dummy_wrap_op_card, &global_libs).unwrap();
                assert_eq!(
                    wrap_op_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::GY, CanonicalZone::Banished),
                        (CanonicalZone::Hand, CanonicalZone::OnField),
                    ]),
                    "Wrapper-delegated op_fn must preserve explicit SetOperationInfo CATEGORY_REMOVE (GY -> Banished): {:?}",
                    wrap_op_prof
                );

                // (b) Defect 2: EVENT_CHAINING with handler precondition e:GetHandler():IsPreviousLocation(LOCATION_GRAVE) must not leak into chaining_src_mask
                let dummy_chain_prev_card = make_sample_card(
                    99990057,
                    "Synthetic EVENT_CHAINING Precondition PrevLoc Probe",
                    ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::MONSTER,
                    "Sample text.",
                );
                let chain_prev_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_REMOVE)
                        e1:SetType(EFFECT_TYPE_QUICK_O)
                        e1:SetCode(EVENT_CHAINING)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetCondition(function(e,tp,eg,ep,ev,re,r,rp)
                            return rp==1-tp and e:GetHandler():IsPreviousLocation(LOCATION_GRAVE)
                        end)
                        e1:SetOperation(function(e,tp,eg,ep,ev,re,r,rp)
                            Duel.Remove(eg,POS_FACEUP,REASON_EFFECT)
                        end)
                        c:RegisterEffect(e1)
                    end
                "#;
                let chain_prev_prof =
                    analyze_lua_script(chain_prev_lua, &dummy_chain_prev_card, &global_libs)
                        .unwrap();
                assert_eq!(
                    chain_prev_prof.directed_edges,
                    BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Banished)]),
                    "EVENT_CHAINING handler IsPreviousLocation(LOCATION_GRAVE) precondition must not leak (GY, Banished): {:?}",
                    chain_prev_prof
                );

                // (c) Defect 5: c:GetControler() ~= tp in SetTargetCard filter must record OpponentControl (not SelfControl)
                let dummy_neq_ctrl_card = make_sample_card(
                    99990058,
                    "Synthetic GetControler Neq Polarity Probe",
                    ygo_psct_core::types::CardType::SPELL,
                    "Sample text.",
                );
                let neq_ctrl_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_DESTROY)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                        e1:SetCode(EVENT_SUMMON_SUCCESS)
                        e1:SetTarget(s.tg)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.filter(c,e,tp)
                        return c:IsLocation(LOCATION_MZONE) and c:GetControler()~=tp and c:IsCanBeEffectTarget(e)
                    end
                    function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        if chkc then return eg:IsContains(chkc) and s.filter(chkc,e,tp) end
                        if chk==0 then return eg:IsExists(s.filter,1,nil,e,tp) end
                        local g=eg:FilterSelect(tp,s.filter,1,1,nil,e,tp)
                        Duel.SetTargetCard(g)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local tc=Duel.GetFirstTarget()
                        if tc and tc:IsRelateToEffect(e) then
                            Duel.Destroy(tc,REASON_EFFECT)
                        end
                    end
                "#;
                let neq_ctrl_prof =
                    analyze_lua_script(neq_ctrl_lua, &dummy_neq_ctrl_card, &global_libs).unwrap();
                assert_eq!(
                    neq_ctrl_prof.target_controllers,
                    BTreeSet::from([SimpleController::OpponentControl]),
                    "c:GetControler() ~= tp in SetTargetCard filter must record OpponentControl: {:?}",
                    neq_ctrl_prof
                );
            }

            // 55. Round 20 Critic Audit Fixes (Defects 1-6):
            {
                for cid in [
                    34884015u32, // Soul Pendulum (Defect 1: GrantAdditionalPendulumSummon HAND|EXTRA -> OnField)
                    66736715, // Moissa Knight, the Comet General (Defect 1: GrantAdditionalPendulumSummon HAND -> OnField)
                    58083496, // Odd-Eyes Override Dragon (Defect 1: initial_effect CreateAdditionalPendulumSummonEffect + CreateHarmonicOscillationEffect)
                    29432356, // Zefraath (Defect 1: continuous EVENT_SPSUMMON_SUCCESS GrantAdditionalPendulumSummon)
                    59160188, // Lair of Darkness (Defect 2: EFFECT_EXTRA_RELEASE_NONSUM OnField -> GY)
                    76869711, // Rikka Konkon (Defect 2: cloned CARD_RIKKA_KONKON + EFFECT_EXTRA_RELEASE_NONSUM without aura leak)
                    68005187, // Soul Exchange (Defect 2: dynamic EFFECT_TYPE_SINGLE EFFECT_EXTRA_RELEASE on targeted monster)
                    79844764, // The Monarchs Stormforth (Defect 2: dynamic EFFECT_EXTRA_RELEASE_SUM OnField -> GY without OnField aura leak)
                    91002901, // Duel Evolution - Assault Zone (Defect 2: dynamic EFFECT_EXTRA_RELEASE_NONSUM ExtraDeck -> GY without ExtraDeck aura leak)
                    7478431, // Naturia Sunflower (Defect 4: CHAININFO_TRIGGERING_LOCATION ~= LOCATION_DECK negated guard)
                    80071619, // R.B. Shepherd's Crook (Defect 5: conditional SendtoDeck(tg) fallthrough + local sg = tg - dg)
                    91349449, // Lightray Sorcerer (Defect 5: unmoved target_card_vars tc2:IsLocation(DECK|EXTRA) narrowing guard)
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                            && (cid == 59160188
                                || lua_prof
                                    .resolution_to_zones
                                    .iter()
                                    .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz))),
                        "c{cid} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                    match cid {
                        34884015 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::OnField),
                                (CanonicalZone::ExtraDeck, CanonicalZone::OnField),
                            ]),
                            "c34884015 Soul Pendulum must emit (Hand, OnField) and (ExtraDeck, OnField): {:?}",
                            lua_prof
                        ),
                        66736715 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                            "c66736715 Moissa Knight GrantAdditionalPendulumSummon(LOCATION_HAND) must emit (Hand, OnField) without ExtraDeck: {:?}",
                            lua_prof
                        ),
                        58083496 | 29432356 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField)),
                            "c{cid} ({}) additional Pendulum Summon must emit both (Hand, OnField) and (ExtraDeck, OnField): {:?}",
                            card.name,
                            lua_prof
                        ),
                        59160188 => assert!(
                            lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && lua_prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                                && lua_prof.resolution_to_zones.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                                && !lua_prof.self_activate_ranges.contains(&CanonicalZone::Hand),
                            "c59160188 Lair of Darkness EFFECT_EXTRA_RELEASE_NONSUM must emit (OnField, GY): {:?}",
                            lua_prof
                        ),
                        76869711 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.self_activate_ranges.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::Deck, CanonicalZone::OnField),
                                        (CanonicalZone::OnField, CanonicalZone::GY),
                                    ]),
                            "c76869711 Rikka Konkon cloned CARD_RIKKA_KONKON + EFFECT_EXTRA_RELEASE_NONSUM must emit (OnField, GY) without leaking OnField aura: {:?}",
                            lua_prof
                        ),
                        68005187 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.self_activate_ranges.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::GY)]),
                            "c68005187 Soul Exchange dynamic single EFFECT_EXTRA_RELEASE must emit (OnField, GY): {:?}",
                            lua_prof
                        ),
                        79844764 => assert!(
                            lua_prof.aura_scope_zones == BTreeSet::from([CanonicalZone::ExtraDeck])
                                && lua_prof.self_activate_ranges.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::GY)]),
                            "c79844764 The Monarchs Stormforth must keep aura={{ExtraDeck}} and emit (OnField, GY): {:?}",
                            lua_prof
                        ),
                        91002901 => assert!(
                            lua_prof.aura_scope_zones == BTreeSet::from([CanonicalZone::OnField])
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                            "c91002901 Duel Evolution - Assault Zone must emit (ExtraDeck, GY) without polluting aura_scope_zones with ExtraDeck: {:?}",
                            lua_prof
                        ),
                        7478431 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::GY)]),
                            "c7478431 Naturia Sunflower negated CHAININFO_TRIGGERING_LOCATION ~= LOCATION_DECK must not fabricate Deck or (Deck, GY): {:?}",
                            lua_prof
                        ),
                        80071619 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                                && !lua_prof
                                    .resolution_from_zones
                                    .contains(&CanonicalZone::ExtraDeck)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::Deck, CanonicalZone::OnField),
                                        (CanonicalZone::GY, CanonicalZone::OnField),
                                        (CanonicalZone::GY, CanonicalZone::Deck),
                                    ]),
                            "c80071619 R.B. Shepherd's Crook conditional SendtoDeck(tg) + sg=tg-dg must not leak ExtraDeck or (ExtraDeck, Deck): {:?}",
                            lua_prof
                        ),
                        91349449 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::Hand, CanonicalZone::OnField),
                                        (CanonicalZone::Banished, CanonicalZone::Deck),
                                        (CanonicalZone::OnField, CanonicalZone::Banished),
                                    ]),
                            "c91349449 Lightray Sorcerer unmoved tc2:IsLocation(DECK|EXTRA) must not fabricate ExtraDeck or (Deck/ExtraDeck, Banished): {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Synthetic AST probes for Defects 4 & 6:
                // (a) Defect 4: (loc & LOCATION_DECK)==0, not c:IsPreviousLocation, not c:IsOnField, aux.NOT(Card.IsLocation / IsPreviousLocation)
                let dummy_neg_loc_card = make_sample_card(
                    99990059,
                    "Synthetic Negated Loc & AuxNot Probe",
                    ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::MONSTER,
                    "Sample text.",
                );
                let neg_loc_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_DESTROY)
                        e1:SetType(EFFECT_TYPE_QUICK_O)
                        e1:SetCode(EVENT_CHAINING)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetCondition(s.con)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.con(e,tp,eg,ep,ev,re,r,rp)
                        local loc=Duel.GetChainInfo(ev,CHAININFO_TRIGGERING_LOCATION)
                        local rc=re:GetHandler()
                        return rp==1-tp and (loc&LOCATION_DECK)==0
                            and not rc:IsPreviousLocation(LOCATION_EXTRA)
                            and not rc:IsOnField()
                            and not rc:IsInExtraMZone()
                            and eg:FilterCount(aux.NOT(Card.IsLocation),nil,LOCATION_REMOVED)==0
                            and eg:FilterCount(Auxiliary.NOT(Card.IsPreviousLocation),nil,LOCATION_DECK)==0
                            and rc:IsLocation(LOCATION_HAND)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        Duel.Destroy(eg,REASON_EFFECT)
                    end
                "#;
                let neg_loc_prof =
                    analyze_lua_script(neg_loc_lua, &dummy_neg_loc_card, &global_libs).unwrap();
                assert!(
                    !neg_loc_prof.all_zones.contains(&CanonicalZone::Deck)
                        && !neg_loc_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && !neg_loc_prof.all_zones.contains(&CanonicalZone::Banished)
                        && neg_loc_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::Hand, CanonicalZone::GY)]),
                    "Negated prev/triggering/aux.NOT location checks must not leak Deck, ExtraDeck, or Banished: {:?}",
                    neg_loc_prof
                );

                // (b) Defect 6: SelfActionSpec::label_guard rejection without fallback re-insertion & label-gated cost banish intent
                let dummy_lbl_self_card = make_sample_card(
                    99990060,
                    "Synthetic Label Guard Self & Cost Banish Probe",
                    ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::MONSTER,
                    "Sample text.",
                );
                let lbl_self_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND)
                        e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET+EFFECT_FLAG_DELAY)
                        e1:SetCode(EVENT_DESTROYED)
                        e1:SetLabel(0)
                        e1:SetCondition(function(e) return e:GetHandler():IsPreviousLocation(LOCATION_ONFIELD) end)
                        e1:SetCost(s.shared_cost)
                        e1:SetTarget(s.tg)
                        e1:SetOperation(s.shared_op)
                        c:RegisterEffect(e1)
                    end
                    function s.shared_cost(e,tp,eg,ep,ev,re,r,rp,chk)
                        local c=e:GetHandler()
                        if e:GetLabel()==1 then
                            if chk==0 then return c:IsAbleToRemoveAsCost() end
                            Duel.Remove(c,POS_FACEUP,REASON_COST)
                        else
                            if chk==0 then return Duel.CheckLPCost(tp,500) end
                            Duel.PayLPCost(tp,500)
                        end
                    end
                    function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        if chkc then return eg:IsContains(chkc) and chkc:IsLocation(LOCATION_GRAVE|LOCATION_REMOVED) end
                        if chk==0 then return eg:IsExists(Card.IsLocation,1,nil,LOCATION_GRAVE|LOCATION_REMOVED) end
                        local g=eg:FilterSelect(tp,Card.IsLocation,1,1,nil,LOCATION_GRAVE|LOCATION_REMOVED)
                        Duel.SetTargetCard(g)
                    end
                    function s.shared_op(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        if e:GetLabel()==1 then
                            Duel.SpecialSummon(c,0,tp,tp,false,false,POS_FACEUP)
                            return
                        end
                        local tc=Duel.GetFirstTarget()
                        if tc and tc:IsRelateToEffect(e) then
                            Duel.SendtoHand(tc,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let lbl_self_prof =
                    analyze_lua_script(lbl_self_lua, &dummy_lbl_self_card, &global_libs).unwrap();
                assert!(
                    !lbl_self_prof.all_zones.contains(&CanonicalZone::Banished)
                        && !lbl_self_prof.target_zones.contains(&CanonicalZone::Banished)
                        && lbl_self_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Hand)]),
                    "Label-rejected self SpecialSummon and label-rejected cost Remove must not leak (GY, OnField) or floodgate Banished target: {:?}",
                    lbl_self_prof
                );
            }

            // 56. Round 21 Critic Audit Fixes (Defects 1-6):
            {
                for cid in [
                    // Defect 1: e_label_overwritten state-counter effects + dynamic SetLabelObject(card_var)
                    75500286u32, // Gold Sarcophagus
                    49885567,    // Spiritual Beast Cannahawk
                    29765339,    // Watthydra
                    11961740,    // Different Dimension Capsule
                    // Defect 2: Non-leave-field redirects (BATTLE_DESTROY_REDIRECT, TO_GRAVE_REDIRECT_CB, TO_DECK/TO_HAND/REMOVE_REDIRECT)
                    16475472, // Lesser Fiend
                    89567993, // Amazoness Trainee
                    13076804, // Chaos Archfiend
                    32134638, // Dinomist Ankylos
                    96676583, // Maliss <P> Chessy Cat
                    43147039, // Photon Vanisher
                    32933942, // Crystal Beast Amethyst Cat
                    69937550, // Crystal Beast Amber Mammoth
                    17601919, // Pumprincess the Princess of Ghosts
                    14001430, // Madolche Chateau
                    62681049, // Dizzying Winds of Yosen Village
                    9272381,  // Stellarknight Constellar Diamond
                    // Defect 3: BinOp::Or mutually exclusive move branch isolation
                    62173132, // Susurrus of the Sinful Spoils
                    // Defect 4: EFFECT_EXTRA_FUSION_MATERIAL default send-to-GY without explicit SetOperation
                    86758746, // Amazoness Secret Arts
                    17825378, // Predaplant Triantis
                    77693536, // Fullmetalfoes Alkahest
                    // Defect 5: EFFECT_TRAP_ACT_IN_HAND / EFFECT_QP_ACT_IN_NTPHAND field auras vs single self-hand activation
                    37649320, // Paleozoic Opabinia
                    85551711, // Ebon High Magician
                    92107604, // Runick Fountain
                    21593977, // Makyura the Destructor
                    10045474, // Infinite Impermanence
                    // Defect 6: Internal engine compatibility markers SetCode(3682106) / DoubleSnareValidity & SetCode(1082946)
                    67750322, // Skull Meister
                    75286621, // Invoked Mechaba
                    49587034, // Lightforce Sword
                    21208154, // The Wicked Avatar
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                            && lua_prof
                                .resolution_to_zones
                                .iter()
                                .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                        "c{cid} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                    match cid {
                        75500286 | 49885567 | 29765339 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::Banished),
                                (CanonicalZone::Banished, CanonicalZone::Hand),
                            ]),
                            "c{cid} ({}) multi-turn SetLabel(0) -> e:SetLabel(1) state counter must preserve (Banished, Hand): {:?}",
                            card.name,
                            lua_prof
                        ),
                        11961740 => assert_eq!(
                            lua_prof.directed_edges,
                            BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::Banished),
                                (CanonicalZone::OnField, CanonicalZone::GY),
                                (CanonicalZone::Banished, CanonicalZone::Hand),
                            ]),
                            "c11961740 Different Dimension Capsule dynamic SetLabelObject(tc) + e:SetLabel(1) must emit (Deck, Banished), (OnField, GY), and (Banished, Hand) without (OnField, Hand): {:?}",
                            lua_prof
                        ),
                        16475472 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(
                                        CanonicalZone::OnField,
                                        CanonicalZone::Banished
                                    )]),
                            "c16475472 Lesser Fiend EFFECT_BATTLE_DESTROY_REDIRECT must emit (OnField, Banished) without aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        89567993 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(
                                        CanonicalZone::OnField,
                                        CanonicalZone::Deck
                                    )]),
                            "c89567993 Amazoness Trainee EFFECT_BATTLE_DESTROY_REDIRECT must emit (OnField, Deck) without aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        13076804 | 32134638 | 43147039 => assert!(
                            !lua_prof
                                .aura_scope_zones
                                .contains(&CanonicalZone::Banished)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                            "c{cid} ({}) EFFECT_BATTLE_DESTROY_REDIRECT must emit (OnField, Banished) without polluting Banished into aura_scope_zones: {:?}",
                            card.name,
                            lua_prof
                        ),
                        96676583 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                                && !lua_prof
                                    .aura_scope_zones
                                    .contains(&CanonicalZone::Banished)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                            "c96676583 Maliss <P> Chessy Cat EFFECT_TYPE_FIELD EFFECT_BATTLE_DESTROY_REDIRECT must emit (OnField, Banished) without OnField/Banished aura leak: {:?}",
                            lua_prof
                        ),
                        32933942 | 69937550 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.all_zones == BTreeSet::from([CanonicalZone::OnField])
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(
                                        CanonicalZone::OnField,
                                        CanonicalZone::OnField
                                    )]),
                            "c{cid} ({}) EFFECT_TO_GRAVE_REDIRECT_CB must emit exact (OnField, OnField) without aura_scope_zones: {:?}",
                            card.name,
                            lua_prof
                        ),
                        17601919 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                            "c17601919 Pumprincess EFFECT_TO_GRAVE_REDIRECT_CB must emit (OnField, OnField): {:?}",
                            lua_prof
                        ),
                        14001430 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::GY, CanonicalZone::Deck),
                                        (CanonicalZone::GY, CanonicalZone::Hand),
                                    ]),
                            "c14001430 Madolche Chateau dynamic EFFECT_TO_DECK_REDIRECT in EFFECT_SEND_REPLACE must emit (GY, Deck) and (GY, Hand) without Hand aura or (Deck, Hand): {:?}",
                            lua_prof
                        ),
                        62681049 => assert!(
                            lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.directed_edges
                                    == BTreeSet::from([(
                                        CanonicalZone::OnField,
                                        CanonicalZone::Deck
                                    )]),
                            "c62681049 Dizzying Winds field EFFECT_TO_HAND_REDIRECT (MZONE -> DECKSHF) must record Hand in all_zones, emit (OnField, Deck), and leave aura_scope_zones empty: {:?}",
                            lua_prof
                        ),
                        9272381 => assert!(
                            lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && lua_prof.aura_scope_zones
                                    == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::GY])
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                            "c9272381 Stellarknight Constellar Diamond EFFECT_CANNOT_TO_GRAVE / EFFECT_CANNOT_DISCARD_DECK + EFFECT_TO_HAND_REDIRECT must record Hand & GY in all_zones, emit (GY, Banished), and keep aura_scope_zones == {{Deck, GY}}: {:?}",
                            lua_prof
                        ),
                        62173132 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::Deck)
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::Deck)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::OnField, CanonicalZone::ExtraDeck),
                                        (CanonicalZone::OnField, CanonicalZone::Hand),
                                        (CanonicalZone::GY, CanonicalZone::OnField),
                                        (CanonicalZone::Banished, CanonicalZone::OnField),
                                    ]),
                            "c62173132 Susurrus of the Sinful Spoils BinOp::Or SendtoDeck/SendtoHand alternatives must not bleed Deck/ExtraDeck into Hand: {:?}",
                            lua_prof
                        ),
                        86758746 => assert!(
                            !lua_prof
                                .aura_scope_zones
                                .contains(&CanonicalZone::ExtraDeck)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                            "c86758746 Amazoness Secret Arts EFFECT_EXTRA_FUSION_MATERIAL without SetOperation must emit (ExtraDeck, GY) without ExtraDeck aura leak: {:?}",
                            lua_prof
                        ),
                        17825378 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c17825378 Predaplant Triantis EFFECT_EXTRA_FUSION_MATERIAL (LOCATION_PZONE) must emit (OnField, GY) without OnField aura leak: {:?}",
                            lua_prof
                        ),
                        77693536 => assert!(
                            lua_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c77693536 Fullmetalfoes Alkahest EFFECT_EXTRA_FUSION_MATERIAL (LOCATION_SZONE) must emit (OnField, GY): {:?}",
                            lua_prof
                        ),
                        37649320 | 92107604 => assert!(
                            lua_prof.self_activate_ranges.is_empty()
                                && lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::Hand),
                            "c{cid} ({}) field aura EFFECT_TRAP_ACT_IN_HAND / EFFECT_QP_ACT_IN_NTPHAND must not pollute self_activate_ranges with Hand: {:?}",
                            card.name,
                            lua_prof
                        ),
                        85551711 | 21593977 => assert!(
                            lua_prof.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::Hand),
                            "c{cid} ({}) field aura hand-activation grant must keep self_activate_ranges={{GY}} without Hand: {:?}",
                            card.name,
                            lua_prof
                        ),
                        10045474 => assert!(
                            lua_prof.self_activate_ranges
                                == BTreeSet::from([CanonicalZone::Hand]),
                            "c10045474 Infinite Impermanence single self EFFECT_TRAP_ACT_IN_HAND must record Hand in self_activate_ranges: {:?}",
                            lua_prof
                        ),
                        67750322 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.self_activate_ranges
                                    == BTreeSet::from([CanonicalZone::Hand]),
                            "c67750322 Skull Meister SetCode(3682106) must be ignored and not fabricate Hand in aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        75286621 => assert!(
                            lua_prof.aura_scope_zones.is_empty(),
                            "c75286621 Invoked Mechaba aux.DoubleSnareValidity(c, LOCATION_MZONE) must be ignored and not fabricate OnField in aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        49587034 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::OnField)
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::Hand, CanonicalZone::Banished),
                                        (CanonicalZone::Banished, CanonicalZone::Hand),
                                    ]),
                            "c49587034 Lightforce Sword SetCode(1082946) Pyro Clock hook must be ignored and not fabricate OnField or (OnField, Hand): {:?}",
                            lua_prof
                        ),
                        21208154 => assert!(
                            lua_prof.directed_edges
                                == BTreeSet::from([
                                    (CanonicalZone::Hand, CanonicalZone::OnField),
                                    (CanonicalZone::OnField, CanonicalZone::GY),
                                ]),
                            "c21208154 The Wicked Avatar SetCode(1082946) Pyro Clock hook must be ignored without extra transitions: {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Synthetic AST probes for EFFECT_REMOVE_REDIRECT (single + LOC_ALL floodgate) & BinOp::Or failure-guard preservation:
                let dummy_rm_redir_card = make_sample_card(
                    99990061,
                    "Synthetic Remove Redirect & Or Failure Guard Probe",
                    ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::MONSTER,
                    "Sample text.",
                );
                let single_rm_redir_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_SINGLE)
                        e1:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
                        e1:SetRange(LOCATION_GRAVE)
                        e1:SetCode(EFFECT_REMOVE_REDIRECT)
                        e1:SetValue(LOCATION_HAND)
                        c:RegisterEffect(e1)
                    end
                "#;
                let single_rm_prof =
                    analyze_lua_script(single_rm_redir_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    single_rm_prof.aura_scope_zones.is_empty()
                        && single_rm_prof.self_activate_ranges.is_empty()
                        && single_rm_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Hand)]),
                    "Single EFFECT_REMOVE_REDIRECT in LOCATION_GRAVE must emit (GY, Hand) without polluting aura_scope_zones or self_activate_ranges: {:?}",
                    single_rm_prof
                );

                let field_rm_redir_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_FIELD)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetTargetRange(0xff,0xff)
                        e1:SetCode(EFFECT_REMOVE_REDIRECT)
                        e1:SetValue(LOCATION_DECKSHF)
                        c:RegisterEffect(e1)
                    end
                "#;
                let field_rm_prof =
                    analyze_lua_script(field_rm_redir_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    field_rm_prof.all_zones.contains(&CanonicalZone::Banished)
                        && field_rm_prof
                            .aura_scope_zones
                            .contains(&CanonicalZone::Banished)
                        && field_rm_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::Banished, CanonicalZone::Deck)]),
                    "Field EFFECT_REMOVE_REDIRECT with LOC_ALL target_range must fall back to Banished -> Deck: {:?}",
                    field_rm_prof
                );

                let or_fail_guard_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOGRAVE+CATEGORY_TOHAND)
                        e1:SetType(EFFECT_TYPE_IGNITION)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local tc=Duel.SelectMatchingCard(tp,Card.IsAbleToGrave,tp,LOCATION_DECK,0,1,1,nil):GetFirst()
                        if not tc or Duel.SendtoGrave(tc,REASON_EFFECT)==0 or not tc:IsLocation(LOCATION_GRAVE) then return end
                        Duel.SendtoHand(tc,nil,REASON_EFFECT)
                    end
                "#;
                let or_fail_prof =
                    analyze_lua_script(or_fail_guard_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert_eq!(
                    or_fail_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Deck, CanonicalZone::GY),
                        (CanonicalZone::GY, CanonicalZone::Hand),
                    ]),
                    "Early-return failure guard `Duel.SendtoGrave(tc)==0 or ...` must preserve post-move GY location for subsequent SendtoHand(tc): {:?}",
                    or_fail_prof
                );

                // Round 22: Post-event SetTargetCard zones, extra/hand material extensions, Extra Deck material modifiers,
                // EFFECT_TYPE_GRANT non-aura remapping, EFFECT_DECREASE_TRIBUTE(_SET), and SetTargetRange tg_fn intersection:
                for cid in [
                    // Defect 1: Post-event SetTargetCard target_zones & chain_target_src_zones
                    17462320u32, // Realm Elegy
                    24557335,    // Tenyi Spirit - Shthana
                    57134592,    // Salamangreat Raging Phoenix
                    80627281,    // Marincess Snow
                    // Defect 2a: EFFECT_EXTRA_MATERIAL / EFFECT_SYNCHRO_MAT_FROM_HAND / EFFECT_HAND_SYNCHRO
                    30114823, // Code Generator
                    77189532, // Rokket Coder
                    16684346, // Proxy Horse
                    7594154,  // Zenna's Deceiving Doll Maidens
                    65351555, // Basiltrice, Familiar of the Evil Eye
                    71818935, // Moon of the Closed Heaven
                    16449363, // Scrap Synchron
                    97682931, // Revolution Synchron
                    55863245, // Tatsunoko
                    67489919, // Mecha Phantom Beast Blue Impala
                    // Defect 2b: Extra Deck material modifiers & EFFECT_SYNCHRO_MATERIAL_CUSTOM restriction helper
                    35871958, // Ghostrick Festival
                    98127546, // Underworld Goddess of the Closed World
                    45852939, // Eclipse Twins
                    54498517, // Gigantic Spright
                    31603289, // Cupsy★Yummy Way
                    8173184,  // Repair Genex Controller
                    // Defect 3: EFFECT_TYPE_GRANT non-aura wrapper & dynamic label_object_idx remapping
                    74652966, // Code of Soul
                    16849715, // The Weather Thundery Canvas
                    54178659, // The Weather Painter Rainbow
                    62753201, // Borrel Cooling
                    // Defect 4: EFFECT_DECREASE_TRIBUTE / EFFECT_DECREASE_TRIBUTE_SET
                    4756629,  // Evilswarm Kerykeion
                    78358521, // Constellar Sombre
                    37694547, // Geartown
                    86489182, // Simorgh, Bird of Ancestry
                    92223430, // Elborz, the Sacred Lands of Simorgh
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    match cid {
                        17462320 => assert!(
                            lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.resolution_from_zones
                                    == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::GY])
                                && lua_prof.directed_edges
                                    == BTreeSet::from([
                                        (CanonicalZone::Deck, CanonicalZone::Hand),
                                        (CanonicalZone::GY, CanonicalZone::Banished),
                                        (CanonicalZone::GY, CanonicalZone::Hand),
                                    ]),
                            "c17462320 Realm Elegy EVENT_DESTROYED SetTargetCard must resolve Tg=[GY], ResFrom=[Deck, GY], and (GY, Hand) without OnField: {:?}",
                            lua_prof
                        ),
                        24557335 => assert!(
                            lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                            "c24557335 Tenyi Spirit - Shthana EVENT_DESTROYED SetTargetCard must resolve Tg=[GY] and (GY, OnField): {:?}",
                            lua_prof
                        ),
                        57134592 | 80627281 => assert!(
                            lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.all_zones.contains(&CanonicalZone::GY),
                            "c{cid} ({}) EVENT_DESTROYED SetTargetCard must resolve Tg=[GY] and record GY in all_zones: {:?}",
                            card.name,
                            lua_prof
                        ),
                        30114823 | 77189532 | 16684346 | 16449363 | 97682931 | 55863245
                        | 67489919 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                                && !lua_prof.self_activate_ranges.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                            "c{cid} ({}) hand material extension must emit (Hand, GY) without Hand aura/self-range leak: {:?}",
                            card.name,
                            lua_prof
                        ),
                        7594154 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                            "c7594154 Zenna's Deceiving Doll Maidens EFFECT_EXTRA_MATERIAL on Extra must emit (Hand, GY) without ExtraDeck/Hand aura leak: {:?}",
                            lua_prof
                        ),
                        65351555 | 71818935 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c{cid} ({}) field EFFECT_EXTRA_MATERIAL must emit (OnField, GY): {:?}",
                            card.name,
                            lua_prof
                        ),
                        35871958 | 98127546 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)
                                && !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                            "c{cid} ({}) EFFECT_EXTRA_MATERIAL in LOCATION_EXTRA must emit (OnField, GY) without ExtraDeck fabrication: {:?}",
                            card.name,
                            lua_prof
                        ),
                        45852939 | 54498517 | 31603289 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)
                                && lua_prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                                && (cid == 31603289
                                    || !lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck)),
                            "c{cid} ({}) EFFECT_XYZ_LEVEL / EFFECT_SYNCHRO_LEVEL in LOCATION_EXTRA must scope to OnField without ExtraDeck aura leak: {:?}",
                            card.name,
                            lua_prof
                        ),
                        8173184 => assert!(
                            lua_prof.aura_scope_zones == BTreeSet::from([CanonicalZone::ExtraDeck]),
                            "c8173184 Repair Genex Controller internal EFFECT_SYNCHRO_MATERIAL_CUSTOM restriction helper must not fabricate Hand or OnField in aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        74652966 => assert!(
                            lua_prof.aura_scope_zones.is_empty()
                                && lua_prof.all_zones.contains(&CanonicalZone::ExtraDeck),
                            "c74652966 Code of Soul dynamic EFFECT_TYPE_GRANT -> EFFECT_SPSUMMON_PROC must preserve label_object_idx and not leak ExtraDeck into aura_scope_zones: {:?}",
                            lua_prof
                        ),
                        16849715 | 54178659 | 62753201 => assert!(
                            lua_prof.aura_scope_zones.is_empty(),
                            "c{cid} ({}) EFFECT_TYPE_GRANT for activated EFFECT_TYPE_QUICK_O must not leak OnField into aura_scope_zones: {:?}",
                            card.name,
                            lua_prof
                        ),
                        4756629 | 78358521 | 37694547 | 92223430 => assert!(
                            !lua_prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::Hand)
                                && lua_prof.all_zones.contains(&CanonicalZone::OnField),
                            "c{cid} ({}) EFFECT_DECREASE_TRIBUTE(_SET) must record Hand/OnField without polluting aura_scope_zones with Hand: {:?}",
                            card.name,
                            lua_prof
                        ),
                        86489182 => assert!(
                            lua_prof.aura_scope_zones == BTreeSet::from([CanonicalZone::Hand])
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                            "c86489182 Simorgh, Bird of Ancestry EFFECT_DECREASE_TRIBUTE(_SET) must emit (Hand, OnField) while preserving e1/e2 Normal-Monster-in-hand aura: {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Synthetic AST probes for Xyz EFFECT_EXTRA_MATERIAL (SUMMON_TYPE_XYZ -> XyzMaterial) & EVENT_RELEASE/EVENT_DISCARD SetTargetCard:
                let xyz_extra_mat_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_FIELD)
                        e1:SetCode(EFFECT_EXTRA_MATERIAL)
                        e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
                        e1:SetRange(LOCATION_SZONE)
                        e1:SetTargetRange(1,0)
                        e1:SetValue(s.extraval)
                        c:RegisterEffect(e1)
                    end
                    function s.extraval(chk,summon_type,e,...)
                        if chk==0 then
                            local tp,sc=...
                            if summon_type~=SUMMON_TYPE_XYZ then return Group.CreateGroup() end
                            return Duel.GetMatchingGroup(Card.IsFaceup,tp,LOCATION_SZONE,0,nil)
                        end
                    end
                "#;
                let xyz_extra_mat_prof =
                    analyze_lua_script(xyz_extra_mat_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    xyz_extra_mat_prof.aura_scope_zones.is_empty()
                        && xyz_extra_mat_prof.directed_edges
                            == BTreeSet::from([(
                                CanonicalZone::OnField,
                                CanonicalZone::XyzMaterial
                            )]),
                    "Xyz EFFECT_EXTRA_MATERIAL checking SUMMON_TYPE_XYZ must emit (OnField, XyzMaterial) without aura leak: {:?}",
                    xyz_extra_mat_prof
                );

                let rel_disc_stc_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND)
                        e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_O)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET+EFFECT_FLAG_DELAY)
                        e1:SetCode(EVENT_RELEASE)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetTarget(s.thtg)
                        e1:SetOperation(s.thop)
                        c:RegisterEffect(e1)
                        local e2=e1:Clone()
                        e2:SetCode(EVENT_DISCARD)
                        c:RegisterEffect(e2)
                    end
                    function s.filter(c,e)
                        return c:IsPreviousLocation(LOCATION_MZONE|LOCATION_HAND) and c:IsCanBeEffectTarget(e) and c:IsAbleToHand()
                    end
                    function s.thtg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        if chkc then return eg:IsContains(chkc) and s.filter(chkc,e) end
                        if chk==0 then return eg:IsExists(s.filter,1,nil,e) end
                        local g=eg:FilterSelect(tp,s.filter,1,1,nil,e)
                        Duel.SetTargetCard(g)
                    end
                    function s.thop(e,tp,eg,ep,ev,re,r,rp)
                        local tc=Duel.GetFirstTarget()
                        if tc:IsRelateToEffect(e) then
                            Duel.SendtoHand(tc,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let rel_disc_prof =
                    analyze_lua_script(rel_disc_stc_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    rel_disc_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                        && rel_disc_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Hand)]),
                    "EVENT_RELEASE / EVENT_DISCARD SetTargetCard with IsPreviousLocation must resolve TargetZones=[GY] and (GY, Hand): {:?}",
                    rel_disc_prof
                );

                // Round 23: Self-handler IsLocation isolation in SetTargetCard, Pendulum defensive LEAVE_GRAVE suppression,
                // persistent SetCardTarget / transitive LabelObject sibling resolution, and ungated GetMaterial() GY grounding:
                for cid in [
                    72705654u32, // Tachyon Cloudragon (Defect 1: self c:IsLocation(LOCATION_GRAVE) in tg_fn must not leak into SetTargetCard target_zones)
                    58707981, // Disablaster the Negation Fortress (Defect 2: Pendulum EVENT_DESTROYED PZONE MoveToField with defensive LEAVE_GRAVE)
                    5148778, // Starving Venom Wing Dragon (Defect 2: Pendulum EVENT_DESTROYED PZONE MoveToField with inline defensive LEAVE_GRAVE)
                    96227613, // Supreme King Gate Zero (Defect 2: Pendulum EVENT_DESTROYED PZONE MoveToField with e:GetHandler():IsLocation(LOCATION_GRAVE))
                    71398055, // D/D/D/D Dimensional King Arc Crisis (Defect 2 reference: Pendulum EVENT_DESTROYED PZONE MoveToField)
                    44046281, // Dimension Gate (Defect 3: SetCardTarget + Remove -> GetFirstCardTarget revival from Banished, not GY)
                    94303232, // Prevention Star (Defect 3: SetLabelObject + SetCardTarget on MZONE -> e:GetLabelObject():GetLabelObject() banish from OnField, not GY)
                    39261576, // Particle Fusion (Defect 4: tc:GetMaterial() SetTargetCard resolves target_zones={GY} without EFFECT_MATERIAL_CHECK)
                ] {
                    let card = index.get_card(cid).expect("card in index");
                    let lua_prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &lua_prof);
                    assert!(
                        lua_prof
                            .resolution_from_zones
                            .iter()
                            .all(|&fz| lua_prof.directed_edges.iter().any(|&(f, _)| f == fz))
                            && lua_prof
                                .resolution_to_zones
                                .iter()
                                .all(|&tz| lua_prof.directed_edges.iter().any(|&(_, t)| t == tz)),
                        "c{cid} ({}) must have zero orphaned zones in resolution_from_zones or resolution_to_zones: {:?}",
                        card.name,
                        lua_prof
                    );
                    match cid {
                        72705654 => assert!(
                            lua_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                                && lua_prof.self_activate_ranges
                                    == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY])
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Hand, CanonicalZone::XyzMaterial))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::XyzMaterial)),
                            "c72705654 Tachyon Cloudragon must keep target_zones={{OnField}} without leaking self GY check: {:?}",
                            lua_prof
                        ),
                        58707981 => assert!(
                            !lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && lua_prof.self_activate_ranges
                                    == BTreeSet::from([CanonicalZone::Hand])
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                            "c58707981 Disablaster the Negation Fortress defensive LEAVE_GRAVE must not fabricate GY anywhere: {:?}",
                            lua_prof
                        ),
                        5148778 | 96227613 => assert!(
                            !lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                            "c{cid} ({}) Pendulum EVENT_DESTROYED PZONE placement must not fabricate GY in self_activate_ranges, resolution_from_zones, or (GY, OnField): {:?}",
                            card.name,
                            lua_prof
                        ),
                        71398055 => assert!(
                            !lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::OnField)),
                            "c71398055 D/D/D/D Dimensional King Arc Crisis must keep Contact Fusion (GY, Banished) and PZONE (OnField, OnField) without fabricating SelfRange GY or (GY, OnField): {:?}",
                            lua_prof
                        ),
                        44046281 => assert!(
                            lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .resolution_from_zones
                                    .contains(&CanonicalZone::Banished)
                                && !lua_prof.resolution_from_zones.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::Banished, CanonicalZone::OnField))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                            "c44046281 Dimension Gate GetFirstCardTarget revival must emit (Banished, OnField) without fabricating (GY, OnField): {:?}",
                            lua_prof
                        ),
                        94303232 => assert!(
                            lua_prof.self_activate_ranges.contains(&CanonicalZone::GY)
                                && lua_prof.resolution_from_zones
                                    == BTreeSet::from([CanonicalZone::OnField])
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                            "c94303232 Prevention Star e:GetLabelObject():GetLabelObject() + IsHasCardTarget must emit (OnField, Banished) without fabricating (GY, Banished): {:?}",
                            lua_prof
                        ),
                        39261576 => assert!(
                            lua_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.self_activate_ranges
                                    == BTreeSet::from([CanonicalZone::GY])
                                && lua_prof.cost_zones
                                    == BTreeSet::from([
                                        CanonicalZone::GY,
                                        CanonicalZone::Banished,
                                    ])
                                && lua_prof.all_zones.contains(&CanonicalZone::GY)
                                && lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                                && !lua_prof
                                    .directed_edges
                                    .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                            "c39261576 Particle Fusion EVENT_CUSTOM GY cost + tc:GetMaterial() SetTargetCard must resolve self_activate_ranges={{GY}}, cost_zones={{GY, Banished}}, target_zones={{GY}}, and (GY, Banished) without (OnField, Banished): {:?}",
                            lua_prof
                        ),
                        _ => {}
                    }
                }

                // Synthetic AST probes for Round 23 invariants:
                // (a) Self Card.IsOnField / IsInMainMZone / IsLocation in tg_fn must not pollute SetTargetCard target_zones, while ungated GetMaterial() resolves to GY
                let self_stc_mat_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_TOHAND)
                        e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET+EFFECT_FLAG_DELAY)
                        e1:SetCode(EVENT_LEAVE_FIELD)
                        e1:SetCondition(function(e) return e:GetHandler():IsLocation(LOCATION_GRAVE) end)
                        e1:SetTarget(s.tg)
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        local c=e:GetHandler()
                        local mat=c:GetMaterial()
                        if chkc then return mat:IsContains(chkc) end
                        if chk==0 then return not Card.IsOnField(c) and not c:IsInMainMZone() and mat:IsExists(Card.IsAbleToHand,1,nil) end
                        local g=mat:FilterSelect(tp,Card.IsAbleToHand,1,1,nil)
                        Duel.SetTargetCard(g)
                        if c:IsLocation(LOCATION_REMOVED) then
                            Duel.SetOperationInfo(0,CATEGORY_TOHAND,g,1,tp,0)
                        end
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp)
                        local tc=Duel.GetFirstTarget()
                        if tc and tc:IsRelateToEffect(e) then
                            Duel.SendtoHand(tc,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let self_stc_mat_prof =
                    analyze_lua_script(self_stc_mat_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    self_stc_mat_prof.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                        && self_stc_mat_prof.target_zones == BTreeSet::from([CanonicalZone::GY])
                        && self_stc_mat_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Hand)]),
                    "Self IsOnField/IsInMainMZone/IsLocation(REMOVED) in tg_fn must not leak OnField/Banished into GetMaterial() SetTargetCard target_zones: {:?}",
                    self_stc_mat_prof
                );

                // (b) Pendulum Monster on EVENT_BATTLE_DESTROYED / EVENT_RELEASE without IsPreviousLocation and with defensive LEAVE_GRAVE must emit only (OnField, OnField)
                let dummy_pend_card = make_sample_card(
                    99990062,
                    "Synthetic Pendulum Defensive LeaveGrave Probe",
                    ygo_psct_core::types::CardType::MONSTER
                        | ygo_psct_core::types::CardType::EFFECT
                        | ygo_psct_core::types::CardType::PENDULUM,
                    "Sample text.",
                );
                let pend_leave_grave_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                        e1:SetCode(EVENT_BATTLE_DESTROYED)
                        e1:SetTarget(s.pentg)
                        e1:SetOperation(s.penop)
                        c:RegisterEffect(e1)
                        local e2=e1:Clone()
                        e2:SetCode(EVENT_RELEASE)
                        c:RegisterEffect(e2)
                    end
                    function s.pentg(e,tp,eg,ep,ev,re,r,rp,chk)
                        if chk==0 then return Duel.CheckPendulumZones(tp) end
                        local c=e:GetHandler()
                        if c:IsLocation(LOCATION_GRAVE) then
                            Duel.SetOperationInfo(0,CATEGORY_LEAVE_GRAVE,c,1,tp,0)
                        end
                    end
                    function s.penop(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        if c:IsRelateToEffect(e) then
                            Duel.MoveToField(c,tp,tp,LOCATION_PZONE,POS_FACEUP,true)
                        end
                    end
                "#;
                let pend_lg_prof =
                    analyze_lua_script(pend_leave_grave_lua, &dummy_pend_card, &global_libs)
                        .unwrap();
                assert!(
                    !pend_lg_prof.all_zones.contains(&CanonicalZone::GY)
                        && pend_lg_prof.self_activate_ranges.is_empty()
                        && pend_lg_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::OnField)]),
                    "Pendulum EVENT_BATTLE_DESTROYED / EVENT_RELEASE with defensive LEAVE_GRAVE must not fabricate GY: {:?}",
                    pend_lg_prof
                );

                // (c) Transitive SetLabelObject chain + SetCardTarget -> GetCardTarget() non-self movement from GY range without fabricating (GY, Dest)
                let sib_card_target_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetTarget(s.tg1)
                        e1:SetOperation(s.op1)
                        c:RegisterEffect(e1)
                        local e2=Effect.CreateEffect(c)
                        e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS)
                        e2:SetCode(EVENT_LEAVE_FIELD_P)
                        e2:SetLabelObject(e1)
                        c:RegisterEffect(e2)
                        local e3=Effect.CreateEffect(c)
                        e3:SetCategory(CATEGORY_TOHAND)
                        e3:SetType(EFFECT_TYPE_IGNITION)
                        e3:SetRange(LOCATION_GRAVE)
                        e3:SetLabelObject(e2)
                        e3:SetOperation(s.op3)
                        c:RegisterEffect(e3)
                    end
                    function s.tg1(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                        if chkc then return chkc:IsLocation(LOCATION_MZONE) end
                        if chk==0 then return Duel.IsExistingTarget(Card.IsFaceup,tp,LOCATION_MZONE,LOCATION_MZONE,1,nil) end
                        Duel.SelectTarget(tp,Card.IsFaceup,tp,LOCATION_MZONE,LOCATION_MZONE,1,1,nil)
                    end
                    function s.op1(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        local tc=Duel.GetFirstTarget()
                        if c:IsRelateToEffect(e) and tc and tc:IsRelateToEffect(e) then
                            e:SetLabelObject(tc)
                            c:SetCardTarget(tc)
                        end
                    end
                    function s.op3(e,tp,eg,ep,ev,re,r,rp)
                        local g=e:GetHandler():GetCardTarget()
                        if #g>0 then
                            Duel.SendtoHand(g,nil,REASON_EFFECT)
                        end
                    end
                "#;
                let sib_ct_prof =
                    analyze_lua_script(sib_card_target_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    sib_ct_prof.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                        && sib_ct_prof.resolution_from_zones
                            == BTreeSet::from([CanonicalZone::OnField])
                        && sib_ct_prof.directed_edges
                            == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Hand)]),
                    "Persistent SetCardTarget -> GetCardTarget() in GY Ignition effect must emit (OnField, Hand) without fabricating (GY, Hand): {:?}",
                    sib_ct_prof
                );

                // While-loop GetFirst/GetNext element movement must update parent group g for delayed SetLabelObject(g)
                let while_loop_delayed_lua = r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_SPECIAL_SUMMON)
                        e1:SetType(EFFECT_TYPE_ACTIVATE)
                        e1:SetCode(EVENT_FREE_CHAIN)
                        e1:SetOperation(s.activate)
                        c:RegisterEffect(e1)
                    end
                    function s.activate(e,tp,eg,ep,ev,re,r,rp)
                        local g=Duel.SelectMatchingCard(tp,aux.TRUE,tp,LOCATION_DECK,0,2,2,nil)
                        local tc=g:GetFirst()
                        while tc do
                            Duel.SpecialSummonStep(tc,0,tp,tp,false,false,POS_FACEUP)
                            tc=g:GetNext()
                        end
                        Duel.SpecialSummonComplete()
                        g:KeepAlive()
                        local e1=Effect.CreateEffect(e:GetHandler())
                        e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
                        e1:SetCode(EVENT_PHASE+PHASE_END)
                        e1:SetLabelObject(g)
                        e1:SetOperation(s.desop)
                        Duel.RegisterEffect(e1,tp)
                    end
                    function s.desop(e,tp,eg,ep,ev,re,r,rp)
                        local g=e:GetLabelObject()
                        Duel.Destroy(g,REASON_EFFECT)
                    end
                "#;
                let while_prof =
                    analyze_lua_script(while_loop_delayed_lua, &dummy_rm_redir_card, &global_libs)
                        .unwrap();
                assert!(
                    while_prof.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField])
                        && while_prof.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::OnField),
                                (CanonicalZone::OnField, CanonicalZone::GY),
                            ]),
                    "While-loop GetFirst/GetNext SpecialSummonStep + SetLabelObject(g) must emit (Deck, OnField) and (OnField, GY) without stale (Deck, GY): {:?}",
                    while_prof
                );

                // Round 24: Post-move cursor/group/cost/self tracking, passive tax/floodgate exclusion,
                // multi-target controller preservation, and EFFECT_CHAIN_MATERIAL invariants.
                let read_lua_prof = |cid: u32| -> CardZoneProfile {
                    let card = index.get_card(cid).expect("card in index");
                    let prof = official_lua_profile(card);
                    assert_directed_edge_sources_grounded(cid, &card.name, &prof);
                    prof
                };

                // Defect 1(1): Non-loop cursor SpecialSummonStep + AddCard(c) / SetLabelObject(g)
                let gamma_prof = read_lua_prof(38814750);
                assert_eq!(
                    gamma_prof.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Hand, CanonicalZone::OnField),
                        (CanonicalZone::Deck, CanonicalZone::OnField),
                        (CanonicalZone::GY, CanonicalZone::OnField),
                        (CanonicalZone::OnField, CanonicalZone::GY),
                        (CanonicalZone::OnField, CanonicalZone::Banished),
                    ]),
                    "c38814750 PSY-Framegear Gamma End Phase banish must not fabricate stale (Hand|Deck|GY, Banished): {:?}",
                    gamma_prof
                );
                for (rescue_id, end_dst) in [
                    (50485594u32, CanonicalZone::GY),    // Rescue Hamster
                    (85138716, CanonicalZone::GY),       // Rescue Rabbit
                    (56240989, CanonicalZone::Banished), // Evoltile Casinerio
                ] {
                    let prof = read_lua_prof(rescue_id);
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                            && prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, end_dst))
                            && !prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, end_dst)),
                        "c{rescue_id} non-loop GetFirst/GetNext SpecialSummonStep must update parent group to OnField without stale (Deck, {end_dst:?}): {:?}",
                        prof
                    );
                }

                // Defect 1(3): REASON_COST SendtoGrave(g) in tg_fn updates g before SetTargetCard(g)
                let snw_prof = read_lua_prof(16719140);
                assert!(
                    snw_prof.cost_zones
                        == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::GY])
                        && snw_prof.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::Deck, CanonicalZone::GY),
                                (CanonicalZone::GY, CanonicalZone::OnField),
                                (CanonicalZone::OnField, CanonicalZone::GY),
                            ]),
                    "c16719140 Subterror Nemesis Warrior SendtoGrave(g, REASON_COST) + SetTargetCard(g) must pair (GY, OnField) without stale (Deck, OnField): {:?}",
                    snw_prof
                );

                // Defect 1(4): Cross-callback Cost.SelfBanish updates c's zone before op_fn SpecialSummon(c)
                let ulka_prof = read_lua_prof(49109013);
                assert!(
                    ulka_prof.cost_zones
                        == BTreeSet::from([
                            CanonicalZone::Hand,
                            CanonicalZone::GY,
                            CanonicalZone::Banished,
                        ])
                        && ulka_prof.directed_edges
                            == BTreeSet::from([
                                (CanonicalZone::Hand, CanonicalZone::Banished),
                                (CanonicalZone::GY, CanonicalZone::Banished),
                                (CanonicalZone::GY, CanonicalZone::OnField),
                                (CanonicalZone::Banished, CanonicalZone::OnField),
                            ]),
                    "c49109013 Doomstar Ulka Cost.SelfBanish + SpecialSummon(c) must emit (Banished, OnField) without pre-cost (Hand, OnField): {:?}",
                    ulka_prof
                );

                // Defect 2(1): Passive tax effects must not populate cost_zones
                for tax_id in [
                    44716890u32, // Toll Hike
                    93053159,    // Alba System Dogmatikalamity
                    52481437,    // Super Express Bullet Train
                    56790702,    // D.D. Assault Carrier
                    94568601,    // Tyrant Dragon
                    16762927,    // Gravekeeper's Servant
                    42035044,    // Panther Warrior
                    82199284,    // Mist Valley Falcon
                    37869028,    // Hydra Viper
                ] {
                    let prof = read_lua_prof(tax_id);
                    assert!(
                        prof.cost_zones.is_empty(),
                        "c{tax_id} passive tax effect must not fabricate activation cost_zones: {:?}",
                        prof
                    );
                    if tax_id == 44716890 {
                        assert_eq!(
                            prof.directed_edges,
                            BTreeSet::from([(CanonicalZone::Hand, CanonicalZone::GY)]),
                            "c44716890 Toll Hike passive attack tax must route Hand -> GY as resolution transition: {:?}",
                            prof
                        );
                    } else if tax_id == 93053159 {
                        assert!(
                            prof.directed_edges
                                .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                            "c93053159 Alba System Dogmatikalamity must preserve ExtraDeck -> GY: {:?}",
                            prof
                        );
                    }
                }
                let tantrum = read_lua_prof(38318146);
                assert!(
                    tantrum.cost_zones
                        == BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY])
                        && tantrum
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::GY)),
                    "c38318146 Tyrant's Tantrum must keep activation Tribute cost {{OnField, GY}} while excluding passive EFFECT_ACTIVATE_COST Deck from cost_zones: {:?}",
                    tantrum
                );

                // Defect 2(2): Field EFFECT_LIMIT_SUMMON_PROC floodgate on MZONE (Leo Wizard the Dark Fiend)
                let leo_wizard = read_lua_prof(55423549);
                assert!(
                    leo_wizard.cost_zones.is_empty()
                        && leo_wizard.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && !leo_wizard.self_activate_ranges.contains(&CanonicalZone::Hand)
                        && !leo_wizard
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                    "c55423549 Leo Wizard the Dark Fiend field EFFECT_LIMIT_SUMMON_PROC floodgate must emit AuraScope={{Hand}} without CostZones or (Hand, OnField): {:?}",
                    leo_wizard
                );

                // Defect 2(3): Prebound CARD_SPIRIT_ELIMINATION ternary (Beargram)
                let beargram = read_lua_prof(27134209);
                assert!(
                    beargram.cost_zones
                        == BTreeSet::from([
                            CanonicalZone::Hand,
                            CanonicalZone::GY,
                            CanonicalZone::Banished,
                        ])
                        && !beargram
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && beargram
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                        && beargram
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                    "c27134209 Beargram CARD_SPIRIT_ELIMINATION rg1 branch must not leak OnField into cost_zones or (OnField, Banished): {:?}",
                    beargram
                );

                // Defect 2(4): eg-derived trigger cost checked with IsLocation(LOCATION_GRAVE) (The Fountain in the Sky)
                let fountain = read_lua_prof(92223641);
                assert!(
                    fountain.cost_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                        && fountain.directed_edges
                            == BTreeSet::from([(CanonicalZone::GY, CanonicalZone::Banished)]),
                    "c92223641 The Fountain in the Sky eg-derived GY banish cost must emit CostZones={{GY, Banished}} and (GY, Banished) without OnField: {:?}",
                    fountain
                );

                // Defect 3(2): SelectUnselectGroup sg:Filter(Card.IsControler, nil, tp) + #rg == 1 (Libromancer Displaced)
                let displaced = read_lua_prof(88083109);
                assert_eq!(
                    displaced.target_controllers,
                    BTreeSet::from([
                        SimpleController::SelfControl,
                        SimpleController::OpponentControl,
                    ]),
                    "c88083109 Libromancer Displaced split-controller rescon must emit {{SelfControl, OpponentControl}}: {:?}",
                    displaced
                );

                // Defect 4(1): EFFECT_CHAIN_MATERIAL material-grant handling
                let shadow_prison = read_lua_prof(81788994);
                assert!(
                    !shadow_prison.all_zones.contains(&CanonicalZone::Hand)
                        && shadow_prison.directed_edges
                            == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::GY)]),
                    "c81788994 Curse of the Shadow Prison EFFECT_CHAIN_MATERIAL opponent field grant must emit only (OnField, GY) without Hand: {:?}",
                    shadow_prison
                );
                let cyber_support = read_lua_prof(58199906);
                assert_eq!(
                    cyber_support.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Hand, CanonicalZone::Banished),
                        (CanonicalZone::GY, CanonicalZone::Banished),
                        (CanonicalZone::OnField, CanonicalZone::Banished),
                    ]),
                    "c58199906 Cybernetic Fusion Support EFFECT_CHAIN_MATERIAL must emit mat -> Banished without cross-pairing -> OnField: {:?}",
                    cyber_support
                );
                let chain_mat = read_lua_prof(39980304);
                assert_eq!(
                    chain_mat.directed_edges,
                    BTreeSet::from([
                        (CanonicalZone::Hand, CanonicalZone::Banished),
                        (CanonicalZone::Deck, CanonicalZone::Banished),
                        (CanonicalZone::GY, CanonicalZone::Banished),
                        (CanonicalZone::OnField, CanonicalZone::Banished),
                        (CanonicalZone::OnField, CanonicalZone::GY),
                    ]),
                    "c39980304 Chain Material EFFECT_CHAIN_MATERIAL must emit mat -> Banished + End Phase (OnField, GY) without cross-pairing -> OnField: {:?}",
                    chain_mat
                );

                // Round 25: EFFECT_COST_REPLACE substitute promotion & aura isolation, EFFECT_DESTROY_REPLACE OnField preservation,
                // delegated SetCode provider attribution, and Synchro.Send material-destination overrides.
                for cost_rep_deck_id in [
                    11642993u32, // S-Force World Sorting
                    29942771,    // Naturia Camellia
                    32353566,    // Witchcrafter Walpurgis
                ] {
                    let prof = read_lua_prof(cost_rep_deck_id);
                    assert!(
                        prof.cost_zones.is_empty()
                            && prof.resolution_from_zones.contains(&CanonicalZone::Deck)
                            && prof.resolution_to_zones.contains(&CanonicalZone::GY)
                            && prof
                                .directed_edges
                                .contains(&(CanonicalZone::Deck, CanonicalZone::GY)),
                        "c{cost_rep_deck_id} EFFECT_COST_REPLACE / Witchcrafter.CreateCostReplaceEffect must promote Deck->GY substitute into resolution with empty cost_zones: {:?}",
                        prof
                    );
                }

                for (des_rep_id, expected_sub_edge) in [
                    (6128460u32, (CanonicalZone::Hand, CanonicalZone::GY)), // Wightbaking
                    (12986807, (CanonicalZone::GY, CanonicalZone::Banished)), // Laval the Greater
                    (14289852, (CanonicalZone::Deck, CanonicalZone::GY)),   // Catapult Zone
                    (77631175, (CanonicalZone::XyzMaterial, CanonicalZone::GY)), // Comics Hero King Arthur
                    (84792926, (CanonicalZone::Deck, CanonicalZone::GY)), // Therion Discolosseum
                    (97648103, (CanonicalZone::GY, CanonicalZone::Banished)), // World Legacy's Heart
                ] {
                    let prof = read_lua_prof(des_rep_id);
                    assert!(
                        prof.all_zones.contains(&CanonicalZone::OnField)
                            && prof.directed_edges.contains(&expected_sub_edge),
                        "c{des_rep_id} EFFECT_DESTROY_REPLACE must preserve protected OnField in all_zones alongside substitute edge {:?}: {:?}",
                        expected_sub_edge,
                        prof
                    );
                }

                for delegated_onfield_gy_id in [
                    33407125u32, // Labrynth Labyrinth
                    16317140,    // Hyper Blaze
                    54828837,    // Cerulean Skyfire
                ] {
                    let prof = read_lua_prof(delegated_onfield_gy_id);
                    assert!(
                        prof.all_zones.contains(&CanonicalZone::GY)
                            && prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                            && prof.resolution_to_zones.contains(&CanonicalZone::GY)
                            && prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                        "c{delegated_onfield_gy_id} delegated SetCode provider must emit OnField -> GY: {:?}",
                        prof
                    );
                }
                let cyberdark_realm = read_lua_prof(64753988);
                assert!(
                    cyberdark_realm.all_zones.contains(&CanonicalZone::GY)
                        && cyberdark_realm
                            .resolution_from_zones
                            .contains(&CanonicalZone::GY)
                        && cyberdark_realm
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::OnField)),
                    "c64753988 Cyberdark Realm EFFECT_CYBERDARK_WORLD must emit GY -> OnField: {:?}",
                    cyberdark_realm
                );
                let elemental_palace = read_lua_prof(61557074);
                assert!(
                    elemental_palace.all_zones.contains(&CanonicalZone::Hand)
                        && elemental_palace.all_zones.contains(&CanonicalZone::GY)
                        && elemental_palace
                            .resolution_from_zones
                            .contains(&CanonicalZone::Deck)
                        && elemental_palace
                            .resolution_to_zones
                            .contains(&CanonicalZone::GY)
                        && elemental_palace
                            .directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::GY)),
                    "c61557074 Palace of the Elemental Lords SetCode(61557074) must record Hand in all_zones and Deck -> GY: {:?}",
                    elemental_palace
                );
                let spirit_elim = read_lua_prof(69832741);
                assert_eq!(
                    spirit_elim.all_zones,
                    BTreeSet::from([
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                        CanonicalZone::OnField,
                    ]),
                    "c69832741 Spirit Elimination dynamic SetCode(id) must emit GY, OnField, Banished in all_zones: {:?}",
                    spirit_elim
                );
                assert!(
                    spirit_elim.aura_scope_zones.is_empty()
                        && spirit_elim
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c69832741 Spirit Elimination dynamic SetCode(id) must emit OnField -> Banished without aura_scope leak: {:?}",
                    spirit_elim
                );

                let tatsunecro = read_lua_prof(3096468);
                assert!(
                    !tatsunecro.all_zones.contains(&CanonicalZone::GY)
                        && !tatsunecro
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                        && tatsunecro.all_zones.contains(&CanonicalZone::Banished)
                        && tatsunecro.all_zones.contains(&CanonicalZone::OnField)
                        && tatsunecro
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                        && tatsunecro
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                    "c3096468 Tatsunecro EFFECT_HAND_SYNCHRO (3096468) must banish Hand and OnField Synchro Materials without emitting GY: {:?}",
                    tatsunecro
                );
                let superfactorial = read_lua_prof(87804365);
                assert!(
                    superfactorial.all_zones.contains(&CanonicalZone::Deck)
                        && superfactorial
                            .resolution_from_zones
                            .contains(&CanonicalZone::OnField)
                        && superfactorial
                            .resolution_to_zones
                            .contains(&CanonicalZone::Deck)
                        && superfactorial
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Deck)),
                    "c87804365 Mathmech Superfactorial Synchro.Send=5 + Duel.SynchroSummon must emit OnField -> Deck: {:?}",
                    superfactorial
                );
                for (send_mode, expected_dst) in [
                    (1u8, CanonicalZone::GY),
                    (2, CanonicalZone::Banished),
                    (3, CanonicalZone::Banished),
                    (4, CanonicalZone::Hand),
                    (5, CanonicalZone::Deck),
                    (6, CanonicalZone::GY),
                ] {
                    let syn_send_src = format!(
                        r#"
                        local s,id=GetID()
                        function s.wrap(cb)
                            return function(e,tp,eg,ep,ev,re,r,rp)
                                local sc=Duel.SelectMatchingCard(tp,nil,tp,LOCATION_EXTRA,0,1,1,nil):GetFirst()
                                local mg=Duel.GetMatchingGroup(nil,tp,LOCATION_MZONE,0,nil)
                                if sc then cb(sc,mg,tp) end
                            end
                        end
                        function s.initial_effect(c)
                            local e1=Effect.CreateEffect(c)
                            e1:SetType(EFFECT_TYPE_ACTIVATE)
                            e1:SetCode(EVENT_FREE_CHAIN)
                            e1:SetOperation(s.wrap(function(sc,g,tp) Synchro.Send={send_mode} Duel.SynchroSummon(tp,sc,nil,g,#g,#g) end))
                            c:RegisterEffect(e1)
                        end
                        "#
                    );
                    let syn_send_prof = analyze_lua_script(
                        &syn_send_src,
                        index.get_card(87804365).unwrap(),
                        &global_libs,
                    )
                    .unwrap();
                    assert!(
                        syn_send_prof.all_zones.contains(&expected_dst)
                            && syn_send_prof
                                .resolution_from_zones
                                .contains(&CanonicalZone::OnField)
                            && syn_send_prof.resolution_to_zones.contains(&expected_dst)
                            && syn_send_prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, expected_dst)),
                        "Synchro.Send={send_mode} must emit (OnField, {expected_dst:?}): {syn_send_prof:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn lua54_zone_ratchet_watermarks_cli_and_html_dashboard_contract() {
        use std::path::PathBuf;
        use ygo_psct_core::types::{CardType, PsctCohort};

        // 1. Structural integrity of LUA_ZONE_DIM_WATERMARKS (9) & LUA_ZONE_ITEM_WATERMARKS (48)
        assert_eq!(LUA_ZONE_DIM_WATERMARKS.len(), 9);
        for (idx, wm) in LUA_ZONE_DIM_WATERMARKS.iter().enumerate() {
            assert_eq!(wm.dim, LuaZoneDim::ALL[idx]);
            assert_eq!(wm.min_exact_cards + wm.max_disagreed_cards, 10_018);
        }
        assert_eq!(LUA_ZONE_ITEM_WATERMARKS.len(), 48);
        for wm in LUA_ZONE_ITEM_WATERMARKS.iter().filter(|w| {
            w.dim == LuaZoneDim::TargetZones && matches!(w.item_key, "Hand" | "Deck" | "ExtraDeck")
        }) {
            assert_eq!(
                (wm.min_tp, wm.max_fn),
                (0, 0),
                "TargetZones::{} must have 0 Lua AST oracle positives (no private-zone target hallucinations)",
                wm.item_key
            );
        }
        for wm in LUA_ZONE_ITEM_WATERMARKS.iter().filter(|w| {
            matches!(w.dim, LuaZoneDim::AllZones | LuaZoneDim::CostZones)
                && w.item_key == "XyzMaterial"
        }) {
            assert_eq!(
                wm.max_fp, 0,
                "{:?}::XyzMaterial must have 0 compiler false positives (all Xyz overlay APIs extracted by Lua AST oracle)",
                wm.dim
            );
        }

        // 2. Verify LuaDimensionWatermark::evaluate & assert_lua_dim_watermark regression panic and tighten detection
        let dim_wm = &LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::TargetZones as usize];
        let ok_metrics = LuaBinaryMetrics {
            tp: dim_wm.min_tp,
            fn_count: dim_wm.max_fn,
            fp: dim_wm.max_fp,
            tn: 65_000,
        };
        assert_lua_dim_watermark(dim_wm, dim_wm.min_exact_cards, 10_018, ok_metrics);

        let reg_eval = dim_wm.evaluate(
            dim_wm.min_exact_cards - 1,
            10_018,
            dim_wm.min_tp,
            dim_wm.max_fn + 1,
            dim_wm.max_fp,
            true,
        );
        assert!(reg_eval.is_regression);
        assert!(!reg_eval.is_tightenable);
        assert_eq!(reg_eval.status_lbl, "REGRESSION");
        assert!(std::panic::catch_unwind(|| {
            assert_lua_dim_watermark(
                dim_wm,
                dim_wm.min_exact_cards - 1,
                10_018,
                LuaBinaryMetrics {
                    tp: dim_wm.min_tp,
                    fn_count: dim_wm.max_fn + 1,
                    fp: dim_wm.max_fp,
                    tn: 65_000,
                },
            );
        })
        .is_err());

        let tight_eval = dim_wm.evaluate(
            dim_wm.min_exact_cards + 2,
            10_018,
            dim_wm.min_tp + 2,
            dim_wm.max_fn - 2,
            dim_wm.max_fp,
            true,
        );
        assert!(!tight_eval.is_regression);
        assert!(tight_eval.is_tightenable);

        // 3. Verify LuaItemWatermark::evaluate & assert_lua_item_watermark
        let item_wm = &LUA_ZONE_ITEM_WATERMARKS[0];
        assert_lua_item_watermark(
            item_wm,
            LuaBinaryMetrics {
                tp: item_wm.min_tp,
                fn_count: item_wm.max_fn,
                fp: item_wm.max_fp,
                tn: 3_000,
            },
        );
        assert!(std::panic::catch_unwind(|| {
            assert_lua_item_watermark(
                item_wm,
                LuaBinaryMetrics {
                    tp: item_wm.min_tp,
                    fn_count: item_wm.max_fn,
                    fp: item_wm.max_fp + 1,
                    tn: 3_000,
                },
            );
        })
        .is_err());

        // 4. Verify CLI argument parsing for --lua-zone, --lua-dim, --lua-dir
        let lua_cli = ReportCliArgs::parse_from_args([
            "oracle-report",
            "--lua-zone",
            "--lua-dim",
            "target",
            "--lua-dir",
            "data/card-scripts",
            "--limit",
            "5",
        ])
        .expect("parse --lua-zone --lua-dim target --lua-dir");
        assert!(lua_cli.lua_zone);
        assert!(lua_cli.is_lua_zone_mode());
        assert_eq!(lua_cli.lua_dim_filter, Some(LuaZoneDim::TargetZones));
        assert_eq!(
            lua_cli.lua_scripts_dir,
            Some(PathBuf::from("data/card-scripts"))
        );
        assert_eq!(lua_cli.limit, 5);

        // 5. Verify aggregate_lua_zone_records, summary markdown, slices markdown, watermarks rust, and HTML dashboard
        let mut p_lua = CardZoneProfile::default();
        p_lua.all_zones.insert(CanonicalZone::GY);
        p_lua.all_zones.insert(CanonicalZone::OnField);
        p_lua.target_zones.insert(CanonicalZone::GY);
        p_lua.target_controllers.insert(SimpleController::Either);
        p_lua
            .directed_edges
            .insert((CanonicalZone::GY, CanonicalZone::OnField));

        let mut p_cmp = p_lua.clone();
        p_cmp.target_zones.clear();
        p_cmp.target_zones.insert(CanonicalZone::OnField);

        let sample_records = vec![
            LuaZoneCardRecord {
                card_id: 786906,
                card_name: "Fateful Hour".to_string(),
                desc: "Target 1 monster that cannot be Normal Summoned/Set in either GY; Special Summon it.".to_string(),
                cohort: PsctCohort::ModernPsct,
                card_type: CardType::TRAP,
                lua_profile: p_lua.clone(),
                compiler_profile: p_cmp,
            },
            LuaZoneCardRecord {
                card_id: 24224830,
                card_name: "Called by the Grave".to_string(),
                desc: "Target 1 monster in your opponent's GY; banish it.".to_string(),
                cohort: PsctCohort::ModernPsct,
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                lua_profile: p_lua.clone(),
                compiler_profile: p_lua,
            },
        ];

        let syn_report = aggregate_lua_zone_records(
            sample_records,
            PathBuf::from("data/card-scripts"),
            667,
            ReportEvalOptions {
                cohort_filter: CohortFilter::Early,
                include_uncorroborated: false,
            },
        );
        assert_eq!(syn_report.total_evaluated_cards, 2);
        assert_eq!(syn_report.exact_all_dims_cards, 1);
        assert_eq!(
            syn_report.exact_dim_matches[LuaZoneDim::TargetZones as usize],
            1
        );
        assert_eq!(
            syn_report.target_zone_metrics[&CanonicalZone::GY],
            LuaBinaryMetrics {
                tp: 1,
                fp: 0,
                fn_count: 1,
                tn: 0
            }
        );

        let summary_md = render_lua_zone_summary_markdown(&syn_report);
        assert!(summary_md.contains("Lua 5.4 AST 9-Dimension Zone & Controller Oracle Summary"));
        assert!(summary_md.contains("9-Dimension Agreement & Ratchet Matrix"));
        assert!(summary_md.contains("Per-Zone & Controller Breakdown"));

        // Verify LuaZoneOracleReport::assert_all_watermarks() and corpus-grounded invariants when data/card-scripts is present locally
        let scripts_root = default_lua_scripts_dir();
        if scripts_root.join("official").exists() {
            let modern_report = cached_modern_lua_zone_report();
            assert!(
                modern_report.total_evaluated_cards >= 10_018,
                "Expected >= 10,018 evaluated ModernPsct cards, got {}",
                modern_report.total_evaluated_cards
            );
            modern_report.assert_all_watermarks();
            let mut regressed_report = modern_report.clone();
            regressed_report.exact_dim_matches[0] -= 1;
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                regressed_report.assert_all_watermarks();
            }))
            .is_err());

            // Verify corpus-grounded invariants for Defects 1-4 reusing cached ModernPsct records (and single parses only for non-ModernPsct cards)
            use std::borrow::Cow;
            use std::collections::BTreeSet;
            let index = ygo_psct_core::db::CardIndex::try_cached_full_corpus_index()
                .expect("deserialize cards-index.bin");
            let global_libs = load_cached_global_lua_libraries(&scripts_root);
            let get_lua_prof = |card_id: u32| -> Cow<'_, CardZoneProfile> {
                if let Ok(pos) = modern_report
                    .card_records
                    .binary_search_by_key(&card_id, |r| r.card_id)
                {
                    Cow::Borrowed(&modern_report.card_records[pos].lua_profile)
                } else {
                    let card = index.get_card(card_id).expect("card in index");
                    let src = std::fs::read_to_string(
                        scripts_root.join(format!("official/c{card_id}.lua")),
                    )
                    .expect("official lua script");
                    Cow::Owned(analyze_lua_script(&src, card, &global_libs).expect("parse lua"))
                }
            };

            // Defect 1: Loop element movement updates parent group location for delayed SetLabelObject(g) effects
            for (card_id, expected_dst, forbidden_edge) in [
                (
                    77891946u32,
                    CanonicalZone::Deck,
                    Some((CanonicalZone::Deck, CanonicalZone::Deck)),
                ), // Exosister Vadis
                (
                    83054225,
                    CanonicalZone::Deck,
                    Some((CanonicalZone::Deck, CanonicalZone::Deck)),
                ), // Scramble!! Scramble!!
                (
                    14604710,
                    CanonicalZone::GY,
                    Some((CanonicalZone::Deck, CanonicalZone::GY)),
                ), // World Legacy Monstrosity
                (
                    14878871,
                    CanonicalZone::GY,
                    Some((CanonicalZone::Deck, CanonicalZone::GY)),
                ), // Rescue Cat
                (
                    72537897,
                    CanonicalZone::GY,
                    Some((CanonicalZone::Deck, CanonicalZone::GY)),
                ), // Obedience Schooled
                (
                    23681456,
                    CanonicalZone::Deck,
                    Some((CanonicalZone::Hand, CanonicalZone::Deck)),
                ), // Madolchepalooza
                (
                    25935625,
                    CanonicalZone::Banished,
                    Some((CanonicalZone::Deck, CanonicalZone::Banished)),
                ), // Jiaotu, Darkness of the Yang Zing
                (37313338, CanonicalZone::Hand, None), // Vernusylph and the Changing Season
                (
                    74845897,
                    CanonicalZone::Banished,
                    Some((CanonicalZone::GY, CanonicalZone::Banished)),
                ), // Rekindling
                (
                    77402960,
                    CanonicalZone::Banished,
                    Some((CanonicalZone::ExtraDeck, CanonicalZone::Banished)),
                ), // Numeron Calling
                (
                    81782101,
                    CanonicalZone::Banished,
                    Some((CanonicalZone::Deck, CanonicalZone::Banished)),
                ), // Reptia Egg
                (
                    96915510,
                    CanonicalZone::Deck,
                    Some((CanonicalZone::GY, CanonicalZone::Deck)),
                ), // Crealtar, the Impcantation Originator
            ] {
                let prof = get_lua_prof(card_id);
                assert!(
                    prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, expected_dst)),
                    "c{card_id} delayed SetLabelObject(g) after loop SpecialSummonStep must emit ResFrom::OnField and (OnField, {expected_dst:?}): {:?}",
                    prof
                );
                if let Some(bad_edge) = forbidden_edge {
                    assert!(
                        !prof.directed_edges.contains(&bad_edge),
                        "c{card_id} delayed SetLabelObject(g) must not fabricate stale pre-summon edge {bad_edge:?}: {:?}",
                        prof.directed_edges
                    );
                }
                if card_id == 81782101 {
                    assert!(
                        !prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Banished)),
                        "c81782101 Reptia Egg must not fabricate (Hand, Banished): {:?}",
                        prof.directed_edges
                    );
                }
            }

            // Defect 2: Synchro.AddHandMaterialEffect routes through extra-deck summon material instead of passive AuraScope
            for kewl_id in [16509007u32, 17209452, 42781164, 43904702] {
                let prof = get_lua_prof(kewl_id);
                assert!(
                    prof.aura_scope_zones.is_empty()
                        && prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY)),
                    "c{kewl_id} Synchro.AddHandMaterialEffect must emit (Hand, GY) without AuraScope: {:?}",
                    prof
                );
            }

            // Defect 3: SelectWithSumEqual projection, release-cost extra args, read-only local helper, and LOCATION_ALL IsHasEffect
            let prompthorn = get_lua_prof(50548657);
            assert!(
                prompthorn.cost_zones
                    == BTreeSet::from([CanonicalZone::OnField, CanonicalZone::GY])
                    && prompthorn.resolution_from_zones
                        == BTreeSet::from([
                            CanonicalZone::Deck,
                            CanonicalZone::GY,
                            CanonicalZone::OnField,
                        ])
                    && prompthorn
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                    && prompthorn
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && prompthorn
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                    && !prompthorn
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Banished)),
                "c50548657 Prompthorn SelectWithSumEqual + CheckReleaseGroupCost extra arg must keep CostZones={{OnField,GY}} without Deck leak and emit (Deck/GY, OnField) + (OnField, Banished): {:?}",
                prompthorn
            );
            let cocoon_party = get_lua_prof(80368942);
            assert!(
                !cocoon_party.all_zones.contains(&CanonicalZone::GY)
                    && cocoon_party
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField)),
                "c80368942 Cocoon Party read-only local count helper must not leak GY into AllZones: {:?}",
                cocoon_party
            );
            let pyro_clock = get_lua_prof(1082946);
            for forbidden_zone in [
                CanonicalZone::Hand,
                CanonicalZone::Deck,
                CanonicalZone::ExtraDeck,
                CanonicalZone::GY,
                CanonicalZone::Banished,
            ] {
                assert!(
                    !pyro_clock.all_zones.contains(&forbidden_zone),
                    "c1082946 Pyro Clock of Destiny internal Card.IsHasEffect(..., id) over LOCATION_ALL must not leak {forbidden_zone:?} into AllZones: {:?}",
                    pyro_clock.all_zones
                );
            }

            // Defect 4: Multi-target SelectUnselectGroup + SetTargetCard asymmetric and one-side-anchored controllers
            for self_and_either_id in [
                38423248u32, // Invoked Magistus Omega
                53417695,    // Escape of the Unchained
                60764609,    // Fiendsmith Engraver
                72181263,    // D/D Orthros
                87259933,    // Crystal Conclave
                95243515,    // Virtual World Tiger - Fufu
            ] {
                let prof = get_lua_prof(self_and_either_id);
                assert_eq!(
                    prof.target_controllers,
                    BTreeSet::from([SimpleController::SelfControl, SimpleController::Either]),
                    "c{self_and_either_id} multi-target SelectUnselectGroup must emit SelfControl + Either"
                );
            }

            // Counter placement APIs (AddCounter / IsCanAddCounter / CATEGORY_COUNTER) & generic-for counter loops
            for counter_card_id in [
                90135989u32, // Cloudian Squall (for tc in g:Iter() do tc:AddCounter(...) end)
                91740879,    // Cauldron of the Old Man (Duel.IsCanAddCounter + c:AddCounter)
                48995978,    // Number 88: Gimmick Puppet of Leo (c:IsCanAddCounter + c:AddCounter)
                49776811,    // Shining Piecephilia (c:IsCanAddCounter + c:AddCounter)
                3070049,     // Snow Dragon (for tc in g:Iter() do tc:AddCounter(...) end)
                7802006, // Magical Plant Mandragola (for tc in aux.Next(g) do tc:AddCounter(...) end)
                35787450, // Eternal Dread (Duel.GetFieldCard + tc:AddCounter)
                39892082, // Balloon Lizard (CATEGORY_COUNTER + AddCounter)
            ] {
                let prof = get_lua_prof(counter_card_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField),
                    "c{counter_card_id} counter placement must record CanonicalZone::OnField in all_zones: {:?}",
                    prof
                );
                if matches!(counter_card_id, 90135989 | 91740879) {
                    assert!(
                        prof.all_zones == BTreeSet::from([CanonicalZone::OnField])
                            && prof.directed_edges.is_empty(),
                        "c{counter_card_id} pure field counter placement must have all_zones == {{OnField}} with no movement edges: {:?}",
                        prof
                    );
                }
            }

            // Fusion.AddProc* return-value SetValue(s.matfilter) & material-filter LOCATION_HAND restrictions
            for fusion_mat_id in [
                11321089u32, // Guardian Chimera (eff[1]:SetValue(s.matfilter) + s.ffilter1 IsLocation(LOCATION_HAND))
                15661378, // Trishula, the Dragon of Icy Imprisonment (eff[1]:SetValue(s.matfilter))
            ] {
                let prof = get_lua_prof(fusion_mat_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.all_zones.contains(&CanonicalZone::GY)
                        && prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                        && prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                        && !prof.self_activate_ranges.contains(&CanonicalZone::Hand)
                        && !prof
                            .directed_edges
                            .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::GY)),
                    "c{fusion_mat_id} Fusion.AddProc* material zone restriction must emit (Hand/OnField -> GY) without SelfRange::Hand or (ExtraDeck -> GY): {:?}",
                    prof
                );
                if fusion_mat_id == 11321089 {
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                        "c11321089 Guardian Chimera must also record Deck -> Hand: {:?}",
                        prof
                    );
                }
            }

            // EFFECT_DESTROY_REPLACE / EFFECT_SEND_REPLACE protected card zones vs passive continuous counter-replacement aura
            for gy_rep_id in [
                6579928u32, // Secret Six Samurai - Kizaru
                7291576,    // Secret Six Samurai - Genba
            ] {
                let prof = get_lua_prof(gy_rep_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                        && !prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::GY),
                    "c{gy_rep_id} GY EFFECT_DESTROY_REPLACE protecting MZONE must record OnField in all_zones and GY in self_activate_ranges without AuraScope: {:?}",
                    prof
                );
            }
            let boxer = get_lua_prof(61156777); // BOXer
            assert!(
                boxer.all_zones.contains(&CanonicalZone::OnField)
                    && boxer.aura_scope_zones.contains(&CanonicalZone::OnField),
                "c61156777 BOXer passive continuous counter-removal EFFECT_DESTROY_REPLACE must record OnField in all_zones and aura_scope_zones: {:?}",
                boxer
            );

            // SetRange(0xff / 0x7f / LOCATION_ALL) self-effect range guard & sibling flag-effect inference
            let miracle_flipper = get_lua_prof(131182); // Miracle Flipper
            assert!(
                miracle_flipper.all_zones
                    == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                    && miracle_flipper.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                    && miracle_flipper.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                    && miracle_flipper
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::OnField))
                    && !miracle_flipper
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                    && !miracle_flipper
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::OnField))
                    && !miracle_flipper
                        .directed_edges
                        .contains(&(CanonicalZone::ExtraDeck, CanonicalZone::OnField))
                    && !miracle_flipper
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::OnField)),
                "c131182 Miracle Flipper SetRange(0xff) with EVENT_BATTLE_DESTROYED sibling flag must infer GY self-revival without LOC_ALL explosion: {:?}",
                miracle_flipper
            );

            // Uncorroborated header SetCategory suppressed when op_infos is empty and concrete op_fn moves elsewhere
            let success_prob_zero = get_lua_prof(6859683); // Success Probability 0%
            assert!(
                !success_prob_zero
                    .all_zones
                    .contains(&CanonicalZone::Banished)
                    && !success_prob_zero
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && success_prob_zero.directed_edges
                        == BTreeSet::from([(CanonicalZone::ExtraDeck, CanonicalZone::GY)]),
                "c6859683 Success Probability 0% uncorroborated SetCategory(CATEGORY_REMOVE) with concrete SendtoGrave must emit only (ExtraDeck, GY): {:?}",
                success_prob_zero
            );

            // Composite self+other cost pre-move evaluation, SetOperationInfo receiver projection, and tg_fn REASON_COST isolation
            let genni = get_lua_prof(64756282); // Witchcrafter Genni (ModernPsct cached)
            assert!(
                genni.cost_zones.contains(&CanonicalZone::GY)
                    && genni.cost_zones.contains(&CanonicalZone::Banished)
                    && genni
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !genni
                        .directed_edges
                        .contains(&(CanonicalZone::Banished, CanonicalZone::Banished)),
                "c64756282 Witchcrafter Genni Group.FromCards(sc, c) REASON_COST must emit (GY, Banished) without self-loop (Banished, Banished): {:?}",
                genni
            );
            let skull_lair = get_lua_prof(6733059); // Skull Lair
            assert!(
                skull_lair.cost_zones
                    == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                    && skull_lair.resolution_from_zones == BTreeSet::from([CanonicalZone::OnField])
                    && skull_lair.resolution_to_zones == BTreeSet::from([CanonicalZone::GY])
                    && skull_lair.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::GY, CanonicalZone::Banished),
                            (CanonicalZone::OnField, CanonicalZone::GY),
                        ]),
                "c6733059 Skull Lair fg:Filter(Card.IsLevel, rg, #rg) in SetOperationInfo must not leak banished rg into resolution_from_zones or (Banished, GY): {:?}",
                skull_lair
            );
            let wacky_magic = get_lua_prof(50427388); // That Wacky Magic!
            assert!(
                wacky_magic.cost_zones
                    == BTreeSet::from([CanonicalZone::GY, CanonicalZone::Banished])
                    && wacky_magic.resolution_from_zones == BTreeSet::from([CanonicalZone::OnField])
                    && wacky_magic.resolution_to_zones == BTreeSet::from([CanonicalZone::GY])
                    && wacky_magic.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::GY, CanonicalZone::Banished),
                            (CanonicalZone::OnField, CanonicalZone::GY),
                        ]),
                "c50427388 That Wacky Magic! tg_fn REASON_COST must not dump resolution GetMatchingGroup(MZONE) into cost_zones or (OnField, Banished): {:?}",
                wacky_magic
            );

            // Sentinel chk==0-only / SetLabel(-100) cost functions must not pollute cost_zones
            let tartaros = get_lua_prof(57809669); // Hecahands Tartaros (ModernPsct cached)
            assert!(
                tartaros.cost_zones.is_empty() && tartaros.aura_scope_zones.is_empty(),
                "c57809669 Hecahands Tartaros chk==0 sentinel effcost and GlobalCheck EFFECT_ADD_SETCODE must not pollute cost_zones or aura_scope_zones: {:?}",
                tartaros
            );
            let yummy_surprise = get_lua_prof(29369059); // Yummy☆Surprise (ModernPsct cached)
            assert!(
                yummy_surprise.cost_zones.is_empty(),
                "c29369059 Yummy☆Surprise chk==0 sentinel effcost must not pollute cost_zones: {:?}",
                yummy_surprise
            );

            // aux.GlobalCheck card-scoped summon/redirect extraction vs turn-tracker suppression
            let ag_castle = get_lua_prof(92001300); // Ancient Gear Castle (ModernPsct cached)
            assert!(
                ag_castle.all_zones
                    == BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::GY,
                        CanonicalZone::OnField,
                    ])
                    && ag_castle.self_activate_ranges.is_empty()
                    && ag_castle.cost_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                    && ag_castle.resolution_from_zones == BTreeSet::from([CanonicalZone::Hand])
                    && ag_castle.resolution_to_zones == BTreeSet::from([CanonicalZone::OnField])
                    && ag_castle.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::OnField),
                            (CanonicalZone::OnField, CanonicalZone::GY),
                        ]),
                "c92001300 Ancient Gear Castle aux.GlobalCheck EFFECT_SUMMON_PROC must emit cost (OnField, GY) and summon (Hand, OnField) without SelfRange::Hand: {:?}",
                ag_castle
            );
            let shadow_feeler = get_lua_prof(34620088); // Gimmick Puppet Shadow Feeler
            assert!(
                shadow_feeler.all_zones
                    == BTreeSet::from([
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                        CanonicalZone::OnField,
                        CanonicalZone::XyzMaterial,
                    ])
                    && shadow_feeler.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                    && shadow_feeler.aura_scope_zones.is_empty()
                    && shadow_feeler.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::GY, CanonicalZone::XyzMaterial])
                    && shadow_feeler.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Banished, CanonicalZone::OnField])
                    && shadow_feeler.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::GY, CanonicalZone::OnField),
                            (CanonicalZone::XyzMaterial, CanonicalZone::Banished),
                        ]),
                "c34620088 Gimmick Puppet Shadow Feeler aux.GlobalCheck EFFECT_TO_GRAVE_REDIRECT on LOCATION_OVERLAY must emit (XyzMaterial, Banished) without AuraScope pollution: {:?}",
                shadow_feeler
            );
            let gravitino = get_lua_prof(21368442); // S-Force Gravitino (ModernPsct cached)
            assert!(
                gravitino.aura_scope_zones.is_empty()
                    && gravitino.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField])
                    && gravitino.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::Banished])
                    && gravitino.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Deck, CanonicalZone::Hand),
                            (CanonicalZone::OnField, CanonicalZone::Banished),
                        ]),
                "c21368442 S-Force Gravitino static EFFECT_TYPE_FIELD + EFFECT_LEAVE_FIELD_REDIRECT must emit (OnField, Banished) without AuraScope pollution: {:?}",
                gravitino
            );
            let bazoo_soul = get_lua_prof(79480466); // Bazoo the Soul-Devourer (ModernPsct cached)
            assert!(
                bazoo_soul.aura_scope_zones.is_empty()
                    && bazoo_soul
                        .resolution_from_zones
                        .contains(&CanonicalZone::XyzMaterial)
                    && bazoo_soul
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && bazoo_soul
                        .directed_edges
                        .contains(&(CanonicalZone::XyzMaterial, CanonicalZone::Banished))
                    && !bazoo_soul
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c79480466 Bazoo the Soul-Devourer IsLocation(LOCATION_OVERLAY) EFFECT_TO_GRAVE_REDIRECT must emit (XyzMaterial, Banished) without GY/Banished AuraScope or (GY, Banished): {:?}",
                bazoo_soul
            );

            // Non-activated continuous maintenance & replacement REASON_COST bound_cost_locs promotion
            let xyz_override = get_lua_prof(32999573); // Xyz Override (ModernPsct cached)
            assert!(
                xyz_override.all_zones
                    == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::Banished])
                    && xyz_override.cost_zones.is_empty()
                    && xyz_override.resolution_from_zones == BTreeSet::from([CanonicalZone::Hand])
                    && xyz_override.resolution_to_zones == BTreeSet::from([CanonicalZone::Banished])
                    && xyz_override.directed_edges
                        == BTreeSet::from([(CanonicalZone::Hand, CanonicalZone::Banished)]),
                "c32999573 Xyz Override EFFECT_OVERLAY_REMOVE_REPLACE REASON_COST must emit Hand -> Banished without fabricating (OnField, Banished): {:?}",
                xyz_override
            );
            for maint_id in [
                12435193u32, // Koa'ki Meiru Drago
                66816282,    // Koa'ki Meiru Wall
                79850798,    // Rocket Arrow Express
            ] {
                let maint_prof = get_lua_prof(maint_id);
                assert!(
                    maint_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::Hand)
                        && maint_prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                        && maint_prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{maint_id} continuous phase maintenance SendtoGrave(g, REASON_COST) + Destroy(c, REASON_COST) must emit both (Hand, GY) and (OnField, GY): {:?}",
                    maint_prof
                );
            }
            let life_stream = get_lua_prof(25165047); // Life Stream Dragon
            assert!(
                life_stream
                    .resolution_from_zones
                    .contains(&CanonicalZone::GY)
                    && life_stream
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !life_stream
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c25165047 Life Stream Dragon SetTarget EFFECT_DESTROY_REPLACE REASON_COST must emit (GY, Banished) without fabricating (OnField, Banished): {:?}",
                life_stream
            );

            // Card.HasCounters / :RemoveAllCounters counter field tracking
            let counter_cleaner = get_lua_prof(38834303); // Counter Cleaner (ModernPsct cached)
            assert!(
                counter_cleaner.all_zones == BTreeSet::from([CanonicalZone::OnField])
                    && counter_cleaner.cost_zones.is_empty()
                    && counter_cleaner.directed_edges.is_empty(),
                "c38834303 Counter Cleaner Card.HasCounters + tc:RemoveAllCounters() must record OnField in all_zones: {:?}",
                counter_cleaner
            );
            for tracker_gc_id in [51194046u32, 6992184] {
                if let Ok(pos) = modern_report
                    .card_records
                    .binary_search_by_key(&tracker_gc_id, |r| r.card_id)
                {
                    let gc_prof = &modern_report.card_records[pos].lua_profile;
                    if tracker_gc_id == 51194046 {
                        assert!(
                            !gc_prof.all_zones.contains(&CanonicalZone::GY),
                            "c51194046 Qliphort Monolith aux.GlobalCheck EFFECT_MATERIAL_CHECK / EVENT_* trackers must not leak zones: {:?}",
                            gc_prof
                        );
                    } else {
                        assert!(
                            gc_prof.aura_scope_zones == BTreeSet::from([CanonicalZone::OnField]),
                            "c6992184 Pendulum Encore aux.GlobalCheck rangeless EFFECT_CANNOT_SPECIAL_SUMMON helper must not leak aura zones: {:?}",
                            gc_prof
                        );
                    }
                }
            }

            // Rangeless EFFECT_TYPE_SINGLE + EVENT_CUSTOM triggers guarded by self IsLocation in SetCost
            let ambush_soldier = get_lua_prof(92609670); // Heroic Challenger - Ambush Soldier
            assert!(
                ambush_soldier.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                    && ambush_soldier.cost_zones
                        == BTreeSet::from([
                            CanonicalZone::GY,
                            CanonicalZone::Banished,
                            CanonicalZone::OnField,
                        ])
                    && ambush_soldier
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && ambush_soldier
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY))
                    && !ambush_soldier
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c92609670 Heroic Challenger - Ambush Soldier EVENT_CUSTOM GY cost must emit SelfRange::GY and (GY, Banished) without (OnField, Banished): {:?}",
                ambush_soldier
            );

            // Zonal prohibition/protection SetCode(EFFECT_CANNOT_*) implied zones & Extra-Deck bounce immunity
            for cannot_to_hand_id in [
                94145021u32, // Droll & Lock Bird
                59305593,    // Mistake
                4227096,     // Mistaken Arrest
                32687071,    // Amorphage Sloth
                36111775,    // Pendulum Halt
                71564252,    // Thunder King Rai-Oh
                80320877,    // DoomZ Destruction
                80577258,    // The Weather Snowy Canvas
                84025439,    // Super Quantal Mech King Great Magnus
            ] {
                let prof = get_lua_prof(cannot_to_hand_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::Deck)
                        && prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::Deck)
                        && prof.all_zones.contains(&CanonicalZone::Hand)
                        && (cannot_to_hand_id == 32687071
                            || !prof.aura_scope_zones.contains(&CanonicalZone::ExtraDeck)),
                    "c{cannot_to_hand_id} EFFECT_CANNOT_TO_HAND must record both Deck and Hand in aura_scope_zones/all_zones without ExtraDeck: {:?}",
                    prof
                );
            }
            let arrive_in_light = get_lua_prof(365213);
            assert!(
                arrive_in_light
                    .aura_scope_zones
                    .contains(&CanonicalZone::ExtraDeck)
                    && !arrive_in_light
                        .aura_scope_zones
                        .contains(&CanonicalZone::Deck)
                    && !arrive_in_light
                        .aura_scope_zones
                        .contains(&CanonicalZone::Hand),
                "c365213 Arrive in Light Extra-Deck-only EFFECT_CANNOT_TO_DECK must record ExtraDeck (not Deck/Hand) in aura_scope_zones: {:?}",
                arrive_in_light
            );
            let gb_hunter = get_lua_prof(4130270);
            assert!(
                gb_hunter.aura_scope_zones
                    == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField])
                    && gb_hunter.all_zones
                        == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField]),
                "c4130270 G.B. Hunter EFFECT_CANNOT_TO_DECK + engine-rule TYPE_EXTRA EFFECT_CANNOT_TO_HAND companion must record Deck & OnField without ExtraDeck or Hand: {:?}",
                gb_hunter
            );
            let infinite_light = get_lua_prof(72883039);
            assert!(
                infinite_light
                    .aura_scope_zones
                    .contains(&CanonicalZone::Deck)
                    && !infinite_light
                        .aura_scope_zones
                        .contains(&CanonicalZone::ExtraDeck),
                "c72883039 Infinite Light EFFECT_CANNOT_TO_DECK on Timelords must record Deck in aura_scope_zones: {:?}",
                infinite_light
            );
            let favorite_contact = get_lua_prof(75047173);
            assert!(
                favorite_contact
                    .aura_scope_zones
                    .contains(&CanonicalZone::ExtraDeck)
                    && !favorite_contact
                        .aura_scope_zones
                        .contains(&CanonicalZone::Deck)
                    && !favorite_contact
                        .aura_scope_zones
                        .contains(&CanonicalZone::Hand),
                "c75047173 Favorite Contact Fusion.CreateSummonEff stage2 tc:RegisterEffect EFFECT_CANNOT_TO_DECK/HAND must record ExtraDeck in aura_scope_zones: {:?}",
                favorite_contact
            );
            for cannot_mill_id in [1596508u32, 54407825] {
                let prof = get_lua_prof(cannot_mill_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::Deck)
                        && prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && prof.all_zones.contains(&CanonicalZone::Deck)
                        && prof.all_zones.contains(&CanonicalZone::GY),
                    "c{cannot_mill_id} EFFECT_CANNOT_TO_GRAVE + EFFECT_CANNOT_DISCARD_DECK must record Deck and GY in aura_scope_zones/all_zones: {:?}",
                    prof
                );
            }
            for cannot_discard_hand_id in [49655592u32, 425934] {
                let prof = get_lua_prof(cannot_discard_hand_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && prof.all_zones.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::GY),
                    "c{cannot_discard_hand_id} EFFECT_CANNOT_DISCARD_HAND / EFFECT_CANNOT_TO_GRAVE_AS_COST must record Hand and GY in aura_scope_zones/all_zones: {:?}",
                    prof
                );
            }
            let iron_wall = get_lua_prof(30459350);
            assert!(
                iron_wall.aura_scope_zones == BTreeSet::from([CanonicalZone::Banished])
                    && iron_wall.all_zones == BTreeSet::from([CanonicalZone::Banished]),
                "c30459350 Imperial Iron Wall EFFECT_CANNOT_REMOVE must record Banished in aura_scope_zones and all_zones: {:?}",
                iron_wall
            );
            for cannot_remove_id in [
                34267821u32, // Artifact Lancea
                97940434,    // Chaos Hunter
                47355498,    // Necrovalley
                88240808,    // Kycoo the Ghost Destroyer
                89604813,    // Blue-Eyes Ultimate Spirit Dragon
                14513273,    // Supreme King Gate Magician
                41085464,    // Libromancer Bonded
                45001322,    // Libromancer Firestarter
            ] {
                let prof = get_lua_prof(cannot_remove_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::Banished)
                        && prof.all_zones.contains(&CanonicalZone::Banished),
                    "c{cannot_remove_id} EFFECT_CANNOT_REMOVE must record Banished in aura_scope_zones and all_zones: {:?}",
                    prof
                );
                if cannot_remove_id == 34267821 {
                    assert!(
                        prof.self_activate_ranges.contains(&CanonicalZone::Hand)
                            && prof.all_zones.contains(&CanonicalZone::Hand)
                            && prof.all_zones.contains(&CanonicalZone::OnField)
                            && prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                            && prof.resolution_to_zones.contains(&CanonicalZone::OnField)
                            && prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                            && !prof.aura_scope_zones.contains(&CanonicalZone::Hand),
                        "c34267821 Artifact Lancea EFFECT_MONSTER_SSET must also record SelfRange::Hand and (Hand, OnField) without Hand AuraScope: {:?}",
                        prof
                    );
                }
            }
            for cannot_draw_id in [
                24221739u32, // Protector of the Sanctuary
                6186304,     // D - Force
                49238328,    // Pot of Extravagance
                84211599,    // Pot of Prosperity
                76751255,    // Igknight Reload
            ] {
                let prof = get_lua_prof(cannot_draw_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::Deck)
                        && prof.aura_scope_zones.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::Deck)
                        && prof.all_zones.contains(&CanonicalZone::Hand),
                    "c{cannot_draw_id} EFFECT_CANNOT_DRAW must record Deck and Hand in aura_scope_zones and all_zones: {:?}",
                    prof
                );
            }

            // Concrete-source field EFFECT_TO_GRAVE_REDIRECT & function-valued SetValue(fn) redirects
            let dream_mirror_recap = get_lua_prof(81038234);
            assert!(
                dream_mirror_recap.all_zones.contains(&CanonicalZone::GY)
                    && dream_mirror_recap.aura_scope_zones.is_empty()
                    && dream_mirror_recap
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                    && !dream_mirror_recap
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Deck)),
                "c81038234 Dream Mirror Recap concrete field EFFECT_TO_GRAVE_REDIRECT (MZONE -> DECKSHF) must emit (OnField, Deck) without AuraScope or (GY, Deck): {:?}",
                dream_mirror_recap
            );
            let arc_light = get_lua_prof(79606837);
            assert!(
                arc_light.all_zones.contains(&CanonicalZone::GY)
                    && arc_light.aura_scope_zones.is_empty()
                    && arc_light
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::Banished))
                    && arc_light
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::Banished))
                    && !arc_light
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished)),
                "c79606837 Herald of the Arc Light concrete field EFFECT_TO_GRAVE_REDIRECT (HAND|DECK -> REMOVED) must emit (Hand, Banished) & (Deck, Banished) without AuraScope or (GY, Banished): {:?}",
                arc_light
            );
            for field_onfield_gy_redir_id in [
                92519087u32, // Virtual World Kyubi - Shenshen
                55154344,    // Ryu-Ge Realm - Wyrm Winds
                72162751,    // Queen of the Blazing Domain
                81825063,    // General Wayne of the Ice Barrier
                33776734,    // Winged Kuriboh LV9
            ] {
                let prof = get_lua_prof(field_onfield_gy_redir_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::GY)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::Banished)
                        && prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                        && prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::Banished)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Banished))
                        && (field_onfield_gy_redir_id == 92519087
                            || !prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::Banished))),
                    "c{field_onfield_gy_redir_id} concrete field EFFECT_TO_GRAVE_REDIRECT (ONFIELD/MZONE/SZONE -> REMOVED) must emit ResFrom::OnField, ResTo::Banished, and (OnField, Banished) without GY/Banished AuraScope: {:?}",
                    prof
                );
            }
            let last_minute_cancel = get_lua_prof(95254840);
            assert!(
                last_minute_cancel.all_zones.contains(&CanonicalZone::GY)
                    && last_minute_cancel.aura_scope_zones.is_empty()
                    && last_minute_cancel.directed_edges
                        == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Hand)]),
                "c95254840 Last Minute Cancel dynamic concrete field EFFECT_TO_GRAVE_REDIRECT (MZONE -> HAND) must emit (OnField, Hand) without AuraScope: {:?}",
                last_minute_cancel
            );
            let departed = get_lua_prof(39829561); // Destiny HERO - Departed
            assert!(
                departed.aura_scope_zones.is_empty()
                    && departed.all_zones.contains(&CanonicalZone::GY)
                    && departed.resolution_from_zones
                        == BTreeSet::from([
                            CanonicalZone::Hand,
                            CanonicalZone::Deck,
                            CanonicalZone::GY,
                            CanonicalZone::OnField,
                        ])
                    && departed.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::Banished),
                            (CanonicalZone::Deck, CanonicalZone::Banished),
                            (CanonicalZone::GY, CanonicalZone::OnField),
                            (CanonicalZone::OnField, CanonicalZone::Banished),
                        ]),
                "c39829561 Destiny HERO - Departed SetValue(s.redirectval) returning LOCATION_REMOVED must emit (OnField/Deck/Hand -> Banished) without polluting resolution_from_zones with Banished: {:?}",
                departed
            );
            let blizzard = &modern_report.card_records[modern_report
                .card_records
                .binary_search_by_key(&51706604, |r| r.card_id)
                .expect("c51706604 Blizzard in ModernPsct")]
            .lua_profile;
            assert!(
                blizzard.all_zones
                    == BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::GY,
                        CanonicalZone::OnField,
                    ])
                    && blizzard.aura_scope_zones == BTreeSet::from([CanonicalZone::OnField])
                    && blizzard.resolution_from_zones == BTreeSet::from([CanonicalZone::OnField])
                    && blizzard.resolution_to_zones == BTreeSet::from([CanonicalZone::Hand])
                    && blizzard.directed_edges
                        == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Hand)]),
                "c51706604 Blizzard granted EFFECT_TYPE_SINGLE EFFECT_TO_GRAVE_REDIRECT -> LOCATION_HAND must record GY in all_zones and (OnField, Hand) without GY/Hand AuraScope: {:?}",
                blizzard
            );
            let drytron_meteor_shower = &modern_report.card_records[modern_report
                .card_records
                .binary_search_by_key(&84965420, |r| r.card_id)
                .expect("c84965420 Drytron Meteor Shower in ModernPsct")]
            .lua_profile;
            assert!(
                drytron_meteor_shower.all_zones
                    == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField])
                    && drytron_meteor_shower.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::OnField])
                    && drytron_meteor_shower.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Deck])
                    && drytron_meteor_shower.directed_edges
                        == BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::Deck)]),
                "c84965420 Drytron Meteor Shower summon-negation engine-rule CATEGORY_TOEXTRA opinfo must not hallucinate ExtraDeck or (OnField, ExtraDeck): {:?}",
                drytron_meteor_shower
            );
            let one_kuri_way = &modern_report.card_records[modern_report
                .card_records
                .binary_search_by_key(&68223137, |r| r.card_id)
                .expect("c68223137 One-Kuri-Way in ModernPsct")]
            .lua_profile;
            assert!(
                one_kuri_way.all_zones.contains(&CanonicalZone::ExtraDeck)
                    && one_kuri_way
                        .resolution_to_zones
                        .contains(&CanonicalZone::ExtraDeck)
                    && one_kuri_way
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck))
                    && !one_kuri_way.all_zones.contains(&CanonicalZone::Deck),
                "c68223137 One-Kuri-Way Link-1 GY -> ExtraDeck SetPossibleOperationInfo(CATEGORY_TOEXTRA) must remain intact: {:?}",
                one_kuri_way
            );
            let dyn_fn_redir_card = make_sample_card(
                99990078,
                "Synthetic Dynamic Leave-Field Redirect SetValue(fn) Probe",
                CardType::SPELL,
                "Sample text.",
            );
            let dyn_fn_redir_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_SPECIAL_SUMMON+CATEGORY_REMOVE)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetCode(EVENT_FREE_CHAIN)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk)
                    if chk==0 then return Duel.IsExistingMatchingCard(Card.IsCanBeSpecialSummoned,tp,LOCATION_GRAVE,0,1,nil,e,0,tp,false,false) end
                    Duel.SetOperationInfo(0,CATEGORY_SPECIAL_SUMMON,nil,1,tp,LOCATION_GRAVE)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.SelectMatchingCard(tp,Card.IsCanBeSpecialSummoned,tp,LOCATION_GRAVE,0,1,1,nil,e,0,tp,false,false):GetFirst()
                    if tc and Duel.SpecialSummon(tc,0,tp,tp,false,false,POS_FACEUP)>0 then
                        local e1=Effect.CreateEffect(e:GetHandler())
                        e1:SetType(EFFECT_TYPE_SINGLE)
                        e1:SetCode(EFFECT_LEAVE_FIELD_REDIRECT)
                        e1:SetValue(s.redirectval)
                        e1:SetReset(RESET_EVENT|RESETS_REDIRECT)
                        tc:RegisterEffect(e1,true)
                    end
                end
                function s.redirectval(e,c)
                    return LOCATION_REMOVED
                end
            "#;
            let dyn_fn_redir_prof =
                analyze_lua_script(dyn_fn_redir_lua, &dyn_fn_redir_card, &global_libs).unwrap();
            assert!(
                dyn_fn_redir_prof.resolution_from_zones
                    == BTreeSet::from([CanonicalZone::GY, CanonicalZone::OnField])
                    && dyn_fn_redir_prof.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Banished, CanonicalZone::OnField])
                    && dyn_fn_redir_prof.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::GY, CanonicalZone::OnField),
                            (CanonicalZone::OnField, CanonicalZone::Banished),
                        ]),
                "Dynamic EFFECT_LEAVE_FIELD_REDIRECT with SetValue(fn) must bind (OnField, Banished) without polluting resolution_from_zones with Banished or cross-pairing (GY, Banished): {:?}",
                dyn_fn_redir_prof
            );

            // SetCode(EFFECT_MONSTER_SSET) hand -> S/T Zone setting procedure
            for monster_sset_id in [
                20292186u32, // Artifact Scythe
                37021315,    // Primineral Mandstrong
                65504487,    // Toy Soldier
                69925461,    // Toy Tank
                78360952,    // Sunlit Sentinel
                80237445,    // Artifact Mjollnir
                84268896,    // Artifact Caduceus
                85103922,    // Artifact Moralltach
            ] {
                let prof = get_lua_prof(monster_sset_id);
                assert!(
                    prof.self_activate_ranges.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::Hand)
                        && prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.resolution_from_zones.contains(&CanonicalZone::Hand)
                        && prof.resolution_to_zones.contains(&CanonicalZone::OnField)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::OnField))
                        && !prof.aura_scope_zones.contains(&CanonicalZone::Hand),
                    "c{monster_sset_id} EFFECT_MONSTER_SSET must record SelfRange::Hand and (Hand, OnField) without Hand AuraScope: {:?}",
                    prof
                );
            }

            // Branch-narrowed and SetLabel-guarded REASON_COST self/non-self specs across promotion, SetCost, and SetTarget
            let branch_self_cost_card = make_sample_card(
                99990077,
                "Synthetic Branch Self Cost Promotion Probe",
                CardType::MONSTER | CardType::EFFECT,
                "Sample text.",
            );
            let branch_self_cost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_HAND|LOCATION_GRAVE)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local c=e:GetHandler()
                    if c:IsLocation(LOCATION_GRAVE) then
                        Duel.Remove(c,POS_FACEUP,REASON_COST)
                    else
                        Duel.SendtoGrave(c,REASON_COST)
                    end
                end
            "#;
            let branch_self_cost_prof =
                analyze_lua_script(branch_self_cost_lua, &branch_self_cost_card, &global_libs)
                    .unwrap();
            assert_eq!(
                branch_self_cost_prof.directed_edges,
                BTreeSet::from([
                    (CanonicalZone::Hand, CanonicalZone::GY),
                    (CanonicalZone::GY, CanonicalZone::Banished),
                ]),
                "promote_summary_costs must preserve branch-narrowed SelfActionSpec masks and not fabricate (Hand, Banished): {:?}",
                branch_self_cost_prof
            );

            let branch_setcost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_HAND|LOCATION_GRAVE)
                    e1:SetCost(s.cost)
                    c:RegisterEffect(e1)
                end
                function s.cost(e,tp,eg,ep,ev,re,r,rp,chk)
                    local c=e:GetHandler()
                    if chk==0 then return true end
                    if c:IsLocation(LOCATION_GRAVE) then
                        Duel.Remove(c,POS_FACEUP,REASON_COST)
                    else
                        Duel.SendtoGrave(c,REASON_COST)
                    end
                end
            "#;
            let branch_setcost_prof =
                analyze_lua_script(branch_setcost_lua, &branch_self_cost_card, &global_libs)
                    .unwrap();
            assert!(
                branch_setcost_prof.cost_zones
                    == BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                    ])
                    && branch_setcost_prof.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::GY),
                            (CanonicalZone::GY, CanonicalZone::Banished),
                        ]),
                "apply_cost_fn_to_profile must preserve branch-narrowed SelfActionSpec masks and not fabricate (Hand, Banished): {:?}",
                branch_setcost_prof
            );

            let branch_settarget_cost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_HAND|LOCATION_GRAVE)
                    e1:SetTarget(s.tg)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk)
                    local c=e:GetHandler()
                    if chk==0 then return true end
                    if c:IsLocation(LOCATION_GRAVE) then
                        Duel.Remove(c,POS_FACEUP,REASON_COST)
                    else
                        Duel.SendtoGrave(c,REASON_COST)
                    end
                end
            "#;
            let branch_settarget_cost_prof = analyze_lua_script(
                branch_settarget_cost_lua,
                &branch_self_cost_card,
                &global_libs,
            )
            .unwrap();
            assert!(
                branch_settarget_cost_prof.cost_zones
                    == BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::GY,
                        CanonicalZone::Banished,
                    ])
                    && branch_settarget_cost_prof.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::GY),
                            (CanonicalZone::GY, CanonicalZone::Banished),
                        ]),
                "apply_summary_cost_actions_to_profile must preserve branch-narrowed SelfActionSpec masks in SetTarget and not fabricate (Hand, Banished): {:?}",
                branch_settarget_cost_prof
            );

            let label_settarget_cost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_HAND)
                    e1:SetLabel(0)
                    e1:SetTarget(s.tg)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk)
                    local c=e:GetHandler()
                    if chk==0 then return true end
                    if e:GetLabel()==1 then
                        local cg=Duel.SelectMatchingCard(tp,Card.IsAbleToRemoveAsCost,tp,LOCATION_GRAVE,0,1,1,nil)
                        Duel.Remove(cg,POS_FACEUP,REASON_COST)
                    else
                        Duel.SendtoGrave(c,REASON_COST)
                    end
                end
            "#;
            let label_settarget_cost_prof = analyze_lua_script(
                label_settarget_cost_lua,
                &branch_self_cost_card,
                &global_libs,
            )
            .unwrap();
            assert!(
                label_settarget_cost_prof.cost_zones
                    == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY])
                    && label_settarget_cost_prof.directed_edges
                        == BTreeSet::from([(CanonicalZone::Hand, CanonicalZone::GY)])
                    && !label_settarget_cost_prof
                        .all_zones
                        .contains(&CanonicalZone::Banished),
                "apply_summary_cost_actions_to_profile must filter SetLabel-excluded REASON_COST branches in shared SetTarget: {:?}",
                label_settarget_cost_prof
            );

            // Critic Audit Round: ContactProc AbleToDeckOrExtraAsCost, XyzMaterial->XyzMaterial self-edges,
            // EFFECT_EXTRA_RITUAL_MATERIAL overlay material, pre-allocated GetLabelObject AddCard/Merge,
            // and cards_specific_functions.lua cost/summon-material substitute markers.
            // Defect 1: Fusion.AddContactProc + Card.IsAbleToDeckOrExtraAsCost
            for contact_id in [71808988u32, 48958757, 80453041, 29357956] {
                let prof = get_lua_prof(contact_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::Deck)
                        && prof.all_zones.contains(&CanonicalZone::ExtraDeck)
                        && prof.resolution_to_zones.contains(&CanonicalZone::Deck)
                        && prof.resolution_to_zones.contains(&CanonicalZone::ExtraDeck)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::Deck))
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::ExtraDeck)),
                    "c{contact_id} ContactProc with IsAbleToDeckOrExtraAsCost must emit both Deck and ExtraDeck destinations from OnField: {:?}",
                    prof
                );
                if matches!(contact_id, 71808988 | 80453041) {
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::Hand, CanonicalZone::Deck))
                            && !prof
                                .directed_edges
                                .contains(&(CanonicalZone::Hand, CanonicalZone::ExtraDeck)),
                        "c{contact_id} ContactProc Hand materials must pair with Deck without fabricating (Hand, ExtraDeck): {:?}",
                        prof
                    );
                }
                if matches!(contact_id, 48958757 | 80453041) {
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::Deck))
                            && prof
                                .directed_edges
                                .contains(&(CanonicalZone::GY, CanonicalZone::ExtraDeck)),
                        "c{contact_id} ContactProc GY materials must pair with both Deck and ExtraDeck: {:?}",
                        prof
                    );
                }
            }

            // Defect 2: (XyzMaterial, XyzMaterial) overlay transfer self-edge without unpaired_to cross-pairing
            for xyz_xfer_id in [
                93777634u32,
                59479050,
                10275411,
                33113958,
                6812770,
                81816475,
                47660516,
            ] {
                let prof = get_lua_prof(xyz_xfer_id);
                assert!(
                    prof.resolution_from_zones
                        .contains(&CanonicalZone::XyzMaterial)
                        && prof
                            .resolution_to_zones
                            .contains(&CanonicalZone::XyzMaterial)
                        && prof.directed_edges.contains(&(
                            CanonicalZone::XyzMaterial,
                            CanonicalZone::XyzMaterial,
                        )),
                    "c{xyz_xfer_id} GetOverlayGroup -> Duel.Overlay must emit XyzMaterial -> XyzMaterial: {:?}",
                    prof
                );
                if matches!(xyz_xfer_id, 93777634 | 59479050 | 10275411) {
                    assert!(
                        !prof
                            .directed_edges
                            .contains(&(CanonicalZone::GY, CanonicalZone::XyzMaterial)),
                        "c{xyz_xfer_id} must not cross-pair unpaired XyzMaterial with GY target: {:?}",
                        prof
                    );
                }
                if matches!(xyz_xfer_id, 33113958 | 81816475) {
                    assert!(
                        !prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                            && !prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::XyzMaterial)),
                        "c{xyz_xfer_id} must not cross-pair unpaired XyzMaterial with OnField target/selection: {:?}",
                        prof
                    );
                }
                if xyz_xfer_id == 6812770 {
                    assert!(
                        prof.self_activate_ranges.contains(&CanonicalZone::GY)
                            && prof.all_zones.contains(&CanonicalZone::GY),
                        "c6812770 Performage Cup Tricker EVENT_TO_GRAVE detach trigger must retain GY in self_activate_ranges and all_zones: {:?}",
                        prof
                    );
                    assert_eq!(
                        prof.directed_edges,
                        BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::OnField),
                            (CanonicalZone::ExtraDeck, CanonicalZone::Hand),
                            (CanonicalZone::OnField, CanonicalZone::XyzMaterial),
                            (CanonicalZone::XyzMaterial, CanonicalZone::GY),
                            (CanonicalZone::XyzMaterial, CanonicalZone::XyzMaterial),
                        ]),
                        "c6812770 Performage Cup Tricker must emit exact edges for PZone attach (e1), Extra->Hand (e2), detach+SPSummon (e3), and XyzMaterial->XyzMaterial transfer (e4): {:?}",
                        prof
                    );
                }
            }

            // Defect 3: EFFECT_EXTRA_RITUAL_MATERIAL with GetOverlayGroup (Drytron Mu Beta Fafnir)
            let fafnir = get_lua_prof(1174075);
            assert!(
                fafnir.all_zones.contains(&CanonicalZone::XyzMaterial)
                    && fafnir.all_zones.contains(&CanonicalZone::GY)
                    && fafnir
                        .resolution_from_zones
                        .contains(&CanonicalZone::XyzMaterial)
                    && fafnir.resolution_to_zones.contains(&CanonicalZone::GY)
                    && fafnir
                        .directed_edges
                        .contains(&(CanonicalZone::XyzMaterial, CanonicalZone::GY)),
                "c1174075 Drytron Mu Beta Fafnir EFFECT_EXTRA_RITUAL_MATERIAL GetOverlayGroup must emit (XyzMaterial, GY): {:?}",
                fafnir
            );

            // Defect 4: Pre-allocated SetLabelObject(g) populated via AddCard / Merge on GetLabelObject()
            let lost_world = get_lua_prof(17228908);
            assert!(
                lost_world
                    .resolution_from_zones
                    .contains(&CanonicalZone::Hand)
                    && lost_world
                        .resolution_from_zones
                        .contains(&CanonicalZone::Deck)
                    && lost_world.resolution_to_zones.contains(&CanonicalZone::GY)
                    && !lost_world
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && lost_world
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && lost_world
                        .directed_edges
                        .contains(&(CanonicalZone::Deck, CanonicalZone::GY))
                    && !lost_world
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                "c17228908 Lost World pre-allocated Group SetLabelObject(g) + g:AddCard(tc) in reptg must emit (Hand, GY) and (Deck, GY) without fabricating (OnField, GY): {:?}",
                lost_world
            );

            let prealloc_merge_card = make_sample_card(
                99990079,
                "Synthetic Pre-Allocated LabelObject Merge Probe",
                CardType::SPELL | CardType::FIELD,
                "Sample text.",
            );
            let prealloc_merge_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
                    e1:SetCode(EFFECT_DESTROY_REPLACE)
                    e1:SetRange(LOCATION_FZONE)
                    e1:SetTarget(s.reptg)
                    e1:SetValue(function(e,tc) return tc:IsLocation(LOCATION_MZONE) end)
                    e1:SetOperation(s.repop)
                    c:RegisterEffect(e1)
                    local g=Group.CreateGroup()
                    g:KeepAlive()
                    e1:SetLabelObject(g)
                end
                function s.reptg(e,tp,eg,ep,ev,re,r,rp,chk)
                    if chk==0 then return Duel.IsExistingMatchingCard(Card.IsAbleToRemove,tp,LOCATION_HAND|LOCATION_GRAVE,0,1,nil) end
                    if Duel.SelectEffectYesNo(tp,e:GetHandler(),96) then
                        local tg=Duel.SelectMatchingCard(tp,Card.IsAbleToRemove,tp,LOCATION_HAND|LOCATION_GRAVE,0,1,1,nil)
                        e:GetLabelObject():Clear()
                        e:GetLabelObject():Merge(tg)
                        return true
                    else return false end
                end
                function s.repop(e,tp,eg,ep,ev,re,r,rp)
                    Duel.Remove(e:GetLabelObject(),POS_FACEUP,REASON_EFFECT|REASON_REPLACE)
                end
            "#;
            let prealloc_merge_prof =
                analyze_lua_script(prealloc_merge_lua, &prealloc_merge_card, &global_libs).unwrap();
            assert!(
                prealloc_merge_prof.resolution_from_zones
                    == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::GY])
                    && prealloc_merge_prof.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::Banished])
                    && prealloc_merge_prof.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::Banished),
                            (CanonicalZone::GY, CanonicalZone::Banished),
                        ]),
                "Chained e:GetLabelObject():Merge(tg) must populate set_label_object_loc_mask and pair exact replacement edges: {:?}",
                prealloc_merge_prof
            );

            // Defect 5: Passive cost/summon-material substitute markers in cards_specific_functions.lua
            let revealer = get_lua_prof(18319762);
            assert!(
                revealer.self_activate_ranges.contains(&CanonicalZone::GY)
                    && revealer.cost_zones.contains(&CanonicalZone::Hand)
                    && !revealer.cost_zones.contains(&CanonicalZone::Banished)
                    && revealer.resolution_from_zones.contains(&CanonicalZone::GY)
                    && revealer
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && revealer.all_zones.contains(&CanonicalZone::Banished)
                    && revealer
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::GY))
                    && revealer
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && !revealer
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::GY))
                    && !revealer.aura_scope_zones.contains(&CanonicalZone::GY),
                "c18319762 Revealer of the Ice Barrier must emit Hand -> GY discard cost and SelfRange::GY + (GY, Banished) substitute without Banished cost, (GY, GY), or GY aura: {:?}",
                revealer
            );

            let paradox_gear = get_lua_prof(48829461);
            assert!(
                paradox_gear.aura_scope_zones.is_empty()
                    && paradox_gear.self_activate_ranges == BTreeSet::from([CanonicalZone::GY])
                    && paradox_gear
                        .resolution_from_zones
                        .contains(&CanonicalZone::GY)
                    && paradox_gear
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && paradox_gear
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && paradox_gear.all_zones.contains(&CanonicalZone::Banished)
                    && paradox_gear
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Banished))
                    && paradox_gear
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c48829461 Malefic Paradox Gear SetCode(id) substitute must emit SelfRange={{GY}}, (GY, Banished), and (OnField, Banished) with empty aura_scope_zones: {:?}",
                paradox_gear
            );

            let void_expansion = get_lua_prof(34822850);
            assert!(
                void_expansion.aura_scope_zones == BTreeSet::from([CanonicalZone::OnField])
                    && !void_expansion.all_zones.contains(&CanonicalZone::Hand)
                    && void_expansion.all_zones.contains(&CanonicalZone::GY)
                    && void_expansion.all_zones.contains(&CanonicalZone::OnField)
                    && void_expansion.all_zones.contains(&CanonicalZone::Banished)
                    && void_expansion
                        .resolution_from_zones
                        .contains(&CanonicalZone::OnField)
                    && void_expansion
                        .resolution_to_zones
                        .contains(&CanonicalZone::Banished)
                    && void_expansion
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Banished)),
                "c34822850 Void Expansion SetCode(id) Infernoid substitute must record GY in all_zones and emit (OnField, Banished) without Hand/GY aura pollution: {:?}",
                void_expansion
            );

            // State-based floodgate EVENT_ADJUST + Duel.Readjust() board sends/destructions
            for adjust_send_id in [
                53334471u32, // Gozen Match
                90846359,    // Rivalry of Warlords
                23931679,    // Ocean Dragon Lord - Kairyu-Shin
                19406822,    // Kotodama
                78637313,    // Call of Darkness
            ] {
                let prof = get_lua_prof(adjust_send_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.all_zones.contains(&CanonicalZone::GY)
                        && prof.resolution_from_zones.contains(&CanonicalZone::OnField)
                        && prof.resolution_to_zones.contains(&CanonicalZone::GY)
                        && prof
                            .directed_edges
                            .contains(&(CanonicalZone::OnField, CanonicalZone::GY)),
                    "c{adjust_send_id} EVENT_ADJUST + Duel.Readjust() state-based board send/destroy must emit OnField -> GY: {:?}",
                    prof
                );
                if adjust_send_id == 23931679 {
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand)),
                        "c23931679 Ocean Dragon Lord - Kairyu-Shin must preserve search Deck -> Hand alongside OnField -> GY: {:?}",
                        prof
                    );
                }
            }

            // utility.lua :NegateEffects / :Update* wrappers & :ForEach / Group.ForEach callbacks
            for wrapper_onfield_id in [
                54693926u32, // Dark Ruler No More (g:Iter -> tc:NegateEffects)
                22634473,    // Destined Rivals (g:Iter -> tc:NegateEffects)
                95382988, // Regenesis Commands (g:Split + Iter -> NegateEffects / RegisterEffect)
                21522601, // Witchcrafter Madame Verre (GetBattleMonster + g:Iter -> NegateEffects)
                16734927, // Ectoplasmic Fortification (g:Iter -> tc:UpdateAttack)
                55888045, // Number C106: Giant Red Hand (g:ForEach -> tc:NegateEffects)
                11808215, // Dice Dungeon (g1:ForEach(s.atkchange, ...))
            ] {
                let prof = get_lua_prof(wrapper_onfield_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                    "c{wrapper_onfield_id} :NegateEffects / :Update* / :ForEach board resolution must record OnField in all_zones without AuraScope leak: {:?}",
                    prof
                );
                if matches!(wrapper_onfield_id, 16734927 | 11808215) {
                    assert!(
                        prof.directed_edges
                            .contains(&(CanonicalZone::Deck, CanonicalZone::Hand))
                            && !prof
                                .directed_edges
                                .contains(&(CanonicalZone::OnField, CanonicalZone::Hand)),
                        "c{wrapper_onfield_id} non-moving MZONE :Iter/:ForEach must not cross-pair with Deck -> Hand search: {:?}",
                        prof
                    );
                }
            }

            // Read-only :ForEach stat accumulators must not leak precondition/query zones
            let darkfluid = get_lua_prof(68934651); // Firewall Dragon Darkfluid
            assert!(
                darkfluid.all_zones.contains(&CanonicalZone::OnField)
                    && !darkfluid.all_zones.contains(&CanonicalZone::GY),
                "c68934651 Firewall Dragon Darkfluid chained GetMatchingGroup(GRAVE):ForEach(tottype accumulator) must not leak GY into all_zones: {:?}",
                darkfluid
            );
            let tlakalel = get_lua_prof(82319644); // Tlakalel, His Malevolent Majesty
            assert_eq!(
                tlakalel.directed_edges,
                BTreeSet::from([(CanonicalZone::OnField, CanonicalZone::GY)]),
                "c82319644 Tlakalel material :ForEach(GetBaseAttack sum) must remain read-only and emit exact (OnField, GY): {:?}",
                tlakalel
            );

            let foreach_probe_card = make_sample_card(
                99990080,
                "Synthetic Group.ForEach & Read-Only Helper Probe",
                CardType::SPELL,
                "Sample text.",
            );
            let foreach_probe_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetCode(EVENT_FREE_CHAIN)
                    e1:SetOperation(s.activate)
                    c:RegisterEffect(e1)
                end
                function s.ro_acc(tc)
                    return tc:GetAttack()
                end
                function s.activate(e,tp,eg,ep,ev,re,r,rp)
                    local c=e:GetHandler()
                    local g_gy=Duel.GetMatchingGroup(Card.IsMonster,tp,LOCATION_GRAVE,0,nil)
                    g_gy:ForEach(s.ro_acc)
                    local g_fld=Duel.GetMatchingGroup(Card.IsFaceup,tp,0,LOCATION_MZONE,nil)
                    Group.ForEach(g_fld,Card.NegateEffects,c)
                end
            "#;
            let foreach_probe_prof =
                analyze_lua_script(foreach_probe_lua, &foreach_probe_card, &global_libs).unwrap();
            assert!(
                foreach_probe_prof.all_zones == BTreeSet::from([CanonicalZone::OnField])
                    && foreach_probe_prof.aura_scope_zones.is_empty()
                    && foreach_probe_prof.directed_edges.is_empty(),
                "Group.ForEach(g_fld, Card.NegateEffects, c) must record OnField while read-only g_gy:ForEach(s.ro_acc) must not leak GY: {:?}",
                foreach_probe_prof
            );

            // Duel.GetBattleMonster & activated non-moving EFFECT_TYPE_SINGLE on on-field cards/groups
            for battle_or_field_single_id in [
                6622715u32, // Encode Talker (GetAttacker + GetLinkedGroup -> RegisterEffect)
                58995660, // First Striker Advantage (GetBattleMonster + GetChainData -> UpdateAttack/RegisterEffect)
                10584050, // Springans Blast! (GetFieldCard(1-tp, LOCATION_MZONE) -> RegisterEffect)
                34989413, // Reprodocus (GetLinkedGroup -> Iter -> RegisterEffect)
                34293667, // Ice Barrier (local _,bc=GetBattleMonster + SetTargetCard -> GetFirstTarget -> NegateEffects)
                59627393, // Number 105: Battlin' Boxer Star Cestus (local bc1,bc2=GetBattleMonster -> NegateEffects/RegisterEffect)
                65472618, // Dragodies, the Empowered Warrior (GetBattleMonster + SetLabelObject -> RegisterEffect)
            ] {
                let prof = get_lua_prof(battle_or_field_single_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                    "c{battle_or_field_single_id} activated on-field single-effect grant must record OnField in all_zones without AuraScope leak: {:?}",
                    prof
                );
                if battle_or_field_single_id == 34293667 {
                    assert!(
                        prof.target_zones.is_empty(),
                        "c34293667 Ice Barrier non-targeting SetTargetCard(bc) must not fabricate target_zones: {:?}",
                        prof
                    );
                }
            }

            // Delegated cross-script SetCode(id) / CARD_DARK_SANCTUARY (c16625614 Dark Sanctuary)
            let dark_sanctuary = get_lua_prof(16625614);
            assert!(
                dark_sanctuary.all_zones
                    == BTreeSet::from([
                        CanonicalZone::Hand,
                        CanonicalZone::Deck,
                        CanonicalZone::OnField,
                    ])
                    && dark_sanctuary.aura_scope_zones.is_empty()
                    && dark_sanctuary.resolution_from_zones
                        == BTreeSet::from([CanonicalZone::Hand, CanonicalZone::Deck])
                    && dark_sanctuary.resolution_to_zones
                        == BTreeSet::from([CanonicalZone::OnField])
                    && dark_sanctuary.directed_edges
                        == BTreeSet::from([
                            (CanonicalZone::Hand, CanonicalZone::OnField),
                            (CanonicalZone::Deck, CanonicalZone::OnField),
                        ]),
                "c16625614 Dark Sanctuary delegated CARD_DARK_SANCTUARY SetCode(id) must emit Hand/Deck -> OnField: {:?}",
                dark_sanctuary
            );

            // Zone-locking / zone-forcing / zone-cap passive vs activated field effects
            for passive_zone_lock_id in [
                48605591u32, // Terminal World NEXT (EFFECT_MAX_MZONE / EFFECT_MAX_SZONE)
                90502999,    // Ground Collapse (EFFECT_DISABLE_FIELD)
                90140980,    // Ojama King (EFFECT_DISABLE_FIELD)
                40391316,    // Ojama Knight (EFFECT_DISABLE_FIELD)
            ] {
                let prof = get_lua_prof(passive_zone_lock_id);
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                        && prof.all_zones.contains(&CanonicalZone::OnField),
                    "c{passive_zone_lock_id} passive zone-lock/cap effect must record OnField in aura_scope_zones and all_zones: {:?}",
                    prof
                );
            }
            for act_zone_lock_id in [
                50696588u32, // Dai Dance (SelectDisableField + dynamic EFFECT_FORCE_MZONE)
                97466438,    // Zany Zebra (SelectDisableField + dynamic EFFECT_DISABLE_FIELD)
                92065772,    // Numbing Grub in the Ice Barrier (dynamic EFFECT_DISABLE_FIELD)
                42517468,    // Ojama Pink (SelectDisableField + dynamic EFFECT_DISABLE_FIELD)
                75713017,    // Prometeor, the Burning Star (dynamic EFFECT_DISABLE_FIELD)
            ] {
                let prof = get_lua_prof(act_zone_lock_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                    "c{act_zone_lock_id} activated SelectDisableField / dynamic zone-lock effect must record OnField in all_zones without polluting aura_scope_zones: {:?}",
                    prof
                );
            }

            // Rangeless passive EFFECT_FUSION_SUBSTITUTE self-location via SetCondition
            let patchwork_fluffal = get_lua_prof(81481818);
            assert!(
                patchwork_fluffal
                    .aura_scope_zones
                    .contains(&CanonicalZone::OnField)
                    && patchwork_fluffal
                        .all_zones
                        .contains(&CanonicalZone::OnField),
                "c81481818 Patchwork Fluffal SetRange-based EFFECT_FUSION_SUBSTITUTE must record OnField in aura_scope_zones and all_zones: {:?}",
                patchwork_fluffal
            );
            for fusion_sub_id in [
                53493204u32, // Goddess with the Third Eye
                50259460,    // Versago the Destroyer
                79109599,    // King of the Swamp
                84040113,    // Muddy Mudragon (LOCATION_ONFIELD | LOCATION_GRAVE)
            ] {
                let prof = get_lua_prof(fusion_sub_id);
                let expects_hand = fusion_sub_id != 84040113;
                assert!(
                    prof.aura_scope_zones.contains(&CanonicalZone::OnField)
                        && prof.aura_scope_zones.contains(&CanonicalZone::GY)
                        && prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.all_zones.contains(&CanonicalZone::GY)
                        && prof.aura_scope_zones.contains(&CanonicalZone::Hand) == expects_hand,
                    "c{fusion_sub_id} rangeless passive EFFECT_FUSION_SUBSTITUTE must populate aura_scope_zones and all_zones from SetCondition self location: {:?}",
                    prof
                );
            }

            // Battler getters, single-trigger battler grants, summon-eg grants, & RESETS_STANDARD_EXC_GRAVE
            for onfield_grant_id in [
                55496220u32, // Cipher Interference
                8384771,     // Performapal Gumgumouton
                63583431,    // Gogogo Talisman
                67232306,    // Mirror Mail
                93149655,    // Odd-Eyes Phantom Dragon
                72043279,    // Supreme King's Castle
                25132288,    // Light End Dragon
                31173519,    // Rai Rider
                30860696,    // Rocket Warrior
                43426903,    // Reptilianne Gorgon
                11429811,    // Warning Point
                2148918,     // Armor Ninjitsu Art of Rust Mist
                60349525,    // Cracking Dragon
                62325062,    // Adhesion Trap Hole
                58793369,    // Drytron Fafnir
                97170107,    // Shining Elf
            ] {
                let prof = get_lua_prof(onfield_grant_id);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && !prof.aura_scope_zones.contains(&CanonicalZone::OnField),
                    "c{onfield_grant_id} battler / summon-eg dynamic grant must record OnField in all_zones without AuraScope leak: {:?}",
                    prof
                );
            }
            for exc_grave_id in [
                76650663u32, // Ally of Justice Nullfier
                5284653,     // Evilswarm Obliviwisp
                10509340,    // Ancient Gear Beast
                53982768,    // Dark Ruler Ha Des
                5309481,     // Revived King Ha Des
                54702678,    // Barbaroid, the Ultimate Battle Machine
            ] {
                let prof = get_lua_prof(exc_grave_id);
                let expects_gy_aura = matches!(exc_grave_id, 53982768 | 5309481);
                assert!(
                    prof.all_zones.contains(&CanonicalZone::OnField)
                        && prof.all_zones.contains(&CanonicalZone::GY)
                        && prof.aura_scope_zones.contains(&CanonicalZone::GY) == expects_gy_aura,
                    "c{exc_grave_id} persistent battle negation (RESETS_STANDARD_EXC_GRAVE / ~RESET_TOGRAVE) must record OnField+GY in all_zones and GY aura iff passive FIELD: {:?}",
                    prof
                );
            }

            // Duel.SetTargetCard control-change & formal-param flipped_ctrl_helpers
            for stc_opp_ctrl_id in [
                42899204u32, // Evil Eye Mesmerism
                59695933,    // Intercept
                39765115,    // Splash Capture
                72287557,    // Chthonian Polymer
                59011257,    // Fallin' Cheatah
            ] {
                let prof = get_lua_prof(stc_opp_ctrl_id);
                assert!(
                    prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                        && prof.target_controllers
                            == BTreeSet::from([SimpleController::OpponentControl]),
                    "c{stc_opp_ctrl_id} SetTargetCard control-change / formal-param helper flip must infer TargetZones={{OnField}} and TargetController={{OpponentControl}}: {:?}",
                    prof
                );
            }

            // Multi-target Duel.SetTargetCard combining eg with SelectTarget / SelectMatchingCard
            let dark_renewal = get_lua_prof(9287078); // Dark Renewal
            assert!(
                dark_renewal.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && dark_renewal.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl, SimpleController::Either]),
                "c9287078 Dark Renewal SetTargetCard(eg:FilterSelect) + SelectTarget(MZONE, 0) must emit TargetController={{SelfControl, Either}}: {:?}",
                dark_renewal
            );
            let barian_untopia = get_lua_prof(30761649); // Barian Untopia
            assert!(
                barian_untopia.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && barian_untopia.target_controllers
                        == BTreeSet::from([
                            SimpleController::OpponentControl,
                            SimpleController::Either,
                        ]),
                "c30761649 Barian Untopia SetTargetCard(g + xyzc) must preserve both OpponentControl and eg Either: {:?}",
                barian_untopia
            );
            let addcard_eg_card = make_sample_card(
                99990081,
                "Synthetic Multi-Target AddCard eg Probe",
                CardType::TRAP,
                "Sample text.",
            );
            let addcard_eg_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetCode(EVENT_SPSUMMON_SUCCESS)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    if chkc then return false end
                    local sc=eg:Filter(Card.IsCanBeEffectTarget,nil,e):GetFirst()
                    if chk==0 then return sc and Duel.IsExistingMatchingCard(Card.IsCanBeEffectTarget,tp,LOCATION_MZONE,0,1,sc,e) end
                    local g=Duel.SelectMatchingCard(tp,Card.IsCanBeEffectTarget,tp,LOCATION_MZONE,0,1,1,sc,e)
                    g:AddCard(sc)
                    Duel.SetTargetCard(g)
                    Duel.SetOperationInfo(0,CATEGORY_DESTROY,g,2,0,0)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local g=Duel.GetTargetCards(e)
                    if #g>0 then Duel.Destroy(g,REASON_EFFECT) end
                end
            "#;
            let addcard_eg_prof =
                analyze_lua_script(addcard_eg_lua, &addcard_eg_card, &global_libs).unwrap();
            assert!(
                addcard_eg_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && addcard_eg_prof.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl, SimpleController::Either]),
                "g:AddCard(sc) from eg into Duel.SetTargetCard(g) must emit TargetController={{SelfControl, Either}}: {:?}",
                addcard_eg_prof
            );

            // Card.GetAttackableTarget / :GetAttackableTarget() & battler IsControler precondition isolation
            for attackable_self_id in [
                59560625u32, // Shift (ModernPsct)
                68823957,    // Subterror Nemesis Defender (EarlyPsct)
                21558682,    // Jam Defender
            ] {
                let prof = get_lua_prof(attackable_self_id);
                assert!(
                    prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                        && prof.target_controllers
                            == BTreeSet::from([SimpleController::SelfControl]),
                    "c{attackable_self_id} Duel.GetAttacker():GetAttackableTarget() battle redirection must emit TargetController={{SelfControl}} without Either/OpponentControl leak: {:?}",
                    prof
                );
            }
            let mutant_mindmaster = get_lua_prof(11508758); // Mutant Mindmaster
            assert!(
                mutant_mindmaster.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && mutant_mindmaster.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl])
                    && mutant_mindmaster.all_zones.contains(&CanonicalZone::OnField),
                "c11508758 Mutant Mindmaster must preserve TargetController={{OpponentControl}} and OnField: {:?}",
                mutant_mindmaster
            );
            let self_attackable_card = make_sample_card(
                99990082,
                "Synthetic Card.GetAttackableTarget Self Receiver Probe",
                CardType::MONSTER | CardType::EFFECT,
                "Sample text.",
            );
            let self_attackable_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetCode(EVENT_ATTACK_ANNOUNCE)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local c=e:GetHandler()
                    local ag=Card.GetAttackableTarget(c)
                    if chkc then return ag:IsContains(chkc) and chkc:IsCanBeEffectTarget(e) end
                    if chk==0 then return ag:IsExists(Card.IsCanBeEffectTarget,1,nil,e) end
                    local g=ag:FilterSelect(tp,Card.IsCanBeEffectTarget,1,1,nil,e)
                    Duel.SetTargetCard(g)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let self_attackable_prof =
                analyze_lua_script(self_attackable_lua, &self_attackable_card, &global_libs)
                    .unwrap();
            assert!(
                self_attackable_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && self_attackable_prof.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl]),
                "Card.GetAttackableTarget(c) on handler must resolve to (0, LOC_MZONE) OpponentControl: {:?}",
                self_attackable_prof
            );

            // eval_s_o_args with opp_player_vars, :GetPreviousControler(), and unpaired vs paired Duel.GetTurnPlayer()
            let yellow_duston = get_lua_prof(16366810); // Yellow Duston
            assert!(
                yellow_duston.target_zones == BTreeSet::from([CanonicalZone::GY])
                    && yellow_duston.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "c16366810 Yellow Duston SelectTarget(..., prec, LOCATION_GRAVE, 0, ...) via GetPreviousControler() must emit TargetController={{Either}}: {:?}",
                yellow_duston
            );
            let green_duston = get_lua_prof(52182715); // Green Duston
            assert!(
                green_duston.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && green_duston.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "c52182715 Green Duston SelectTarget(..., prec, LOCATION_ONFIELD, 0, ...) via GetPreviousControler() must emit TargetController={{Either}}: {:?}",
                green_duston
            );
            let trapeze_magician = get_lua_prof(17016362); // Performage Trapeze Magician (EarlyPsct)
            assert!(
                trapeze_magician.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && trapeze_magician.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "c17016362 Performage Trapeze Magician unpaired turnp=Duel.GetTurnPlayer() SelectTarget must emit TargetController={{Either}}: {:?}",
                trapeze_magician
            );
            let soul_demolition = get_lua_prof(76297408); // Soul Demolition
            assert!(
                soul_demolition.target_zones == BTreeSet::from([CanonicalZone::GY])
                    && soul_demolition.target_controllers
                        == BTreeSet::from([
                            SimpleController::SelfControl,
                            SimpleController::OpponentControl,
                        ]),
                "c76297408 Soul Demolition paired sel_player / 1-sel_player must preserve TargetController={{SelfControl, OpponentControl}} without fabricating Either: {:?}",
                soul_demolition
            );
            let opp_pov_card = make_sample_card(
                99990083,
                "Synthetic opp_player_vars SelectTarget POV Probe",
                CardType::SPELL,
                "Sample text.",
            );
            let opp_pov_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetCode(EVENT_FREE_CHAIN)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local opp=1-tp
                    if chkc then return chkc:IsLocation(LOCATION_MZONE) and chkc:IsControler(opp) end
                    if chk==0 then return Duel.IsExistingTarget(nil,opp,LOCATION_MZONE,0,1,nil) end
                    Duel.SelectTarget(tp,nil,opp,LOCATION_MZONE,0,1,1,nil)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let opp_pov_prof =
                analyze_lua_script(opp_pov_lua, &opp_pov_card, &global_libs).unwrap();
            assert!(
                opp_pov_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && opp_pov_prof.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl]),
                "Duel.SelectTarget(tp, nil, opp, LOCATION_MZONE, 0, ...) with local opp=1-tp must swap (s, o) to OpponentControl: {:?}",
                opp_pov_prof
            );

            // Positional formal-parameter helper controller polarity (multi-player params & neutral player args)
            let multi_param_helper_card = make_sample_card(
                99990084,
                "Synthetic Positional Formal-Param Helper Polarity Probe",
                CardType::TRAP,
                "Sample text.",
            );
            let multi_param_helper_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetCode(EVENT_SPSUMMON_SUCCESS)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.filter(c,e,tp,opp)
                    return c:IsLocation(LOCATION_MZONE) and c:IsControler(opp) and c:IsCanBeEffectTarget(e)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local opp=1-tp
                    if chkc then return eg:IsContains(chkc) and s.filter(chkc,e,tp,opp) end
                    if chk==0 then return eg:IsExists(s.filter,1,nil,e,tp,opp) end
                    local g=eg:FilterSelect(tp,s.filter,1,1,nil,e,tp,opp)
                    Duel.SetTargetCard(g)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let multi_param_helper_prof = analyze_lua_script(
                multi_param_helper_lua,
                &multi_param_helper_card,
                &global_libs,
            )
            .unwrap();
            assert!(
                multi_param_helper_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && multi_param_helper_prof.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl]),
                "s.filter(c, e, tp, opp) checking c:IsControler(opp) called with (e, tp, opp) must emit OpponentControl, not Either: {:?}",
                multi_param_helper_prof
            );

            let neutral_param_helper_card = make_sample_card(
                99990085,
                "Synthetic Neutral Formal-Param Helper Polarity Probe",
                CardType::TRAP,
                "Sample text.",
            );
            let neutral_param_helper_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_ACTIVATE)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetCode(EVENT_SPSUMMON_SUCCESS)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.filter(c,e,p)
                    return c:IsLocation(LOCATION_MZONE) and c:IsControler(p) and c:IsCanBeEffectTarget(e)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local turnp=Duel.GetTurnPlayer()
                    if chkc then return eg:IsContains(chkc) and s.filter(chkc,e,turnp) end
                    if chk==0 then return eg:IsExists(s.filter,1,nil,e,turnp) end
                    local g=eg:FilterSelect(tp,s.filter,1,1,nil,e,turnp)
                    Duel.SetTargetCard(g)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let neutral_param_helper_prof = analyze_lua_script(
                neutral_param_helper_lua,
                &neutral_param_helper_card,
                &global_libs,
            )
            .unwrap();
            assert!(
                neutral_param_helper_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && neutral_param_helper_prof.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "s.filter(c, e, p) checking c:IsControler(p) called with neutral Duel.GetTurnPlayer() must emit Either, not SelfControl: {:?}",
                neutral_param_helper_prof
            );

            // Persistent battle-destruction GY negation via EFFECT_CANNOT_TRIGGER / EFFECT_CANNOT_ACTIVATE
            let diffusion_wave = get_lua_prof(87880531); // Diffusion Wave-Motion
            assert!(
                diffusion_wave.all_zones.contains(&CanonicalZone::OnField)
                    && diffusion_wave.all_zones.contains(&CanonicalZone::GY)
                    && !diffusion_wave.aura_scope_zones.contains(&CanonicalZone::GY),
                "c87880531 Diffusion Wave-Motion EVENT_BATTLED EFFECT_CANNOT_TRIGGER with ~RESET_TOGRAVE must record GY in all_zones without GY AuraScope: {:?}",
                diffusion_wave
            );
            let ogama = get_lua_prof(645794); // Majespecter Toad - Ogama
            assert!(
                ogama.all_zones == BTreeSet::from([CanonicalZone::Deck, CanonicalZone::OnField])
                    && !ogama.all_zones.contains(&CanonicalZone::GY),
                "c645794 Majespecter Toad - Ogama Duel.SSet turn-set EFFECT_CANNOT_TRIGGER must keep all_zones={{Deck, OnField}} without GY: {:?}",
                ogama
            );

            // Battler SetTargetCard controller invariants:
            // (a) Both-battlers (attacker + attack target) emit {SelfControl, OpponentControl}
            for both_battlers_id in [
                92890308u32, // Morphtransition
                72885174,    // Slip of Fortune
            ] {
                let prof = get_lua_prof(both_battlers_id);
                assert!(
                    prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                        && prof.target_controllers
                            == BTreeSet::from([
                                SimpleController::SelfControl,
                                SimpleController::OpponentControl,
                            ]),
                    "c{both_battlers_id} targeting both battlers must emit {{SelfControl, OpponentControl}}: {:?}",
                    prof
                );
            }
            // (b) Constrained / SINGLE single-battler triggers preserve OpponentControl
            for opp_battler_id in [
                56120475u32, // Sakuretsu Armor
                92773018,    // Cybernetic Hidden Technology
                22201234,    // Lightsworn Barrier
                84243274,    // VWXYZ-Dragon Catapult Cannon
                93830681,    // Friller Rabca
            ] {
                let prof = get_lua_prof(opp_battler_id);
                assert!(
                    prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                        && prof.target_controllers
                            == BTreeSet::from([SimpleController::OpponentControl]),
                    "c{opp_battler_id} opponent battler target must preserve OpponentControl: {:?}",
                    prof
                );
            }
            // (c) Unoriented single-battler SetTargetCard with non-controller SetCondition emits Either
            let mask_of_weakness = get_lua_prof(57882509); // Mask of Weakness
            assert!(
                mask_of_weakness.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && mask_of_weakness.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "c57882509 Mask of Weakness SetCondition(aux.StatChangeDamageStepCondition) + Duel.SetTargetCard(Duel.GetAttacker()) must emit Either, not OpponentControl: {:?}",
                mask_of_weakness
            );
            // (d) Mutually-exclusive single-battler if/else branches targeting tp's battler emit SelfControl
            let cyber_ogre = get_lua_prof(64268668); // Cyber Ogre
            assert!(
                cyber_ogre.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && cyber_ogre.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                "c64268668 Cyber Ogre mutually-exclusive `if a:IsControler(tp) then SetTargetCard(a) else SetTargetCard(d)` must emit SelfControl, not {{SelfControl, OpponentControl}}: {:?}",
                cyber_ogre
            );
            let battler_probe_card = make_sample_card(
                99990087,
                "Synthetic Battler TurnPlayer & Branch Orientation Probe",
                CardType::TRAP,
                "Sample text.",
            );
            for (probe_lbl, probe_lua, expected_ctrls) in [
                (
                    "IsTurnPlayer(tp) + GetAttacker()",
                    r#"
                        local s,id=GetID()
                        function s.initial_effect(c)
                            local e1=Effect.CreateEffect(c)
                            e1:SetType(EFFECT_TYPE_ACTIVATE)
                            e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                            e1:SetCode(EVENT_ATTACK_ANNOUNCE)
                            e1:SetCondition(function(e,tp) return Duel.IsTurnPlayer(tp) end)
                            e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                                if chk==0 then return true end
                                Duel.SetTargetCard(Duel.GetAttacker())
                            end)
                            c:RegisterEffect(e1)
                        end
                    "#,
                    BTreeSet::from([SimpleController::SelfControl]),
                ),
                (
                    "GetTurnPlayer()~=tp + GetAttacker() + unrelated ctrl_self filter",
                    r#"
                        local s,id=GetID()
                        function s.initial_effect(c)
                            local e1=Effect.CreateEffect(c)
                            e1:SetType(EFFECT_TYPE_ACTIVATE)
                            e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                            e1:SetCode(EVENT_ATTACK_ANNOUNCE)
                            e1:SetCondition(s.con)
                            e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                                if chk==0 then return true end
                                Duel.SetTargetCard(Duel.GetAttacker())
                            end)
                            c:RegisterEffect(e1)
                        end
                        function s.cf(c,tp) return c:IsControler(tp) end
                        function s.con(e,tp)
                            return Duel.GetTurnPlayer()~=tp
                                and Duel.IsExistingMatchingCard(s.cf,tp,LOCATION_MZONE,0,1,nil,tp)
                        end
                    "#,
                    BTreeSet::from([SimpleController::OpponentControl]),
                ),
                (
                    "Ternary `a:IsControler(tp) and a or d` single-battler",
                    r#"
                        local s,id=GetID()
                        function s.initial_effect(c)
                            local e1=Effect.CreateEffect(c)
                            e1:SetType(EFFECT_TYPE_ACTIVATE)
                            e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                            e1:SetCode(EVENT_ATTACK_ANNOUNCE)
                            e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                                local a=Duel.GetAttacker()
                                local d=Duel.GetAttackTarget()
                                if chk==0 then return a and d end
                                Duel.SetTargetCard(a:IsControler(tp) and a or d)
                            end)
                            c:RegisterEffect(e1)
                        end
                    "#,
                    BTreeSet::from([SimpleController::SelfControl]),
                ),
                (
                    "Simultaneous Group.FromCards(a, d) both battlers",
                    r#"
                        local s,id=GetID()
                        function s.initial_effect(c)
                            local e1=Effect.CreateEffect(c)
                            e1:SetType(EFFECT_TYPE_ACTIVATE)
                            e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                            e1:SetCode(EVENT_ATTACK_ANNOUNCE)
                            e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                                local a=Duel.GetAttacker()
                                local d=Duel.GetAttackTarget()
                                if chk==0 then return a and d end
                                Duel.SetTargetCard(Group.FromCards(a,d))
                            end)
                            c:RegisterEffect(e1)
                        end
                    "#,
                    BTreeSet::from([
                        SimpleController::SelfControl,
                        SimpleController::OpponentControl,
                    ]),
                ),
            ] {
                let p = analyze_lua_script(probe_lua, &battler_probe_card, &global_libs).unwrap();
                assert_eq!(
                    p.target_controllers, expected_ctrls,
                    "Battler probe '{probe_lbl}' controller mismatch: {:?}",
                    p
                );
            }
            // (e) Direct Duel.SetTargetCard(eg) on single-battler EVENT_BE_BATTLE_TARGET with con_sum controller check
            let d_shield = get_lua_prof(62868900); // D - Shield
            assert!(
                d_shield.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && d_shield.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                "c62868900 D - Shield direct Duel.SetTargetCard(eg) on EVENT_BE_BATTLE_TARGET must emit SelfControl: {:?}",
                d_shield
            );

            // Symmetric intrinsic group getters piped through :Match / :Filter / :FilterSelect
            let angelechy = get_lua_prof(81797573); // Angelechy Enlisted
            assert!(
                angelechy.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && angelechy.target_controllers
                        == BTreeSet::from([SimpleController::OpponentControl]),
                "c81797573 Angelechy Enlisted :GetColumnGroup():Match(s.banfilter, ...):FilterSelect(...) must narrow TargetController to OpponentControl: {:?}",
                angelechy
            );
            let linked_filter_card = make_sample_card(
                99990086,
                "Synthetic Symmetric Intrinsic Group Filter Narrowing Probe",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "Sample text.",
            );
            let linked_filter_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetRange(LOCATION_MZONE)
                    e1:SetTarget(s.tg1)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.self_filter(c,tp)
                    return c:IsControler(tp)
                end
                function s.tg1(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local lg=e:GetHandler():GetLinkedGroup():Filter(s.self_filter,nil,tp)
                    if chkc then return lg:IsContains(chkc) end
                    if chk==0 then return lg:IsExists(Card.IsCanBeEffectTarget,1,nil,e) end
                    local g=lg:FilterSelect(tp,Card.IsCanBeEffectTarget,1,1,nil,e)
                    Duel.SetTargetCard(g)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let linked_filter_prof =
                analyze_lua_script(linked_filter_lua, &linked_filter_card, &global_libs).unwrap();
            assert!(
                linked_filter_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && linked_filter_prof.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                ":GetLinkedGroup():Filter(s.self_filter, nil, tp) piped to Duel.SetTargetCard must narrow to SelfControl: {:?}",
                linked_filter_prof
            );
            let non_cand_filter_card = make_sample_card(
                99990088,
                "Synthetic Non-Candidate Filter Subject Isolation Probe",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "Sample text.",
            );
            let non_cand_filter_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_DESTROY)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                    e1:SetRange(LOCATION_MZONE)
                    e1:SetTarget(s.tg)
                    e1:SetOperation(s.op)
                    c:RegisterEffect(e1)
                end
                function s.other_self(c,tp)
                    return c:IsControler(tp)
                end
                function s.f_col(tc,e,tp)
                    return tc:IsCanBeEffectTarget(e)
                        and tc:GetColumnGroup():IsExists(Card.IsControler,1,nil,tp)
                        and Duel.IsExistingMatchingCard(s.other_self,tp,LOCATION_MZONE,LOCATION_MZONE,1,nil,tp)
                end
                function s.tg(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                    local lg=e:GetHandler():GetLinkedGroup():Filter(s.f_col,nil,e,tp)
                    if chk==0 then return #lg>0 end
                    local g=lg:Select(tp,1,1,nil)
                    Duel.SetTargetCard(g)
                end
                function s.op(e,tp,eg,ep,ev,re,r,rp)
                    local tc=Duel.GetFirstTarget()
                    if tc and tc:IsRelateToEffect(e) then Duel.Destroy(tc,REASON_EFFECT) end
                end
            "#;
            let non_cand_filter_prof =
                analyze_lua_script(non_cand_filter_lua, &non_cand_filter_card, &global_libs)
                    .unwrap();
            assert!(
                non_cand_filter_prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && non_cand_filter_prof.target_controllers
                        == BTreeSet::from([SimpleController::Either]),
                "IsControler checks on tc:GetColumnGroup() or nested IsExistingMatchingCard inside filter callback must not narrow candidate param0 away from Either: {:?}",
                non_cand_filter_prof
            );

            // LabelObject SetTargetCard without Card.IsCanBeEffectTarget must not leak chk==0 IsExistingMatchingCard zones
            let zexal_field = get_lua_prof(95856586); // Zexal Field
            assert!(
                zexal_field.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && zexal_field.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                "c95856586 Zexal Field LabelObject SetTargetCard + chk==0 IsExistingMatchingCard(LOCATION_GRAVE|LOCATION_EXTRA) must emit target_zones={{OnField}} and target_controllers={{SelfControl}} without leaking GY: {:?}",
                zexal_field
            );

            // Shared Group.CreateGroup() sibling LabelObject link in compute_stc_fallback_locs
            let captain_tenacious = get_lua_prof(77608643); // Destiny HERO - Captain Tenacious
            assert!(
                captain_tenacious.target_zones == BTreeSet::from([CanonicalZone::GY])
                    && captain_tenacious.target_controllers
                        == BTreeSet::from([SimpleController::SelfControl]),
                "c77608643 Destiny HERO - Captain Tenacious shared Group.CreateGroup() LabelObject tracker must resolve target_zones={{GY}} and target_controllers={{SelfControl}}: {:?}",
                captain_tenacious
            );

            // Curried local handler factories (FnRef::Call binding location masks & boolean literals)
            for symphonic_id in [
                94331452u32, // Symphonic Warrior Drumss
                31826057,    // Symphonic Warrior Piaano
            ] {
                let prof = get_lua_prof(symphonic_id);
                assert!(
                    prof.target_zones == BTreeSet::from([CanonicalZone::OnField])
                        && prof.target_controllers
                            == BTreeSet::from([
                                SimpleController::SelfControl,
                                SimpleController::Either,
                            ]),
                    "c{symphonic_id} curried s.target(LOCATION_MZONE) + s.target(0) must emit {{SelfControl, Either}}: {:?}",
                    prof
                );
            }
            let junk_gardna = get_lua_prof(37993923); // Junk Gardna
            assert!(
                junk_gardna.target_zones == BTreeSet::from([CanonicalZone::OnField])
                    && junk_gardna.target_controllers
                        == BTreeSet::from([
                            SimpleController::OpponentControl,
                            SimpleController::Either,
                        ]),
                "c37993923 Junk Gardna curried s.postg(true) + s.postg(false) must emit {{OpponentControl, Either}}: {:?}",
                junk_gardna
            );
            let curried_probe_card = make_sample_card(
                99990089,
                "Synthetic Curried Lua 5.4 Truthiness & If-Branch Pruning Probe",
                CardType::MONSTER | CardType::EFFECT,
                "Sample text.",
            );
            for (cur_lbl, cur_call, exp_tg_zones, exp_tg_ctrls) in [
                (
                    "omitted trailing param s.postg()",
                    "s.postg()",
                    BTreeSet::from([CanonicalZone::OnField]),
                    BTreeSet::from([SimpleController::SelfControl]),
                ),
                (
                    "explicit nil arg s.postg(nil)",
                    "s.postg(nil)",
                    BTreeSet::from([CanonicalZone::OnField]),
                    BTreeSet::from([SimpleController::SelfControl]),
                ),
                (
                    "numeric 0 arg s.postg(0) is truthy in Lua 5.4",
                    "s.postg(0)",
                    BTreeSet::from([CanonicalZone::OnField]),
                    BTreeSet::from([SimpleController::Either]),
                ),
                (
                    "if-branch pruning s.branch_tg(true)",
                    "s.branch_tg(true)",
                    BTreeSet::from([CanonicalZone::OnField]),
                    BTreeSet::from([SimpleController::OpponentControl]),
                ),
                (
                    "if-branch pruning s.branch_tg(false)",
                    "s.branch_tg(false)",
                    BTreeSet::from([CanonicalZone::GY]),
                    BTreeSet::from([SimpleController::SelfControl]),
                ),
            ] {
                let cur_lua = format!(
                    r#"
                    local s,id=GetID()
                    function s.initial_effect(c)
                        local e1=Effect.CreateEffect(c)
                        e1:SetCategory(CATEGORY_DESTROY)
                        e1:SetType(EFFECT_TYPE_IGNITION)
                        e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
                        e1:SetRange(LOCATION_MZONE)
                        e1:SetTarget({cur_call})
                        e1:SetOperation(s.op)
                        c:RegisterEffect(e1)
                    end
                    function s.postg(both)
                        local opp_loc = both and LOCATION_MZONE or 0
                        return function(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                            if chk==0 then return Duel.IsExistingTarget(aux.TRUE,tp,LOCATION_MZONE,opp_loc,1,nil) end
                            Duel.SelectTarget(tp,aux.TRUE,tp,LOCATION_MZONE,opp_loc,1,1,nil)
                        end
                    end
                    function s.branch_tg(oppo)
                        return function(e,tp,eg,ep,ev,re,r,rp,chk,chkc)
                            if oppo then
                                if chk==0 then return Duel.IsExistingTarget(aux.TRUE,tp,0,LOCATION_MZONE,1,nil) end
                                Duel.SelectTarget(tp,aux.TRUE,tp,0,LOCATION_MZONE,1,1,nil)
                            else
                                if chk==0 then return Duel.IsExistingTarget(aux.TRUE,tp,LOCATION_GRAVE,0,1,nil) end
                                Duel.SelectTarget(tp,aux.TRUE,tp,LOCATION_GRAVE,0,1,1,nil)
                            end
                        end
                    end
                    function s.op(e,tp,eg,ep,ev,re,r,rp) end
                    "#
                );
                let cur_prof =
                    analyze_lua_script(&cur_lua, &curried_probe_card, &global_libs).unwrap();
                assert!(
                    cur_prof.target_zones == exp_tg_zones
                        && cur_prof.target_controllers == exp_tg_ctrls,
                    "Curried probe '{cur_lbl}' mismatch: got zones={:?} ctrls={:?}",
                    cur_prof.target_zones,
                    cur_prof.target_controllers
                );
            }

            // Activation-time Cost.* inside SetTarget: chk==0 check alone must NOT fabricate cost_zones, while chk~=0 execution must
            let tg_cost_probe_card = make_sample_card(
                99990090,
                "Synthetic SetTarget Builtin Cost chk==0 vs Execution Probe",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "Sample text.",
            );
            let chk0_only_cost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_MZONE)
                    e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                        if chk==0 then return Cost.SelfTribute(e,tp,eg,ep,ev,re,r,rp,0) end
                    end)
                    c:RegisterEffect(e1)
                end
            "#;
            let chk0_only_prof =
                analyze_lua_script(chk0_only_cost_lua, &tg_cost_probe_card, &global_libs).unwrap();
            assert!(
                chk0_only_prof.cost_zones.is_empty(),
                "chk==0 Cost.SelfTribute(..., 0) legality check without execution must not populate cost_zones: {:?}",
                chk0_only_prof
            );
            let exec_detach_cost_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetType(EFFECT_TYPE_IGNITION)
                    e1:SetRange(LOCATION_MZONE)
                    e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                        if chk==0 then return Cost.DetachFromSelf(1)(e,tp,eg,ep,ev,re,r,rp,0) end
                        Cost.DetachFromSelf(1)(e,tp,eg,ep,ev,re,r,rp,1)
                    end)
                    c:RegisterEffect(e1)
                end
            "#;
            let exec_detach_prof =
                analyze_lua_script(exec_detach_cost_lua, &tg_cost_probe_card, &global_libs)
                    .unwrap();
            assert_eq!(
                exec_detach_prof.cost_zones,
                BTreeSet::from([CanonicalZone::GY, CanonicalZone::XyzMaterial]),
                "Parameterized Cost.DetachFromSelf(1)(..., 1) executed inside SetTarget without SetCost must populate cost_zones={{GY, XyzMaterial}}: {:?}",
                exec_detach_prof
            );

            // Pendulum EVENT_DESTROYED -> SendtoHand(c) -> optional SpecialSummon(c) from Hand must not hallucinate GY revival
            let four_heavenly_odd_eyes = get_lua_prof(75787708); // Odd-Eyes Pendulum Dragon of the Four Heavenly Dragons
            assert!(
                !four_heavenly_odd_eyes
                    .self_activate_ranges
                    .contains(&CanonicalZone::GY)
                    && !four_heavenly_odd_eyes
                        .resolution_from_zones
                        .contains(&CanonicalZone::GY)
                    && !four_heavenly_odd_eyes
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                    && four_heavenly_odd_eyes
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                    && four_heavenly_odd_eyes
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "c75787708 Odd-Eyes Pendulum Dragon of the Four Heavenly Dragons must not hallucinate GY self-revival on EVENT_DESTROYED -> SendtoHand -> SpecialSummon from Hand: {:?}",
                four_heavenly_odd_eyes
            );
            let pend_tohand_sp_card = make_sample_card(
                99990091,
                "Synthetic Pendulum Destroyed ToHand Then Hand-SpSummon Probe",
                CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                "Sample text.",
            );
            let pend_tohand_sp_lua = r#"
                local s,id=GetID()
                function s.initial_effect(c)
                    Pendulum.AddProcedure(c)
                    local e1=Effect.CreateEffect(c)
                    e1:SetCategory(CATEGORY_TOHAND|CATEGORY_SPECIAL_SUMMON)
                    e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_O)
                    e1:SetProperty(EFFECT_FLAG_DELAY)
                    e1:SetCode(EVENT_DESTROYED)
                    e1:SetCondition(function(e) return e:GetHandler():IsPreviousLocation(LOCATION_MZONE) end)
                    e1:SetTarget(function(e,tp,eg,ep,ev,re,r,rp,chk)
                        local c=e:GetHandler()
                        if chk==0 then return c:IsAbleToHand() end
                        Duel.SetOperationInfo(0,CATEGORY_TOHAND,c,1,0,0)
                        Duel.SetPossibleOperationInfo(0,CATEGORY_SPECIAL_SUMMON,c,1,tp,LOCATION_HAND)
                    end)
                    e1:SetOperation(function(e,tp,eg,ep,ev,re,r,rp)
                        local c=e:GetHandler()
                        if c:IsRelateToEffect(e) and Duel.SendtoHand(c,nil,REASON_EFFECT)~=0 and c:IsLocation(LOCATION_HAND) then
                            Duel.SpecialSummon(c,0,tp,tp,false,false,POS_FACEUP)
                        end
                    end)
                    c:RegisterEffect(e1)
                end
            "#;
            let pend_tohand_sp_prof =
                analyze_lua_script(pend_tohand_sp_lua, &pend_tohand_sp_card, &global_libs).unwrap();
            assert!(
                !pend_tohand_sp_prof.all_zones.contains(&CanonicalZone::GY)
                    && !pend_tohand_sp_prof
                        .self_activate_ranges
                        .contains(&CanonicalZone::GY)
                    && !pend_tohand_sp_prof
                        .resolution_from_zones
                        .contains(&CanonicalZone::GY)
                    && !pend_tohand_sp_prof
                        .directed_edges
                        .contains(&(CanonicalZone::GY, CanonicalZone::Hand))
                    && pend_tohand_sp_prof
                        .directed_edges
                        .contains(&(CanonicalZone::OnField, CanonicalZone::Hand))
                    && pend_tohand_sp_prof
                        .directed_edges
                        .contains(&(CanonicalZone::Hand, CanonicalZone::OnField)),
                "Isolated Pendulum EVENT_DESTROYED -> SendtoHand(c) -> SpecialSummon(c) from Hand must eliminate GY from all_zones, self_activate_ranges, resolution_from_zones, and directed_edges: {:?}",
                pend_tohand_sp_prof
            );
        }

        let slice_md = render_lua_zone_slices_markdown(&syn_report, LuaZoneDim::TargetZones, 5);
        assert!(slice_md.contains("c786906"));
        assert!(slice_md.contains("Fateful Hour"));
        assert!(slice_md.contains("Missing in Compiler (FN)**: `GY`"));
        assert!(slice_md.contains("Extra in Compiler (FP)**: `OnField`"));

        let wm_rust = render_updated_lua_zone_watermarks_rust(&syn_report);
        assert!(wm_rust.contains("pub const LUA_ZONE_DIM_WATERMARKS: [LuaDimensionWatermark; 9]"));
        assert!(wm_rust.contains("pub const LUA_ZONE_ITEM_WATERMARKS: [LuaItemWatermark; 48]"));

        let html = render_lua_zone_html_dashboard(&syn_report, &ReportCliArgs::default());
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(!html.contains("https://cdn."));
        for required_token in [
            "id=\"lua-headline-kpis\"",
            "id=\"lua-dim-pills\"",
            "id=\"lua-dim-matrix\"",
            "id=\"lua-zone-matrix\"",
            "id=\"inspector-toolbar\"",
            "id=\"filter-dim\"",
            "id=\"filter-zone\"",
            "id=\"filter-diff-type\"",
            "data-card-id=\"786906\"",
            "data-dims=\"target\"",
        ] {
            assert!(
                html.contains(required_token),
                "Lua Zone HTML dashboard must contain {required_token}"
            );
        }
    }
}
