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
fn full_14000_card_corpus_lossless_and_ruling_invariants() {
    let root = repo_root();
    let bin_path = root.join("web/public/data/cards-index.bin");
    if !bin_path.exists() {
        return;
    }
    let bytes = std::fs::read(&bin_path).expect("read web/public/data/cards-index.bin");
    let index = CardIndex::from_bincode_bytes(&bytes).expect("decode full 14k CardIndex");
    assert!(
        index.cards().len() >= 13500,
        "Expected full ~14,000+ card database in cards-index.bin, found {}",
        index.cards().len()
    );
    assert!(
        index.archetypes().len() >= 800,
        "Expected 800+ official archetypes in cards-index.bin, found {}",
        index.archetypes().len()
    );

    // 1. Verify The Eye of Timaeus ruling across the ENTIRE 14,139-card corpus
    assert!(
        !index.card_mentions(1784686, 46986414),
        "The Eye of Timaeus must NOT count as mentioning Dark Magician in full corpus"
    );
    assert!(
        index.card_mentions(23020408, 46986414),
        "Soul Servant MUST count as mentioning Dark Magician in full corpus"
    );
    assert!(
        index.card_mentions(47222536, 46986414),
        "Dark Magical Circle MUST count as mentioning Dark Magician in full corpus"
    );

    // 2. Verify all 14,139 cards pass strict contiguous leaf invariant, bundle zero local copyrighted artworks,
    //    and resolve to `images.ygoprodeck.com` cropped artwork URLs governed by the 15 cards/sec rate limiter
    assert!(
        !root.join("web/public/data/art-0.pack").exists(),
        "Copyrighted local artwork pack web/public/data/art-0.pack must be removed"
    );
    assert!(
        !root.join("data/art").exists(),
        "Copyrighted local artwork directory data/art must be removed"
    );
    let mut remote_art_count = 0usize;
    for card in index.cards() {
        assert!(
            card.art.is_none(),
            "Card {} ({}) must not carry bundled local ArtPointer in cards-index.bin",
            card.id,
            card.name
        );
        let url = ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url(card.id)
            .expect("Every corpus card has a valid remote ygoprodeck cropped artwork URL");
        let expected_art_id = if card.id == 3285552 { 3285551 } else { card.id };
        assert_eq!(
            url,
            format!(
                "https://images.ygoprodeck.com/images/cards_cropped/{}.jpg",
                expected_art_id
            )
        );
        remote_art_count += 1;
        assert_strict_lossless_invariant(&card.desc);
    }
    assert_eq!(
        remote_art_count,
        index.cards().len(),
        "All {} cards must resolve to remote images.ygoprodeck.com cropped URLs",
        index.cards().len()
    );

    // 3. Verify built-in demo index cards also resolve to remote images.ygoprodeck.com URLs
    let demo = CardIndex::builtin_demo_index();
    for card in demo.cards() {
        assert!(card.art.is_none());
        let url = ygo_psct_core::rate_limiter::ygoprodeck_cropped_art_url(card.id)
            .expect("Demo card resolves to ygoprodeck URL");
        assert!(url.starts_with("https://images.ygoprodeck.com/images/cards_cropped/"));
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
    assert_eq!(ygo_psct_core::rate_limiter::QUICK_DOCK_PAGE_SIZE, 12);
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
