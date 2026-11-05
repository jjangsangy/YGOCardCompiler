use proptest::prelude::*;
use std::collections::HashSet;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::types::{Block, EntitySpan};
use ygo_psct_core::visualizer::MoveReason;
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

#[test]
fn builtin_corpus_lossless_roundtrip_and_bincode_snapshot() {
    let index = CardIndex::builtin_demo_index();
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

    // Built-in corpus cards must not carry bundled local ArtPointers and must resolve to remote artwork URLs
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
    let index = CardIndex::builtin_demo_index();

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
        let card = index.get_card(card_id).expect("Card exists in demo index");
        let doc = compile_card(card, Some(&index));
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
    let index = CardIndex::builtin_demo_index();

    // Official ProjectIgnis Lua metadata for The Eye of Timaeus (c1784686.lua) vs Soul Servant (c23020408.lua)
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
    let timaeus_doc = compile_card(timaeus_card, Some(&index));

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
    let servant_doc = compile_card(servant_card, Some(&index));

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

fn repo_root() -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if manifest_dir.ends_with("crates/ygo-psct-core") {
        manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .to_path_buf()
    } else {
        manifest_dir
    }
}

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

    // 3. Verify Service Worker (`web/public/sw.js`) caches `images.ygoprodeck.com` and `art-pointer.ts`
    //    has zero redundant `new Image()` probes or dummy `new Response("cached")` text entries
    let sw_js = std::fs::read_to_string(root.join("web/public/sw.js"))
        .expect("web/public/sw.js must exist");
    assert!(
        sw_js.contains("images.ygoprodeck.com") && sw_js.contains("addEventListener(\"fetch\""),
        "sw.js must intercept and cache images.ygoprodeck.com artwork requests"
    );
    assert!(
        sw_js.contains("inFlightArtworkFetches"),
        "sw.js must coalesce concurrent in-flight artwork fetches"
    );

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
        "app.rs must render sort dropdown and direction toggle in /browse"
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

    // 5. Verify 24h client cache, binary version header validation, self-healing network retry, Gzip decompression, and popularity sidecar
    let idb_cache_ts = std::fs::read_to_string(root.join("web/src/index-idb-cache.ts"))
        .expect("web/src/index-idb-cache.ts must exist");
    for required_idb_token in [
        "cards-index-r13-v3",
        "popularity-sidecar-v2",
        "EXPECTED_INDEX_SNAPSHOT_VERSION = 3",
        "maybeDecompressGzip",
        "DecompressionStream(\"gzip\")",
        "isValidIndexBuffer",
        "pruneStaleIndexKeys",
        "forceRefresh",
        "loadLocalPopularityWithCache",
        "86_400_000",
        "/data/popularity.bin",
    ] {
        assert!(
            idb_cache_ts.contains(required_idb_token),
            "index-idb-cache.ts must contain '{required_idb_token}'"
        );
    }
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
        "getCachedBrotliBuffer",
        "getCachedGzipBuffer",
        "Content-Encoding",
    ] {
        assert!(
            vite_config_ts.contains(required_vite_token),
            "web/vite.config.ts must contain '{required_vite_token}'"
        );
    }
    assert!(
        app_rs.contains("fetch_index_from_network_bypass_cache")
            && app_rs.contains("start_local_popularity_fetch")
            && app_rs.contains("explorer_filtered_ids")
            && app_rs.contains("card_index.write()")
            && !app_rs.contains("card_index.peek().clone()")
            && !app_rs.contains("fetch_popularity_overlay_from_network"),
        "app.rs must self-heal via fetch_index_from_network_bypass_cache, load local popularity non-blockingly, mutate card_index in place via card_index.write(), memoize explorer_filtered_ids, and not fire background YGOPRODeck overlay fetches"
    );

    let pop_bin_path = root.join("web/public/data/popularity.bin");
    if pop_bin_path.exists() {
        if let Some(cached_index) = CardIndex::try_cached_full_corpus_index() {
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

#[test]
fn full_14k_corpus_quote_integrity_mentions_and_move_reason_invariants() {
    let root = repo_root();
    let bytes = std::fs::read(root.join("web/public/data/cards-index.bin"))
        .expect("web/public/data/cards-index.bin must exist");
    let index = CardIndex::try_cached_full_corpus_index().expect("deserialize cards-index.bin");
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

    // 3. MoveReason Coverage Invariant:
    //    Verify all 13 `MoveReason` variants (`Send`, `Discard`, `Tribute`, `Destroy`, `Banish`, `Return`,
    //    `AddToHand`, `Draw`, `SpecialSummon`, `NormalSummon`, `Set`, `Attach`, `Detach`) are emitted across the corpus.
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
    ];
    let mut seen_reasons: HashSet<String> = HashSet::new();
    let demo = CardIndex::builtin_demo_index();
    let ns_card = index.cards().iter().find(|c| {
        c.desc
            .contains("immediately after this effect resolves, Normal Summon")
    });
    let attach_card = index
        .cards()
        .iter()
        .find(|c| c.desc.contains("attach it to this card as material"));
    for card in ns_card
        .into_iter()
        .chain(attach_card)
        .chain(demo.cards().iter())
        .chain(index.cards().iter())
    {
        let doc = compile_card(card, Some(index));
        for step in doc.all_visual_steps() {
            if let Some(reason) = step.move_reason {
                seen_reasons.insert(reason.as_str().to_string());
            }
        }
        if expected_reasons
            .iter()
            .all(|r| seen_reasons.contains(r.as_str()))
        {
            break;
        }
    }
    for expected_reason in expected_reasons {
        assert!(
            seen_reasons.contains(expected_reason.as_str()),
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
