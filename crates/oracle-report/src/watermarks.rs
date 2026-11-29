pub use crate::lua_oracle::LuaZoneDim;
use clap::ValueEnum;
use ygo_psct_core::query::contains_ignore_ascii_case;
use ygo_psct_core::types::{EngineCategory, PsctCohort};

/// Compiler pipeline pass to which an Actionable False Negative is attributed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, ValueEnum)]
#[repr(usize)]
pub enum DiagnosticPass {
    #[value(name = "1", alias = "pass1", alias = "pass-1", alias = "splitter")]
    Pass1Splitter = 0,
    #[value(name = "2", alias = "pass2", alias = "pass-2", alias = "parser")]
    Pass2Parser = 1,
    #[value(
        name = "3a",
        alias = "pass3a",
        alias = "pass-3a",
        alias = "ner",
        alias = "query"
    )]
    Pass3aNerQuery = 2,
    #[value(name = "3b", alias = "pass3b", alias = "pass-3b", alias = "visualizer")]
    Pass3bVisualizer = 3,
    #[value(name = "4", alias = "pass4", alias = "pass-4", alias = "gist")]
    Pass4Gist = 4,
}

impl DiagnosticPass {
    pub const ALL: [Self; 5] = [
        Self::Pass1Splitter,
        Self::Pass2Parser,
        Self::Pass3aNerQuery,
        Self::Pass3bVisualizer,
        Self::Pass4Gist,
    ];

    pub const fn ident(self) -> &'static str {
        match self {
            Self::Pass1Splitter => "Pass1Splitter",
            Self::Pass2Parser => "Pass2Parser",
            Self::Pass3aNerQuery => "Pass3aNerQuery",
            Self::Pass3bVisualizer => "Pass3bVisualizer",
            Self::Pass4Gist => "Pass4Gist",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pass1Splitter => "Pass 1 (splitter.rs)",
            Self::Pass2Parser => "Pass 2 (parser.rs)",
            Self::Pass3aNerQuery => "Pass 3A (ner.rs/query.rs)",
            Self::Pass3bVisualizer => "Pass 3B (visualizer.rs)",
            Self::Pass4Gist => "Pass 4 (gist.rs)",
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            Self::Pass1Splitter => "1",
            Self::Pass2Parser => "2",
            Self::Pass3aNerQuery => "3a",
            Self::Pass3bVisualizer => "3b",
            Self::Pass4Gist => "4",
        }
    }

    pub const fn target_file_hint(self) -> &'static str {
        match self {
            Self::Pass1Splitter => "crates/ygo-psct-core/src/splitter.rs",
            Self::Pass2Parser => "crates/ygo-psct-core/src/parser.rs",
            Self::Pass3aNerQuery => "crates/ygo-psct-core/src/ner.rs & query.rs",
            Self::Pass3bVisualizer => "crates/ygo-psct-core/src/visualizer.rs",
            Self::Pass4Gist => "crates/ygo-psct-core/src/gist.rs",
        }
    }
}

/// Target `PsctCohort` filter for `oracle-report`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CohortFilter {
    #[default]
    #[value(name = "modern", alias = "modernpsct")]
    Modern,
    #[value(name = "early", alias = "earlypsct")]
    Early,
    #[value(name = "legacy", alias = "legacyprepsct")]
    Legacy,
    #[value(name = "all")]
    All,
}

impl CohortFilter {
    #[inline]
    pub const fn matches(self, cohort: PsctCohort) -> bool {
        match self {
            Self::Modern => matches!(cohort, PsctCohort::ModernPsct),
            Self::Early => matches!(cohort, PsctCohort::EarlyPsct),
            Self::Legacy => matches!(cohort, PsctCohort::LegacyPrePsct),
            Self::All => true,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Modern => "ModernPsct",
            Self::Early => "EarlyPsct",
            Self::Legacy => "LegacyPrePsct",
            Self::All => "All Cohorts (ModernPsct + EarlyPsct + LegacyPrePsct)",
        }
    }

    pub const fn cli_flag_str(self) -> &'static str {
        match self {
            Self::Modern => "",
            Self::Early => " --cohort early",
            Self::Legacy => " --cohort legacy",
            Self::All => " --cohort all",
        }
    }
}

/// Cross-pass or structural gap classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GapKind {
    ClauseToGist,
    CostToCallout,
    StepToGist,
    ExtraDeckMaterial,
    PendulumBlock,
    SpSummonProc,
    ActivatedPrompt,
}

impl GapKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ClauseToGist => "Clause -> Gist",
            Self::CostToCallout => "Cost/Condition -> Callout",
            Self::StepToGist => "VisualStep -> Gist",
            Self::ExtraDeckMaterial => "Structural: Extra Deck Material/SummonProc",
            Self::PendulumBlock => "Structural: Pendulum Blocks",
            Self::SpSummonProc => "Structural: SPSUMMON Procedure",
            Self::ActivatedPrompt => "Structural: texts.str1..16 Activated Prompt",
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            Self::ClauseToGist => "clause",
            Self::CostToCallout => "cost",
            Self::StepToGist => "step",
            Self::ExtraDeckMaterial => "extra-deck",
            Self::PendulumBlock => "pendulum",
            Self::SpSummonProc => "spsummon",
            Self::ActivatedPrompt => "prompt",
        }
    }

    pub const fn target_file_hint(self) -> &'static str {
        match self {
            Self::ClauseToGist | Self::CostToCallout | Self::StepToGist => {
                "crates/ygo-psct-core/src/gist.rs"
            }
            Self::ExtraDeckMaterial | Self::PendulumBlock | Self::SpSummonProc => {
                "crates/ygo-psct-core/src/splitter.rs"
            }
            Self::ActivatedPrompt => "crates/ygo-psct-core/src/splitter.rs & parser.rs",
        }
    }
}

