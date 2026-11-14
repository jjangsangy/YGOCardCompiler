use crate::cdb::CdbOracleEntry;
pub use crate::lua_oracle::{
    default_lua_scripts_dir, evaluate_lua_zone_oracle_report, LuaZoneDim, LuaZoneOracleReport,
};
use crate::masks::{
    attribute_diagnostic_pass, extract_card_oracle_masks, is_category_lexically_feasible,
    CardOracleMasks, RELATED_CATEGORY_BITS,
};
use crate::render::format_pass_diagnostic_cluster;
use crate::watermarks::{
    is_cdb_quirk_allowlisted, parse_bit_query, CategoryWatermark, CohortFilter, DiagnosticPass,
    GapFilter, GapKind, COARSE_FAMILY_WATERMARKS, CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
    CROSS_PASS_COST_TO_CALLOUT_WATERMARK, CROSS_PASS_STEP_TO_GIST_WATERMARK, FINE_BIT_WATERMARKS,
    PASS_ACTIONABLE_FN_WATERMARKS, STRUCTURAL_EXTRA_DECK_WATERMARK, STRUCTURAL_PENDULUM_WATERMARK,
    STRUCTURAL_PROMPT_WATERMARK, STRUCTURAL_SPSUMMON_WATERMARK,
};
use clap::Parser;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use ygo_psct_core::compile_card;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::gist::{extract_card_gist, CardGist, RulingCallout, TacticalRoleTag};
use ygo_psct_core::types::{
    AffectedItemClass, Block, CardData, CardDocument, CardType, ClausePolarity, EngineCategory,
    NegateScope, OptScope, PsctCohort, ResolutionSubClause, RestrictionKind, SummonMechanic,
    TargetController,
};
use ygo_psct_core::visualizer::{
    ActionKind, DuelZone, MoveReason, StepTiming, SubActionDetail, VisualStep,
};

/// Detail for a single missing CDB category bit that is lexically corroborated by the card's PSCT text.
#[derive(Debug, Clone)]
pub struct ActionableFnDetail {
    pub bit_index: usize,
    pub bit: EngineCategory,
    pub sys_id: u16,
    pub bit_name: &'static str,
    pub pass: DiagnosticPass,
}

/// Detail for a cross-pass internal consistency gap (`Clause -> Gist`, `Cost -> Callout`, or `Step -> Gist`).
#[derive(Debug, Clone)]
pub struct CrossPassGapDetail {
    pub kind: GapKind,
    pub source_summary: String,
    pub missing_expectation: String,
}

/// Detail for a structural or CDB prompt invariant gap.
#[derive(Debug, Clone)]
pub struct StructuralGapDetail {
    pub kind: GapKind,
    pub detail: String,
}

/// Complete compliance evaluation record for an individual card in the target cohort.
#[derive(Debug, Clone)]
pub struct CardComplianceRecord {
    pub card_id: u32,
    pub card_name: String,
    pub desc: String,
    pub cohort: PsctCohort,
    pub card_type: CardType,
    pub cdb_category: EngineCategory,
    pub masks: CardOracleMasks,
    pub matched_tp_mask: EngineCategory,
    pub actionable_fn_mask: EngineCategory,
    pub uncorroborated_mask: EngineCategory,
    pub allowlisted_quirk_mask: EngineCategory,
    pub actionable_fns: Vec<ActionableFnDetail>,
    pub cross_pass_gaps: Vec<CrossPassGapDetail>,
    pub structural_gaps: Vec<StructuralGapDetail>,
    pub pass2_clause_summary: Vec<String>,
    pub pass3b_step_summary: Vec<String>,
    pub pass4_roles: Vec<String>,
    pub pass4_callouts: Vec<String>,
}

impl CardComplianceRecord {
    pub fn has_any_issue(&self, include_uncorroborated: bool) -> bool {
        !self.actionable_fns.is_empty()
            || !self.cross_pass_gaps.is_empty()
            || !self.structural_gaps.is_empty()
            || (include_uncorroborated && !self.uncorroborated_mask.is_empty())
    }

    pub fn is_fully_compliant(&self) -> bool {
        self.actionable_fns.is_empty()
            && self.cross_pass_gaps.is_empty()
            && self.structural_gaps.is_empty()
    }

    pub fn cluster_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        for f in &self.actionable_fns {
            out.push(format!("fn-{}-{}", f.pass.short_code(), f.sys_id));
        }
        for cp in &self.cross_pass_gaps {
            out.push(cross_pass_cluster_id(cp.kind, &cp.source_summary));
        }
        for sg in &self.structural_gaps {
            out.push(format!("sg-{}", sg.kind.short_code()));
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

pub fn cross_pass_cluster_id(kind: GapKind, source_summary: &str) -> String {
    let mut slug = String::with_capacity(source_summary.len());
    let mut prev_dash = false;
    for ch in source_summary.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    format!("cp-{}-{slug}", kind.short_code())
}

/// Options controlling which cohort is evaluated during an `evaluate_corpus_oracle_report` run.
#[derive(Debug, Clone, Copy)]
pub struct ReportEvalOptions {
    pub cohort_filter: CohortFilter,
    pub include_uncorroborated: bool,
}

impl Default for ReportEvalOptions {
    fn default() -> Self {
        Self {
            cohort_filter: CohortFilter::Modern,
            include_uncorroborated: false,
        }
    }
}

/// Declarative CLI configuration parsed via `clap::Parser`.
#[derive(Parser, Debug, Clone)]
#[command(
    name = "oracle-report",
    about = "YGOCardCompiler 32-Bit CDB EngineCategory & Cross-Pass Compliance Reporter"
)]
pub struct ReportCliArgs {
    /// Print concise (~35-45 line) Markdown executive summary (default if no other mode is set)
    #[arg(long)]
    pub summary: bool,

    /// Group Actionable FNs and Cross-Pass/Structural gaps into high-leverage pattern clusters
    #[arg(long)]
    pub cluster: bool,

    /// Include all 32 EngineCategory bits in the summary table
    #[arg(long)]
    pub all_bits: bool,

    /// Filter Actionable FNs to a specific compiler pass (1 | 2 | 3a | 3b | 4)
    #[arg(long = "pass", value_enum)]
    pub pass_filter: Option<DiagnosticPass>,

    /// Filter by EngineCategory bit name, constant, or !system 1100..1131 ID
    #[arg(long = "bit", value_parser = parse_bit_query)]
    pub bit_filter: Option<EngineCategory>,

    /// Inspect Cross-Pass or Structural gap cards (clause | cost | step | extra-deck | pendulum | spsummon | prompt | all)
    #[arg(long = "gap", value_enum)]
    pub gap_filter: Option<GapFilter>,

    /// Target PSCT cohort (modern | early | legacy | all)
    #[arg(long = "cohort", value_enum, default_value_t = CohortFilter::Modern)]
    pub cohort_filter: CohortFilter,

    /// Include uncorroborated CDB noise tags in card slices and HTML output
    #[arg(long)]
    pub include_uncorroborated: bool,

    /// Max detailed card work-slices printed to stdout
    #[arg(long, default_value_t = 10)]
    pub limit: usize,

    /// Max card rows embedded in the HTML Card Diff Inspector
    #[arg(long, default_value_t = 400)]
    pub max_cards: usize,

    /// Print calibrated Rust watermark constants for crates/oracle-report/src/watermarks.rs
    #[arg(long)]
    pub print_updated_watermarks: bool,

    /// Write a self-contained interactive HTML report to the given path
    #[arg(long = "html")]
    pub html_path: Option<PathBuf>,

    /// Run the 9-dimension full_moon Lua AST vs. ygo-psct-core Zone & Controller Oracle
    #[arg(long)]
    pub lua_zone: bool,

    /// Slice Lua AST vs. Compiler zone disagreements by dimension (all | self | aura | cost | target | ctrl | from | to | edges)
    #[arg(long = "lua-dim", value_enum)]
    pub lua_dim_filter: Option<LuaZoneDim>,

    /// Path to the cloned ProjectIgnis/CardScripts directory (defaults to data/card-scripts)
    #[arg(long = "lua-dir")]
    pub lua_scripts_dir: Option<PathBuf>,
}

impl Default for ReportCliArgs {
    fn default() -> Self {
        Self {
            summary: true,
            cluster: false,
            all_bits: false,
            pass_filter: None,
            bit_filter: None,
            gap_filter: None,
            cohort_filter: CohortFilter::Modern,
            include_uncorroborated: false,
            limit: 10,
            max_cards: 400,
            print_updated_watermarks: false,
            html_path: None,
            lua_zone: false,
            lua_dim_filter: None,
            lua_scripts_dir: None,
        }
    }
}

impl ReportCliArgs {
    pub fn parse_from_args<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        <Self as Parser>::try_parse_from(args)
    }

    pub fn is_lua_zone_mode(&self) -> bool {
        self.lua_zone || self.lua_dim_filter.is_some()
    }

    pub fn resolved_lua_scripts_dir(&self) -> PathBuf {
        self.lua_scripts_dir
            .clone()
            .unwrap_or_else(default_lua_scripts_dir)
    }

    pub fn has_explicit_slice_query(&self) -> bool {
        self.pass_filter.is_some() || self.bit_filter.is_some() || self.gap_filter.is_some()
    }

    pub fn has_slice_filters(&self) -> bool {
        self.has_explicit_slice_query()
            || (self.include_uncorroborated
                && !self.summary
                && !self.cluster
                && self.html_path.is_none())
    }

    pub fn eval_options(&self) -> ReportEvalOptions {
        ReportEvalOptions {
            cohort_filter: self.cohort_filter,
            include_uncorroborated: self.include_uncorroborated,
        }
    }
}

