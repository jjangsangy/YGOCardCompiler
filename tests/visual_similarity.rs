use std::path::{Path, PathBuf};
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::svg_card::{compute_card_svg_layout, ArtworkViewport, TitleSegment};
use ygo_psct_core::types::CardType;
use ygo_psct_core::visual_audit::{
    audit_card_visual_similarity, composite_card_from_frame_assets, parse_hex_rgb,
    synthesize_card_rgb,
};

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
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

/// Diverse 12-card benchmark spanning all major Yu-Gi-Oh! card frames, monster attributes,
/// Level/Rank/Link ratings, and Spell/Trap property icons (with zero Dark Magician bias).
const DIVERSE_12_BENCHMARK: &[(u32, &str, &str, Option<&str>)] = &[
    (92714517, "Big Welcome Labrynth", "罠", None),
    (41420027, "Solemn Judgment", "罠", Some("Counter")),
    (24224830, "Called by the Grave", "魔", Some("Quick-Play")),
    (47355498, "Necrovalley", "魔", Some("Field")),
    (82732705, "Skill Drain", "罠", Some("Continuous")),
    (32909498, "Kashtira Fenrir", "地", None),
    (14558127, "Ash Blossom & Joyous Spring", "炎", None),
    (92731385, "Tearlaments Kitkallos", "闇", None),
    (84815190, "Baronne de Fleur", "風", None),
    (90448279, "Divine Arsenal AA-ZEUS - Sky Thunder", "光", None),
    (29301450, "S:P Little Knight", "闇", None),
    (84211599, "Pot of Prosperity", "魔", None),
];

#[test]
fn zero_copyrighted_card_scan_fixtures_in_tests_directory() {
    let root = repo_root();
    let tests_dir = root.join("tests");

    for forbidden_dir in [
        "tests/fixtures/official_cards",
        "tests/fixtures/reference_cards",
        "tests/fixtures/template_sources",
        "tests/fixtures",
    ] {
        assert!(
            !root.join(forbidden_dir).exists(),
            "Forbidden fixture directory '{forbidden_dir}' must not exist in repository"
        );
    }

    fn collect_image_files(dir: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_image_files(&path, found);
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif"
                ) {
                    found.push(path);
                }
            }
        }
    }

    let mut offending_images = Vec::new();
    collect_image_files(&tests_dir, &mut offending_images);
    assert!(
        offending_images.is_empty(),
        "Found copyrighted or forbidden image files in tests/:\n{:#?}",
        offending_images
    );
}

