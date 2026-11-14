use crate::evaluator::{
    build_pattern_clusters, filter_card_records, CardComplianceRecord, OracleComplianceReport,
    PassDiagnostics, PatternCluster, ReportCliArgs,
};
use crate::lua_oracle::{CardZoneProfile, LuaZoneCardRecord, LuaZoneDim, LuaZoneOracleReport};
use crate::watermarks::{
    CategoryWatermark, CohortFilter, DiagnosticPass, GapFilter, WatermarkEval,
    COARSE_FAMILY_WATERMARKS, CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
    CROSS_PASS_COST_TO_CALLOUT_WATERMARK, CROSS_PASS_STEP_TO_GIST_WATERMARK, FINE_BIT_WATERMARKS,
    LUA_ZONE_DIM_WATERMARKS, LUA_ZONE_ITEM_WATERMARKS, PASS_ACTIONABLE_FN_WATERMARKS,
    STRUCTURAL_EXTRA_DECK_WATERMARK, STRUCTURAL_PENDULUM_WATERMARK, STRUCTURAL_PROMPT_WATERMARK,
    STRUCTURAL_SPSUMMON_WATERMARK,
};
use askama::Template;
use std::fs;
use std::path::Path;
use ygo_psct_core::types::{EngineCategory, PsctCohort};

struct DiagPassGroupView {
    pass_label: &'static str,
    count: usize,
    examples: Vec<(u32, String, &'static str)>,
}

#[derive(Template)]
#[template(path = "diagnostic_cluster.txt")]
struct DiagnosticClusterTemplate {
    groups: Vec<DiagPassGroupView>,
}

/// Formats a pass-attributed Actionable FN diagnostic cluster using the Askama `diagnostic_cluster.txt` template.
pub fn format_pass_diagnostic_cluster(diagnostics: &PassDiagnostics) -> String {
    let groups = DiagnosticPass::ALL
        .iter()
        .map(|&pass| DiagPassGroupView {
            pass_label: pass.label(),
            count: diagnostics.counts[pass as usize],
            examples: diagnostics.examples[pass as usize].clone(),
        })
        .collect();
    DiagnosticClusterTemplate { groups }
        .render()
        .expect("render diagnostic_cluster.txt")
}

struct SummaryBitRowView {
    sys_id: u16,
    name: &'static str,
    hex_mask: String,
    tp: usize,
    min_tp: usize,
    act_fn: usize,
    max_fn: usize,
    uncorrob: usize,
    recall_pct: String,
    recall_bps: u16,
    status: &'static str,
}

struct SummaryTargetView {
    title: String,
    card_count: usize,
    detail: String,
}

#[derive(Template)]
#[template(path = "summary.txt")]
struct SummaryTemplate {
    cohort_label: &'static str,
    overall_feasible_pct: String,
    overall_feasible_bps: u32,
    total_tp_bits: usize,
    total_feasible_bits: usize,
    total_actionable_fn_bits: usize,
    raw_cdb_recall_pct: String,
    total_cdb_bits: usize,
    total_uncorroborated_cdb_bits: usize,
    full_card_pct: String,
    cohort_cards_zero_actionable_fn: usize,
    cohort_cards_with_cdb_tags: usize,
    cohort_total_cards_zero_actionable_fn: usize,
    cohort_evaluated_cards: usize,
    cross_pass_sync_pct: String,
    cross_pass_zero_gap_cards: usize,
    cross_pass_checked: usize,
    cross_pass_clause_gaps: usize,
    cross_pass_clause_wm: usize,
    cross_pass_cost_gaps: usize,
    cross_pass_cost_wm: usize,
    cross_pass_step_gaps: usize,
    cross_pass_step_wm: usize,
    structural_conformance_pct: String,
    structural_total_passing: usize,
    structural_total_checked: usize,
    structural_extra_deck_gaps: usize,
    structural_extra_deck_checked: usize,
    structural_extra_deck_wm: usize,
    structural_pendulum_gaps: usize,
    structural_pendulum_checked: usize,
    structural_pendulum_wm: usize,
    structural_spsummon_gaps: usize,
    structural_spsummon_checked: usize,
    structural_spsummon_wm: usize,
    structural_prompt_gaps: usize,
    structural_prompt_checked: usize,
    structural_prompt_wm: usize,
    modern_cnt: usize,
    modern_pct: String,
    early_cnt: usize,
    early_pct: String,
    legacy_cnt: usize,
    legacy_pct: String,
    total_corpus_cards: usize,
    pass_summary_line: String,
    family_summary_line: String,
    bit_table_subtitle: &'static str,
    bit_rows: Vec<SummaryBitRowView>,
    tighten_hints: Vec<String>,
    top_targets: Vec<SummaryTargetView>,
}

fn build_summary_bit_rows_and_hints(
    report: &OracleComplianceReport,
    all_bits: bool,
    is_modern_cohort: bool,
) -> (Vec<SummaryBitRowView>, Vec<String>) {
    let mut bit_rows = Vec::new();
    let mut tighten_hints = Vec::new();

    for (fam_idx, wm) in COARSE_FAMILY_WATERMARKS.iter().enumerate() {
        let ev = wm.evaluate(
            report.tp_families[fam_idx],
            report.actionable_fn_families[fam_idx],
            0,
            is_modern_cohort,
        );
        if ev.is_tightenable {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] {}: actual (tp={}, fn={}, bps={}) improved past watermark (tp={}, fn={}, bps={})",
                wm.name, ev.tp, ev.actionable_fn, ev.recall_bps, wm.min_tp, wm.max_actionable_fn, wm.min_recall_bps
            ));
        }
    }

    for (bit_idx, &(bit, sys_id, name)) in EngineCategory::ALL_BITS.iter().enumerate() {
        let wm = &FINE_BIT_WATERMARKS[bit_idx];
        let ev = wm.evaluate(
            report.tp_bits[bit_idx],
            report.actionable_fn_bits[bit_idx],
            report.uncorroborated_cdb_bits[bit_idx],
            is_modern_cohort,
        );

        if ev.is_tightenable {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] {name} (!system {sys_id}): actual (tp={}, fn={}, bps={}) improved past watermark (tp={}, fn={}, bps={})",
                ev.tp, ev.actionable_fn, ev.recall_bps, wm.min_tp, wm.max_actionable_fn, wm.min_recall_bps
            ));
        }

        if all_bits || ev.actionable_fn > 0 || ev.is_regression {
            bit_rows.push(SummaryBitRowView {
                sys_id,
                name,
                hex_mask: format!("0x{:08X}", bit.bits()),
                tp: ev.tp,
                min_tp: wm.min_tp,
                act_fn: ev.actionable_fn,
                max_fn: wm.max_actionable_fn,
                uncorrob: ev.uncorroborated,
                recall_pct: format!("{:.2}", ev.recall_bps as f64 / 100.0),
                recall_bps: ev.recall_bps,
                status: ev.status_lbl,
            });
        }
    }

    if is_modern_cohort {
        append_pass_and_gap_tighten_hints(report, &mut tighten_hints);
    }

    (bit_rows, tighten_hints)
}

fn append_pass_and_gap_tighten_hints(
    report: &OracleComplianceReport,
    tighten_hints: &mut Vec<String>,
) {
    for &(pass, max_fn) in &PASS_ACTIONABLE_FN_WATERMARKS {
        let actual_fn = report.pass_diagnostics.counts[pass as usize];
        if actual_fn < max_fn {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] {} Actionable FNs improved: actual={actual_fn} < watermark={max_fn}",
                pass.label()
            ));
        }
    }
    let gap_checks = [
        (
            "Cross-Pass Clause -> Gist RoleTag/Callout",
            report.cross_pass_clause_to_gist_gaps,
            CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
        ),
        (
            "Cross-Pass Cost/Condition -> RulingCallout",
            report.cross_pass_cost_to_callout_gaps,
            CROSS_PASS_COST_TO_CALLOUT_WATERMARK,
        ),
        (
            "Cross-Pass Resolution VisualStep -> Gist RoleTag",
            report.cross_pass_step_to_gist_gaps,
            CROSS_PASS_STEP_TO_GIST_WATERMARK,
        ),
        (
            "CDB Extra Deck Type -> MaterialLine/SummonProc Block",
            report.structural_extra_deck_gaps,
            STRUCTURAL_EXTRA_DECK_WATERMARK,
        ),
        (
            "CDB Pendulum Type -> Pendulum/Monster Blocks",
            report.structural_pendulum_gaps,
            STRUCTURAL_PENDULUM_WATERMARK,
        ),
        (
            "CDB SPSUMMON Type -> SummonCondition/InherentSummon Block",
            report.structural_spsummon_gaps,
            STRUCTURAL_SPSUMMON_WATERMARK,
        ),
        (
            "CDB texts.str1..16 Prompt -> Activated Effect / ModalBullet / SummonProc",
            report.structural_prompt_gaps,
            STRUCTURAL_PROMPT_WATERMARK,
        ),
    ];
    for (name, actual_gaps, max_gaps) in gap_checks {
        if actual_gaps < max_gaps {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] {name}: actual_gaps={actual_gaps} improved past watermark={max_gaps}"
            ));
        }
    }
}