/// Pass-attributed Actionable FN counts and representative sample cards used in ratchet diagnostics.
#[derive(Debug, Clone, Default)]
pub struct PassDiagnostics {
    pub counts: [usize; 5],
    pub examples: [Vec<(u32, String, &'static str)>; 5],
}

/// High-leverage pattern cluster grouping cards with identical missing mappings or gaps.
#[derive(Debug, Clone)]
pub struct PatternCluster {
    pub cluster_id: String,
    pub title: String,
    pub kind_label: &'static str,
    pub pass: Option<DiagnosticPass>,
    pub category: Option<EngineCategory>,
    pub gap_kind: Option<GapKind>,
    pub card_count: usize,
    pub pattern_signature: String,
    pub target_file_hint: &'static str,
    pub sample_cards: Vec<(u32, String)>,
    pub cli_command_hint: String,
}

/// Aggregated pattern clusters across Actionable FNs, Cross-Pass sync gaps, and Structural checks.
#[derive(Debug, Clone, Default)]
pub struct ClusterReport {
    pub actionable_fn_clusters: Vec<PatternCluster>,
    pub cross_pass_clusters: Vec<PatternCluster>,
    pub structural_clusters: Vec<PatternCluster>,
}

/// Full corpus compliance evaluation result.
#[derive(Debug, Clone)]
pub struct OracleComplianceReport {
    pub options: ReportEvalOptions,
    pub total_corpus_cards: usize,
    pub persisted_cohort_count: usize,
    pub cohort_counts: [usize; 3],
    pub cohort_evaluated_cards: usize,
    pub cohort_cards_with_cdb_tags: usize,
    pub cohort_cards_zero_actionable_fn: usize,
    pub cohort_total_cards_zero_actionable_fn: usize,
    pub action_kinds_mask: u32,
    pub move_reasons_mask: u32,
    pub sub_details_mask: u64,
    pub role_tags_mask: u64,
    pub callouts_mask: u32,
    pub windows_mask: u16,
    pub cross_pass_checked: usize,
    pub cross_pass_zero_gap_cards: usize,
    pub cross_pass_clause_to_gist_gaps: usize,
    pub cross_pass_cost_to_callout_gaps: usize,
    pub cross_pass_step_to_gist_gaps: usize,
    pub structural_extra_deck_checked: usize,
    pub structural_extra_deck_gaps: usize,
    pub structural_pendulum_checked: usize,
    pub structural_pendulum_gaps: usize,
    pub structural_spsummon_checked: usize,
    pub structural_spsummon_gaps: usize,
    pub structural_prompt_checked: usize,
    pub structural_prompt_gaps: usize,
    pub tp_bits: [usize; 32],
    pub actionable_fn_bits: [usize; 32],
    pub uncorroborated_cdb_bits: [usize; 32],
    pub tp_families: [usize; 4],
    pub actionable_fn_families: [usize; 4],
    pub pass_diagnostics: PassDiagnostics,
    pub card_records: Vec<CardComplianceRecord>,
}

impl OracleComplianceReport {
    pub fn total_tp_bits(&self) -> usize {
        self.tp_bits.iter().sum()
    }

    pub fn total_actionable_fn_bits(&self) -> usize {
        self.actionable_fn_bits.iter().sum()
    }

    pub fn total_uncorroborated_cdb_bits(&self) -> usize {
        self.uncorroborated_cdb_bits.iter().sum()
    }

    pub fn total_feasible_bits(&self) -> usize {
        self.total_tp_bits() + self.total_actionable_fn_bits()
    }

    pub fn overall_feasible_compliance_bps(&self) -> u32 {
        let denom = self.total_feasible_bits();
        if denom == 0 {
            10_000
        } else {
            ((self.total_tp_bits() as u64 * 10_000) / denom as u64) as u32
        }
    }

    pub fn overall_feasible_compliance_pct(&self) -> f64 {
        let denom = self.total_feasible_bits();
        if denom == 0 {
            100.0
        } else {
            (self.total_tp_bits() as f64 * 100.0) / denom as f64
        }
    }

    pub fn raw_cdb_recall_pct(&self) -> f64 {
        let denom = self.total_tp_bits()
            + self.total_actionable_fn_bits()
            + self.total_uncorroborated_cdb_bits();
        if denom == 0 {
            100.0
        } else {
            (self.total_tp_bits() as f64 * 100.0) / denom as f64
        }
    }

    pub fn full_card_compliance_pct(&self) -> f64 {
        if self.cohort_cards_with_cdb_tags == 0 {
            100.0
        } else {
            (self.cohort_cards_zero_actionable_fn as f64 * 100.0)
                / self.cohort_cards_with_cdb_tags as f64
        }
    }

    pub fn cross_pass_sync_rate_pct(&self) -> f64 {
        if self.cross_pass_checked == 0 {
            100.0
        } else {
            (self.cross_pass_zero_gap_cards as f64 * 100.0) / self.cross_pass_checked as f64
        }
    }

    pub fn structural_total_checked(&self) -> usize {
        self.structural_extra_deck_checked
            + self.structural_pendulum_checked
            + self.structural_spsummon_checked
            + self.structural_prompt_checked
    }

    pub fn structural_total_gaps(&self) -> usize {
        self.structural_extra_deck_gaps
            + self.structural_pendulum_gaps
            + self.structural_spsummon_gaps
            + self.structural_prompt_gaps
    }

    pub fn structural_conformance_pct(&self) -> f64 {
        let checked = self.structural_total_checked();
        if checked == 0 {
            100.0
        } else {
            (checked.saturating_sub(self.structural_total_gaps()) as f64 * 100.0) / checked as f64
        }
    }

    /// Enforces all Cohort, Variant-Coverage, Coarse-Family, 32 Fine-Bit, Pass-Attributed FN, Cross-Pass, and Structural watermarks.
    pub fn assert_all_watermarks(&self) {
        assert_eq!(
            self.options.cohort_filter,
            CohortFilter::Modern,
            "Oracle watermarks are calibrated against CohortFilter::Modern"
        );
        assert!(
            self.total_corpus_cards >= 14_139,
            "Expected >= 14,139 total corpus cards, got {}",
            self.total_corpus_cards
        );
        assert_eq!(
            self.persisted_cohort_count, self.total_corpus_cards,
            "100% of cards in cards-index.bin must have persisted PsctCohort metadata"
        );
        assert!(
            self.cohort_counts[PsctCohort::ModernPsct as usize] >= 10_703,
            "ModernPsct cohort count regression: actual {} < watermark 10_703",
            self.cohort_counts[PsctCohort::ModernPsct as usize]
        );
        assert!(
            self.cohort_counts[PsctCohort::EarlyPsct as usize] >= 1_598,
            "EarlyPsct cohort count regression: actual {} < watermark 1_598",
            self.cohort_counts[PsctCohort::EarlyPsct as usize]
        );
        assert!(
            self.cohort_counts[PsctCohort::LegacyPrePsct as usize] >= 1_838,
            "LegacyPrePsct cohort count regression: actual {} < watermark 1_838",
            self.cohort_counts[PsctCohort::LegacyPrePsct as usize]
        );
        assert_eq!(
            self.cohort_evaluated_cards,
            self.cohort_counts[PsctCohort::ModernPsct as usize],
            "cohort_evaluated_cards must equal ModernPsct cohort count"
        );
        assert_eq!(
            self.action_kinds_mask.count_ones(),
            16,
            "Expected all 16 ActionKind variants across corpus, got {}",
            self.action_kinds_mask.count_ones()
        );
        assert_eq!(
            self.move_reasons_mask.count_ones(),
            15,
            "Expected all 15 MoveReason variants across corpus, got {}",
            self.move_reasons_mask.count_ones()
        );
        assert!(
            self.sub_details_mask.count_ones() >= 48,
            "Expected >= 48 SubActionDetail variants across corpus, got {}",
            self.sub_details_mask.count_ones()
        );
        assert_eq!(
            self.role_tags_mask.count_ones(),
            49,
            "Expected all 49 TacticalRoleTag variants across corpus, got {}",
            self.role_tags_mask.count_ones()
        );
        assert_eq!(
            self.callouts_mask.count_ones(),
            15,
            "Expected all 15 RulingCallout variants across corpus, got {}",
            self.callouts_mask.count_ones()
        );
        assert_eq!(
            self.windows_mask.count_ones(),
            8,
            "Expected all 8 RecipeWindow variants across corpus, got {}",
            self.windows_mask.count_ones()
        );

        assert_gap_watermark(
            "Cross-Pass Clause -> Gist RoleTag/Callout",
            self.cross_pass_clause_to_gist_gaps,
            CROSS_PASS_CLAUSE_TO_GIST_WATERMARK,
        );
        assert_gap_watermark(
            "Cross-Pass Cost/Condition -> RulingCallout",
            self.cross_pass_cost_to_callout_gaps,
            CROSS_PASS_COST_TO_CALLOUT_WATERMARK,
        );
        assert_gap_watermark(
            "Cross-Pass Resolution VisualStep -> Gist RoleTag",
            self.cross_pass_step_to_gist_gaps,
            CROSS_PASS_STEP_TO_GIST_WATERMARK,
        );
        assert_gap_watermark(
            "CDB Extra Deck Type -> MaterialLine/SummonProc Block",
            self.structural_extra_deck_gaps,
            STRUCTURAL_EXTRA_DECK_WATERMARK,
        );
        assert_gap_watermark(
            "CDB Pendulum Type -> Pendulum/Monster Blocks",
            self.structural_pendulum_gaps,
            STRUCTURAL_PENDULUM_WATERMARK,
        );
        assert_gap_watermark(
            "CDB SPSUMMON Type -> SummonCondition/InherentSummon Block",
            self.structural_spsummon_gaps,
            STRUCTURAL_SPSUMMON_WATERMARK,
        );
        assert_gap_watermark(
            "CDB texts.str1..16 Prompt -> Activated Effect / ModalBullet / SummonProc",
            self.structural_prompt_gaps,
            STRUCTURAL_PROMPT_WATERMARK,
        );

        for (fam_idx, wm) in COARSE_FAMILY_WATERMARKS.iter().enumerate() {
            assert_eq!(wm.category, EngineCategory::COARSE_FAMILIES[fam_idx].0);
            assert_category_watermark(
                wm,
                self.tp_families[fam_idx],
                self.actionable_fn_families[fam_idx],
                &self.pass_diagnostics,
            );
        }
        for (bit_idx, wm) in FINE_BIT_WATERMARKS.iter().enumerate() {
            assert_eq!(wm.category, EngineCategory::ALL_BITS[bit_idx].0);
            assert_category_watermark(
                wm,
                self.tp_bits[bit_idx],
                self.actionable_fn_bits[bit_idx],
                &self.pass_diagnostics,
            );
        }
        for &(pass, max_fn) in &PASS_ACTIONABLE_FN_WATERMARKS {
            let actual_fn = self.pass_diagnostics.counts[pass as usize];
            if actual_fn > max_fn {
                let cluster = format_pass_diagnostic_cluster(&self.pass_diagnostics);
                panic!(
                    "Pass-attributed Actionable FN regression in {}: actual {actual_fn} > max watermark {max_fn}{cluster}",
                    pass.label()
                );
            }
            if actual_fn < max_fn {
                println!(
                    "[RATCHET TIGHTEN HINT] {} Actionable FNs improved: actual={actual_fn} < watermark={max_fn}",
                    pass.label()
                );
            }
        }
    }

    /// Filters card compliance records according to the surgical slice flags in `args`.
    pub fn filter_cards(&self, args: &ReportCliArgs) -> Vec<&CardComplianceRecord> {
        self.card_records
            .iter()
            .filter(|rec| matches_card_slice_filter(rec, args))
            .collect()
    }

    /// Groups Actionable FNs, Cross-Pass gaps, and Structural gaps into high-leverage pattern clusters.
    pub fn build_clusters(&self) -> ClusterReport {
        build_pattern_clusters(self)
    }
}

/// Asserts that a single `CategoryWatermark` is satisfied, panicking with a pass-attributed cluster on regression.
pub fn assert_category_watermark(
    wm: &CategoryWatermark,
    tp: usize,
    actionable_fn: usize,
    diagnostics: &PassDiagnostics,
) {
    let ev = wm.evaluate(tp, actionable_fn, 0, true);

    if ev.is_regression {
        let cluster = format_pass_diagnostic_cluster(diagnostics);
        panic!(
            "Oracle ratchet regression on '{}':\n  actual:    TP={tp}, ActionableFN={actionable_fn}, FeasibleRecall={} bps ({:.2}%)\n  watermark: min_tp={}, max_actionable_fn={}, min_recall_bps={} bps ({:.2}%){cluster}",
            wm.name,
            ev.recall_bps,
            ev.recall_bps as f64 / 100.0,
            wm.min_tp,
            wm.max_actionable_fn,
            wm.min_recall_bps,
            wm.min_recall_bps as f64 / 100.0,
        );
    }

    if ev.is_tightenable {
        println!(
            "[RATCHET TIGHTEN HINT] '{}': actual (min_tp: {tp}, max_actionable_fn: {actionable_fn}, min_recall_bps: {}) improved past watermark ({}, {}, {})",
            wm.name, ev.recall_bps, wm.min_tp, wm.max_actionable_fn, wm.min_recall_bps
        );
    }
}

/// Asserts that a cross-pass or structural gap count does not exceed `max_gaps`.
pub fn assert_gap_watermark(name: &str, actual_gaps: usize, max_gaps: usize) {
    assert!(
        actual_gaps <= max_gaps,
        "Cross-pass / Structural ratchet regression on '{name}': actual_gaps={actual_gaps} > watermark={max_gaps}"
    );
    if actual_gaps < max_gaps {
        println!(
            "[RATCHET TIGHTEN HINT] '{name}': actual_gaps={actual_gaps} improved past watermark={max_gaps}"
        );
    }
}

fn matches_card_slice_filter(rec: &CardComplianceRecord, args: &ReportCliArgs) -> bool {
    if let Some(pass) = args.pass_filter {
        let pass_match = rec
            .actionable_fns
            .iter()
            .any(|f| f.pass == pass && args.bit_filter.is_none_or(|b| b.contains(f.bit)));
        if !pass_match {
            return false;
        }
    }
    if let Some(bit_mask) = args.bit_filter {
        let has_fn = !(rec.actionable_fn_mask & bit_mask).is_empty();
        let has_uncorrob =
            args.include_uncorroborated && !(rec.uncorroborated_mask & bit_mask).is_empty();
        if !has_fn && !has_uncorrob {
            return false;
        }
    }
    if let Some(gap_filter) = args.gap_filter {
        let has_cp = rec
            .cross_pass_gaps
            .iter()
            .any(|g| gap_filter.matches(g.kind));
        let has_sg = rec
            .structural_gaps
            .iter()
            .any(|g| gap_filter.matches(g.kind));
        if !has_cp && !has_sg {
            return false;
        }
    }
    if args.pass_filter.is_none() && args.bit_filter.is_none() && args.gap_filter.is_none() {
        return rec.has_any_issue(args.include_uncorroborated);
    }
    true
}

fn summarize_doc_clauses(doc: &CardDocument) -> Vec<String> {
    let mut summary = Vec::new();
    for block in doc.all_blocks() {
        match block {
            Block::MaterialLine { span, .. } => {
                let text: String = span.slice(&doc.raw_text).trim().chars().take(60).collect();
                summary.push(format!("[MaterialLine] \"{text}\""));
            }
            Block::SummonCondition {
                span,
                has_inherent_summon_proc,
                ..
            } => {
                let text: String = span.slice(&doc.raw_text).trim().chars().take(60).collect();
                summary.push(format!(
                    "[SummonCondition(proc={has_inherent_summon_proc})] \"{text}\""
                ));
            }
            Block::InherentSummon { span, .. } => {
                let text: String = span.slice(&doc.raw_text).trim().chars().take(60).collect();
                summary.push(format!("[InherentSummon] \"{text}\""));
            }
            Block::NumberedEffect { index, .. } => {
                for sent in block.all_sentences() {
                    let cond_lbl = sent
                        .condition
                        .as_ref()
                        .map(|c| {
                            let s: String = c
                                .span
                                .slice(&doc.raw_text)
                                .trim()
                                .chars()
                                .take(36)
                                .collect();
                            format!("Cond(\"{s}\")")
                        })
                        .unwrap_or_else(|| "NoCond".to_string());
                    let cost_lbl = sent
                        .cost_or_target
                        .as_ref()
                        .map(|c| {
                            let s: String = c
                                .span
                                .slice(&doc.raw_text)
                                .trim()
                                .chars()
                                .take(36)
                                .collect();
                            format!("Cost(\"{s}\", targets={})", c.targets)
                        })
                        .unwrap_or_else(|| "NoCost".to_string());
                    let subs: Vec<String> = sent
                        .resolution
                        .sub_clauses
                        .iter()
                        .map(|sc| {
                            let s: String = sc
                                .span
                                .slice(&doc.raw_text)
                                .trim()
                                .chars()
                                .take(40)
                                .collect();
                            format!("{:?}(\"{s}\")", sc.polarity)
                        })
                        .collect();
                    summary.push(format!(
                        "[Effect #{index}] {cond_lbl} : {cost_lbl} ; {}",
                        subs.join(" + ")
                    ));
                }
            }
            Block::RestrictionBlock { kind, span, .. } => {
                let text: String = span.slice(&doc.raw_text).trim().chars().take(50).collect();
                summary.push(format!("[Restriction({kind:?})] \"{text}\""));
            }
            _ => {}
        }
    }
    summary
}

fn summarize_visual_steps(steps: &[&VisualStep]) -> Vec<String> {
    steps
        .iter()
        .map(|st| {
            format!(
                "[{:?}] {:?} (from={:?} -> to={:?}, reason={:?}, detail={:?})",
                st.timing, st.action, st.from_zones, st.to_zone, st.move_reason, st.sub_detail
            )
        })
        .collect()
}

type SubClauseRoleCheck = fn(&ResolutionSubClause) -> bool;

const SUB_CLAUSE_TO_ROLE_CHECKS: &[(SubClauseRoleCheck, TacticalRoleTag, &str)] = &[
    (
        |sc| sc.is_unaffected,
        TacticalRoleTag::Unaffected,
        "SubClause.is_unaffected",
    ),
    (
        |sc| sc.is_target_immune,
        TacticalRoleTag::TargetImmune,
        "SubClause.is_target_immune",
    ),
    (
        |sc| sc.is_battle_indestructible || sc.is_attack_target_immune,
        TacticalRoleTag::BattleProtection,
        "SubClause.is_battle_indestructible",
    ),
    (
        |sc| sc.is_damage_prevention,
        TacticalRoleTag::DamagePrevention,
        "SubClause.is_damage_prevention",
    ),
    (
        |sc| sc.is_hand_rip,
        TacticalRoleTag::HandRip,
        "SubClause.is_hand_rip",
    ),
    (
        |sc| sc.is_deck_search,
        TacticalRoleTag::DeckSearch,
        "SubClause.is_deck_search",
    ),
    (
        |sc| sc.is_grave_banish_recovery,
        TacticalRoleTag::GraveBanishRecovery,
        "SubClause.is_grave_banish_recovery",
    ),
    (
        |sc| sc.is_direct_st_set,
        TacticalRoleTag::DirectSpellTrapSet,
        "SubClause.is_direct_st_set",
    ),
    (
        |sc| sc.is_piercing,
        TacticalRoleTag::PiercingDamage,
        "SubClause.is_piercing",
    ),
    (
        |sc| sc.is_direct_attack || sc.is_multi_attack,
        TacticalRoleTag::MultiOrDirectAttack,
        "SubClause.is_direct_or_multi_attack",
    ),
    (
        |sc| sc.is_extra_normal_summon,
        TacticalRoleTag::ExtraNormalSummon,
        "SubClause.is_extra_normal_summon",
    ),
    (
        |sc| sc.is_material_extension,
        TacticalRoleTag::MaterialExtension,
        "SubClause.is_material_extension",
    ),
    (
        |sc| sc.is_unrespondable,
        TacticalRoleTag::Unrespondable,
        "SubClause.is_unrespondable",
    ),
    (
        |sc| sc.is_self_lock,
        TacticalRoleTag::SelfLock,
        "SubClause.is_self_lock",
    ),
    (
        |sc| sc.is_floodgate,
        TacticalRoleTag::Floodgate,
        "SubClause.is_floodgate",
    ),
    (
        |sc| sc.is_tribute_removal,
        TacticalRoleTag::TributeRemoval,
        "SubClause.is_tribute_removal",
    ),
];

fn push_gap_unique(
    gaps: &mut Vec<CrossPassGapDetail>,
    kind: GapKind,
    source_summary: impl Into<String>,
    missing_expectation: impl Into<String>,
) {
    let src = source_summary.into();
    let exp = missing_expectation.into();
    if !gaps
        .iter()
        .any(|g| g.kind == kind && g.source_summary == src && g.missing_expectation == exp)
    {
        gaps.push(CrossPassGapDetail {
            kind,
            source_summary: src,
            missing_expectation: exp,
        });
    }
}

fn check_negate_scope_roles(
    scope: NegateScope,
    src_prefix: &str,
    gist: &CardGist,
    gaps: &mut Vec<CrossPassGapDetail>,
    kind: GapKind,
) {
    let expected: &[TacticalRoleTag] = match scope {
        NegateScope::OmniCardOrEffect
        | NegateScope::ConditionalCardOrEffect
        | NegateScope::Summon => &[TacticalRoleTag::OmniNegate],
        NegateScope::BoardCardEffects => &[
            TacticalRoleTag::OmniNegate,
            TacticalRoleTag::MonsterNegate,
            TacticalRoleTag::SpellTrapNegate,
        ],
        NegateScope::SpellTrapCardOrEffect => &[TacticalRoleTag::SpellTrapNegate],
        NegateScope::MonsterEffect => &[TacticalRoleTag::MonsterNegate],
        NegateScope::Attack => &[TacticalRoleTag::AttackNegateOrRedirect],
        NegateScope::None | NegateScope::ActivationOnly => &[],
    };
    for &tag in expected {
        if !gist.role_mask.contains(tag) {
            push_gap_unique(
                gaps,
                kind,
                format!("{src_prefix}({scope:?})"),
                format!("TacticalRoleTag::{tag:?}"),
            );
        }
    }
}

fn check_clause_to_gist_gap(
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
) -> Vec<CrossPassGapDetail> {
    const OPT_SCOPE_MAP: &[(OptScope, RulingCallout, &str)] = &[
        (
            OptScope::HardOncePerTurnUse,
            RulingCallout::HoptUse,
            "OptScope::HardOncePerTurnUse",
        ),
        (
            OptScope::HardOncePerTurnActivate,
            RulingCallout::HoptActivate,
            "OptScope::HardOncePerTurnActivate",
        ),
        (
            OptScope::OncePerDuel,
            RulingCallout::OncePerDuel,
            "OptScope::OncePerDuel",
        ),
        (
            OptScope::SoftOncePerTurn,
            RulingCallout::SoftOpt,
            "OptScope::SoftOncePerTurn",
        ),
    ];

    const RESTRICTION_KIND_MAP: &[(RestrictionKind, RulingCallout, &str)] = &[
        (
            RestrictionKind::HardOncePerTurnUse,
            RulingCallout::HoptUse,
            "RestrictionKind::HardOncePerTurnUse",
        ),
        (
            RestrictionKind::HardOncePerTurnActivate,
            RulingCallout::HoptActivate,
            "RestrictionKind::HardOncePerTurnActivate",
        ),
        (
            RestrictionKind::OncePerDuel,
            RulingCallout::OncePerDuel,
            "RestrictionKind::OncePerDuel",
        ),
        (
            RestrictionKind::SoftOncePerTurn,
            RulingCallout::SoftOpt,
            "RestrictionKind::SoftOncePerTurn",
        ),
    ];

    let mut gaps = Vec::new();

    if card.alias != 0
        && card.alias != card.id
        && !gist.callouts.contains(&RulingCallout::AlwaysTreatedAs {
            target_id: card.alias,
        })
    {
        push_gap_unique(
            &mut gaps,
            GapKind::ClauseToGist,
            "CardData.alias",
            "RulingCallout::AlwaysTreatedAs",
        );
    }
    if let Some(cond_id) = card
        .conditional_alias
        .filter(|&id| id != 0 && id != card.id)
    {
        if !gist
            .callouts
            .contains(&RulingCallout::ConditionalAlias { target_id: cond_id })
        {
            push_gap_unique(
                &mut gaps,
                GapKind::ClauseToGist,
                "CardData.conditional_alias",
                "RulingCallout::ConditionalAlias",
            );
        }
    }

    for block in doc.all_blocks() {
        match block {
            Block::MaterialLine {
                uses_opponent_field_as_material: true,
                ..
            } => {
                if !gist.role_mask.contains(TacticalRoleTag::TributeRemoval) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "MaterialLine.uses_opponent_field_as_material",
                        "TacticalRoleTag::TributeRemoval",
                    );
                }
            }
            Block::FlavorOrReminder {
                is_always_treated_as_rule: true,
                ..
            } => {
                if !gist
                    .callouts
                    .iter()
                    .any(|c| matches!(c, RulingCallout::AlwaysTreatedAs { .. }))
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "FlavorOrReminder.is_always_treated_as_rule",
                        "RulingCallout::AlwaysTreatedAs",
                    );
                }
            }
            Block::SummonCondition {
                has_inherent_summon_proc,
                tributes_opponent_monsters,
                summons_from_gy_or_banished,
                has_self_lock,
                ..
            } => {
                if *has_inherent_summon_proc
                    && !gist.role_mask.contains(TacticalRoleTag::InherentSummon)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "SummonCondition.has_inherent_summon_proc",
                        "TacticalRoleTag::InherentSummon",
                    );
                }
                if *tributes_opponent_monsters
                    && !gist.role_mask.contains(TacticalRoleTag::TributeRemoval)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "SummonCondition.tributes_opponent_monsters",
                        "TacticalRoleTag::TributeRemoval",
                    );
                }
                if *summons_from_gy_or_banished
                    && !gist.role_mask.contains(TacticalRoleTag::GraveBanishReborn)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "SummonCondition.summons_from_gy_or_banished",
                        "TacticalRoleTag::GraveBanishReborn",
                    );
                }
                if *has_self_lock && !gist.role_mask.contains(TacticalRoleTag::SelfLock) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "SummonCondition.has_self_lock",
                        "TacticalRoleTag::SelfLock",
                    );
                }
            }
            Block::InherentSummon {
                tributes_opponent_monsters,
                summons_from_gy_or_banished,
                has_self_lock,
                ..
            } => {
                if !gist.role_mask.contains(TacticalRoleTag::InherentSummon) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "Block::InherentSummon",
                        "TacticalRoleTag::InherentSummon",
                    );
                }
                if *tributes_opponent_monsters
                    && !gist.role_mask.contains(TacticalRoleTag::TributeRemoval)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "InherentSummon.tributes_opponent_monsters",
                        "TacticalRoleTag::TributeRemoval",
                    );
                }
                if *summons_from_gy_or_banished
                    && !gist.role_mask.contains(TacticalRoleTag::GraveBanishReborn)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "InherentSummon.summons_from_gy_or_banished",
                        "TacticalRoleTag::GraveBanishReborn",
                    );
                }
                if *has_self_lock && !gist.role_mask.contains(TacticalRoleTag::SelfLock) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "InherentSummon.has_self_lock",
                        "TacticalRoleTag::SelfLock",
                    );
                }
            }
            Block::RestrictionBlock {
                kind, is_self_lock, ..
            } => {
                for &(r_kind, expected_callout, label) in RESTRICTION_KIND_MAP {
                    if *kind == r_kind && !gist.callouts.contains(&expected_callout) {
                        push_gap_unique(
                            &mut gaps,
                            GapKind::ClauseToGist,
                            label,
                            format!("{expected_callout:?}"),
                        );
                    }
                }
                if *is_self_lock && !gist.role_mask.contains(TacticalRoleTag::SelfLock) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::ClauseToGist,
                        "RestrictionBlock.is_self_lock",
                        "TacticalRoleTag::SelfLock",
                    );
                }
            }
            Block::NumberedEffect {
                sentences,
                trailing_sentences,
                ..
            } => {
                let is_umbrella_negator = sentences
                    .iter()
                    .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));
                let parent_is_quick = sentences.iter().chain(trailing_sentences.iter()).any(|s| {
                    s.is_quick_effect_continuation
                        || s.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                        || s.cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect)
                });
                let iter_sents: Vec<&ygo_psct_core::types::ParsedSentence> = if is_umbrella_negator
                {
                    sentences.iter().chain(trailing_sentences.iter()).collect()
                } else {
                    block.all_sentences().collect()
                };
                for sent in iter_sents {
                    for &(scope, expected_callout, label) in OPT_SCOPE_MAP {
                        if sent.opt_scope == scope && !gist.callouts.contains(&expected_callout) {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::ClauseToGist,
                                label,
                                format!("{expected_callout:?}"),
                            );
                        }
                    }
                    if sent.is_destruction_replacement
                        && !gist
                            .role_mask
                            .contains(TacticalRoleTag::DestructionReplacement)
                    {
                        push_gap_unique(
                            &mut gaps,
                            GapKind::ClauseToGist,
                            "ParsedSentence.is_destruction_replacement",
                            "TacticalRoleTag::DestructionReplacement",
                        );
                    }
                    if sent.is_conditional_name_alias
                        && !gist
                            .callouts
                            .iter()
                            .any(|c| matches!(c, RulingCallout::ConditionalAlias { .. }))
                    {
                        push_gap_unique(
                            &mut gaps,
                            GapKind::ClauseToGist,
                            "ParsedSentence.is_conditional_name_alias",
                            "RulingCallout::ConditionalAlias",
                        );
                    }
                    let sent_is_quick = parent_is_quick
                        || sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                        || sent
                            .cost_or_target
                            .as_ref()
                            .is_some_and(|c| c.is_quick_effect)
                        || card.card_type.contains(CardType::QUICKPLAY)
                        || card.card_type.is_trap();
                    for sub in &sent.resolution.sub_clauses {
                        for &(pred, role_tag, label) in SUB_CLAUSE_TO_ROLE_CHECKS {
                            if pred(sub) && !gist.role_mask.contains(role_tag) {
                                push_gap_unique(
                                    &mut gaps,
                                    GapKind::ClauseToGist,
                                    label,
                                    format!("TacticalRoleTag::{role_tag:?}"),
                                );
                            }
                        }
                        if sub.is_destruction_immune
                            && !sent.is_destruction_replacement
                            && !gist
                                .role_mask
                                .contains(TacticalRoleTag::DestructionProtection)
                        {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::ClauseToGist,
                                "SubClause.is_destruction_immune",
                                "TacticalRoleTag::DestructionProtection",
                            );
                        }
                        if sub.is_quick_extra_summon
                            && sent_is_quick
                            && !gist.role_mask.contains(TacticalRoleTag::QuickExtraSummon)
                        {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::ClauseToGist,
                                "SubClause.is_quick_extra_summon",
                                "TacticalRoleTag::QuickExtraSummon",
                            );
                        }
                        if sub.ignores_summon_conditions
                            && !gist
                                .callouts
                                .contains(&RulingCallout::IgnoresSummoningConditions)
                        {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::ClauseToGist,
                                "SubClause.ignores_summon_conditions",
                                "RulingCallout::IgnoresSummoningConditions",
                            );
                        }
                        if sub.polarity != ClausePolarity::SelfSummonDrawback {
                            check_negate_scope_roles(
                                sub.passive_negate_scope,
                                "SubClause.passive_negate_scope",
                                gist,
                                &mut gaps,
                                GapKind::ClauseToGist,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
    gaps
}

fn check_cost_to_callout_gap(
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
) -> Vec<CrossPassGapDetail> {
    let mut gaps = Vec::new();
    for block in doc.all_blocks() {
        let Block::NumberedEffect {
            sentences,
            trailing_sentences,
            ..
        } = block
        else {
            continue;
        };
        let is_umbrella_negator = sentences
            .iter()
            .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));
        let parent_is_quick = sentences.iter().chain(trailing_sentences.iter()).any(|s| {
            s.is_quick_effect_continuation
                || s.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                || s.cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect)
        });
        let iter_sents: Vec<&ygo_psct_core::types::ParsedSentence> = if is_umbrella_negator {
            sentences.iter().chain(trailing_sentences.iter()).collect()
        } else {
            block.all_sentences().collect()
        };
        for sent in iter_sents {
            let is_quick = parent_is_quick
                || sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                || sent
                    .cost_or_target
                    .as_ref()
                    .is_some_and(|c| c.is_quick_effect)
                || card.card_type.contains(CardType::QUICKPLAY);
            if !card.card_type.is_trap()
                && !is_quick
                && sent.is_optional_when
                && !gist
                    .callouts
                    .contains(&RulingCallout::MissTimingOptionalWhen)
            {
                push_gap_unique(
                    &mut gaps,
                    GapKind::CostToCallout,
                    "ParsedSentence.is_optional_when",
                    "RulingCallout::MissTimingOptionalWhen",
                );
            }
            if let Some(ref cond) = sent.condition {
                if cond.is_damage_step_window
                    && !gist.callouts.contains(&RulingCallout::DamageStepLegal)
                {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::CostToCallout,
                        "ConditionClause.is_damage_step_window",
                        "RulingCallout::DamageStepLegal",
                    );
                }
            }
            let Some(ref cost) = sent.cost_or_target else {
                continue;
            };
            let checks = [
                (
                    cost.targets,
                    RulingCallout::Targets,
                    "CostOrTargetClause.targets",
                ),
                (
                    cost.pays_lp_for_cost,
                    RulingCallout::PayLpCost,
                    "CostOrTargetClause.pays_lp_for_cost",
                ),
                (
                    cost.reveals_for_cost,
                    RulingCallout::RevealForCost,
                    "CostOrTargetClause.reveals_for_cost",
                ),
            ];
            for (active, callout, src_label) in checks {
                if active && !gist.callouts.contains(&callout) {
                    push_gap_unique(
                        &mut gaps,
                        GapKind::CostToCallout,
                        src_label,
                        format!("RulingCallout::{callout:?}"),
                    );
                }
            }
            if cost.removes_counter_for_cost
                && !gist.role_mask.contains(TacticalRoleTag::CounterEngine)
            {
                push_gap_unique(
                    &mut gaps,
                    GapKind::CostToCallout,
                    "CostOrTargetClause.removes_counter_for_cost",
                    "TacticalRoleTag::CounterEngine",
                );
            }
            for step in &cost.visual_steps {
                if step.timing == StepTiming::Cost {
                    if let Some(reason) = step.move_reason {
                        let is_place_action = reason == MoveReason::Send
                            && (step.to_zone != Some(DuelZone::GY)
                                || matches!(
                                    step.sub_detail,
                                    SubActionDetail::PlaceOnTopOrBottomOfDeck
                                        | SubActionDetail::PlaceInSpellTrapZone
                                        | SubActionDetail::PlaceInPendulumZone
                                        | SubActionDetail::PlaceInFieldZone
                                ));
                        if !is_place_action
                            && matches!(
                                reason,
                                MoveReason::Discard
                                    | MoveReason::Send
                                    | MoveReason::Tribute
                                    | MoveReason::Banish
                                    | MoveReason::Detach
                                    | MoveReason::Return
                                    | MoveReason::Destroy
                            )
                            && !gist
                                .callouts
                                .contains(&RulingCallout::CostAction { reason })
                        {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::CostToCallout,
                                format!("Cost VisualStep({reason:?})"),
                                format!("RulingCallout::CostAction {{ reason: {reason:?} }}"),
                            );
                        }
                    }
                }
            }
        }
    }
    gaps
}

