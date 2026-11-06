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
    let demo = CardIndex::builtin_demo_index();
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
        .chain(demo.cards().iter())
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
        15,
        "Expected all 15 RulingCallout variants across corpus, got {}",
        total.callouts_mask.count_ones()
    );
    assert_eq!(
        total.windows_mask.count_ones(),
        8,
        "Expected all 8 RecipeWindow variants across corpus, got {}",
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

    let demo = CardIndex::builtin_demo_index();
    for demo_card in demo.cards() {
        let card = index.get_card(demo_card.id).unwrap_or(demo_card);
        let Some(oracle) = cdb_oracle.get(&card.id) else {
            continue;
        };
        assert_golden_card_oracle_bits(card, index, oracle, None, "builtin_demo_index");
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
    assert!(
        !clusters.cross_pass_clusters.is_empty(),
        "Expected non-empty cross_pass_clusters"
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
    assert!(!step_gap_records.is_empty());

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
        "Send self from hand -> Floodgate restriction"
    );
    let retaliating = index.get_card(46502744).expect("Retaliating C");
    let ret_doc = compile_card(retaliating, Some(index));
    let ret_steps: Vec<_> = ret_doc.all_visual_steps().into_iter().cloned().collect();
    let ret_gist = extract_card_gist(retaliating, &ret_doc, &ret_steps);
    assert_eq!(ret_gist.recipes[0].summary, "Special Summon self");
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