/// CLI filter for `--gap <...>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GapFilter {
    #[value(name = "clause", alias = "clause-to-gist")]
    Clause,
    #[value(name = "cost", alias = "cost-to-callout")]
    Cost,
    #[value(name = "step", alias = "step-to-gist")]
    Step,
    #[value(name = "extra-deck", alias = "extradeck")]
    ExtraDeck,
    #[value(name = "pendulum")]
    Pendulum,
    #[value(name = "spsummon", alias = "sp-summon")]
    SpSummon,
    #[value(name = "prompt", alias = "str1")]
    Prompt,
    #[value(name = "all")]
    All,
}

impl GapFilter {
    #[inline]
    pub const fn matches(self, kind: GapKind) -> bool {
        match self {
            Self::Clause => matches!(kind, GapKind::ClauseToGist),
            Self::Cost => matches!(kind, GapKind::CostToCallout),
            Self::Step => matches!(kind, GapKind::StepToGist),
            Self::ExtraDeck => matches!(kind, GapKind::ExtraDeckMaterial),
            Self::Pendulum => matches!(kind, GapKind::PendulumBlock),
            Self::SpSummon => matches!(kind, GapKind::SpSummonProc),
            Self::Prompt => matches!(kind, GapKind::ActivatedPrompt),
            Self::All => true,
        }
    }
}

/// Static allowlist of verified human tagging quirks/errors in `data/cards.cdb` `datas.category`.
#[derive(Debug, Clone, Copy)]
pub struct CdbQuirk {
    pub card_id: u32,
    pub category: EngineCategory,
    pub reason: &'static str,
}

pub const CDB_QUIRK_ALLOWLIST: &[CdbQuirk] = &[
    CdbQuirk {
        card_id: 24224830, // Called by the Grave
        category: EngineCategory::NEGATE_ACTIVATION,
        reason: "Called by the Grave negates effects ('its effects are negated'), not activations; CDB only sets NEGATE_EFFECT",
    },
    CdbQuirk {
        card_id: 14558127, // Ash Blossom & Joyous Spring
        category: EngineCategory::NEGATE_ACTIVATION,
        reason: "Ash Blossom negates that effect ('negate that effect'), not the activation; CDB sets NEGATE_EFFECT",
    },
    CdbQuirk {
        card_id: 24299458, // Forbidden Droplet
        category: EngineCategory::SEND_TO_GY,
        reason: "Forbidden Droplet sends to GY for cost; CDB omits SEND_TO_GY on cost-only sends",
    },
    CdbQuirk {
        card_id: 47355498, // Necrovalley
        category: EngineCategory::BANISH,
        reason: "Necrovalley prohibits banishing ('Neither player can banish cards from the GY'); CDB tags BANISH on a prohibition floodgate",
    },
    CdbQuirk {
        card_id: 84211599, // Pot of Prosperity
        category: EngineCategory::DRAW,
        reason: "Pot of Prosperity excavates and adds to hand with a 'you cannot draw cards by card effects' restriction; CDB tags DRAW for the restriction",
    },
    CdbQuirk {
        card_id: 14088859, // Neos Fusion
        category: EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::DESTROY_HAND.bits(),
        ),
        reason: "Neos Fusion Special Summons by sending materials from hand/Deck/field; CDB tags DECKDES/HANDES for material sends",
    },
    CdbQuirk {
        card_id: 30334522, // Gishki Psychelone
        category: EngineCategory::SEND_TO_HAND,
        reason: "Gishki Psychelone looks at 1 random card in the opponent's hand and 'returns it to the hand' (Duel.ShuffleHand(1-tp), no zone change); CDB tags SEND_TO_HAND from the phrasing",
    },
];

#[inline]
pub fn is_cdb_quirk_allowlisted(card_id: u32, bit: EngineCategory) -> bool {
    CDB_QUIRK_ALLOWLIST
        .iter()
        .any(|q| q.card_id == card_id && q.category.intersects(bit))
}

/// Monotonic ratchet watermark for an `EngineCategory` bit or coarse family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryWatermark {
    pub category: EngineCategory,
    pub name: &'static str,
    pub min_tp: usize,
    pub max_actionable_fn: usize,
    pub min_recall_bps: u16,
}

/// Evaluated metrics, regression/tighten status, and UI badge labels for a `CategoryWatermark`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WatermarkEval {
    pub tp: usize,
    pub actionable_fn: usize,
    pub uncorroborated: usize,
    pub feasible_total: usize,
    pub recall_bps: u16,
    pub feasible_pct: f64,
    pub raw_pct: f64,
    pub is_regression: bool,
    pub is_tightenable: bool,
    pub status_cls: &'static str,
    pub status_lbl: &'static str,
}