fn check_step_to_gist_gap(doc: &CardDocument, gist: &CardGist) -> Vec<CrossPassGapDetail> {
    let mut gaps = Vec::new();
    let mut effect_res_steps: Vec<&VisualStep> = Vec::new();
    for block in doc.all_blocks() {
        let Block::NumberedEffect {
            sentences,
            trailing_sentences,
            ..
        } = block
        else {
            continue;
        };
        let is_umbrella_negator = sentences
            .iter()
            .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));
        let iter_sents: Vec<&ygo_psct_core::types::ParsedSentence> = if is_umbrella_negator {
            sentences.iter().chain(trailing_sentences.iter()).collect()
        } else {
            block.all_sentences().collect()
        };
        for sent in iter_sents {
            for sub in &sent.resolution.sub_clauses {
                for st in &sub.visual_steps {
                    effect_res_steps.push(st);
                }
            }
        }
    }
    for st in effect_res_steps {
        if st.timing != StepTiming::Resolution || st.is_self_summon_drawback {
            continue;
        }
        let step_lbl = format!(
            "Resolution VisualStep {:?} ({:?})",
            st.action, st.move_reason
        );
        let req_role = |gaps: &mut Vec<CrossPassGapDetail>, tag: TacticalRoleTag| {
            if !gist.role_mask.contains(tag) {
                push_gap_unique(
                    gaps,
                    GapKind::StepToGist,
                    step_lbl.clone(),
                    format!("TacticalRoleTag::{tag:?}"),
                );
            }
        };

        match st.action {
            ActionKind::Move => {
                if let Some(reason) = st.move_reason {
                    match reason {
                        MoveReason::Draw
                            if st.affected_controller != TargetController::OpponentControl =>
                        {
                            req_role(&mut gaps, TacticalRoleTag::DrawPower);
                        }
                        MoveReason::Excavate => {
                            req_role(&mut gaps, TacticalRoleTag::Excavate);
                        }
                        MoveReason::NormalSummon => {
                            req_role(&mut gaps, TacticalRoleTag::ExtraNormalSummon);
                        }
                        MoveReason::AddToHand
                            if st.affected_controller != TargetController::OpponentControl
                                && st.sub_detail != SubActionDetail::AddToExtraDeckFaceUp
                                && st.to_zone != Some(DuelZone::ExtraDeck) =>
                        {
                            if st.from_zones.contains(&DuelZone::Deck) {
                                req_role(&mut gaps, TacticalRoleTag::DeckSearch);
                            }
                            if st.from_zones.iter().any(|z| {
                                matches!(z, DuelZone::GY | DuelZone::Banished | DuelZone::ExtraDeck)
                            }) {
                                req_role(&mut gaps, TacticalRoleTag::GraveBanishRecovery);
                            }
                        }
                        MoveReason::SpecialSummon => {
                            if st.summon_mechanic == SummonMechanic::Token {
                                req_role(&mut gaps, TacticalRoleTag::TokenSummon);
                            }
                            if st.from_zones.contains(&DuelZone::Deck) {
                                req_role(&mut gaps, TacticalRoleTag::DeckRecruit);
                            }
                            if st
                                .from_zones
                                .iter()
                                .any(|z| matches!(z, DuelZone::GY | DuelZone::Banished))
                            {
                                req_role(&mut gaps, TacticalRoleTag::GraveBanishReborn);
                            }
                            if st.sub_detail == SubActionDetail::ByBanishingMaterials
                                && !gist.callouts.contains(&RulingCallout::EffectAction {
                                    reason: MoveReason::Banish,
                                })
                            {
                                push_gap_unique(
                                    &mut gaps,
                                    GapKind::StepToGist,
                                    step_lbl.clone(),
                                    "RulingCallout::EffectAction { reason: Banish }",
                                );
                            }
                        }
                        MoveReason::Send if st.to_zone == Some(DuelZone::GY) => {
                            if st.from_zones.contains(&DuelZone::ExtraDeck) {
                                req_role(&mut gaps, TacticalRoleTag::ExtraDeckDump);
                            }
                            if st.from_zones.contains(&DuelZone::Deck) {
                                if st.item_class == AffectedItemClass::TopOfDeck
                                    || gist.role_mask.contains(TacticalRoleTag::Excavate)
                                {
                                    req_role(&mut gaps, TacticalRoleTag::Mill);
                                } else {
                                    req_role(&mut gaps, TacticalRoleTag::FoolishDump);
                                }
                            }
                        }
                        MoveReason::Banish if st.is_face_down => {
                            req_role(&mut gaps, TacticalRoleTag::FaceDownBanish);
                        }
                        MoveReason::Tribute if st.is_removal => {
                            req_role(&mut gaps, TacticalRoleTag::TributeRemoval);
                        }
                        MoveReason::Equip if st.is_removal => {
                            req_role(&mut gaps, TacticalRoleTag::EquipAsRemoval);
                        }
                        _ => {}
                    }
                    if st.is_removal
                        && matches!(
                            reason,
                            MoveReason::Destroy
                                | MoveReason::Banish
                                | MoveReason::Return
                                | MoveReason::Send
                                | MoveReason::Tribute
                                | MoveReason::Attach
                                | MoveReason::Equip
                                | MoveReason::SpecialSummon
                        )
                    {
                        if !gist.role_mask.contains(TacticalRoleTag::TargetingRemoval)
                            && !gist
                                .role_mask
                                .contains(TacticalRoleTag::NonTargetingRemoval)
                        {
                            push_gap_unique(
                                &mut gaps,
                                GapKind::StepToGist,
                                step_lbl.clone(),
                                "TacticalRoleTag::TargetingRemoval|NonTargetingRemoval",
                            );
                        }
                        if st.is_board_wipe {
                            req_role(&mut gaps, TacticalRoleTag::BoardWipe);
                        }
                    }
                    if matches!(reason, MoveReason::Discard | MoveReason::Tribute)
                        && !gist
                            .callouts
                            .contains(&RulingCallout::EffectAction { reason })
                    {
                        push_gap_unique(
                            &mut gaps,
                            GapKind::StepToGist,
                            step_lbl.clone(),
                            format!("RulingCallout::EffectAction {{ reason: {reason:?} }}"),
                        );
                    }
                }
            }
            ActionKind::DamageLP if st.affected_controller != TargetController::SelfControl => {
                req_role(&mut gaps, TacticalRoleTag::BurnDamage);
            }
            ActionKind::RecoverLP
                if st.affected_controller != TargetController::OpponentControl =>
            {
                req_role(&mut gaps, TacticalRoleTag::LpGain);
            }
            ActionKind::CounterAction => {
                req_role(&mut gaps, TacticalRoleTag::CounterEngine);
            }
            ActionKind::ChangeLevelRankScale => {
                req_role(&mut gaps, TacticalRoleTag::LevelRankModulation);
            }
            ActionKind::ChangeControl if st.sub_detail != SubActionDetail::GiveControl => {
                req_role(&mut gaps, TacticalRoleTag::ControlTake);
            }
            ActionKind::ChangeStat => match st.sub_detail {
                SubActionDetail::StatLose
                | SubActionDetail::StatSetZero
                | SubActionDetail::StatHalve => req_role(&mut gaps, TacticalRoleTag::StatReduction),
                _ => req_role(&mut gaps, TacticalRoleTag::StatBoostOrOtk),
            },
            ActionKind::ChangePosition => {
                if st.sub_detail == SubActionDetail::FlipFaceDown || st.is_face_down {
                    req_role(&mut gaps, TacticalRoleTag::BookOfMoonFlip);
                } else {
                    req_role(&mut gaps, TacticalRoleTag::PositionChange);
                }
            }
            ActionKind::Negate => {
                check_negate_scope_roles(
                    st.negate_scope,
                    "Resolution VisualStep Negate",
                    gist,
                    &mut gaps,
                    GapKind::StepToGist,
                );
            }
            _ => {}
        }
    }
    gaps
}