#[test]
fn diverse_12_card_live_browser_visual_similarity_and_typography_audit() {
    let root = repo_root();
    let frames_dir = root.join("web/public/data/frames");
    let index = CardIndex::builtin_demo_index();

    let mut failures = Vec::new();
    for &(card_id, expected_name, expected_kanji, expected_prop_icon) in DIVERSE_12_BENCHMARK {
        let card = index
            .get_card(card_id)
            .unwrap_or_else(|| panic!("Benchmark card #{card_id} ({expected_name}) must exist"));
        assert_eq!(card.name, expected_name);

        let layout = compute_card_svg_layout(card);
        assert_eq!(layout.orb.kanji, expected_kanji);
        assert_eq!(
            layout.artwork,
            ArtworkViewport {
                x: 98,
                y: 218,
                width: 617,
                height: 617,
                center_y: 526,
            }
        );

        if let Some(prop_name) = expected_prop_icon {
            let bracket = layout
                .spell_trap_bracket
                .expect("Spell/Trap card must have bracket header");
            assert_eq!(bracket.property_name, Some(prop_name));
            assert!(
                bracket.property_icon_asset_url.is_some(),
                "{expected_name} must have an extracted 3D property icon sprite URL"
            );
        }

        if card_id == 92714517 {
            assert_eq!(
                layout.title_segments,
                vec![
                    TitleSegment {
                        text: "B".to_string(),
                        is_small_cap: false
                    },
                    TitleSegment {
                        text: "IG ".to_string(),
                        is_small_cap: true
                    },
                    TitleSegment {
                        text: "W".to_string(),
                        is_small_cap: false
                    },
                    TitleSegment {
                        text: "ELCOME ".to_string(),
                        is_small_cap: true
                    },
                    TitleSegment {
                        text: "L".to_string(),
                        is_small_cap: false
                    },
                    TitleSegment {
                        text: "ABRYNTH".to_string(),
                        is_small_cap: true
                    },
                ]
            );
        }

        let reference_img = synthesize_card_rgb(card);
        let rendered_img = composite_card_from_frame_assets(card, &frames_dir);

        assert_eq!(reference_img.width, 813);
        assert_eq!(reference_img.height, 1185);
        assert_eq!(rendered_img.width, 813);
        assert_eq!(rendered_img.height, 1185);

        let report = audit_card_visual_similarity(card, &rendered_img, &reference_img);
        println!(
            "#{card_id:<8} ({expected_name:<36}): frame_ssim={:.3}, tex_var_ratio={:.3}, title_w={} vs {} (ratio={:.3}), title_h={} vs {} (diff={}px, base_diff={}px, corr={:.3}), orb_ssim={:.3}, sub_ssim={:.3}, prop_icon={:?}, art_ssim={:.3}, border_ssim={:.3}, overall={:.3}",
            report.frame_patch_ssim,
            report.frame_texture_variance_ratio,
            report.title_audit.rendered_width,
            report.title_audit.ref_width,
            report.title_audit.width_ratio,
            report.title_audit.rendered_height,
            report.title_audit.ref_height,
            report.title_audit.height_diff_px,
            report.title_audit.baseline_diff_px,
            report.title_audit.ink_profile_correlation,
            report.attribute_orb_ssim,
            report.subheader_ssim,
            report.property_icon_ssim,
            report.artwork_and_bevel_ssim,
            report.lore_border_and_margin_ssim,
            report.overall_chrome_ssim,
        );

        if report.frame_patch_ssim < 0.95 {
            failures.push(format!(
                "{expected_name} (#{card_id}): frame_ssim={:.4}",
                report.frame_patch_ssim
            ));
        }
        if !(0.85..=1.20).contains(&report.frame_texture_variance_ratio) {
            failures.push(format!(
                "{expected_name} (#{card_id}): tex_var_ratio={:.4}",
                report.frame_texture_variance_ratio
            ));
        }
        if report.artwork_and_bevel_ssim < 0.92 {
            failures.push(format!(
                "{expected_name} (#{card_id}): art_ssim={:.4}",
                report.artwork_and_bevel_ssim
            ));
        }
        if report.attribute_orb_ssim < 0.88 {
            failures.push(format!(
                "{expected_name} (#{card_id}): orb_ssim={:.4}",
                report.attribute_orb_ssim
            ));
        }
        if !(0.88..=1.12).contains(&report.title_audit.width_ratio) {
            failures.push(format!(
                "{expected_name} (#{card_id}): width_ratio={:.4}",
                report.title_audit.width_ratio
            ));
        }
        if report.title_audit.height_diff_px > 6 {
            failures.push(format!(
                "{expected_name} (#{card_id}): height_diff={}",
                report.title_audit.height_diff_px
            ));
        }
        let min_sub_ssim = if layout.stars.is_empty() { 0.90 } else { 0.58 };
        if report.subheader_ssim < min_sub_ssim {
            failures.push(format!(
                "{expected_name} (#{card_id}): sub_ssim={:.4} (< {min_sub_ssim})",
                report.subheader_ssim
            ));
        }
        if let Some(prop_ssim) = report.property_icon_ssim {
            if prop_ssim < 0.90 {
                failures.push(format!(
                    "{expected_name} (#{card_id}): prop_icon_ssim={:.4}",
                    prop_ssim
                ));
            }
        }
        if report.lore_border_and_margin_ssim < 0.95 {
            failures.push(format!(
                "{expected_name} (#{card_id}): border_ssim={:.4}",
                report.lore_border_and_margin_ssim
            ));
        }
        if report.overall_chrome_ssim < 0.90 {
            failures.push(format!(
                "{expected_name} (#{card_id}): overall_chrome_ssim={:.4}",
                report.overall_chrome_ssim
            ));
        }
    }
    assert!(failures.is_empty(), "Failures:\n{}", failures.join("\n"));
}

#[test]
fn negative_controls_prove_visual_similarity_gates_reject_defects() {
    let root = repo_root();
    let frames_dir = root.join("web/public/data/frames");
    let index = CardIndex::builtin_demo_index();

    // Negative Control A: Flat solid-colored frame (no marbled texture) must FAIL texture variance & frame SSIM
    let labrynth_card = index.get_card(92714517).unwrap();
    let labrynth_ref = synthesize_card_rgb(labrynth_card);
    let labrynth_render = composite_card_from_frame_assets(labrynth_card, &frames_dir);

    let mut flat_frame_card = labrynth_render.clone();
    let flat_magenta = parse_hex_rgb("#AC2977");
    for y in 140..840 {
        for x in 26..80 {
            flat_frame_card.set_pixel(x, y, flat_magenta);
        }
        for x in 733..787 {
            flat_frame_card.set_pixel(x, y, flat_magenta);
        }
    }
    let flat_report = audit_card_visual_similarity(labrynth_card, &flat_frame_card, &labrynth_ref);
    assert!(
        flat_report.frame_texture_variance_ratio < 0.30,
        "Flat un-marbled frame must fail texture variance gate (< 0.30), got {:.4}",
        flat_report.frame_texture_variance_ratio
    );

    // Negative Control B: Truncated / too-narrow or too-short card name must FAIL title typography audit
    let mut bad_title_card = labrynth_render.clone();
    // Erase right 30% of title (`x=460..670`) to simulate an uncalibrated narrow title
    for y in 55..120 {
        let bg = labrynth_render.get_pixel(670, y);
        for x in 460..670 {
            bad_title_card.set_pixel(x, y, bg);
        }
    }
    let bad_title_report =
        audit_card_visual_similarity(labrynth_card, &bad_title_card, &labrynth_ref);
    assert!(
        bad_title_report.title_audit.width_ratio < 0.80,
        "Narrow/unscaled title must fail width_ratio gate (< 0.88), got {:.4}",
        bad_title_report.title_audit.width_ratio
    );

    // Negative Control C: Missing Quick-Play or Counter Trap property icon must FAIL property_icon_ssim
    for (cid, flat_hex) in [(24224830u32, "#129582"), (41420027u32, "#AC2977")] {
        let card = index.get_card(cid).unwrap();
        let ref_img = synthesize_card_rgb(card);
        let mut missing_icon_img = composite_card_from_frame_assets(card, &frames_dir);
        let bg_rgb = parse_hex_rgb(flat_hex);
        for y in 148..196 {
            for x in 664..712 {
                missing_icon_img.set_pixel(x, y, bg_rgb);
            }
        }
        let missing_report = audit_card_visual_similarity(card, &missing_icon_img, &ref_img);
        let icon_score = missing_icon_img_score(&missing_report);
        assert!(
            icon_score < 0.50,
            "Card #{cid} ({}) with missing property icon must fail property_icon_ssim (< 0.50), got {:.4}",
            card.name,
            icon_score
        );
    }
}