impl CategoryWatermark {
    /// Evaluates feasible/raw recall, regression/tighten status, and status labels in one place.
    #[inline]
    pub fn evaluate(
        &self,
        tp: usize,
        actionable_fn: usize,
        uncorroborated: usize,
        is_modern_cohort: bool,
    ) -> WatermarkEval {
        let feasible_total = tp + actionable_fn;
        let recall_bps = if feasible_total == 0 {
            10_000u16
        } else {
            ((tp as u64 * 10_000) / feasible_total as u64) as u16
        };
        let feasible_pct = if feasible_total == 0 {
            100.0
        } else {
            tp as f64 * 100.0 / feasible_total as f64
        };
        let raw_denom = tp + actionable_fn + uncorroborated;
        let raw_pct = if raw_denom == 0 {
            100.0
        } else {
            tp as f64 * 100.0 / raw_denom as f64
        };
        let is_regression = is_modern_cohort
            && (tp < self.min_tp
                || actionable_fn > self.max_actionable_fn
                || recall_bps < self.min_recall_bps);
        let is_tightenable = is_modern_cohort
            && !is_regression
            && (tp > self.min_tp
                || actionable_fn < self.max_actionable_fn
                || recall_bps > self.min_recall_bps);
        let (status_cls, status_lbl) = if is_regression {
            ("badge-err", "REGRESSION")
        } else if actionable_fn == 0 {
            ("badge-ok", "100% OK")
        } else if is_modern_cohort {
            ("badge-warn", "WITHIN WM")
        } else {
            ("badge-warn", "HAS FN")
        };
        WatermarkEval {
            tp,
            actionable_fn,
            uncorroborated,
            feasible_total,
            recall_bps,
            feasible_pct,
            raw_pct,
            is_regression,
            is_tightenable,
            status_cls,
            status_lbl,
        }
    }
}

pub const COARSE_FAMILY_WATERMARKS: [CategoryWatermark; 4] = [
    CategoryWatermark {
        category: EngineCategory::ANY_DESTROY,
        name: "ANY_DESTROY",
        min_tp: 1217,
        max_actionable_fn: 1,
        min_recall_bps: 9991,
    },
    CategoryWatermark {
        category: EngineCategory::ANY_TO_GY,
        name: "ANY_TO_GY",
        min_tp: 464,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::ANY_TO_HAND,
        name: "ANY_TO_HAND",
        min_tp: 1765,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::ANY_NEGATE,
        name: "ANY_NEGATE",
        min_tp: 892,
        max_actionable_fn: 3,
        min_recall_bps: 9966,
    },
];