#[derive(Default)]
struct StructuralCardEval {
    extra_deck_checked: usize,
    extra_deck_gaps: usize,
    pendulum_checked: usize,
    pendulum_gaps: usize,
    spsummon_checked: usize,
    spsummon_gaps: usize,
    prompt_checked: usize,
    prompt_gaps: usize,
    details: Vec<StructuralGapDetail>,
}

fn check_structural_gaps(
    card: &CardData,
    doc: &CardDocument,
    cdb: &CdbOracleEntry,
) -> StructuralCardEval {
    let mut eval = StructuralCardEval::default();
    let is_extra_deck = cdb.card_type.is_extra_deck();
    if is_extra_deck && !card.desc.trim().is_empty() {
        eval.extra_deck_checked = 1;
        let has_unparsed_mat = doc
            .all_blocks()
            .any(|b| matches!(b, Block::MaterialLine { query: None, .. }));
        let has_mat_or_proc = !has_unparsed_mat
            && doc.all_blocks().any(|b| {
                matches!(
                    b,
                    Block::MaterialLine {
                        query: Some(_),
                        leaves,
                        ..
                    } if !leaves.is_empty()
                ) || matches!(
                    b,
                    Block::SummonCondition { .. } | Block::InherentSummon { .. }
                )
            });
        if !has_mat_or_proc {
            eval.extra_deck_gaps = 1;
            eval.details.push(StructuralGapDetail {
                kind: GapKind::ExtraDeckMaterial,
                detail:
                    "Extra Deck monster missing parsed MaterialLine.query/SummonCondition/InherentSummon block"
                        .to_string(),
            });
        }
    }

    if cdb.card_type.is_pendulum() && !card.desc.trim().is_empty() {
        eval.pendulum_checked = 1;
        let has_pend_header =
            card.desc.contains("[ Pendulum Effect ]") || card.desc.contains("Pendulum Effect");
        let has_pend_content = doc.pendulum_blocks.iter().any(|b| {
            matches!(
                b,
                Block::NumberedEffect { .. }
                    | Block::RestrictionBlock { .. }
                    | Block::SummonCondition { .. }
                    | Block::InherentSummon { .. }
            )
        });
        let has_monster_content = doc.monster_blocks.iter().any(|b| {
            matches!(
                b,
                Block::NumberedEffect { .. }
                    | Block::RestrictionBlock { .. }
                    | Block::SummonCondition { .. }
                    | Block::InherentSummon { .. }
                    | Block::MaterialLine { query: Some(_), .. }
                    | Block::FlavorOrReminder { .. }
            )
        });
        let missing = if has_pend_header {
            !has_pend_content || !has_monster_content
        } else {
            !has_monster_content
        };
        if missing {
            eval.pendulum_gaps = 1;
            eval.details.push(StructuralGapDetail {
                kind: GapKind::PendulumBlock,
                detail: "Pendulum card missing expected substantive pendulum/monster blocks"
                    .to_string(),
            });
        }
    }

    if cdb.card_type.contains(CardType::SPSUMMON)
        && !is_extra_deck
        && !cdb.card_type.contains(CardType::RITUAL)
        && !card.desc.trim().is_empty()
    {
        eval.spsummon_checked = 1;
        let has_sp_block = doc.all_blocks().any(|b| {
            matches!(
                b,
                Block::SummonCondition { .. } | Block::InherentSummon { .. }
            )
        });
        if !has_sp_block {
            eval.spsummon_gaps = 1;
            eval.details.push(StructuralGapDetail {
                kind: GapKind::SpSummonProc,
                detail: "SPSUMMON monster missing SummonCondition/InherentSummon block".to_string(),
            });
        }
    }

    if cdb.prompt_count > 0 && !card.desc.trim().is_empty() {
        eval.prompt_checked = 1;
        let has_activated_or_proc = doc.all_blocks().any(|b| match b {
            Block::InherentSummon { .. }
            | Block::SummonCondition {
                has_inherent_summon_proc: true,
                ..
            } => true,
            Block::NumberedEffect { bullets, .. } => {
                !bullets.is_empty() || b.all_sentences().any(|s| s.is_activated())
            }
            _ => false,
        });
        if !has_activated_or_proc {
            eval.prompt_gaps = 1;
            eval.details.push(StructuralGapDetail {
                kind: GapKind::ActivatedPrompt,
                detail: format!(
                    "CDB has {} prompt string(s), but no activated sentence, modal bullet, or inherent summon proc",
                    cdb.prompt_count
                ),
            });
        }
    }

    eval
}

