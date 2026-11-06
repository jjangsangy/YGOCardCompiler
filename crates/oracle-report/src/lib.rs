pub mod cdb;
pub mod evaluator;
pub mod masks;
pub mod render;
pub mod watermarks;

pub use cdb::{load_cached_cdb_oracle, repo_root, CdbOracleEntry};
pub use evaluator::{
    assert_category_watermark, assert_gap_watermark, build_pattern_clusters,
    evaluate_compiled_card_record, evaluate_corpus_oracle_report, filter_card_records,
    ActionableFnDetail, CardComplianceRecord, ClusterReport, CrossPassGapDetail,
    OracleComplianceReport, PassDiagnostics, PatternCluster, ReportCliArgs, ReportEvalOptions,
    StructuralGapDetail,
};
pub use masks::{
    attribute_diagnostic_pass, extract_card_oracle_masks, gist_implies_categories,
    is_category_lexically_feasible, negate_scope_categories, query_implies_categories,
    step_implies_categories, CardOracleMasks, RELATED_CATEGORY_BITS,
};
pub use render::{
    format_pass_diagnostic_cluster, render_card_slices_markdown, render_cluster_markdown,
    render_html_dashboard, render_summary_markdown, render_updated_watermarks_rust,
    write_html_dashboard,
};
pub use watermarks::{
    is_cdb_quirk_allowlisted, parse_bit_query, CategoryWatermark, CdbQuirk, CohortFilter,
    DiagnosticPass, GapFilter, GapKind, WatermarkEval, CDB_QUIRK_ALLOWLIST,
    COARSE_FAMILY_WATERMARKS, CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
    CROSS_PASS_COST_TO_CALLOUT_WATERMARK, CROSS_PASS_STEP_TO_GIST_WATERMARK, FINE_BIT_WATERMARKS,
    GOLDEN_MODERN_PSCT_REPRESENTATIVES, PASS_ACTIONABLE_FN_WATERMARKS,
    STRUCTURAL_EXTRA_DECK_WATERMARK, STRUCTURAL_PENDULUM_WATERMARK, STRUCTURAL_PROMPT_WATERMARK,
    STRUCTURAL_SPSUMMON_WATERMARK,
};

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::types::EngineCategory;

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
            callouts_mask: 0x7FFF,
            windows_mask: 0xFF,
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
            "[RATCHET TIGHTEN HINT] Cross-Pass Resolution VisualStep -> Gist RoleTag:",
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
        let demo_idx = ygo_psct_core::db::CardIndex::builtin_demo_index();
        let mut clara_doc = compile_card(&clara, Some(&demo_idx));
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
        // Even with full_gist, RestrictionBlock(HardOncePerTurnUse, is_self_lock=true) exposes the SelfLock gap:
        let full_rec = evaluate_compiled_card_record(&complex, &doc, &full_gist, None);
        assert!(
            full_rec.cross_pass_gaps.iter().any(|g| {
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
            callouts_mask: 0x7FFF,
            windows_mask: 0xFF,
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
}