pub const FINE_BIT_WATERMARKS: [CategoryWatermark; 32] = [
    CategoryWatermark {
        category: EngineCategory::DESTROY_MONSTER,
        name: "Destroy Monster (!system 1100)",
        min_tp: 936,
        max_actionable_fn: 3,
        min_recall_bps: 9968,
    },
    CategoryWatermark {
        category: EngineCategory::DESTROY_ST,
        name: "Destroy S/T (!system 1101)",
        min_tp: 545,
        max_actionable_fn: 23,
        min_recall_bps: 9595,
    },
    CategoryWatermark {
        category: EngineCategory::DESTROY_DECK,
        name: "Destroy Deck (!system 1102)",
        min_tp: 302,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::DESTROY_HAND,
        name: "Destroy Hand (!system 1103)",
        min_tp: 148,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::SEND_TO_GY,
        name: "Send to GY (!system 1104)",
        min_tp: 38,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::SEND_TO_HAND,
        name: "Send to Hand (!system 1105)",
        min_tp: 709,
        max_actionable_fn: 3,
        min_recall_bps: 9957,
    },
    CategoryWatermark {
        category: EngineCategory::SEND_TO_DECK,
        name: "Send to Deck (!system 1106)",
        min_tp: 378,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::BANISH,
        name: "Banish (!system 1107)",
        min_tp: 927,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::DRAW,
        name: "Draw (!system 1108)",
        min_tp: 608,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::SEARCH,
        name: "Search (!system 1109)",
        min_tp: 1160,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::CHANGE_ATK_DEF,
        name: "Change ATK/DEF (!system 1110)",
        min_tp: 390,
        max_actionable_fn: 1,
        min_recall_bps: 9974,
    },
    CategoryWatermark {
        category: EngineCategory::CHANGE_LEVEL_RANK,
        name: "Change Level/Rank (!system 1111)",
        min_tp: 306,
        max_actionable_fn: 11,
        min_recall_bps: 9652,
    },
    CategoryWatermark {
        category: EngineCategory::POSITION,
        name: "Position (!system 1112)",
        min_tp: 283,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::PIERCING,
        name: "Piercing (!system 1113)",
        min_tp: 144,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::DIRECT_ATTACK,
        name: "Direct Attack (!system 1114)",
        min_tp: 127,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::MULTI_ATTACK,
        name: "Multi Attack (!system 1115)",
        min_tp: 184,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::NEGATE_ACTIVATION,
        name: "Negate Activation (!system 1116)",
        min_tp: 310,
        max_actionable_fn: 1,
        min_recall_bps: 9967,
    },
    CategoryWatermark {
        category: EngineCategory::NEGATE_EFFECT,
        name: "Negate Effect (!system 1117)",
        min_tp: 600,
        max_actionable_fn: 5,
        min_recall_bps: 9917,
    },
    CategoryWatermark {
        category: EngineCategory::DAMAGE_LP,
        name: "Damage LP (!system 1118)",
        min_tp: 445,
        max_actionable_fn: 2,
        min_recall_bps: 9955,
    },
    CategoryWatermark {
        category: EngineCategory::RECOVER_LP,
        name: "Recover LP (!system 1119)",
        min_tp: 139,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::SPECIAL_SUMMON,
        name: "Special Summon (!system 1120)",
        min_tp: 4328,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::NON_EFFECT_RELATED,
        name: "Non-effect-related (!system 1121)",
        min_tp: 25,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::TOKEN_RELATED,
        name: "Token-related (!system 1122)",
        min_tp: 146,
        max_actionable_fn: 1,
        min_recall_bps: 9931,
    },
    CategoryWatermark {
        category: EngineCategory::FUSION_RELATED,
        name: "Fusion-related (!system 1123)",
        min_tp: 361,
        max_actionable_fn: 29,
        min_recall_bps: 9256,
    },
    CategoryWatermark {
        category: EngineCategory::RITUAL_RELATED,
        name: "Ritual-related (!system 1124)",
        min_tp: 129,
        max_actionable_fn: 13,
        min_recall_bps: 9084,
    },
    CategoryWatermark {
        category: EngineCategory::SYNCHRO_RELATED,
        name: "Synchro-related (!system 1125)",
        min_tp: 230,
        max_actionable_fn: 41,
        min_recall_bps: 8487,
    },
    CategoryWatermark {
        category: EngineCategory::XYZ_RELATED,
        name: "Xyz-related (!system 1126)",
        min_tp: 302,
        max_actionable_fn: 30,
        min_recall_bps: 9096,
    },
    CategoryWatermark {
        category: EngineCategory::LINK_RELATED,
        name: "Link-related (!system 1127)",
        min_tp: 234,
        max_actionable_fn: 27,
        min_recall_bps: 8965,
    },
    CategoryWatermark {
        category: EngineCategory::COUNTER_RELATED,
        name: "Counter-related (!system 1128)",
        min_tp: 214,
        max_actionable_fn: 1,
        min_recall_bps: 9953,
    },
    CategoryWatermark {
        category: EngineCategory::GAMBLE,
        name: "Gamble (!system 1129)",
        min_tp: 75,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::CONTROL,
        name: "Control (!system 1130)",
        min_tp: 131,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
    CategoryWatermark {
        category: EngineCategory::MOVE_ZONES,
        name: "Move Zones (!system 1131)",
        min_tp: 30,
        max_actionable_fn: 0,
        min_recall_bps: 10000,
    },
];

pub const PASS_ACTIONABLE_FN_WATERMARKS: [(DiagnosticPass, usize); 5] = [
    (DiagnosticPass::Pass1Splitter, 0),
    (DiagnosticPass::Pass2Parser, 3),
    (DiagnosticPass::Pass3aNerQuery, 142),
    (DiagnosticPass::Pass3bVisualizer, 46),
    (DiagnosticPass::Pass4Gist, 0),
];

pub const CROSS_PASS_CLAUSE_TO_GIST_WATERMARK: usize = 17;
pub const CROSS_PASS_COST_TO_CALLOUT_WATERMARK: usize = 0;
pub const CROSS_PASS_STEP_TO_GIST_WATERMARK: usize = 0;

pub const STRUCTURAL_EXTRA_DECK_WATERMARK: usize = 2;
pub const STRUCTURAL_PENDULUM_WATERMARK: usize = 0;
pub const STRUCTURAL_SPSUMMON_WATERMARK: usize = 0;
pub const STRUCTURAL_PROMPT_WATERMARK: usize = 263;

/// Curated 100%-conforming `ModernPsct` representatives covering all 32 `EngineCategory` bits (`!system 1100..1131`).
pub const GOLDEN_MODERN_PSCT_REPRESENTATIVES: &[(u32, &str, EngineCategory)] = &[
    (
        44553392,
        "A Shattered, Colorless Realm",
        EngineCategory::DESTROY_MONSTER,
    ),
    (
        98319530,
        "\"Infernoble Arms - Almace\"",
        EngineCategory::DESTROY_ST,
    ),
    (
        60990740,
        "Absolute King Back Jack",
        EngineCategory::DESTROY_DECK,
    ),
    (21597117, "A Hero Emerges", EngineCategory::DESTROY_HAND),
    (4059313, "Blaze Cannon", EngineCategory::SEND_TO_GY),
    (
        98319530,
        "\"Infernoble Arms - Almace\"",
        EngineCategory::SEND_TO_HAND,
    ),
    (
        23587624,
        "A Wild Monster Appears!",
        EngineCategory::SEND_TO_DECK,
    ),
    (85327820, "A.I.'s Ritual", EngineCategory::BANISH),
    (
        4731783,
        "A Bao A Qu, the Lightless Shadow",
        EngineCategory::DRAW,
    ),
    (6552971, "A.I. Meet You", EngineCategory::SEARCH),
    (
        44553392,
        "A Shattered, Colorless Realm",
        EngineCategory::CHANGE_ATK_DEF,
    ),
    (61496006, "Abyss Shark", EngineCategory::CHANGE_LEVEL_RANK),
    (
        86132414,
        "Abyss of the Sacred Beasts",
        EngineCategory::POSITION,
    ),
    (51779204, "Absolute Powerforce", EngineCategory::PIERCING),
    (
        19963185,
        "Advanced Crystal Beast Amethyst Cat",
        EngineCategory::DIRECT_ATTACK,
    ),
    (
        64867422,
        "\"Infernoble Arms - Hauteclere\"",
        EngineCategory::MULTI_ATTACK,
    ),
    (
        18847598,
        "Advanced Crystal Beast Amber Mammoth",
        EngineCategory::NEGATE_ACTIVATION,
    ),
    (
        10045474,
        "Infinite Impermanence",
        EngineCategory::NEGATE_EFFECT,
    ),
    (6552971, "A.I. Meet You", EngineCategory::DAMAGE_LP),
    (
        23784496,
        "Abyss Script - Opening Ceremony",
        EngineCategory::RECOVER_LP,
    ),
    (
        44256816,
        "1st Movement Solo",
        EngineCategory::SPECIAL_SUMMON,
    ),
    (85679527, "Cosmo Brain", EngineCategory::NON_EFFECT_RELATED),
    (
        44052074,
        "Ancient Gear Catapult",
        EngineCategory::TOKEN_RELATED,
    ),
    (
        75926389,
        "A-to-Z Energy Load",
        EngineCategory::FUSION_RELATED,
    ),
    (85327820, "A.I.'s Ritual", EngineCategory::RITUAL_RELATED),
    (37675907, "Accel Synchron", EngineCategory::SYNCHRO_RELATED),
    (61496006, "Abyss Shark", EngineCategory::XYZ_RELATED),
    (69381150, "A.I.Q", EngineCategory::LINK_RELATED),
    (
        64163367,
        "\"A\" Cell Incubator",
        EngineCategory::COUNTER_RELATED,
    ),
    (
        62528292,
        "Ancient Warriors Saga - East-by-South Winds",
        EngineCategory::GAMBLE,
    ),
    (
        15308295,
        "Abyss Actor - Comic Relief",
        EngineCategory::CONTROL,
    ),
    (83094004, "Aeropixthree", EngineCategory::MOVE_ZONES),
];

/// Parses a `--bit <QUERY>` argument by `!system` ID (`1100..1131`), constant name (`SEND_TO_DECK`),
/// coarse family name (`ANY_NEGATE`), or case-insensitive display substring (`negate`, `send to deck`).
pub fn parse_bit_query(query: &str) -> Result<EngineCategory, String> {
    let clean = query.trim().trim_start_matches("!system").trim();
    if clean.is_empty() {
        return Err("Empty --bit query".to_string());
    }
    if let Ok(sys_id) = clean.parse::<u16>() {
        return EngineCategory::from_system_id(sys_id)
            .ok_or_else(|| format!("Unknown !system ID '{sys_id}' (expected 1100..=1131)"));
    }

    let normalized: String = clean
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();

    if let Some(cat) = EngineCategory::from_name(&normalized) {
        return Ok(cat);
    }

    let mut matched = EngineCategory::empty();
    for &(bit, _, label) in EngineCategory::ALL_BITS {
        if contains_ignore_ascii_case(label, clean)
            || contains_ignore_ascii_case(bit.const_ident(), &normalized)
        {
            matched |= bit;
        }
    }
    for &(mask, fam_name) in EngineCategory::COARSE_FAMILIES {
        if contains_ignore_ascii_case(fam_name, &normalized) {
            matched |= mask;
        }
    }

    if !matched.is_empty() {
        Ok(matched)
    } else {
        Err(format!(
            "No EngineCategory bit matched '{query}' (try e.g. SEND_TO_DECK, 1106, negate, token)"
        ))
    }
}

/// Monotonic ratchet watermark for one of the 9 `LuaZoneDim` dimensions on `ModernPsct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaDimensionWatermark {
    pub dim: LuaZoneDim,
    pub name: &'static str,
    pub min_exact_cards: usize,
    pub max_disagreed_cards: usize,
    pub min_tp: usize,
    pub max_fn: usize,
    pub max_fp: usize,
    pub min_recall_bps: u16,
    pub min_precision_bps: u16,
}