fn callout_variant_bit(callout: &RulingCallout) -> u32 {
    match callout {
        RulingCallout::HoptUse => 0,
        RulingCallout::HoptActivate => 1,
        RulingCallout::OncePerDuel => 2,
        RulingCallout::SoftOpt => 3,
        RulingCallout::Targets => 4,
        RulingCallout::NonTargeting => 5,
        RulingCallout::MissTimingOptionalWhen => 6,
        RulingCallout::CostAction { .. } => 7,
        RulingCallout::EffectAction { .. } => 8,
        RulingCallout::AlwaysTreatedAs { .. } => 9,
        RulingCallout::ConditionalAlias { .. } => 10,
        RulingCallout::DamageStepLegal => 11,
        RulingCallout::PayLpCost => 12,
        RulingCallout::RevealForCost => 13,
        RulingCallout::IgnoresSummoningConditions => 14,
    }
}

#[derive(Default)]
struct PerCardAccum {
    persisted_cohort_count: usize,
    cohort_counts: [usize; 3],
    cohort_evaluated_cards: usize,
    cohort_cards_with_cdb_tags: usize,
    cohort_cards_zero_actionable_fn: usize,
    cohort_total_cards_zero_actionable_fn: usize,
    action_kinds_mask: u32,
    move_reasons_mask: u32,
    sub_details_mask: u64,
    role_tags_mask: u64,
    callouts_mask: u32,
    windows_mask: u16,
    cross_pass_checked: usize,
    cross_pass_zero_gap_cards: usize,
    cross_pass_clause_to_gist_gaps: usize,
    cross_pass_cost_to_callout_gaps: usize,
    cross_pass_step_to_gist_gaps: usize,
    structural_extra_deck_checked: usize,
    structural_extra_deck_gaps: usize,
    structural_pendulum_checked: usize,
    structural_pendulum_gaps: usize,
    structural_spsummon_checked: usize,
    structural_spsummon_gaps: usize,
    structural_prompt_checked: usize,
    structural_prompt_gaps: usize,
    tp_bits: [usize; 32],
    actionable_fn_bits: [usize; 32],
    uncorroborated_cdb_bits: [usize; 32],
    tp_families: [usize; 4],
    actionable_fn_families: [usize; 4],
    pass_diagnostics: PassDiagnostics,
    card_records: Vec<CardComplianceRecord>,
}