fn build_summary_top_targets(report: &OracleComplianceReport) -> Vec<SummaryTargetView> {
    let clusters = build_pattern_clusters(report);
    let mut top_targets: Vec<SummaryTargetView> = clusters
        .actionable_fn_clusters
        .iter()
        .take(4)
        .map(|cl| {
            let samples = format_sample_list(&cl.sample_cards, 3, true);
            SummaryTargetView {
                title: cl.title.clone(),
                card_count: cl.card_count,
                detail: format!("samples [{samples}] -> `{}`", cl.cli_command_hint),
            }
        })
        .collect();
    for cp in clusters.cross_pass_clusters.iter().take(2) {
        top_targets.push(SummaryTargetView {
            title: cp.title.clone(),
            card_count: cp.card_count,
            detail: format!("`{}`", cp.cli_command_hint),
        });
    }
    top_targets
}

/// Renders the concise (~35–45 line) Markdown executive summary via the Askama `summary.txt` template.
pub fn render_summary_markdown(report: &OracleComplianceReport, all_bits: bool) -> String {
    let modern_cnt = report.cohort_counts[PsctCohort::ModernPsct as usize];
    let early_cnt = report.cohort_counts[PsctCohort::EarlyPsct as usize];
    let legacy_cnt = report.cohort_counts[PsctCohort::LegacyPrePsct as usize];
    let total_cards = report.total_corpus_cards.max(1) as f64;
    let is_modern_cohort = report.options.cohort_filter == CohortFilter::Modern;

    let pass_parts: Vec<String> = DiagnosticPass::ALL
        .iter()
        .map(|&pass| {
            let wm = PASS_ACTIONABLE_FN_WATERMARKS[pass as usize].1;
            let actual = report.pass_diagnostics.counts[pass as usize];
            format!("`{}`: **{actual}** (wm `{wm}`)", pass.label())
        })
        .collect();

    let fam_parts: Vec<String> = COARSE_FAMILY_WATERMARKS
        .iter()
        .enumerate()
        .map(|(idx, wm)| {
            let ev = wm.evaluate(
                report.tp_families[idx],
                report.actionable_fn_families[idx],
                0,
                is_modern_cohort,
            );
            format!(
                "`{}`: {:.2}% (`{}` TP / `{}` FN, wm `{}`)",
                wm.name, ev.feasible_pct, ev.tp, ev.actionable_fn, wm.max_actionable_fn
            )
        })
        .collect();

    let (bit_rows, tighten_hints) =
        build_summary_bit_rows_and_hints(report, all_bits, is_modern_cohort);
    let top_targets = build_summary_top_targets(report);
    let structural_checked = report.structural_total_checked();
    let structural_passing = structural_checked.saturating_sub(report.structural_total_gaps());

    SummaryTemplate {
        cohort_label: report.options.cohort_filter.label(),
        overall_feasible_pct: format!("{:.2}", report.overall_feasible_compliance_pct()),
        overall_feasible_bps: report.overall_feasible_compliance_bps(),
        total_tp_bits: report.total_tp_bits(),
        total_feasible_bits: report.total_feasible_bits(),
        total_actionable_fn_bits: report.total_actionable_fn_bits(),
        raw_cdb_recall_pct: format!("{:.2}", report.raw_cdb_recall_pct()),
        total_cdb_bits: report.total_tp_bits()
            + report.total_actionable_fn_bits()
            + report.total_uncorroborated_cdb_bits(),
        total_uncorroborated_cdb_bits: report.total_uncorroborated_cdb_bits(),
        full_card_pct: format!("{:.2}", report.full_card_compliance_pct()),
        cohort_cards_zero_actionable_fn: report.cohort_cards_zero_actionable_fn,
        cohort_cards_with_cdb_tags: report.cohort_cards_with_cdb_tags,
        cohort_total_cards_zero_actionable_fn: report.cohort_total_cards_zero_actionable_fn,
        cohort_evaluated_cards: report.cohort_evaluated_cards,
        cross_pass_sync_pct: format!("{:.2}", report.cross_pass_sync_rate_pct()),
        cross_pass_zero_gap_cards: report.cross_pass_zero_gap_cards,
        cross_pass_checked: report.cross_pass_checked,
        cross_pass_clause_gaps: report.cross_pass_clause_to_gist_gaps,
        cross_pass_clause_wm: CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
        cross_pass_cost_gaps: report.cross_pass_cost_to_callout_gaps,
        cross_pass_cost_wm: CROSS_PASS_COST_TO_CALLOUT_WATERMARK,
        cross_pass_step_gaps: report.cross_pass_step_to_gist_gaps,
        cross_pass_step_wm: CROSS_PASS_STEP_TO_GIST_WATERMARK,
        structural_conformance_pct: format!("{:.2}", report.structural_conformance_pct()),
        structural_total_passing: structural_passing,
        structural_total_checked: structural_checked,
        structural_extra_deck_gaps: report.structural_extra_deck_gaps,
        structural_extra_deck_checked: report.structural_extra_deck_checked,
        structural_extra_deck_wm: STRUCTURAL_EXTRA_DECK_WATERMARK,
        structural_pendulum_gaps: report.structural_pendulum_gaps,
        structural_pendulum_checked: report.structural_pendulum_checked,
        structural_pendulum_wm: STRUCTURAL_PENDULUM_WATERMARK,
        structural_spsummon_gaps: report.structural_spsummon_gaps,
        structural_spsummon_checked: report.structural_spsummon_checked,
        structural_spsummon_wm: STRUCTURAL_SPSUMMON_WATERMARK,
        structural_prompt_gaps: report.structural_prompt_gaps,
        structural_prompt_checked: report.structural_prompt_checked,
        structural_prompt_wm: STRUCTURAL_PROMPT_WATERMARK,
        modern_cnt,
        modern_pct: format!("{:.1}", modern_cnt as f64 * 100.0 / total_cards),
        early_cnt,
        early_pct: format!("{:.1}", early_cnt as f64 * 100.0 / total_cards),
        legacy_cnt,
        legacy_pct: format!("{:.1}", legacy_cnt as f64 * 100.0 / total_cards),
        total_corpus_cards: report.total_corpus_cards,
        pass_summary_line: pass_parts.join(" | "),
        family_summary_line: fam_parts.join(" | "),
        bit_table_subtitle: if all_bits {
            "All 32 Bits"
        } else {
            "Non-Zero Actionable FN Bits Only; pass --all-bits for all 32"
        },
        bit_rows,
        tighten_hints,
        top_targets,
    }
    .render()
    .expect("render summary.txt")
}

struct ClusterItemView {
    title: String,
    card_count: usize,
    pattern_signature: String,
    target_file_hint: &'static str,
    samples_joined: String,
    cli_command_hint: String,
}

impl From<&PatternCluster> for ClusterItemView {
    fn from(cl: &PatternCluster) -> Self {
        Self {
            title: cl.title.clone(),
            card_count: cl.card_count,
            pattern_signature: cl.pattern_signature.clone(),
            target_file_hint: cl.target_file_hint,
            samples_joined: format_sample_list(&cl.sample_cards, 5, true),
            cli_command_hint: cl.cli_command_hint.clone(),
        }
    }
}

#[derive(Template)]
#[template(path = "clusters.txt")]
struct ClustersTemplate {
    cohort_label: &'static str,
    show_fn_section: bool,
    total_actionable_fn_bits: usize,
    fn_clusters: Vec<ClusterItemView>,
    show_gap_sections: bool,
    cross_pass_clusters: Vec<ClusterItemView>,
    structural_clusters: Vec<ClusterItemView>,
}

/// Renders the high-leverage pattern cluster Markdown report via the Askama `clusters.txt` template.
pub fn render_cluster_markdown(
    report: &OracleComplianceReport,
    pass_filter: Option<DiagnosticPass>,
    bit_filter: Option<EngineCategory>,
    gap_filter: Option<GapFilter>,
) -> String {
    let clusters = build_pattern_clusters(report);
    let fn_clusters: Vec<ClusterItemView> = clusters
        .actionable_fn_clusters
        .iter()
        .filter(|c| pass_filter.is_none_or(|p| c.pass == Some(p)))
        .filter(|c| bit_filter.is_none_or(|b| c.category.is_some_and(|cat| b.contains(cat))))
        .map(ClusterItemView::from)
        .collect();

    let cross_pass_clusters: Vec<ClusterItemView> = clusters
        .cross_pass_clusters
        .iter()
        .filter(|c| gap_filter.is_none_or(|gf| c.gap_kind.is_some_and(|k| gf.matches(k))))
        .map(ClusterItemView::from)
        .collect();

    let structural_clusters: Vec<ClusterItemView> = clusters
        .structural_clusters
        .iter()
        .filter(|c| gap_filter.is_none_or(|gf| c.gap_kind.is_some_and(|k| gf.matches(k))))
        .map(ClusterItemView::from)
        .collect();

    ClustersTemplate {
        cohort_label: report.options.cohort_filter.label(),
        show_fn_section: gap_filter.is_none(),
        total_actionable_fn_bits: report.total_actionable_fn_bits(),
        fn_clusters,
        show_gap_sections: pass_filter.is_none() && bit_filter.is_none(),
        cross_pass_clusters,
        structural_clusters,
    }
    .render()
    .expect("render clusters.txt")
}

struct SliceCardView {
    card_id: u32,
    card_name: String,
    cohort_label: String,
    card_type_label: String,
    actionable_fn_line: String,
    cross_pass_line: String,
    structural_line: String,
    uncorroborated_line: String,
    cdb_expected_bits: String,
    full_doc_bits: String,
    active_res_bits: String,
    gist_cat_bits: String,
    pass2_joined: String,
    pass3b_joined: String,
    pass4_roles_joined: String,
    pass4_callouts_joined: String,
    quoted_desc: String,
}