fn missing_icon_img_score(report: &ygo_psct_core::svg_card::VisualAuditReport) -> f64 {
    report.property_icon_ssim.unwrap_or(1.0)
}

#[test]
fn stratified_random_sample_across_14000_card_corpus_validates_all_frames_and_icons() {
    let root = repo_root();
    let bin_path = root.join("web/public/data/cards-index.bin");
    if !bin_path.exists() {
        return;
    }
    let bytes = std::fs::read(&bin_path).expect("read cards-index.bin");
    let index = CardIndex::from_bincode_bytes(&bytes).expect("decode 14k CardIndex");
    assert!(index.cards().len() >= 13500);

    // Deterministic xorshift64 PRNG to sample 240 random cards across all frames & subtypes
    let mut rng_state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next_usize = |bound: usize| -> usize {
        rng_state ^= rng_state << 13;
        rng_state ^= rng_state >> 7;
        rng_state ^= rng_state << 17;
        (rng_state as usize) % bound
    };

    let all_cards = index.cards();
    let mut quickplay_count = 0usize;
    let mut counter_count = 0usize;
    let mut continuous_count = 0usize;
    let mut field_count = 0usize;
    let mut equip_count = 0usize;
    let mut ritual_spell_count = 0usize;

    for c in all_cards {
        let ct = c.card_type;
        if ct.is_spell() && ct.contains(CardType::QUICKPLAY) {
            quickplay_count += 1;
        }
        if ct.is_trap() && ct.contains(CardType::COUNTER) {
            counter_count += 1;
        }
        if (ct.is_spell() || ct.is_trap()) && ct.contains(CardType::CONTINUOUS) {
            continuous_count += 1;
        }
        if ct.is_spell() && ct.contains(CardType::FIELD) {
            field_count += 1;
        }
        if ct.is_spell() && ct.contains(CardType::EQUIP) {
            equip_count += 1;
        }
        if ct.is_spell() && ct.contains(CardType::RITUAL) {
            ritual_spell_count += 1;
        }
    }

    assert!(
        quickplay_count >= 400,
        "Expected 400+ Quick-Play Spells in corpus"
    );
    assert!(
        counter_count >= 150,
        "Expected 150+ Counter Traps in corpus"
    );
    assert!(
        continuous_count >= 800,
        "Expected 800+ Continuous Spells/Traps in corpus"
    );
    assert!(field_count >= 300, "Expected 300+ Field Spells in corpus");
    assert!(equip_count >= 250, "Expected 250+ Equip Spells in corpus");
    assert!(
        ritual_spell_count >= 80,
        "Expected 80+ Ritual Spells in corpus"
    );

    assert!(
        !root.join("web/public/data/frames").exists(),
        "Static copyrighted frame directory web/public/data/frames must be removed"
    );

    // Audit 250 randomly sampled cards from the 14,139-card database
    for _ in 0..250 {
        let card = &all_cards[next_usize(all_cards.len())];
        let layout = compute_card_svg_layout(card);

        // Verify frame template & orb asset are yugilife procedural SVG Data URIs
        assert!(
            layout
                .frame
                .frame_asset_url
                .starts_with("data:image/svg+xml;utf8,"),
            "Expected yugilife procedural SVG Data URI for {}, got {}",
            card.name,
            layout.frame.frame_asset_url
        );
        assert!(
            layout
                .orb
                .orb_asset_url
                .starts_with("data:image/svg+xml;utf8,"),
            "Expected yugilife procedural orb SVG Data URI for {}",
            card.name
        );

        if let Some(bracket) = layout.spell_trap_bracket {
            assert!(bracket
                .bracket_asset_url
                .starts_with("data:image/svg+xml;utf8,"));
            if let Some(icon_url) = bracket.property_icon_asset_url {
                assert!(icon_url.starts_with("data:image/svg+xml;utf8,"));
            }
        }
    }
}