impl PerCardAccum {
    fn record_variant_coverage(&mut self, steps: &[VisualStep], gist: &CardGist) {
        for st in steps {
            self.action_kinds_mask |= 1u32 << (st.action as u32);
            if let Some(reason) = st.move_reason {
                self.move_reasons_mask |= 1u32 << (reason as u32);
            }
            if st.sub_detail != SubActionDetail::None {
                self.sub_details_mask |= 1u64 << ((st.sub_detail as u32) - 1);
            }
        }
        self.role_tags_mask |= gist.role_mask.0;
        for callout in &gist.callouts {
            self.callouts_mask |= 1u32 << callout_variant_bit(callout);
        }
        for recipe in &gist.recipes {
            self.windows_mask |= 1u16 << (recipe.window as u32);
        }
    }

    fn merge(mut self, mut other: Self) -> Self {
        self.persisted_cohort_count += other.persisted_cohort_count;
        for i in 0..3 {
            self.cohort_counts[i] += other.cohort_counts[i];
        }
        self.cohort_evaluated_cards += other.cohort_evaluated_cards;
        self.cohort_cards_with_cdb_tags += other.cohort_cards_with_cdb_tags;
        self.cohort_cards_zero_actionable_fn += other.cohort_cards_zero_actionable_fn;
        self.cohort_total_cards_zero_actionable_fn += other.cohort_total_cards_zero_actionable_fn;
        self.action_kinds_mask |= other.action_kinds_mask;
        self.move_reasons_mask |= other.move_reasons_mask;
        self.sub_details_mask |= other.sub_details_mask;
        self.role_tags_mask |= other.role_tags_mask;
        self.callouts_mask |= other.callouts_mask;
        self.windows_mask |= other.windows_mask;
        self.cross_pass_checked += other.cross_pass_checked;
        self.cross_pass_zero_gap_cards += other.cross_pass_zero_gap_cards;
        self.cross_pass_clause_to_gist_gaps += other.cross_pass_clause_to_gist_gaps;
        self.cross_pass_cost_to_callout_gaps += other.cross_pass_cost_to_callout_gaps;
        self.cross_pass_step_to_gist_gaps += other.cross_pass_step_to_gist_gaps;
        self.structural_extra_deck_checked += other.structural_extra_deck_checked;
        self.structural_extra_deck_gaps += other.structural_extra_deck_gaps;
        self.structural_pendulum_checked += other.structural_pendulum_checked;
        self.structural_pendulum_gaps += other.structural_pendulum_gaps;
        self.structural_spsummon_checked += other.structural_spsummon_checked;
        self.structural_spsummon_gaps += other.structural_spsummon_gaps;
        self.structural_prompt_checked += other.structural_prompt_checked;
        self.structural_prompt_gaps += other.structural_prompt_gaps;
        for i in 0..32 {
            self.tp_bits[i] += other.tp_bits[i];
            self.actionable_fn_bits[i] += other.actionable_fn_bits[i];
            self.uncorroborated_cdb_bits[i] += other.uncorroborated_cdb_bits[i];
        }
        for i in 0..4 {
            self.tp_families[i] += other.tp_families[i];
            self.actionable_fn_families[i] += other.actionable_fn_families[i];
        }
        for p in 0..5 {
            self.pass_diagnostics.counts[p] += other.pass_diagnostics.counts[p];
            for ex in other.pass_diagnostics.examples[p].drain(..) {
                if self.pass_diagnostics.examples[p].len() < 8 {
                    self.pass_diagnostics.examples[p].push(ex);
                }
            }
        }
        self.card_records.append(&mut other.card_records);
        self
    }
}