/// Evaluated metrics, regression/tighten status, and UI badge labels for a `LuaDimensionWatermark`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuaDimWatermarkEval {
    pub exact_cards: usize,
    pub total_cards: usize,
    pub disagreed_cards: usize,
    pub exact_bps: u16,
    pub exact_pct: f64,
    pub tp: usize,
    pub fn_count: usize,
    pub fp: usize,
    pub recall_bps: u16,
    pub recall_pct: f64,
    pub precision_bps: u16,
    pub precision_pct: f64,
    pub f1_pct: f64,
    pub is_regression: bool,
    pub is_tightenable: bool,
    pub status_cls: &'static str,
    pub status_lbl: &'static str,
}

impl LuaDimensionWatermark {
    #[inline]
    pub fn evaluate(
        &self,
        exact_cards: usize,
        total_cards: usize,
        tp: usize,
        fn_count: usize,
        fp: usize,
        is_modern_cohort: bool,
    ) -> LuaDimWatermarkEval {
        let disagreed_cards = total_cards.saturating_sub(exact_cards);
        let exact_bps = if total_cards == 0 {
            10_000u16
        } else {
            ((exact_cards as u64 * 10_000) / total_cards as u64) as u16
        };
        let exact_pct = if total_cards == 0 {
            100.0
        } else {
            (exact_cards as f64 * 100.0) / total_cards as f64
        };
        let rec_denom = tp + fn_count;
        let recall_bps = if rec_denom == 0 {
            10_000u16
        } else {
            ((tp as u64 * 10_000) / rec_denom as u64) as u16
        };
        let recall_pct = if rec_denom == 0 {
            100.0
        } else {
            (tp as f64 * 100.0) / rec_denom as f64
        };
        let prec_denom = tp + fp;
        let precision_bps = if prec_denom == 0 {
            10_000u16
        } else {
            ((tp as u64 * 10_000) / prec_denom as u64) as u16
        };
        let precision_pct = if prec_denom == 0 {
            100.0
        } else {
            (tp as f64 * 100.0) / prec_denom as f64
        };
        let f1_pct = if precision_pct + recall_pct == 0.0 {
            0.0
        } else {
            2.0 * precision_pct * recall_pct / (precision_pct + recall_pct)
        };
        let is_regression = is_modern_cohort
            && (exact_cards < self.min_exact_cards
                || disagreed_cards > self.max_disagreed_cards
                || tp < self.min_tp
                || fn_count > self.max_fn
                || fp > self.max_fp
                || recall_bps < self.min_recall_bps
                || precision_bps < self.min_precision_bps);
        let is_tightenable = is_modern_cohort
            && !is_regression
            && (exact_cards > self.min_exact_cards
                || disagreed_cards < self.max_disagreed_cards
                || tp > self.min_tp
                || fn_count < self.max_fn
                || fp < self.max_fp
                || recall_bps > self.min_recall_bps
                || precision_bps > self.min_precision_bps);
        let (status_cls, status_lbl) = if is_regression {
            ("badge-err", "REGRESSION")
        } else if disagreed_cards == 0 {
            ("badge-ok", "100% OK")
        } else if is_modern_cohort {
            ("badge-warn", "WITHIN WM")
        } else {
            ("badge-warn", "HAS DIFF")
        };
        LuaDimWatermarkEval {
            exact_cards,
            total_cards,
            disagreed_cards,
            exact_bps,
            exact_pct,
            tp,
            fn_count,
            fp,
            recall_bps,
            recall_pct,
            precision_bps,
            precision_pct,
            f1_pct,
            is_regression,
            is_tightenable,
            status_cls,
            status_lbl,
        }
    }
}