#[derive(Template)]
#[template(path = "slices.txt")]
struct SlicesTemplate {
    shown: usize,
    total_matching: usize,
    limit: usize,
    cards: Vec<SliceCardView>,
}

/// Renders bounded surgical card work-slices via the Askama `slices.txt` template.
pub fn render_card_slices_markdown(
    records: &[&CardComplianceRecord],
    limit: usize,
    include_uncorroborated: bool,
) -> String {
    let shown = records.len().min(limit);
    let cards: Vec<SliceCardView> = records
        .iter()
        .take(shown)
        .map(|rec| {
            let actionable_fn_line = rec
                .actionable_fns
                .iter()
                .map(|f| {
                    format!(
                        "`{}` (!system {}) -> **{}**",
                        f.bit_name,
                        f.sys_id,
                        f.pass.label()
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let cross_pass_line = rec
                .cross_pass_gaps
                .iter()
                .map(|g| {
                    format!(
                        "`{}` ({} -> missing {})",
                        g.kind.label(),
                        g.source_summary,
                        g.missing_expectation
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            let structural_line = rec
                .structural_gaps
                .iter()
                .map(|g| format!("`{}` ({})", g.kind.label(), g.detail))
                .collect::<Vec<_>>()
                .join("; ");
            let uncorroborated_line =
                if include_uncorroborated && !rec.uncorroborated_mask.is_empty() {
                    rec.uncorroborated_mask.format_bits()
                } else {
                    String::new()
                };

            SliceCardView {
                card_id: rec.card_id,
                card_name: rec.card_name.clone(),
                cohort_label: format!("{:?}", rec.cohort),
                card_type_label: format!("{:?}", rec.card_type),
                actionable_fn_line,
                cross_pass_line,
                structural_line,
                uncorroborated_line,
                cdb_expected_bits: rec.cdb_category.format_bits(),
                full_doc_bits: rec.masks.full_doc.format_bits(),
                active_res_bits: rec.masks.active_res.format_bits(),
                gist_cat_bits: rec.masks.gist_cat.format_bits(),
                pass2_joined: if rec.pass2_clause_summary.is_empty() {
                    "None".to_string()
                } else {
                    rec.pass2_clause_summary.join(" ; ")
                },
                pass3b_joined: if rec.pass3b_step_summary.is_empty() {
                    "None".to_string()
                } else {
                    rec.pass3b_step_summary.join(" ; ")
                },
                pass4_roles_joined: if rec.pass4_roles.is_empty() {
                    "None".to_string()
                } else {
                    rec.pass4_roles.join(", ")
                },
                pass4_callouts_joined: if rec.pass4_callouts.is_empty() {
                    "None".to_string()
                } else {
                    rec.pass4_callouts.join(", ")
                },
                quoted_desc: rec.desc.replace('\n', "\n  > "),
            }
        })
        .collect();

    SlicesTemplate {
        shown,
        total_matching: records.len(),
        limit,
        cards,
    }
    .render()
    .expect("render slices.txt")
}

struct WatermarkFamilyView {
    ident: &'static str,
    name: &'static str,
    tp: usize,
    act_fn: usize,
    bps: u32,
}

struct WatermarkBitView {
    ident: &'static str,
    label: &'static str,
    sys_id: u16,
    tp: usize,
    act_fn: usize,
    bps: u32,
}

struct WatermarkPassView {
    ident: &'static str,
    count: usize,
}

#[derive(Template)]
#[template(path = "watermarks.txt")]
struct WatermarksTemplate {
    families: Vec<WatermarkFamilyView>,
    fine_bits: Vec<WatermarkBitView>,
    passes: Vec<WatermarkPassView>,
    cross_pass_clause_to_gist_gaps: usize,
    cross_pass_cost_to_callout_gaps: usize,
    cross_pass_step_to_gist_gaps: usize,
    structural_extra_deck_gaps: usize,
    structural_pendulum_gaps: usize,
    structural_spsummon_gaps: usize,
    structural_prompt_gaps: usize,
}

/// Renders calibrated Rust watermark constant arrays via the Askama `watermarks.txt` template.
pub fn render_updated_watermarks_rust(report: &OracleComplianceReport) -> String {
    let families = COARSE_FAMILY_WATERMARKS
        .iter()
        .enumerate()
        .map(|(idx, wm)| {
            let ev = wm.evaluate(
                report.tp_families[idx],
                report.actionable_fn_families[idx],
                0,
                true,
            );
            WatermarkFamilyView {
                ident: EngineCategory::COARSE_FAMILIES[idx].1,
                name: wm.name,
                tp: ev.tp,
                act_fn: ev.actionable_fn,
                bps: ev.recall_bps as u32,
            }
        })
        .collect();

    let fine_bits = EngineCategory::ALL_BITS
        .iter()
        .enumerate()
        .map(|(bit_idx, &(bit, sys_id, label))| {
            let ev = FINE_BIT_WATERMARKS[bit_idx].evaluate(
                report.tp_bits[bit_idx],
                report.actionable_fn_bits[bit_idx],
                report.uncorroborated_cdb_bits[bit_idx],
                true,
            );
            WatermarkBitView {
                ident: bit.const_ident(),
                label,
                sys_id,
                tp: ev.tp,
                act_fn: ev.actionable_fn,
                bps: ev.recall_bps as u32,
            }
        })
        .collect();

    let passes = DiagnosticPass::ALL
        .iter()
        .map(|&pass| WatermarkPassView {
            ident: pass.ident(),
            count: report.pass_diagnostics.counts[pass as usize],
        })
        .collect();

    WatermarksTemplate {
        families,
        fine_bits,
        passes,
        cross_pass_clause_to_gist_gaps: report.cross_pass_clause_to_gist_gaps,
        cross_pass_cost_to_callout_gaps: report.cross_pass_cost_to_callout_gaps,
        cross_pass_step_to_gist_gaps: report.cross_pass_step_to_gist_gaps,
        structural_extra_deck_gaps: report.structural_extra_deck_gaps,
        structural_pendulum_gaps: report.structural_pendulum_gaps,
        structural_spsummon_gaps: report.structural_spsummon_gaps,
        structural_prompt_gaps: report.structural_prompt_gaps,
    }
    .render()
    .expect("render watermarks.txt")
}

struct HtmlPassPillView {
    short_code: &'static str,
    label: &'static str,
    badge_cls: &'static str,
    count: usize,
    watermark: usize,
}

struct HtmlClusterView {
    cluster_id: String,
    pass_attr: &'static str,
    bit_attr: String,
    gap_attr: &'static str,
    title: String,
    badge_cls: &'static str,
    card_count: usize,
    pattern_signature: String,
    samples_joined: String,
}

struct HtmlMatrixRowView {
    matrix_bit: String,
    sort_id_val: u16,
    code_label: String,
    name_val: String,
    display_label: String,
    hex_mask: Option<String>,
    tp: usize,
    min_tp_wm: usize,
    act_fn: usize,
    max_fn_wm: usize,
    uncorrob: usize,
    feasible_sort_val: String,
    feasible_pct: String,
    feasible_bar_pct: String,
    raw_sort_val: String,
    raw_pct: String,
    status_cls: &'static str,
    status_lbl: &'static str,
}

impl HtmlMatrixRowView {
    fn from_eval(
        wm: &CategoryWatermark,
        ev: WatermarkEval,
        matrix_bit: String,
        sort_id_val: u16,
        code_label: String,
        display_label: &str,
        hex_mask: Option<String>,
    ) -> Self {
        Self {
            matrix_bit,
            sort_id_val,
            code_label,
            name_val: display_label.to_string(),
            display_label: display_label.to_string(),
            hex_mask,
            tp: ev.tp,
            min_tp_wm: wm.min_tp,
            act_fn: ev.actionable_fn,
            max_fn_wm: wm.max_actionable_fn,
            uncorrob: ev.uncorroborated,
            feasible_sort_val: format!("{:.4}", ev.feasible_pct),
            feasible_pct: format!("{:.2}", ev.feasible_pct),
            feasible_bar_pct: format!("{:.1}", ev.feasible_pct.clamp(0.0, 100.0)),
            raw_sort_val: format!("{:.4}", ev.raw_pct),
            raw_pct: format!("{:.2}", ev.raw_pct),
            status_cls: ev.status_cls,
            status_lbl: ev.status_lbl,
        }
    }
}

struct HtmlCardRowView {
    is_open: bool,
    card_id: u32,
    card_name: String,
    cohort_name: String,
    clusters_csv: String,
    passes_csv: String,
    bits_csv: String,
    fn_bits_csv: String,
    fn_pass_bits_csv: String,
    gaps_csv: String,
    status_code: &'static str,
    search_blob: String,
    fn_badges: Vec<String>,
    cp_badges: Vec<String>,
    sg_badges: Vec<String>,
    is_fully_compliant: bool,
    desc: String,
    cdb_categories_str: String,
    tp_bits_str: String,
    actionable_fn_bits_str: String,
    uncorroborated_bits_str: String,
    full_doc_str: String,
    active_res_str: String,
    gist_cat_str: String,
    has_gap_diagnostics: bool,
    cross_pass_diagnostics: Vec<(String, String, String)>,
    structural_diagnostics: Vec<(String, String)>,
    pass2_summary: Vec<String>,
    pass3b_summary: Vec<String>,
    pass4_roles_str: String,
    pass4_callouts_str: String,
}

#[derive(Template)]
#[template(path = "report.html")]
struct HtmlDashboardTemplate {
    cohort_label: &'static str,
    cohort_evaluated_cards: usize,
    total_corpus_cards: usize,
    modern_cnt: usize,
    modern_pct: String,
    modern_width_pct: String,
    early_cnt: usize,
    early_pct: String,
    early_width_pct: String,
    legacy_cnt: usize,
    legacy_pct: String,
    legacy_width_pct: String,
    overall_feasible_pct: String,
    overall_feasible_width_pct: String,
    overall_feasible_bps: u32,
    total_tp_bits: usize,
    total_feasible_bits: usize,
    total_actionable_fn_bits: usize,
    raw_cdb_recall_pct: String,
    total_uncorroborated_cdb_bits: usize,
    full_card_pct: String,
    full_card_width_pct: String,
    cohort_cards_zero_actionable_fn: usize,
    cohort_cards_with_cdb_tags: usize,
    cohort_total_cards_zero_actionable_fn: usize,
    cross_pass_sync_pct: String,
    cross_pass_width_pct: String,
    cross_pass_zero_gap_cards: usize,
    cross_pass_checked: usize,
    cross_pass_clause_to_gist_gaps: usize,
    cross_pass_cost_to_callout_gaps: usize,
    cross_pass_step_to_gist_gaps: usize,
    structural_conformance_pct: String,
    structural_width_pct: String,
    structural_total_passing: usize,
    structural_total_checked: usize,
    structural_extra_deck_gaps: usize,
    structural_pendulum_gaps: usize,
    structural_spsummon_gaps: usize,
    structural_prompt_gaps: usize,
    pass_pills: Vec<HtmlPassPillView>,
    clusters: Vec<HtmlClusterView>,
    matrix_rows: Vec<HtmlMatrixRowView>,
    family_bit_options: Vec<(String, &'static str)>,
    bit_options: Vec<(u16, &'static str)>,
    cards: Vec<HtmlCardRowView>,
}

fn family_system_ids_csv(mask: EngineCategory) -> String {
    EngineCategory::ALL_BITS
        .iter()
        .filter(|&&(bit, _, _)| mask.contains(bit))
        .map(|&(_, sys_id, _)| sys_id.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn build_html_pass_pills(
    report: &OracleComplianceReport,
    is_modern_cohort: bool,
) -> Vec<HtmlPassPillView> {
    DiagnosticPass::ALL
        .iter()
        .map(|&pass| {
            let count = report.pass_diagnostics.counts[pass as usize];
            let wm = PASS_ACTIONABLE_FN_WATERMARKS[pass as usize].1;
            let badge_cls = if count == 0 {
                "badge-ok"
            } else if !is_modern_cohort || count <= wm {
                "badge-warn"
            } else {
                "badge-err"
            };
            HtmlPassPillView {
                short_code: pass.short_code(),
                label: pass.label(),
                badge_cls,
                count,
                watermark: wm,
            }
        })
        .collect()
}

fn build_html_clusters(report: &OracleComplianceReport) -> Vec<HtmlClusterView> {
    let cluster_report = build_pattern_clusters(report);
    let mut clusters = Vec::new();
    for cl in &cluster_report.actionable_fn_clusters {
        let sys_id = cl.category.and_then(EngineCategory::system_id).unwrap_or(0);
        clusters.push(HtmlClusterView {
            cluster_id: cl.cluster_id.clone(),
            pass_attr: cl.pass.map(|p| p.short_code()).unwrap_or(""),
            bit_attr: if sys_id > 0 {
                sys_id.to_string()
            } else {
                String::new()
            },
            gap_attr: "actionable-fn",
            title: cl.title.clone(),
            badge_cls: "badge-err",
            card_count: cl.card_count,
            pattern_signature: cl.pattern_signature.clone(),
            samples_joined: format_sample_list(&cl.sample_cards, 5, false),
        });
    }
    for cp in &cluster_report.cross_pass_clusters {
        clusters.push(HtmlClusterView {
            cluster_id: cp.cluster_id.clone(),
            pass_attr: "",
            bit_attr: String::new(),
            gap_attr: cp.gap_kind.map(|k| k.short_code()).unwrap_or(""),
            title: cp.title.clone(),
            badge_cls: "badge-purple",
            card_count: cp.card_count,
            pattern_signature: cp.pattern_signature.clone(),
            samples_joined: format_sample_list(&cp.sample_cards, 5, false),
        });
    }
    for sg in &cluster_report.structural_clusters {
        clusters.push(HtmlClusterView {
            cluster_id: sg.cluster_id.clone(),
            pass_attr: "",
            bit_attr: String::new(),
            gap_attr: "structural",
            title: sg.title.clone(),
            badge_cls: "badge-warn",
            card_count: sg.card_count,
            pattern_signature: sg.pattern_signature.clone(),
            samples_joined: format_sample_list(&sg.sample_cards, 5, false),
        });
    }
    clusters
}

fn build_html_matrix_rows(
    report: &OracleComplianceReport,
    is_modern_cohort: bool,
) -> Vec<HtmlMatrixRowView> {
    let mut matrix_rows = Vec::with_capacity(36);
    for (idx, wm) in COARSE_FAMILY_WATERMARKS.iter().enumerate() {
        let ev = wm.evaluate(
            report.tp_families[idx],
            report.actionable_fn_families[idx],
            0,
            is_modern_cohort,
        );
        matrix_rows.push(HtmlMatrixRowView::from_eval(
            wm,
            ev,
            family_system_ids_csv(wm.category),
            1000 + idx as u16,
            "FAMILY".to_string(),
            wm.name,
            None,
        ));
    }
    for (bit_idx, &(bit, sys_id, label)) in EngineCategory::ALL_BITS.iter().enumerate() {
        let wm = &FINE_BIT_WATERMARKS[bit_idx];
        let ev = wm.evaluate(
            report.tp_bits[bit_idx],
            report.actionable_fn_bits[bit_idx],
            report.uncorroborated_cdb_bits[bit_idx],
            is_modern_cohort,
        );
        matrix_rows.push(HtmlMatrixRowView::from_eval(
            wm,
            ev,
            sys_id.to_string(),
            sys_id,
            sys_id.to_string(),
            label,
            Some(format!("0x{:08X}", bit.bits())),
        ));
    }
    matrix_rows
}

/// Renders the self-contained interactive HTML compliance dashboard via the Askama `report.html` template.
pub fn render_html_dashboard(report: &OracleComplianceReport, args: &ReportCliArgs) -> String {
    let modern_cnt = report.cohort_counts[PsctCohort::ModernPsct as usize];
    let early_cnt = report.cohort_counts[PsctCohort::EarlyPsct as usize];
    let legacy_cnt = report.cohort_counts[PsctCohort::LegacyPrePsct as usize];
    let total_cards = report.total_corpus_cards.max(1) as f64;
    let modern_pct_f = modern_cnt as f64 * 100.0 / total_cards;
    let early_pct_f = early_cnt as f64 * 100.0 / total_cards;
    let legacy_pct_f = legacy_cnt as f64 * 100.0 / total_cards;

    let feasible_pct = report.overall_feasible_compliance_pct();
    let full_card_pct = report.full_card_compliance_pct();
    let cross_pass_pct = report.cross_pass_sync_rate_pct();
    let structural_pct = report.structural_conformance_pct();
    let structural_checked = report.structural_total_checked();
    let structural_passing = structural_checked.saturating_sub(report.structural_total_gaps());
    let is_modern_cohort = report.options.cohort_filter == CohortFilter::Modern;

    let family_bit_options: Vec<(String, &'static str)> = COARSE_FAMILY_WATERMARKS
        .iter()
        .map(|wm| (family_system_ids_csv(wm.category), wm.name))
        .collect();
    let bit_options: Vec<(u16, &'static str)> = EngineCategory::ALL_BITS
        .iter()
        .map(|&(_, sys_id, label)| (sys_id, label))
        .collect();
    let cards: Vec<HtmlCardRowView> = select_html_inspector_cards(report, args)
        .into_iter()
        .enumerate()
        .map(|(idx, rec)| build_html_card_row(rec, idx < 3 && !rec.actionable_fns.is_empty()))
        .collect();

    HtmlDashboardTemplate {
        cohort_label: report.options.cohort_filter.label(),
        cohort_evaluated_cards: report.cohort_evaluated_cards,
        total_corpus_cards: report.total_corpus_cards,
        modern_cnt,
        modern_pct: format!("{modern_pct_f:.1}"),
        modern_width_pct: format!("{modern_pct_f:.2}"),
        early_cnt,
        early_pct: format!("{early_pct_f:.1}"),
        early_width_pct: format!("{early_pct_f:.2}"),
        legacy_cnt,
        legacy_pct: format!("{legacy_pct_f:.1}"),
        legacy_width_pct: format!("{legacy_pct_f:.2}"),
        overall_feasible_pct: format!("{feasible_pct:.2}"),
        overall_feasible_width_pct: format!("{:.2}", feasible_pct.clamp(0.0, 100.0)),
        overall_feasible_bps: report.overall_feasible_compliance_bps(),
        total_tp_bits: report.total_tp_bits(),
        total_feasible_bits: report.total_feasible_bits(),
        total_actionable_fn_bits: report.total_actionable_fn_bits(),
        raw_cdb_recall_pct: format!("{:.2}", report.raw_cdb_recall_pct()),
        total_uncorroborated_cdb_bits: report.total_uncorroborated_cdb_bits(),
        full_card_pct: format!("{full_card_pct:.2}"),
        full_card_width_pct: format!("{:.2}", full_card_pct.clamp(0.0, 100.0)),
        cohort_cards_zero_actionable_fn: report.cohort_cards_zero_actionable_fn,
        cohort_cards_with_cdb_tags: report.cohort_cards_with_cdb_tags,
        cohort_total_cards_zero_actionable_fn: report.cohort_total_cards_zero_actionable_fn,
        cross_pass_sync_pct: format!("{cross_pass_pct:.2}"),
        cross_pass_width_pct: format!("{:.2}", cross_pass_pct.clamp(0.0, 100.0)),
        cross_pass_zero_gap_cards: report.cross_pass_zero_gap_cards,
        cross_pass_checked: report.cross_pass_checked,
        cross_pass_clause_to_gist_gaps: report.cross_pass_clause_to_gist_gaps,
        cross_pass_cost_to_callout_gaps: report.cross_pass_cost_to_callout_gaps,
        cross_pass_step_to_gist_gaps: report.cross_pass_step_to_gist_gaps,
        structural_conformance_pct: format!("{structural_pct:.2}"),
        structural_width_pct: format!("{:.2}", structural_pct.clamp(0.0, 100.0)),
        structural_total_passing: structural_passing,
        structural_total_checked: structural_checked,
        structural_extra_deck_gaps: report.structural_extra_deck_gaps,
        structural_pendulum_gaps: report.structural_pendulum_gaps,
        structural_spsummon_gaps: report.structural_spsummon_gaps,
        structural_prompt_gaps: report.structural_prompt_gaps,
        pass_pills: build_html_pass_pills(report, is_modern_cohort),
        clusters: build_html_clusters(report),
        matrix_rows: build_html_matrix_rows(report, is_modern_cohort),
        family_bit_options,
        bit_options,
        cards,
    }
    .render()
    .expect("render report.html")
}

/// Writes the rendered HTML compliance dashboard to `path`, creating parent directories if needed.
pub fn write_html_dashboard(
    report: &OracleComplianceReport,
    args: &ReportCliArgs,
    path: &Path,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let html = render_html_dashboard(report, args);
    fs::write(path, html)
}

fn select_html_inspector_cards<'a>(
    report: &'a OracleComplianceReport,
    args: &ReportCliArgs,
) -> Vec<&'a CardComplianceRecord> {
    let mut selected: Vec<&CardComplianceRecord> = if args.has_slice_filters() {
        filter_card_records(report, args)
    } else {
        report
            .card_records
            .iter()
            .filter(|r| r.has_any_issue(args.include_uncorroborated))
            .collect()
    };

    selected.sort_by_key(|r| {
        let priority = if !r.actionable_fns.is_empty() {
            0u8
        } else if !r.cross_pass_gaps.is_empty() || !r.structural_gaps.is_empty() {
            1u8
        } else if !r.uncorroborated_mask.is_empty() {
            2u8
        } else {
            3u8
        };
        (priority, r.card_id)
    });

    let sample_compliant_cap = 20usize;
    let mut added_compliant = 0usize;
    for rec in &report.card_records {
        if added_compliant >= sample_compliant_cap || selected.len() >= args.max_cards {
            break;
        }
        if rec.is_fully_compliant() && !rec.cdb_category.is_empty() {
            selected.push(rec);
            added_compliant += 1;
        }
    }
    selected.truncate(args.max_cards);
    selected
}

struct CardFilterCsvs {
    clusters_csv: String,
    passes_csv: String,
    bits_csv: String,
    fn_bits_csv: String,
    fn_pass_bits_csv: String,
    gaps_csv: String,
    status_code: &'static str,
}

fn build_card_filter_csvs(rec: &CardComplianceRecord) -> CardFilterCsvs {
    let mut passes_vec: Vec<&str> = rec
        .actionable_fns
        .iter()
        .map(|f| f.pass.short_code())
        .collect();
    passes_vec.sort_unstable();
    passes_vec.dedup();

    let fn_bits_vec: Vec<String> = rec
        .actionable_fns
        .iter()
        .map(|f| f.sys_id.to_string())
        .collect();
    let fn_pass_bits_vec: Vec<String> = rec
        .actionable_fns
        .iter()
        .map(|f| format!("{}:{}", f.pass.short_code(), f.sys_id))
        .collect();
    let issue_bits_mask = rec.actionable_fn_mask | rec.uncorroborated_mask;
    let mut bits_vec = fn_bits_vec.clone();
    for &(bit, sys_id, _) in EngineCategory::ALL_BITS {
        if issue_bits_mask.contains(bit) {
            let s = sys_id.to_string();
            if !bits_vec.contains(&s) {
                bits_vec.push(s);
            }
        }
    }

    let mut gaps_vec: Vec<&str> = Vec::new();
    if !rec.actionable_fns.is_empty() {
        gaps_vec.push("actionable-fn");
    }
    for cp in &rec.cross_pass_gaps {
        gaps_vec.push(cp.kind.short_code());
    }
    if !rec.structural_gaps.is_empty() {
        gaps_vec.push("structural");
    }
    if !rec.uncorroborated_mask.is_empty() {
        gaps_vec.push("uncorroborated");
    }

    let status_code = if !rec.actionable_fns.is_empty() {
        "has-fn"
    } else if !rec.cross_pass_gaps.is_empty() || !rec.structural_gaps.is_empty() {
        "has-gap"
    } else {
        "compliant"
    };

    CardFilterCsvs {
        clusters_csv: rec.cluster_ids().join(","),
        passes_csv: passes_vec.join(","),
        bits_csv: bits_vec.join(","),
        fn_bits_csv: fn_bits_vec.join(","),
        fn_pass_bits_csv: fn_pass_bits_vec.join(","),
        gaps_csv: gaps_vec.join(","),
        status_code,
    }
}

fn build_html_card_row(rec: &CardComplianceRecord, is_open: bool) -> HtmlCardRowView {
    let csvs = build_card_filter_csvs(rec);
    let fn_badges = rec
        .actionable_fns
        .iter()
        .map(|f| {
            format!(
                "FN: {} (!system {}) [{}]",
                f.bit_name,
                f.sys_id,
                f.pass.short_code().to_ascii_uppercase()
            )
        })
        .collect();
    let cp_badges = rec
        .cross_pass_gaps
        .iter()
        .map(|cp| format!("Gap: {}", cp.kind.label()))
        .collect();
    let sg_badges = rec
        .structural_gaps
        .iter()
        .map(|sg| format!("Struct: {}", sg.kind.label()))
        .collect();

    let cross_pass_diagnostics: Vec<(String, String, String)> = rec
        .cross_pass_gaps
        .iter()
        .map(|cp| {
            (
                cp.kind.label().to_string(),
                cp.source_summary.clone(),
                cp.missing_expectation.clone(),
            )
        })
        .collect();
    let structural_diagnostics: Vec<(String, String)> = rec
        .structural_gaps
        .iter()
        .map(|sg| (sg.kind.label().to_string(), sg.detail.clone()))
        .collect();

    HtmlCardRowView {
        is_open,
        card_id: rec.card_id,
        card_name: rec.card_name.clone(),
        cohort_name: format!("{:?}", rec.cohort),
        clusters_csv: csvs.clusters_csv,
        passes_csv: csvs.passes_csv,
        bits_csv: csvs.bits_csv,
        fn_bits_csv: csvs.fn_bits_csv,
        fn_pass_bits_csv: csvs.fn_pass_bits_csv,
        gaps_csv: csvs.gaps_csv,
        status_code: csvs.status_code,
        search_blob: format!("{} {} {}", rec.card_id, rec.card_name, rec.desc).to_ascii_lowercase(),
        fn_badges,
        cp_badges,
        sg_badges,
        is_fully_compliant: rec.is_fully_compliant(),
        desc: rec.desc.clone(),
        cdb_categories_str: rec.cdb_category.format_bits(),
        tp_bits_str: rec.matched_tp_mask.format_bits(),
        actionable_fn_bits_str: rec.actionable_fn_mask.format_bits(),
        uncorroborated_bits_str: rec.uncorroborated_mask.format_bits(),
        full_doc_str: rec.masks.full_doc.format_bits(),
        active_res_str: rec.masks.active_res.format_bits(),
        gist_cat_str: rec.masks.gist_cat.format_bits(),
        has_gap_diagnostics: !cross_pass_diagnostics.is_empty()
            || !structural_diagnostics.is_empty(),
        cross_pass_diagnostics,
        structural_diagnostics,
        pass2_summary: rec.pass2_clause_summary.clone(),
        pass3b_summary: rec.pass3b_step_summary.clone(),
        pass4_roles_str: if rec.pass4_roles.is_empty() {
            "None".to_string()
        } else {
            rec.pass4_roles.join(", ")
        },
        pass4_callouts_str: if rec.pass4_callouts.is_empty() {
            "None".to_string()
        } else {
            rec.pass4_callouts.join(", ")
        },
    }
}

fn format_sample_list(samples: &[(u32, String)], cap: usize, code_wrap: bool) -> String {
    samples
        .iter()
        .take(cap)
        .map(|(id, name)| {
            if code_wrap {
                format!("`{id}` ({name})")
            } else {
                format!("{id} ({name})")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// ============================================================================
// Lua 5.4 AST 9-Dimension Zone & Controller Oracle Rendering
// ============================================================================

struct LuaSummaryDimRowView {
    short_code: &'static str,
    label: &'static str,
    exact_cards: usize,
    min_exact_wm: usize,
    disagreed_cards: usize,
    max_disagreed_wm: usize,
    exact_pct: String,
    tp: usize,
    min_tp_wm: usize,
    fn_count: usize,
    max_fn_wm: usize,
    fp: usize,
    max_fp_wm: usize,
    precision_sort_val: String,
    precision_pct: String,
    precision_bar_pct: String,
    recall_sort_val: String,
    recall_pct: String,
    recall_bar_pct: String,
    f1_sort_val: String,
    f1_pct: String,
    status_cls: &'static str,
    status: &'static str,
}

struct LuaSummaryItemRowView {
    dim_code: &'static str,
    dim_label: &'static str,
    item_key: &'static str,
    tp: usize,
    min_tp_wm: usize,
    fn_count: usize,
    max_fn_wm: usize,
    fp: usize,
    max_fp_wm: usize,
    tn: usize,
    precision_sort_val: String,
    precision_pct: String,
    precision_bar_pct: String,
    recall_sort_val: String,
    recall_pct: String,
    recall_bar_pct: String,
    f1_sort_val: String,
    f1_pct: String,
    acc_sort_val: String,
    accuracy_pct: String,
    status_cls: &'static str,
    status: &'static str,
}

struct LuaSliceCommandView {
    label: &'static str,
    disagreed_cards: usize,
    samples: String,
    cli_hint: String,
}

#[derive(Template)]
#[template(path = "lua_zone_summary.txt")]
struct LuaZoneSummaryTemplate {
    cohort_label: &'static str,
    total_evaluated_cards: usize,
    global_helper_count: usize,
    exact_target_pct: String,
    exact_target_cards: usize,
    disagreed_target_cards: usize,
    wm_target_disagreed: usize,
    exact_all_zones_pct: String,
    exact_all_zones_cards: usize,
    disagreed_all_zones_cards: usize,
    wm_all_zones_disagreed: usize,
    exact_self_range_pct: String,
    exact_self_range_cards: usize,
    disagreed_self_range_cards: usize,
    wm_self_range_disagreed: usize,
    exact_cost_pct: String,
    exact_cost_cards: usize,
    disagreed_cost_cards: usize,
    wm_cost_disagreed: usize,
    exact_all_dims_pct: String,
    exact_all_dims_cards: usize,
    dim_rows: Vec<LuaSummaryDimRowView>,
    item_rows: Vec<LuaSummaryItemRowView>,
    tighten_hints: Vec<String>,
    slice_commands: Vec<LuaSliceCommandView>,
}

fn build_lua_dim_and_item_rows(
    report: &LuaZoneOracleReport,
    is_modern_cohort: bool,
) -> (
    Vec<LuaSummaryDimRowView>,
    Vec<LuaSummaryItemRowView>,
    Vec<String>,
) {
    let mut dim_rows = Vec::with_capacity(9);
    let mut item_rows = Vec::with_capacity(48);
    let mut tighten_hints = Vec::new();

    for (idx, wm) in LUA_ZONE_DIM_WATERMARKS.iter().enumerate() {
        let m = report.dim_aggregate_metrics[idx];
        let ev = wm.evaluate(
            report.exact_dim_matches[idx],
            report.total_evaluated_cards,
            m.tp,
            m.fn_count,
            m.fp,
            is_modern_cohort,
        );
        if ev.is_tightenable {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] Lua Dim '{}': actual (exact={}, disagreed={}, tp={}, fn={}, fp={}, rec_bps={}, prec_bps={}) improved past watermark ({}, {}, {}, {}, {}, {}, {})",
                wm.name,
                ev.exact_cards,
                ev.disagreed_cards,
                ev.tp,
                ev.fn_count,
                ev.fp,
                ev.recall_bps,
                ev.precision_bps,
                wm.min_exact_cards,
                wm.max_disagreed_cards,
                wm.min_tp,
                wm.max_fn,
                wm.max_fp,
                wm.min_recall_bps,
                wm.min_precision_bps,
            ));
        }
        dim_rows.push(LuaSummaryDimRowView {
            short_code: wm.dim.short_code(),
            label: wm.name,
            exact_cards: ev.exact_cards,
            min_exact_wm: wm.min_exact_cards,
            disagreed_cards: ev.disagreed_cards,
            max_disagreed_wm: wm.max_disagreed_cards,
            exact_pct: format!("{:.2}", ev.exact_pct),
            tp: ev.tp,
            min_tp_wm: wm.min_tp,
            fn_count: ev.fn_count,
            max_fn_wm: wm.max_fn,
            fp: ev.fp,
            max_fp_wm: wm.max_fp,
            precision_sort_val: format!("{:.4}", ev.precision_pct),
            precision_pct: format!("{:.1}", ev.precision_pct),
            precision_bar_pct: format!("{:.1}", ev.precision_pct.clamp(0.0, 100.0)),
            recall_sort_val: format!("{:.4}", ev.recall_pct),
            recall_pct: format!("{:.1}", ev.recall_pct),
            recall_bar_pct: format!("{:.1}", ev.recall_pct.clamp(0.0, 100.0)),
            f1_sort_val: format!("{:.4}", ev.f1_pct),
            f1_pct: format!("{:.1}", ev.f1_pct),
            status_cls: ev.status_cls,
            status: ev.status_lbl,
        });
    }

    for wm in &LUA_ZONE_ITEM_WATERMARKS {
        let m = report.item_metrics(wm.dim, wm.item_key).unwrap_or_default();
        let ev = wm.evaluate(m.tp, m.fn_count, m.fp, m.tn, is_modern_cohort);
        if ev.is_tightenable {
            tighten_hints.push(format!(
                "[RATCHET TIGHTEN HINT] Lua Item '{}': actual (tp={}, fn={}, fp={}, rec_bps={}, prec_bps={}) improved past watermark ({}, {}, {}, {}, {})",
                wm.label,
                ev.tp,
                ev.fn_count,
                ev.fp,
                ev.recall_bps,
                ev.precision_bps,
                wm.min_tp,
                wm.max_fn,
                wm.max_fp,
                wm.min_recall_bps,
                wm.min_precision_bps,
            ));
        }
        item_rows.push(LuaSummaryItemRowView {
            dim_code: wm.dim.short_code(),
            dim_label: wm.dim.label(),
            item_key: wm.item_key,
            tp: ev.tp,
            min_tp_wm: wm.min_tp,
            fn_count: ev.fn_count,
            max_fn_wm: wm.max_fn,
            fp: ev.fp,
            max_fp_wm: wm.max_fp,
            tn: ev.tn,
            precision_sort_val: format!("{:.4}", ev.precision_pct),
            precision_pct: format!("{:.1}", ev.precision_pct),
            precision_bar_pct: format!("{:.1}", ev.precision_pct.clamp(0.0, 100.0)),
            recall_sort_val: format!("{:.4}", ev.recall_pct),
            recall_pct: format!("{:.1}", ev.recall_pct),
            recall_bar_pct: format!("{:.1}", ev.recall_pct.clamp(0.0, 100.0)),
            f1_sort_val: format!("{:.4}", ev.f1_pct),
            f1_pct: format!("{:.1}", ev.f1_pct),
            acc_sort_val: format!("{:.4}", ev.accuracy_pct),
            accuracy_pct: format!("{:.1}", ev.accuracy_pct),
            status_cls: ev.status_cls,
            status: ev.status_lbl,
        });
    }

    (dim_rows, item_rows, tighten_hints)
}

/// Renders the Markdown executive summary for the 9-dimension Lua 5.4 AST Zone & Controller Oracle.
pub fn render_lua_zone_summary_markdown(report: &LuaZoneOracleReport) -> String {
    let is_modern_cohort = report.options.cohort_filter == CohortFilter::Modern;
    let (dim_rows, item_rows, tighten_hints) =
        build_lua_dim_and_item_rows(report, is_modern_cohort);

    let mut slice_commands = Vec::new();
    for &dim in &[
        LuaZoneDim::TargetZones,
        LuaZoneDim::TargetController,
        LuaZoneDim::SelfRange,
        LuaZoneDim::CostZones,
        LuaZoneDim::AllZones,
        LuaZoneDim::DirectedEdges,
    ] {
        let disagreed = report.filter_disagreements_by_dim(dim);
        let samples: Vec<(u32, String)> = disagreed
            .iter()
            .take(3)
            .map(|r| (r.card_id, r.card_name.clone()))
            .collect();
        slice_commands.push(LuaSliceCommandView {
            label: dim.label(),
            disagreed_cards: disagreed.len(),
            samples: format_sample_list(&samples, 3, true),
            cli_hint: format!(
                "cargo run --release --bin oracle-report -- --lua-dim {} --limit 5",
                dim.short_code()
            ),
        });
    }

    LuaZoneSummaryTemplate {
        cohort_label: report.options.cohort_filter.label(),
        total_evaluated_cards: report.total_evaluated_cards,
        global_helper_count: report.global_helper_count,
        exact_target_pct: format!("{:.2}", report.dim_exact_pct(LuaZoneDim::TargetZones)),
        exact_target_cards: report.exact_dim_matches[LuaZoneDim::TargetZones as usize],
        disagreed_target_cards: report.dim_disagreed_cards(LuaZoneDim::TargetZones),
        wm_target_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::TargetZones as usize]
            .max_disagreed_cards,
        exact_all_zones_pct: format!("{:.2}", report.dim_exact_pct(LuaZoneDim::AllZones)),
        exact_all_zones_cards: report.exact_dim_matches[LuaZoneDim::AllZones as usize],
        disagreed_all_zones_cards: report.dim_disagreed_cards(LuaZoneDim::AllZones),
        wm_all_zones_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::AllZones as usize]
            .max_disagreed_cards,
        exact_self_range_pct: format!("{:.2}", report.dim_exact_pct(LuaZoneDim::SelfRange)),
        exact_self_range_cards: report.exact_dim_matches[LuaZoneDim::SelfRange as usize],
        disagreed_self_range_cards: report.dim_disagreed_cards(LuaZoneDim::SelfRange),
        wm_self_range_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::SelfRange as usize]
            .max_disagreed_cards,
        exact_cost_pct: format!("{:.2}", report.dim_exact_pct(LuaZoneDim::CostZones)),
        exact_cost_cards: report.exact_dim_matches[LuaZoneDim::CostZones as usize],
        disagreed_cost_cards: report.dim_disagreed_cards(LuaZoneDim::CostZones),
        wm_cost_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::CostZones as usize]
            .max_disagreed_cards,
        exact_all_dims_pct: format!("{:.2}", report.exact_all_dims_pct()),
        exact_all_dims_cards: report.exact_all_dims_cards,
        dim_rows,
        item_rows,
        tighten_hints,
        slice_commands,
    }
    .render()
    .expect("render lua_zone_summary.txt")
}

struct LuaSliceCardView {
    card_id: u32,
    card_name: String,
    cohort_label: String,
    card_type_label: String,
    focus_lua: String,
    focus_comp: String,
    missing_fn_line: String,
    extra_fp_line: String,
    lua_all: String,
    comp_all: String,
    lua_self: String,
    comp_self: String,
    lua_aura: String,
    comp_aura: String,
    lua_cost: String,
    comp_cost: String,
    lua_target: String,
    comp_target: String,
    lua_ctrl: String,
    comp_ctrl: String,
    lua_from: String,
    comp_from: String,
    lua_to: String,
    comp_to: String,
    lua_edges: String,
    comp_edges: String,
    quoted_desc: String,
}

#[derive(Template)]
#[template(path = "lua_zone_slices.txt")]
struct LuaZoneSlicesTemplate {
    dim_code: &'static str,
    dim_label: &'static str,
    target_file_hint: &'static str,
    shown: usize,
    total_matching: usize,
    limit: usize,
    cards: Vec<LuaSliceCardView>,
}

/// Renders bounded surgical card disagreement work-slices for a specific `LuaZoneDim`.
pub fn render_lua_zone_slices_markdown(
    report: &LuaZoneOracleReport,
    dim: LuaZoneDim,
    limit: usize,
) -> String {
    let matching = report.filter_disagreements_by_dim(dim);
    let shown = matching.len().min(limit);
    let cards: Vec<LuaSliceCardView> = matching
        .iter()
        .take(shown)
        .map(|rec| {
            let lp = &rec.lua_profile;
            let cp = &rec.compiler_profile;
            let (fn_items, fp_items) = CardZoneProfile::diff_dimension(lp, cp, dim);
            LuaSliceCardView {
                card_id: rec.card_id,
                card_name: rec.card_name.clone(),
                cohort_label: format!("{:?}", rec.cohort),
                card_type_label: format!("{:?}", rec.card_type),
                focus_lua: lp.format_dimension(dim),
                focus_comp: cp.format_dimension(dim),
                missing_fn_line: fn_items
                    .iter()
                    .map(|s| format!("`{s}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                extra_fp_line: fp_items
                    .iter()
                    .map(|s| format!("`{s}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                lua_all: lp.format_dimension(LuaZoneDim::AllZones),
                comp_all: cp.format_dimension(LuaZoneDim::AllZones),
                lua_self: lp.format_dimension(LuaZoneDim::SelfRange),
                comp_self: cp.format_dimension(LuaZoneDim::SelfRange),
                lua_aura: lp.format_dimension(LuaZoneDim::AuraScope),
                comp_aura: cp.format_dimension(LuaZoneDim::AuraScope),
                lua_cost: lp.format_dimension(LuaZoneDim::CostZones),
                comp_cost: cp.format_dimension(LuaZoneDim::CostZones),
                lua_target: lp.format_dimension(LuaZoneDim::TargetZones),
                comp_target: cp.format_dimension(LuaZoneDim::TargetZones),
                lua_ctrl: lp.format_dimension(LuaZoneDim::TargetController),
                comp_ctrl: cp.format_dimension(LuaZoneDim::TargetController),
                lua_from: lp.format_dimension(LuaZoneDim::ResFrom),
                comp_from: cp.format_dimension(LuaZoneDim::ResFrom),
                lua_to: lp.format_dimension(LuaZoneDim::ResTo),
                comp_to: cp.format_dimension(LuaZoneDim::ResTo),
                lua_edges: lp.format_dimension(LuaZoneDim::DirectedEdges),
                comp_edges: cp.format_dimension(LuaZoneDim::DirectedEdges),
                quoted_desc: rec.desc.replace('\n', "\n  > "),
            }
        })
        .collect();

    LuaZoneSlicesTemplate {
        dim_code: dim.short_code(),
        dim_label: dim.label(),
        target_file_hint: dim.target_file_hint(),
        shown,
        total_matching: matching.len(),
        limit,
        cards,
    }
    .render()
    .expect("render lua_zone_slices.txt")
}

struct LuaWatermarkDimView {
    ident: &'static str,
    name: &'static str,
    exact_cards: usize,
    disagreed_cards: usize,
    tp: usize,
    fn_count: usize,
    fp: usize,
    recall_bps: u16,
    precision_bps: u16,
}

struct LuaWatermarkItemView {
    dim_ident: &'static str,
    item_key: &'static str,
    label: &'static str,
    tp: usize,
    fn_count: usize,
    fp: usize,
    recall_bps: u16,
    precision_bps: u16,
}

#[derive(Template)]
#[template(path = "lua_zone_watermarks.txt")]
struct LuaZoneWatermarksTemplate {
    dims: Vec<LuaWatermarkDimView>,
    items: Vec<LuaWatermarkItemView>,
}

/// Renders calibrated Rust watermark constant arrays (`LUA_ZONE_DIM_WATERMARKS` and `LUA_ZONE_ITEM_WATERMARKS`).
pub fn render_updated_lua_zone_watermarks_rust(report: &LuaZoneOracleReport) -> String {
    let dims = LUA_ZONE_DIM_WATERMARKS
        .iter()
        .enumerate()
        .map(|(idx, wm)| {
            let m = report.dim_aggregate_metrics[idx];
            let ev = wm.evaluate(
                report.exact_dim_matches[idx],
                report.total_evaluated_cards,
                m.tp,
                m.fn_count,
                m.fp,
                true,
            );
            LuaWatermarkDimView {
                ident: wm.dim.ident(),
                name: wm.name,
                exact_cards: ev.exact_cards,
                disagreed_cards: ev.disagreed_cards,
                tp: ev.tp,
                fn_count: ev.fn_count,
                fp: ev.fp,
                recall_bps: ev.recall_bps,
                precision_bps: ev.precision_bps,
            }
        })
        .collect();

    let items = LUA_ZONE_ITEM_WATERMARKS
        .iter()
        .map(|wm| {
            let m = report.item_metrics(wm.dim, wm.item_key).unwrap_or_default();
            let ev = wm.evaluate(m.tp, m.fn_count, m.fp, m.tn, true);
            LuaWatermarkItemView {
                dim_ident: wm.dim.ident(),
                item_key: wm.item_key,
                label: wm.label,
                tp: ev.tp,
                fn_count: ev.fn_count,
                fp: ev.fp,
                recall_bps: ev.recall_bps,
                precision_bps: ev.precision_bps,
            }
        })
        .collect();

    LuaZoneWatermarksTemplate { dims, items }
        .render()
        .expect("render lua_zone_watermarks.txt")
}

struct LuaHtmlDimComparisonView {
    dim_code: &'static str,
    lua_val: String,
    comp_val: String,
    badge_cls: &'static str,
    badge_lbl: &'static str,
}

struct LuaHtmlCardRowView {
    is_open: bool,
    card_id: u32,
    card_name: String,
    cohort_name: String,
    dims_csv: String,
    zones_csv: String,
    dim_zones_csv: String,
    diff_types_csv: String,
    search_blob: String,
    fn_badges: Vec<String>,
    fp_badges: Vec<String>,
    is_exact_match: bool,
    desc: String,
    fn_summary_lines: Vec<String>,
    fp_summary_lines: Vec<String>,
    dim_comparisons: Vec<LuaHtmlDimComparisonView>,
}

#[derive(Template)]
#[template(path = "lua_zone_report.html")]
struct LuaZoneHtmlDashboardTemplate {
    cohort_label: &'static str,
    total_evaluated_cards: usize,
    global_helper_count: usize,
    overall_status_cls: &'static str,
    overall_status_lbl: &'static str,
    exact_target_pct: String,
    exact_target_width_pct: String,
    exact_target_cards: usize,
    disagreed_target_cards: usize,
    wm_target_disagreed: usize,
    exact_all_zones_pct: String,
    exact_all_zones_width_pct: String,
    exact_all_zones_cards: usize,
    disagreed_all_zones_cards: usize,
    wm_all_zones_disagreed: usize,
    exact_self_range_pct: String,
    exact_self_range_width_pct: String,
    exact_self_range_cards: usize,
    disagreed_self_range_cards: usize,
    wm_self_range_disagreed: usize,
    exact_cost_pct: String,
    exact_cost_width_pct: String,
    exact_cost_cards: usize,
    disagreed_cost_cards: usize,
    wm_cost_disagreed: usize,
    exact_all_dims_pct: String,
    exact_all_dims_width_pct: String,
    exact_all_dims_cards: usize,
    dim_rows: Vec<LuaSummaryDimRowView>,
    item_rows: Vec<LuaSummaryItemRowView>,
    cards: Vec<LuaHtmlCardRowView>,
}

fn select_lua_html_inspector_cards<'a>(
    report: &'a LuaZoneOracleReport,
    args: &ReportCliArgs,
) -> Vec<&'a LuaZoneCardRecord> {
    let mut selected: Vec<&LuaZoneCardRecord> = if let Some(dim) = args.lua_dim_filter {
        report.filter_disagreements_by_dim(dim)
    } else {
        let mut diffs: Vec<&LuaZoneCardRecord> = report
            .card_records
            .iter()
            .filter(|r| !r.is_exact_match_all_dims())
            .collect();
        diffs.sort_by_key(|r| {
            let p = if !r.matches_dim(LuaZoneDim::TargetZones) {
                0u8
            } else if !r.matches_dim(LuaZoneDim::TargetController) {
                1u8
            } else if !r.matches_dim(LuaZoneDim::SelfRange) {
                2u8
            } else if !r.matches_dim(LuaZoneDim::CostZones) {
                3u8
            } else {
                4u8
            };
            (p, r.card_id)
        });
        diffs
    };

    let sample_exact_cap = 20usize;
    let mut added_exact = 0usize;
    for rec in &report.card_records {
        if added_exact >= sample_exact_cap || selected.len() >= args.max_cards {
            break;
        }
        if rec.is_exact_match_all_dims() && !rec.lua_profile.all_zones.is_empty() {
            selected.push(rec);
            added_exact += 1;
        }
    }
    selected.truncate(args.max_cards);
    selected
}

fn build_lua_html_card_row(rec: &LuaZoneCardRecord, is_open: bool) -> LuaHtmlCardRowView {
    let lp = &rec.lua_profile;
    let cp = &rec.compiler_profile;
    let mut dims_vec = Vec::new();
    let mut zones_vec: Vec<String> = Vec::new();
    let mut dim_zones_vec: Vec<String> = Vec::new();
    let mut has_fn = false;
    let mut has_fp = false;
    let mut fn_badges = Vec::new();
    let mut fp_badges = Vec::new();
    let mut fn_summary_lines = Vec::new();
    let mut fp_summary_lines = Vec::new();
    let mut dim_comparisons = Vec::with_capacity(9);

    for &dim in &LuaZoneDim::ALL {
        let code = dim.short_code();
        let (fn_items, fp_items) = CardZoneProfile::diff_dimension(lp, cp, dim);
        let is_match = fn_items.is_empty() && fp_items.is_empty();
        if !is_match {
            dims_vec.push(code);
        }
        if !fn_items.is_empty() {
            has_fn = true;
            if fn_badges.len() < 4 {
                fn_badges.push(format!("FN {code}: {}", fn_items.join(",")));
            }
            fn_summary_lines.push(format!(
                "{}: missing [{}]",
                dim.label(),
                fn_items.join(", ")
            ));
        }
        if !fp_items.is_empty() {
            has_fp = true;
            if fp_badges.len() < 4 {
                fp_badges.push(format!("FP {code}: {}", fp_items.join(",")));
            }
            fp_summary_lines.push(format!("{}: extra [{}]", dim.label(), fp_items.join(", ")));
        }
        for item in fn_items.iter().chain(fp_items.iter()) {
            if !zones_vec.contains(item) {
                zones_vec.push(item.clone());
            }
            let dz = format!("{code}:{item}");
            if !dim_zones_vec.contains(&dz) {
                dim_zones_vec.push(dz);
            }
        }
        dim_comparisons.push(LuaHtmlDimComparisonView {
            dim_code: code,
            lua_val: lp.format_dimension(dim),
            comp_val: cp.format_dimension(dim),
            badge_cls: if is_match { "badge-ok" } else { "badge-warn" },
            badge_lbl: if is_match { "MATCH" } else { "DIFF" },
        });
    }

    let mut diff_types = Vec::new();
    if has_fn {
        diff_types.push("has-fn");
    }
    if has_fp {
        diff_types.push("has-fp");
    }
    if !has_fn && !has_fp {
        diff_types.push("exact");
    }

    LuaHtmlCardRowView {
        is_open,
        card_id: rec.card_id,
        card_name: rec.card_name.clone(),
        cohort_name: format!("{:?}", rec.cohort),
        dims_csv: dims_vec.join(","),
        zones_csv: zones_vec.join(","),
        dim_zones_csv: dim_zones_vec.join(","),
        diff_types_csv: diff_types.join(","),
        search_blob: format!(
            "c{} {} {} {}",
            rec.card_id, rec.card_id, rec.card_name, rec.desc
        )
        .to_ascii_lowercase(),
        fn_badges,
        fp_badges,
        is_exact_match: !has_fn && !has_fp,
        desc: rec.desc.clone(),
        fn_summary_lines,
        fp_summary_lines,
        dim_comparisons,
    }
}

/// Renders the self-contained interactive HTML compliance dashboard for the Lua 5.4 AST 9-dimension Zone & Controller Oracle.
pub fn render_lua_zone_html_dashboard(
    report: &LuaZoneOracleReport,
    args: &ReportCliArgs,
) -> String {
    let is_modern_cohort = report.options.cohort_filter == CohortFilter::Modern;
    let (dim_rows, item_rows, _) = build_lua_dim_and_item_rows(report, is_modern_cohort);
    let any_regression = dim_rows.iter().any(|r| r.status == "REGRESSION")
        || item_rows.iter().any(|r| r.status == "REGRESSION");
    let (overall_status_cls, overall_status_lbl) = if any_regression {
        ("badge-err", "RATCHET REGRESSION")
    } else if is_modern_cohort {
        ("badge-ok", "RATCHETS PASSING")
    } else {
        ("badge-info", "CUSTOM COHORT")
    };

    let target_pct = report.dim_exact_pct(LuaZoneDim::TargetZones);
    let all_zones_pct = report.dim_exact_pct(LuaZoneDim::AllZones);
    let self_range_pct = report.dim_exact_pct(LuaZoneDim::SelfRange);
    let cost_pct = report.dim_exact_pct(LuaZoneDim::CostZones);
    let all_dims_pct = report.exact_all_dims_pct();

    let cards: Vec<LuaHtmlCardRowView> = select_lua_html_inspector_cards(report, args)
        .into_iter()
        .enumerate()
        .map(|(idx, rec)| build_lua_html_card_row(rec, idx < 3 && !rec.is_exact_match_all_dims()))
        .collect();

    LuaZoneHtmlDashboardTemplate {
        cohort_label: report.options.cohort_filter.label(),
        total_evaluated_cards: report.total_evaluated_cards,
        global_helper_count: report.global_helper_count,
        overall_status_cls,
        overall_status_lbl,
        exact_target_pct: format!("{target_pct:.2}"),
        exact_target_width_pct: format!("{:.2}", target_pct.clamp(0.0, 100.0)),
        exact_target_cards: report.exact_dim_matches[LuaZoneDim::TargetZones as usize],
        disagreed_target_cards: report.dim_disagreed_cards(LuaZoneDim::TargetZones),
        wm_target_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::TargetZones as usize]
            .max_disagreed_cards,
        exact_all_zones_pct: format!("{all_zones_pct:.2}"),
        exact_all_zones_width_pct: format!("{:.2}", all_zones_pct.clamp(0.0, 100.0)),
        exact_all_zones_cards: report.exact_dim_matches[LuaZoneDim::AllZones as usize],
        disagreed_all_zones_cards: report.dim_disagreed_cards(LuaZoneDim::AllZones),
        wm_all_zones_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::AllZones as usize]
            .max_disagreed_cards,
        exact_self_range_pct: format!("{self_range_pct:.2}"),
        exact_self_range_width_pct: format!("{:.2}", self_range_pct.clamp(0.0, 100.0)),
        exact_self_range_cards: report.exact_dim_matches[LuaZoneDim::SelfRange as usize],
        disagreed_self_range_cards: report.dim_disagreed_cards(LuaZoneDim::SelfRange),
        wm_self_range_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::SelfRange as usize]
            .max_disagreed_cards,
        exact_cost_pct: format!("{cost_pct:.2}"),
        exact_cost_width_pct: format!("{:.2}", cost_pct.clamp(0.0, 100.0)),
        exact_cost_cards: report.exact_dim_matches[LuaZoneDim::CostZones as usize],
        disagreed_cost_cards: report.dim_disagreed_cards(LuaZoneDim::CostZones),
        wm_cost_disagreed: LUA_ZONE_DIM_WATERMARKS[LuaZoneDim::CostZones as usize]
            .max_disagreed_cards,
        exact_all_dims_pct: format!("{all_dims_pct:.2}"),
        exact_all_dims_width_pct: format!("{:.2}", all_dims_pct.clamp(0.0, 100.0)),
        exact_all_dims_cards: report.exact_all_dims_cards,
        dim_rows,
        item_rows,
        cards,
    }
    .render()
    .expect("render lua_zone_report.html")
}

/// Writes the rendered Lua 5.4 AST 9-dimension Zone & Controller HTML compliance dashboard to `path`.
pub fn write_lua_zone_html_dashboard(
    report: &LuaZoneOracleReport,
    args: &ReportCliArgs,
    path: &Path,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let html = render_lua_zone_html_dashboard(report, args);
    fs::write(path, html)
}