/// Evaluates the full card corpus in parallel against the 32-bit CDB oracle and cross-pass/structural invariants.
pub fn evaluate_corpus_oracle_report(
    index: &CardIndex,
    cdb_oracle: &HashMap<u32, CdbOracleEntry>,
    options: &ReportEvalOptions,
) -> OracleComplianceReport {
    let cards = index.cards();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .max(1);
    let chunk_size = cards.len().div_ceil(threads).max(1);

    let mut total = std::thread::scope(|s| {
        let handles: Vec<_> = cards
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|card| evaluate_single_card(card, index, cdb_oracle, options))
                        .fold(PerCardAccum::default(), PerCardAccum::merge)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("oracle worker thread"))
            .fold(PerCardAccum::default(), PerCardAccum::merge)
    });

    total.card_records.sort_by_key(|r| r.card_id);

    OracleComplianceReport {
        options: *options,
        total_corpus_cards: cards.len(),
        persisted_cohort_count: total.persisted_cohort_count,
        cohort_counts: total.cohort_counts,
        cohort_evaluated_cards: total.cohort_evaluated_cards,
        cohort_cards_with_cdb_tags: total.cohort_cards_with_cdb_tags,
        cohort_cards_zero_actionable_fn: total.cohort_cards_zero_actionable_fn,
        cohort_total_cards_zero_actionable_fn: total.cohort_total_cards_zero_actionable_fn,
        action_kinds_mask: total.action_kinds_mask,
        move_reasons_mask: total.move_reasons_mask,
        sub_details_mask: total.sub_details_mask,
        role_tags_mask: total.role_tags_mask,
        callouts_mask: total.callouts_mask,
        windows_mask: total.windows_mask,
        cross_pass_checked: total.cross_pass_checked,
        cross_pass_zero_gap_cards: total.cross_pass_zero_gap_cards,
        cross_pass_clause_to_gist_gaps: total.cross_pass_clause_to_gist_gaps,
        cross_pass_cost_to_callout_gaps: total.cross_pass_cost_to_callout_gaps,
        cross_pass_step_to_gist_gaps: total.cross_pass_step_to_gist_gaps,
        structural_extra_deck_checked: total.structural_extra_deck_checked,
        structural_extra_deck_gaps: total.structural_extra_deck_gaps,
        structural_pendulum_checked: total.structural_pendulum_checked,
        structural_pendulum_gaps: total.structural_pendulum_gaps,
        structural_spsummon_checked: total.structural_spsummon_checked,
        structural_spsummon_gaps: total.structural_spsummon_gaps,
        structural_prompt_checked: total.structural_prompt_checked,
        structural_prompt_gaps: total.structural_prompt_gaps,
        tp_bits: total.tp_bits,
        actionable_fn_bits: total.actionable_fn_bits,
        uncorroborated_cdb_bits: total.uncorroborated_cdb_bits,
        tp_families: total.tp_families,
        actionable_fn_families: total.actionable_fn_families,
        pass_diagnostics: total.pass_diagnostics,
        card_records: total.card_records,
    }
}

struct CardBitEvalResult {
    matched_tp_mask: EngineCategory,
    actionable_fn_mask: EngineCategory,
    uncorroborated_mask: EngineCategory,
    allowlisted_quirk_mask: EngineCategory,
    actionable_fns: Vec<ActionableFnDetail>,
}

fn collect_cross_pass_gaps(
    acc: &mut PerCardAccum,
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
) -> Vec<CrossPassGapDetail> {
    let clause_gaps = check_clause_to_gist_gap(card, doc, gist);
    acc.cross_pass_clause_to_gist_gaps += clause_gaps.len();

    let cost_gaps = check_cost_to_callout_gap(card, doc, gist);
    acc.cross_pass_cost_to_callout_gaps += cost_gaps.len();

    let step_gaps = check_step_to_gist_gap(doc, gist);
    acc.cross_pass_step_to_gist_gaps += step_gaps.len();

    let mut cross_pass_gaps =
        Vec::with_capacity(clause_gaps.len() + cost_gaps.len() + step_gaps.len());
    cross_pass_gaps.extend(clause_gaps);
    cross_pass_gaps.extend(cost_gaps);
    cross_pass_gaps.extend(step_gaps);

    if cross_pass_gaps.is_empty() {
        acc.cross_pass_zero_gap_cards += 1;
    }
    cross_pass_gaps
}

fn evaluate_card_cdb_bits(
    acc: &mut PerCardAccum,
    card: &CardData,
    doc: &CardDocument,
    cdb_cat: EngineCategory,
    masks: CardOracleMasks,
) -> CardBitEvalResult {
    let mut matched_tp_mask = EngineCategory::empty();
    let mut actionable_fn_mask = EngineCategory::empty();
    let mut uncorroborated_mask = EngineCategory::empty();
    let mut allowlisted_quirk_mask = EngineCategory::empty();
    let mut actionable_fns = Vec::new();

    if !cdb_cat.is_empty() {
        acc.cohort_cards_with_cdb_tags += 1;

        for (fam_idx, &(fam_mask, _)) in EngineCategory::COARSE_FAMILIES.iter().enumerate() {
            if cdb_cat.intersects(fam_mask) {
                let any_feasible = EngineCategory::ALL_BITS.iter().any(|&(b, _, _)| {
                    fam_mask.contains(b)
                        && cdb_cat.contains(b)
                        && !is_cdb_quirk_allowlisted(card.id, b)
                        && is_category_lexically_feasible(card, doc, b)
                });
                let has_tp = if any_feasible {
                    masks.active_res.intersects(fam_mask)
                } else {
                    masks.full_doc.intersects(fam_mask)
                };
                if has_tp {
                    acc.tp_families[fam_idx] += 1;
                } else if any_feasible {
                    acc.actionable_fn_families[fam_idx] += 1;
                }
            }
        }

        for (bit_idx, &(bit, sys_id, bit_name)) in EngineCategory::ALL_BITS.iter().enumerate() {
            if !cdb_cat.contains(bit) {
                continue;
            }
            if is_cdb_quirk_allowlisted(card.id, bit) {
                allowlisted_quirk_mask |= bit;
                continue;
            }
            let feasible = is_category_lexically_feasible(card, doc, bit);
            let is_related = bit.intersects(RELATED_CATEGORY_BITS);
            let is_tp = if !is_related && feasible {
                masks.active_res.contains(bit)
            } else {
                masks.full_doc.contains(bit)
            };
            if is_tp {
                acc.tp_bits[bit_idx] += 1;
                matched_tp_mask |= bit;
            } else if feasible {
                acc.actionable_fn_bits[bit_idx] += 1;
                actionable_fn_mask |= bit;
                let pass = attribute_diagnostic_pass(doc, bit, masks);
                acc.pass_diagnostics.counts[pass as usize] += 1;
                if acc.pass_diagnostics.examples[pass as usize].len() < 5 {
                    acc.pass_diagnostics.examples[pass as usize].push((
                        card.id,
                        card.name.clone(),
                        bit_name,
                    ));
                }
                actionable_fns.push(ActionableFnDetail {
                    bit_index: bit_idx,
                    bit,
                    sys_id,
                    bit_name,
                    pass,
                });
            } else {
                acc.uncorroborated_cdb_bits[bit_idx] += 1;
                uncorroborated_mask |= bit;
            }
        }
    }

    if actionable_fns.is_empty() {
        acc.cohort_total_cards_zero_actionable_fn += 1;
        if !cdb_cat.is_empty() {
            acc.cohort_cards_zero_actionable_fn += 1;
        }
    }

    CardBitEvalResult {
        matched_tp_mask,
        actionable_fn_mask,
        uncorroborated_mask,
        allowlisted_quirk_mask,
        actionable_fns,
    }
}