/// Monotonic ratchet watermark for an individual zone or controller within a `LuaZoneDim` on `ModernPsct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaItemWatermark {
    pub dim: LuaZoneDim,
    pub item_key: &'static str,
    pub label: &'static str,
    pub min_tp: usize,
    pub max_fn: usize,
    pub max_fp: usize,
    pub min_recall_bps: u16,
    pub min_precision_bps: u16,
}

/// Evaluated metrics, regression/tighten status, and UI badge labels for a `LuaItemWatermark`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuaItemWatermarkEval {
    pub tp: usize,
    pub fn_count: usize,
    pub fp: usize,
    pub tn: usize,
    pub recall_bps: u16,
    pub recall_pct: f64,
    pub precision_bps: u16,
    pub precision_pct: f64,
    pub f1_pct: f64,
    pub accuracy_pct: f64,
    pub is_regression: bool,
    pub is_tightenable: bool,
    pub status_cls: &'static str,
    pub status_lbl: &'static str,
}

impl LuaItemWatermark {
    #[inline]
    pub fn evaluate(
        &self,
        tp: usize,
        fn_count: usize,
        fp: usize,
        tn: usize,
        is_modern_cohort: bool,
    ) -> LuaItemWatermarkEval {
        let rec_denom = tp + fn_count;
        let recall_bps = if rec_denom == 0 {
            10_000u16
        } else {
            ((tp as u64 * 10_000) / rec_denom as u64) as u16
        };
        let recall_pct = if rec_denom == 0 {
            100.0
        } else {
            (tp as f64 * 100.0) / rec_denom as f64
        };
        let prec_denom = tp + fp;
        let precision_bps = if prec_denom == 0 {
            10_000u16
        } else {
            ((tp as u64 * 10_000) / prec_denom as u64) as u16
        };
        let precision_pct = if prec_denom == 0 {
            100.0
        } else {
            (tp as f64 * 100.0) / prec_denom as f64
        };
        let f1_pct = if precision_pct + recall_pct == 0.0 {
            0.0
        } else {
            2.0 * precision_pct * recall_pct / (precision_pct + recall_pct)
        };
        let total = tp + fn_count + fp + tn;
        let accuracy_pct = if total == 0 {
            100.0
        } else {
            ((tp + tn) as f64 * 100.0) / total as f64
        };
        let is_regression = is_modern_cohort
            && (tp < self.min_tp
                || fn_count > self.max_fn
                || fp > self.max_fp
                || recall_bps < self.min_recall_bps
                || precision_bps < self.min_precision_bps);
        let is_tightenable = is_modern_cohort
            && !is_regression
            && (tp > self.min_tp
                || fn_count < self.max_fn
                || fp < self.max_fp
                || recall_bps > self.min_recall_bps
                || precision_bps > self.min_precision_bps);
        let (status_cls, status_lbl) = if is_regression {
            ("badge-err", "REGRESSION")
        } else if fn_count == 0 && fp == 0 {
            ("badge-ok", "100% OK")
        } else if is_modern_cohort {
            ("badge-warn", "WITHIN WM")
        } else {
            ("badge-warn", "HAS DIFF")
        };
        LuaItemWatermarkEval {
            tp,
            fn_count,
            fp,
            tn,
            recall_bps,
            recall_pct,
            precision_bps,
            precision_pct,
            f1_pct,
            accuracy_pct,
            is_regression,
            is_tightenable,
            status_cls,
            status_lbl,
        }
    }
}

