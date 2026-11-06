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