fn evaluate_compiled_card_into_accum(
    acc: &mut PerCardAccum,
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
    cdb_entry: Option<CdbOracleEntry>,
) -> CardComplianceRecord {
    let cohort = card.psct_cohort();
    let cross_pass_gaps = collect_cross_pass_gaps(acc, card, doc, gist);

    let mut structural_gaps = Vec::new();
    if let Some(cdb) = cdb_entry {
        let sg = check_structural_gaps(card, doc, &cdb);
        acc.structural_extra_deck_checked += sg.extra_deck_checked;
        acc.structural_extra_deck_gaps += sg.extra_deck_gaps;
        acc.structural_pendulum_checked += sg.pendulum_checked;
        acc.structural_pendulum_gaps += sg.pendulum_gaps;
        acc.structural_spsummon_checked += sg.spsummon_checked;
        acc.structural_spsummon_gaps += sg.spsummon_gaps;
        acc.structural_prompt_checked += sg.prompt_checked;
        acc.structural_prompt_gaps += sg.prompt_gaps;
        structural_gaps = sg.details;
    }

    let masks = extract_card_oracle_masks(card, doc, gist);
    let cdb_cat = cdb_entry
        .map(|e| e.category)
        .unwrap_or(EngineCategory::empty());
    let bit_eval = evaluate_card_cdb_bits(acc, card, doc, cdb_cat, masks);
    let steps_ref = doc.all_visual_steps();

    CardComplianceRecord {
        card_id: card.id,
        card_name: card.name.clone(),
        desc: card.desc.clone(),
        cohort,
        card_type: card.card_type,
        cdb_category: cdb_cat,
        masks,
        matched_tp_mask: bit_eval.matched_tp_mask,
        actionable_fn_mask: bit_eval.actionable_fn_mask,
        uncorroborated_mask: bit_eval.uncorroborated_mask,
        allowlisted_quirk_mask: bit_eval.allowlisted_quirk_mask,
        actionable_fns: bit_eval.actionable_fns,
        cross_pass_gaps,
        structural_gaps,
        pass2_clause_summary: summarize_doc_clauses(doc),
        pass3b_step_summary: summarize_visual_steps(&steps_ref),
        pass4_roles: gist.role_mask.iter().map(|t| format!("{t:?}")).collect(),
        pass4_callouts: gist.callouts.iter().map(|c| format!("{c:?}")).collect(),
    }
}

/// Evaluates a single compiled card (`doc` and `gist`) against an optional `CdbOracleEntry`,
/// returning its `CardComplianceRecord` (including CDB bit evaluation, Cross-Pass gaps, and Structural gaps).
pub fn evaluate_compiled_card_record(
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
    cdb_entry: Option<CdbOracleEntry>,
) -> CardComplianceRecord {
    let mut acc = PerCardAccum::default();
    evaluate_compiled_card_into_accum(&mut acc, card, doc, gist, cdb_entry)
}

fn evaluate_single_card(
    card: &CardData,
    index: &CardIndex,
    cdb_oracle: &HashMap<u32, CdbOracleEntry>,
    options: &ReportEvalOptions,
) -> PerCardAccum {
    let mut acc = PerCardAccum::default();
    if card.has_persisted_psct_cohort() {
        acc.persisted_cohort_count = 1;
    }
    let cohort = card.psct_cohort();
    acc.cohort_counts[cohort as usize] += 1;

    let doc = compile_card(card, Some(index));
    let steps_ref = doc.all_visual_steps();
    let steps: Vec<VisualStep> = steps_ref.iter().map(|s| (*s).clone()).collect();
    let gist = extract_card_gist(card, &doc, &steps);

    acc.record_variant_coverage(&steps, &gist);

    if !options.cohort_filter.matches(cohort) {
        return acc;
    }

    acc.cohort_evaluated_cards += 1;
    acc.cross_pass_checked += 1;

    let cdb_entry = cdb_oracle.get(&card.id).copied();
    let record = evaluate_compiled_card_into_accum(&mut acc, card, &doc, &gist, cdb_entry);
    acc.card_records.push(record);

    acc
}

struct GapBucket {
    cluster_id: String,
    kind: GapKind,
    signature: String,
    cards: Vec<(u32, String)>,
}

fn build_actionable_fn_clusters(
    fn_groups: BTreeMap<(usize, usize), Vec<(u32, String)>>,
    cohort_flag: &str,
) -> Vec<PatternCluster> {
    let mut clusters: Vec<PatternCluster> = fn_groups
        .into_iter()
        .map(|((pass_idx, bit_idx), mut cards)| {
            cards.sort_by_key(|c| c.0);
            let pass = DiagnosticPass::ALL[pass_idx];
            let (bit, sys_id, bit_name) = EngineCategory::ALL_BITS[bit_idx];
            let card_count = cards.len();
            let sample_cards: Vec<(u32, String)> = cards.into_iter().take(5).collect();
            PatternCluster {
                cluster_id: format!("fn-{}-{sys_id}", pass.short_code()),
                title: format!("{} -> {} (!system {sys_id})", pass.label(), bit_name),
                kind_label: "Actionable FN",
                pass: Some(pass),
                category: Some(bit),
                gap_kind: None,
                card_count,
                pattern_signature: format!(
                    "CDB tag {bit_name} (!system {sys_id}) lexically corroborated in PSCT text, unmapped in {}",
                    pass.label()
                ),
                target_file_hint: pass.target_file_hint(),
                sample_cards,
                cli_command_hint: format!(
                    "cargo run --release --bin oracle-report --{cohort_flag} --pass {} --bit {sys_id} --limit 5",
                    pass.short_code()
                ),
            }
        })
        .collect();
    clusters.sort_by(|a, b| b.card_count.cmp(&a.card_count).then(a.title.cmp(&b.title)));
    clusters
}

fn build_gap_bucket_clusters(
    groups: impl IntoIterator<Item = GapBucket>,
    kind_label: &'static str,
    default_pass: DiagnosticPass,
    use_signature_in_title: bool,
    cohort_flag: &str,
) -> Vec<PatternCluster> {
    let mut clusters: Vec<PatternCluster> = groups
        .into_iter()
        .map(|mut bucket| {
            bucket.cards.sort_by_key(|c| c.0);
            let card_count = bucket.cards.len();
            let sample_cards: Vec<(u32, String)> = bucket.cards.into_iter().take(5).collect();
            let title = if use_signature_in_title {
                format!("{}: {}", bucket.kind.label(), bucket.signature)
            } else {
                bucket.kind.label().to_string()
            };
            PatternCluster {
                cluster_id: bucket.cluster_id,
                title,
                kind_label,
                pass: Some(default_pass),
                category: None,
                gap_kind: Some(bucket.kind),
                card_count,
                pattern_signature: bucket.signature,
                target_file_hint: bucket.kind.target_file_hint(),
                sample_cards,
                cli_command_hint: format!(
                    "cargo run --release --bin oracle-report --{cohort_flag} --gap {} --limit 5",
                    bucket.kind.short_code()
                ),
            }
        })
        .collect();
    clusters.sort_by(|a, b| b.card_count.cmp(&a.card_count).then(a.title.cmp(&b.title)));
    clusters
}

/// Builds pattern clusters across Actionable FNs, Cross-Pass gaps, and Structural checks.
pub fn build_pattern_clusters(report: &OracleComplianceReport) -> ClusterReport {
    let mut fn_groups: BTreeMap<(usize, usize), Vec<(u32, String)>> = BTreeMap::new();
    let mut cp_groups: BTreeMap<(u8, String), GapBucket> = BTreeMap::new();
    let mut sg_groups: BTreeMap<u8, GapBucket> = BTreeMap::new();

    for rec in &report.card_records {
        for fn_det in &rec.actionable_fns {
            fn_groups
                .entry((fn_det.pass as usize, fn_det.bit_index))
                .or_default()
                .push((rec.card_id, rec.card_name.clone()));
        }
        for cp in &rec.cross_pass_gaps {
            let key = (cp.kind as u8, cp.source_summary.clone());
            let entry = cp_groups.entry(key).or_insert_with(|| GapBucket {
                cluster_id: cross_pass_cluster_id(cp.kind, &cp.source_summary),
                kind: cp.kind,
                signature: format!(
                    "{} -> missing {}",
                    cp.source_summary, cp.missing_expectation
                ),
                cards: Vec::new(),
            });
            entry.cards.push((rec.card_id, rec.card_name.clone()));
        }
        for sg in &rec.structural_gaps {
            let entry = sg_groups.entry(sg.kind as u8).or_insert_with(|| GapBucket {
                cluster_id: format!("sg-{}", sg.kind.short_code()),
                kind: sg.kind,
                signature: sg.detail.clone(),
                cards: Vec::new(),
            });
            entry.cards.push((rec.card_id, rec.card_name.clone()));
        }
    }

    let cohort_flag = report.options.cohort_filter.cli_flag_str();
    ClusterReport {
        actionable_fn_clusters: build_actionable_fn_clusters(fn_groups, cohort_flag),
        cross_pass_clusters: build_gap_bucket_clusters(
            cp_groups.into_values(),
            "Cross-Pass Gap",
            DiagnosticPass::Pass4Gist,
            true,
            cohort_flag,
        ),
        structural_clusters: build_gap_bucket_clusters(
            sg_groups.into_values(),
            "Structural Gap",
            DiagnosticPass::Pass1Splitter,
            false,
            cohort_flag,
        ),
    }
}

/// Filters `report.card_records` according to `args`.
pub fn filter_card_records<'a>(
    report: &'a OracleComplianceReport,
    args: &ReportCliArgs,
) -> Vec<&'a CardComplianceRecord> {
    report.filter_cards(args)
}