pub const LUA_ZONE_DIM_WATERMARKS: [LuaDimensionWatermark; 9] = [
    LuaDimensionWatermark {
        dim: LuaZoneDim::AllZones,
        name: "1. All Zones (Any Role)",
        min_exact_cards: 9854,
        max_disagreed_cards: 164,
        min_tp: 30221,
        max_fn: 154,
        max_fp: 12,
        min_recall_bps: 9949,
        min_precision_bps: 9996,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::SelfRange,
        name: "2. Self Activation Range",
        min_exact_cards: 10013,
        max_disagreed_cards: 5,
        min_tp: 4284,
        max_fn: 1,
        max_fp: 4,
        min_recall_bps: 9997,
        min_precision_bps: 9990,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::AuraScope,
        name: "4. Aura / Floodgate Scope",
        min_exact_cards: 9967,
        max_disagreed_cards: 51,
        min_tp: 2706,
        max_fn: 18,
        max_fp: 33,
        min_recall_bps: 9933,
        min_precision_bps: 9879,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::CostZones,
        name: "5a. Cost Zones",
        min_exact_cards: 10010,
        max_disagreed_cards: 8,
        min_tp: 7636,
        max_fn: 6,
        max_fp: 4,
        min_recall_bps: 9992,
        min_precision_bps: 9994,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::TargetZones,
        name: "5b. Target Zones",
        min_exact_cards: 10003,
        max_disagreed_cards: 15,
        min_tp: 4451,
        max_fn: 11,
        max_fp: 4,
        min_recall_bps: 9975,
        min_precision_bps: 9991,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::TargetController,
        name: "5c. Target Controller",
        min_exact_cards: 9985,
        max_disagreed_cards: 33,
        min_tp: 4420,
        max_fn: 27,
        max_fp: 16,
        min_recall_bps: 9939,
        min_precision_bps: 9963,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::ResFrom,
        name: "6a. Resolution From Zones",
        min_exact_cards: 9930,
        max_disagreed_cards: 88,
        min_tp: 16002,
        max_fn: 52,
        max_fp: 37,
        min_recall_bps: 9967,
        min_precision_bps: 9976,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::ResTo,
        name: "6b. Resolution To Zones",
        min_exact_cards: 9955,
        max_disagreed_cards: 63,
        min_tp: 14386,
        max_fn: 44,
        max_fp: 19,
        min_recall_bps: 9969,
        min_precision_bps: 9986,
    },
    LuaDimensionWatermark {
        dim: LuaZoneDim::DirectedEdges,
        name: "6c. Directed Transitions",
        min_exact_cards: 9932,
        max_disagreed_cards: 86,
        min_tp: 21292,
        max_fn: 47,
        max_fp: 48,
        min_recall_bps: 9977,
        min_precision_bps: 9977,
    },
];

pub const LUA_ZONE_ITEM_WATERMARKS: [LuaItemWatermark; 48] = [
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "Hand",
        label: "AllZones::Hand",
        min_tp: 5678,
        max_fn: 4,
        max_fp: 1,
        min_recall_bps: 9992,
        min_precision_bps: 9998,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "Deck",
        label: "AllZones::Deck",
        min_tp: 4135,
        max_fn: 6,
        max_fp: 1,
        min_recall_bps: 9985,
        min_precision_bps: 9997,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "ExtraDeck",
        label: "AllZones::ExtraDeck",
        min_tp: 1373,
        max_fn: 3,
        max_fp: 1,
        min_recall_bps: 9978,
        min_precision_bps: 9992,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "GY",
        label: "AllZones::GY",
        min_tp: 7075,
        max_fn: 18,
        max_fp: 4,
        min_recall_bps: 9974,
        min_precision_bps: 9994,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "Banished",
        label: "AllZones::Banished",
        min_tp: 2460,
        max_fn: 1,
        max_fp: 0,
        min_recall_bps: 9995,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "OnField",
        label: "AllZones::OnField",
        min_tp: 8831,
        max_fn: 122,
        max_fp: 5,
        min_recall_bps: 9863,
        min_precision_bps: 9994,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AllZones,
        item_key: "XyzMaterial",
        label: "AllZones::XyzMaterial",
        min_tp: 669,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::SelfRange,
        item_key: "Hand",
        label: "SelfRange::Hand",
        min_tp: 1862,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::SelfRange,
        item_key: "GY",
        label: "SelfRange::GY",
        min_tp: 2271,
        max_fn: 1,
        max_fp: 4,
        min_recall_bps: 9995,
        min_precision_bps: 9982,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::SelfRange,
        item_key: "Banished",
        label: "SelfRange::Banished",
        min_tp: 151,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "Hand",
        label: "AuraScope::Hand",
        min_tp: 59,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "Deck",
        label: "AuraScope::Deck",
        min_tp: 25,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "ExtraDeck",
        label: "AuraScope::ExtraDeck",
        min_tp: 310,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "GY",
        label: "AuraScope::GY",
        min_tp: 137,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "Banished",
        label: "AuraScope::Banished",
        min_tp: 39,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "OnField",
        label: "AuraScope::OnField",
        min_tp: 2136,
        max_fn: 18,
        max_fp: 33,
        min_recall_bps: 9916,
        min_precision_bps: 9847,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::AuraScope,
        item_key: "XyzMaterial",
        label: "AuraScope::XyzMaterial",
        min_tp: 0,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "Hand",
        label: "CostZones::Hand",
        min_tp: 1276,
        max_fn: 3,
        max_fp: 0,
        min_recall_bps: 9976,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "Deck",
        label: "CostZones::Deck",
        min_tp: 193,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "ExtraDeck",
        label: "CostZones::ExtraDeck",
        min_tp: 80,
        max_fn: 0,
        max_fp: 1,
        min_recall_bps: 10000,
        min_precision_bps: 9876,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "GY",
        label: "CostZones::GY",
        min_tp: 3078,
        max_fn: 2,
        max_fp: 0,
        min_recall_bps: 9993,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "Banished",
        label: "CostZones::Banished",
        min_tp: 1196,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "OnField",
        label: "CostZones::OnField",
        min_tp: 1378,
        max_fn: 1,
        max_fp: 3,
        min_recall_bps: 9992,
        min_precision_bps: 9978,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::CostZones,
        item_key: "XyzMaterial",
        label: "CostZones::XyzMaterial",
        min_tp: 435,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "Hand",
        label: "TargetZones::Hand",
        min_tp: 0,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "Deck",
        label: "TargetZones::Deck",
        min_tp: 0,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "ExtraDeck",
        label: "TargetZones::ExtraDeck",
        min_tp: 0,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "GY",
        label: "TargetZones::GY",
        min_tp: 1369,
        max_fn: 0,
        max_fp: 1,
        min_recall_bps: 10000,
        min_precision_bps: 9992,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "Banished",
        label: "TargetZones::Banished",
        min_tp: 257,
        max_fn: 1,
        max_fp: 0,
        min_recall_bps: 9961,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "OnField",
        label: "TargetZones::OnField",
        min_tp: 2825,
        max_fn: 10,
        max_fp: 3,
        min_recall_bps: 9964,
        min_precision_bps: 9989,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetZones,
        item_key: "XyzMaterial",
        label: "TargetZones::XyzMaterial",
        min_tp: 0,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetController,
        item_key: "SelfControl",
        label: "TargetController::SelfControl",
        min_tp: 2351,
        max_fn: 11,
        max_fp: 3,
        min_recall_bps: 9953,
        min_precision_bps: 9987,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetController,
        item_key: "OpponentControl",
        label: "TargetController::OpponentControl",
        min_tp: 1070,
        max_fn: 4,
        max_fp: 2,
        min_recall_bps: 9962,
        min_precision_bps: 9981,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::TargetController,
        item_key: "Either",
        label: "TargetController::Either",
        min_tp: 999,
        max_fn: 12,
        max_fp: 11,
        min_recall_bps: 9881,
        min_precision_bps: 9891,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "Hand",
        label: "ResFrom::Hand",
        min_tp: 3240,
        max_fn: 3,
        max_fp: 3,
        min_recall_bps: 9990,
        min_precision_bps: 9990,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "Deck",
        label: "ResFrom::Deck",
        min_tp: 3727,
        max_fn: 1,
        max_fp: 0,
        min_recall_bps: 9997,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "ExtraDeck",
        label: "ResFrom::ExtraDeck",
        min_tp: 974,
        max_fn: 2,
        max_fp: 0,
        min_recall_bps: 9979,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "GY",
        label: "ResFrom::GY",
        min_tp: 3103,
        max_fn: 4,
        max_fp: 2,
        min_recall_bps: 9987,
        min_precision_bps: 9993,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "Banished",
        label: "ResFrom::Banished",
        min_tp: 587,
        max_fn: 3,
        max_fp: 23,
        min_recall_bps: 9949,
        min_precision_bps: 9622,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "OnField",
        label: "ResFrom::OnField",
        min_tp: 4262,
        max_fn: 39,
        max_fp: 9,
        min_recall_bps: 9909,
        min_precision_bps: 9978,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResFrom,
        item_key: "XyzMaterial",
        label: "ResFrom::XyzMaterial",
        min_tp: 109,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "Hand",
        label: "ResTo::Hand",
        min_tp: 3106,
        max_fn: 0,
        max_fp: 4,
        min_recall_bps: 10000,
        min_precision_bps: 9987,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "Deck",
        label: "ResTo::Deck",
        min_tp: 708,
        max_fn: 1,
        max_fp: 0,
        min_recall_bps: 9985,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "ExtraDeck",
        label: "ResTo::ExtraDeck",
        min_tp: 145,
        max_fn: 0,
        max_fp: 1,
        min_recall_bps: 10000,
        min_precision_bps: 9931,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "GY",
        label: "ResTo::GY",
        min_tp: 3423,
        max_fn: 37,
        max_fp: 3,
        min_recall_bps: 9893,
        min_precision_bps: 9991,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "Banished",
        label: "ResTo::Banished",
        min_tp: 1060,
        max_fn: 1,
        max_fp: 0,
        min_recall_bps: 9990,
        min_precision_bps: 10000,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "OnField",
        label: "ResTo::OnField",
        min_tp: 5726,
        max_fn: 5,
        max_fp: 11,
        min_recall_bps: 9991,
        min_precision_bps: 9980,
    },
    LuaItemWatermark {
        dim: LuaZoneDim::ResTo,
        item_key: "XyzMaterial",
        label: "ResTo::XyzMaterial",
        min_tp: 218,
        max_fn: 0,
        max_fp: 0,
        min_recall_bps: 10000,
        min_precision_bps: 10000,
    },
];
