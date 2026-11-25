use crate::components::duel_board_aura::{
    extract_board_aura_state, extract_modal_branch_group, layout_board_aura_overlays,
    pre_reserve_aura_vfx_obstacles, render_aura_foreground_svg, render_aura_underlay_svg,
    AuraZoneMood, BoardAuraGeometry, BoardAuraState, ModalBranchGroup, ModalBranchMode,
};
use crate::components::psct_inspector::{deck_zone_scope_for_visual_step, AnnotatedTextSliceView};
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::gist::CardGist;
use ygo_psct_core::types::{
    AffectedItemClass, Block, CardDocument, CardType, ConjunctionKind, NegateScope, SummonMechanic,
    TargetController,
};
use ygo_psct_core::visualizer::{
    build_conjunction_playback_frames, ActionKind, CountSpec, DeclarationKind, DuelPhase, DuelZone,
    LpAmountSpec, MoveReason, StepTiming, SubActionDetail, VisualStep,
};

pub use ygo_psct_core::visualizer::is_xyz_material_active;

pub const PLAYMAT_WIDTH: i32 = 720;
pub const PLAYMAT_HEIGHT: i32 = 680;
pub const PLAYMAT_CENTER_X: i32 = 360;
pub const PLAYMAT_CENTER_Y: i32 = 340;

/// Unified vertical portrait card slot dimensions (`w < h`) shared by Main Monster Zones,
/// Spell & Trap Zones, and Extra Monster Zones.
pub const CARD_SLOT_W: i32 = 58;
pub const CARD_SLOT_H: i32 = 70;

/// Inner horizontal Defense-position reticle inside Monster Zone and EMZ slots (`w > h`).
pub const DEF_RETICLE_W: i32 = 48;
pub const DEF_RETICLE_H: i32 = 34;

/// Vertical portrait card dimensions (`w < h`) inside the 5 single-card flank zones (`ExtraDeck`, `Field`, `Deck`, `GY`, `Banished`).
pub const FLANK_CARD_W: i32 = 44;
pub const FLANK_CARD_H: i32 = 60;

/// Vertical portrait card dimensions (`w < h`) in the overlapping fanned Hand dock.
pub const HAND_CARD_W: i32 = 32;
pub const HAND_CARD_H: i32 = 46;

/// Horizontal centers of the 5 card slots (Columns 1..5: MMZ 1..5, S/T 1..5) on `BoardSide::Player`.
pub const PLAYER_5SLOT_X: [i32; 5] = [177, 269, 360, 451, 543];

/// Controller side on the 2-player Yu-Gi-Oh! tactical playmat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoardSide {
    Player,
    Opponent,
}

impl BoardSide {
    pub const ALL: [BoardSide; 2] = [BoardSide::Player, BoardSide::Opponent];

    #[inline]
    pub const fn id_prefix(self) -> &'static str {
        match self {
            BoardSide::Player => "player",
            BoardSide::Opponent => "opp",
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            BoardSide::Player => "YOU",
            BoardSide::Opponent => "OPPONENT",
        }
    }

    #[inline]
    pub const fn mirrored(self) -> Self {
        match self {
            BoardSide::Player => BoardSide::Opponent,
            BoardSide::Opponent => BoardSide::Player,
        }
    }
}

/// Composite 2-player zone address `(BoardSide, DuelZone)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoardZoneKey {
    pub side: BoardSide,
    pub zone: DuelZone,
}

impl BoardZoneKey {
    #[inline]
    pub const fn new(side: BoardSide, zone: DuelZone) -> Self {
        Self { side, zone }
    }

    #[inline]
    pub const fn mirrored(self) -> Self {
        Self {
            side: self.side.mirrored(),
            zone: self.zone,
        }
    }
}

/// Shared center Extra Monster Zone (EMZ) geometry straddling the center line (`y = 340`),
/// aligned with Column 2 (`cx = 269`) and Column 4 (`cx = 451`) using the exact same portrait
/// slot dimensions (`CARD_SLOT_W × CARD_SLOT_H`) as the Main Monster Zone slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmzSlotSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub cx: i32,
    pub cy: i32,
}

pub const EMZ_SLOTS: [EmzSlotSpec; 2] = [
    EmzSlotSpec {
        id: "emz-left",
        label: "EMZ",
        x: PLAYER_5SLOT_X[1] - CARD_SLOT_W / 2,
        y: PLAYMAT_CENTER_Y - CARD_SLOT_H / 2,
        w: CARD_SLOT_W,
        h: CARD_SLOT_H,
        cx: PLAYER_5SLOT_X[1],
        cy: PLAYMAT_CENTER_Y,
    },
    EmzSlotSpec {
        id: "emz-right",
        label: "EMZ",
        x: PLAYER_5SLOT_X[3] - CARD_SLOT_W / 2,
        y: PLAYMAT_CENTER_Y - CARD_SLOT_H / 2,
        w: CARD_SLOT_W,
        h: CARD_SLOT_H,
        cx: PLAYER_5SLOT_X[3],
        cy: PLAYMAT_CENTER_Y,
    },
];

/// Center-corridor floating **Chain Link / Activated Card** (`Any Zone`) node for unrestricted
/// activation negates (e.g., omni-negates responding to cards/effects activated from Field, Hand,
/// GY, or Banished). Sits cleanly in the 124×108 px corridor between `EMZ Left` (`x..298`) and
/// `EMZ Right` (`422..`), and between `OPP MZ` (`..286`) and `PLAYER MZ` (`394..`).
pub const CHAIN_LINK_NODE_CX: i32 = PLAYMAT_CENTER_X;
pub const CHAIN_LINK_NODE_CY: i32 = PLAYMAT_CENTER_Y;
pub const CHAIN_LINK_NODE_W: i32 = 104;
pub const CHAIN_LINK_NODE_H: i32 = 88;
pub const CHAIN_LINK_NODE_X: i32 = CHAIN_LINK_NODE_CX - CHAIN_LINK_NODE_W / 2;
pub const CHAIN_LINK_NODE_Y: i32 = CHAIN_LINK_NODE_CY - CHAIN_LINK_NODE_H / 2;

/// Geometry for a corner HUD rail panel (Player LP, Opponent LP, or Turn/Phase Strip)
/// positioned cleanly in the open corners flanking the Hand docks (`y = 14..80` and `y = 600..666`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudPanelSpec {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub cx: i32,
    pub cy: i32,
    /// Rim port where animated LP projectiles/siphons/lances attach cleanly.
    pub port_x: i32,
    pub port_y: i32,
}

/// Player LP HUD Rail in the bottom-left corner (below Extra Deck, left of Hand).
pub const PLAYER_LP_HUD: HudPanelSpec = HudPanelSpec {
    x: 22,
    y: 600,
    w: 186,
    h: 66,
    cx: 115,
    cy: 633,
    port_x: 115,
    port_y: 600,
};

/// Opponent LP HUD Rail in the top-right corner (exact 180° point-symmetric mirror of `PLAYER_LP_HUD`).
pub const OPP_LP_HUD: HudPanelSpec = HudPanelSpec {
    x: PLAYMAT_WIDTH - 22 - 186,
    y: PLAYMAT_HEIGHT - 600 - 66,
    w: 186,
    h: 66,
    cx: PLAYMAT_WIDTH - 115,
    cy: PLAYMAT_HEIGHT - 633,
    port_x: PLAYMAT_WIDTH - 115,
    port_y: (PLAYMAT_HEIGHT - 600 - 66) + 66,
};

/// Compact 6-phase Turn / Phase Strip (`DP · SP · MP1 · BP · MP2 · EP`) in the bottom-right corner
/// directly below Player Deck and right of Player Hand.
pub const PHASE_STRIP_HUD: HudPanelSpec = HudPanelSpec {
    x: 512,
    y: 600,
    w: 186,
    h: 66,
    cx: 605,
    cy: 633,
    port_x: 605,
    port_y: 600,
};

#[inline]
pub const fn lp_hud_spec(side: BoardSide) -> HudPanelSpec {
    match side {
        BoardSide::Player => PLAYER_LP_HUD,
        BoardSide::Opponent => OPP_LP_HUD,
    }
}

/// Horizontal center of each phase pill (`DP`, `SP`, `MP1`, `BP`, `MP2`, `EP`) inside `PHASE_STRIP_HUD`.
#[inline]
pub const fn phase_pill_cx(phase: DuelPhase) -> i32 {
    const PILL_CX: [i32; 6] = [532, 561, 590, 619, 648, 677];
    PILL_CX[phase.index()]
}

/// Visual routing channel for a `VisualStep` so player-level LP actions, combat-to-LP mechanics,
/// tabletop Center-Stage actions, and Turn/Phase manipulations never fall back to bogus MZ+S/T pulses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LpRailVisualKind {
    Burn,
    Reflect,
    Heal,
    PayCost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatLpVisualKind {
    DirectAttack,
    PiercingDamage,
    PreventDamage,
    DoubleDamage,
    HalveDamage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterStageWidgetKind {
    CoinToss,
    DiceRoll,
    Declaration(DeclarationKind),
    WinDuel {
        turn_countdown: Option<u8>,
        winner: BoardSide,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseStripTarget {
    Player,
    Opponent,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseStripVisualKind {
    SkipPhase {
        target_phase: Option<DuelPhase>,
        skips_whole_turn: bool,
        affected_players: PhaseStripTarget,
    },
    EndBattlePhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepVisualChannel {
    ZoneBoard,
    LpRail(LpRailVisualKind),
    CombatToLp(CombatLpVisualKind),
    CenterStage(CenterStageWidgetKind),
    PhaseStrip(PhaseStripVisualKind),
}

/// Mechanic-specific animated in-slot visual rendered directly inside a target card slot
/// (replacing the legacy uniform dashed `PulseIndicator` circle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InSlotVisualKind {
    // 1. ChangeStat (all 7 SubActionDetails)
    StatGain,
    StatLose,
    StatSetZero,
    StatDouble,
    StatHalve,
    StatSwitch,
    StatBecome,
    // 2. ChangePosition (all 5 SubActionDetails)
    PosToDefense,
    PosToAttack,
    PosSwitch,
    PosFlipFaceDown,
    PosFlipFaceUp,
    // 3. ChangeLevelRankScale (Monster Level/Rank vs Pendulum Scale on S/T slots 1 & 5)
    LevelIncrease,
    LevelDecrease,
    LevelModulate,
    PendulumScaleIncrease,
    PendulumScaleDecrease,
    PendulumScaleModulate,
    // 4. CounterAction (drop / lift / scatter mini-arcs)
    CounterPlace,
    CounterRemove,
    CounterDistribute,
    // 5. Monster-Side BattleModifier
    BattleMultiAttack,
    BattleRedirectOrLock,
    BattleDefAttack { apply_def: bool },
    BattleGeneric,
    // 6. CopyOrChangeProperty
    CopyEffect,
    PropChangeAttrOrRace,
    PropBecomeName,
    PropTreatAsTuner,
    PropMaterialExtension,
    PropTrapMonsterShimmer,
    // 7. Reveal / Look / Excavate
    InfoLookScan,
    InfoRevealFan,
    InfoExcavateFan,
    // 8. Target & Negate (non-Chain-Link + Chain-Link)
    TargetCrosshair,
    NegateAttack,
    NegateSummon,
    NegateOnBoard,
    NegateGySeal,
    NegateColumnBeam,
    NegateChainLink,
    // Fallback for any other in-place rule / generic zone action
    GenericPulse,
}

impl InSlotVisualKind {
    #[inline]
    pub const fn id_slug(self) -> &'static str {
        match self {
            InSlotVisualKind::StatGain => "stat-gain",
            InSlotVisualKind::StatLose => "stat-lose",
            InSlotVisualKind::StatSetZero => "stat-set-zero",
            InSlotVisualKind::StatDouble => "stat-double",
            InSlotVisualKind::StatHalve => "stat-halve",
            InSlotVisualKind::StatSwitch => "stat-switch",
            InSlotVisualKind::StatBecome => "stat-become",
            InSlotVisualKind::PosToDefense => "pos-to-def",
            InSlotVisualKind::PosToAttack => "pos-to-atk",
            InSlotVisualKind::PosSwitch => "pos-switch",
            InSlotVisualKind::PosFlipFaceDown => "pos-flip-down",
            InSlotVisualKind::PosFlipFaceUp => "pos-flip-up",
            InSlotVisualKind::LevelIncrease => "level-inc",
            InSlotVisualKind::LevelDecrease => "level-dec",
            InSlotVisualKind::LevelModulate => "level-mod",
            InSlotVisualKind::PendulumScaleIncrease => "scale-inc",
            InSlotVisualKind::PendulumScaleDecrease => "scale-dec",
            InSlotVisualKind::PendulumScaleModulate => "scale-mod",
            InSlotVisualKind::CounterPlace => "counter-place",
            InSlotVisualKind::CounterRemove => "counter-remove",
            InSlotVisualKind::CounterDistribute => "counter-distribute",
            InSlotVisualKind::BattleMultiAttack => "battle-multi-atk",
            InSlotVisualKind::BattleRedirectOrLock => "battle-redirect-lock",
            InSlotVisualKind::BattleDefAttack { apply_def: true } => "battle-def-atk-apply",
            InSlotVisualKind::BattleDefAttack { apply_def: false } => "battle-def-atk",
            InSlotVisualKind::BattleGeneric => "battle-generic",
            InSlotVisualKind::CopyEffect => "prop-copy-effect",
            InSlotVisualKind::PropChangeAttrOrRace => "prop-attr-race",
            InSlotVisualKind::PropBecomeName => "prop-become-name",
            InSlotVisualKind::PropTreatAsTuner => "prop-tuner",
            InSlotVisualKind::PropMaterialExtension => "prop-material-ext",
            InSlotVisualKind::PropTrapMonsterShimmer => "prop-trap-monster",
            InSlotVisualKind::InfoLookScan => "info-look-scan",
            InSlotVisualKind::InfoRevealFan => "info-reveal-fan",
            InSlotVisualKind::InfoExcavateFan => "info-excavate-fan",
            InSlotVisualKind::TargetCrosshair => "target-crosshair",
            InSlotVisualKind::NegateAttack => "negate-attack",
            InSlotVisualKind::NegateSummon => "negate-summon",
            InSlotVisualKind::NegateOnBoard => "negate-on-board",
            InSlotVisualKind::NegateGySeal => "negate-gy-seal",
            InSlotVisualKind::NegateColumnBeam => "negate-column-beam",
            InSlotVisualKind::NegateChainLink => "negate-chain-link",
            InSlotVisualKind::GenericPulse => "generic-pulse",
        }
    }

    #[inline]
    pub const fn accent_color(self, is_cost_or_target: bool) -> &'static str {
        match self {
            InSlotVisualKind::StatGain => "#10B981",
            InSlotVisualKind::StatLose | InSlotVisualKind::StatSetZero => "#F43F5E",
            InSlotVisualKind::StatDouble => "#FBBF24",
            InSlotVisualKind::StatHalve => "#FB923C",
            InSlotVisualKind::StatSwitch => "#38BDF8",
            InSlotVisualKind::StatBecome => "#A78BFA",
            InSlotVisualKind::PosToDefense => "#38BDF8",
            InSlotVisualKind::PosToAttack => "#F59E0B",
            InSlotVisualKind::PosSwitch => "#38BDF8",
            InSlotVisualKind::PosFlipFaceDown => "#818CF8",
            InSlotVisualKind::PosFlipFaceUp => "#FACC15",
            InSlotVisualKind::LevelIncrease | InSlotVisualKind::LevelModulate => "#FACC15",
            InSlotVisualKind::LevelDecrease => "#FB923C",
            InSlotVisualKind::PendulumScaleIncrease
            | InSlotVisualKind::PendulumScaleDecrease
            | InSlotVisualKind::PendulumScaleModulate => "#38BDF8",
            InSlotVisualKind::CounterPlace | InSlotVisualKind::CounterDistribute => "#2DD4BF",
            InSlotVisualKind::CounterRemove => "#F59E0B",
            InSlotVisualKind::BattleMultiAttack | InSlotVisualKind::BattleGeneric => "#FB923C",
            InSlotVisualKind::BattleRedirectOrLock => "#F59E0B",
            InSlotVisualKind::BattleDefAttack { .. } => "#38BDF8",
            InSlotVisualKind::CopyEffect => "#C084FC",
            InSlotVisualKind::PropChangeAttrOrRace => "#2DD4BF",
            InSlotVisualKind::PropBecomeName => "#A78BFA",
            InSlotVisualKind::PropTreatAsTuner => "#34D399",
            InSlotVisualKind::PropMaterialExtension => "#818CF8",
            InSlotVisualKind::PropTrapMonsterShimmer => "#EC4899",
            InSlotVisualKind::InfoLookScan => "#22D3EE",
            InSlotVisualKind::InfoRevealFan => "#FACC15",
            InSlotVisualKind::InfoExcavateFan => "#38BDF8",
            InSlotVisualKind::TargetCrosshair => "#F59E0B",
            InSlotVisualKind::NegateAttack
            | InSlotVisualKind::NegateSummon
            | InSlotVisualKind::NegateOnBoard
            | InSlotVisualKind::NegateColumnBeam => "#F43F5E",
            InSlotVisualKind::NegateGySeal => "#C084FC",
            InSlotVisualKind::NegateChainLink => "#A78BFA",
            InSlotVisualKind::GenericPulse => {
                if is_cost_or_target {
                    "#F59E0B"
                } else {
                    "#38BDF8"
                }
            }
        }
    }

    #[inline]
    pub const fn is_pendulum_scale(self) -> bool {
        matches!(
            self,
            InSlotVisualKind::PendulumScaleIncrease
                | InSlotVisualKind::PendulumScaleDecrease
                | InSlotVisualKind::PendulumScaleModulate
        )
    }
}

/// Mechanic-specific visual archetype for card-movement `ArcTransition` trajectories on the 2D Duel Board.
/// Strictly derived from structured `VisualStep` fields (`MoveReason`, `SubActionDetail`, `SummonMechanic`,
/// `AffectedItemClass`, `DuelZone`) without any string matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionVisualKind {
    Destroy,
    Banish,
    BanishTemp,
    Tribute,
    Discard,
    Send,
    ReturnBounce,
    ReturnSpin,
    DeckStackTop,
    DeckStackBottom,
    Draw,
    SearchAdd,
    SetCard,
    Equip,
    XyzAttach,
    XyzDetach,
    MoveColumn,
    PlaceFieldZone,
    PlacePendulum,
    AddExtraFaceUp,
    ControlChange,
    NormalSummon,
    SpecialSummon(SummonMechanic),
}

impl TransitionVisualKind {
    #[inline]
    pub const fn id_slug(self) -> &'static str {
        match self {
            Self::Destroy => "destroy",
            Self::Banish => "banish",
            Self::BanishTemp => "banish-temp",
            Self::Tribute => "tribute",
            Self::Discard => "discard",
            Self::Send => "send",
            Self::ReturnBounce => "return-bounce",
            Self::ReturnSpin => "return-spin",
            Self::DeckStackTop => "deck-top",
            Self::DeckStackBottom => "deck-bottom",
            Self::Draw => "draw",
            Self::SearchAdd => "search-add",
            Self::SetCard => "set-card",
            Self::Equip => "equip",
            Self::XyzAttach => "xyz-attach",
            Self::XyzDetach => "xyz-detach",
            Self::MoveColumn => "move-column",
            Self::PlaceFieldZone => "place-field",
            Self::PlacePendulum => "place-pendulum",
            Self::AddExtraFaceUp => "extra-faceup",
            Self::ControlChange => "control-change",
            Self::NormalSummon => "normal-summon",
            Self::SpecialSummon(SummonMechanic::Fusion) => "summon-fusion",
            Self::SpecialSummon(SummonMechanic::Synchro) => "summon-synchro",
            Self::SpecialSummon(SummonMechanic::Xyz) => "summon-xyz",
            Self::SpecialSummon(SummonMechanic::Link) => "summon-link",
            Self::SpecialSummon(SummonMechanic::Ritual) => "summon-ritual",
            Self::SpecialSummon(SummonMechanic::Pendulum) => "summon-pendulum",
            Self::SpecialSummon(_) => "summon-standard",
        }
    }

    #[inline]
    pub const fn accent_color(self, is_cost_or_target: bool) -> &'static str {
        match self {
            Self::Destroy => "#F43F5E",
            Self::Banish | Self::BanishTemp => "#A855F7",
            Self::Tribute => "#FBBF24",
            Self::Discard => "#FB923C",
            Self::ReturnBounce => "#2DD4BF",
            Self::ReturnSpin | Self::DeckStackTop | Self::DeckStackBottom => "#818CF8",
            Self::Draw => "#38BDF8",
            Self::SearchAdd => "#22D3EE",
            Self::SetCard => "#94A3B8",
            Self::Equip | Self::PlaceFieldZone => "#34D399",
            Self::XyzAttach => "#C084FC",
            Self::XyzDetach => "#F59E0B",
            Self::MoveColumn => "#38BDF8",
            Self::PlacePendulum | Self::AddExtraFaceUp => "#2DD4BF",
            Self::ControlChange => "#EC4899",
            Self::NormalSummon => "#F59E0B",
            Self::SpecialSummon(SummonMechanic::Fusion) => "#C084FC",
            Self::SpecialSummon(SummonMechanic::Synchro) => "#E2E8F0",
            Self::SpecialSummon(SummonMechanic::Xyz) => "#FACC15",
            Self::SpecialSummon(SummonMechanic::Link) => "#38BDF8",
            Self::SpecialSummon(SummonMechanic::Ritual) => "#3B82F6",
            Self::SpecialSummon(SummonMechanic::Pendulum) => "#2DD4BF",
            Self::SpecialSummon(_) | Self::Send => {
                if is_cost_or_target {
                    "#F59E0B"
                } else {
                    "#38BDF8"
                }
            }
        }
    }

    #[inline]
    pub const fn marker_url(self, is_cost_or_target: bool) -> &'static str {
        match self {
            Self::Destroy => "url(#arrow-burn)",
            Self::Banish | Self::BanishTemp => "url(#arrow-banish)",
            Self::Tribute => "url(#arrow-tribute)",
            Self::Discard => "url(#arrow-double)",
            Self::ReturnBounce | Self::PlacePendulum | Self::AddExtraFaceUp => "url(#arrow-bounce)",
            Self::ReturnSpin | Self::DeckStackTop | Self::DeckStackBottom => "url(#arrow-halve)",
            Self::Equip | Self::PlaceFieldZone => "url(#arrow-equip)",
            Self::XyzAttach => "url(#arrow-reflect)",
            Self::XyzDetach | Self::NormalSummon => "url(#arrow-cost)",
            Self::SpecialSummon(SummonMechanic::Fusion) => "url(#arrow-fusion)",
            Self::SpecialSummon(SummonMechanic::Synchro) => "url(#arrow-synchro)",
            Self::SpecialSummon(SummonMechanic::Xyz) => "url(#arrow-xyz)",
            Self::SpecialSummon(SummonMechanic::Ritual) => "url(#arrow-ritual)",
            Self::SpecialSummon(SummonMechanic::Pendulum) => "url(#arrow-bounce)",
            Self::ControlChange => "url(#arrow-burn)",
            _ => {
                if is_cost_or_target {
                    "url(#arrow-cost)"
                } else {
                    "url(#arrow-effect)"
                }
            }
        }
    }

    #[inline]
    pub const fn card_frame_colors(self, is_cost_or_target: bool) -> (&'static str, &'static str) {
        match self {
            Self::SpecialSummon(SummonMechanic::Fusion) => ("#581C87", "#E9D5FF"),
            Self::SpecialSummon(SummonMechanic::Synchro) => ("#E2E8F0", "#0F172A"),
            Self::SpecialSummon(SummonMechanic::Xyz) => ("#18181B", "#FACC15"),
            Self::SpecialSummon(SummonMechanic::Link) => ("#0369A1", "#BAE6FD"),
            Self::SpecialSummon(SummonMechanic::Ritual) => ("#1D4ED8", "#BFDBFE"),
            Self::SpecialSummon(SummonMechanic::Pendulum) => ("#0F766E", "#FDE68A"),
            Self::SetCard => ("#1E293B", "#94A3B8"),
            Self::Destroy => ("#9F1239", "#FFE4E6"),
            Self::Banish | Self::BanishTemp => ("#4C1D95", "#DDD6FE"),
            Self::Tribute => ("#92400E", "#FEF08A"),
            Self::Equip | Self::PlaceFieldZone => ("#065F46", "#A7F3D0"),
            Self::XyzAttach | Self::XyzDetach => ("#1E1B4B", "#C084FC"),
            _ => (self.accent_color(is_cost_or_target), "#FFFFFF"),
        }
    }
}

/// Pure structured-IR classifier mapping a transition `VisualStep` + destination zone into its
/// mechanic-specific `TransitionVisualKind` (zero string matching).
#[inline]
pub const fn classify_transition_visual(
    step: &VisualStep,
    dst_zone: DuelZone,
) -> TransitionVisualKind {
    match step.sub_detail {
        SubActionDetail::MoveMonsterZone => return TransitionVisualKind::MoveColumn,
        SubActionDetail::PlaceInFieldZone => return TransitionVisualKind::PlaceFieldZone,
        SubActionDetail::PlaceInPendulumZone => return TransitionVisualKind::PlacePendulum,
        SubActionDetail::AddToExtraDeckFaceUp => return TransitionVisualKind::AddExtraFaceUp,
        SubActionDetail::TemporaryBanishUntilEndPhase => return TransitionVisualKind::BanishTemp,
        SubActionDetail::PlaceOnTopOrBottomOfDeck => {
            return if matches!(step.item_class, AffectedItemClass::TopOfDeck) {
                TransitionVisualKind::DeckStackTop
            } else {
                TransitionVisualKind::DeckStackBottom
            };
        }
        SubActionDetail::ShuffleIntoDeck => return TransitionVisualKind::ReturnSpin,
        _ => {}
    }
    if matches!(step.action, ActionKind::ChangeControl) {
        return TransitionVisualKind::ControlChange;
    }
    if matches!(step.to_zone, Some(DuelZone::XyzMaterial)) {
        return TransitionVisualKind::XyzAttach;
    }
    match step.move_reason {
        Some(MoveReason::Destroy) => TransitionVisualKind::Destroy,
        Some(MoveReason::Banish) => TransitionVisualKind::Banish,
        Some(MoveReason::Tribute) => TransitionVisualKind::Tribute,
        Some(MoveReason::Discard) => TransitionVisualKind::Discard,
        Some(MoveReason::Draw) => TransitionVisualKind::Draw,
        Some(MoveReason::AddToHand) => TransitionVisualKind::SearchAdd,
        Some(MoveReason::Return) => {
            if matches!(dst_zone, DuelZone::Deck) {
                TransitionVisualKind::ReturnSpin
            } else {
                TransitionVisualKind::ReturnBounce
            }
        }
        Some(MoveReason::Set) => TransitionVisualKind::SetCard,
        Some(MoveReason::Equip) => TransitionVisualKind::Equip,
        Some(MoveReason::Attach) => TransitionVisualKind::XyzAttach,
        Some(MoveReason::Detach) => TransitionVisualKind::XyzDetach,
        Some(MoveReason::NormalSummon) => TransitionVisualKind::NormalSummon,
        Some(MoveReason::SpecialSummon) => {
            TransitionVisualKind::SpecialSummon(step.summon_mechanic)
        }
        Some(MoveReason::Send) => {
            if matches!(dst_zone, DuelZone::Deck) {
                if matches!(step.item_class, AffectedItemClass::TopOfDeck) {
                    TransitionVisualKind::DeckStackTop
                } else {
                    TransitionVisualKind::DeckStackBottom
                }
            } else {
                TransitionVisualKind::Send
            }
        }
        _ => TransitionVisualKind::Send,
    }
}

/// Returns the canonical 180° point-symmetric EMZ slot index for `side`:
/// - `BoardSide::Player` → `0` (`EMZ Left`, `cx = 269, cy = 340`)
/// - `BoardSide::Opponent` → `1` (`EMZ Right`, `cx = 451, cy = 340`, exact 180° mirror of `EMZ Left`)
#[inline]
pub const fn emz_slot_for_side(side: BoardSide) -> usize {
    match side {
        BoardSide::Player => 0,
        BoardSide::Opponent => 1,
    }
}

/// Returns 180° point-symmetric origin and destination MMZ slot centers for `SubActionDetail::MoveMonsterZone`
/// (`Col 3 -> Col 4` on Player; mirrored `Col 3 -> Col 2` on Opponent).
#[inline]
pub const fn move_monster_column_pair(side: BoardSide) -> ((i32, i32), (i32, i32)) {
    let cy = board_zone_spec(side, DuelZone::MonsterZone).slot_cy;
    match side {
        BoardSide::Player => ((PLAYER_5SLOT_X[2], cy), (PLAYER_5SLOT_X[3], cy)),
        BoardSide::Opponent => (
            (PLAYMAT_WIDTH - PLAYER_5SLOT_X[2], cy),
            (PLAYMAT_WIDTH - PLAYER_5SLOT_X[3], cy),
        ),
    }
}

/// Returns 180° point-symmetric adjacent MonsterZone slot centers for same-zone Xyz Attach
/// (`Col 2 -> Col 3` on Player; mirrored `Col 4 -> Col 3` on Opponent).
#[inline]
pub const fn xyz_attach_same_zone_pair(side: BoardSide) -> ((i32, i32), (i32, i32)) {
    let cy = board_zone_spec(side, DuelZone::MonsterZone).slot_cy;
    match side {
        BoardSide::Player => ((PLAYER_5SLOT_X[1], cy), (PLAYER_5SLOT_X[2], cy)),
        BoardSide::Opponent => (
            (PLAYMAT_WIDTH - PLAYER_5SLOT_X[1], cy),
            (PLAYMAT_WIDTH - PLAYER_5SLOT_X[2], cy),
        ),
    }
}

/// Resolves the shared Xyz overlay stack center `(cx, cy)` for an `XyzAttach` transition targeting
/// `dst_key`. When the step also contains a same-zone `(dst_key, dst_key)` attach, cross-zone
/// transitions converge onto the same-zone stack anchor; otherwise all transitions targeting
/// `(dst_key.side, DuelZone::MonsterZone)` within the step share a single resolved slot port.
#[inline]
fn resolve_xyz_attach_stack_center(
    route: &StepZoneRoute,
    dst_key: BoardZoneKey,
    dst_slot: usize,
    dst_total: usize,
) -> (i32, i32) {
    if route.transitions.contains(&(dst_key, dst_key)) {
        xyz_attach_same_zone_pair(dst_key.side).1
    } else {
        resolve_zone_port(dst_key.side, dst_key.zone, dst_slot, dst_total)
    }
}

/// Returns 180° point-symmetric MonsterZone slot centers for Token materialization matching `count`.
pub fn token_spawn_slot_centers(side: BoardSide, count: CountSpec) -> Vec<(i32, i32)> {
    let cy = board_zone_spec(side, DuelZone::MonsterZone).slot_cy;
    let player_xs: &[i32] = match count {
        CountSpec::Exact(1) | CountSpec::UpTo(1) => &[PLAYER_5SLOT_X[2]],
        CountSpec::Exact(2) | CountSpec::UpTo(2) => &[PLAYER_5SLOT_X[1], PLAYER_5SLOT_X[3]],
        CountSpec::Exact(3) | CountSpec::UpTo(3) | CountSpec::Variable => {
            &[PLAYER_5SLOT_X[1], PLAYER_5SLOT_X[2], PLAYER_5SLOT_X[3]]
        }
        CountSpec::Exact(4) | CountSpec::UpTo(4) => &[
            PLAYER_5SLOT_X[0],
            PLAYER_5SLOT_X[1],
            PLAYER_5SLOT_X[3],
            PLAYER_5SLOT_X[4],
        ],
        CountSpec::Exact(_) | CountSpec::UpTo(_) | CountSpec::All => &PLAYER_5SLOT_X,
    };
    player_xs
        .iter()
        .map(|&px| {
            let x = match side {
                BoardSide::Player => px,
                BoardSide::Opponent => PLAYMAT_WIDTH - px,
            };
            (x, cy)
        })
        .collect()
}

/// Returns the 180° point-symmetric Pendulum Scale S/T slot `(x, y)` for `PlaceInPendulumZone`
/// (`Blue Scale` slot 1 for even index, `Red Scale` slot 5 for odd index).
#[inline]
pub const fn pendulum_place_slot_center(side: BoardSide, slot_idx: usize) -> (i32, i32) {
    let (blue_x, red_x) = pendulum_scale_slot_centers(side);
    let cy = board_zone_spec(side, DuelZone::SpellTrapZone).slot_cy;
    let x = if slot_idx.is_multiple_of(2) {
        blue_x
    } else {
        red_x
    };
    (x, cy)
}

/// Counts the `VisualStep`s emitted by a single `ParsedSentence` without heap allocation.
fn count_sentence_visual_steps(sentence: &ygo_psct_core::types::ParsedSentence) -> usize {
    let mut total = 0usize;
    if let Some(cond) = &sentence.condition {
        total += cond.visual_steps.len();
    }
    if let Some(cost) = &sentence.cost_or_target {
        total += cost.visual_steps.len();
    }
    for sub in &sentence.resolution.sub_clauses {
        total += sub.visual_steps.len();
    }
    total
}

/// Returns `true` when `sentence` emits an `ActionKind::Target` or `ActionKind::Negate` step
/// (e.g., a shared targeting clause before modal `●` bullets like `Tri-Brigade Roar`).
fn sentence_has_shared_target_or_negate(sentence: &ygo_psct_core::types::ParsedSentence) -> bool {
    let has_shared = |steps: &[VisualStep]| {
        steps
            .iter()
            .any(|st| matches!(st.action, ActionKind::Target | ActionKind::Negate))
    };
    sentence
        .condition
        .as_ref()
        .is_some_and(|c| has_shared(&c.visual_steps))
        || sentence
            .cost_or_target
            .as_ref()
            .is_some_and(|c| has_shared(&c.visual_steps))
        || sentence
            .resolution
            .sub_clauses
            .iter()
            .any(|sub| has_shared(&sub.visual_steps))
}

/// Computes the sorted 0-based `VisualStep` start offsets of each independent effect / modal
/// branch in `doc` (matching the exact traversal order of `CardDocument::all_visual_steps()`).
/// Backward context lookups stop at these boundaries so unrelated earlier effects never leak
/// state into later effects.
pub fn collect_effect_step_starts(doc: &CardDocument) -> Rc<[usize]> {
    let mut starts: Vec<usize> = Vec::new();
    let mut cursor = 0usize;
    let mut push_start = |pos: usize| {
        if starts.last().copied() != Some(pos) {
            starts.push(pos);
        }
    };

    for block in doc.all_blocks() {
        match block {
            Block::SummonCondition { visual_steps, .. }
            | Block::InherentSummon { visual_steps, .. } => {
                if !visual_steps.is_empty() {
                    push_start(cursor);
                    cursor += visual_steps.len();
                }
            }
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                let block_start = cursor;
                let mut main_steps = 0usize;
                let mut main_has_shared_target_or_negate = false;
                for s in sentences {
                    let n = count_sentence_visual_steps(s);
                    if n > 0 {
                        if main_steps == 0 || s.condition.is_some() || s.cost_or_target.is_some() {
                            push_start(cursor);
                        }
                        if sentence_has_shared_target_or_negate(s) {
                            main_has_shared_target_or_negate = true;
                        }
                        cursor += n;
                        main_steps += n;
                    }
                }
                for b in bullets {
                    let bn: usize = b.all_sentences().map(count_sentence_visual_steps).sum();
                    if bn > 0 {
                        if !main_has_shared_target_or_negate || cursor == block_start {
                            push_start(cursor);
                        }
                        cursor += bn;
                    }
                }
                for s in trailing_sentences {
                    let n = count_sentence_visual_steps(s);
                    if n > 0 {
                        if cursor == block_start
                            || s.condition.is_some()
                            || s.cost_or_target.is_some()
                        {
                            push_start(cursor);
                        }
                        cursor += n;
                    }
                }
            }
            _ => {}
        }
    }

    Rc::from(starts)
}

#[inline]
fn effect_start_for(starts: &[usize], abs_idx: usize) -> usize {
    let idx = starts.partition_point(|&s| s <= abs_idx);
    if idx == 0 {
        0
    } else {
        starts[idx - 1]
    }
}

/// Counts the leading `VisualStep`s belonging to `doc.pendulum_blocks` (structured `CardDocument` IR)
/// without heap allocation.
pub fn count_pendulum_visual_steps(doc: &CardDocument) -> usize {
    let mut total = 0usize;
    for block in &doc.pendulum_blocks {
        match block {
            Block::SummonCondition { visual_steps, .. }
            | Block::InherentSummon { visual_steps, .. } => {
                total += visual_steps.len();
            }
            Block::NumberedEffect { .. } => {
                for sentence in block.all_sentences() {
                    if let Some(cond) = &sentence.condition {
                        total += cond.visual_steps.len();
                    }
                    if let Some(cost) = &sentence.cost_or_target {
                        total += cost.visual_steps.len();
                    }
                    for sub in &sentence.resolution.sub_clauses {
                        total += sub.visual_steps.len();
                    }
                }
            }
            _ => {}
        }
    }
    total
}

/// Pure structured-IR discriminator deciding whether a `ChangeLevelRankScale` step modulates
/// Pendulum Scale (routing to S/T Scale slots 1 & 5) vs Monster Level/Rank (routing to MonsterZone).
#[inline]
pub fn is_pendulum_scale_step(
    step: &VisualStep,
    in_pendulum_block: bool,
    prior_steps: &[VisualStep],
) -> bool {
    is_pendulum_scale_step_with_prefix(step, in_pendulum_block, prior_steps, &[])
}

#[inline]
fn is_pendulum_scale_step_with_prefix(
    step: &VisualStep,
    in_pendulum_block: bool,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> bool {
    if step.action != ActionKind::ChangeLevelRankScale {
        return false;
    }
    if step.from_zones.contains(&DuelZone::SpellTrapZone)
        || step.item_class == AffectedItemClass::SpellTrap
        || (step.summon_mechanic == SummonMechanic::Pendulum
            && step.item_class != AffectedItemClass::Monster)
    {
        return true;
    }
    if in_pendulum_block && step.item_class != AffectedItemClass::Monster {
        return true;
    }
    if step.is_anaphoric {
        if let Some(prev_target) = active_prefix
            .iter()
            .rev()
            .chain(prior_steps.iter().rev())
            .find(|p| p.action == ActionKind::Target)
        {
            if prev_target.from_zones.contains(&DuelZone::SpellTrapZone)
                || prev_target.item_class == AffectedItemClass::SpellTrap
            {
                return true;
            }
        }
    }
    false
}

/// Returns the `(blue_scale_cx, red_scale_cx)` slot centers for Pendulum Scale slots 1 & 5
/// with exact 180° point-symmetry between Player (Left=Blue 177, Right=Red 543) and Opponent
/// (Right=Blue 543, Left=Red 177).
#[inline]
pub const fn pendulum_scale_slot_centers(side: BoardSide) -> (i32, i32) {
    match side {
        BoardSide::Player => (PLAYER_5SLOT_X[0], PLAYER_5SLOT_X[4]),
        BoardSide::Opponent => (
            PLAYMAT_WIDTH - PLAYER_5SLOT_X[0],
            PLAYMAT_WIDTH - PLAYER_5SLOT_X[4],
        ),
    }
}

/// Computes two distinct scatter landing X-coordinates for `CounterDistribute` mini-arcs.
/// On 5-slot zones (`MonsterZone` / `SpellTrapZone`), outer edge slots (`177` / `543`) scatter
/// inward to two distinct valid neighbor slots so arcs never degenerate into zero-width self-loops.
#[inline]
pub const fn counter_distribute_target_xs(cx: i32, zone: DuelZone) -> (i32, i32) {
    if matches!(zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone) {
        if cx <= PLAYER_5SLOT_X[0] {
            (PLAYER_5SLOT_X[1], PLAYER_5SLOT_X[2])
        } else if cx >= PLAYER_5SLOT_X[4] {
            (PLAYER_5SLOT_X[2], PLAYER_5SLOT_X[3])
        } else {
            let left = if cx - 91 < PLAYER_5SLOT_X[0] {
                PLAYER_5SLOT_X[0]
            } else {
                cx - 91
            };
            let right = if cx + 91 > PLAYER_5SLOT_X[4] {
                PLAYER_5SLOT_X[4]
            } else {
                cx + 91
            };
            (left, right)
        }
    } else {
        (cx - 24, cx + 24)
    }
}

/// Classifies a `VisualStep` into its dedicated rendering channel on the 2D Duel Board.
#[inline]
pub const fn classify_step_visual_channel(step: &VisualStep) -> StepVisualChannel {
    match step.action {
        ActionKind::DamageLP => {
            if matches!(step.sub_detail, SubActionDetail::ReflectDamage) {
                StepVisualChannel::LpRail(LpRailVisualKind::Reflect)
            } else {
                StepVisualChannel::LpRail(LpRailVisualKind::Burn)
            }
        }
        ActionKind::RecoverLP => StepVisualChannel::LpRail(LpRailVisualKind::Heal),
        ActionKind::PayLP => StepVisualChannel::LpRail(LpRailVisualKind::PayCost),
        ActionKind::RollOrCoin => {
            if matches!(step.sub_detail, SubActionDetail::DiceRoll) {
                StepVisualChannel::CenterStage(CenterStageWidgetKind::DiceRoll)
            } else {
                StepVisualChannel::CenterStage(CenterStageWidgetKind::CoinToss)
            }
        }
        ActionKind::DeclareOrRule => match step.sub_detail {
            SubActionDetail::DeclareCardOrType => StepVisualChannel::CenterStage(
                CenterStageWidgetKind::Declaration(step.declaration_kind),
            ),
            SubActionDetail::WinDuel => {
                let winner = match step.affected_controller {
                    TargetController::OpponentControl => BoardSide::Opponent,
                    _ => BoardSide::Player,
                };
                StepVisualChannel::CenterStage(CenterStageWidgetKind::WinDuel {
                    turn_countdown: step.phase_timing.turn_countdown,
                    winner,
                })
            }
            SubActionDetail::SkipPhaseOrTurn => {
                let affected_players = match step.affected_controller {
                    TargetController::OpponentControl => PhaseStripTarget::Opponent,
                    TargetController::AllOnField | TargetController::Either => {
                        PhaseStripTarget::Both
                    }
                    _ => PhaseStripTarget::Player,
                };
                StepVisualChannel::PhaseStrip(PhaseStripVisualKind::SkipPhase {
                    target_phase: step.phase_timing.target_phase,
                    skips_whole_turn: step.phase_timing.skips_whole_turn,
                    affected_players,
                })
            }
            _ => StepVisualChannel::ZoneBoard,
        },
        ActionKind::BattleModifier => match step.sub_detail {
            SubActionDetail::DirectAttack => {
                StepVisualChannel::CombatToLp(CombatLpVisualKind::DirectAttack)
            }
            SubActionDetail::PiercingDamage => {
                StepVisualChannel::CombatToLp(CombatLpVisualKind::PiercingDamage)
            }
            SubActionDetail::PreventDamage => {
                StepVisualChannel::CombatToLp(CombatLpVisualKind::PreventDamage)
            }
            SubActionDetail::DoubleBattleDamage => {
                StepVisualChannel::CombatToLp(CombatLpVisualKind::DoubleDamage)
            }
            SubActionDetail::HalveBattleDamage => {
                StepVisualChannel::CombatToLp(CombatLpVisualKind::HalveDamage)
            }
            SubActionDetail::EndBattlePhase => {
                StepVisualChannel::PhaseStrip(PhaseStripVisualKind::EndBattlePhase)
            }
            _ => StepVisualChannel::ZoneBoard,
        },
        _ => StepVisualChannel::ZoneBoard,
    }
}

/// Resolves which player LP HUD rail(s) a player-level LP or combat-to-LP step targets,
/// honoring `step.affected_controller` without falling back to Player zones on opponent burn/heal.
#[inline]
pub const fn resolve_lp_target_sides(step: &VisualStep) -> &'static [BoardSide] {
    match step.affected_controller {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::SelfControl | TargetController::SelfCard => &[BoardSide::Player],
        TargetController::Either | TargetController::AllOnField => &BoardSide::ALL,
        TargetController::Any => match step.action {
            ActionKind::DamageLP => &[BoardSide::Opponent],
            ActionKind::BattleModifier => match step.sub_detail {
                SubActionDetail::PreventDamage | SubActionDetail::HalveBattleDamage => {
                    &[BoardSide::Player]
                }
                _ => &[BoardSide::Opponent],
            },
            _ => &[BoardSide::Player],
        },
    }
}

fn format_lp_delta_pill(step: &VisualStep, kind: LpRailVisualKind, side: BoardSide) -> String {
    match kind {
        LpRailVisualKind::Reflect => "REFLECT".to_string(),
        LpRailVisualKind::Burn => match step.lp_amount {
            LpAmountSpec::Exact(n) => format!("-{n} LP"),
            LpAmountSpec::Split { self_lp, opp_lp } => {
                let n = if side == BoardSide::Player {
                    self_lp
                } else {
                    opp_lp
                };
                format!("-{n} LP")
            }
            LpAmountSpec::PerItem(n) => format!("-{n}× LP"),
            LpAmountSpec::HalfLp => "-½ LP".to_string(),
            LpAmountSpec::EqualAtk => "-ATK LP".to_string(),
            LpAmountSpec::EqualDef => "-DEF LP".to_string(),
            LpAmountSpec::EqualStat => "-STAT LP".to_string(),
            LpAmountSpec::Variable | LpAmountSpec::Unspecified => "-LP".to_string(),
        },
        LpRailVisualKind::Heal => match step.lp_amount {
            LpAmountSpec::Exact(n) => format!("+{n} LP"),
            LpAmountSpec::Split { self_lp, opp_lp } => {
                let n = if side == BoardSide::Player {
                    self_lp
                } else {
                    opp_lp
                };
                format!("+{n} LP")
            }
            LpAmountSpec::PerItem(n) => format!("+{n}× LP"),
            LpAmountSpec::HalfLp => "+½ LP".to_string(),
            LpAmountSpec::EqualAtk => "+ATK LP".to_string(),
            LpAmountSpec::EqualDef => "+DEF LP".to_string(),
            LpAmountSpec::EqualStat => "+STAT LP".to_string(),
            LpAmountSpec::Variable | LpAmountSpec::Unspecified => "+LP".to_string(),
        },
        LpRailVisualKind::PayCost => match step.lp_amount {
            LpAmountSpec::Exact(n) => format!("-{n} LP"),
            LpAmountSpec::Split { self_lp, opp_lp } => {
                let n = if side == BoardSide::Player {
                    self_lp
                } else {
                    opp_lp
                };
                format!("-{n} LP")
            }
            LpAmountSpec::PerItem(n) => format!("-{n}× LP"),
            LpAmountSpec::HalfLp => "-½ LP".to_string(),
            LpAmountSpec::EqualAtk => "-ATK LP".to_string(),
            LpAmountSpec::EqualDef => "-DEF LP".to_string(),
            LpAmountSpec::EqualStat => "-STAT LP".to_string(),
            LpAmountSpec::Variable | LpAmountSpec::Unspecified => "PAY LP".to_string(),
        },
    }
}

/// Declarative geometry and rim-header layout for a single `(BoardSide, DuelZone)` on the 2-player playmat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardZoneSpec {
    pub key: BoardZoneKey,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rx: i32,
    pub rim_y: i32,
    pub rim_h: i32,
    pub title_x: i32,
    pub title_y: i32,
    pub slot_body_y: i32,
    pub slot_body_h: i32,
    pub slot_cy: i32,
    pub slot_count: u8,
    pub title: &'static str,
    pub compact_title: &'static str,
    pub subtitle: &'static str,
}

impl BoardZoneSpec {
    /// Returns `true` if `other`'s bounding box intersects `self`'s bounding box.
    #[inline]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }

    /// Returns `true` if the rim title baseline `title_y` sits strictly inside the rim strip
    /// and outside the central card slot body (`slot_body_y..slot_body_y + slot_body_h`).
    #[inline]
    pub const fn is_title_outside_slot_body(&self) -> bool {
        self.title_y >= self.rim_y
            && self.title_y <= self.rim_y + self.rim_h
            && (self.title_y < self.slot_body_y
                || self.title_y > self.slot_body_y + self.slot_body_h)
    }
}

#[allow(clippy::too_many_arguments)]
const fn make_player_zone_spec(
    zone: DuelZone,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    rx: i32,
    rim_h: i32,
    slot_count: u8,
    title: &'static str,
    compact_title: &'static str,
    subtitle: &'static str,
) -> BoardZoneSpec {
    let rim_y = y;
    let title_y = rim_y + rim_h - 4;
    let slot_body_y = y + rim_h;
    let slot_body_h = h - rim_h;
    let slot_cy = slot_body_y + slot_body_h / 2;
    BoardZoneSpec {
        key: BoardZoneKey::new(BoardSide::Player, zone),
        x,
        y,
        w,
        h,
        rx,
        rim_y,
        rim_h,
        title_x: x + 6,
        title_y,
        slot_body_y,
        slot_body_h,
        slot_cy,
        slot_count,
        title,
        compact_title,
        subtitle,
    }
}

const fn mirror_opponent_zone_spec(
    player_spec: BoardZoneSpec,
    opp_title: &'static str,
    opp_compact_title: &'static str,
    opp_subtitle: &'static str,
) -> BoardZoneSpec {
    let x = PLAYMAT_WIDTH - player_spec.x - player_spec.w;
    let y = PLAYMAT_HEIGHT - player_spec.y - player_spec.h;
    let w = player_spec.w;
    let h = player_spec.h;
    let rim_h = player_spec.rim_h;
    let slot_body_y = y;
    let slot_body_h = h - rim_h;
    let slot_cy = PLAYMAT_HEIGHT - player_spec.slot_cy;
    let rim_y = y + h - rim_h;
    let title_y = rim_y + rim_h - 4;
    BoardZoneSpec {
        key: BoardZoneKey::new(BoardSide::Opponent, player_spec.key.zone),
        x,
        y,
        w,
        h,
        rx: player_spec.rx,
        rim_y,
        rim_h,
        title_x: x + 6,
        title_y,
        slot_body_y,
        slot_body_h,
        slot_cy,
        slot_count: player_spec.slot_count,
        title: opp_title,
        compact_title: opp_compact_title,
        subtitle: opp_subtitle,
    }
}

const PLAYER_MONSTER_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::MonsterZone,
    130,
    394,
    460,
    94,
    6,
    16,
    5,
    "MAIN MONSTER ZONES (1–5)",
    "MAIN MONSTER ZONES (1–5)",
    "YOU • Main & Xyz",
);
const PLAYER_ST_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::SpellTrapZone,
    130,
    496,
    460,
    94,
    6,
    16,
    5,
    "SPELL / TRAP & PENDULUM ZONES",
    "SPELL / TRAP & PENDULUM ZONES",
    "Scale ◀ 1..5 ▶ Scale",
);
const PLAYER_HAND_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::Hand,
    220,
    598,
    280,
    74,
    8,
    16,
    1,
    "PLAYER HAND",
    "PLAYER HAND",
    "Cards in Hand",
);
const PLAYER_EXTRADEK_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::ExtraDeck,
    22,
    496,
    96,
    94,
    6,
    16,
    1,
    "EXTRA DECK",
    "EXTRA",
    "Fus/Syn/Xyz/Lnk",
);
const PLAYER_FIELD_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::Field,
    22,
    394,
    96,
    94,
    6,
    16,
    1,
    "FIELD",
    "FLD",
    "Field Spell",
);
const PLAYER_BANISHED_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::Banished,
    602,
    292,
    96,
    94,
    6,
    16,
    1,
    "BANISHED",
    "BANISH",
    "Removed",
);
const PLAYER_GY_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::GY,
    602,
    394,
    96,
    94,
    6,
    16,
    1,
    "GRAVEYARD",
    "GY",
    "GY",
);
const PLAYER_DECK_SPEC: BoardZoneSpec = make_player_zone_spec(
    DuelZone::Deck,
    602,
    496,
    96,
    94,
    6,
    16,
    1,
    "MAIN DECK",
    "DECK",
    "Draw / Search",
);

pub const BOARD_ZONE_SPECS: [BoardZoneSpec; 16] = [
    // Player side (Bottom Half — 8 Physical Playmat Zones; XyzMaterial routes inside MonsterZone)
    PLAYER_MONSTER_SPEC,
    PLAYER_ST_SPEC,
    PLAYER_HAND_SPEC,
    PLAYER_EXTRADEK_SPEC,
    PLAYER_FIELD_SPEC,
    PLAYER_BANISHED_SPEC,
    PLAYER_GY_SPEC,
    PLAYER_DECK_SPEC,
    // Opponent side (Top Half — 180° Point-Symmetric Mirror)
    mirror_opponent_zone_spec(
        PLAYER_MONSTER_SPEC,
        "OPP MONSTER ZONES (1–5)",
        "OPP MONSTER ZONES (1–5)",
        "OPPONENT • Monsters",
    ),
    mirror_opponent_zone_spec(
        PLAYER_ST_SPEC,
        "OPP SPELL / TRAP & PENDULUM ZONES",
        "OPP SPELL / TRAP & PENDULUM ZONES",
        "Scale ◀ 1..5 ▶ Scale",
    ),
    mirror_opponent_zone_spec(
        PLAYER_HAND_SPEC,
        "OPPONENT HAND",
        "OPPONENT HAND",
        "Opponent Hand",
    ),
    mirror_opponent_zone_spec(PLAYER_EXTRADEK_SPEC, "OPP EXTRA", "O.EXT", "Extra Deck"),
    mirror_opponent_zone_spec(PLAYER_FIELD_SPEC, "OPP FIELD", "O.FLD", "Field Spell"),
    mirror_opponent_zone_spec(PLAYER_BANISHED_SPEC, "OPP BANISH", "O.BAN", "Removed"),
    mirror_opponent_zone_spec(PLAYER_GY_SPEC, "OPP GY", "O.GY", "Graveyard"),
    mirror_opponent_zone_spec(PLAYER_DECK_SPEC, "OPP DECK", "O.DCK", "Main Deck"),
];

/// Maps `(side, zone)` to its physical slot index in `BOARD_ZONE_SPECS` (`0..16`).
/// `DuelZone::XyzMaterial` maps directly onto `MonsterZone`.
#[inline]
const fn board_zone_spec_index(side: BoardSide, zone: DuelZone) -> usize {
    let base = match zone {
        DuelZone::MonsterZone | DuelZone::XyzMaterial => 0,
        DuelZone::SpellTrapZone => 1,
        DuelZone::Hand => 2,
        DuelZone::ExtraDeck => 3,
        DuelZone::Field => 4,
        DuelZone::Banished => 5,
        DuelZone::GY => 6,
        DuelZone::Deck => 7,
    };
    let offset = match side {
        BoardSide::Player => 0,
        BoardSide::Opponent => 8,
    };
    base + offset
}

/// Looks up the physical `BoardZoneSpec` for `(side, zone)` in $O(1)$.
/// `DuelZone::XyzMaterial` resolves directly onto `MonsterZone` without a standalone box.
#[inline]
pub const fn board_zone_spec(side: BoardSide, zone: DuelZone) -> &'static BoardZoneSpec {
    &BOARD_ZONE_SPECS[board_zone_spec_index(side, zone)]
}

/// Multi-slot anchor port resolver that fans multiple arrows across adjacent card slots
/// (e.g., MMZ slots 2, 3, 4) and keeps all endpoints inside the central card slot body
/// (strictly outside rim header titles) while preserving 180° point symmetry.
#[inline]
pub const fn resolve_zone_port(
    side: BoardSide,
    zone: DuelZone,
    port_index: usize,
    total_ports: usize,
) -> (i32, i32) {
    let spec = board_zone_spec(side, zone);
    let total = if total_ports == 0 { 1 } else { total_ports };
    let idx = if port_index < total {
        port_index
    } else {
        total - 1
    };

    if spec.slot_count == 5 {
        let player_x = match total {
            1 => PLAYER_5SLOT_X[2],
            2 => {
                const SLOTS_2: [i32; 2] = [PLAYER_5SLOT_X[1], PLAYER_5SLOT_X[3]];
                SLOTS_2[idx]
            }
            3 => {
                const SLOTS_3: [i32; 3] = [PLAYER_5SLOT_X[1], PLAYER_5SLOT_X[2], PLAYER_5SLOT_X[3]];
                SLOTS_3[idx]
            }
            4 => {
                const SLOTS_4: [i32; 4] = [
                    PLAYER_5SLOT_X[0],
                    PLAYER_5SLOT_X[1],
                    PLAYER_5SLOT_X[3],
                    PLAYER_5SLOT_X[4],
                ];
                SLOTS_4[idx]
            }
            _ => {
                let slot_x = PLAYER_5SLOT_X[idx % 5];
                let tier = (idx / 5) as i32;
                slot_x + tier * 10
            }
        };
        let x = match side {
            BoardSide::Player => player_x,
            BoardSide::Opponent => PLAYMAT_WIDTH - player_x,
        };
        (x, spec.slot_cy)
    } else {
        let base_cx = spec.x + spec.w / 2;
        if total <= 1 {
            (base_cx, spec.slot_cy)
        } else {
            let step_px: i32 = if total <= 3 { 16 } else { 10 };
            let player_dx = (idx as i32) * step_px - ((total as i32 - 1) * (step_px / 2));
            let dx = match side {
                BoardSide::Player => player_dx,
                BoardSide::Opponent => -player_dx,
            };
            (base_cx + dx, spec.slot_cy)
        }
    }
}

/// Controller-resolved source and destination zones for a single `VisualStep`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepZoneRoute {
    pub sources: Vec<BoardZoneKey>,
    pub destination: Option<BoardZoneKey>,
    pub destinations: Vec<BoardZoneKey>,
    pub transitions: Vec<(BoardZoneKey, BoardZoneKey)>,
}

fn push_unique_zone(vec: &mut Vec<BoardZoneKey>, key: BoardZoneKey) {
    if !vec.contains(&key) {
        vec.push(key);
    }
}

#[inline]
fn sides_for_controller(ctrl: TargetController) -> &'static [BoardSide] {
    match ctrl {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::Either | TargetController::AllOnField => &BoardSide::ALL,
        TargetController::SelfControl | TargetController::SelfCard | TargetController::Any => {
            &[BoardSide::Player]
        }
    }
}

#[inline]
fn contains_ascii_case_insensitive(haystack: &str, needle: &[u8]) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

#[inline]
fn is_explicit_field_spell_zone_step(step: &VisualStep) -> bool {
    contains_ascii_case_insensitive(&step.subject_label, b"field zone")
        || contains_ascii_case_insensitive(&step.subject_label, b"field spell")
}

/// Maps logical `DuelZone` values (`Field`, `XyzMaterial`, etc.) onto the 8 physical playmat zones:
/// - `DuelZone::XyzMaterial` routes directly into `DuelZone::MonsterZone` (Xyz materials are attached to a monster in the Monster Zone).
/// - `DuelZone::Field` routes directly to `DuelZone::Field` (the Field Spell Zone tile above Extra Deck) when `step.subject_label`
///   specifically mentions `"field zone"` or `"field spell"`, and otherwise routes generic `"on the field"` actions to
///   `MonsterZone`, `SpellTrapZone`, or `[MonsterZone, SpellTrapZone]`.
#[inline]
pub fn expand_step_board_zones(
    step: &VisualStep,
    zone: DuelZone,
    is_dest: bool,
) -> &'static [DuelZone] {
    match zone {
        DuelZone::XyzMaterial | DuelZone::MonsterZone => &[DuelZone::MonsterZone],
        DuelZone::SpellTrapZone => &[DuelZone::SpellTrapZone],
        DuelZone::Hand => &[DuelZone::Hand],
        DuelZone::Deck => &[DuelZone::Deck],
        DuelZone::ExtraDeck => &[DuelZone::ExtraDeck],
        DuelZone::GY => &[DuelZone::GY],
        DuelZone::Banished => &[DuelZone::Banished],
        DuelZone::Field => {
            if step.sub_detail == SubActionDetail::PlaceInFieldZone
                || is_explicit_field_spell_zone_step(step)
            {
                &[DuelZone::Field]
            } else if is_dest {
                if step.item_class == AffectedItemClass::Monster
                    || matches!(
                        step.move_reason,
                        Some(MoveReason::SpecialSummon | MoveReason::NormalSummon)
                    )
                {
                    &[DuelZone::MonsterZone]
                } else {
                    &[DuelZone::SpellTrapZone]
                }
            } else if step.action == ActionKind::CounterAction {
                if step.item_class == AffectedItemClass::SpellTrap {
                    &[DuelZone::SpellTrapZone]
                } else {
                    &[DuelZone::MonsterZone]
                }
            } else if step.action == ActionKind::ChangeLevelRankScale
                && (step.item_class == AffectedItemClass::SpellTrap
                    || (step.summon_mechanic == SummonMechanic::Pendulum
                        && step.item_class != AffectedItemClass::Monster))
            {
                &[DuelZone::SpellTrapZone]
            } else if step.item_class == AffectedItemClass::Monster
                || (step.action == ActionKind::Negate
                    && (step.negate_scope == NegateScope::Attack
                        || step.negates_summon
                        || step.negate_scope == NegateScope::Summon))
                || matches!(
                    step.action,
                    ActionKind::ChangePosition
                        | ActionKind::ChangeStat
                        | ActionKind::ChangeLevelRankScale
                        | ActionKind::BattleModifier
                        | ActionKind::ChangeControl
                )
                || matches!(
                    step.move_reason,
                    Some(
                        MoveReason::Tribute | MoveReason::SpecialSummon | MoveReason::NormalSummon
                    )
                )
                || step.uses_self_as_material
                || step.uses_opponent_field_as_material
                || (step.to_zone == Some(DuelZone::SpellTrapZone)
                    && step.move_reason != Some(MoveReason::Set)
                    && !(step.move_reason == Some(MoveReason::Equip)
                        && step.item_class == AffectedItemClass::SpellTrap))
            {
                &[DuelZone::MonsterZone]
            } else if step.item_class == AffectedItemClass::SpellTrap
                || matches!(
                    step.sub_detail,
                    SubActionDetail::PlaceInSpellTrapZone | SubActionDetail::PlaceInPendulumZone
                )
                || (step.move_reason == Some(MoveReason::Set)
                    && step.to_zone == Some(DuelZone::SpellTrapZone))
            {
                &[DuelZone::SpellTrapZone]
            } else {
                &[DuelZone::MonsterZone, DuelZone::SpellTrapZone]
            }
        }
    }
}

/// Maps a `VisualStep` to its active source `(BoardSide, DuelZone)` set and destination `Option<(BoardSide, DuelZone)>`.
pub fn resolve_step_zone_route(step: &VisualStep) -> StepZoneRoute {
    resolve_step_zone_route_with_context(step, false, &[])
}

/// Context-aware variant of `resolve_step_zone_route` that routes Pendulum Scale modulation steps
/// (`ChangeLevelRankScale` in Pendulum Effects or targeting Pendulum Zones) cleanly to `SpellTrapZone`
/// instead of `MonsterZone`.
pub fn resolve_step_zone_route_with_context(
    step: &VisualStep,
    in_pendulum_block: bool,
    prior_steps: &[VisualStep],
) -> StepZoneRoute {
    resolve_step_zone_route_with_full_context(step, in_pendulum_block, None, prior_steps, &[])
}

fn resolve_step_zone_route_with_full_context(
    step: &VisualStep,
    in_pendulum_block: bool,
    card_type: Option<CardType>,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> StepZoneRoute {
    // 0. Player-level LP, Combat-to-LP, Center-Stage tabletop, and Turn/Phase steps render on
    // dedicated HUD rails / overlays and must never fall back to pulsing Monster + Spell/Trap zones.
    if classify_step_visual_channel(step) != StepVisualChannel::ZoneBoard {
        return StepZoneRoute {
            sources: Vec::new(),
            destination: None,
            destinations: Vec::new(),
            transitions: Vec::new(),
        };
    }

    // 0b. Pendulum Scale modulation routes directly onto Spell/Trap Scale slots 1 & 5 (never MonsterZone).
    if is_pendulum_scale_step_with_prefix(step, in_pendulum_block, prior_steps, active_prefix) {
        let src_ctrl = if step.from_controller.is_specified() {
            step.from_controller
        } else {
            step.affected_controller
        };
        let src_sides = sides_for_controller(src_ctrl);
        let mut sources = Vec::with_capacity(src_sides.len());
        for &side in src_sides {
            push_unique_zone(
                &mut sources,
                BoardZoneKey::new(side, DuelZone::SpellTrapZone),
            );
        }
        return StepZoneRoute {
            sources,
            destination: None,
            destinations: Vec::new(),
            transitions: Vec::new(),
        };
    }

    // 0c. Self-targeted CounterAction on a Field Spell, Spell/Trap, or Pendulum Effect routes
    // cleanly to that card's own physical zone (`Field` or `SpellTrapZone`) instead of `MonsterZone`.
    if step.action == ActionKind::CounterAction
        && step.targets_self
        && step.to_zone.is_none()
        && (step.from_zones.is_empty() || step.from_zones == [DuelZone::Field])
    {
        let self_zone = if card_type.is_some_and(|ct| ct.contains(CardType::FIELD)) {
            Some(DuelZone::Field)
        } else if in_pendulum_block
            || card_type
                .is_some_and(|ct| ct.contains(CardType::SPELL) || ct.contains(CardType::TRAP))
        {
            Some(DuelZone::SpellTrapZone)
        } else {
            None
        };
        if let Some(zone) = self_zone {
            let src_ctrl = if step.from_controller.is_specified() {
                step.from_controller
            } else {
                step.affected_controller
            };
            let src_sides = sides_for_controller(src_ctrl);
            let mut sources = Vec::with_capacity(src_sides.len());
            for &side in src_sides {
                push_unique_zone(&mut sources, BoardZoneKey::new(side, zone));
            }
            return StepZoneRoute {
                sources,
                destination: None,
                destinations: Vec::new(),
                transitions: Vec::new(),
            };
        }
    }

    // 1. Control change steps transition directly between Opponent and Player Monster Zones.
    if step.action == ActionKind::ChangeControl {
        let p_mz = BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone);
        let o_mz = BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone);
        return match step.sub_detail {
            SubActionDetail::GiveControl => StepZoneRoute {
                sources: vec![p_mz],
                destination: Some(o_mz),
                destinations: vec![o_mz],
                transitions: vec![(p_mz, o_mz)],
            },
            SubActionDetail::SwitchControl => StepZoneRoute {
                sources: vec![o_mz, p_mz],
                destination: Some(p_mz),
                destinations: vec![p_mz, o_mz],
                transitions: vec![(o_mz, p_mz), (p_mz, o_mz)],
            },
            _ => StepZoneRoute {
                sources: vec![o_mz],
                destination: Some(p_mz),
                destinations: vec![p_mz],
                transitions: vec![(o_mz, p_mz)],
            },
        };
    }

    // 1b. Token Summons materialize directly inside the target MonsterZone without a physical source
    // zone (fixing dropped Scapegoat spawns and bogus Player MZ -> Opponent MZ arrows on Nibiru).
    if step.summon_mechanic == SummonMechanic::Token {
        let dst_ctrl = if step.to_controller.is_specified() {
            step.to_controller
        } else {
            step.affected_controller
        };
        let dst_sides = sides_for_controller(dst_ctrl);
        let mut destinations = Vec::with_capacity(dst_sides.len());
        for &side in dst_sides {
            push_unique_zone(
                &mut destinations,
                BoardZoneKey::new(side, DuelZone::MonsterZone),
            );
        }
        let destination = destinations.first().copied();
        return StepZoneRoute {
            sources: Vec::new(),
            destination,
            destinations,
            transitions: Vec::new(),
        };
    }

    // 1c. MoveMonsterZone (column shift: Vaylantz, Mekk-Knight, S-Force, Senet Switch) animates a
    // sideways hop between MonsterZone columns instead of silently dropping with `transitions: []`.
    if step.sub_detail == SubActionDetail::MoveMonsterZone {
        let ctrl = if step.from_controller.is_specified() {
            step.from_controller
        } else {
            step.affected_controller
        };
        let sides = sides_for_controller(ctrl);
        let mut sources = Vec::with_capacity(sides.len());
        let mut destinations = Vec::with_capacity(sides.len());
        let mut transitions = Vec::with_capacity(sides.len());
        for &side in sides {
            let mz = BoardZoneKey::new(side, DuelZone::MonsterZone);
            push_unique_zone(&mut sources, mz);
            push_unique_zone(&mut destinations, mz);
            transitions.push((mz, mz));
        }
        let destination = destinations.first().copied();
        return StepZoneRoute {
            sources,
            destination,
            destinations,
            transitions,
        };
    }

    let fallback_from = [DuelZone::Field];
    let base_from: &[DuelZone] = if step.from_zones.is_empty() {
        &fallback_from
    } else {
        &step.from_zones
    };

    // 2. `uses_opponent_field_as_material`: includes `BoardSide::Opponent` monster/field zone in active sources
    // while keeping destination (and any Player ExtraDeck/Hand/GY/self-material sources) on `dst_side`.
    if step.uses_opponent_field_as_material {
        let mut sources = Vec::with_capacity(base_from.len() + 2);
        for &fz in base_from {
            for &mapped_fz in expand_step_board_zones(step, fz, false) {
                if matches!(mapped_fz, DuelZone::MonsterZone | DuelZone::SpellTrapZone) {
                    push_unique_zone(
                        &mut sources,
                        BoardZoneKey::new(BoardSide::Opponent, mapped_fz),
                    );
                    if step.uses_self_as_material || step.targets_self {
                        push_unique_zone(
                            &mut sources,
                            BoardZoneKey::new(BoardSide::Player, mapped_fz),
                        );
                    }
                } else {
                    push_unique_zone(
                        &mut sources,
                        BoardZoneKey::new(BoardSide::Player, mapped_fz),
                    );
                }
            }
        }
        if !sources.iter().any(|k| k.side == BoardSide::Opponent) {
            push_unique_zone(
                &mut sources,
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone),
            );
        }
        if step.uses_self_as_material {
            push_unique_zone(
                &mut sources,
                BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone),
            );
        }
        let dst_side = if step.to_controller == TargetController::OpponentControl {
            BoardSide::Opponent
        } else {
            BoardSide::Player
        };
        let mut destinations = Vec::new();
        if let Some(tz) = step.to_zone {
            for &mapped_tz in expand_step_board_zones(step, tz, true) {
                push_unique_zone(&mut destinations, BoardZoneKey::new(dst_side, mapped_tz));
            }
        }
        let destination = destinations.first().copied();
        let mut transitions = Vec::new();
        for &src_key in &sources {
            for &dst_key in &destinations {
                if src_key != dst_key {
                    transitions.push((src_key, dst_key));
                }
            }
        }
        return StepZoneRoute {
            sources,
            destination,
            destinations,
            transitions,
        };
    }

    // 3. Independent source (`from_controller`) and destination (`to_controller`) routing.
    let src_ctrl = if step.from_controller.is_specified() {
        if step.is_board_wipe
            && step.from_controller == TargetController::SelfControl
            && step.affected_controller != TargetController::SelfControl
        {
            if step.affected_controller == TargetController::OpponentControl {
                TargetController::OpponentControl
            } else {
                TargetController::AllOnField
            }
        } else {
            step.from_controller
        }
    } else if step.is_board_wipe && step.affected_controller != TargetController::SelfControl {
        if step.affected_controller == TargetController::OpponentControl {
            TargetController::OpponentControl
        } else {
            TargetController::AllOnField
        }
    } else {
        step.affected_controller
    };

    let dst_ctrl = if step.to_controller.is_specified() {
        step.to_controller
    } else if step.to_zone == Some(DuelZone::XyzMaterial) {
        TargetController::SelfControl
    } else {
        src_ctrl
    };

    let src_sides = sides_for_controller(src_ctrl);
    let dst_sides = sides_for_controller(dst_ctrl);

    let mut sources = Vec::with_capacity(base_from.len() * src_sides.len());
    for &side in src_sides {
        for &fz in base_from {
            for &mapped_fz in expand_step_board_zones(step, fz, false) {
                push_unique_zone(&mut sources, BoardZoneKey::new(side, mapped_fz));
            }
        }
    }

    let mut destinations = Vec::new();
    let mut transitions = Vec::new();
    if let Some(tz) = step.to_zone {
        let mapped_tzs = expand_step_board_zones(step, tz, true);
        for &side in dst_sides {
            for &mapped_tz in mapped_tzs {
                push_unique_zone(&mut destinations, BoardZoneKey::new(side, mapped_tz));
            }
        }
        let allow_self_zone = |src_key: BoardZoneKey, dst_key: BoardZoneKey| -> bool {
            if src_key != dst_key {
                return true;
            }
            // Same-side Xyz Attach (Field/MZ -> XyzMaterial): under-tuck arc into Xyz overlay stack.
            if (step.move_reason == Some(MoveReason::Attach)
                || step.to_zone == Some(DuelZone::XyzMaterial))
                && src_key.zone == DuelZone::MonsterZone
            {
                return true;
            }
            // Deck -> Deck stacking, ordering, or riffle-shuffling.
            if src_key.zone == DuelZone::Deck && step.to_zone == Some(DuelZone::Deck) {
                return true;
            }
            // Same-zone Equip Spell activation/tether in SpellTrapZone.
            if step.move_reason == Some(MoveReason::Equip)
                && src_key.zone == DuelZone::SpellTrapZone
            {
                return true;
            }
            false
        };
        if src_sides.len() == 2 && dst_sides.len() == 2 {
            for &side in src_sides {
                for &mapped_tz in mapped_tzs {
                    let dst_key = BoardZoneKey::new(side, mapped_tz);
                    for &fz in base_from {
                        for &mapped_fz in expand_step_board_zones(step, fz, false) {
                            let src_key = BoardZoneKey::new(side, mapped_fz);
                            if allow_self_zone(src_key, dst_key)
                                && !transitions.contains(&(src_key, dst_key))
                            {
                                transitions.push((src_key, dst_key));
                            }
                        }
                    }
                }
            }
        } else {
            for &src_key in &sources {
                for &dst_key in &destinations {
                    if allow_self_zone(src_key, dst_key)
                        && !transitions.contains(&(src_key, dst_key))
                    {
                        transitions.push((src_key, dst_key));
                    }
                }
            }
        }
    }
    let destination = destinations.first().copied();
    let route = StepZoneRoute {
        sources,
        destination,
        destinations,
        transitions,
    };
    if route.destinations.is_empty()
        && route.transitions.is_empty()
        && is_column_negate_step(step, &route, prior_steps, active_prefix)
    {
        return StepZoneRoute {
            sources: vec![
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::SpellTrapZone),
                BoardZoneKey::new(BoardSide::Player, DuelZone::SpellTrapZone),
            ],
            destination: None,
            destinations: Vec::new(),
            transitions: Vec::new(),
        };
    }
    route
}

/// Active-only state and delta/choice badge for a single `BoardZoneKey`.
/// Inactive zones are absent (`None`) from the state map so no fake baseline numbers are ever rendered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ZoneActiveState {
    pub is_from: bool,
    pub is_to: bool,
    pub is_disjunctive_choice: bool,
    pub signed_delta: Option<i32>,
    pub badge_label: Option<String>,
}

fn format_signed_delta_badge(delta: i32) -> Option<String> {
    if delta > 0 {
        Some(format!("+{delta}"))
    } else if delta < 0 {
        Some(format!("{delta}"))
    } else {
        Some("±1".to_string())
    }
}

fn format_source_delta(count: CountSpec, signed_accum: &mut Option<i32>) -> Option<String> {
    match count {
        CountSpec::Exact(n) => {
            let d = signed_accum.get_or_insert(0);
            *d -= n as i32;
            format_signed_delta_badge(*d)
        }
        CountSpec::UpTo(n) => {
            let d = signed_accum.get_or_insert(0);
            *d -= n as i32;
            Some(format!("Up to -{n}"))
        }
        CountSpec::Variable => Some("-N".to_string()),
        CountSpec::All => Some("All".to_string()),
    }
}

fn format_destination_delta(count: CountSpec, signed_accum: &mut Option<i32>) -> Option<String> {
    match count {
        CountSpec::Exact(n) => {
            let d = signed_accum.get_or_insert(0);
            *d += n as i32;
            format_signed_delta_badge(*d)
        }
        CountSpec::UpTo(n) => {
            let d = signed_accum.get_or_insert(0);
            *d += n as i32;
            Some(format!("Up to +{n}"))
        }
        CountSpec::Variable => Some("+N".to_string()),
        CountSpec::All => Some("All".to_string()),
    }
}

fn format_disjunctive_choice_badge(count: CountSpec) -> String {
    match count {
        CountSpec::Exact(n) => format!("{n}? OR"),
        CountSpec::UpTo(n) => format!("≤{n}? OR"),
        CountSpec::Variable => "N? OR".to_string(),
        CountSpec::All => "All? OR".to_string(),
    }
}

fn in_place_role_badge(step: &VisualStep, is_pendulum_scale: bool) -> Option<String> {
    let label = match step.action {
        ActionKind::Target => "TARGET",
        ActionKind::Negate => "NEGATE",
        ActionKind::ChangeStat => match step.sub_detail {
            SubActionDetail::StatGain => "ATK+",
            SubActionDetail::StatLose => "ATK-",
            SubActionDetail::StatSetZero => "=0",
            SubActionDetail::StatDouble => "×2",
            SubActionDetail::StatHalve => "÷2",
            SubActionDetail::StatSwitch => "A⇄D",
            SubActionDetail::StatBecome => "=VAL",
            _ => "ATK/DEF",
        },
        ActionKind::ChangeLevelRankScale => {
            if is_pendulum_scale {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => "SC+",
                    SubActionDetail::DecreaseLevel => "SC-",
                    _ => "SCALE",
                }
            } else {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => "LV+",
                    SubActionDetail::DecreaseLevel => "LV-",
                    _ => "LV/RK",
                }
            }
        }
        ActionKind::ChangePosition => match step.sub_detail {
            SubActionDetail::FlipFaceDown => "FLIP▼",
            SubActionDetail::FlipFaceUp => "FLIP▲",
            SubActionDetail::ToDefensePosition => "→DEF",
            SubActionDetail::ToAttackPosition => "→ATK",
            _ => "POS",
        },
        ActionKind::CounterAction => match step.sub_detail {
            SubActionDetail::PlaceCounter => "+◆",
            SubActionDetail::RemoveCounter => "-◆",
            SubActionDetail::DistributeCounters => "◆⋯◆",
            _ => "COUNTER",
        },
        ActionKind::RevealOrLook => match step.sub_detail {
            SubActionDetail::LookAtDeckOrHand => "LOOK",
            _ => "REVEAL",
        },
        ActionKind::CopyOrChangeProperty => match step.sub_detail {
            SubActionDetail::CopyEffect => "COPY",
            SubActionDetail::BecomeName => "NAME",
            SubActionDetail::TreatAsTuner => "TUNER",
            SubActionDetail::ChangeAttributeOrRace => "MORPH",
            SubActionDetail::MaterialExtension => "MAT",
            _ => "EFFECT",
        },
        ActionKind::BattleModifier => match step.sub_detail {
            SubActionDetail::MultiAttack => "×ATK",
            SubActionDetail::RedirectOrForceAttack => "⚔LOCK",
            SubActionDetail::DefensePositionAttack
            | SubActionDetail::DefensePositionAttackApplyDef => "DEF⚔",
            _ => "BATTLE",
        },
        ActionKind::DeclareOrRule => "RULE",
        ActionKind::PayLP | ActionKind::DamageLP | ActionKind::RecoverLP => "LP",
        ActionKind::RollOrCoin => "RNG",
        ActionKind::ChangeControl => "CTRL",
        ActionKind::Move => {
            if step.move_reason == Some(MoveReason::Excavate) {
                "EXCAVATE"
            } else {
                "ACTIVE"
            }
        }
    };
    Some(label.to_string())
}

#[inline]
fn is_step_disjunctive_multi_source(step: &VisualStep, route: &StepZoneRoute) -> bool {
    if step.is_board_wipe || step.count == CountSpec::All || route.destinations.is_empty() {
        return false;
    }
    if step.from_zones.len() > 1 {
        return true;
    }
    // When `DuelZone::Field` expands to both `MonsterZone` and `SpellTrapZone` on a non-wipe
    // move step (e.g., destroying/banishing/sending 1 card from the field), the two field zones
    // are disjunctive candidate sources (`1? OR` / `≤N? OR`) rather than subtracting from both.
    !step.uses_opponent_field_as_material
        && !step.uses_self_as_material
        && (step.from_zones.is_empty() || step.from_zones == [DuelZone::Field])
        && expand_step_board_zones(step, DuelZone::Field, false).len() > 1
}

/// Canonical single-step transition for the center-corridor **Chain Link / Activated Card**
/// (`Any Zone`) state machine. Used identically across both `prior_steps` and `active_slice`
/// so slice-level board rendering and full-list step summaries can never diverge.
#[inline]
fn advance_chain_link_state(step: &VisualStep, chain_anchor_active: &mut bool) -> bool {
    if step.is_any_zone_activation {
        *chain_anchor_active = step.to_zone.is_none();
        true
    } else if step.timing == StepTiming::Resolution
        && step.conjunction.is_some()
        && step.is_any_zone_activation_followup
        && step.action != ActionKind::ChangeControl
        && step.action != ActionKind::Negate
        && !step
            .from_zones
            .iter()
            .any(|z| matches!(z, DuelZone::Deck | DuelZone::ExtraDeck))
        && step.from_controller != TargetController::SelfControl
        && *chain_anchor_active
    {
        if step.to_zone.is_some() {
            *chain_anchor_active = false;
        }
        true
    } else {
        if step.timing != StepTiming::Resolution || step.conjunction.is_none() || !step.targets_self
        {
            *chain_anchor_active = false;
        }
        false
    }
}

/// Evaluates, per step in `active_slice`, whether its source is anchored on the center-corridor
/// **Chain Link / Activated Card** (`Any Zone`) node rather than physical field zones.
fn resolve_chain_link_step_flags(
    prior_steps: &[VisualStep],
    active_slice: &[VisualStep],
) -> Vec<bool> {
    let mut chain_anchor_active = false;
    for step in prior_steps {
        let _ = advance_chain_link_state(step, &mut chain_anchor_active);
    }
    let mut flags = Vec::with_capacity(active_slice.len());
    for step in active_slice {
        flags.push(advance_chain_link_state(step, &mut chain_anchor_active));
    }
    flags
}

/// Returns the prerequisite resolution step when `active_slice[step_offset]` is gated by a
/// directional causal conjunction (`", and if you do,"` or `", then"`).
///
/// When the active step is a secondary intra-subclause disjunctive sibling
/// Resolves the causal prerequisite resolution step for `step` when `step` carries a causal
/// conjunction (`AndIfYouDo` / `Then`). For secondary steps emitted from the same
/// `ResolutionSubClause` (`is_subclause_sibling == true`, whether disjunctive like
/// `", then A, or B"` / `", then either A, or B"` or conjunctive/co-action like
/// `", and if you do, A, and B"` / `", and if you do, A, but B, C"` / `", then A, and B"`),
/// walks backward past all contiguous intra-subclause sibling steps and the leading step of that
/// same sub-clause so every step within that sub-clause gates on the preceding sub-clause's
/// resolution step rather than a sibling step.
fn causal_predecessor_for_step<'a>(
    prior_steps: &'a [VisualStep],
    active_slice: &'a [VisualStep],
    step_offset: usize,
) -> Option<&'a VisualStep> {
    let step = active_slice.get(step_offset)?;
    if step.timing != StepTiming::Resolution
        || !matches!(
            step.conjunction,
            Some(ConjunctionKind::AndIfYouDo | ConjunctionKind::Then)
        )
    {
        return None;
    }

    let prior_len = prior_steps.len();
    let step_at = |global_idx: usize| -> &'a VisualStep {
        if global_idx < prior_len {
            &prior_steps[global_idx]
        } else {
            &active_slice[global_idx - prior_len]
        }
    };

    let mut cur = prior_len + step_offset;
    if step.is_subclause_sibling {
        while cur > 0 && step_at(cur).is_subclause_sibling {
            cur -= 1;
        }
    }
    if cur == 0 {
        return None;
    }
    let prev = step_at(cur - 1);
    if prev.timing == StepTiming::Resolution {
        Some(prev)
    } else {
        None
    }
}

/// Concise, player-friendly causal gate prefix derived from the prerequisite step in an
/// `"and if you do"` or `"then"` sequence.
#[inline]
const fn causal_gate_prefix(prev: &VisualStep) -> &'static str {
    match prev.move_reason {
        Some(MoveReason::Destroy) => "If destroyed",
        Some(MoveReason::Banish) => "If banished",
        Some(MoveReason::Discard) => "If discarded",
        Some(MoveReason::Tribute) => "If tributed",
        Some(MoveReason::Send) => "If sent",
        Some(MoveReason::SpecialSummon | MoveReason::NormalSummon) => "If summoned",
        Some(MoveReason::Return) => "If returned",
        Some(MoveReason::AddToHand) => "If added",
        Some(MoveReason::Draw) => "If drawn",
        Some(MoveReason::Set) => "If set",
        Some(MoveReason::Attach) => "If attached",
        Some(MoveReason::Detach) => "If detached",
        Some(MoveReason::Equip) => "If equipped",
        Some(MoveReason::Excavate) => "If excavated",
        None => match prev.action {
            ActionKind::Negate => "If negated",
            ActionKind::ChangeStat
            | ActionKind::ChangePosition
            | ActionKind::ChangeLevelRankScale => "If changed",
            ActionKind::ChangeControl => "If taken",
            ActionKind::DamageLP => "If damaged",
            ActionKind::RecoverLP => "If gained LP",
            ActionKind::PayLP => "If paid",
            ActionKind::RevealOrLook => "If revealed",
            _ => "If resolved",
        },
    }
}

fn format_step_overlay_badge(
    step: &VisualStep,
    prev_causal_step: Option<&VisualStep>,
    is_disjunctive_multi_src: bool,
    is_pend_scale: bool,
) -> String {
    let verb = step_action_verb_with_context(step, is_pend_scale);
    let or_suffix = if is_disjunctive_multi_src {
        " (OR)"
    } else {
        ""
    };
    if let Some(prev) = prev_causal_step {
        let gate = causal_gate_prefix(prev);
        format!("{gate} → {verb}{or_suffix}")
    } else {
        let timing_label = if matches!(step.timing, StepTiming::Cost | StepTiming::Target) {
            "Cost"
        } else {
            "Effect"
        };
        format!("{timing_label}: {verb}{or_suffix}")
    }
}

/// Computes active-only zone states and delta/choice badges scoped strictly to `steps`.
/// Inactive zones are omitted (`None`), eliminating all fake baseline counts.
pub fn compute_active_zone_states(steps: &[VisualStep]) -> HashMap<BoardZoneKey, ZoneActiveState> {
    let chain_flags = resolve_chain_link_step_flags(&[], steps);
    compute_active_zone_states_with_flags(steps, &chain_flags)
}

#[cfg(test)]
fn compute_active_zone_states_with_context(
    prior_steps: &[VisualStep],
    steps: &[VisualStep],
) -> HashMap<BoardZoneKey, ZoneActiveState> {
    let chain_flags = resolve_chain_link_step_flags(prior_steps, steps);
    compute_active_zone_states_with_flags(steps, &chain_flags)
}

fn compute_active_zone_states_with_flags(
    steps: &[VisualStep],
    chain_flags: &[bool],
) -> HashMap<BoardZoneKey, ZoneActiveState> {
    compute_active_zone_states_with_full_context(
        &[],
        steps,
        chain_flags,
        OverlayBuildContext::default(),
    )
}

fn compute_active_zone_states_with_full_context(
    prior_steps: &[VisualStep],
    steps: &[VisualStep],
    chain_flags: &[bool],
    ctx: OverlayBuildContext<'_>,
) -> HashMap<BoardZoneKey, ZoneActiveState> {
    let mut states: HashMap<BoardZoneKey, ZoneActiveState> = HashMap::new();

    for (step_offset, (step, &is_chain_link)) in steps.iter().zip(chain_flags.iter()).enumerate() {
        if step.timing == StepTiming::Condition {
            continue;
        }

        let abs_idx = ctx.range_start + step_offset;
        let in_pendulum_block = abs_idx < ctx.pendulum_step_count;
        let (scoped_prior, scoped_prefix) =
            scope_prior_and_prefix(prior_steps, steps, step_offset, ctx);
        let is_pend_scale = is_pendulum_scale_step_with_prefix(
            step,
            in_pendulum_block,
            scoped_prior,
            scoped_prefix,
        );
        let route = resolve_step_zone_route_with_full_context(
            step,
            in_pendulum_block,
            ctx.card_type,
            scoped_prior,
            scoped_prefix,
        );

        // Chain Link (`Any Zone`) steps originate from the center-corridor Chain Link node rather
        // than physical field zones, so Opponent Monster/S&T zones must stay cleanly inactive while
        // any destination zone (e.g., `O.GY` for `"destroy that card"`) still displays its delta.
        if is_chain_link {
            for &dst_key in &route.destinations {
                let dst_entry = states.entry(dst_key).or_default();
                dst_entry.is_to = true;
                dst_entry.badge_label =
                    format_destination_delta(step.count, &mut dst_entry.signed_delta);
            }
            continue;
        }

        let is_disjunctive_multi_src = is_step_disjunctive_multi_source(step, &route);

        if step.action == ActionKind::ChangeControl
            && step.sub_detail == SubActionDetail::SwitchControl
        {
            for &key in &route.sources {
                let entry = states.entry(key).or_default();
                entry.is_from = true;
                entry.is_to = true;
                entry.badge_label = Some("SWAP".to_string());
            }
            continue;
        }

        if step.sub_detail == SubActionDetail::MoveMonsterZone {
            for &key in &route.sources {
                let entry = states.entry(key).or_default();
                entry.is_from = true;
                entry.is_to = true;
                entry.badge_label = Some("SHIFT".to_string());
            }
            continue;
        }

        if !route.sources.is_empty() && route.sources == route.destinations {
            let self_label = if route.destinations[0].zone == DuelZone::Deck {
                if step.sub_detail == SubActionDetail::ShuffleIntoDeck {
                    "SHUFFLE"
                } else if step.item_class == AffectedItemClass::TopOfDeck {
                    "TOP"
                } else {
                    "ORDER"
                }
            } else if step.move_reason == Some(MoveReason::Attach)
                || step.to_zone == Some(DuelZone::XyzMaterial)
            {
                "+OVL"
            } else if step.move_reason == Some(MoveReason::Equip) {
                "EQUIP"
            } else {
                ""
            };
            if !self_label.is_empty() {
                for &key in &route.destinations {
                    let entry = states.entry(key).or_default();
                    entry.is_from = true;
                    entry.is_to = true;
                    entry.badge_label = Some(self_label.to_string());
                }
                continue;
            }
        }

        if is_disjunctive_multi_src {
            let choice_label = format_disjunctive_choice_badge(step.count);
            for &src_key in &route.sources {
                let entry = states.entry(src_key).or_default();
                entry.is_from = true;
                if !route.destinations.contains(&src_key) {
                    entry.is_disjunctive_choice = true;
                    if entry.badge_label.is_none() {
                        entry.badge_label = Some(choice_label.clone());
                    }
                } else {
                    entry.is_to = true;
                }
            }
            for &dst_key in &route.destinations {
                let dst_entry = states.entry(dst_key).or_default();
                dst_entry.is_to = true;
                dst_entry.badge_label =
                    format_destination_delta(step.count, &mut dst_entry.signed_delta);
            }
            continue;
        }

        if !route.destinations.is_empty() {
            for &src_key in &route.sources {
                let src_entry = states.entry(src_key).or_default();
                src_entry.is_from = true;
                if !route.destinations.contains(&src_key) {
                    src_entry.badge_label =
                        format_source_delta(step.count, &mut src_entry.signed_delta);
                } else {
                    src_entry.is_to = true;
                }
            }
            for &dst_key in &route.destinations {
                let dst_entry = states.entry(dst_key).or_default();
                dst_entry.is_to = true;
                dst_entry.badge_label =
                    format_destination_delta(step.count, &mut dst_entry.signed_delta);
            }
        } else {
            let role_badge = in_place_role_badge(step, is_pend_scale);
            for &src_key in &route.sources {
                let src_entry = states.entry(src_key).or_default();
                src_entry.is_from = true;
                if src_entry.badge_label.is_none() {
                    src_entry.badge_label = role_badge.clone();
                }
            }
        }
    }

    for entry in states.values_mut() {
        if entry.badge_label.as_deref().unwrap_or("").is_empty() {
            entry.badge_label = Some(if entry.is_from && entry.is_to {
                "±1".to_string()
            } else {
                "ACTIVE".to_string()
            });
        }
    }

    states
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadgeRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl BadgeRect {
    #[inline]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub const fn from_center(cx: i32, cy: i32, w: i32, h: i32) -> Self {
        Self {
            x: cx - w / 2,
            y: cy - h / 2,
            w,
            h,
        }
    }

    #[inline]
    pub const fn intersects(&self, other: &Self, pad: i32) -> bool {
        self.x - pad < other.x + other.w
            && self.x + self.w + pad > other.x
            && self.y - pad < other.y + other.h
            && self.y + self.h + pad > other.y
    }
}

/// Computes the pixel width of a floating transition or pulse pill badge for `text`.
#[inline]
pub const fn compute_floating_badge_width(text: &str) -> i32 {
    let bytes = text.as_bytes();
    let mut chars = 0i32;
    let mut i = 0;
    while i < bytes.len() {
        if (bytes[i] & 0xC0) != 0x80 {
            chars += 1;
        }
        i += 1;
    }
    let w = (chars * 56) / 10 + 18;
    if w < 88 {
        88
    } else if w > 224 {
        224
    } else {
        w
    }
}

/// Resolves a collision-free `(cx, cy)` center for a floating transition/pulse badge of size `(bw, bh)`
/// that never overlaps any zone rim strip, slot watermark strip, center status emblem, EMZ box,
/// playmat frame border, or previously placed floating badge.
pub fn resolve_collision_free_badge_pos(
    ideal_cx: i32,
    ideal_cy: i32,
    bw: i32,
    bh: i32,
    obstacles: &[BadgeRect],
    placed: &[BadgeRect],
) -> (i32, i32) {
    let min_cx = 14 + bw / 2;
    let max_cx = PLAYMAT_WIDTH - 14 - bw / 2;
    let min_cy = 14 + bh / 2;
    let max_cy = PLAYMAT_HEIGHT - 14 - bh / 2;

    let is_valid = |cx: i32, cy: i32| -> bool {
        if cx < min_cx || cx > max_cx || cy < min_cy || cy > max_cy {
            return false;
        }
        let rect = BadgeRect::from_center(cx, cy, bw, bh);
        for obs in obstacles {
            if rect.intersects(obs, 2) {
                return false;
            }
        }
        for pl in placed {
            if rect.intersects(pl, 4) {
                return false;
            }
        }
        true
    };

    let clamped_cx = ideal_cx.clamp(min_cx, max_cx);
    let clamped_cy = ideal_cy.clamp(min_cy, max_cy);
    if is_valid(clamped_cx, clamped_cy) {
        return (clamped_cx, clamped_cy);
    }

    // Safe vertical bands inside card slot bodies and center corridor on the 720×680 playmat
    const SAFE_BANDS_Y: [i32; 9] = [41, 133, 235, 316, 340, 364, 445, 547, 639];
    const DX_STEPS: [i32; 13] = [0, -24, 24, -48, 48, -72, 72, -96, 96, -128, 128, -160, 160];
    const DY_STEPS: [i32; 11] = [0, -10, 10, -20, 20, -30, 30, -42, 42, -56, 56];

    let mut best_pos = (clamped_cx, clamped_cy);
    let mut best_cost = i64::MAX;

    for &dy in &DY_STEPS {
        let cy = (clamped_cy + dy).clamp(min_cy, max_cy);
        for &dx in &DX_STEPS {
            let cx = (clamped_cx + dx).clamp(min_cx, max_cx);
            if is_valid(cx, cy) {
                let ddx = (cx - ideal_cx) as i64;
                let ddy = (cy - ideal_cy) as i64;
                let cost = ddx * ddx + ddy * ddy * 2;
                if cost < best_cost {
                    best_cost = cost;
                    best_pos = (cx, cy);
                }
            }
        }
    }

    for &band_y in &SAFE_BANDS_Y {
        let cy = band_y.clamp(min_cy, max_cy);
        for &dx in &DX_STEPS {
            let cx = (clamped_cx + dx).clamp(min_cx, max_cx);
            if is_valid(cx, cy) {
                let ddx = (cx - ideal_cx) as i64;
                let ddy = (cy - ideal_cy) as i64;
                let cost = ddx * ddx + ddy * ddy * 2;
                if cost < best_cost {
                    best_cost = cost;
                    best_pos = (cx, cy);
                }
            }
        }
    }

    best_pos
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct MaterialTrail {
    d_path: String,
    stroke_color: &'static str,
    is_banish: bool,
    is_shuffle: bool,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct TokenSpawnOverlay {
    key: String,
    side: BoardSide,
    slots: Vec<(i32, i32)>,
    badge_x: i32,
    badge_y: i32,
    badge_w: i32,
    badge_text: String,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct XyzStackVisual {
    side: BoardSide,
    cx: i32,
    cy: i32,
    on_emz: bool,
    is_attaching: bool,
    is_detaching: bool,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum DestVfxKind {
    BanishRift,
    FaceDownLanding,
    DeckRiffle,
    DeckStackLip,
    PlaceFieldZone,
    PlacePendulum,
    AddExtraFaceUp,
    SummonSigil(SummonMechanic),
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq, Eq)]
struct DestVfxItem {
    key: String,
    kind: DestVfxKind,
    dst_side: BoardSide,
    dst_zone: DuelZone,
    x: i32,
    y: i32,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct SubZoneIndicator {
    key: String,
    side: BoardSide,
    zone: DuelZone,
    x: i32,
    y: i32,
    label: &'static str,
    color: &'static str,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct ArcTransition {
    key: String,
    kind: TransitionVisualKind,
    is_cost_or_target: bool,
    src_side: BoardSide,
    src_zone: DuelZone,
    dst_side: BoardSide,
    dst_zone: DuelZone,
    src_x: i32,
    src_y: i32,
    dst_x: i32,
    dst_y: i32,
    d_path: String,
    stroke_color: &'static str,
    marker_url: &'static str,
    is_face_down: bool,
    is_board_wipe: bool,
    wipe_paths: Vec<String>,
    boomerang_path: Option<String>,
    equip_tether: Option<(i32, i32)>,
    #[cfg(test)]
    target_emz: Option<usize>,
    material_trails: Vec<MaterialTrail>,
    column_shift_pair: Option<((i32, i32), (i32, i32))>,
    anchor_x: i32,
    anchor_y: i32,
    badge_x: i32,
    badge_y: i32,
    badge_w: i32,
    badge_text: String,
    show_badge: bool,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct PulseIndicator {
    key: String,
    kind: InSlotVisualKind,
    side: BoardSide,
    zone: DuelZone,
    cx: i32,
    cy: i32,
    leader_y: i32,
    is_chain_link: bool,
    is_temporary: bool,
    is_non_targeting: bool,
    count: CountSpec,
    /// Optional secondary origin `(x, y)` for `CopyEffect` mirror/clone transfer arcs.
    aux_origin: Option<(i32, i32)>,
    /// Optional `(blue_scale_cx, red_scale_cx)` for Pendulum Scale modulation on S/T slots 1 & 5.
    scale_pair_cx: Option<(i32, i32)>,
    /// Optional `(column_x, draw_opposite_side_ring)` for sweeping vertical `NegateColumnBeam`.
    column_beam: Option<(i32, bool)>,
    badge_x: i32,
    badge_y: i32,
    badge_w: i32,
    stroke_color: &'static str,
    badge_text: String,
}

#[derive(Clone, Copy, Default)]
struct OverlayBuildContext<'a> {
    range_start: usize,
    pendulum_step_count: usize,
    card_type: Option<CardType>,
    effect_step_starts: &'a [usize],
    has_xyz_material: bool,
    aura_state: Option<&'a BoardAuraState>,
}

/// Restricts `(prior_steps, active_prefix)` strictly to the current effect / sentence boundary
/// recorded in `ctx.effect_step_starts` so unrelated earlier effects never leak into later ones.
#[inline]
fn scope_prior_and_prefix<'a>(
    prior_steps: &'a [VisualStep],
    active_slice: &'a [VisualStep],
    step_offset: usize,
    ctx: OverlayBuildContext<'_>,
) -> (&'a [VisualStep], &'a [VisualStep]) {
    if ctx.effect_step_starts.is_empty() {
        return (prior_steps, &active_slice[..step_offset]);
    }
    let abs_idx = ctx.range_start + step_offset;
    let eff_start = effect_start_for(ctx.effect_step_starts, abs_idx);
    if eff_start >= ctx.range_start {
        let local_start = (eff_start - ctx.range_start).min(step_offset);
        (&[], &active_slice[local_start..step_offset])
    } else {
        let prior_base = ctx.range_start.saturating_sub(prior_steps.len());
        let drop_prior = eff_start.saturating_sub(prior_base).min(prior_steps.len());
        (&prior_steps[drop_prior..], &active_slice[..step_offset])
    }
}

struct StepAnchorSlots {
    port_totals: [usize; 16],
    /// Flat list of `(src_slot, dst_slot)` for every transition across `step_routes`.
    /// For Chain Link source transitions, `src_slot` is `0` (unused; origin is `(CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY)`).
    transition_slots: Vec<(usize, usize)>,
    /// Flat list of `src_slot` for every non-Chain-Link pulse source across `step_routes`.
    pulse_slots: Vec<usize>,
}

/// Resolves per-step anchor port indices and per-zone port totals across `active_slice`.
///
/// - Chain Link steps (`chain_flags[i] == true`) anchor on the center-corridor Chain Link node
///   and do not consume physical field-zone ports (only destination ports when moving a card).
/// - When a physical-zone step is grammatically anaphoric (`step.is_anaphoric == true`) and shares
///   a source physical zone with a preceding active step in `active_slice` (e.g., `Target -> Destroy`,
///   `Target -> Negate -> Destroy`), it reuses the preceding step's exact slot index instead of
///   allocating a new port so arrows originate directly from the same card slot.
/// - Independent non-anaphoric steps sharing a zone continue to allocate distinct slots and fan out.
fn resolve_step_anchor_slots(
    active_slice: &[VisualStep],
    step_routes: &[StepZoneRoute],
    chain_flags: &[bool],
    suppressed_pulses: &[bool],
) -> StepAnchorSlots {
    let mut port_totals = [0usize; 16];
    let mut prior_step_anchors: [Option<usize>; 16] = [None; 16];
    let mut pulse_occupied = [false; 16];

    let total_transitions: usize = step_routes
        .iter()
        .zip(chain_flags.iter())
        .map(|(r, &is_cl)| {
            if is_cl {
                r.destinations.len()
            } else {
                r.transitions.len()
            }
        })
        .sum();
    let total_pulses: usize = step_routes
        .iter()
        .zip(chain_flags.iter())
        .filter(|(r, &is_cl)| !is_cl && r.transitions.is_empty())
        .map(|(r, _)| r.sources.len())
        .sum();

    let mut transition_slots = Vec::with_capacity(total_transitions);
    let mut pulse_slots = Vec::with_capacity(total_pulses);
    let mut pulse_flat_idx = 0usize;

    for ((step, route), &is_chain_link) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
    {
        if is_chain_link {
            for &dst_k in &route.destinations {
                let dst_zi = board_zone_spec_index(dst_k.side, dst_k.zone);
                let dst_slot = port_totals[dst_zi];
                port_totals[dst_zi] += 1;
                transition_slots.push((0, dst_slot));
            }
            continue;
        }

        // Buffer anchors updated by this step so multiple transitions/sources inside the
        // same step never collapse onto each other, while subsequent anaphoric steps inherit
        // this step's exact slot index.
        let mut step_anchors: [Option<usize>; 16] = [None; 16];

        if !route.transitions.is_empty() {
            let mut step_xyz_dst_anchors: [Option<usize>; 16] = [None; 16];
            for &(src_k, dst_k) in &route.transitions {
                // Self-zone transitions (`Deck -> Deck`, `MoveMonsterZone`, same-side `XyzAttach`,
                // same-side `Equip`) compute their own dedicated sub-zone coordinates and must not
                // inflate `port_totals` or shift co-located in-slot visuals (like `InfoExcavateFan`).
                if src_k == dst_k {
                    transition_slots.push((0, 0));
                    continue;
                }
                let src_zi = board_zone_spec_index(src_k.side, src_k.zone);
                let src_slot = if step.is_anaphoric {
                    if let Some(reused) = prior_step_anchors[src_zi] {
                        reused
                    } else {
                        let slot = port_totals[src_zi];
                        port_totals[src_zi] += 1;
                        slot
                    }
                } else {
                    let slot = port_totals[src_zi];
                    port_totals[src_zi] += 1;
                    slot
                };
                step_anchors[src_zi] = Some(src_slot);

                let dst_zi = board_zone_spec_index(dst_k.side, dst_k.zone);
                let is_xyz_attach_mz = dst_k.zone == DuelZone::MonsterZone
                    && classify_transition_visual(step, dst_k.zone)
                        == TransitionVisualKind::XyzAttach;
                let dst_slot = if is_xyz_attach_mz {
                    if route.transitions.contains(&(dst_k, dst_k)) {
                        // Same-zone attach in this step anchors the stack at `xyz_attach_same_zone_pair`.
                        0
                    } else if let Some(reused) = step_xyz_dst_anchors[dst_zi] {
                        reused
                    } else {
                        let slot = port_totals[dst_zi];
                        port_totals[dst_zi] += 1;
                        step_xyz_dst_anchors[dst_zi] = Some(slot);
                        slot
                    }
                } else {
                    let slot = port_totals[dst_zi];
                    port_totals[dst_zi] += 1;
                    slot
                };
                step_anchors[dst_zi] = Some(dst_slot);

                transition_slots.push((src_slot, dst_slot));
            }
        } else {
            for &src_k in &route.sources {
                let is_suppressed = suppressed_pulses
                    .get(pulse_flat_idx)
                    .copied()
                    .unwrap_or(false);
                pulse_flat_idx += 1;
                if is_suppressed {
                    pulse_slots.push(0);
                    continue;
                }
                let src_zi = board_zone_spec_index(src_k.side, src_k.zone);
                let is_five_slot =
                    matches!(src_k.zone, DuelZone::MonsterZone | DuelZone::SpellTrapZone);
                let can_reuse_anchor =
                    step.is_anaphoric && !(is_five_slot && pulse_occupied[src_zi]);
                let src_slot = if can_reuse_anchor {
                    if let Some(reused) = prior_step_anchors[src_zi] {
                        reused
                    } else {
                        let slot = port_totals[src_zi];
                        port_totals[src_zi] += 1;
                        slot
                    }
                } else {
                    let slot = port_totals[src_zi];
                    port_totals[src_zi] += 1;
                    slot
                };
                pulse_occupied[src_zi] = true;
                step_anchors[src_zi] = Some(src_slot);
                pulse_slots.push(src_slot);
            }
        }

        for zi in 0..16 {
            if let Some(slot) = step_anchors[zi] {
                prior_step_anchors[zi] = Some(slot);
            }
        }
    }

    StepAnchorSlots {
        port_totals,
        transition_slots,
        pulse_slots,
    }
}

fn build_playmat_badge_obstacles(
    chain_link_active: bool,
    center_stage_rect: Option<BadgeRect>,
) -> ([BadgeRect; 28], usize) {
    // 1. Center-corridor side indicator (`▲ OPPONENT` / `▼ YOU`), shared EMZ slots, optional Chain Link node,
    //    optional Center-Stage tabletop widget, and the 3 corner HUD panels (Player LP, Opp LP, Phase Strip)
    // 2. Every visible zone's rim header strip (protects all titles, subtitles, and corner delta pills)
    let mut obstacles = [BadgeRect::new(0, 0, 0, 0); 28];
    let mut obs_len = 0usize;
    obstacles[obs_len] = BadgeRect::new(143, 322, 68, 36);
    obs_len += 1;
    for emz in EMZ_SLOTS {
        obstacles[obs_len] = BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14);
        obs_len += 1;
    }
    if chain_link_active {
        obstacles[obs_len] = BadgeRect::new(
            CHAIN_LINK_NODE_X,
            CHAIN_LINK_NODE_Y,
            CHAIN_LINK_NODE_W,
            CHAIN_LINK_NODE_H,
        );
        obs_len += 1;
    }
    if let Some(cs_rect) = center_stage_rect {
        obstacles[obs_len] = cs_rect;
        obs_len += 1;
    }
    for hud in [PLAYER_LP_HUD, OPP_LP_HUD, PHASE_STRIP_HUD] {
        obstacles[obs_len] = BadgeRect::new(hud.x, hud.y, hud.w, hud.h);
        obs_len += 1;
    }
    for spec in BOARD_ZONE_SPECS.iter() {
        obstacles[obs_len] = BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h);
        obs_len += 1;
    }
    (obstacles, obs_len)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LpHudMood {
    Idle,
    Burn,
    Reflect,
    Heal,
    PayCost,
    Shield,
    DirectHit,
    PierceHit,
    DoubleHit,
    HalveHit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LpHudState {
    pub side: BoardSide,
    pub mood: LpHudMood,
    pub delta_label: Option<String>,
    /// Visual LP gauge fill percentage (`0..=100`).
    pub gauge_pct: u8,
    /// Animated damage/drain/heal preview chunk percentage inside the LP gauge bar.
    pub delta_pct: u8,
}

impl LpHudState {
    const fn idle(side: BoardSide) -> Self {
        Self {
            side,
            mood: LpHudMood::Idle,
            delta_label: None,
            gauge_pct: 100,
            delta_pct: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LpOverlayVisualKind {
    Burn,
    Reflect,
    Heal,
    PayCost,
    DirectAttack,
    PiercingDamage,
    PreventDamage,
    DoubleDamage,
    HalveDamage,
}

impl LpOverlayVisualKind {
    pub const fn id_slug(self) -> &'static str {
        match self {
            Self::Burn => "burn",
            Self::Reflect => "reflect",
            Self::Heal => "heal",
            Self::PayCost => "pay",
            Self::DirectAttack => "direct",
            Self::PiercingDamage => "pierce",
            Self::PreventDamage => "shield",
            Self::DoubleDamage => "double",
            Self::HalveDamage => "halve",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LpTrajectoryOverlay {
    pub key: String,
    pub kind: LpOverlayVisualKind,
    pub target_side: BoardSide,
    pub d_path: String,
    /// Mirror barrier reflection point `(x, y)` for `LpOverlayVisualKind::Reflect`.
    pub mirror_pt: Option<(i32, i32)>,
    /// Pierced horizontal DEF monster coordinate `(x, y)` for `LpOverlayVisualKind::PiercingDamage`.
    pub pierce_def_pt: Option<(i32, i32)>,
    /// Optional midpoint modifier coordinate `(x, y)` for `DoubleDamage` / `HalveDamage`.
    pub modifier_pt: Option<(i32, i32)>,
    pub impact_x: i32,
    pub impact_y: i32,
    pub stroke_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CenterStageOverlay {
    pub kind: CenterStageWidgetKind,
    pub rect: BadgeRect,
    pub cx: i32,
    pub cy: i32,
    pub title: &'static str,
    pub subtitle: String,
    pub accent_color: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PhaseStripState {
    pub active: bool,
    pub skipped_phase: Option<DuelPhase>,
    pub skips_whole_turn: bool,
    pub ends_battle_phase: bool,
    pub delayed_phase: Option<DuelPhase>,
    pub affected_players: Option<PhaseStripTarget>,
    pub header_label: String,
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct BoardOverlayGeometry {
    arcs: Vec<ArcTransition>,
    dest_vfx_items: Vec<DestVfxItem>,
    pulses: Vec<PulseIndicator>,
    token_spawns: Vec<TokenSpawnOverlay>,
    xyz_stacks: Vec<XyzStackVisual>,
    sub_zone_indicators: Vec<SubZoneIndicator>,
    emz_summon_accent: [Option<(&'static str, SummonMechanic)>; 2],
    chain_link_active: bool,
    player_lp: LpHudState,
    opp_lp: LpHudState,
    lp_trajectories: Vec<LpTrajectoryOverlay>,
    center_stage: Option<CenterStageOverlay>,
    phase_strip: PhaseStripState,
    aura_overlays: BoardAuraGeometry,
    #[cfg(test)]
    port_totals: [usize; 16],
}

#[cfg(test)]
fn build_board_overlays(active_slice: &[VisualStep]) -> BoardOverlayGeometry {
    build_board_overlays_with_context(&[], active_slice)
}

/// Computes the SVG path `d` and floating-badge anchor `(anchor_x, anchor_y)` for a move/removal
/// arc originating at the exact center of the Chain Link node `(CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY)`.
///
/// Every path exits horizontally out of the open middle band of `#chain-link-node` so neither the
/// stroke nor its dark backdrop halo collides with `"CHAIN LINK"`, `"ANY ZONE"`, `EMZ Left`, the
/// `"OPP MONSTER ZONES (1–5)"` rim title, or the center `▲ OPPONENT / ▼ YOU` divider badge.
fn build_chain_link_arc_path(dst_x: i32, dst_y: i32, t_idx: usize) -> (String, (i32, i32)) {
    let src_x = CHAIN_LINK_NODE_CX;
    let src_y = CHAIN_LINK_NODE_CY;
    let offset = (t_idx as i32) * 10;

    if dst_x < 240 && dst_y > 286 && dst_y <= 388 {
        // Left-flank Banish corridor (`O.BAN`): exit left from the Negate ring, thread the
        // corridor below `EMZ Left` (`y..375`) and above `MAIN MONSTER ZONES` (`y=394..`), then
        // sweep cleanly up into `O.BAN` while clearing `▲ OPPONENT / ▼ YOU` and `OPP MONSTER ZONES`.
        let mid_y = (388 - offset).clamp(378, 390);
        let c4_y = (385 - offset).clamp(368, 388);
        let d_path = format!(
            "M {src_x} {src_y} C 296 338, 312 394, 292 {mid_y} S 120 {c4_y}, {dst_x} {dst_y}"
        );
        // Midpoint of second cubic segment `(292, mid_y) -> (dst_x, dst_y)` with reflected c3 `(272, 2*mid_y - 394)`
        let c3_y = 2 * mid_y - 394;
        let anchor_x = (292 + 3 * 272 + 3 * 120 + dst_x) / 8;
        let anchor_y = (mid_y + 3 * c3_y + 3 * c4_y + dst_y) / 8;
        (d_path, (anchor_x, anchor_y))
    } else if dst_x < 240 && dst_y < 184 {
        // Left-flank upper Deck destination (`O.DCK`): exit horizontally left out of Chain Link,
        // rise through the empty corridor between `EMZ Left` and `CHAIN LINK` and strictly to the
        // right of both `OPP MONSTER ZONES (1–5)` and `OPP SPELL / TRAP & PENDULUM ZONES` rim titles
        // (`x > 304` across `y=168..184`), then arch cleanly through the upper S&T slot band into `O.DCK`.
        let c2_y = (220 - offset).clamp(206, 222);
        let mid_y = (152 - offset).clamp(138, 154);
        let c4_y = (124 - offset).clamp(108, 126);
        let d_path = format!(
            "M {src_x} {src_y} C 290 348, 306 {c2_y}, 316 {mid_y} S 210 {c4_y}, {dst_x} {dst_y}"
        );
        // Midpoint of second cubic segment `(316, mid_y) -> (dst_x, dst_y)` with reflected c3 `(326, 2*mid_y - c2_y)`
        let c3_x = 2 * 316 - 306;
        let c3_y = 2 * mid_y - c2_y;
        let anchor_x = (316 + 3 * c3_x + 3 * 210 + dst_x) / 8;
        let anchor_y = (mid_y + 3 * c3_y + 3 * c4_y + dst_y) / 8;
        (d_path, (anchor_x, anchor_y))
    } else if dst_x < 240 && dst_y <= 286 {
        // Left-flank upper GY destination (`O.GY`): exit horizontally left out of Chain Link,
        // rise through the gap between `EMZ Left` and `#chain-link-node`, cross the empty right half
        // of the `OPP MONSTER ZONES` rim strictly clear of its left title, and arch into `O.GY`.
        let (c1_x, c1_y, c2_x, c2_y) = (296, 344, 318, 178 - offset);
        let d_path = format!("M {src_x} {src_y} C {c1_x} {c1_y}, {c2_x} {c2_y}, {dst_x} {dst_y}");
        // Evaluate cubic Bezier at t = 0.72 so the floating badge sits cleanly along the upper arch
        let t = 0.72_f32;
        let u = 1.0 - t;
        let ax = u * u * u * (src_x as f32)
            + 3.0 * u * u * t * (c1_x as f32)
            + 3.0 * u * t * t * (c2_x as f32)
            + t * t * t * (dst_x as f32);
        let ay = u * u * u * (src_y as f32)
            + 3.0 * u * u * t * (c1_y as f32)
            + 3.0 * u * t * t * (c2_y as f32)
            + t * t * t * (dst_y as f32);
        (d_path, (ax.round() as i32, ay.round() as i32))
    } else if dst_x > 480 {
        let (c1_x, c1_y, c2_x, c2_y) = if dst_y < PLAYMAT_CENTER_Y {
            (424, 336, 402, 178 - offset)
        } else {
            (424, 344, 402, 502 + offset)
        };
        let d_path = format!("M {src_x} {src_y} C {c1_x} {c1_y}, {c2_x} {c2_y}, {dst_x} {dst_y}");
        let anchor_x = (src_x + 3 * c1_x + 3 * c2_x + dst_x) / 8;
        let anchor_y = (src_y + 3 * c1_y + 3 * c2_y + dst_y) / 8;
        (d_path, (anchor_x, anchor_y))
    } else {
        let mid_y = (src_y + dst_y) / 2;
        let (c1_x, c1_y, c2_x, c2_y) = if dst_y < PLAYMAT_CENTER_Y {
            (302, 336, 302, mid_y - offset)
        } else {
            (418, 344, 418, mid_y + offset)
        };
        let d_path = format!("M {src_x} {src_y} C {c1_x} {c1_y}, {c2_x} {c2_y}, {dst_x} {dst_y}");
        let anchor_x = (src_x + 3 * c1_x + 3 * c2_x + dst_x) / 8;
        let anchor_y = (src_y + 3 * c1_y + 3 * c2_y + dst_y) / 8;
        (d_path, (anchor_x, anchor_y))
    }
}

#[cfg(test)]
fn build_board_overlays_with_context(
    prior_steps: &[VisualStep],
    active_slice: &[VisualStep],
) -> BoardOverlayGeometry {
    let chain_flags = resolve_chain_link_step_flags(prior_steps, active_slice);
    build_board_overlays_with_context_and_flags(
        prior_steps,
        active_slice,
        &chain_flags,
        OverlayBuildContext::default(),
    )
}

#[cfg(test)]
fn build_board_overlays_for_card(
    prior_steps: &[VisualStep],
    active_slice: &[VisualStep],
    range_start: usize,
    pendulum_step_count: usize,
    card_type: Option<CardType>,
    effect_step_starts: &[usize],
) -> BoardOverlayGeometry {
    let chain_flags = resolve_chain_link_step_flags(prior_steps, active_slice);
    build_board_overlays_with_context_and_flags(
        prior_steps,
        active_slice,
        &chain_flags,
        OverlayBuildContext {
            range_start,
            pendulum_step_count,
            card_type,
            effect_step_starts,
            has_xyz_material: is_xyz_material_active(prior_steps)
                || is_xyz_material_active(active_slice),
            aura_state: None,
        },
    )
}

fn compute_reflect_mirror_pt(side: BoardSide) -> (i32, i32) {
    if side == BoardSide::Opponent {
        // Centered in Player MZ slot body (`y = 410..488`), clearing the rim header (`394..410`) and EMZ (`305..375`).
        (290, 438)
    } else {
        (PLAYMAT_WIDTH - 290, PLAYMAT_HEIGHT - 438)
    }
}

fn compute_pierce_def_pt(side: BoardSide) -> (i32, i32) {
    if side == BoardSide::Opponent {
        (451, 235)
    } else {
        (269, 445)
    }
}

fn compute_combat_modifier_ctrl_pt(side: BoardSide) -> (i32, i32) {
    if side == BoardSide::Opponent {
        (560, 210)
    } else {
        (160, 470)
    }
}

fn compute_combat_modifier_pt(side: BoardSide) -> (i32, i32) {
    let hud = lp_hud_spec(side);
    let (sx, sy) = if side == BoardSide::Opponent {
        (360, 445)
    } else {
        (360, 235)
    };
    let (dx, dy) = (hud.port_x, hud.port_y);
    let (cx, cy) = compute_combat_modifier_ctrl_pt(side);
    ((sx + 2 * cx + dx) / 4, (sy + 2 * cy + dy) / 4)
}

/// Bounding box covering the animated deflected incoming-damage sparks outside
/// `#player-lp-hud` / `#opp-lp-hud` when `LpHudMood::Shield` (`PreventDamage`) is active.
fn compute_prevent_damage_spark_rect(side: BoardSide) -> BadgeRect {
    let hud = lp_hud_spec(side);
    if side == BoardSide::Player {
        // Sparks launch from `hud.y - 20` (with r=3.2 + stroke -> top ~`hud.y - 24`) down to `hud.y`.
        BadgeRect::from_center(hud.cx, hud.y - 12, 98, 28)
    } else {
        // Mirrored: sparks launch from `hud.y + hud.h + 20` (bottom ~`hud.y + hud.h + 24`) up to `hud.y + hud.h`.
        BadgeRect::from_center(hud.cx, hud.y + hud.h + 12, 98, 28)
    }
}

fn is_column_negate_step(
    step: &VisualStep,
    route: &StepZoneRoute,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> bool {
    if step.action != ActionKind::Negate
        || step.is_any_zone_activation
        || step.negate_scope == NegateScope::Attack
        || step.negates_summon
        || step.negate_scope == NegateScope::Summon
        || step.item_class != AffectedItemClass::SpellTrap
    {
        return false;
    }
    let has_prior_monster_target_or_negate =
        prior_steps.iter().chain(active_prefix.iter()).any(|p| {
            matches!(p.action, ActionKind::Target | ActionKind::Negate)
                && p.item_class != AffectedItemClass::SpellTrap
                && (p.from_zones.contains(&DuelZone::MonsterZone)
                    || p.from_zones.contains(&DuelZone::Field))
        });
    let spans_both_st_sides = route.sources.contains(&BoardZoneKey::new(
        BoardSide::Player,
        DuelZone::SpellTrapZone,
    )) && route.sources.contains(&BoardZoneKey::new(
        BoardSide::Opponent,
        DuelZone::SpellTrapZone,
    ));
    (has_prior_monster_target_or_negate && step.conjunction == Some(ConjunctionKind::Then))
        || (has_prior_monster_target_or_negate && spans_both_st_sides)
}

fn resolve_copy_source_origin(
    step: &VisualStep,
    dst_key: BoardZoneKey,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> Option<(i32, i32)> {
    for prev in active_prefix.iter().rev().chain(prior_steps.iter().rev()) {
        if matches!(
            prev.action,
            ActionKind::Target | ActionKind::Move | ActionKind::RevealOrLook
        ) {
            let prev_route = resolve_step_zone_route(prev);
            for &src in &prev_route.sources {
                if src != dst_key {
                    return Some(resolve_zone_port(src.side, src.zone, 0, 1));
                }
            }
        }
    }
    for &fz in &step.from_zones {
        for &mapped in expand_step_board_zones(step, fz, false) {
            let src_side = if step.from_controller == TargetController::OpponentControl {
                BoardSide::Opponent
            } else {
                dst_key.side
            };
            let cand = BoardZoneKey::new(src_side, mapped);
            if cand != dst_key {
                return Some(resolve_zone_port(cand.side, cand.zone, 0, 1));
            }
        }
    }
    None
}

fn is_non_targeting_selection_step(
    step: &VisualStep,
    is_chain_link: bool,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> bool {
    if is_chain_link || step.timing != StepTiming::Resolution || step.targets_self {
        return false;
    }
    if !matches!(
        step.action,
        ActionKind::ChangeStat
            | ActionKind::ChangePosition
            | ActionKind::Negate
            | ActionKind::ChangeLevelRankScale
            | ActionKind::CopyOrChangeProperty
            | ActionKind::CounterAction
    ) {
        return false;
    }
    if step.is_board_wipe
        || step.count == CountSpec::All
        || step.negate_scope == NegateScope::Attack
        || step.negates_summon
    {
        return false;
    }
    let has_prior_target = prior_steps
        .iter()
        .chain(active_prefix.iter())
        .any(|p| p.action == ActionKind::Target);
    let effective_ctrl = if step.from_controller.is_specified() {
        step.from_controller
    } else {
        step.affected_controller
    };
    !has_prior_target && effective_ctrl == TargetController::OpponentControl
}

struct InSlotClassifyCtx<'a> {
    route: &'a StepZoneRoute,
    is_chain_link: bool,
    is_pend_scale: bool,
    card_type: Option<CardType>,
    prior_steps: &'a [VisualStep],
    active_prefix: &'a [VisualStep],
}

/// Pure structured-IR classifier mapping an in-place `VisualStep` + zone context into its
/// mechanic-specific `InSlotVisualKind` (zero string matching).
fn classify_in_slot_visual(
    step: &VisualStep,
    src_key: BoardZoneKey,
    cctx: &InSlotClassifyCtx<'_>,
) -> InSlotVisualKind {
    if cctx.is_chain_link {
        return if step.action == ActionKind::Negate {
            InSlotVisualKind::NegateChainLink
        } else {
            InSlotVisualKind::GenericPulse
        };
    }

    match step.action {
        ActionKind::ChangeStat => match step.sub_detail {
            SubActionDetail::StatGain => InSlotVisualKind::StatGain,
            SubActionDetail::StatLose => InSlotVisualKind::StatLose,
            SubActionDetail::StatSetZero => InSlotVisualKind::StatSetZero,
            SubActionDetail::StatDouble => InSlotVisualKind::StatDouble,
            SubActionDetail::StatHalve => InSlotVisualKind::StatHalve,
            SubActionDetail::StatSwitch => InSlotVisualKind::StatSwitch,
            SubActionDetail::StatBecome | SubActionDetail::None => InSlotVisualKind::StatBecome,
            _ => InSlotVisualKind::StatBecome,
        },
        ActionKind::ChangePosition => match step.sub_detail {
            SubActionDetail::ToDefensePosition => InSlotVisualKind::PosToDefense,
            SubActionDetail::ToAttackPosition => InSlotVisualKind::PosToAttack,
            SubActionDetail::FlipFaceDown => InSlotVisualKind::PosFlipFaceDown,
            SubActionDetail::FlipFaceUp => InSlotVisualKind::PosFlipFaceUp,
            SubActionDetail::SwitchBattlePosition | SubActionDetail::None => {
                if step.is_face_down {
                    InSlotVisualKind::PosFlipFaceDown
                } else {
                    InSlotVisualKind::PosSwitch
                }
            }
            _ => InSlotVisualKind::PosSwitch,
        },
        ActionKind::ChangeLevelRankScale => {
            if cctx.is_pend_scale {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => InSlotVisualKind::PendulumScaleIncrease,
                    SubActionDetail::DecreaseLevel => InSlotVisualKind::PendulumScaleDecrease,
                    _ => InSlotVisualKind::PendulumScaleModulate,
                }
            } else {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => InSlotVisualKind::LevelIncrease,
                    SubActionDetail::DecreaseLevel => InSlotVisualKind::LevelDecrease,
                    _ => InSlotVisualKind::LevelModulate,
                }
            }
        }
        ActionKind::CounterAction => match step.sub_detail {
            SubActionDetail::RemoveCounter => InSlotVisualKind::CounterRemove,
            SubActionDetail::DistributeCounters => InSlotVisualKind::CounterDistribute,
            _ => InSlotVisualKind::CounterPlace,
        },
        ActionKind::BattleModifier => match step.sub_detail {
            SubActionDetail::MultiAttack => InSlotVisualKind::BattleMultiAttack,
            SubActionDetail::RedirectOrForceAttack => InSlotVisualKind::BattleRedirectOrLock,
            SubActionDetail::DefensePositionAttack => {
                InSlotVisualKind::BattleDefAttack { apply_def: false }
            }
            SubActionDetail::DefensePositionAttackApplyDef => {
                InSlotVisualKind::BattleDefAttack { apply_def: true }
            }
            _ => InSlotVisualKind::BattleGeneric,
        },
        ActionKind::CopyOrChangeProperty => {
            let is_trap_card = cctx.card_type.is_some_and(|ct| ct.contains(CardType::TRAP));
            match step.sub_detail {
                SubActionDetail::CopyEffect => InSlotVisualKind::CopyEffect,
                SubActionDetail::BecomeName => InSlotVisualKind::PropBecomeName,
                SubActionDetail::TreatAsTuner => InSlotVisualKind::PropTreatAsTuner,
                SubActionDetail::MaterialExtension => InSlotVisualKind::PropMaterialExtension,
                SubActionDetail::ChangeAttributeOrRace => {
                    if is_trap_card && step.item_class == AffectedItemClass::SpellTrap {
                        InSlotVisualKind::PropTrapMonsterShimmer
                    } else {
                        InSlotVisualKind::PropChangeAttrOrRace
                    }
                }
                _ => {
                    if is_trap_card {
                        InSlotVisualKind::PropTrapMonsterShimmer
                    } else {
                        InSlotVisualKind::PropChangeAttrOrRace
                    }
                }
            }
        }
        ActionKind::RevealOrLook => match step.sub_detail {
            SubActionDetail::LookAtDeckOrHand => InSlotVisualKind::InfoLookScan,
            _ => InSlotVisualKind::InfoRevealFan,
        },
        ActionKind::Move => {
            if step.move_reason == Some(MoveReason::Excavate) {
                InSlotVisualKind::InfoExcavateFan
            } else {
                InSlotVisualKind::GenericPulse
            }
        }
        ActionKind::Target => InSlotVisualKind::TargetCrosshair,
        ActionKind::Negate => {
            if step.negate_scope == NegateScope::Attack {
                InSlotVisualKind::NegateAttack
            } else if step.negates_summon || step.negate_scope == NegateScope::Summon {
                InSlotVisualKind::NegateSummon
            } else if src_key.zone == DuelZone::GY {
                InSlotVisualKind::NegateGySeal
            } else if is_column_negate_step(step, cctx.route, cctx.prior_steps, cctx.active_prefix)
            {
                InSlotVisualKind::NegateColumnBeam
            } else {
                InSlotVisualKind::NegateOnBoard
            }
        }
        _ => InSlotVisualKind::GenericPulse,
    }
}

#[inline]
fn should_anchor_extra_deck_emz(step: &VisualStep, src_zone: DuelZone, dst_zone: DuelZone) -> bool {
    dst_zone == DuelZone::MonsterZone
        && (step.summon_mechanic.is_extra_deck_summon()
            || (src_zone == DuelZone::ExtraDeck
                && step.move_reason == Some(MoveReason::SpecialSummon)))
}

struct DeckLoopGeometry {
    d_path: String,
    src: (i32, i32),
    dst: (i32, i32),
    anchor: (i32, i32),
}

/// Builds a 180° point-symmetric Deck -> Deck loop path (`d_path`, `src`, `dst`, `anchor`)
/// so Deck stacking (Top ▲ / Bottom ▼) and riffle-shuffling animate cleanly inside the playmat.
fn build_deck_stack_loop_path(side: BoardSide, kind: TransitionVisualKind) -> DeckLoopGeometry {
    let spec = board_zone_spec(side, DuelZone::Deck);
    let cx = spec.x + spec.w / 2;
    let cy = spec.slot_cy;
    let dir_x: i32 = if side == BoardSide::Player { -1 } else { 1 };
    let dir_y: i32 = if side == BoardSide::Player { -1 } else { 1 };
    let (sx, sy, c1x, c1y, c2x, c2y, dx, dy) = match kind {
        TransitionVisualKind::DeckStackTop => (
            cx,
            cy + dir_y * 8,
            cx + dir_x * 48,
            cy + dir_y * 28,
            cx + dir_x * 40,
            cy + dir_y * 32,
            cx,
            cy + dir_y * 20,
        ),
        TransitionVisualKind::DeckStackBottom => (
            cx,
            cy + dir_y * 12,
            cx + dir_x * 48,
            cy + dir_y * 8,
            cx + dir_x * 48,
            cy - dir_y * 24,
            cx,
            cy - dir_y * 20,
        ),
        _ => (
            cx,
            cy + dir_y * 14,
            cx + dir_x * 48,
            cy + dir_y * 20,
            cx + dir_x * 48,
            cy - dir_y * 20,
            cx,
            cy - dir_y * 14,
        ),
    };
    let d_path = format!("M {sx} {sy} C {c1x} {c1y}, {c2x} {c2y}, {dx} {dy}");
    let anchor_x = (sx + 3 * c1x + 3 * c2x + dx) / 8;
    let anchor_y = (sy + 3 * c1y + 3 * c2y + dy) / 8;
    DeckLoopGeometry {
        d_path,
        src: (sx, sy),
        dst: (dx, dy),
        anchor: (anchor_x, anchor_y),
    }
}

/// Builds synchronized multi-card board-wipe trajectories fanning out of all 5 slots (or 3 hand cards)
/// into the destination `(dst_x, dst_y)`.
fn build_board_wipe_paths(
    src_key: BoardZoneKey,
    dst_x: i32,
    dst_y: i32,
    arc_offset: i32,
) -> Vec<String> {
    let spec = board_zone_spec(src_key.side, src_key.zone);
    let sy = spec.slot_cy;
    let mut xs = Vec::with_capacity(5);
    if spec.slot_count == 5 {
        for &px in &PLAYER_5SLOT_X {
            let x = if src_key.side == BoardSide::Player {
                px
            } else {
                PLAYMAT_WIDTH - px
            };
            xs.push(x);
        }
    } else if src_key.zone == DuelZone::Hand {
        let base_cx = spec.x + spec.w / 2;
        for dx in [-24, 0, 24] {
            xs.push(base_cx + dx);
        }
    } else {
        xs.push(spec.x + spec.w / 2);
    }

    let dir_y: i32 = if sy >= PLAYMAT_CENTER_Y { -1 } else { 1 };
    let mut paths = Vec::with_capacity(xs.len());
    for (idx, &sx) in xs.iter().enumerate() {
        let mid_x = (sx + dst_x) / 2;
        let mid_y = (sy + dst_y) / 2 + dir_y * (22 + (idx as i32) * 5 + arc_offset / 2);
        paths.push(format!("M {sx} {sy} Q {mid_x} {mid_y} {dst_x} {dst_y}"));
    }
    paths
}

/// Builds the pulsing dotted boomerang return arc for `SubActionDetail::TemporaryBanishUntilEndPhase`
/// curving cleanly opposite to the outbound banish trajectory.
fn build_boomerang_return_path(
    src_x: i32,
    src_y: i32,
    dst_x: i32,
    dst_y: i32,
    ctrl_x: i32,
    ctrl_y: i32,
) -> String {
    let mid_x = (src_x + dst_x) / 2;
    let mid_y = (src_y + dst_y) / 2;
    let ret_cx = (2 * mid_x - ctrl_x).clamp(24, PLAYMAT_WIDTH - 24);
    let ret_cy = (2 * mid_y - ctrl_y).clamp(24, PLAYMAT_HEIGHT - 24);
    format!("M {dst_x} {dst_y} Q {ret_cx} {ret_cy} {src_x} {src_y}")
}

/// Resolves the equipped MonsterZone slot center `(mx, my)` targeted by `MoveReason::Equip`.
#[inline]
fn resolve_equip_tether_target(step: &VisualStep, dst_side: BoardSide) -> (i32, i32) {
    let equipped_side = if step.targets_self
        || (step.from_zones.contains(&DuelZone::MonsterZone)
            && step.to_controller == TargetController::SelfControl)
    {
        BoardSide::Player
    } else if step.affected_controller == TargetController::OpponentControl
        || (step.from_controller == TargetController::OpponentControl
            && step.to_controller != TargetController::SelfControl)
    {
        BoardSide::Opponent
    } else {
        dst_side
    };
    let spec = board_zone_spec(equipped_side, DuelZone::MonsterZone);
    (PLAYMAT_CENTER_X, spec.slot_cy)
}

/// Builds converging material trails feeding into an Extra Deck / Ritual summon arrival point `(dst_x, dst_y)`.
fn build_material_trails(
    step: &VisualStep,
    dst_side: BoardSide,
    dst_x: i32,
    dst_y: i32,
    route: &StepZoneRoute,
    include_opp_field_trail: bool,
) -> Vec<MaterialTrail> {
    let is_banish = step.sub_detail == SubActionDetail::ByBanishingMaterials;
    let is_shuffle = step.sub_detail == SubActionDetail::ByShufflingMaterials;
    let needs_trails = step.uses_self_as_material
        || step.uses_opponent_field_as_material
        || is_banish
        || is_shuffle;
    if !needs_trails {
        return Vec::new();
    }

    let stroke_color = if is_banish {
        "#A855F7"
    } else if is_shuffle {
        "#818CF8"
    } else {
        TransitionVisualKind::SpecialSummon(step.summon_mechanic).accent_color(false)
    };

    let mut origins: Vec<BoardZoneKey> = Vec::with_capacity(4);
    let mut push_origin = |key: BoardZoneKey| {
        if !origins.contains(&key) {
            origins.push(key);
        }
    };

    if step.uses_self_as_material {
        push_origin(BoardZoneKey::new(dst_side, DuelZone::MonsterZone));
    }
    if step.uses_opponent_field_as_material {
        // Emit Opponent MZ as a converging material trail whenever Opponent MZ is not rendered as a standalone arc.
        let opp_mz = BoardZoneKey::new(dst_side.mirrored(), DuelZone::MonsterZone);
        if include_opp_field_trail || !route.transitions.iter().any(|(s, _)| *s == opp_mz) {
            push_origin(opp_mz);
        }
        // Cards like Super Polymerization use monsters from EITHER field — include Player MZ too.
        push_origin(BoardZoneKey::new(dst_side, DuelZone::MonsterZone));
    }
    if is_banish {
        push_origin(BoardZoneKey::new(dst_side, DuelZone::GY));
        push_origin(BoardZoneKey::new(dst_side, DuelZone::MonsterZone));
    } else if is_shuffle {
        push_origin(BoardZoneKey::new(dst_side, DuelZone::GY));
        push_origin(BoardZoneKey::new(dst_side, DuelZone::Banished));
    }

    let mut trails = Vec::with_capacity(origins.len());
    for (idx, origin) in origins.into_iter().enumerate() {
        let (ox, oy) = resolve_zone_port(origin.side, origin.zone, idx, 2);
        if (ox - dst_x).abs() <= 4 && (oy - dst_y).abs() <= 4 {
            continue;
        }
        let mid_x = (ox + dst_x) / 2;
        let mid_y = (oy + dst_y) / 2;
        let curve_dx = if idx.is_multiple_of(2) { -22 } else { 22 };
        let cx = (mid_x + curve_dx).clamp(24, PLAYMAT_WIDTH - 24);
        let cy = mid_y;
        trails.push(MaterialTrail {
            d_path: format!("M {ox} {oy} Q {cx} {cy} {dst_x} {dst_y}"),
            stroke_color,
            is_banish,
            is_shuffle,
        });
    }
    trails
}

fn push_unique_xyz_stack(stacks: &mut Vec<XyzStackVisual>, candidate: XyzStackVisual) {
    if let Some(existing) = stacks.iter_mut().find(|s| {
        s.side == candidate.side
            && s.on_emz == candidate.on_emz
            && (s.cx - candidate.cx).abs() <= 6
            && (s.cy - candidate.cy).abs() <= 6
    }) {
        existing.is_attaching |= candidate.is_attaching;
        existing.is_detaching |= candidate.is_detaching;
    } else {
        stacks.push(candidate);
    }
}

/// Vertical center offset of `InfoExcavateFan`'s `TOP N` pill from `slot_cy` (`+9` Player, `-9` Opponent)
/// so it maintains generous separation from outer/inner `SubZoneIndicator` pills (`▼ BTM` / `▲ TOP`).
const INFO_EXCAVATE_PILL_OFFSET_Y: i32 = 9;

#[cfg(test)]
#[inline]
const fn info_excavate_top_pill_rect(side: BoardSide, cx: i32, cy: i32) -> BadgeRect {
    let dir_y: i32 = match side {
        BoardSide::Player => -1,
        BoardSide::Opponent => 1,
    };
    let pill_cy = cy - dir_y * INFO_EXCAVATE_PILL_OFFSET_Y;
    BadgeRect::from_center(cx, pill_cy, 34, 12)
}

#[inline]
const fn is_single_slot_flank_zone(zone: DuelZone) -> bool {
    matches!(
        zone,
        DuelZone::Banished | DuelZone::GY | DuelZone::Deck | DuelZone::ExtraDeck | DuelZone::Field
    )
}

#[inline]
const fn delayed_phase_return_label(phase: Option<DuelPhase>) -> &'static str {
    match phase {
        Some(DuelPhase::Draw) => "DP ↩",
        Some(DuelPhase::Standby) => "SP ↩",
        Some(DuelPhase::Main1) => "MP1 ↩",
        Some(DuelPhase::Battle) => "BP ↩",
        Some(DuelPhase::Main2) => "MP2 ↩",
        Some(DuelPhase::End) | None => "EP ↩",
    }
}

#[inline]
fn is_emz_slot_lit(
    emz_active: bool,
    emz_summon_accent: &[Option<(&'static str, SummonMechanic)>; 2],
    slot_idx: usize,
) -> bool {
    if emz_summon_accent.iter().any(Option::is_some) {
        emz_summon_accent[slot_idx].is_some()
    } else {
        emz_active
    }
}

/// Computes exact 180°-symmetric origin beam, chevron, gradient, and CSS animation class
/// for `TransitionVisualKind::Tribute` on Player vs. Opponent Monster/Field slots.
#[inline]
const fn tribute_origin_beam_geometry(
    side: BoardSide,
    sy: i32,
) -> (i32, i32, i32, &'static str, &'static str) {
    match side {
        BoardSide::Player => (
            sy - 34,
            sy - 4,
            sy - 14,
            "url(#tribute-beam-grad)",
            "duel-anim-tribute-beam",
        ),
        BoardSide::Opponent => (
            sy - 4,
            sy + 4,
            sy + 14,
            "url(#tribute-beam-grad-opp)",
            "duel-anim-tribute-beam-opp",
        ),
    }
}

fn push_unique_dest_vfx(
    items: &mut Vec<DestVfxItem>,
    kind: DestVfxKind,
    dst_side: BoardSide,
    dst_zone: DuelZone,
    x: i32,
    y: i32,
) {
    let spec = board_zone_spec(dst_side, dst_zone);
    let flank_cx = spec.x + spec.w / 2;
    let flank_cy = spec.slot_cy;

    let (vx, vy, already_present) = match kind {
        DestVfxKind::BanishRift
        | DestVfxKind::DeckRiffle
        | DestVfxKind::PlaceFieldZone
        | DestVfxKind::AddExtraFaceUp => (
            flank_cx,
            flank_cy,
            items
                .iter()
                .any(|it| it.kind == kind && it.dst_side == dst_side && it.dst_zone == dst_zone),
        ),
        DestVfxKind::DeckStackLip => (
            flank_cx,
            y,
            items.iter().any(|it| {
                it.kind == kind && it.dst_side == dst_side && it.dst_zone == dst_zone && it.y == y
            }),
        ),
        DestVfxKind::FaceDownLanding => {
            if is_single_slot_flank_zone(dst_zone) {
                (
                    flank_cx,
                    flank_cy,
                    items.iter().any(|it| {
                        it.kind == kind && it.dst_side == dst_side && it.dst_zone == dst_zone
                    }),
                )
            } else {
                (
                    x,
                    y,
                    items.iter().any(|it| {
                        it.kind == kind
                            && it.dst_side == dst_side
                            && it.dst_zone == dst_zone
                            && it.x == x
                            && it.y == y
                    }),
                )
            }
        }
        DestVfxKind::PlacePendulum | DestVfxKind::SummonSigil(_) => (
            x,
            y,
            items
                .iter()
                .any(|it| it.kind == kind && it.x == x && it.y == y),
        ),
    };

    if !already_present {
        items.push(DestVfxItem {
            key: format!(
                "dest-vfx-{}-{}-{}",
                dst_side.id_prefix(),
                dst_zone.id_str(),
                items.len()
            ),
            kind,
            dst_side,
            dst_zone,
            x: vx,
            y: vy,
        });
    }
}

fn collect_deduplicated_dest_vfx(arcs: &[ArcTransition]) -> Vec<DestVfxItem> {
    let mut items = Vec::with_capacity(arcs.len() * 2);
    for arc in arcs {
        if matches!(
            arc.kind,
            TransitionVisualKind::Banish | TransitionVisualKind::BanishTemp
        ) {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::BanishRift,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if arc.is_face_down {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::FaceDownLanding,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if arc.kind == TransitionVisualKind::ReturnSpin && arc.dst_zone == DuelZone::Deck {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::DeckRiffle,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if matches!(
            arc.kind,
            TransitionVisualKind::DeckStackTop | TransitionVisualKind::DeckStackBottom
        ) && arc.dst_zone == DuelZone::Deck
        {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::DeckStackLip,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if arc.kind == TransitionVisualKind::PlaceFieldZone {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::PlaceFieldZone,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if arc.kind == TransitionVisualKind::PlacePendulum {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::PlacePendulum,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if arc.kind == TransitionVisualKind::AddExtraFaceUp {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::AddExtraFaceUp,
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
        if let TransitionVisualKind::SpecialSummon(
            mech @ (SummonMechanic::Fusion
            | SummonMechanic::Ritual
            | SummonMechanic::Synchro
            | SummonMechanic::Xyz
            | SummonMechanic::Pendulum
            | SummonMechanic::Link),
        ) = arc.kind
        {
            push_unique_dest_vfx(
                &mut items,
                DestVfxKind::SummonSigil(mech),
                arc.dst_side,
                arc.dst_zone,
                arc.dst_x,
                arc.dst_y,
            );
        }
    }
    items
}

fn push_unique_sub_zone_indicator(
    indicators: &mut Vec<SubZoneIndicator>,
    side: BoardSide,
    zone: DuelZone,
    label: &'static str,
    color: &'static str,
    placed_badges: &mut Vec<BadgeRect>,
) {
    if indicators
        .iter()
        .any(|ind| ind.side == side && ind.zone == zone && ind.label == label)
    {
        return;
    }
    let spec = board_zone_spec(side, zone);
    let ix = spec.x + spec.w / 2;
    let same_zone_count = indicators
        .iter()
        .filter(|ind| ind.side == side && ind.zone == zone)
        .count();
    let outer_y = if side == BoardSide::Player {
        spec.slot_body_y + spec.slot_body_h - 9
    } else {
        spec.slot_body_y + 9
    };
    let inner_y = if side == BoardSide::Player {
        spec.slot_body_y + 9
    } else {
        spec.slot_body_y + spec.slot_body_h - 9
    };
    let iy = match same_zone_count {
        0 => outer_y,
        1 => inner_y,
        _ => spec.slot_cy,
    };
    let rect = BadgeRect::from_center(ix, iy, 46, 15);
    if !placed_badges.contains(&rect) {
        placed_badges.push(rect);
    }
    indicators.push(SubZoneIndicator {
        key: format!(
            "subzone-{}-{}-{}",
            side.id_prefix(),
            zone.id_str(),
            indicators.len()
        ),
        side,
        zone,
        x: ix,
        y: iy,
        label,
        color,
    });
}

fn build_board_overlays_with_context_and_flags(
    prior_steps: &[VisualStep],
    active_slice: &[VisualStep],
    chain_flags: &[bool],
    ctx: OverlayBuildContext<'_>,
) -> BoardOverlayGeometry {
    let mut step_is_pend_scale: Vec<bool> = Vec::with_capacity(active_slice.len());
    let mut step_routes: Vec<StepZoneRoute> = Vec::with_capacity(active_slice.len());
    for (step_offset, step) in active_slice.iter().enumerate() {
        let abs_idx = ctx.range_start + step_offset;
        let in_pend_block = abs_idx < ctx.pendulum_step_count;
        let (scoped_prior, scoped_prefix) =
            scope_prior_and_prefix(prior_steps, active_slice, step_offset, ctx);
        let is_ps =
            is_pendulum_scale_step_with_prefix(step, in_pend_block, scoped_prior, scoped_prefix);
        step_is_pend_scale.push(is_ps);
        step_routes.push(resolve_step_zone_route_with_full_context(
            step,
            in_pend_block,
            ctx.card_type,
            scoped_prior,
            scoped_prefix,
        ));
    }
    let chain_link_active = chain_flags.iter().any(|&f| f);

    // Pre-scan active_slice for any Center-Stage tabletop widget (Coin, Die, Declare, WinDuel)
    // so its bounding rect is reserved in badge obstacles before placing floating pills.
    let mut center_stage: Option<CenterStageOverlay> = None;
    for step in active_slice {
        if let StepVisualChannel::CenterStage(kind) = classify_step_visual_channel(step) {
            let (cx, cy) = if chain_link_active {
                (540, PLAYMAT_CENTER_Y)
            } else {
                (CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY)
            };
            let rect = BadgeRect::from_center(cx, cy, CHAIN_LINK_NODE_W, CHAIN_LINK_NODE_H);
            let (title, subtitle, accent_color) = match kind {
                CenterStageWidgetKind::CoinToss => {
                    ("COIN TOSS", "HEADS / TAILS".to_string(), "#FBBF24")
                }
                CenterStageWidgetKind::DiceRoll => {
                    ("DICE ROLL", "1D6 RESULT".to_string(), "#818CF8")
                }
                CenterStageWidgetKind::Declaration(dk) => {
                    ("DECLARE", dk.label().to_string(), "#C084FC")
                }
                CenterStageWidgetKind::WinDuel {
                    turn_countdown,
                    winner: BoardSide::Opponent,
                } => (
                    "OPP VICTORY",
                    match turn_countdown {
                        Some(n) => format!("{n} TURNS • OPP WIN"),
                        None => "OPPONENT WINS".to_string(),
                    },
                    "#FB7185",
                ),
                CenterStageWidgetKind::WinDuel {
                    turn_countdown,
                    winner: BoardSide::Player,
                } => (
                    "VICTORY",
                    match turn_countdown {
                        Some(n) => format!("{n} TURNS • WIN"),
                        None => "WIN THE DUEL".to_string(),
                    },
                    "#FACC15",
                ),
            };
            center_stage = Some(CenterStageOverlay {
                kind,
                rect,
                cx,
                cy,
                title,
                subtitle,
                accent_color,
            });
            break;
        }
    }

    let mut rich_pulse_zones = [false; 16];
    let mut pulse_kinds: Vec<InSlotVisualKind> = Vec::new();
    for (step_offset, (((step, route), &is_chain_link), &is_pend_scale)) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
        .zip(step_is_pend_scale.iter())
        .enumerate()
    {
        if !is_chain_link && route.transitions.is_empty() {
            let (scoped_prior, scoped_prefix) =
                scope_prior_and_prefix(prior_steps, active_slice, step_offset, ctx);
            let cctx = InSlotClassifyCtx {
                route,
                is_chain_link: false,
                is_pend_scale,
                card_type: ctx.card_type,
                prior_steps: scoped_prior,
                active_prefix: scoped_prefix,
            };
            for &src_key in &route.sources {
                let kind = classify_in_slot_visual(step, src_key, &cctx);
                if kind != InSlotVisualKind::GenericPulse {
                    rich_pulse_zones[board_zone_spec_index(src_key.side, src_key.zone)] = true;
                }
                pulse_kinds.push(kind);
            }
        }
    }

    let mut suppressed_pulses: Vec<bool> = Vec::with_capacity(pulse_kinds.len());
    {
        let mut kind_cursor = 0usize;
        for ((step, route), &is_chain_link) in active_slice
            .iter()
            .zip(step_routes.iter())
            .zip(chain_flags.iter())
        {
            if !is_chain_link && route.transitions.is_empty() {
                let is_same_zone_move = step.action == ActionKind::Move && step.to_zone.is_some();
                for &src_key in &route.sources {
                    let kind = pulse_kinds[kind_cursor];
                    kind_cursor += 1;
                    let suppress = is_same_zone_move
                        && kind == InSlotVisualKind::GenericPulse
                        && board_zone_spec(src_key.side, src_key.zone).slot_count == 1
                        && rich_pulse_zones[board_zone_spec_index(src_key.side, src_key.zone)];
                    suppressed_pulses.push(suppress);
                }
            }
        }
    }

    let anchor_slots =
        resolve_step_anchor_slots(active_slice, &step_routes, chain_flags, &suppressed_pulses);
    let (obstacles, obs_len) =
        build_playmat_badge_obstacles(chain_link_active, center_stage.as_ref().map(|c| c.rect));
    let obs_slice = &obstacles[..obs_len];

    let mut player_lp = LpHudState::idle(BoardSide::Player);
    let mut opp_lp = LpHudState::idle(BoardSide::Opponent);
    let mut lp_trajectories: Vec<LpTrajectoryOverlay> = Vec::new();
    let mut phase_strip = PhaseStripState::default();

    let mut placed_badges: Vec<BadgeRect> =
        Vec::with_capacity(anchor_slots.pulse_slots.len() + active_slice.len() + 2);

    // Pre-reserve every physical-zone pulse micro-visual bounding box (including Pendulum Scale
    // slots 1 & 5, CounterDistribute scatter landing circles & arc apex band, and NegateColumnBeam
    // Spell/Trap column seals) so neither sibling pulse badges nor co-located arc badges overlap
    // any in-slot animation on the playmat.
    let mut pre_pulse_cursor = 0usize;
    for (((step, route), &is_chain_link), &is_pend_scale) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
        .zip(step_is_pend_scale.iter())
    {
        if !is_chain_link && route.transitions.is_empty() {
            let is_counter_distribute = step.action == ActionKind::CounterAction
                && step.sub_detail == SubActionDetail::DistributeCounters;
            for (s_idx, &src_key) in route.sources.iter().enumerate() {
                let p_idx = pre_pulse_cursor;
                let slot_idx = anchor_slots.pulse_slots[p_idx];
                let kind = pulse_kinds[p_idx];
                let is_suppressed = suppressed_pulses[p_idx];
                pre_pulse_cursor += 1;
                if is_suppressed {
                    continue;
                }
                if is_pend_scale && src_key.zone == DuelZone::SpellTrapZone {
                    let (blue_x, red_x) = pendulum_scale_slot_centers(src_key.side);
                    let cy = board_zone_spec(src_key.side, DuelZone::SpellTrapZone).slot_cy;
                    for sx in [blue_x, red_x] {
                        let scale_rect = BadgeRect::from_center(sx, cy, 44, 42);
                        if !placed_badges.contains(&scale_rect) {
                            placed_badges.push(scale_rect);
                        }
                    }
                } else if kind == InSlotVisualKind::NegateColumnBeam {
                    if s_idx == 0 {
                        let total = anchor_slots.port_totals
                            [board_zone_spec_index(src_key.side, src_key.zone)];
                        let (col_x, _) =
                            resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                        let opp_st_cy =
                            board_zone_spec(BoardSide::Opponent, DuelZone::SpellTrapZone).slot_cy;
                        let player_st_cy =
                            board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone).slot_cy;
                        for sy in [opp_st_cy, player_st_cy] {
                            let seal_rect = BadgeRect::from_center(col_x, sy, 58, 48);
                            if !placed_badges.contains(&seal_rect) {
                                placed_badges.push(seal_rect);
                            }
                        }
                    }
                } else {
                    let total =
                        anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                    let (cx, cy) = resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                    let circle_rect = BadgeRect::from_center(cx, cy, 46, 54);
                    if !placed_badges.contains(&circle_rect) {
                        placed_badges.push(circle_rect);
                    }
                    if is_counter_distribute {
                        let (dst_a, dst_b) = counter_distribute_target_xs(cx, src_key.zone);
                        for dst_x in [dst_a, dst_b] {
                            let landing_rect = BadgeRect::from_center(dst_x, cy, 32, 32);
                            if !placed_badges.contains(&landing_rect) {
                                placed_badges.push(landing_rect);
                            }
                        }
                        let dir_y: i32 = if src_key.side == BoardSide::Player {
                            -1
                        } else {
                            1
                        };
                        let min_x = cx.min(dst_a).min(dst_b);
                        let max_x = cx.max(dst_a).max(dst_b);
                        let arc_band = BadgeRect::from_center(
                            (min_x + max_x) / 2,
                            cy + dir_y * 12,
                            (max_x - min_x).max(24),
                            24,
                        );
                        if !placed_badges.contains(&arc_band) {
                            placed_badges.push(arc_band);
                        }
                    }
                }
            }
        }
    }

    // Pre-reserve every LP / Combat-to-LP midpoint anchor widget (`mirror_pt`, `pierce_def_pt`,
    // `modifier_pt`) across `active_slice` so earlier steps' floating badges (which paint on the
    // top-most `#board-lp-badge-layer`) never occlude a later sibling step's midpoint graphic.
    for step in active_slice {
        match classify_step_visual_channel(step) {
            StepVisualChannel::LpRail(LpRailVisualKind::Reflect) => {
                for &side in resolve_lp_target_sides(step) {
                    let (mx, my) = compute_reflect_mirror_pt(side);
                    let rect = BadgeRect::from_center(mx, my, 56, 34);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
            StepVisualChannel::CombatToLp(CombatLpVisualKind::PiercingDamage) => {
                for &side in resolve_lp_target_sides(step) {
                    let (px, py) = compute_pierce_def_pt(side);
                    let rect = BadgeRect::from_center(px, py, 52, 36);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
            StepVisualChannel::CombatToLp(
                CombatLpVisualKind::DoubleDamage | CombatLpVisualKind::HalveDamage,
            ) => {
                for &side in resolve_lp_target_sides(step) {
                    let (mx, my) = compute_combat_modifier_pt(side);
                    let rect = BadgeRect::from_center(mx, my, 38, 38);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
            StepVisualChannel::CombatToLp(CombatLpVisualKind::PreventDamage) => {
                for &side in resolve_lp_target_sides(step) {
                    let rect = compute_prevent_damage_spark_rect(side);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
            _ => {}
        }
    }

    // Pre-reserve Ticket 4 continuous aura VFX clusters (Unrespondable medallion, Extra NS halo,
    // Fast-Track Trap arcs, GY-Redirect intercept bars) so step floating badges never occlude them.
    if let Some(aura) = ctx.aura_state {
        pre_reserve_aura_vfx_obstacles(
            aura,
            chain_link_active,
            center_stage.as_ref(),
            &mut placed_badges,
        );
    }

    // Pre-reserve Ticket 3 multi-element VFX clusters (Token spawn slots, MoveMonsterZone columns,
    // Equip tether endpoints, and active Xyz overlay stack slots) so floating badges never collide
    // with any animation cluster.
    let card_has_xyz_material = ctx.has_xyz_material
        || is_xyz_material_active(active_slice)
        || is_xyz_material_active(prior_steps);
    let mut pre_reserved_xyz_stack = false;
    let mut pre_trans_cursor = 0usize;
    for ((step, route), &is_chain_link) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
    {
        if is_chain_link {
            pre_trans_cursor += route.destinations.len();
            continue;
        }
        let step_trans_start = pre_trans_cursor;
        pre_trans_cursor += route.transitions.len();

        if step.summon_mechanic == SummonMechanic::Token {
            for &dst_key in &route.destinations {
                for (tx, ty) in token_spawn_slot_centers(dst_key.side, step.count) {
                    let rect = BadgeRect::from_center(tx, ty, 52, 64);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
        } else if step.sub_detail == SubActionDetail::MoveMonsterZone {
            for &src_key in &route.sources {
                let ((sx, sy), (dx, dy)) = move_monster_column_pair(src_key.side);
                for (cx, cy) in [(sx, sy), (dx, dy)] {
                    let rect = BadgeRect::from_center(cx, cy, 52, 64);
                    if !placed_badges.contains(&rect) {
                        placed_badges.push(rect);
                    }
                }
            }
        } else if step.move_reason == Some(MoveReason::Equip) {
            for &dst_key in &route.destinations {
                let (mx, my) = resolve_equip_tether_target(step, dst_key.side);
                let rect = BadgeRect::from_center(mx, my, 44, 44);
                if !placed_badges.contains(&rect) {
                    placed_badges.push(rect);
                }
            }
        } else if step.move_reason == Some(MoveReason::Attach)
            || step.to_zone == Some(DuelZone::XyzMaterial)
        {
            for (t_idx, &(src_key, dst_key)) in route.transitions.iter().enumerate() {
                let (sx, sy) = if src_key == dst_key {
                    xyz_attach_same_zone_pair(dst_key.side).1
                } else {
                    let (_, dst_slot) = anchor_slots.transition_slots[step_trans_start + t_idx];
                    let dst_total =
                        anchor_slots.port_totals[board_zone_spec_index(dst_key.side, dst_key.zone)];
                    resolve_xyz_attach_stack_center(route, dst_key, dst_slot, dst_total)
                };
                let rect = BadgeRect::from_center(sx, sy, 56, 72);
                if !placed_badges.contains(&rect) {
                    placed_badges.push(rect);
                }
                pre_reserved_xyz_stack = true;
            }
        } else if step.move_reason == Some(MoveReason::Detach) {
            for (t_idx, &(src_key, _)) in route.transitions.iter().enumerate() {
                let (src_slot, _) = anchor_slots.transition_slots[step_trans_start + t_idx];
                let src_total =
                    anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                let (sx, sy) = resolve_zone_port(src_key.side, src_key.zone, src_slot, src_total);
                let rect = BadgeRect::from_center(sx, sy, 56, 72);
                if !placed_badges.contains(&rect) {
                    placed_badges.push(rect);
                }
                pre_reserved_xyz_stack = true;
            }
        } else if step.summon_mechanic == SummonMechanic::Xyz
            && route.transitions.iter().any(|&(src_key, dst_key)| {
                should_anchor_extra_deck_emz(step, src_key.zone, dst_key.zone)
            })
        {
            pre_reserved_xyz_stack = true;
        }
    }

    if card_has_xyz_material && !pre_reserved_xyz_stack {
        let mz_cy = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone).slot_cy;
        let rect = BadgeRect::from_center(PLAYER_5SLOT_X[2], mz_cy, 56, 72);
        if !placed_badges.contains(&rect) {
            placed_badges.push(rect);
        }
    }

    let mut arcs: Vec<ArcTransition> = Vec::with_capacity(anchor_slots.transition_slots.len());
    let mut pulses: Vec<PulseIndicator> =
        Vec::with_capacity(anchor_slots.pulse_slots.len() + usize::from(chain_link_active));
    let mut token_spawns: Vec<TokenSpawnOverlay> = Vec::new();
    let mut xyz_stacks: Vec<XyzStackVisual> = Vec::new();
    let mut sub_zone_indicators: Vec<SubZoneIndicator> = Vec::new();
    let mut emz_summon_accent: [Option<(&'static str, SummonMechanic)>; 2] = [None, None];
    let mut trans_cursor = 0usize;
    let mut pulse_cursor = 0usize;

    for (step_offset, ((step, route), &is_chain_link)) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
        .enumerate()
    {
        let is_cost_or_target = matches!(step.timing, StepTiming::Cost | StepTiming::Target);
        let prev_causal = causal_predecessor_for_step(prior_steps, active_slice, step_offset);
        let is_disjunctive = !is_chain_link && is_step_disjunctive_multi_source(step, route);
        let badge_text = format_step_overlay_badge(
            step,
            prev_causal,
            is_disjunctive,
            step_is_pend_scale[step_offset],
        );
        let badge_w = compute_floating_badge_width(&badge_text);
        let mut badge_text_opt = Some(badge_text);

        // Always record delayed Standby/End Phase markers on the Turn/Phase Strip when present.
        if let Some(dp) = step.phase_timing.delayed_phase {
            phase_strip.active = true;
            phase_strip.delayed_phase = Some(dp);
            if phase_strip.header_label.is_empty() {
                phase_strip.header_label = format!("DELAYED: {}", dp.short_label());
            }
        }

        // Handle dedicated Player HUD Rail, Combat-to-LP, Center-Stage, and Phase Strip channels
        // so they never fall through into generic zone pulses.
        match classify_step_visual_channel(step) {
            StepVisualChannel::LpRail(lp_kind) => {
                let target_sides = resolve_lp_target_sides(step);
                for (s_idx, &side) in target_sides.iter().enumerate() {
                    let delta_pill = format_lp_delta_pill(step, lp_kind, side);
                    let delta_pct: u8 = match step.lp_amount {
                        LpAmountSpec::HalfLp => 50,
                        LpAmountSpec::Exact(n) => ((n / 80).clamp(10, 50)) as u8,
                        LpAmountSpec::Split { self_lp, opp_lp } => {
                            let n = if side == BoardSide::Player {
                                self_lp
                            } else {
                                opp_lp
                            };
                            ((n / 80).clamp(10, 50)) as u8
                        }
                        LpAmountSpec::PerItem(_) => 25,
                        LpAmountSpec::EqualAtk
                        | LpAmountSpec::EqualDef
                        | LpAmountSpec::EqualStat => 30,
                        LpAmountSpec::Variable | LpAmountSpec::Unspecified => 20,
                    };
                    let hud = lp_hud_spec(side);
                    let lp_state = if side == BoardSide::Player {
                        &mut player_lp
                    } else {
                        &mut opp_lp
                    };
                    lp_state.delta_label = Some(delta_pill);
                    lp_state.delta_pct = delta_pct;
                    match lp_kind {
                        LpRailVisualKind::Burn => {
                            lp_state.mood = LpHudMood::Burn;
                            lp_state.gauge_pct = 100u8.saturating_sub(delta_pct);
                        }
                        LpRailVisualKind::Reflect => {
                            lp_state.mood = LpHudMood::Reflect;
                            lp_state.gauge_pct = 100u8.saturating_sub(delta_pct);
                        }
                        LpRailVisualKind::Heal => {
                            lp_state.mood = LpHudMood::Heal;
                            lp_state.gauge_pct = 100;
                        }
                        LpRailVisualKind::PayCost => {
                            lp_state.mood = LpHudMood::PayCost;
                            lp_state.gauge_pct = 100u8.saturating_sub(delta_pct);
                        }
                    }

                    let (vis_kind, traj_color, d_path, mirror_pt, anchor_x, anchor_y) =
                        match lp_kind {
                            LpRailVisualKind::Burn => {
                                let (sx, sy) = if target_sides.len() > 1 {
                                    (PLAYMAT_CENTER_X, PLAYMAT_CENTER_Y)
                                } else if side == BoardSide::Opponent {
                                    (PLAYMAT_CENTER_X, 445)
                                } else {
                                    (PLAYMAT_CENTER_X, 235)
                                };
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let (cx, cy) = if side == BoardSide::Opponent {
                                    (520, 260)
                                } else {
                                    (200, 420)
                                };
                                (
                                    LpOverlayVisualKind::Burn,
                                    "#F43F5E",
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    (sx + 2 * cx + dx) / 4,
                                    (sy + 2 * cy + dy) / 4,
                                )
                            }
                            LpRailVisualKind::Reflect => {
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let mpt = compute_reflect_mirror_pt(side);
                                if side == BoardSide::Opponent {
                                    (
                                        LpOverlayVisualKind::Reflect,
                                        "#C084FC",
                                        format!(
                                            "M 360 235 L {} {} Q 470 250 {dx} {dy}",
                                            mpt.0, mpt.1
                                        ),
                                        Some(mpt),
                                        456,
                                        252,
                                    )
                                } else {
                                    (
                                        LpOverlayVisualKind::Reflect,
                                        "#C084FC",
                                        format!(
                                            "M 360 445 L {} {} Q 250 430 {dx} {dy}",
                                            mpt.0, mpt.1
                                        ),
                                        Some(mpt),
                                        PLAYMAT_WIDTH - 456,
                                        PLAYMAT_HEIGHT - 252,
                                    )
                                }
                            }
                            LpRailVisualKind::Heal => {
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let (sx, sy, cx, cy) = if side == BoardSide::Player {
                                    (160, 520, 128, 558)
                                } else {
                                    (560, 160, 592, 122)
                                };
                                (
                                    LpOverlayVisualKind::Heal,
                                    "#10B981",
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    (sx + 2 * cx + dx) / 4,
                                    (sy + 2 * cy + dy) / 4,
                                )
                            }
                            LpRailVisualKind::PayCost => {
                                let (sx, sy) = (hud.port_x, hud.port_y);
                                let (dx, dy, cx, cy) = if side == BoardSide::Player {
                                    (360, 536, 224, 542)
                                } else {
                                    (360, 144, 496, 138)
                                };
                                (
                                    LpOverlayVisualKind::PayCost,
                                    "#F59E0B",
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    (sx + 2 * cx + dx) / 4,
                                    (sy + 2 * cy + dy) / 4,
                                )
                            }
                        };

                    let show_b = s_idx == 0;
                    let b_txt = if show_b {
                        badge_text_opt.take().unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let bw = if show_b {
                        compute_floating_badge_width(&b_txt)
                    } else {
                        0
                    };
                    let (bx, by) = if show_b {
                        let pos = resolve_collision_free_badge_pos(
                            anchor_x,
                            anchor_y,
                            bw,
                            18,
                            obs_slice,
                            &placed_badges,
                        );
                        placed_badges.push(BadgeRect::from_center(pos.0, pos.1, bw, 18));
                        pos
                    } else {
                        (anchor_x, anchor_y)
                    };

                    lp_trajectories.push(LpTrajectoryOverlay {
                        key: format!(
                            "lp-traj-{step_offset}-{s_idx}-{}-{}",
                            vis_kind.id_slug(),
                            side.id_prefix()
                        ),
                        kind: vis_kind,
                        target_side: side,
                        d_path,
                        mirror_pt,
                        pierce_def_pt: None,
                        modifier_pt: None,
                        impact_x: hud.port_x,
                        impact_y: hud.port_y,
                        stroke_color: traj_color,
                        badge_x: bx,
                        badge_y: by,
                        badge_w: bw,
                        badge_text: b_txt,
                    });
                }
                continue;
            }
            StepVisualChannel::CombatToLp(combat_kind) => {
                let target_sides = resolve_lp_target_sides(step);
                for (s_idx, &side) in target_sides.iter().enumerate() {
                    let hud = lp_hud_spec(side);
                    let lp_state = if side == BoardSide::Player {
                        &mut player_lp
                    } else {
                        &mut opp_lp
                    };
                    let (vis_kind, traj_color, pill, mood, d_path, pierce_pt, mod_pt, ax, ay) =
                        match combat_kind {
                            CombatLpVisualKind::DirectAttack => {
                                let (sx, sy) = if side == BoardSide::Opponent {
                                    (360, 445)
                                } else {
                                    (360, 235)
                                };
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let (cx, cy) = if side == BoardSide::Opponent {
                                    (540, 230)
                                } else {
                                    (180, 450)
                                };
                                (
                                    LpOverlayVisualKind::DirectAttack,
                                    "#38BDF8",
                                    "DIRECT ATK",
                                    LpHudMood::DirectHit,
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    None,
                                    (sx + 2 * cx + dx) / 4,
                                    (sy + 2 * cy + dy) / 4,
                                )
                            }
                            CombatLpVisualKind::PiercingDamage => {
                                let def_pt = compute_pierce_def_pt(side);
                                let (sx, sy) = if side == BoardSide::Opponent {
                                    (360, 445)
                                } else {
                                    (360, 235)
                                };
                                let (ax, ay) = if side == BoardSide::Opponent {
                                    (490, 168)
                                } else {
                                    (PLAYMAT_WIDTH - 490, PLAYMAT_HEIGHT - 168)
                                };
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                (
                                    LpOverlayVisualKind::PiercingDamage,
                                    "#F43F5E",
                                    "PIERCE",
                                    LpHudMood::PierceHit,
                                    format!("M {sx} {sy} L {} {} L {dx} {dy}", def_pt.0, def_pt.1),
                                    Some(def_pt),
                                    None,
                                    ax,
                                    ay,
                                )
                            }
                            CombatLpVisualKind::PreventDamage => (
                                LpOverlayVisualKind::PreventDamage,
                                "#22D3EE",
                                "0 DMG",
                                LpHudMood::Shield,
                                String::new(),
                                None,
                                None,
                                hud.cx,
                                if side == BoardSide::Player { 556 } else { 124 },
                            ),
                            CombatLpVisualKind::DoubleDamage => {
                                let (sx, sy) = if side == BoardSide::Opponent {
                                    (360, 445)
                                } else {
                                    (360, 235)
                                };
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let (cx, cy) = compute_combat_modifier_ctrl_pt(side);
                                let (mx, my) = compute_combat_modifier_pt(side);
                                let ay = if side == BoardSide::Opponent {
                                    my - 32
                                } else {
                                    my + 32
                                };
                                (
                                    LpOverlayVisualKind::DoubleDamage,
                                    "#FB923C",
                                    "×2 DMG",
                                    LpHudMood::DoubleHit,
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    Some((mx, my)),
                                    mx,
                                    ay,
                                )
                            }
                            CombatLpVisualKind::HalveDamage => {
                                let (sx, sy) = if side == BoardSide::Opponent {
                                    (360, 445)
                                } else {
                                    (360, 235)
                                };
                                let (dx, dy) = (hud.port_x, hud.port_y);
                                let (cx, cy) = compute_combat_modifier_ctrl_pt(side);
                                let (mx, my) = compute_combat_modifier_pt(side);
                                let ay = if side == BoardSide::Opponent {
                                    my - 32
                                } else {
                                    my + 32
                                };
                                (
                                    LpOverlayVisualKind::HalveDamage,
                                    "#818CF8",
                                    "÷2 DMG",
                                    LpHudMood::HalveHit,
                                    format!("M {sx} {sy} Q {cx} {cy} {dx} {dy}"),
                                    None,
                                    Some((mx, my)),
                                    mx,
                                    ay,
                                )
                            }
                        };

                    lp_state.mood = mood;
                    lp_state.delta_label = Some(pill.to_string());
                    lp_state.delta_pct = match combat_kind {
                        CombatLpVisualKind::PreventDamage => 0,
                        CombatLpVisualKind::DoubleDamage => 45,
                        CombatLpVisualKind::HalveDamage => 15,
                        _ => 30,
                    };
                    lp_state.gauge_pct = 100u8.saturating_sub(lp_state.delta_pct);

                    let show_b = s_idx == 0;
                    let b_txt = if show_b {
                        badge_text_opt.take().unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let bw = if show_b {
                        compute_floating_badge_width(&b_txt)
                    } else {
                        0
                    };
                    let (bx, by) = if show_b {
                        let pos = resolve_collision_free_badge_pos(
                            ax,
                            ay,
                            bw,
                            18,
                            obs_slice,
                            &placed_badges,
                        );
                        placed_badges.push(BadgeRect::from_center(pos.0, pos.1, bw, 18));
                        pos
                    } else {
                        (ax, ay)
                    };

                    lp_trajectories.push(LpTrajectoryOverlay {
                        key: format!(
                            "combat-lp-{step_offset}-{s_idx}-{}-{}",
                            vis_kind.id_slug(),
                            side.id_prefix()
                        ),
                        kind: vis_kind,
                        target_side: side,
                        d_path,
                        mirror_pt: None,
                        pierce_def_pt: pierce_pt,
                        modifier_pt: mod_pt,
                        impact_x: hud.port_x,
                        impact_y: hud.port_y,
                        stroke_color: traj_color,
                        badge_x: bx,
                        badge_y: by,
                        badge_w: bw,
                        badge_text: b_txt,
                    });
                }
                continue;
            }
            StepVisualChannel::CenterStage(_) => {
                // Center-Stage widget itself renders in `#center-stage-widget`; skip bogus zone pulse.
                continue;
            }
            StepVisualChannel::PhaseStrip(ps_kind) => {
                phase_strip.active = true;
                match ps_kind {
                    PhaseStripVisualKind::SkipPhase {
                        target_phase,
                        skips_whole_turn,
                        affected_players,
                    } => {
                        phase_strip.skipped_phase = target_phase;
                        phase_strip.skips_whole_turn = skips_whole_turn;
                        phase_strip.affected_players = Some(affected_players);
                        let who = match affected_players {
                            PhaseStripTarget::Opponent => "OPP ",
                            PhaseStripTarget::Both => "BOTH ",
                            PhaseStripTarget::Player => "",
                        };
                        phase_strip.header_label = if skips_whole_turn {
                            format!("{who}SKIP TURN")
                        } else if let Some(tp) = target_phase {
                            format!("{who}SKIP: {}", tp.short_label())
                        } else {
                            format!("{who}SKIP PHASE")
                        };
                    }
                    PhaseStripVisualKind::EndBattlePhase => {
                        phase_strip.ends_battle_phase = true;
                        phase_strip.header_label = "END BATTLE PHASE".to_string();
                    }
                }
                continue;
            }
            StepVisualChannel::ZoneBoard => {}
        }

        if is_chain_link {
            let src_x = CHAIN_LINK_NODE_CX;
            let src_y = CHAIN_LINK_NODE_CY;
            if !route.destinations.is_empty() {
                for (t_idx, &dst_key) in route.destinations.iter().enumerate() {
                    let (_, dst_slot) = anchor_slots.transition_slots[trans_cursor];
                    trans_cursor += 1;
                    let dst_total =
                        anchor_slots.port_totals[board_zone_spec_index(dst_key.side, dst_key.zone)];
                    let (dst_x, dst_y) =
                        resolve_zone_port(dst_key.side, dst_key.zone, dst_slot, dst_total);
                    let (d_path, (anchor_x, anchor_y)) =
                        build_chain_link_arc_path(dst_x, dst_y, t_idx);
                    let kind = classify_transition_visual(step, dst_key.zone);
                    let stroke_color = kind.accent_color(is_cost_or_target);
                    let marker_url = kind.marker_url(is_cost_or_target);
                    let is_face_down =
                        step.is_face_down || step.move_reason == Some(MoveReason::Set);
                    let show_badge = t_idx == 0;
                    let (badge_x, badge_y) = if show_badge {
                        let pos = resolve_collision_free_badge_pos(
                            anchor_x,
                            anchor_y,
                            badge_w,
                            18,
                            obs_slice,
                            &placed_badges,
                        );
                        placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                        pos
                    } else {
                        (anchor_x, anchor_y)
                    };

                    arcs.push(ArcTransition {
                        key: format!("arc-{step_offset}-{t_idx}"),
                        kind,
                        is_cost_or_target,
                        src_side: BoardSide::Opponent,
                        src_zone: DuelZone::Field,
                        dst_side: dst_key.side,
                        dst_zone: dst_key.zone,
                        src_x,
                        src_y,
                        dst_x,
                        dst_y,
                        d_path,
                        stroke_color,
                        marker_url,
                        is_face_down,
                        is_board_wipe: false,
                        wipe_paths: Vec::new(),
                        boomerang_path: None,
                        equip_tether: None,
                        #[cfg(test)]
                        target_emz: None,
                        material_trails: Vec::new(),
                        column_shift_pair: None,
                        anchor_x,
                        anchor_y,
                        badge_x,
                        badge_y,
                        badge_w,
                        badge_text: if show_badge {
                            badge_text_opt.take().unwrap_or_default()
                        } else {
                            String::new()
                        },
                        show_badge,
                    });
                }
            } else {
                // Place Chain Link pulse badge cleanly in the clear Opponent MZ slot band directly
                // above the Chain Link node (with a subtle vertical leader from the top rim).
                let ideal_bx = CHAIN_LINK_NODE_CX;
                let ideal_by = 235;
                let (badge_x, badge_y) = resolve_collision_free_badge_pos(
                    ideal_bx,
                    ideal_by,
                    badge_w,
                    18,
                    obs_slice,
                    &placed_badges,
                );
                placed_badges.push(BadgeRect::from_center(badge_x, badge_y, badge_w, 18));
                let leader_y = if badge_y < CHAIN_LINK_NODE_CY {
                    CHAIN_LINK_NODE_Y
                } else {
                    CHAIN_LINK_NODE_Y + CHAIN_LINK_NODE_H
                };
                let cl_kind = classify_in_slot_visual(
                    step,
                    BoardZoneKey::new(BoardSide::Opponent, DuelZone::Field),
                    &InSlotClassifyCtx {
                        route,
                        is_chain_link: true,
                        is_pend_scale: false,
                        card_type: ctx.card_type,
                        prior_steps,
                        active_prefix: &active_slice[..step_offset],
                    },
                );
                pulses.push(PulseIndicator {
                    key: format!("pulse-{step_offset}-cl"),
                    kind: cl_kind,
                    side: BoardSide::Opponent,
                    zone: DuelZone::Field,
                    cx: src_x,
                    cy: src_y,
                    leader_y,
                    is_chain_link: true,
                    is_temporary: step.phase_timing.delayed_phase.is_some(),
                    is_non_targeting: false,
                    count: step.count,
                    aux_origin: None,
                    scale_pair_cx: None,
                    column_beam: None,
                    badge_x,
                    badge_y,
                    badge_w,
                    stroke_color: cl_kind.accent_color(is_cost_or_target),
                    badge_text: badge_text_opt.take().unwrap_or_default(),
                });
            }
            continue;
        }

        // Dedicated holographic Token Materialization directly in target MonsterZone slots.
        if step.summon_mechanic == SummonMechanic::Token && !route.destinations.is_empty() {
            let count_label = match step.count {
                CountSpec::Exact(n) => format!("TOKEN ×{n}"),
                CountSpec::UpTo(n) => format!("TOKEN ≤{n}"),
                CountSpec::Variable => "TOKEN ×N".to_string(),
                CountSpec::All => "TOKEN MAX".to_string(),
            };
            for (d_idx, &dst_key) in route.destinations.iter().enumerate() {
                let slots = token_spawn_slot_centers(dst_key.side, step.count);
                let ideal_cx = PLAYMAT_CENTER_X;
                let mz_cy = board_zone_spec(dst_key.side, DuelZone::MonsterZone).slot_cy;
                let ideal_cy = if dst_key.side == BoardSide::Player {
                    mz_cy - 34
                } else {
                    mz_cy + 34
                };
                let show_b = d_idx == 0;
                let b_txt = if show_b {
                    let base = badge_text_opt.take().unwrap_or_default();
                    if base.is_empty() {
                        count_label.clone()
                    } else {
                        format!("{base} ({count_label})")
                    }
                } else {
                    String::new()
                };
                let bw = if show_b {
                    compute_floating_badge_width(&b_txt)
                } else {
                    0
                };
                let (badge_x, badge_y) = if show_b {
                    let pos = resolve_collision_free_badge_pos(
                        ideal_cx,
                        ideal_cy,
                        bw,
                        18,
                        obs_slice,
                        &placed_badges,
                    );
                    placed_badges.push(BadgeRect::from_center(pos.0, pos.1, bw, 18));
                    pos
                } else {
                    (ideal_cx, ideal_cy)
                };
                token_spawns.push(TokenSpawnOverlay {
                    key: format!(
                        "token-spawn-{step_offset}-{d_idx}-{}",
                        dst_key.side.id_prefix()
                    ),
                    side: dst_key.side,
                    slots,
                    badge_x,
                    badge_y,
                    badge_w: bw,
                    badge_text: b_txt,
                });
            }
            continue;
        }

        if !route.transitions.is_empty() {
            let has_primary_extra_deck_summon = step.uses_opponent_field_as_material
                && route.transitions.iter().any(|&(s, d)| {
                    s.zone == DuelZone::ExtraDeck
                        && should_anchor_extra_deck_emz(step, s.zone, d.zone)
                });
            let mut emitted_arc_for_step = false;
            let mut emitted_material_trails = false;
            for (t_idx, &(src_key, dst_key)) in route.transitions.iter().enumerate() {
                let (src_slot, dst_slot) = anchor_slots.transition_slots[trans_cursor];
                trans_cursor += 1;
                if has_primary_extra_deck_summon && src_key.zone != DuelZone::ExtraDeck {
                    continue;
                }
                let src_total =
                    anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                let dst_total =
                    anchor_slots.port_totals[board_zone_spec_index(dst_key.side, dst_key.zone)];
                let (mut src_x, mut src_y) =
                    resolve_zone_port(src_key.side, src_key.zone, src_slot, src_total);
                let (mut dst_x, mut dst_y) =
                    resolve_zone_port(dst_key.side, dst_key.zone, dst_slot, dst_total);

                let kind = classify_transition_visual(step, dst_key.zone);
                let stroke_color = kind.accent_color(is_cost_or_target);
                let marker_url = kind.marker_url(is_cost_or_target);
                let is_face_down = step.is_face_down || step.move_reason == Some(MoveReason::Set);
                let is_board_wipe = step.is_board_wipe;
                let arc_offset = (step_offset as i32) * 18 + (t_idx as i32) * 12;

                // Sub-zone & mechanic-specific endpoint anchoring (180° point-symmetric).
                #[cfg(test)]
                let mut target_emz: Option<usize> = None;
                let mut column_shift_pair: Option<((i32, i32), (i32, i32))> = None;
                let mut equip_tether: Option<(i32, i32)> = None;
                let mut material_trails: Vec<MaterialTrail> = Vec::new();
                let mut boomerang_path: Option<String> = None;
                let mut wipe_paths: Vec<String> = Vec::new();

                let (d_path, anchor_x, anchor_y) = if kind == TransitionVisualKind::MoveColumn {
                    let ((sx, sy), (dx, dy)) = move_monster_column_pair(src_key.side);
                    src_x = sx;
                    src_y = sy;
                    dst_x = dx;
                    dst_y = dy;
                    column_shift_pair = Some(((sx, sy), (dx, dy)));
                    let ctrl_x = (sx + dx) / 2;
                    let ctrl_y = if src_key.side == BoardSide::Player {
                        sy - 44
                    } else {
                        sy + 44
                    };
                    (
                        format!("M {sx} {sy} Q {ctrl_x} {ctrl_y} {dx} {dy}"),
                        (sx + 2 * ctrl_x + dx) / 4,
                        (sy + 2 * ctrl_y + dy) / 4,
                    )
                } else if src_key == dst_key && src_key.zone == DuelZone::Deck {
                    let loop_geo = build_deck_stack_loop_path(src_key.side, kind);
                    src_x = loop_geo.src.0;
                    src_y = loop_geo.src.1;
                    dst_x = loop_geo.dst.0;
                    dst_y = loop_geo.dst.1;
                    (loop_geo.d_path, loop_geo.anchor.0, loop_geo.anchor.1)
                } else {
                    if should_anchor_extra_deck_emz(step, src_key.zone, dst_key.zone) {
                        let emz_idx = emz_slot_for_side(dst_key.side);
                        let emz = EMZ_SLOTS[emz_idx];
                        dst_x = emz.cx;
                        dst_y = emz.cy;
                        #[cfg(test)]
                        {
                            target_emz = Some(emz_idx);
                        }
                        emz_summon_accent[emz_idx] = Some((stroke_color, step.summon_mechanic));
                        if step.summon_mechanic == SummonMechanic::Xyz {
                            push_unique_xyz_stack(
                                &mut xyz_stacks,
                                XyzStackVisual {
                                    side: dst_key.side,
                                    cx: emz.cx,
                                    cy: emz.cy,
                                    on_emz: true,
                                    is_attaching: false,
                                    is_detaching: false,
                                },
                            );
                        }
                        if !emitted_material_trails {
                            material_trails = build_material_trails(
                                step,
                                dst_key.side,
                                dst_x,
                                dst_y,
                                route,
                                has_primary_extra_deck_summon,
                            );
                            emitted_material_trails = true;
                        }
                    } else if kind == TransitionVisualKind::SpecialSummon(SummonMechanic::Ritual)
                        && !emitted_material_trails
                    {
                        material_trails =
                            build_material_trails(step, dst_key.side, dst_x, dst_y, route, false);
                        emitted_material_trails = true;
                    } else if kind == TransitionVisualKind::PlacePendulum
                        && dst_key.zone == DuelZone::SpellTrapZone
                    {
                        let (px, py) = pendulum_place_slot_center(dst_key.side, t_idx);
                        dst_x = px;
                        dst_y = py;
                    } else if matches!(
                        kind,
                        TransitionVisualKind::DeckStackTop | TransitionVisualKind::DeckStackBottom
                    ) && dst_key.zone == DuelZone::Deck
                    {
                        let dir_y: i32 = if dst_key.side == BoardSide::Player {
                            -1
                        } else {
                            1
                        };
                        dst_y = if kind == TransitionVisualKind::DeckStackTop {
                            dst_y + dir_y * 20
                        } else {
                            dst_y - dir_y * 20
                        };
                    } else if kind == TransitionVisualKind::XyzAttach {
                        let under_dy: i32 = if dst_key.side == BoardSide::Player {
                            14
                        } else {
                            -14
                        };
                        if src_key == dst_key {
                            let ((sx, sy), (dx, dy)) = xyz_attach_same_zone_pair(dst_key.side);
                            src_x = sx;
                            src_y = sy;
                            dst_x = dx;
                            dst_y = dy + under_dy;
                            push_unique_xyz_stack(
                                &mut xyz_stacks,
                                XyzStackVisual {
                                    side: dst_key.side,
                                    cx: dx,
                                    cy: dy,
                                    on_emz: false,
                                    is_attaching: true,
                                    is_detaching: false,
                                },
                            );
                        } else {
                            let (stack_x, stack_y) = resolve_xyz_attach_stack_center(
                                route, dst_key, dst_slot, dst_total,
                            );
                            dst_x = stack_x;
                            dst_y = stack_y + under_dy;
                            push_unique_xyz_stack(
                                &mut xyz_stacks,
                                XyzStackVisual {
                                    side: dst_key.side,
                                    cx: stack_x,
                                    cy: stack_y,
                                    on_emz: false,
                                    is_attaching: true,
                                    is_detaching: false,
                                },
                            );
                        }
                    } else if kind == TransitionVisualKind::XyzDetach {
                        let under_dy: i32 = if src_key.side == BoardSide::Player {
                            14
                        } else {
                            -14
                        };
                        let stack_y = src_y;
                        src_y = stack_y + under_dy;
                        push_unique_xyz_stack(
                            &mut xyz_stacks,
                            XyzStackVisual {
                                side: src_key.side,
                                cx: src_x,
                                cy: stack_y,
                                on_emz: false,
                                is_attaching: false,
                                is_detaching: true,
                            },
                        );
                    } else if kind == TransitionVisualKind::Equip {
                        equip_tether = Some(resolve_equip_tether_target(step, dst_key.side));
                        if src_key == dst_key {
                            let lift_dy: i32 = if dst_key.side == BoardSide::Player {
                                40
                            } else {
                                -40
                            };
                            src_x = dst_x;
                            src_y = (dst_y + lift_dy).clamp(24, PLAYMAT_HEIGHT - 24);
                        }
                    }

                    let mid_x = (src_x + dst_x) / 2;
                    let mid_y = (src_y + dst_y) / 2;

                    let (ctrl_x, ctrl_y) = if kind == TransitionVisualKind::XyzAttach {
                        let under_bow = if dst_key.side == BoardSide::Player {
                            32 + arc_offset
                        } else {
                            -32 - arc_offset
                        };
                        (mid_x, mid_y + under_bow)
                    } else if (src_y - dst_y).abs() <= 10 {
                        let dy = if src_y >= PLAYMAT_CENTER_Y {
                            -32 - arc_offset
                        } else {
                            32 + arc_offset
                        };
                        (mid_x, mid_y + dy)
                    } else if (src_x - dst_x).abs() <= 20 {
                        let dx = if src_x >= PLAYMAT_CENTER_X {
                            -38 - arc_offset
                        } else {
                            38 + arc_offset
                        };
                        (mid_x + dx, mid_y)
                    } else {
                        let dy = if mid_y >= PLAYMAT_CENTER_Y {
                            -26 - arc_offset
                        } else {
                            26 + arc_offset
                        };
                        (mid_x, mid_y + dy)
                    };

                    if kind == TransitionVisualKind::BanishTemp {
                        boomerang_path = Some(build_boomerang_return_path(
                            src_x, src_y, dst_x, dst_y, ctrl_x, ctrl_y,
                        ));
                    }
                    if is_board_wipe {
                        wipe_paths = build_board_wipe_paths(src_key, dst_x, dst_y, arc_offset);
                    }

                    (
                        format!("M {src_x} {src_y} Q {ctrl_x} {ctrl_y} {dst_x} {dst_y}"),
                        (src_x + 2 * ctrl_x + dst_x) / 4,
                        (src_y + 2 * ctrl_y + dst_y) / 4,
                    )
                };

                // Sub-zone micro-indicators (Deck Top/Bottom, Extra Deck Face-Up/Face-Down, Face-Down Banished/Set).
                if kind == TransitionVisualKind::DeckStackTop && dst_key.zone == DuelZone::Deck {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        dst_key.side,
                        DuelZone::Deck,
                        "▲ TOP",
                        "#818CF8",
                        &mut placed_badges,
                    );
                } else if kind == TransitionVisualKind::DeckStackBottom
                    && dst_key.zone == DuelZone::Deck
                {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        dst_key.side,
                        DuelZone::Deck,
                        "▼ BTM",
                        "#818CF8",
                        &mut placed_badges,
                    );
                } else if kind == TransitionVisualKind::AddExtraFaceUp
                    && dst_key.zone == DuelZone::ExtraDeck
                {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        dst_key.side,
                        DuelZone::ExtraDeck,
                        "▲ FU",
                        "#2DD4BF",
                        &mut placed_badges,
                    );
                }
                if is_face_down && dst_key.zone == DuelZone::Banished {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        dst_key.side,
                        DuelZone::Banished,
                        "▼ FD",
                        "#A855F7",
                        &mut placed_badges,
                    );
                } else if is_face_down && src_key.zone == DuelZone::ExtraDeck {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        src_key.side,
                        DuelZone::ExtraDeck,
                        "▼ FD",
                        "#818CF8",
                        &mut placed_badges,
                    );
                }
                if kind == TransitionVisualKind::BanishTemp {
                    push_unique_sub_zone_indicator(
                        &mut sub_zone_indicators,
                        dst_key.side,
                        dst_key.zone,
                        delayed_phase_return_label(step.phase_timing.delayed_phase),
                        "#22D3EE",
                        &mut placed_badges,
                    );
                }

                let show_badge = !emitted_arc_for_step;
                emitted_arc_for_step = true;
                let (badge_x, badge_y) = if show_badge {
                    let pos = resolve_collision_free_badge_pos(
                        anchor_x,
                        anchor_y,
                        badge_w,
                        18,
                        obs_slice,
                        &placed_badges,
                    );
                    placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                    pos
                } else {
                    (anchor_x, anchor_y)
                };

                arcs.push(ArcTransition {
                    key: format!("arc-{step_offset}-{t_idx}"),
                    kind,
                    is_cost_or_target,
                    src_side: src_key.side,
                    src_zone: src_key.zone,
                    dst_side: dst_key.side,
                    dst_zone: dst_key.zone,
                    src_x,
                    src_y,
                    dst_x,
                    dst_y,
                    d_path,
                    stroke_color,
                    marker_url,
                    is_face_down,
                    is_board_wipe,
                    wipe_paths,
                    boomerang_path,
                    equip_tether,
                    #[cfg(test)]
                    target_emz,
                    material_trails,
                    column_shift_pair,
                    anchor_x,
                    anchor_y,
                    badge_x,
                    badge_y,
                    badge_w,
                    badge_text: if show_badge {
                        badge_text_opt.take().unwrap_or_default()
                    } else {
                        String::new()
                    },
                    show_badge,
                });
            }
        } else {
            let (scoped_prior, scoped_prefix) =
                scope_prior_and_prefix(prior_steps, active_slice, step_offset, ctx);
            let is_temporary = step.phase_timing.delayed_phase.is_some();
            let is_non_targeting =
                is_non_targeting_selection_step(step, false, scoped_prior, scoped_prefix);
            let mut col_negate_x: Option<i32> = None;
            let mut emitted_pulse_for_step = false;
            for (s_idx, &src_key) in route.sources.iter().enumerate() {
                let p_idx = pulse_cursor;
                let slot_idx = anchor_slots.pulse_slots[p_idx];
                let kind = pulse_kinds[p_idx];
                let is_suppressed = suppressed_pulses[p_idx];
                pulse_cursor += 1;
                if is_suppressed {
                    continue;
                }
                let (cx, cy, scale_pair_cx) = if kind.is_pendulum_scale()
                    && src_key.zone == DuelZone::SpellTrapZone
                {
                    let (blue_x, red_x) = pendulum_scale_slot_centers(src_key.side);
                    let st_cy = board_zone_spec(src_key.side, DuelZone::SpellTrapZone).slot_cy;
                    (blue_x, st_cy, Some((blue_x, red_x)))
                } else if kind == InSlotVisualKind::NegateColumnBeam {
                    let st_cy = board_zone_spec(src_key.side, DuelZone::SpellTrapZone).slot_cy;
                    let shared_x = if let Some(existing_x) = col_negate_x {
                        existing_x
                    } else {
                        let total = anchor_slots.port_totals
                            [board_zone_spec_index(src_key.side, src_key.zone)];
                        let (px, _) =
                            resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                        col_negate_x = Some(px);
                        px
                    };
                    (shared_x, st_cy, None)
                } else {
                    let total =
                        anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                    let (px, py) = resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                    (px, py, None)
                };
                let aux_origin = if kind == InSlotVisualKind::CopyEffect {
                    resolve_copy_source_origin(step, src_key, scoped_prior, scoped_prefix)
                } else {
                    None
                };
                let column_beam = if kind == InSlotVisualKind::NegateColumnBeam && s_idx == 0 {
                    Some((cx, route.sources.len() == 1))
                } else {
                    None
                };
                let show_pulse_badge = !emitted_pulse_for_step;
                emitted_pulse_for_step = true;
                let ideal_bx = if scale_pair_cx.is_some() {
                    PLAYMAT_CENTER_X
                } else {
                    cx
                };
                let (badge_x, badge_y) = if show_pulse_badge {
                    let pos = resolve_collision_free_badge_pos(
                        ideal_bx,
                        cy - 8,
                        badge_w,
                        18,
                        obs_slice,
                        &placed_badges,
                    );
                    placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                    pos
                } else {
                    (cx, cy)
                };
                pulses.push(PulseIndicator {
                    key: format!("pulse-{step_offset}-{s_idx}"),
                    kind,
                    side: src_key.side,
                    zone: src_key.zone,
                    cx,
                    cy,
                    leader_y: cy,
                    is_chain_link: false,
                    is_temporary,
                    is_non_targeting,
                    count: step.count,
                    aux_origin,
                    scale_pair_cx,
                    column_beam,
                    badge_x,
                    badge_y,
                    badge_w,
                    stroke_color: kind.accent_color(is_cost_or_target),
                    badge_text: if show_pulse_badge {
                        badge_text_opt.take().unwrap_or_default()
                    } else {
                        String::new()
                    },
                });
            }
        }
    }

    // Keep peeking Xyz Overlay cards visible beneath the active Xyz Monster slot whenever the
    // card as a whole manipulates Xyz Materials (`is_xyz_material_active`), even on non-Attach/Detach steps.
    if card_has_xyz_material && xyz_stacks.is_empty() {
        let mz_cy = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone).slot_cy;
        xyz_stacks.push(XyzStackVisual {
            side: BoardSide::Player,
            cx: PLAYER_5SLOT_X[2],
            cy: mz_cy,
            on_emz: false,
            is_attaching: false,
            is_detaching: false,
        });
        let rect = BadgeRect::from_center(PLAYER_5SLOT_X[2], mz_cy, 56, 72);
        if !placed_badges.contains(&rect) {
            placed_badges.push(rect);
        }
    }

    let dest_vfx_items = collect_deduplicated_dest_vfx(&arcs);

    let aura_overlays = if let Some(aura) = ctx.aura_state {
        layout_board_aura_overlays(
            aura,
            chain_link_active,
            center_stage.as_ref(),
            obs_slice,
            &mut placed_badges,
        )
    } else {
        BoardAuraGeometry::default()
    };

    BoardOverlayGeometry {
        arcs,
        dest_vfx_items,
        pulses,
        token_spawns,
        xyz_stacks,
        sub_zone_indicators,
        emz_summon_accent,
        chain_link_active,
        player_lp,
        opp_lp,
        lp_trajectories,
        center_stage,
        phase_strip,
        aura_overlays,
        #[cfg(test)]
        port_totals: anchor_slots.port_totals,
    }
}

fn friendly_zone_name(z: DuelZone) -> &'static str {
    match z {
        DuelZone::Hand => "Hand",
        DuelZone::Deck => "Deck",
        DuelZone::ExtraDeck => "Extra Deck",
        DuelZone::MonsterZone => "Monster Zone",
        DuelZone::SpellTrapZone => "Spell/Trap Zone",
        DuelZone::Field => "Field",
        DuelZone::GY => "GY",
        DuelZone::Banished => "Banished",
        DuelZone::XyzMaterial => "Xyz Material",
    }
}

fn step_action_verb_with_context(step: &VisualStep, is_pend_scale: bool) -> &'static str {
    if is_pend_scale && step.action == ActionKind::ChangeLevelRankScale {
        return match step.sub_detail {
            SubActionDetail::IncreaseLevel => "Increase Pendulum Scale",
            SubActionDetail::DecreaseLevel => "Decrease Pendulum Scale",
            _ => "Modulate Pendulum Scale",
        };
    }
    step_action_verb(step)
}

pub(crate) fn step_action_verb(step: &VisualStep) -> &'static str {
    match step.sub_detail {
        SubActionDetail::MoveMonsterZone => return "Move Monster Zone",
        SubActionDetail::PlaceInFieldZone => return "Place in Field Zone",
        SubActionDetail::PlaceInPendulumZone => return "Place in Pendulum Zone",
        SubActionDetail::AddToExtraDeckFaceUp => return "Add Face-Up to Extra Deck",
        SubActionDetail::TemporaryBanishUntilEndPhase => return "Temp. Banish",
        SubActionDetail::PlaceOnTopOrBottomOfDeck => {
            return if step.item_class == AffectedItemClass::TopOfDeck {
                "Place on Top of Deck"
            } else {
                "Place on Deck"
            };
        }
        SubActionDetail::ShuffleIntoDeck if step.move_reason != Some(MoveReason::Return) => {
            return "Shuffle into Deck";
        }
        _ => {}
    }
    match step.move_reason {
        Some(MoveReason::SpecialSummon) => step.summon_mechanic.verb_label(),
        Some(MoveReason::NormalSummon) => "Normal Summon",
        Some(MoveReason::AddToHand) => "Add to Hand",
        Some(MoveReason::Equip) => "Equip",
        Some(MoveReason::Excavate) => "Excavate",
        Some(r) => r.as_str(),
        None => match step.action {
            ActionKind::Negate => {
                if step.is_any_zone_activation {
                    if step.negates_summon && step.negates_activation {
                        "Negate Summon/Act."
                    } else if step.negates_activation {
                        "Negate Activation"
                    } else {
                        "Negate Effect"
                    }
                } else if step.negate_scope == NegateScope::Attack {
                    "Negate Attack"
                } else if step.negates_summon || step.negate_scope == NegateScope::Summon {
                    "Negate Summon"
                } else {
                    "Negate"
                }
            }
            ActionKind::PayLP => "Pay LP",
            ActionKind::DamageLP => {
                if step.sub_detail == SubActionDetail::ReflectDamage {
                    "Reflect Damage"
                } else {
                    "Burn Damage"
                }
            }
            ActionKind::RecoverLP => "Gain LP",
            ActionKind::ChangeStat => match step.sub_detail {
                SubActionDetail::StatGain => "Gain ATK/DEF",
                SubActionDetail::StatLose => "Lose ATK/DEF",
                SubActionDetail::StatSetZero => "ATK/DEF to 0",
                SubActionDetail::StatDouble => "Double ATK/DEF",
                SubActionDetail::StatHalve => "Halve ATK/DEF",
                SubActionDetail::StatSwitch => "Switch ATK/DEF",
                _ => "Change ATK/DEF",
            },
            ActionKind::ChangeLevelRankScale => match step.sub_detail {
                SubActionDetail::IncreaseLevel => "Increase Lv/Rk/Scale",
                SubActionDetail::DecreaseLevel => "Decrease Lv/Rk/Scale",
                _ => "Modulate Lv/Rk/Scale",
            },
            ActionKind::ChangePosition => match step.sub_detail {
                SubActionDetail::FlipFaceDown => "Flip Face-Down",
                SubActionDetail::FlipFaceUp => "Flip Face-Up",
                SubActionDetail::ToDefensePosition => "Change to DEF",
                SubActionDetail::ToAttackPosition => "Change to ATK",
                _ => "Change Position",
            },
            ActionKind::ChangeControl => match step.sub_detail {
                SubActionDetail::TakeControl => "Take Control",
                SubActionDetail::GiveControl => "Give Control",
                SubActionDetail::SwitchControl => "Switch Control",
                _ => "Change Control",
            },
            ActionKind::CounterAction => match step.sub_detail {
                SubActionDetail::PlaceCounter => "Place Counter",
                SubActionDetail::RemoveCounter => "Remove Counter",
                SubActionDetail::DistributeCounters => "Distribute Counters",
                _ => "Counter Action",
            },
            ActionKind::BattleModifier => match step.sub_detail {
                SubActionDetail::DirectAttack => "Direct Attack",
                SubActionDetail::PiercingDamage => "Piercing Damage",
                SubActionDetail::PreventDamage => "Prevent Damage",
                SubActionDetail::DoubleBattleDamage => "Double Battle Damage",
                SubActionDetail::HalveBattleDamage => "Halve Battle Damage",
                SubActionDetail::EndBattlePhase => "End Battle Phase",
                SubActionDetail::MultiAttack => "Multi-Attack",
                SubActionDetail::RedirectOrForceAttack => "Redirect / Lock Attack",
                SubActionDetail::DefensePositionAttack => "DEF-Position Attack",
                SubActionDetail::DefensePositionAttackApplyDef => "DEF Attack (Apply DEF)",
                _ => "Battle Modifier",
            },
            ActionKind::RevealOrLook => match step.sub_detail {
                SubActionDetail::LookAtDeckOrHand => "Look at Cards",
                SubActionDetail::RevealHandOrDeck => "Reveal Cards",
                _ => "Reveal / Inspect",
            },
            ActionKind::RollOrCoin => match step.sub_detail {
                SubActionDetail::CoinToss => "Toss a Coin",
                SubActionDetail::DiceRoll => "Roll a Die",
                _ => "Dice / Coin Effect",
            },
            ActionKind::CopyOrChangeProperty => match step.sub_detail {
                SubActionDetail::CopyEffect => "Copy Effect",
                SubActionDetail::BecomeName => "Become Name",
                SubActionDetail::TreatAsTuner => "Treat as Tuner",
                SubActionDetail::ChangeAttributeOrRace => "Change Type/Attr",
                SubActionDetail::MaterialExtension => "Material Extension",
                _ => "Modify Property / Copy",
            },
            ActionKind::DeclareOrRule => match step.sub_detail {
                SubActionDetail::DeclareCardOrType => "Declare Card / Property",
                SubActionDetail::WinDuel => {
                    if step.affected_controller == TargetController::OpponentControl {
                        "Opponent Wins the Duel"
                    } else {
                        "Win the Duel"
                    }
                }
                SubActionDetail::SkipPhaseOrTurn => "Skip Phase / Turn",
                _ => "Declare / Rule Effect",
            },
            a => a.as_str(),
        },
    }
}

fn format_zone_list(zones: &[DuelZone], sep: &str) -> String {
    if zones.is_empty() {
        "Field".to_string()
    } else {
        zones
            .iter()
            .map(|&z| friendly_zone_name(z))
            .collect::<Vec<_>>()
            .join(sep)
    }
}

pub fn format_friendly_step_title(step_num: usize, step: &VisualStep) -> String {
    let verb = step_action_verb(step);
    let from_str = format_zone_list(&step.from_zones, " or ");

    match classify_step_visual_channel(step) {
        StepVisualChannel::LpRail(lp_kind) => {
            let sides = resolve_lp_target_sides(step);
            let who = match sides {
                [BoardSide::Opponent] => "Opponent LP",
                [BoardSide::Player] => "Player LP",
                _ => "Both Players' LP",
            };
            match lp_kind {
                LpRailVisualKind::PayCost => format!("Step {step_num}: Pay LP ({who})"),
                LpRailVisualKind::Heal => format!("Step {step_num}: Gain LP ({who})"),
                LpRailVisualKind::Reflect => format!("Step {step_num}: Reflect Damage → {who}"),
                LpRailVisualKind::Burn => format!("Step {step_num}: Burn Damage → {who}"),
            }
        }
        StepVisualChannel::CombatToLp(_) => format!("Step {step_num}: {verb}"),
        StepVisualChannel::CenterStage(_) => format!("Step {step_num}: {verb}"),
        StepVisualChannel::PhaseStrip(_) => format!("Step {step_num}: {verb}"),
        StepVisualChannel::ZoneBoard => {
            if step.summon_mechanic == SummonMechanic::Token {
                format!("Step {step_num}: {verb}")
            } else if step.sub_detail == SubActionDetail::MoveMonsterZone {
                format!("Step {step_num}: Move Monster Zone")
            } else if step.sub_detail == SubActionDetail::PlaceInFieldZone {
                format!("Step {step_num}: Place in Field Zone from {from_str}")
            } else if step.sub_detail == SubActionDetail::PlaceInPendulumZone {
                format!("Step {step_num}: Place in Pendulum Zone from {from_str}")
            } else if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp {
                format!("Step {step_num}: Add Face-Up from {from_str} to Extra Deck")
            } else if step.action == ActionKind::ChangeControl {
                format!("Step {step_num}: {verb} on Monster Zone")
            } else if step.move_reason == Some(MoveReason::SpecialSummon) {
                format!("Step {step_num}: {verb} from {from_str}")
            } else if step.move_reason == Some(MoveReason::NormalSummon) {
                format!("Step {step_num}: Normal Summon from {from_str}")
            } else if step.move_reason == Some(MoveReason::AddToHand) {
                format!("Step {step_num}: Add from {from_str} to Hand")
            } else if step.move_reason == Some(MoveReason::Draw) {
                format!("Step {step_num}: Draw from Deck to Hand")
            } else if let Some(tz) = step.to_zone {
                format!(
                    "Step {step_num}: {verb} from {from_str} to {}",
                    friendly_zone_name(tz)
                )
            } else {
                format!("Step {step_num}: {verb} on {from_str}")
            }
        }
    }
}

fn format_step_zone_tag(step: &VisualStep, is_cl_step: bool) -> String {
    if is_cl_step {
        return if let Some(tz) = step.to_zone {
            format!("Chain Link → {}", friendly_zone_name(tz))
        } else {
            "Chain Link (Any Zone)".to_string()
        };
    }
    match classify_step_visual_channel(step) {
        StepVisualChannel::LpRail(lp_kind) => {
            let sides = resolve_lp_target_sides(step);
            let who = match sides {
                [BoardSide::Opponent] => "Opponent LP",
                [BoardSide::Player] => "Player LP",
                _ => "Both LP",
            };
            match lp_kind {
                LpRailVisualKind::PayCost => format!("{who} → Cost"),
                LpRailVisualKind::Reflect => format!("Reflect → {who}"),
                LpRailVisualKind::Heal => format!("Heal → {who}"),
                LpRailVisualKind::Burn => format!("Burn → {who}"),
            }
        }
        StepVisualChannel::CombatToLp(ck) => {
            let sides = resolve_lp_target_sides(step);
            let who = match sides {
                [BoardSide::Opponent] => "Opponent LP",
                [BoardSide::Player] => "Player LP",
                _ => "Both LP",
            };
            match ck {
                CombatLpVisualKind::DirectAttack => format!("Monster → {who}"),
                CombatLpVisualKind::PiercingDamage => format!("DEF Monster → {who}"),
                CombatLpVisualKind::PreventDamage => "LP Shield (0 DMG)".to_string(),
                CombatLpVisualKind::DoubleDamage => "Combat → LP (×2)".to_string(),
                CombatLpVisualKind::HalveDamage => "Combat → LP (÷2)".to_string(),
            }
        }
        StepVisualChannel::CenterStage(kind) => match kind {
            CenterStageWidgetKind::CoinToss => "Center Stage • Coin Toss".to_string(),
            CenterStageWidgetKind::DiceRoll => "Center Stage • Dice Roll".to_string(),
            CenterStageWidgetKind::Declaration(dk) => format!("Center Stage • {}", dk.label()),
            CenterStageWidgetKind::WinDuel {
                winner: BoardSide::Opponent,
                ..
            } => "Center Stage • Opponent Wins".to_string(),
            CenterStageWidgetKind::WinDuel {
                winner: BoardSide::Player,
                ..
            } => "Center Stage • Win Duel".to_string(),
        },
        StepVisualChannel::PhaseStrip(ps) => match ps {
            PhaseStripVisualKind::EndBattlePhase => "Phase Strip • End BP".to_string(),
            PhaseStripVisualKind::SkipPhase {
                target_phase: Some(p),
                ..
            } => format!("Phase Strip • Skip {}", p.short_label()),
            PhaseStripVisualKind::SkipPhase {
                skips_whole_turn: true,
                ..
            } => "Phase Strip • Skip Turn".to_string(),
            PhaseStripVisualKind::SkipPhase { .. } => "Phase Strip • Skip Phase".to_string(),
        },
        StepVisualChannel::ZoneBoard => {
            if step.summon_mechanic == SummonMechanic::Token {
                return if step.to_controller == TargetController::OpponentControl {
                    "Token → Opp. Monster Zone".to_string()
                } else {
                    "Token → Monster Zone".to_string()
                };
            }
            if step.sub_detail == SubActionDetail::MoveMonsterZone {
                return "Monster Zone (Column Shift)".to_string();
            }
            let from_str = format_zone_list(&step.from_zones, " / ");
            if step.sub_detail == SubActionDetail::PlaceInFieldZone {
                return format!("{from_str} → Field Zone");
            }
            if step.sub_detail == SubActionDetail::PlaceInPendulumZone {
                return format!("{from_str} → Pendulum Scale (S/T 1 & 5)");
            }
            if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp {
                return format!("{from_str} → Extra Deck (Face-Up)");
            }
            if step.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase {
                return format!("{from_str} → Banished (Temp)");
            }
            if step.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck {
                return if step.item_class == AffectedItemClass::TopOfDeck {
                    format!("{from_str} → Deck (Top)")
                } else {
                    format!("{from_str} → Deck (Bottom/Order)")
                };
            }
            if step.move_reason == Some(MoveReason::Attach)
                || step.to_zone == Some(DuelZone::XyzMaterial)
            {
                return format!("{from_str} → Xyz Overlay");
            }
            if step.move_reason == Some(MoveReason::Detach) {
                return "Xyz Overlay → GY".to_string();
            }
            if step.move_reason == Some(MoveReason::Equip) {
                return format!("{from_str} → Spell/Trap (Equip)");
            }
            if let Some(tz) = step.to_zone {
                if tz == DuelZone::MonsterZone
                    && (step.summon_mechanic.is_extra_deck_summon()
                        || (step.from_zones == [DuelZone::ExtraDeck]
                            && step.move_reason == Some(MoveReason::SpecialSummon)))
                {
                    return format!("{from_str} → EMZ");
                }
                if step.is_face_down && tz == DuelZone::Banished {
                    return format!("{from_str} → Banished (Face-Down)");
                }
                format!("{from_str} → {}", friendly_zone_name(tz))
            } else {
                from_str
            }
        }
    }
}

fn format_step_list_heading_and_zone(
    idx: usize,
    step: &VisualStep,
    is_cl_step: bool,
    in_pendulum_block: bool,
    card_type: Option<CardType>,
    row_prior: &[VisualStep],
) -> (String, String) {
    let is_pend_scale_row = is_pendulum_scale_step(step, in_pendulum_block, row_prior);
    let is_col_negate_row =
        if !is_cl_step && !is_pend_scale_row && step.action == ActionKind::Negate {
            let route = resolve_step_zone_route_with_full_context(
                step,
                in_pendulum_block,
                card_type,
                row_prior,
                &[],
            );
            route.destinations.is_empty()
                && route.transitions.is_empty()
                && is_column_negate_step(step, &route, row_prior, &[])
        } else {
            false
        };
    let step_heading = if is_cl_step {
        let verb = step_action_verb(step);
        if step.is_any_zone_activation {
            format!("Step {}: {verb} (Any Zone)", idx + 1)
        } else if let Some(tz) = step.to_zone {
            format!(
                "Step {}: {verb} Activated Card to {}",
                idx + 1,
                friendly_zone_name(tz)
            )
        } else {
            format!("Step {}: {verb} Activated Card", idx + 1)
        }
    } else if is_pend_scale_row {
        let scale_verb = step_action_verb_with_context(step, true);
        format!("Step {}: {scale_verb} on Pendulum Zone", idx + 1)
    } else if is_col_negate_row {
        format!("Step {}: Negate on Spell/Trap Column", idx + 1)
    } else {
        format_friendly_step_title(idx + 1, step)
    };
    let zone_str = if is_pend_scale_row {
        "Pendulum Scale (S/T 1 & 5)".to_string()
    } else if is_col_negate_row {
        "Spell/Trap Column (Both)".to_string()
    } else {
        format_step_zone_tag(step, is_cl_step)
    };
    (step_heading, zone_str)
}

/// Splits a sorted slice of visible step indices into maximal contiguous `(start, count)` runs
/// so playback frames never span across hidden steps from an inactive modal branch.
pub(crate) fn split_contiguous_index_runs(indices: &[usize]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut iter = indices.iter().copied();
    let Some(mut start) = iter.next() else {
        return runs;
    };
    let mut len = 1usize;
    for idx in iter {
        if idx == start + len {
            len += 1;
        } else {
            runs.push((start, len));
            start = idx;
            len = 1;
        }
    }
    runs.push((start, len));
    runs
}

/// Persisted modal branch choice scoped to `(card_id, total_steps, selected_branch)`.
pub(crate) type ModalBranchSelection = (u32, usize, Option<usize>);

/// Pure derivation of the active modal branch index for the current render.
pub(crate) fn resolve_effective_modal_branch(
    group: &ModalBranchGroup,
    stored_choice: Option<ModalBranchSelection>,
    card_id: u32,
    total_steps: usize,
    active_step_start: usize,
) -> Option<usize> {
    let base_choice = match stored_choice {
        Some((cid, len, chosen)) if cid == card_id && len == total_steps => chosen,
        _ => group.default_selected(),
    };
    if total_steps > 0 {
        if let Some(owner) = group.branch_owning_step(active_step_start) {
            if base_choice.is_some() && base_choice != Some(owner) {
                return Some(owner);
            }
        }
    }
    base_choice
}

/// Computes an updated `user_branch_choice` value when an external step selection (e.g., clicking
/// an inline clause in `PsctInspectorView`) moves to a step owned by a different branch, or when
/// stale card state needs to be cleared. Returns `Some(next_value)` only when a write is required.
pub(crate) fn synced_modal_branch_choice_update(
    group: Option<&ModalBranchGroup>,
    stored_choice: Option<ModalBranchSelection>,
    card_id: u32,
    total_steps: usize,
    active_step_start: usize,
) -> Option<Option<ModalBranchSelection>> {
    if let Some((cid, len, _)) = stored_choice {
        if cid != card_id || len != total_steps {
            return Some(None);
        }
    }
    let group = group?;
    if total_steps == 0 {
        return None;
    }
    if let Some(owner) = group.branch_owning_step(active_step_start) {
        let base_choice = match stored_choice {
            Some((cid, len, chosen)) if cid == card_id && len == total_steps => chosen,
            _ => group.default_selected(),
        };
        if base_choice.is_some() && base_choice != Some(owner) {
            return Some(Some((card_id, total_steps, Some(owner))));
        }
    }
    None
}

#[component]
pub fn DuelBoardView(
    visual_steps: Rc<[VisualStep]>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    #[props(default = true)] is_visible: bool,
    #[props(default)] card_index: Option<Signal<Rc<CardIndex>>>,
    #[props(default)] card_id: u32,
    #[props(default)] card_name: String,
    #[props(default = 0)] pendulum_step_count: usize,
    #[props(default)] card_type: Option<CardType>,
    #[props(default)] effect_step_starts: Rc<[usize]>,
    #[props(default)] document: Option<Rc<CardDocument>>,
    #[props(default)] gist: Option<Rc<CardGist>>,
    #[props(default)] branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    #[props(default)] modal_branch_choice: Option<Signal<Option<ModalBranchSelection>>>,
    children: Element,
) -> Element {
    // Always invoke hooks unconditionally before any early return.
    let local_branch_choice = use_signal(|| None::<ModalBranchSelection>);
    let mut user_branch_choice = modal_branch_choice.unwrap_or(local_branch_choice);

    let total_steps = visual_steps.len();
    let modal_group = extract_modal_branch_group(document.as_deref(), &visual_steps);

    let latest_branch_ctx = use_hook(|| {
        Rc::new(std::cell::RefCell::new((
            0u32,
            0usize,
            None::<ModalBranchGroup>,
        )))
    });
    *latest_branch_ctx.borrow_mut() = (card_id, total_steps, modal_group.clone());

    // Keep persisted branch selection and playback filter in sync when external UI (such as
    // clicking an inline clause in PsctInspectorView) selects a step owned by a different branch,
    // so subsequently stepping Prev onto a shared preamble stays on that branch instead of snapping back.
    let branch_ctx_for_effect = Rc::clone(&latest_branch_ctx);
    let mut branch_choice_for_effect = user_branch_choice;
    let mut branch_filter_for_effect = branch_step_filter;
    use_effect(move || {
        let range = active_step_range();
        let idx = active_step_idx();
        let (cur_card_id, cur_total, cur_group) = branch_ctx_for_effect.borrow().clone();
        let step_start = if cur_total == 0 {
            0
        } else if range.1 > 0 && range.0 < cur_total {
            range.0
        } else if let Some(i) = idx {
            i.min(cur_total - 1)
        } else {
            0
        };
        let stored = *branch_choice_for_effect.peek();
        if let Some(next_choice) = synced_modal_branch_choice_update(
            cur_group.as_ref(),
            stored,
            cur_card_id,
            cur_total,
            step_start,
        ) {
            branch_choice_for_effect.set(next_choice);
            if let Some(ref mut fsig) = branch_filter_for_effect {
                let next_filter = match (cur_group.as_ref(), next_choice) {
                    (Some(group), Some((_, _, chosen))) => {
                        Some(Rc::from(group.visible_step_indices(chosen)))
                    }
                    _ => None,
                };
                fsig.set(next_filter);
            }
        }
    });

    if !is_visible {
        return rsx! {
            section { class: "panel panel-right", {children} }
        };
    }

    let (raw_range_start, raw_range_count) = if total_steps == 0 {
        (0, 0)
    } else {
        let current = active_step_range();
        if current.1 > 0 && current.0 < total_steps {
            (current.0, current.1.min(total_steps - current.0))
        } else if let Some(idx) = active_step_idx() {
            resolve_highlighted_step_range(&visual_steps, idx, 1)
        } else {
            resolve_highlighted_step_range(&visual_steps, 0, 1)
        }
    };

    // Derive effective Modal Branch selection purely without mutating signals during render.
    let effective_branch: Option<usize> = modal_group.as_ref().and_then(|group| {
        resolve_effective_modal_branch(
            group,
            user_branch_choice(),
            card_id,
            total_steps,
            raw_range_start,
        )
    });

    let visible_step_indices: Vec<usize> = match &modal_group {
        Some(group) => group.visible_step_indices(effective_branch),
        None => (0..total_steps).collect(),
    };
    let visible_step_set: HashSet<usize> = visible_step_indices.iter().copied().collect();

    // Ensure the active step range stays inside the currently selected branch when modal tabs are active.
    let (range_start, range_count) = if total_steps == 0 {
        (0, 0)
    } else if !visible_step_set.is_empty() && !visible_step_set.contains(&raw_range_start) {
        let fallback_idx = visible_step_indices[0];
        let (fs, fc) = resolve_highlighted_step_range(&visual_steps, fallback_idx, 1);
        let clipped_count = (fs..fs + fc)
            .take_while(|i| visible_step_set.contains(i))
            .count()
            .max(1);
        (fs, clipped_count)
    } else {
        let clipped_count = if visible_step_set.is_empty() {
            raw_range_count
        } else {
            (raw_range_start..raw_range_start + raw_range_count)
                .take_while(|i| visible_step_set.contains(i))
                .count()
                .max(1)
        };
        (raw_range_start, clipped_count)
    };

    let prior_steps: &[VisualStep] = if range_start <= total_steps {
        &visual_steps[..range_start]
    } else {
        &[]
    };
    let active_slice: &[VisualStep] = if range_count > 0 && range_start < total_steps {
        &visual_steps[range_start..range_start + range_count]
    } else {
        &[]
    };

    let active_indices: HashSet<usize> = (range_start..range_start + range_count).collect();
    let all_chain_link_flags = resolve_chain_link_step_flags(&[], &visual_steps);
    let active_chain_link_flags: &[bool] = if range_count > 0 && range_start < total_steps {
        &all_chain_link_flags[range_start..range_start + range_count]
    } else {
        &[]
    };

    let aura_state = extract_board_aura_state(
        document.as_deref(),
        gist.as_deref(),
        &visual_steps,
        card_type,
        (range_start, range_count),
    );
    let overlay_ctx = OverlayBuildContext {
        range_start,
        pendulum_step_count,
        card_type,
        effect_step_starts: &effect_step_starts,
        has_xyz_material: is_xyz_material_active(&visual_steps),
        aura_state: if aura_state.is_empty() {
            None
        } else {
            Some(&aura_state)
        },
    };
    let zone_states = compute_active_zone_states_with_full_context(
        prior_steps,
        active_slice,
        active_chain_link_flags,
        overlay_ctx,
    );
    let BoardOverlayGeometry {
        arcs,
        dest_vfx_items,
        pulses,
        token_spawns,
        xyz_stacks,
        sub_zone_indicators,
        emz_summon_accent,
        chain_link_active,
        player_lp,
        opp_lp,
        lp_trajectories,
        center_stage,
        phase_strip,
        aura_overlays,
        ..
    } = build_board_overlays_with_context_and_flags(
        prior_steps,
        active_slice,
        active_chain_link_flags,
        overlay_ctx,
    );

    let emz_active = active_slice.iter().any(|st| {
        st.summon_mechanic.is_extra_deck_summon()
            || st.from_zones.contains(&DuelZone::ExtraDeck)
                && st.to_zone == Some(DuelZone::MonsterZone)
    });

    let all_frames = build_conjunction_playback_frames(&visual_steps);
    let visible_frames: Vec<(usize, usize)> = all_frames
        .into_iter()
        .flat_map(|frame| {
            let kept: Vec<usize> = frame
                .indices
                .into_iter()
                .filter(|i| visible_step_set.contains(i))
                .collect();
            split_contiguous_index_runs(&kept)
        })
        .collect();
    let visible_frames_rc: Rc<[(usize, usize)]> = Rc::from(visible_frames.as_slice());
    let visible_indices_rc: Rc<[usize]> = Rc::from(visible_step_indices.as_slice());

    rsx! {
        section { class: "panel panel-right",
            div { class: "panel-header",
                div {
                    h2 { "Step-by-Step Board Playthrough" }
                    span { class: "brand-sub", id: "board-cadence-badge",
                        if total_steps == 0 && !aura_state.is_empty() {
                            "Live continuous Board State & Aura overlay active on the 2-player playmat."
                        } else {
                            "Step through how this card moves cards across the 2-player field, hand, Deck, and GY."
                        }
                    }
                }
                div { class: "board-controls",
                    button {
                        class: "secondary-btn scrubber-btn",
                        id: "step-prev-btn",
                        r#type: "button",
                        disabled: visible_frames.is_empty(),
                        onclick: {
                            let frames_prev = Rc::clone(&visible_frames_rc);
                            move |_| {
                                if !frames_prev.is_empty() {
                                    is_playing.set(false);
                                    let cur_pos = frames_prev
                                        .iter()
                                        .position(|&(s, c)| range_start >= s && range_start < s + c)
                                        .unwrap_or(0);
                                    let prev_pos = if cur_pos == 0 {
                                        frames_prev.len() - 1
                                    } else {
                                        cur_pos - 1
                                    };
                                    let r = frames_prev[prev_pos];
                                    active_step_idx.set(Some(r.0));
                                    active_step_range.set(r);
                                }
                            }
                        },
                        "◀ Prev"
                    }
                    button {
                        class: "secondary-btn",
                        id: "play-all-steps-btn",
                        r#type: "button",
                        disabled: visible_frames.is_empty(),
                        onclick: {
                            let frames_play = Rc::clone(&visible_frames_rc);
                            let indices_play = Rc::clone(&visible_indices_rc);
                            let has_modal = modal_group.is_some();
                            let mut filter_sig = branch_step_filter;
                            move |_| {
                                if !frames_play.is_empty() {
                                    let next_play = !is_playing();
                                    if let Some(ref mut fsig) = filter_sig {
                                        fsig.set(if has_modal {
                                            Some(Rc::clone(&indices_play))
                                        } else {
                                            None
                                        });
                                    }
                                    if next_play {
                                        let r = frames_play[0];
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    }
                                    is_playing.set(next_play);
                                }
                            }
                        },
                        if is_playing() {
                            "⏸ Pause"
                        } else {
                            "▶ Play Steps"
                        }
                    }
                    button {
                        class: "secondary-btn scrubber-btn",
                        id: "step-next-btn",
                        r#type: "button",
                        disabled: visible_frames.is_empty(),
                        onclick: {
                            let frames_next = Rc::clone(&visible_frames_rc);
                            move |_| {
                                if !frames_next.is_empty() {
                                    is_playing.set(false);
                                    let cur_pos = frames_next
                                        .iter()
                                        .position(|&(s, c)| range_start >= s && range_start < s + c)
                                        .unwrap_or(0);
                                    let next_pos = (cur_pos + 1) % frames_next.len();
                                    let r = frames_next[next_pos];
                                    active_step_idx.set(Some(r.0));
                                    active_step_range.set(r);
                                }
                            }
                        },
                        "Next ▶"
                    }
                }
            }

            if let Some(ref group) = modal_group {
                div {
                    class: "modal-branch-bar",
                    id: "modal-branch-tabs",
                    role: "tablist",
                    "aria-label": "{group.header_label}",
                    span { class: "preset-label", "{group.header_label}" }
                    if group.mode == ModalBranchMode::SequentialBullets {
                        {
                            let is_all_active = effective_branch.is_none();
                            let all_cls = if is_all_active {
                                "filter-chip branch-tab-btn active"
                            } else {
                                "filter-chip branch-tab-btn"
                            };
                            let all_entry = group.entry_step_for_selection(None).unwrap_or(0);
                            let all_indices: Rc<[usize]> = Rc::from(group.visible_step_indices(None));
                            let steps_for_all = Rc::clone(&visual_steps);
                            let mut filter_sig = branch_step_filter;
                            rsx! {
                                button {
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_all_active}",
                                    "data-branch-idx": "all",
                                    class: "{all_cls}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        user_branch_choice.set(Some((card_id, total_steps, None)));
                                        if let Some(ref mut fsig) = filter_sig {
                                            fsig.set(Some(Rc::clone(&all_indices)));
                                        }
                                        let r = resolve_highlighted_step_range(&steps_for_all, all_entry, 1);
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    },
                                    "All (In Sequence)"
                                }
                            }
                        }
                    }
                    for (b_idx , branch) in group.branches.iter().enumerate() {
                        {
                            let is_active_branch = effective_branch == Some(b_idx);
                            let tab_cls = if is_active_branch {
                                "filter-chip branch-tab-btn active"
                            } else {
                                "filter-chip branch-tab-btn"
                            };
                            let entry_idx = group.entry_step_for_selection(Some(b_idx)).unwrap_or(0);
                            let b_visible: Rc<[usize]> = Rc::from(group.visible_step_indices(Some(b_idx)));
                            let steps_for_b = Rc::clone(&visual_steps);
                            let mut filter_sig = branch_step_filter;
                            rsx! {
                                button {
                                    key: "branch-tab-{b_idx}",
                                    r#type: "button",
                                    role: "tab",
                                    "aria-selected": "{is_active_branch}",
                                    "data-branch-idx": "{b_idx}",
                                    class: "{tab_cls}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        user_branch_choice.set(Some((card_id, total_steps, Some(b_idx))));
                                        if let Some(ref mut fsig) = filter_sig {
                                            fsig.set(Some(Rc::clone(&b_visible)));
                                        }
                                        let r = resolve_highlighted_step_range(&steps_for_b, entry_idx, 1);
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    },
                                    "{branch.label}"
                                }
                            }
                        }
                    }
                }
            }

            if !aura_state.summary_items.is_empty() {
                div {
                    class: "board-aura-bar",
                    id: "board-aura-status-bar",
                    role: "status",
                    "aria-label": "Active Board Auras & Modifiers",
                    span { class: "preset-label",
                        if total_steps == 0 {
                            "Live Aura Frame:"
                        } else {
                            "Board Auras:"
                        }
                    }
                    for (a_idx , item) in aura_state.summary_items.iter().enumerate() {
                        span {
                            key: "aura-chip-{a_idx}",
                            class: "aura-status-chip {item.badge_class}",
                            title: "{item.detail}",
                            "{item.badge_label}: {item.zone_tag}"
                        }
                    }
                }
            }

            if !visible_frames.is_empty() {
                div { class: "step-scrubber-bar", role: "group", "aria-label": "Step Scrubber Pills",
                    span { class: "preset-label", "Playthrough:" }
                    for (f_idx , &(first_step , count)) in visible_frames.iter().enumerate() {
                        {
                            let is_active_pill = (first_step..first_step + count)
                                .any(|i| active_indices.contains(&i));
                            let pill_cls = if is_active_pill {
                                "filter-chip step-pill active"
                            } else {
                                "filter-chip step-pill"
                            };
                            let label = if count > 1 {
                                format!(
                                    "Steps {}–{} (Same Time)",
                                    first_step + 1,
                                    first_step + count
                                )
                            } else {
                                format!("Step {}", first_step + 1)
                            };
                            rsx! {
                                button {
                                    key: "frame-pill-{f_idx}",
                                    r#type: "button",
                                    class: "{pill_cls}",
                                    "data-frame-idx": "{f_idx}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        active_step_idx.set(Some(first_step));
                                        active_step_range.set((first_step, count));
                                    },
                                    "{label}"
                                }
                            }
                        }
                    }
                }
            }

            div { class: "duel-board-wrapper",
                svg {
                    id: "duel-board-svg",
                    view_box: "0 0 720 680",
                    xmlns: "http://www.w3.org/2000/svg",
                    role: "img",
                    "aria-label": "2-Player Mirrored Yu-Gi-Oh! Tactical Duel Playmat",
                    title { "2-Player Mirrored Yu-Gi-Oh! Tactical Duel Playmat" }
                    defs {
                        linearGradient {
                            id: "playmat-surface-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "0%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#0A0E1C" }
                            stop { offset: "50%", "stop-color": "#070B14" }
                            stop { offset: "100%", "stop-color": "#081020" }
                        }
                        linearGradient {
                            id: "opp-half-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "0%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#F43F5E", "stop-opacity": "0.08" }
                            stop { offset: "100%", "stop-color": "#881337", "stop-opacity": "0.02" }
                        }
                        linearGradient {
                            id: "player-half-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "0%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#0369A1", "stop-opacity": "0.02" }
                            stop { offset: "100%", "stop-color": "#38BDF8", "stop-opacity": "0.08" }
                        }
                        pattern {
                            id: "playmat-tactical-grid",
                            width: "24",
                            height: "24",
                            "patternUnits": "userSpaceOnUse",
                            path {
                                d: "M 24 0 L 0 0 0 24",
                                fill: "none",
                                stroke: "rgba(148, 163, 184, 0.035)",
                                "stroke-width": "0.75",
                            }
                        }
                        marker {
                            id: "arrow-cost",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#F59E0B" }
                        }
                        marker {
                            id: "arrow-effect",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#38BDF8" }
                        }
                        marker {
                            id: "arrow-burn",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#F43F5E" }
                        }
                        marker {
                            id: "arrow-heal",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#10B981" }
                        }
                        marker {
                            id: "arrow-reflect",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#C084FC" }
                        }
                        marker {
                            id: "arrow-double",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#FB923C" }
                        }
                        marker {
                            id: "arrow-halve",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#818CF8" }
                        }
                        radialGradient {
                            id: "burn-orb-grad",
                            cx: "50%",
                            cy: "50%",
                            r: "50%",
                            stop { offset: "0%", "stop-color": "#FEF08A" }
                            stop { offset: "45%", "stop-color": "#FB7185" }
                            stop { offset: "100%", "stop-color": "#E11D48", "stop-opacity": "0" }
                        }
                        radialGradient {
                            id: "victory-sun-grad",
                            cx: "50%",
                            cy: "50%",
                            r: "50%",
                            stop { offset: "0%", "stop-color": "#FEF08A", "stop-opacity": "0.95" }
                            stop { offset: "55%", "stop-color": "#F59E0B", "stop-opacity": "0.4" }
                            stop { offset: "100%", "stop-color": "#F59E0B", "stop-opacity": "0" }
                        }
                        radialGradient {
                            id: "opp-victory-sun-grad",
                            cx: "50%",
                            cy: "50%",
                            r: "50%",
                            stop { offset: "0%", "stop-color": "#FDA4AF", "stop-opacity": "0.95" }
                            stop { offset: "55%", "stop-color": "#E11D48", "stop-opacity": "0.42" }
                            stop { offset: "100%", "stop-color": "#E11D48", "stop-opacity": "0" }
                        }
                        marker {
                            id: "arrow-copy",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#C084FC" }
                        }
                        marker {
                            id: "arrow-def-atk",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#38BDF8" }
                        }
                        marker {
                            id: "arrow-redirect",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#F59E0B" }
                        }
                        linearGradient {
                            id: "column-beam-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "0%",
                            stop { offset: "0%", "stop-color": "#F43F5E", "stop-opacity": "0.02" }
                            stop { offset: "22%", "stop-color": "#F43F5E", "stop-opacity": "0.24" }
                            stop { offset: "50%", "stop-color": "#38BDF8", "stop-opacity": "0.34" }
                            stop { offset: "78%", "stop-color": "#F43F5E", "stop-opacity": "0.24" }
                            stop { offset: "100%", "stop-color": "#F43F5E", "stop-opacity": "0.02" }
                        }
                        linearGradient {
                            id: "pendulum-scale-beam-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "0%",
                            stop { offset: "0%", "stop-color": "#38BDF8", "stop-opacity": "0.9" }
                            stop { offset: "50%", "stop-color": "#A78BFA", "stop-opacity": "0.65" }
                            stop { offset: "100%", "stop-color": "#F43F5E", "stop-opacity": "0.9" }
                        }
                        linearGradient {
                            id: "trap-monster-split-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#EC4899", "stop-opacity": "0.88" }
                            stop { offset: "48%", "stop-color": "#EC4899", "stop-opacity": "0.65" }
                            stop { offset: "52%", "stop-color": "#F59E0B", "stop-opacity": "0.65" }
                            stop { offset: "100%", "stop-color": "#F59E0B", "stop-opacity": "0.88" }
                        }
                        linearGradient {
                            id: "stat-shimmer-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#A78BFA", "stop-opacity": "0" }
                            stop { offset: "50%", "stop-color": "#E0F2FE", "stop-opacity": "0.72" }
                            stop { offset: "100%", "stop-color": "#38BDF8", "stop-opacity": "0" }
                        }
                        linearGradient {
                            id: "look-scan-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "0%",
                            stop { offset: "0%", "stop-color": "#22D3EE", "stop-opacity": "0" }
                            stop { offset: "50%", "stop-color": "#22D3EE", "stop-opacity": "0.42" }
                            stop { offset: "100%", "stop-color": "#22D3EE", "stop-opacity": "0" }
                        }
                        marker {
                            id: "arrow-banish",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#A855F7" }
                        }
                        marker {
                            id: "arrow-tribute",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#FBBF24" }
                        }
                        marker {
                            id: "arrow-bounce",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#2DD4BF" }
                        }
                        marker {
                            id: "arrow-equip",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#34D399" }
                        }
                        marker {
                            id: "arrow-synchro",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#E2E8F0" }
                        }
                        marker {
                            id: "arrow-xyz",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#FACC15" }
                        }
                        marker {
                            id: "arrow-ritual",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#3B82F6" }
                        }
                        marker {
                            id: "arrow-fusion",
                            view_box: "0 0 10 10",
                            "refX": "7",
                            "refY": "5",
                            "markerWidth": "6",
                            "markerHeight": "6",
                            orient: "auto-start-reverse",
                            path { d: "M 0 1 L 10 5 L 0 9 z", fill: "#C084FC" }
                        }
                        linearGradient {
                            id: "tribute-beam-grad",
                            x1: "0%",
                            y1: "100%",
                            x2: "0%",
                            y2: "0%",
                            stop { offset: "0%", "stop-color": "#F59E0B", "stop-opacity": "0.65" }
                            stop { offset: "55%", "stop-color": "#FDE047", "stop-opacity": "0.42" }
                            stop { offset: "100%", "stop-color": "#FEF9C3", "stop-opacity": "0" }
                        }
                        linearGradient {
                            id: "tribute-beam-grad-opp",
                            x1: "0%",
                            y1: "0%",
                            x2: "0%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#F59E0B", "stop-opacity": "0.65" }
                            stop { offset: "55%", "stop-color": "#FDE047", "stop-opacity": "0.42" }
                            stop { offset: "100%", "stop-color": "#FEF9C3", "stop-opacity": "0" }
                        }
                        linearGradient {
                            id: "token-holo-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#38BDF8", "stop-opacity": "0.35" }
                            stop { offset: "50%", "stop-color": "#94A3B8", "stop-opacity": "0.45" }
                            stop { offset: "100%", "stop-color": "#2DD4BF", "stop-opacity": "0.35" }
                        }
                        radialGradient {
                            id: "banish-rift-grad",
                            cx: "50%",
                            cy: "50%",
                            r: "50%",
                            stop { offset: "0%", "stop-color": "#090414", "stop-opacity": "0.95" }
                            stop { offset: "62%", "stop-color": "#7C3AED", "stop-opacity": "0.52" }
                            stop { offset: "100%", "stop-color": "#C084FC", "stop-opacity": "0" }
                        }
                        linearGradient {
                            id: "aegis-dome-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#38BDF8", "stop-opacity": "0.18" }
                            stop { offset: "50%", "stop-color": "#10B981", "stop-opacity": "0.24" }
                            stop { offset: "100%", "stop-color": "#60A5FA", "stop-opacity": "0.14" }
                        }
                        linearGradient {
                            id: "aegis-prism-grad",
                            x1: "0%",
                            y1: "0%",
                            x2: "100%",
                            y2: "100%",
                            stop { offset: "0%", "stop-color": "#C084FC", "stop-opacity": "0.24" }
                            stop { offset: "50%", "stop-color": "#38BDF8", "stop-opacity": "0.26" }
                            stop { offset: "100%", "stop-color": "#FBBF24", "stop-opacity": "0.20" }
                        }
                    }

                    // Outer 2-Player Playmat Frame & Bevel
                    rect {
                        x: "4",
                        y: "4",
                        width: "712",
                        height: "672",
                        rx: "14",
                        fill: "url(#playmat-surface-grad)",
                        stroke: "#334155",
                        "stroke-width": "2",
                    }
                    rect {
                        x: "7",
                        y: "7",
                        width: "706",
                        height: "666",
                        rx: "11",
                        fill: "url(#playmat-tactical-grid)",
                        stroke: "rgba(148, 163, 184, 0.14)",
                        "stroke-width": "1",
                    }

                    // Top Half (Opponent Tactical Field Tint)
                    rect {
                        x: "8",
                        y: "8",
                        width: "704",
                        height: "330",
                        rx: "9",
                        fill: "url(#opp-half-grad)",
                        stroke: "none",
                    }

                    // Bottom Half (Player Tactical Field Tint)
                    rect {
                        x: "8",
                        y: "342",
                        width: "704",
                        height: "330",
                        rx: "9",
                        fill: "url(#player-half-grad)",
                        stroke: "none",
                    }

                    // Subtle Center Line Divider (strictly within center 5-column playfield x=130..590, interrupted cleanly by EMZ L and EMZ R) & Side Watermarks
                    line {
                        x1: "130",
                        y1: "{PLAYMAT_CENTER_Y}",
                        x2: "232",
                        y2: "{PLAYMAT_CENTER_Y}",
                        stroke: "#334155",
                        "stroke-width": "1.2",
                        "stroke-dasharray": "5 4",
                    }
                    if !chain_link_active && center_stage.is_none() {
                        line {
                            x1: "306",
                            y1: "{PLAYMAT_CENTER_Y}",
                            x2: "414",
                            y2: "{PLAYMAT_CENTER_Y}",
                            stroke: "#334155",
                            "stroke-width": "1.2",
                            "stroke-dasharray": "5 4",
                        }
                    }
                    line {
                        x1: "488",
                        y1: "{PLAYMAT_CENTER_Y}",
                        x2: "590",
                        y2: "{PLAYMAT_CENTER_Y}",
                        stroke: "#334155",
                        "stroke-width": "1.2",
                        "stroke-dasharray": "5 4",
                    }
                    g { id: "playmat-center-status",
                        text {
                            x: "177",
                            y: "332",
                            "text-anchor": "middle",
                            fill: "rgba(253, 164, 175, 0.72)",
                            "font-size": "7.5",
                            "font-weight": "800",
                            "letter-spacing": "0.05em",
                            "▲ OPPONENT"
                        }
                        text {
                            x: "177",
                            y: "354",
                            "text-anchor": "middle",
                            fill: "rgba(125, 211, 252, 0.72)",
                            "font-size": "7.5",
                            "font-weight": "800",
                            "letter-spacing": "0.05em",
                            "▼ YOU"
                        }
                    }

                    // Shared Extra Monster Zones (EMZ Left & EMZ Right matching Monster Zone slot geometry in Columns 2 & 4)
                    for (e_idx , emz) in EMZ_SLOTS.iter().enumerate() {
                        {
                            let summon_accent = emz_summon_accent[e_idx];
                            let is_slot_lit = is_emz_slot_lit(emz_active, &emz_summon_accent, e_idx);
                            let emz_cls = if is_slot_lit {
                                "emz-slot emz-active playmat-card-slot"
                            } else {
                                "emz-slot playmat-card-slot"
                            };
                            let emz_stroke = summon_accent
                                .map(|(c, _)| c)
                                .unwrap_or(if is_slot_lit { "#38BDF8" } else { "#475569" });
                            let emz_label_fill = summon_accent
                                .map(|(c, _)| c)
                                .unwrap_or(if is_slot_lit { "#7DD3FC" } else { "#64748B" });
                            let def_x = emz.cx - DEF_RETICLE_W / 2;
                            let def_y = emz.cy - DEF_RETICLE_H / 2;
                            rsx! {
                                g {
                                    key: "{emz.id}",
                                    id: "{emz.id}",
                                    class: "{emz_cls}",
                                    text {
                                        x: "{emz.cx}",
                                        y: "{emz.y - 4}",
                                        "text-anchor": "middle",
                                        fill: "{emz_label_fill}",
                                        "font-size": "7.5",
                                        "font-weight": "800",
                                        "letter-spacing": "0.06em",
                                        "{emz.label}"
                                    }
                                    rect {
                                        class: "zone-slot-rect",
                                        x: "{emz.x}",
                                        y: "{emz.y}",
                                        width: "{emz.w}",
                                        height: "{emz.h}",
                                        rx: "3.5",
                                        fill: if summon_accent.is_some() {
                                            "rgba(15, 23, 42, 0.88)"
                                        } else if is_slot_lit {
                                            "rgba(56, 189, 248, 0.2)"
                                        } else {
                                            "rgba(10, 16, 30, 0.82)"
                                        },
                                        stroke: "{emz_stroke}",
                                        "stroke-width": if summon_accent.is_some() { "2" } else { "1.3" },
                                    }
                                    // Inner horizontal DEF-position card reticle (identical to Main Monster Zone slots)
                                    rect {
                                        x: "{def_x}",
                                        y: "{def_y}",
                                        width: "{DEF_RETICLE_W}",
                                        height: "{DEF_RETICLE_H}",
                                        rx: "2",
                                        fill: "none",
                                        stroke: if is_slot_lit { "rgba(125, 211, 252, 0.55)" } else { "rgba(71, 85, 105, 0.45)" },
                                        "stroke-width": "0.9",
                                        "stroke-dasharray": "3 2",
                                    }
                                }
                            }
                        }
                    }

                    // Mirrored 2-Player Zones with Rim Headers, Card Slots, and Active-Only Delta/Choice Pills
                    for spec in BOARD_ZONE_SPECS.iter() {
                        {
                            let state = zone_states.get(&spec.key);
                            let is_from = state.is_some_and(|s| s.is_from);
                            let is_to = state.is_some_and(|s| s.is_to);
                            let is_choice = state.is_some_and(|s| s.is_disjunctive_choice);
                            let mut zone_cls = String::from("duel-zone");
                            if spec.key.side == BoardSide::Opponent {
                                zone_cls.push_str(" zone-opponent");
                            } else {
                                zone_cls.push_str(" zone-player");
                            }
                            if is_from {
                                zone_cls.push_str(" zone-from");
                            }
                            if is_to {
                                zone_cls.push_str(" zone-to");
                            }
                            if is_choice {
                                zone_cls.push_str(" zone-choice");
                            }
                            let aura_mood = aura_overlays.zone_moods
                                [board_zone_spec_index(spec.key.side, spec.key.zone)];
                            match aura_mood {
                                AuraZoneMood::Protected => zone_cls.push_str(" zone-aura-protected"),
                                AuraZoneMood::Locked => zone_cls.push_str(" zone-aura-locked"),
                                AuraZoneMood::SelfLocked => zone_cls.push_str(" zone-aura-selflock"),
                                AuraZoneMood::Origin => zone_cls.push_str(" zone-aura-origin"),
                                AuraZoneMood::Redirect => zone_cls.push_str(" zone-aura-redirect"),
                                AuraZoneMood::None => {}
                            }

                            let side_prefix = spec.key.side.id_prefix();
                            let zone_id_str = spec.key.zone.id_str();
                            let dom_id = if spec.key.side == BoardSide::Player {
                                format!("zone-{zone_id_str}")
                            } else {
                                format!("zone-opp-{zone_id_str}")
                            };
                            let badge_label = state.and_then(|s| s.badge_label.as_deref());
                            let display_title = if spec.w < 200 && badge_label.is_some() {
                                spec.compact_title
                            } else {
                                spec.title
                            };

                            rsx! {
                                g {
                                    key: "{side_prefix}-{zone_id_str}",
                                    id: "{dom_id}",
                                    class: "{zone_cls}",
                                    "data-side": "{side_prefix}",
                                    "data-zone": "{zone_id_str}",
                                    "data-zone-delta": "{badge_label.unwrap_or(\"\")}",

                                    // Outer Zone Container
                                    rect {
                                        class: "zone-outer",
                                        x: "{spec.x}",
                                        y: "{spec.y}",
                                        width: "{spec.w}",
                                        height: "{spec.h}",
                                        rx: "{spec.rx}",
                                    }

                                    // Dedicated Rim Header Strip (keeps card slot area 100% clear of label text)
                                    rect {
                                        class: "zone-rim-bg",
                                        x: "{spec.x + 1}",
                                        y: "{spec.rim_y + 1}",
                                        width: "{spec.w - 2}",
                                        height: "{spec.rim_h - 1}",
                                        rx: "4",
                                        fill: "rgba(8, 12, 22, 0.82)",
                                        stroke: "none",
                                    }
                                    text {
                                        class: "zone-rim-title",
                                        x: "{spec.title_x}",
                                        y: "{spec.title_y}",
                                        "text-anchor": "start",
                                        "{display_title}"
                                    }
                                    if spec.w >= 200 && badge_label.is_none() {
                                        text {
                                            class: "zone-sub",
                                            x: "{spec.x + spec.w - 8}",
                                            y: "{spec.title_y}",
                                            "text-anchor": "end",
                                            "{spec.subtitle}"
                                        }
                                    }

                                    // Tactical Card Slots & Zone Motifs inside Slot Body
                                    {render_zone_slots_svg(spec)}

                                    // Active-Only Delta / Disjunctive Choice / Role Pill in Rim Corner
                                    if let Some(pill_txt) = badge_label {
                                        {
                                            let char_len = pill_txt.chars().count() as i32;
                                            let badge_w = (char_len * 9 / 2 + 12).clamp(24, 46);
                                            let badge_h = (spec.rim_h - 3).max(11);
                                            let badge_x = spec.x + spec.w - badge_w - 3;
                                            let badge_y = spec.rim_y + (spec.rim_h - badge_h) / 2;
                                            let badge_stroke = if is_choice {
                                                "#F59E0B"
                                            } else if is_to {
                                                "#38BDF8"
                                            } else {
                                                "#F59E0B"
                                            };
                                            let badge_fill = if is_choice {
                                                "#271705"
                                            } else if is_to {
                                                "#08253A"
                                            } else {
                                                "#231608"
                                            };
                                            let badge_text_fill = if is_choice {
                                                "#FDE68A"
                                            } else if is_to {
                                                "#7DD3FC"
                                            } else {
                                                "#FCD34D"
                                            };
                                            rsx! {
                                                rect {
                                                    class: "zone-counter-rect",
                                                    x: "{badge_x}",
                                                    y: "{badge_y}",
                                                    width: "{badge_w}",
                                                    height: "{badge_h}",
                                                    rx: "3",
                                                    fill: "{badge_fill}",
                                                    stroke: "{badge_stroke}",
                                                    "stroke-width": "1.1",
                                                }
                                                text {
                                                    class: "zone-counter-text",
                                                    x: "{badge_x + badge_w / 2}",
                                                    y: "{badge_y + badge_h - 3}",
                                                    "text-anchor": "middle",
                                                    "font-size": "7.5",
                                                    "font-family": "monospace",
                                                    "font-weight": "800",
                                                    fill: "{badge_text_fill}",
                                                    "{pill_txt}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Dedicated Player & Opponent LP HUD Rails + Compact Turn/Phase Strip
                    {render_lp_hud_svg(&opp_lp)}
                    {render_lp_hud_svg(&player_lp)}
                    {render_phase_strip_svg(&phase_strip)}

                    // Center-Corridor Floating Chain Link / Activated Card (`Any Zone`) Node frame
                    // (Header & footer labels render above arc halos in `#chain-link-node-labels` below.)
                    if chain_link_active {
                        g {
                            id: "chain-link-node",
                            class: "chain-link-node",
                            rect {
                                x: "{CHAIN_LINK_NODE_X}",
                                y: "{CHAIN_LINK_NODE_Y}",
                                width: "{CHAIN_LINK_NODE_W}",
                                height: "{CHAIN_LINK_NODE_H}",
                                rx: "8",
                                fill: "#0C1327",
                                stroke: "#A78BFA",
                                "stroke-width": "1.8",
                            }
                            // Subtle activated-card portrait silhouette centered under the Negate ring
                            rect {
                                x: "{CHAIN_LINK_NODE_CX - 12}",
                                y: "{CHAIN_LINK_NODE_CY - 16}",
                                width: "24",
                                height: "30",
                                rx: "3",
                                fill: "rgba(30, 41, 59, 0.78)",
                                stroke: "rgba(167, 139, 250, 0.48)",
                                "stroke-width": "1.1",
                                "stroke-dasharray": "3 2",
                            }
                        }
                    }

                    // Living Ambient Board Aura Underlay (Protection Shields, Floodgate Barriers,
                    // Physical Zone Lock X-Bars, GY Redirect Detour Streams, Self-Activation Origins & Rule VFX)
                    if aura_overlays.has_any() {
                        {render_aura_underlay_svg(&aura_overlays)}
                    }

                    // Dynamic Bezier Transition & Living In-Slot Micro-Visual Overlay
                    // Pass 1 renders all arcs, flying cards, and mechanic-specific in-slot SVG animations;
                    // Pass 2 renders all floating badge pills & leaders on top in `#board-transition-badge-layer`
                    // so no trajectory halo, beam, or in-slot animation can ever occlude a floating badge.
                    g { id: "board-transition-layer",
                        for (x_idx , stack) in xyz_stacks.iter().enumerate() {
                            {render_xyz_overlay_stack_svg(stack, x_idx)}
                        }

                        for spawn in &token_spawns {
                            {render_token_spawn_svg(spawn)}
                        }

                        for arc in &arcs {
                            {render_transition_vfx_svg(arc)}
                        }

                        for dest in &dest_vfx_items {
                            {render_dest_vfx_item_svg(dest)}
                        }

                        for arc in &arcs {
                            {render_flying_card_token_svg(arc)}
                        }

                        for pulse in &pulses {
                            {render_in_slot_effect_svg(pulse)}
                        }

                        for ind in &sub_zone_indicators {
                            {render_sub_zone_indicator_svg(ind)}
                        }

                        g { id: "board-transition-badge-layer",
                            for arc in &arcs {
                                if arc.show_badge {
                                    {
                                        let bw = arc.badge_w;
                                        let leader_dist_sq = (arc.badge_x - arc.anchor_x).pow(2)
                                            + (arc.badge_y - arc.anchor_y).pow(2);
                                        rsx! {
                                            g { key: "{arc.key}-badge",
                                                if leader_dist_sq > 144 {
                                                    line {
                                                        x1: "{arc.anchor_x}",
                                                        y1: "{arc.anchor_y}",
                                                        x2: "{arc.badge_x}",
                                                        y2: "{arc.badge_y}",
                                                        stroke: "{arc.stroke_color}",
                                                        "stroke-width": "1.1",
                                                        "stroke-dasharray": "2 2",
                                                        "stroke-opacity": "0.75",
                                                    }
                                                }
                                                rect {
                                                    x: "{arc.badge_x - bw / 2}",
                                                    y: "{arc.badge_y - 9}",
                                                    width: "{bw}",
                                                    height: "18",
                                                    rx: "4",
                                                    fill: "#0B1120",
                                                    stroke: "{arc.stroke_color}",
                                                    "stroke-width": "1.3",
                                                }
                                                text {
                                                    x: "{arc.badge_x}",
                                                    y: "{arc.badge_y + 3}",
                                                    "text-anchor": "middle",
                                                    fill: "#F8FAFC",
                                                    "font-size": "8.5",
                                                    "font-weight": "800",
                                                    "{arc.badge_text}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            for spawn in &token_spawns {
                                if !spawn.badge_text.is_empty() {
                                    {render_token_spawn_badge_svg(spawn)}
                                }
                            }
                            for pulse in &pulses {
                                if !pulse.badge_text.is_empty() {
                                    {render_in_slot_badge_svg(pulse)}
                                }
                            }
                        }
                    }

                    // Animated LP, Burn/Heal/Pay, Reflect & Combat-to-LP Overlay Layer
                    // First pass renders all trajectory geometry, halos, and kinetic projectiles;
                    // second pass renders all floating badge pills on top so no sibling arrow or
                    // dark backdrop halo can ever occlude a badge label.
                    if !lp_trajectories.is_empty() {
                        g { id: "board-lp-overlay-layer",
                            for traj in &lp_trajectories {
                                {render_lp_trajectory_svg(traj)}
                            }
                            g { id: "board-lp-badge-layer",
                                for traj in &lp_trajectories {
                                    if !traj.badge_text.is_empty() {
                                        {render_lp_trajectory_badge_svg(traj)}
                                    }
                                }
                            }
                        }
                    }

                    // Ambient Aura Floating Badges & Center-Stage Unrespondable Padlock Wave
                    // Rendered after `#board-lp-overlay-layer` so LP trajectory beams and kinetic
                    // projectiles pass underneath floating aura pill badges.
                    if aura_overlays.has_any() {
                        {render_aura_foreground_svg(&aura_overlays)}
                    }

                    // Center-Stage Tabletop Overlay Widget (Coin Toss, Dice Roll, Declare, Win Condition)
                    if let Some(cs) = center_stage {
                        {render_center_stage_svg(&cs)}
                    }

                    // Render Chain Link header & footer labels above arc strokes/halos so text stays crisp
                    if chain_link_active {
                        g {
                            id: "chain-link-node-labels",
                            class: "chain-link-node-labels",
                            rect {
                                x: "{CHAIN_LINK_NODE_X + 1}",
                                y: "{CHAIN_LINK_NODE_Y + 1}",
                                width: "{CHAIN_LINK_NODE_W - 2}",
                                height: "14",
                                rx: "6",
                                fill: "rgba(12, 19, 39, 0.92)",
                                stroke: "none",
                            }
                            rect {
                                x: "{CHAIN_LINK_NODE_X + 1}",
                                y: "{CHAIN_LINK_NODE_Y + 1}",
                                width: "{CHAIN_LINK_NODE_W - 2}",
                                height: "14",
                                rx: "6",
                                fill: "rgba(167, 139, 250, 0.18)",
                                stroke: "none",
                            }
                            text {
                                x: "{CHAIN_LINK_NODE_CX}",
                                y: "{CHAIN_LINK_NODE_Y + 11}",
                                "text-anchor": "middle",
                                fill: "#DDD6FE",
                                "font-size": "7.2",
                                "font-weight": "800",
                                "letter-spacing": "0.08em",
                                "CHAIN LINK"
                            }
                            rect {
                                x: "{CHAIN_LINK_NODE_X + 2}",
                                y: "{CHAIN_LINK_NODE_Y + CHAIN_LINK_NODE_H - 23}",
                                width: "{CHAIN_LINK_NODE_W - 4}",
                                height: "21",
                                rx: "5",
                                fill: "rgba(12, 19, 39, 0.92)",
                                stroke: "none",
                            }
                            text {
                                x: "{CHAIN_LINK_NODE_CX}",
                                y: "{CHAIN_LINK_NODE_Y + CHAIN_LINK_NODE_H - 14}",
                                "text-anchor": "middle",
                                fill: "#7DD3FC",
                                "font-size": "6.8",
                                "font-weight": "800",
                                "letter-spacing": "0.06em",
                                "ANY ZONE"
                            }
                            text {
                                x: "{CHAIN_LINK_NODE_CX}",
                                y: "{CHAIN_LINK_NODE_Y + CHAIN_LINK_NODE_H - 4}",
                                "text-anchor": "middle",
                                fill: "#94A3B8",
                                "font-size": "5.7",
                                "font-weight": "600",
                                "Field · Hand · GY · Banish"
                            }
                        }
                    }
                }
            }

            div { class: "visual-steps-list", id: "visual-steps-list",
                if visual_steps.is_empty() {
                    if !aura_state.summary_items.is_empty() {
                        for (a_idx , item) in aura_state.summary_items.iter().enumerate() {
                            div {
                                key: "aura-card-{a_idx}",
                                class: "visual-step-card visual-step-aura active",
                                "data-aura-idx": "{a_idx}",
                                div { class: "step-card-main",
                                    div { class: "step-card-top",
                                        span { class: "{item.badge_class}", "{item.badge_label}" }
                                        strong { "{item.title}" }
                                        span { class: "step-conj-pill", "Active Board State" }
                                    }
                                    div { class: "step-subject", "{item.detail}" }
                                }
                                code { class: "step-zone-code", "{item.zone_tag}" }
                            }
                        }
                    } else {
                        div { class: "visual-step-card visual-step-empty",
                            span { "Continuous / Passive Effect (No Zone Transition)" }
                        }
                    }
                } else {
                    for &idx in &visible_step_indices {
                        {
                            let step = &visual_steps[idx];
                            let is_active = active_indices.contains(&idx);
                            let card_cls = if is_active {
                                "visual-step-card active"
                            } else {
                                "visual-step-card"
                            };
                            let is_cost = matches!(step.timing, StepTiming::Cost | StepTiming::Target);
                            let badge_cls = if is_cost {
                                "step-badge-cost"
                            } else {
                                "step-badge-effect"
                            };
                            let badge_txt = match step.timing {
                                StepTiming::Condition => "Condition",
                                StepTiming::Cost => "Cost",
                                StepTiming::Target => "Target",
                                StepTiming::Resolution => "Effect",
                            };
                            let is_cl_step = all_chain_link_flags.get(idx).copied().unwrap_or(false);
                            let row_eff_start = if effect_step_starts.is_empty() {
                                0
                            } else {
                                effect_start_for(&effect_step_starts, idx)
                            };
                            let (step_heading, zone_str) = format_step_list_heading_and_zone(
                                idx,
                                step,
                                is_cl_step,
                                idx < pendulum_step_count,
                                card_type,
                                &visual_steps[row_eff_start..idx],
                            );
                            let conj_label = match step.conjunction {
                                Some(ConjunctionKind::AndIfYouDo) => "and if you do (same time)",
                                Some(ConjunctionKind::Then) => "then (next step)",
                                Some(ConjunctionKind::Also) => "also (same time)",
                                Some(ConjunctionKind::AlsoAfterThat) => "also, after that (next step)",
                                Some(ConjunctionKind::And) => "and (same time)",
                                None => "",
                            };
                            let all_steps = visual_steps.clone();
                            rsx! {
                                div {
                                    key: "step-card-{idx}",
                                    class: "{card_cls}",
                                    "data-step-idx": "{idx}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        let r = resolve_highlighted_step_range(&all_steps, idx, 1);
                                        active_step_idx.set(Some(r.0));
                                        active_step_range.set(r);
                                    },
                                    div { class: "step-card-main",
                                        div { class: "step-card-top",
                                            span { class: "{badge_cls}", "{badge_txt}" }
                                            strong { "{step_heading}" }
                                            if !conj_label.is_empty() {
                                                span { class: "step-conj-pill", "{conj_label}" }
                                            }
                                        }
                                        div { class: "step-subject",
                                            if let Some(idx_sig) = card_index {
                                                AnnotatedTextSliceView {
                                                    text: step.subject_label.clone(),
                                                    card_index: idx_sig,
                                                    active_query,
                                                    card_id,
                                                    card_name: card_name.clone(),
                                                    step_zone_scope: deck_zone_scope_for_visual_step(step),
                                                    step_is_cost_to_hand: ygo_psct_core::visualizer::is_visual_step_cost_to_hand(step),
                                                    step_query: step.query.clone(),
                                                }
                                            } else {
                                                "{step.subject_label}"
                                            }
                                        }
                                    }
                                    code { class: "step-zone-code", "{zone_str}" }
                                }
                            }
                        }
                    }
                }
            }

            {children}
        }
    }
}

/// Renders a mechanic-typed card-movement transition (`<animateMotion>` flying card silhouette,
/// board-wipe wave, face-down mid-flight flip, origin & destination VFX, temporary-banish
/// boomerang, Equip energy tether, and converging Extra Deck / Ritual material trails).
fn render_transition_vfx_svg(arc: &ArcTransition) -> Element {
    let dash_array = match arc.kind {
        TransitionVisualKind::XyzAttach => "5 3",
        TransitionVisualKind::Equip => "7 3",
        TransitionVisualKind::MoveColumn => "4 3",
        _ => "6 4",
    };
    let kind_slug = arc.kind.id_slug();
    rsx! {
        g {
            key: "{arc.key}",
            class: "duel-transition-vfx duel-transition-{kind_slug}",
            "data-transition-kind": "{kind_slug}",
            "data-face-down": if arc.is_face_down { "true" } else { "false" },
            "data-board-wipe": if arc.is_board_wipe { "true" } else { "false" },

            // Origin mechanic VFX (shatter burst, tribute beam, search scan, column highlight, bounce ring)
            {render_transition_origin_vfx_svg(arc)}

            // Converging material trails, Equip tether, and Temporary Banish boomerang return loop
            {render_transition_extras_svg(arc)}

            // Primary trajectory path (or multi-slot synchronized board-wipe fan paths)
            if arc.is_board_wipe && arc.wipe_paths.len() > 1 {
                for (w_idx , wp) in arc.wipe_paths.iter().enumerate() {
                    g { key: "{arc.key}-wipe-{w_idx}",
                        path {
                            d: "{wp}",
                            fill: "none",
                            stroke: "rgba(7, 11, 20, 0.72)",
                            "stroke-width": "4.5",
                            "stroke-linecap": "round",
                        }
                        path {
                            d: "{wp}",
                            fill: "none",
                            stroke: "{arc.stroke_color}",
                            "stroke-width": "2.2",
                            "stroke-opacity": "0.86",
                            "stroke-dasharray": "5 4",
                            "marker-end": "{arc.marker_url}",
                        }
                    }
                }
            } else {
                // Dark backdrop halo path so trajectory arcs remain high-contrast over slot borders
                path {
                    d: "{arc.d_path}",
                    fill: "none",
                    stroke: "rgba(7, 11, 20, 0.85)",
                    "stroke-width": "6",
                    "stroke-linecap": "round",
                }
                path {
                    id: "{arc.key}",
                    d: "{arc.d_path}",
                    fill: "none",
                    stroke: "{arc.stroke_color}",
                    "stroke-width": "3.2",
                    "stroke-dasharray": "{dash_array}",
                    "marker-end": "{arc.marker_url}",
                }
            }
        }
    }
}

/// Renders the animated `<animateMotion>` flying card silhouette(s) for `arc` — supporting
/// typed frame colors, mid-flight face-down flip, banish inward warp, and 5-slot board-wipe waves.
fn render_flying_card_token_svg(arc: &ArcTransition) -> Element {
    let (card_fill, card_stroke) = if arc.is_face_down {
        ("#1E293B", "#94A3B8")
    } else {
        arc.kind.card_frame_colors(arc.is_cost_or_target)
    };
    let is_banish_warp = matches!(
        arc.kind,
        TransitionVisualKind::Banish | TransitionVisualKind::BanishTemp
    );
    let dur = match arc.kind {
        TransitionVisualKind::Discard | TransitionVisualKind::Draw => "0.95s",
        TransitionVisualKind::MoveColumn => "1.05s",
        TransitionVisualKind::Banish | TransitionVisualKind::BanishTemp => "1.25s",
        _ => "1.15s",
    };

    if arc.is_board_wipe && arc.wipe_paths.len() > 1 {
        const WIPE_BEGINS: [&str; 5] = ["0s", "0.07s", "0.14s", "0.21s", "0.28s"];
        return rsx! {
            g { class: "duel-kinetic-layer duel-board-wipe-wave",
                for (w_idx , wp) in arc.wipe_paths.iter().enumerate() {
                    {
                        let begin = WIPE_BEGINS[w_idx % WIPE_BEGINS.len()];
                        rsx! {
                            g { key: "{arc.key}-wipe-card-{w_idx}",
                                g { class: if arc.is_face_down { "duel-anim-flight-flip" } else { "" },
                                    rect {
                                        x: "-6",
                                        y: "-9",
                                        width: "12",
                                        height: "18",
                                        rx: "2",
                                        fill: "{card_fill}",
                                        stroke: "{card_stroke}",
                                        "stroke-width": "1.15",
                                    }
                                    if arc.is_face_down {
                                        ellipse {
                                            cx: "0",
                                            cy: "0",
                                            rx: "3",
                                            ry: "5",
                                            fill: "none",
                                            stroke: "#64748B",
                                            "stroke-width": "0.9",
                                        }
                                    }
                                }
                                animateMotion {
                                    dur: "{dur}",
                                    begin: "{begin}",
                                    "repeatCount": "indefinite",
                                    path: "{wp}",
                                }
                            }
                        }
                    }
                }
            }
        };
    }

    rsx! {
        g { class: "duel-kinetic-layer",
            g {
                g { class: if arc.is_face_down { "duel-anim-flight-flip" } else { "" },
                    rect {
                        x: "-7",
                        y: "-10",
                        width: "14",
                        height: "20",
                        rx: "2.5",
                        fill: "{card_fill}",
                        stroke: "{card_stroke}",
                        "stroke-width": "1.25",
                    }
                    if arc.is_face_down {
                        // Obsidian card-back concentric oval emblem for Face-Down transit / Set
                        ellipse {
                            cx: "0",
                            cy: "0",
                            rx: "3.5",
                            ry: "5.8",
                            fill: "rgba(15, 23, 42, 0.9)",
                            stroke: "#64748B",
                            "stroke-width": "1",
                        }
                    } else {
                        // Subtle inner card art frame to distinguish face-up card silhouettes
                        rect {
                            x: "-4.5",
                            y: "-7",
                            width: "9",
                            height: "8.5",
                            rx: "1",
                            fill: "rgba(15, 23, 42, 0.35)",
                            stroke: "{card_stroke}",
                            "stroke-width": "0.65",
                            "stroke-opacity": "0.75",
                        }
                    }
                }
                if is_banish_warp {
                    animateTransform {
                        attribute_name: "transform",
                        r#type: "scale",
                        values: "1.05;0.95;0.35",
                        "keyTimes": "0;0.68;1",
                        dur: "{dur}",
                        "repeatCount": "indefinite",
                    }
                }
            }
            animateMotion {
                dur: "{dur}",
                "repeatCount": "indefinite",
                path: "{arc.d_path}",
            }
        }
    }
}

/// Renders origin-side mechanic VFX anchored at `(arc.src_x, arc.src_y)`.
fn render_transition_origin_vfx_svg(arc: &ArcTransition) -> Element {
    let sx = arc.src_x;
    let sy = arc.src_y;
    if arc.is_board_wipe && arc.wipe_paths.len() == 5 {
        return rsx! {
            g { class: "duel-board-wipe-origin",
                rect {
                    class: "duel-anim-shield-pulse",
                    x: "144",
                    y: "{sy - 32}",
                    width: "432",
                    height: "64",
                    rx: "6",
                    fill: "rgba(244, 63, 94, 0.09)",
                    stroke: "{arc.stroke_color}",
                    "stroke-width": "1.6",
                    "stroke-dasharray": "6 4",
                }
                for (b_idx , &px) in [PLAYER_5SLOT_X[0], PLAYER_5SLOT_X[2], PLAYER_5SLOT_X[4]].iter().enumerate() {
                    {
                        let bx = if arc.src_side == BoardSide::Player {
                            px
                        } else {
                            PLAYMAT_WIDTH - px
                        };
                        rsx! {
                            circle {
                                key: "{arc.key}-wipe-burst-{b_idx}",
                                class: "duel-anim-shatter-burst",
                                cx: "{bx}",
                                cy: "{sy}",
                                r: "13",
                                fill: "none",
                                stroke: "{arc.stroke_color}",
                                "stroke-width": "1.6",
                                "stroke-dasharray": "4 2",
                            }
                        }
                    }
                }
            }
        };
    }
    match arc.kind {
        TransitionVisualKind::Destroy => {
            let shard_pts = [
                (sx - 15, sy - 12, sx - 6, sy - 4),
                (sx + 15, sy - 11, sx + 6, sy - 4),
                (sx - 16, sy + 10, sx - 6, sy + 4),
                (sx + 16, sy + 11, sx + 6, sy + 4),
                (sx, sy - 18, sx, sy - 7),
                (sx, sy + 18, sx, sy + 7),
            ];
            rsx! {
                g { class: "duel-anim-shatter-burst",
                    circle {
                        cx: "{sx}",
                        cy: "{sy}",
                        r: "14",
                        fill: "rgba(244, 63, 94, 0.22)",
                        stroke: "#FB7185",
                        "stroke-width": "1.6",
                        "stroke-dasharray": "4 2",
                    }
                    for (idx , (x1 , y1 , x2 , y2)) in shard_pts.iter().enumerate() {
                        line {
                            key: "{arc.key}-shard-{idx}",
                            x1: "{x1}",
                            y1: "{y1}",
                            x2: "{x2}",
                            y2: "{y2}",
                            stroke: "#FDA4AF",
                            "stroke-width": "1.8",
                            "stroke-linecap": "round",
                        }
                    }
                }
            }
        }
        TransitionVisualKind::Tribute => {
            let (beam_y, chev_base_y, chev_tip_y, grad_url, anim_cls) =
                tribute_origin_beam_geometry(arc.src_side, sy);
            let chev_d = format!(
                "M {} {chev_base_y} L {sx} {chev_tip_y} L {} {chev_base_y}",
                sx - 10,
                sx + 10,
            );
            rsx! {
                g { class: "{anim_cls}",
                    rect {
                        x: "{sx - 14}",
                        y: "{beam_y}",
                        width: "28",
                        height: "38",
                        rx: "4",
                        fill: "{grad_url}",
                    }
                    path {
                        d: "{chev_d}",
                        fill: "none",
                        stroke: "#FEF08A",
                        "stroke-width": "2",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                    }
                }
            }
        }
        TransitionVisualKind::SearchAdd => {
            rsx! {
                g { class: "duel-anim-search-scan",
                    rect {
                        x: "{sx - 20}",
                        y: "{sy - 26}",
                        width: "40",
                        height: "52",
                        rx: "3",
                        fill: "url(#look-scan-grad)",
                        stroke: "#22D3EE",
                        "stroke-width": "1.3",
                        "stroke-dasharray": "4 3",
                    }
                }
            }
        }
        TransitionVisualKind::ReturnBounce => {
            rsx! {
                circle {
                    cx: "{sx}",
                    cy: "{sy}",
                    r: "14",
                    fill: "none",
                    stroke: "#2DD4BF",
                    "stroke-width": "1.5",
                    "stroke-dasharray": "3 2",
                    opacity: "0.82",
                }
            }
        }
        TransitionVisualKind::MoveColumn => {
            if let Some(((ox, oy), (dx, dy))) = arc.column_shift_pair {
                rsx! {
                    g { class: "duel-anim-column-hop",
                        rect {
                            x: "{ox - 24}",
                            y: "{oy - 30}",
                            width: "48",
                            height: "60",
                            rx: "4",
                            fill: "rgba(56, 189, 248, 0.08)",
                            stroke: "#38BDF8",
                            "stroke-width": "1.5",
                            "stroke-dasharray": "4 3",
                        }
                        rect {
                            x: "{dx - 24}",
                            y: "{dy - 30}",
                            width: "48",
                            height: "60",
                            rx: "4",
                            fill: "rgba(56, 189, 248, 0.18)",
                            stroke: "#7DD3FC",
                            "stroke-width": "2",
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        _ => rsx! {},
    }
}

/// Renders extra kinetic paths attached to `arc`: Temporary Banish boomerang return arc,
/// Equip pulsing energy tether beam, and Extra Deck / Ritual converging material trails.
fn render_transition_extras_svg(arc: &ArcTransition) -> Element {
    rsx! {
        // Temporary Banish pulsing dotted boomerang return trail
        if let Some(ref b_path) = arc.boomerang_path {
            g { class: "duel-banish-boomerang",
                path {
                    d: "{b_path}",
                    fill: "none",
                    stroke: "rgba(7, 11, 20, 0.78)",
                    "stroke-width": "4.5",
                }
                path {
                    class: "duel-anim-boomerang-dash",
                    d: "{b_path}",
                    fill: "none",
                    stroke: "#22D3EE",
                    "stroke-width": "2.2",
                    "stroke-dasharray": "4 4",
                    "marker-end": "url(#arrow-effect)",
                }
                g { class: "duel-kinetic-layer",
                    rect {
                        x: "-5",
                        y: "-7",
                        width: "10",
                        height: "14",
                        rx: "2",
                        fill: "rgba(34, 211, 238, 0.35)",
                        stroke: "#67E8F9",
                        "stroke-width": "1.1",
                        "stroke-dasharray": "2 1",
                        animateMotion {
                            dur: "1.65s",
                            begin: "0.45s",
                            "repeatCount": "indefinite",
                            path: "{b_path}",
                        }
                    }
                }
            }
        }

        // Equip pulsing energy tether connecting the Spell/Trap Equip slot to the equipped MonsterZone slot
        if let Some((mx, my)) = arc.equip_tether {
            {
                let tether_d = format!(
                    "M {} {} Q {} {} {mx} {my}",
                    arc.dst_x,
                    arc.dst_y,
                    (arc.dst_x + mx) / 2 + 28,
                    (arc.dst_y + my) / 2
                );
                rsx! {
                    g { class: "duel-equip-tether-group",
                        path {
                            d: "{tether_d}",
                            fill: "none",
                            stroke: "rgba(7, 11, 20, 0.8)",
                            "stroke-width": "5",
                        }
                        path {
                            class: "duel-anim-equip-tether",
                            d: "{tether_d}",
                            fill: "none",
                            stroke: "#34D399",
                            "stroke-width": "2.4",
                            "stroke-dasharray": "6 4",
                            "marker-end": "url(#arrow-equip)",
                        }
                        circle {
                            cx: "{mx}",
                            cy: "{my}",
                            r: "16",
                            fill: "rgba(52, 211, 153, 0.14)",
                            stroke: "#6EE7B7",
                            "stroke-width": "1.6",
                            "stroke-dasharray": "4 2",
                        }
                        circle {
                            r: "3.5",
                            fill: "#A7F3D0",
                            animateMotion {
                                dur: "0.95s",
                                "repeatCount": "indefinite",
                                path: "{tether_d}",
                            }
                        }
                    }
                }
            }
        }

        // Converging Extra Deck / Ritual Material Trails feeding into the summon arrival sigil
        for (m_idx , trail) in arc.material_trails.iter().enumerate() {
            g { key: "{arc.key}-mat-{m_idx}", class: "duel-material-trail",
                path {
                    d: "{trail.d_path}",
                    fill: "none",
                    stroke: "rgba(7, 11, 20, 0.72)",
                    "stroke-width": "4.2",
                }
                path {
                    d: "{trail.d_path}",
                    fill: "none",
                    stroke: "{trail.stroke_color}",
                    "stroke-width": "2",
                    "stroke-opacity": "0.85",
                    "stroke-dasharray": if trail.is_banish { "3 3" } else if trail.is_shuffle { "5 2 2 2" } else { "4 3" },
                }
                circle {
                    r: "4",
                    fill: "{trail.stroke_color}",
                    stroke: "#FFFFFF",
                    "stroke-width": "0.9",
                    animateMotion {
                        dur: "1.05s",
                        begin: if m_idx.is_multiple_of(2) { "0s" } else { "0.25s" },
                        "repeatCount": "indefinite",
                        path: "{trail.d_path}",
                    }
                }
            }
        }
    }
}

/// Renders a single deduplicated destination-side mechanic VFX item anchored at `(item.x, item.y)`:
/// Banish spinning violet rift, Face-Down card-back landing silhouette, Deck Top/Bottom/Riffle,
/// Field portal, Pendulum Scale flare, Face-Up Extra Deck gleam, and Extra Deck / Ritual summon sigils.
fn render_dest_vfx_item_svg(item: &DestVfxItem) -> Element {
    let dx = item.x;
    let dy = item.y;
    let dir_y: i32 = if item.dst_side == BoardSide::Player {
        -1
    } else {
        1
    };
    match item.kind {
        DestVfxKind::BanishRift => rsx! {
            g { key: "{item.key}", class: "duel-banish-rift",
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "20",
                    fill: "url(#banish-rift-grad)",
                }
                g { class: "duel-anim-rift-spin",
                    circle {
                        cx: "{dx}",
                        cy: "{dy}",
                        r: "16",
                        fill: "none",
                        stroke: "#A855F7",
                        "stroke-width": "1.8",
                        "stroke-dasharray": "6 4",
                    }
                    circle {
                        cx: "{dx}",
                        cy: "{dy}",
                        r: "10",
                        fill: "none",
                        stroke: "#E9D5FF",
                        "stroke-width": "1.2",
                        "stroke-dasharray": "4 3",
                    }
                }
            }
        },
        DestVfxKind::FaceDownLanding => rsx! {
            g { key: "{item.key}", class: "duel-facedown-landing",
                rect {
                    x: "{dx - 11}",
                    y: "{dy - 15}",
                    width: "22",
                    height: "30",
                    rx: "3",
                    fill: "rgba(15, 23, 42, 0.92)",
                    stroke: "#94A3B8",
                    "stroke-width": "1.4",
                    "stroke-dasharray": "3 2",
                }
                ellipse {
                    cx: "{dx}",
                    cy: "{dy}",
                    rx: "5",
                    ry: "8",
                    fill: "none",
                    stroke: "#64748B",
                    "stroke-width": "1.1",
                }
            }
        },
        DestVfxKind::DeckRiffle => rsx! {
            g { key: "{item.key}", class: "duel-anim-deck-riffle",
                for layer in 0..3i32 {
                    rect {
                        key: "{item.key}-riffle-{layer}",
                        x: "{dx - 16 + layer * 3}",
                        y: "{dy - 14 - layer * 3}",
                        width: "28",
                        height: "28",
                        rx: "3",
                        fill: "none",
                        stroke: "#A5B4FC",
                        "stroke-width": "1.3",
                        "stroke-opacity": "0.8",
                    }
                }
            }
        },
        DestVfxKind::DeckStackLip => rsx! {
            line {
                key: "{item.key}",
                x1: "{dx - 18}",
                y1: "{dy}",
                x2: "{dx + 18}",
                y2: "{dy}",
                stroke: "#A5B4FC",
                "stroke-width": "3",
                "stroke-linecap": "round",
            }
        },
        DestVfxKind::PlaceFieldZone => {
            let field_pts = format!(
                "{dx},{} {},{dy} {dx},{} {},{dy}",
                dy - 18,
                dx + 18,
                dy + 18,
                dx - 18
            );
            rsx! {
                polygon {
                    key: "{item.key}",
                    class: "duel-anim-shield-pulse",
                    points: "{field_pts}",
                    fill: "rgba(52, 211, 153, 0.2)",
                    stroke: "#34D399",
                    "stroke-width": "1.8",
                }
            }
        }
        DestVfxKind::PlacePendulum => {
            let (blue_x, _) = pendulum_scale_slot_centers(item.dst_side);
            let is_blue = (dx - blue_x).abs() <= 4;
            let scale_color = if is_blue { "#38BDF8" } else { "#F43F5E" };
            let scale_pts = format!(
                "{dx},{} {},{dy} {dx},{} {},{dy}",
                dy - 14,
                dx + 14,
                dy + 14,
                dx - 14
            );
            rsx! {
                g { key: "{item.key}", class: "duel-anim-surge-pop",
                    polygon {
                        points: "{scale_pts}",
                        fill: "rgba(15, 23, 42, 0.55)",
                        stroke: "{scale_color}",
                        "stroke-width": "2.2",
                    }
                }
            }
        }
        DestVfxKind::AddExtraFaceUp => rsx! {
            rect {
                key: "{item.key}",
                class: "duel-anim-shield-pulse",
                x: "{dx - 16}",
                y: "{dy - 22}",
                width: "32",
                height: "44",
                rx: "3",
                fill: "rgba(45, 212, 191, 0.16)",
                stroke: "#2DD4BF",
                "stroke-width": "1.8",
            }
        },
        DestVfxKind::SummonSigil(SummonMechanic::Fusion) => rsx! {
            g { key: "{item.key}", class: "duel-summon-sigil duel-anim-summon-vortex",
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "22",
                    fill: "rgba(147, 51, 234, 0.18)",
                    stroke: "#C084FC",
                    "stroke-width": "2",
                    "stroke-dasharray": "9 5",
                }
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "12",
                    fill: "none",
                    stroke: "#F0ABFC",
                    "stroke-width": "1.5",
                    "stroke-dasharray": "5 3",
                }
            }
        },
        DestVfxKind::SummonSigil(SummonMechanic::Ritual) => {
            let tri_pts = format!(
                "{dx},{} {},{} {},{}",
                dy - 17,
                dx + 15,
                dy + 10,
                dx - 15,
                dy + 10
            );
            rsx! {
                g { key: "{item.key}", class: "duel-summon-sigil duel-anim-ritual-flame",
                    circle {
                        cx: "{dx}",
                        cy: "{dy}",
                        r: "21",
                        fill: "rgba(37, 99, 235, 0.18)",
                        stroke: "#60A5FA",
                        "stroke-width": "1.8",
                    }
                    polygon {
                        points: "{tri_pts}",
                        fill: "none",
                        stroke: "#93C5FD",
                        "stroke-width": "1.4",
                    }
                }
            }
        }
        DestVfxKind::SummonSigil(SummonMechanic::Synchro) => rsx! {
            g { key: "{item.key}", class: "duel-summon-sigil duel-anim-synchro-rings",
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "23",
                    fill: "rgba(226, 232, 240, 0.12)",
                    stroke: "#F8FAFC",
                    "stroke-width": "1.9",
                }
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "15",
                    fill: "none",
                    stroke: "#34D399",
                    "stroke-width": "1.5",
                    "stroke-dasharray": "6 3",
                }
            }
        },
        DestVfxKind::SummonSigil(SummonMechanic::Xyz) => rsx! {
            g { key: "{item.key}", class: "duel-summon-sigil duel-anim-summon-vortex",
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "22",
                    fill: "rgba(24, 24, 27, 0.45)",
                    stroke: "#FACC15",
                    "stroke-width": "2.1",
                    "stroke-dasharray": "10 4",
                }
                circle {
                    cx: "{dx}",
                    cy: "{dy}",
                    r: "11",
                    fill: "none",
                    stroke: "#A855F7",
                    "stroke-width": "1.6",
                }
            }
        },
        DestVfxKind::SummonSigil(SummonMechanic::Link) => {
            // Hexagonal circuit burst + glowing Link Arrows pointing toward linked MMZ slots
            // (down-left, down, down-right for Player; 180° mirrored up-left, up, up-right for Opponent)
            let arrow_dir: i32 = if item.dst_side == BoardSide::Player {
                1
            } else {
                -1
            };
            let tip_y = dy + arrow_dir * 42;
            let base_y = dy + arrow_dir * 32;
            let diag_y = dy + arrow_dir * 38;
            let diag_base_y = dy + arrow_dir * 29;
            let hex_pts = format!(
                "{dx},{} {},{} {},{} {dx},{} {},{} {},{}",
                dy - 22,
                dx + 19,
                dy - 11,
                dx + 19,
                dy + 11,
                dy + 22,
                dx - 19,
                dy + 11,
                dx - 19,
                dy - 11
            );
            let center_arrow_pts = format!("{dx},{tip_y} {},{base_y} {},{base_y}", dx - 6, dx + 6);
            let left_arrow_pts = format!(
                "{},{diag_y} {},{diag_base_y} {},{}",
                dx - 34,
                dx - 23,
                dx - 29,
                dy + arrow_dir * 25
            );
            let right_arrow_pts = format!(
                "{},{diag_y} {},{diag_base_y} {},{}",
                dx + 34,
                dx + 23,
                dx + 29,
                dy + arrow_dir * 25
            );
            rsx! {
                g { key: "{item.key}", class: "duel-summon-sigil duel-anim-link-circuit",
                    polygon {
                        points: "{hex_pts}",
                        fill: "rgba(2, 132, 199, 0.2)",
                        stroke: "#38BDF8",
                        "stroke-width": "1.9",
                    }
                    // Center Link Arrow (straight toward linked MMZ below/above EMZ)
                    polygon {
                        points: "{center_arrow_pts}",
                        fill: "#38BDF8",
                        stroke: "#E0F2FE",
                        "stroke-width": "0.9",
                    }
                    // Diagonal Left Link Arrow
                    polygon {
                        points: "{left_arrow_pts}",
                        fill: "#38BDF8",
                        stroke: "#E0F2FE",
                        "stroke-width": "0.9",
                    }
                    // Diagonal Right Link Arrow
                    polygon {
                        points: "{right_arrow_pts}",
                        fill: "#38BDF8",
                        stroke: "#E0F2FE",
                        "stroke-width": "0.9",
                    }
                }
            }
        }
        DestVfxKind::SummonSigil(SummonMechanic::Pendulum) => rsx! {
            g { key: "{item.key}", class: "duel-summon-sigil duel-anim-shield-pulse",
                line {
                    x1: "{dx - 10}",
                    y1: "{dy + dir_y * 24}",
                    x2: "{dx - 10}",
                    y2: "{dy - dir_y * 24}",
                    stroke: "#2DD4BF",
                    "stroke-width": "2.4",
                }
                line {
                    x1: "{dx + 10}",
                    y1: "{dy + dir_y * 24}",
                    x2: "{dx + 10}",
                    y2: "{dy - dir_y * 24}",
                    stroke: "#FBBF24",
                    "stroke-width": "2.4",
                }
            }
        },
        DestVfxKind::SummonSigil(_) => rsx! {},
    }
}

/// Renders holographic Token card silhouettes materializing directly inside target MonsterZone slots.
fn render_token_spawn_svg(spawn: &TokenSpawnOverlay) -> Element {
    rsx! {
        g {
            key: "{spawn.key}",
            class: "duel-token-spawn-group",
            "data-token-side": "{spawn.side.id_prefix()}",
            for (s_idx , &(tx , ty)) in spawn.slots.iter().enumerate() {
                {
                    let gem_pts = format!(
                        "{tx},{} {},{} {tx},{} {},{}",
                        ty - 16,
                        tx + 7,
                        ty - 9,
                        ty - 2,
                        tx - 7,
                        ty - 9
                    );
                    rsx! {
                        g {
                            key: "{spawn.key}-slot-{s_idx}",
                            class: "duel-anim-token-materialize",
                            rect {
                                x: "{tx - 21}",
                                y: "{ty - 28}",
                                width: "42",
                                height: "56",
                                rx: "4",
                                fill: "url(#token-holo-grad)",
                                stroke: "#67E8F9",
                                "stroke-width": "1.7",
                                "stroke-dasharray": "4 2",
                            }
                            rect {
                                x: "{tx - 15}",
                                y: "{ty - 21}",
                                width: "30",
                                height: "24",
                                rx: "2",
                                fill: "rgba(15, 23, 42, 0.55)",
                                stroke: "#A5F3FC",
                                "stroke-width": "1",
                            }
                            polygon {
                                points: "{gem_pts}",
                                fill: "rgba(56, 189, 248, 0.5)",
                                stroke: "#E0F2FE",
                                "stroke-width": "1",
                            }
                            text {
                                x: "{tx}",
                                y: "{ty + 17}",
                                "text-anchor": "middle",
                                fill: "#E0F2FE",
                                "font-size": "6.8",
                                "font-weight": "800",
                                "letter-spacing": "0.06em",
                                "TOKEN"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Renders the floating badge pill for a Token materialization inside `#board-transition-badge-layer`.
fn render_token_spawn_badge_svg(spawn: &TokenSpawnOverlay) -> Element {
    let bw = spawn.badge_w;
    rsx! {
        g { key: "{spawn.key}-badge",
            rect {
                x: "{spawn.badge_x - bw / 2}",
                y: "{spawn.badge_y - 9}",
                width: "{bw}",
                height: "18",
                rx: "4",
                fill: "#0B1120",
                stroke: "#67E8F9",
                "stroke-width": "1.3",
            }
            text {
                x: "{spawn.badge_x}",
                y: "{spawn.badge_y + 3}",
                "text-anchor": "middle",
                fill: "#E0F2FE",
                "font-size": "8.2",
                "font-weight": "800",
                "{spawn.badge_text}"
            }
        }
    }
}

/// Renders peeking obsidian/violet Xyz Overlay card edges tucked visibly beneath an active
/// MonsterZone or EMZ slot (180° point-symmetric between Player and Opponent).
fn render_xyz_overlay_stack_svg(stack: &XyzStackVisual, idx: usize) -> Element {
    let dir_y: i32 = if stack.side == BoardSide::Player {
        1
    } else {
        -1
    };
    let side_slug = stack.side.id_prefix();
    let is_active_xyz_op = stack.is_attaching || stack.is_detaching || stack.on_emz;
    let ring_color = if stack.is_attaching {
        "#C084FC"
    } else if stack.is_detaching {
        "#F59E0B"
    } else {
        "#A855F7"
    };
    let pip_y = stack.cy + dir_y * 24;
    rsx! {
        g {
            key: "xyz-overlay-stack-{idx}-{side_slug}",
            class: "duel-xyz-overlay-stack duel-anim-xyz-stack",
            "data-xyz-side": "{side_slug}",
            // Bottom overlay unit peeking farthest beneath the Xyz Monster
            rect {
                x: "{stack.cx - 22}",
                y: "{stack.cy - 26 + dir_y * 10}",
                width: "44",
                height: "52",
                rx: "3.5",
                fill: "#090714",
                stroke: "#7C3AED",
                "stroke-width": "1.3",
            }
            // Middle overlay unit
            rect {
                x: "{stack.cx - 22}",
                y: "{stack.cy - 26 + dir_y * 5}",
                width: "44",
                height: "52",
                rx: "3.5",
                fill: "#110D24",
                stroke: "{ring_color}",
                "stroke-width": "1.4",
            }
            if is_active_xyz_op {
                // Top Xyz Monster frame silhouette + OVL micro-pip during Attach/Detach/Xyz Summon
                rect {
                    x: "{stack.cx - 22}",
                    y: "{stack.cy - 26}",
                    width: "44",
                    height: "52",
                    rx: "3.5",
                    fill: "rgba(18, 18, 24, 0.88)",
                    stroke: "#FACC15",
                    "stroke-width": "1.5",
                }
                rect {
                    x: "{stack.cx - 14}",
                    y: "{pip_y - 5}",
                    width: "28",
                    height: "10",
                    rx: "2.5",
                    fill: "#1E1038",
                    stroke: "{ring_color}",
                    "stroke-width": "0.9",
                }
                text {
                    x: "{stack.cx}",
                    y: "{pip_y + 3}",
                    "text-anchor": "middle",
                    fill: "#E9D5FF",
                    "font-size": "6.5",
                    "font-weight": "800",
                    "letter-spacing": "0.06em",
                    "OVL"
                }
            }
        }
    }
}

/// Renders a crisp sub-zone micro-pill (`▲ TOP`, `▼ BTM`, `▲ FU`, `▼ FD`) anchored inside a zone body.
fn render_sub_zone_indicator_svg(ind: &SubZoneIndicator) -> Element {
    rsx! {
        g {
            key: "{ind.key}",
            class: "duel-subzone-indicator",
            "data-subzone-label": "{ind.label}",
            rect {
                x: "{ind.x - 22}",
                y: "{ind.y - 7}",
                width: "44",
                height: "14",
                rx: "3",
                fill: "#0B1120",
                stroke: "{ind.color}",
                "stroke-width": "1.1",
            }
            text {
                x: "{ind.x}",
                y: "{ind.y + 3}",
                "text-anchor": "middle",
                fill: "{ind.color}",
                "font-size": "7",
                "font-weight": "800",
                "{ind.label}"
            }
        }
    }
}

/// Renders the floating badge pill & optional leader line for an in-slot micro-visual
/// inside `#board-transition-badge-layer` (above all halos, beams, and slot animations).
fn render_in_slot_badge_svg(pulse: &PulseIndicator) -> Element {
    let bw = pulse.badge_w;
    let anchor_x = if pulse.scale_pair_cx.is_some() {
        PLAYMAT_CENTER_X
    } else {
        pulse.cx
    };
    let leader_dist_sq =
        (pulse.badge_x - anchor_x).pow(2) + (pulse.badge_y - pulse.leader_y).pow(2);
    rsx! {
        g { key: "{pulse.key}-badge",
            if leader_dist_sq > 324 {
                line {
                    x1: "{anchor_x}",
                    y1: "{pulse.leader_y}",
                    x2: "{pulse.badge_x}",
                    y2: "{pulse.badge_y}",
                    stroke: "{pulse.stroke_color}",
                    "stroke-width": "1.1",
                    "stroke-dasharray": "2 2",
                    "stroke-opacity": "0.75",
                }
            }
            rect {
                x: "{pulse.badge_x - bw / 2}",
                y: "{pulse.badge_y - 9}",
                width: "{bw}",
                height: "18",
                rx: "4",
                fill: "#0B1120",
                stroke: "{pulse.stroke_color}",
                "stroke-width": "1.3",
            }
            text {
                x: "{pulse.badge_x}",
                y: "{pulse.badge_y + 3}",
                "text-anchor": "middle",
                fill: "#F8FAFC",
                "font-size": "8.5",
                "font-weight": "800",
                "{pulse.badge_text}"
            }
        }
    }
}

/// Dispatches an in-place `PulseIndicator` to its mechanic-specific living SVG animation.
fn render_in_slot_effect_svg(pulse: &PulseIndicator) -> Element {
    let slug = pulse.kind.id_slug();
    let temp_attr = if pulse.is_temporary { "true" } else { "false" };
    let nontarget_attr = if pulse.is_non_targeting {
        "true"
    } else {
        "false"
    };
    let vfx_body = match pulse.kind {
        InSlotVisualKind::StatGain
        | InSlotVisualKind::StatLose
        | InSlotVisualKind::StatSetZero
        | InSlotVisualKind::StatDouble
        | InSlotVisualKind::StatHalve
        | InSlotVisualKind::StatSwitch
        | InSlotVisualKind::StatBecome => render_stat_vfx_svg(pulse),

        InSlotVisualKind::PosToDefense
        | InSlotVisualKind::PosToAttack
        | InSlotVisualKind::PosSwitch
        | InSlotVisualKind::PosFlipFaceDown
        | InSlotVisualKind::PosFlipFaceUp => render_position_vfx_svg(pulse),

        InSlotVisualKind::LevelIncrease
        | InSlotVisualKind::LevelDecrease
        | InSlotVisualKind::LevelModulate
        | InSlotVisualKind::PendulumScaleIncrease
        | InSlotVisualKind::PendulumScaleDecrease
        | InSlotVisualKind::PendulumScaleModulate => render_level_scale_vfx_svg(pulse),

        InSlotVisualKind::CounterPlace
        | InSlotVisualKind::CounterRemove
        | InSlotVisualKind::CounterDistribute => render_counter_vfx_svg(pulse),

        InSlotVisualKind::BattleMultiAttack
        | InSlotVisualKind::BattleRedirectOrLock
        | InSlotVisualKind::BattleDefAttack { .. }
        | InSlotVisualKind::BattleGeneric => render_battle_vfx_svg(pulse),

        InSlotVisualKind::CopyEffect
        | InSlotVisualKind::PropChangeAttrOrRace
        | InSlotVisualKind::PropBecomeName
        | InSlotVisualKind::PropTreatAsTuner
        | InSlotVisualKind::PropMaterialExtension
        | InSlotVisualKind::PropTrapMonsterShimmer => render_property_copy_vfx_svg(pulse),

        InSlotVisualKind::InfoLookScan
        | InSlotVisualKind::InfoRevealFan
        | InSlotVisualKind::InfoExcavateFan => render_info_vfx_svg(pulse),

        InSlotVisualKind::TargetCrosshair
        | InSlotVisualKind::NegateAttack
        | InSlotVisualKind::NegateSummon
        | InSlotVisualKind::NegateOnBoard
        | InSlotVisualKind::NegateGySeal
        | InSlotVisualKind::NegateColumnBeam
        | InSlotVisualKind::NegateChainLink => render_target_and_negate_vfx_svg(pulse),

        InSlotVisualKind::GenericPulse => {
            let pulse_r = if pulse.is_chain_link { "14" } else { "18" };
            let pulse_anim = if pulse.is_chain_link {
                "12;17;12"
            } else {
                "14;24;14"
            };
            rsx! {
                circle {
                    cx: "{pulse.cx}",
                    cy: "{pulse.cy}",
                    r: "{pulse_r}",
                    fill: "none",
                    stroke: "{pulse.stroke_color}",
                    "stroke-width": "2.4",
                    "stroke-dasharray": "5 3",
                    animate {
                        "attributeName": "r",
                        values: "{pulse_anim}",
                        dur: "1.2s",
                        "repeatCount": "indefinite",
                    }
                }
            }
        }
    };

    rsx! {
        g {
            key: "{pulse.key}",
            class: "duel-in-slot-vfx duel-vfx-{slug}",
            "data-vfx": "{slug}",
            "data-temporary": "{temp_attr}",
            "data-non-targeting": "{nontarget_attr}",
            // Softly pulsing dashed non-targeting selection outline (e.g., Forbidden Droplet),
            // visually distinct from `TargetCrosshair`'s contracting amber lock-on reticle.
            if pulse.is_non_targeting {
                rect {
                    class: "duel-nontarget-outline duel-anim-nontarget-pulse",
                    x: "{pulse.cx - 25}",
                    y: "{pulse.cy - 31}",
                    width: "50",
                    height: "62",
                    rx: "5",
                    fill: "rgba(56, 189, 248, 0.06)",
                    stroke: "#38BDF8",
                    "stroke-width": "1.6",
                    "stroke-dasharray": "4 3",
                }
            }
            {vfx_body}
        }
    }
}

/// 1. Animated ATK/DEF Stat Modifications (all 7 `SubActionDetail` variants + permanent vs temporary aura).
fn render_stat_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;
    let color = pulse.stroke_color;
    let aura_dash = if pulse.is_temporary { "4 3" } else { "none" };
    let aura_width = if pulse.is_temporary { "1.5" } else { "2.0" };
    let offsets = ["0s", "-0.38s", "-0.76s"];

    rsx! {
        g { transform: "translate({cx}, {cy})",
            // Permanent (solid locked glow) vs Temporary (dashed breathing aura + corner clock pip)
            rect {
                x: "-21",
                y: "-27",
                width: "42",
                height: "54",
                rx: "4",
                fill: "{color}",
                "fill-opacity": "0.10",
                stroke: "{color}",
                "stroke-width": "{aura_width}",
                "stroke-dasharray": "{aura_dash}",
                animate {
                    "attributeName": "stroke-opacity",
                    values: if pulse.is_temporary { "0.35;0.92;0.35" } else { "0.65;1;0.65" },
                    dur: "1.35s",
                    "repeatCount": "indefinite",
                }
            }
            if pulse.is_temporary {
                g { class: "duel-temp-duration-pip", transform: "translate(17, -23)",
                    circle {
                        r: "5.5",
                        fill: "#0B1120",
                        stroke: "{color}",
                        "stroke-width": "1.1",
                    }
                    line {
                        class: "duel-anim-clock-sweep",
                        x1: "0",
                        y1: "0",
                        x2: "0",
                        y2: "-3.4",
                        stroke: "#F8FAFC",
                        "stroke-width": "1.1",
                        "stroke-linecap": "round",
                    }
                }
            }

            match pulse.kind {
                InSlotVisualKind::StatGain => rsx! {
                    for (idx , delay) in offsets.iter().enumerate() {
                        path {
                            key: "gain-chev-{idx}",
                            d: "M -11 6 L 0 -3 L 11 6",
                            fill: "none",
                            stroke: "#34D399",
                            "stroke-width": "2.4",
                            "stroke-linecap": "round",
                            "stroke-linejoin": "round",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "0 13;0 -15",
                                dur: "1.15s",
                                begin: "{delay}",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;0",
                                dur: "1.15s",
                                begin: "{delay}",
                                "repeatCount": "indefinite",
                            }
                        }
                    }
                    rect {
                        x: "-15",
                        y: "13",
                        width: "30",
                        height: "11",
                        rx: "3",
                        fill: "#062318",
                        stroke: "#10B981",
                        "stroke-width": "1",
                    }
                    text {
                        x: "0",
                        y: "21",
                        "text-anchor": "middle",
                        fill: "#6EE7B7",
                        "font-size": "7.2",
                        "font-weight": "900",
                        "ATK ▲"
                    }
                },
                InSlotVisualKind::StatLose => rsx! {
                    for (idx , delay) in offsets.iter().enumerate() {
                        path {
                            key: "lose-chev-{idx}",
                            d: "M -11 -6 L 0 3 L 11 -6",
                            fill: "none",
                            stroke: "#FB7185",
                            "stroke-width": "2.4",
                            "stroke-linecap": "round",
                            "stroke-linejoin": "round",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "0 -13;0 15",
                                dur: "1.15s",
                                begin: "{delay}",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;0",
                                dur: "1.15s",
                                begin: "{delay}",
                                "repeatCount": "indefinite",
                            }
                        }
                    }
                    rect {
                        x: "-15",
                        y: "13",
                        width: "30",
                        height: "11",
                        rx: "3",
                        fill: "#2A0A14",
                        stroke: "#F43F5E",
                        "stroke-width": "1",
                    }
                    text {
                        x: "0",
                        y: "21",
                        "text-anchor": "middle",
                        fill: "#FDA4AF",
                        "font-size": "7.2",
                        "font-weight": "900",
                        "ATK ▼"
                    }
                },
                InSlotVisualKind::StatSetZero => rsx! {
                    // Radiating shatter fractures + drifting shards
                    path {
                        d: "M -16 -14 L -3 -2 L -14 11 M 15 -13 L 3 -1 L 15 12 M 0 -17 L 0 -5",
                        fill: "none",
                        stroke: "#FDA4AF",
                        "stroke-width": "1.6",
                        "stroke-linecap": "round",
                        animate {
                            "attributeName": "opacity",
                            values: "0.35;1;0.35",
                            dur: "1.2s",
                            "repeatCount": "indefinite",
                        }
                    }
                    polygon {
                        points: "-14,-11 -8,-14 -10,-6",
                        fill: "#F43F5E",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 0;-5 -5;0 0",
                            dur: "1.2s",
                            "repeatCount": "indefinite",
                        }
                    }
                    polygon {
                        points: "14,9 9,14 15,15",
                        fill: "#FB7185",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 0;5 5;0 0",
                            dur: "1.2s",
                            "repeatCount": "indefinite",
                        }
                    }
                    g { class: "duel-anim-surge-pop",
                        rect {
                            x: "-13",
                            y: "-9",
                            width: "26",
                            height: "18",
                            rx: "4",
                            fill: "#2A0A14",
                            stroke: "#F43F5E",
                            "stroke-width": "1.4",
                        }
                        text {
                            x: "0",
                            y: "4",
                            "text-anchor": "middle",
                            fill: "#FFE4E6",
                            "font-size": "11",
                            "font-weight": "900",
                            "=0"
                        }
                    }
                },
                InSlotVisualKind::StatDouble => rsx! {
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "9",
                        fill: "none",
                        stroke: "#FDE047",
                        "stroke-width": "2.0",
                        animate {
                            "attributeName": "r",
                            values: "8;23",
                            dur: "1.1s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.95;0",
                            dur: "1.1s",
                            "repeatCount": "indefinite",
                        }
                    }
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "9",
                        fill: "none",
                        stroke: "#F59E0B",
                        "stroke-width": "1.6",
                        animate {
                            "attributeName": "r",
                            values: "8;23",
                            dur: "1.1s",
                            begin: "-0.55s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.95;0",
                            dur: "1.1s",
                            begin: "-0.55s",
                            "repeatCount": "indefinite",
                        }
                    }
                    g { class: "duel-anim-surge-pop",
                        rect {
                            x: "-13",
                            y: "-9",
                            width: "26",
                            height: "18",
                            rx: "4",
                            fill: "#2B1904",
                            stroke: "#FBBF24",
                            "stroke-width": "1.5",
                        }
                        text {
                            x: "0",
                            y: "4",
                            "text-anchor": "middle",
                            fill: "#FEF08A",
                            "font-size": "11",
                            "font-weight": "900",
                            "×2"
                        }
                    }
                },
                InSlotVisualKind::StatHalve => rsx! {
                    // Splitting card halves + horizontal laser slice
                    rect {
                        x: "-12",
                        y: "-18",
                        width: "24",
                        height: "15",
                        rx: "2",
                        fill: "rgba(251, 146, 60, 0.22)",
                        stroke: "#FB923C",
                        "stroke-width": "1.1",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 0;0 -3;0 0",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    rect {
                        x: "-12",
                        y: "3",
                        width: "24",
                        height: "15",
                        rx: "2",
                        fill: "rgba(244, 63, 94, 0.22)",
                        stroke: "#F43F5E",
                        "stroke-width": "1.1",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 0;0 3;0 0",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    line {
                        x1: "-22",
                        y1: "0",
                        x2: "22",
                        y2: "0",
                        stroke: "#FEF08A",
                        "stroke-width": "2.4",
                        "stroke-linecap": "round",
                        animate {
                            "attributeName": "x2",
                            values: "-18;22;22",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.2;1;0.3",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    rect {
                        x: "-13",
                        y: "-8",
                        width: "26",
                        height: "16",
                        rx: "3.5",
                        fill: "#271206",
                        stroke: "#FB923C",
                        "stroke-width": "1.3",
                    }
                    text {
                        x: "0",
                        y: "3.5",
                        "text-anchor": "middle",
                        fill: "#FED7AA",
                        "font-size": "10",
                        "font-weight": "900",
                        "÷2"
                    }
                },
                InSlotVisualKind::StatSwitch => rsx! {
                    g {
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "rotate",
                            from: "0 0 0",
                            to: "360 0 0",
                            dur: "1.9s",
                            "repeatCount": "indefinite",
                        }
                        path {
                            d: "M -15 -4 A 16 16 0 0 1 13 -9",
                            fill: "none",
                            stroke: "#38BDF8",
                            "stroke-width": "2.3",
                            "stroke-linecap": "round",
                        }
                        polygon {
                            points: "15,-12 14,-4 8,-9",
                            fill: "#38BDF8",
                        }
                        path {
                            d: "M 15 4 A 16 16 0 0 1 -13 9",
                            fill: "none",
                            stroke: "#F59E0B",
                            "stroke-width": "2.3",
                            "stroke-linecap": "round",
                        }
                        polygon {
                            points: "-15,12 -14,4 -8,9",
                            fill: "#F59E0B",
                        }
                    }
                    rect {
                        x: "-17",
                        y: "-7",
                        width: "34",
                        height: "14",
                        rx: "3",
                        fill: "#0B1120",
                        stroke: "#38BDF8",
                        "stroke-width": "1.1",
                    }
                    text {
                        x: "0",
                        y: "2.8",
                        "text-anchor": "middle",
                        fill: "#E0F2FE",
                        "font-size": "6.8",
                        "font-weight": "900",
                        "ATK⇄DEF"
                    }
                },
                _ => rsx! {
                    // StatBecome morph shimmer
                    rect {
                        x: "-14",
                        y: "-19",
                        width: "28",
                        height: "38",
                        rx: "3",
                        fill: "url(#stat-shimmer-grad)",
                        stroke: "#A78BFA",
                        "stroke-width": "1.2",
                        animate {
                            "attributeName": "opacity",
                            values: "0.35;0.95;0.35",
                            dur: "1.3s",
                            "repeatCount": "indefinite",
                        }
                    }
                    rect {
                        x: "-16",
                        y: "-8",
                        width: "32",
                        height: "16",
                        rx: "3.5",
                        fill: "#170E2E",
                        stroke: "#A78BFA",
                        "stroke-width": "1.3",
                    }
                    text {
                        x: "0",
                        y: "3",
                        "text-anchor": "middle",
                        fill: "#EDE9FE",
                        "font-size": "8",
                        "font-weight": "900",
                        "=VAL"
                    }
                },
            }
        }
    }
}

/// 2. Animated Battle Position Rotation (live 90° `<animateTransform type="rotate">`) &
///    Card Flip (horizontal `scaleX` `1 -> 0 -> 1` revealing dark card back / radiant face-up front).
fn render_position_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;

    rsx! {
        g { transform: "translate({cx}, {cy})",
            match pulse.kind {
                InSlotVisualKind::PosToDefense => rsx! {
                    // Illuminated horizontal DEF reticle guide
                    rect {
                        x: "-24",
                        y: "-17",
                        width: "48",
                        height: "34",
                        rx: "3",
                        fill: "rgba(56, 189, 248, 0.14)",
                        stroke: "#38BDF8",
                        "stroke-width": "1.5",
                        "stroke-dasharray": "4 2",
                    }
                    // Curved 90° rotation guide arc
                    path {
                        d: "M 13 -20 A 23 23 0 0 1 22 6",
                        fill: "none",
                        stroke: "#7DD3FC",
                        "stroke-width": "1.6",
                        "stroke-linecap": "round",
                    }
                    polygon { points: "22,9 18,3 25,4", fill: "#7DD3FC" }
                    // Live rotating miniature card silhouette (0° -> 90° DEF)
                    g {
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "rotate",
                            values: "0;90;90;0",
                            "keyTimes": "0;0.42;0.82;1",
                            dur: "1.8s",
                            "repeatCount": "indefinite",
                        }
                        rect {
                            x: "-12",
                            y: "-17",
                            width: "24",
                            height: "34",
                            rx: "2.5",
                            fill: "#13294B",
                            stroke: "#38BDF8",
                            "stroke-width": "1.5",
                        }
                        rect {
                            x: "-9",
                            y: "-13",
                            width: "18",
                            height: "14",
                            rx: "1.5",
                            fill: "rgba(56, 189, 248, 0.35)",
                            stroke: "#7DD3FC",
                            "stroke-width": "0.8",
                        }
                        line {
                            x1: "-8",
                            y1: "6",
                            x2: "8",
                            y2: "6",
                            stroke: "#94A3B8",
                            "stroke-width": "1.2",
                        }
                        line {
                            x1: "-8",
                            y1: "10",
                            x2: "5",
                            y2: "10",
                            stroke: "#64748B",
                            "stroke-width": "1.0",
                        }
                    }
                },
                InSlotVisualKind::PosToAttack => rsx! {
                    // Illuminated vertical ATK reticle guide
                    rect {
                        x: "-17",
                        y: "-24",
                        width: "34",
                        height: "48",
                        rx: "3",
                        fill: "rgba(245, 158, 11, 0.14)",
                        stroke: "#F59E0B",
                        "stroke-width": "1.5",
                        "stroke-dasharray": "4 2",
                    }
                    // Curved 90° upright guide arc
                    path {
                        d: "M 22 6 A 23 23 0 0 0 13 -20",
                        fill: "none",
                        stroke: "#FCD34D",
                        "stroke-width": "1.6",
                        "stroke-linecap": "round",
                    }
                    polygon { points: "11,-22 18,-21 13,-16", fill: "#FCD34D" }
                    // Live rotating miniature card silhouette (90° DEF -> 0° ATK)
                    g {
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "rotate",
                            values: "90;0;0;90",
                            "keyTimes": "0;0.42;0.82;1",
                            dur: "1.8s",
                            "repeatCount": "indefinite",
                        }
                        rect {
                            x: "-12",
                            y: "-17",
                            width: "24",
                            height: "34",
                            rx: "2.5",
                            fill: "#2C1907",
                            stroke: "#F59E0B",
                            "stroke-width": "1.5",
                        }
                        rect {
                            x: "-9",
                            y: "-13",
                            width: "18",
                            height: "14",
                            rx: "1.5",
                            fill: "rgba(245, 158, 11, 0.35)",
                            stroke: "#FDE68A",
                            "stroke-width": "0.8",
                        }
                        line {
                            x1: "-8",
                            y1: "6",
                            x2: "8",
                            y2: "6",
                            stroke: "#FCD34D",
                            "stroke-width": "1.2",
                        }
                    }
                },
                InSlotVisualKind::PosSwitch => rsx! {
                    // Twin bidirectional rotation arcs
                    path {
                        d: "M 13 -20 A 23 23 0 0 1 22 6",
                        fill: "none",
                        stroke: "#38BDF8",
                        "stroke-width": "1.5",
                    }
                    path {
                        d: "M -13 20 A 23 23 0 0 1 -22 -6",
                        fill: "none",
                        stroke: "#F59E0B",
                        "stroke-width": "1.5",
                    }
                    g {
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "rotate",
                            values: "0;90;90;0;0",
                            "keyTimes": "0;0.34;0.54;0.86;1",
                            dur: "2.0s",
                            "repeatCount": "indefinite",
                        }
                        rect {
                            x: "-12",
                            y: "-17",
                            width: "24",
                            height: "34",
                            rx: "2.5",
                            fill: "#10213A",
                            stroke: "#38BDF8",
                            "stroke-width": "1.5",
                        }
                        rect {
                            x: "-9",
                            y: "-13",
                            width: "18",
                            height: "14",
                            rx: "1.5",
                            fill: "rgba(56, 189, 248, 0.3)",
                            stroke: "#F59E0B",
                            "stroke-width": "0.8",
                        }
                    }
                },
                InSlotVisualKind::PosFlipFaceDown => rsx! {
                    // Horizontal scaleX card-flip (1 -> 0 -> 1) transitioning face-up front -> dark card back
                    path {
                        d: "M -16 -22 Q 0 -29 16 -22",
                        fill: "none",
                        stroke: "#818CF8",
                        "stroke-width": "1.4",
                        "stroke-dasharray": "3 2",
                    }
                    polygon { points: "18,-21 12,-24 14,-18", fill: "#818CF8" }
                    g { class: "duel-anim-card-flip-x",
                        // Face-up card front (fades out at midpoint)
                        g { class: "duel-anim-flip-front",
                            rect {
                                x: "-13",
                                y: "-18",
                                width: "26",
                                height: "36",
                                rx: "2.5",
                                fill: "#2B1B08",
                                stroke: "#F59E0B",
                                "stroke-width": "1.5",
                            }
                            rect {
                                x: "-9",
                                y: "-13",
                                width: "18",
                                height: "15",
                                rx: "1.5",
                                fill: "rgba(251, 191, 36, 0.38)",
                                stroke: "#FDE68A",
                                "stroke-width": "0.9",
                            }
                            line {
                                x1: "-8",
                                y1: "8",
                                x2: "8",
                                y2: "8",
                                stroke: "#FCD34D",
                                "stroke-width": "1.2",
                            }
                        }
                        // Dark Konami-style card back (revealed after scaleX passes 0)
                        g { class: "duel-anim-flip-back",
                            rect {
                                x: "-13",
                                y: "-18",
                                width: "26",
                                height: "36",
                                rx: "2.5",
                                fill: "#1A1026",
                                stroke: "#818CF8",
                                "stroke-width": "1.6",
                            }
                            rect {
                                x: "-10",
                                y: "-15",
                                width: "20",
                                height: "30",
                                rx: "1.5",
                                fill: "#2E150A",
                                stroke: "#92400E",
                                "stroke-width": "1.0",
                            }
                            ellipse {
                                cx: "0",
                                cy: "0",
                                rx: "6",
                                ry: "10",
                                fill: "#070B14",
                                stroke: "#B45309",
                                "stroke-width": "1.1",
                            }
                        }
                    }
                },
                _ => rsx! {
                    // PosFlipFaceUp: dark card back flips horizontally (scaleX) into radiant face-up front
                    g { class: "duel-anim-card-flip-x",
                        // Initial dark card back
                        g { class: "duel-anim-flip-front",
                            rect {
                                x: "-13",
                                y: "-18",
                                width: "26",
                                height: "36",
                                rx: "2.5",
                                fill: "#1A1026",
                                stroke: "#6366F1",
                                "stroke-width": "1.5",
                            }
                            ellipse {
                                cx: "0",
                                cy: "0",
                                rx: "6",
                                ry: "10",
                                fill: "#070B14",
                                stroke: "#92400E",
                                "stroke-width": "1.1",
                            }
                        }
                        // Radiant face-up card front revealed
                        g { class: "duel-anim-flip-back",
                            rect {
                                x: "-13",
                                y: "-18",
                                width: "26",
                                height: "36",
                                rx: "2.5",
                                fill: "#1E293B",
                                stroke: "#FACC15",
                                "stroke-width": "1.7",
                            }
                            rect {
                                x: "-9",
                                y: "-13",
                                width: "18",
                                height: "15",
                                rx: "1.5",
                                fill: "rgba(250, 204, 21, 0.42)",
                                stroke: "#FEF08A",
                                "stroke-width": "0.9",
                            }
                            line {
                                x1: "-8",
                                y1: "8",
                                x2: "8",
                                y2: "8",
                                stroke: "#E2E8F0",
                                "stroke-width": "1.2",
                            }
                        }
                    }
                    // Radiant starburst glint synced to face-up reveal without shifting scaleX pivot
                    g { class: "duel-anim-flip-back",
                        path {
                            d: "M 13 -19 L 15 -14 L 20 -12 L 15 -10 L 13 -5 L 11 -10 L 6 -12 L 11 -14 Z",
                            fill: "#FEF08A",
                        }
                    }
                },
            }
        }
    }
}

/// 3. Animated Level/Rank Star Pips (`★+` / `★-` / `★=`) on MonsterZone &
///    Blue/Red Pendulum Scale Diamond Beams (`◆+` / `◆-` / `◆=`) on S/T slots 1 & 5.
fn render_level_scale_vfx_svg(pulse: &PulseIndicator) -> Element {
    if let Some((blue_x, red_x)) = pulse.scale_pair_cx {
        let cy = pulse.cy;
        let (glyph, dir_vals) = match pulse.kind {
            InSlotVisualKind::PendulumScaleIncrease => ("◆+", "0 8;0 -10"),
            InSlotVisualKind::PendulumScaleDecrease => ("◆-", "0 -8;0 10"),
            _ => ("◆=", "0 0;0 0"),
        };
        let is_directional = !matches!(pulse.kind, InSlotVisualKind::PendulumScaleModulate);
        let left_x = blue_x.min(red_x);
        let right_x = blue_x.max(red_x);
        return rsx! {
            g { class: "duel-pendulum-scale-pair",
                // Resonance beam spanning Blue Scale (slot 1) <-> Red Scale (slot 5)
                line {
                    x1: "{left_x + 18}",
                    y1: "{cy}",
                    x2: "{right_x - 18}",
                    y2: "{cy}",
                    stroke: "url(#pendulum-scale-beam-grad)",
                    "stroke-width": "2.4",
                    "stroke-dasharray": "6 4",
                    animate {
                        "attributeName": "stroke-dashoffset",
                        from: "20",
                        to: "0",
                        dur: "1.1s",
                        "repeatCount": "indefinite",
                    }
                }
                // Blue Scale Diamond Beacon & Red Scale Diamond Beacon on S/T slots 1 & 5
                for (scale_x , fill_c , stroke_c , text_c , tag) in [
                    (blue_x, "rgba(56, 189, 248, 0.30)", "#38BDF8", "#E0F2FE", "blue"),
                    (red_x, "rgba(244, 63, 94, 0.30)", "#F43F5E", "#FFE4E6", "red"),
                ] {
                    g {
                        key: "scale-{tag}",
                        class: "duel-scale-beacon scale-beacon-{tag}",
                        transform: "translate({scale_x}, {cy})",
                        // Expanding diamond halo
                        polygon {
                            points: "0,-18 16,0 0,18 -16,0",
                            fill: "{fill_c}",
                            stroke: "{stroke_c}",
                            "stroke-width": "1.8",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "scale",
                                values: "0.88;1.18;0.88",
                                dur: "1.3s",
                                "repeatCount": "indefinite",
                            }
                        }
                        if is_directional {
                            polygon {
                                points: "0,-10 8,0 0,10 -8,0",
                                fill: "none",
                                stroke: "{text_c}",
                                "stroke-width": "1.4",
                                animateTransform {
                                    "attributeName": "transform",
                                    r#type: "translate",
                                    values: "{dir_vals}",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0;1;0",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        }
                        rect {
                            x: "-13",
                            y: "-7",
                            width: "26",
                            height: "14",
                            rx: "3",
                            fill: "#0B1120",
                            stroke: "{stroke_c}",
                            "stroke-width": "1.2",
                        }
                        text {
                            x: "0",
                            y: "3",
                            "text-anchor": "middle",
                            fill: "{text_c}",
                            "font-size": "8.5",
                            "font-weight": "900",
                            "{glyph}"
                        }
                    }
                }
            }
        };
    }

    let cx = pulse.cx;
    let cy = pulse.cy;
    let star_xs = [-11, 0, 11];
    let star_delays = ["0s", "-0.36s", "-0.72s"];
    rsx! {
        g { transform: "translate({cx}, {cy})",
            match pulse.kind {
                InSlotVisualKind::LevelIncrease => rsx! {
                    for i in 0..3usize {
                        text {
                            key: "lv-up-star-{i}",
                            x: "{star_xs[i]}",
                            y: "4",
                            "text-anchor": "middle",
                            fill: "#FACC15",
                            "font-size": "11",
                            "font-weight": "900",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "0 14;0 -16",
                                dur: "1.15s",
                                begin: "{star_delays[i]}",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;0",
                                dur: "1.15s",
                                begin: "{star_delays[i]}",
                                "repeatCount": "indefinite",
                            }
                            "★"
                        }
                    }
                    rect {
                        x: "-14",
                        y: "11",
                        width: "28",
                        height: "13",
                        rx: "3",
                        fill: "#261B04",
                        stroke: "#FACC15",
                        "stroke-width": "1.2",
                    }
                    text {
                        x: "0",
                        y: "20.5",
                        "text-anchor": "middle",
                        fill: "#FEF08A",
                        "font-size": "8.2",
                        "font-weight": "900",
                        "★+"
                    }
                },
                InSlotVisualKind::LevelDecrease => rsx! {
                    for i in 0..3usize {
                        text {
                            key: "lv-dn-star-{i}",
                            x: "{star_xs[i]}",
                            y: "4",
                            "text-anchor": "middle",
                            fill: "#FB923C",
                            "font-size": "11",
                            "font-weight": "900",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "0 -14;0 16",
                                dur: "1.15s",
                                begin: "{star_delays[i]}",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;0",
                                dur: "1.15s",
                                begin: "{star_delays[i]}",
                                "repeatCount": "indefinite",
                            }
                            "★"
                        }
                    }
                    rect {
                        x: "-14",
                        y: "11",
                        width: "28",
                        height: "13",
                        rx: "3",
                        fill: "#2A1107",
                        stroke: "#FB923C",
                        "stroke-width": "1.2",
                    }
                    text {
                        x: "0",
                        y: "20.5",
                        "text-anchor": "middle",
                        fill: "#FED7AA",
                        "font-size": "8.2",
                        "font-weight": "900",
                        "★-"
                    }
                },
                _ => rsx! {
                    g {
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "rotate",
                            from: "0 0 0",
                            to: "360 0 0",
                            dur: "2.8s",
                            "repeatCount": "indefinite",
                        }
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "16",
                            fill: "none",
                            stroke: "#FACC15",
                            "stroke-width": "1.3",
                            "stroke-dasharray": "4 3",
                        }
                        for (sx , sy , idx) in [(0, -16, 0), (16, 0, 1), (0, 16, 2), (-16, 0, 3)] {
                            circle {
                                key: "lv-orb-{idx}",
                                cx: "{sx}",
                                cy: "{sy}",
                                r: "2.8",
                                fill: "#FEF08A",
                            }
                        }
                    }
                    rect {
                        x: "-14",
                        y: "-7",
                        width: "28",
                        height: "14",
                        rx: "3",
                        fill: "#261B04",
                        stroke: "#FACC15",
                        "stroke-width": "1.2",
                    }
                    text {
                        x: "0",
                        y: "3",
                        "text-anchor": "middle",
                        fill: "#FEF08A",
                        "font-size": "8.2",
                        "font-weight": "900",
                        "★="
                    }
                },
            }
        }
    }
}

/// 4. Animated Counter Orbs & Distribution (`+N ◆` drop, `-N ◆` lift/dissolve, curved scatter mini-arcs).
fn render_counter_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;
    let delays = ["0s", "-0.38s", "-0.76s"];
    let gem_xs = [-10, 0, 10];
    let count_pill = match (pulse.kind, pulse.count) {
        (InSlotVisualKind::CounterRemove, CountSpec::Exact(n)) => format!("-{n} ◆"),
        (InSlotVisualKind::CounterRemove, CountSpec::UpTo(n)) => format!("-≤{n} ◆"),
        (InSlotVisualKind::CounterRemove, CountSpec::All) => "-ALL ◆".to_string(),
        (InSlotVisualKind::CounterRemove, CountSpec::Variable) => "-N ◆".to_string(),
        (InSlotVisualKind::CounterDistribute, _) => "◆⋯◆".to_string(),
        (_, CountSpec::Exact(n)) => format!("+{n} ◆"),
        (_, CountSpec::UpTo(n)) => format!("+≤{n} ◆"),
        (_, CountSpec::All) => "+ALL ◆".to_string(),
        (_, CountSpec::Variable) => "+N ◆".to_string(),
    };

    if pulse.kind == InSlotVisualKind::CounterDistribute {
        let dir_y: i32 = if pulse.side == BoardSide::Player {
            -1
        } else {
            1
        };
        let (left_dst, right_dst) = counter_distribute_target_xs(cx, pulse.zone);
        let arc_l = format!(
            "M {cx} {cy} Q {} {} {left_dst} {cy}",
            (cx + left_dst) / 2,
            cy + dir_y * 28
        );
        let arc_r = format!(
            "M {cx} {cy} Q {} {} {right_dst} {cy}",
            (cx + right_dst) / 2,
            cy + dir_y * 28
        );
        return rsx! {
            g { class: "duel-counter-distribute",
                // Curved scatter mini-arcs left & right
                for (a_idx , d_arc , dst_x) in [(0, &arc_l, left_dst), (1, &arc_r, right_dst)] {
                    g { key: "cnt-arc-{a_idx}",
                        path {
                            d: "{d_arc}",
                            fill: "none",
                            stroke: "#2DD4BF",
                            "stroke-width": "1.8",
                            "stroke-dasharray": "4 3",
                            "stroke-opacity": "0.85",
                        }
                        polygon {
                            points: "0,-5 4.5,0 0,5 -4.5,0",
                            fill: "#5EEAD4",
                            stroke: "#FFFFFF",
                            "stroke-width": "0.9",
                            animateMotion {
                                dur: "1.15s",
                                begin: if a_idx == 1 { "-0.4s" } else { "0s" },
                                "repeatCount": "indefinite",
                                path: "{d_arc}",
                            }
                        }
                        circle {
                            cx: "{dst_x}",
                            cy: "{cy}",
                            r: "9",
                            fill: "rgba(45, 212, 191, 0.16)",
                            stroke: "#2DD4BF",
                            "stroke-width": "1.3",
                            animate {
                                "attributeName": "r",
                                values: "6;13;6",
                                dur: "1.15s",
                                "repeatCount": "indefinite",
                            }
                        }
                    }
                }
                // Center origin counter cluster
                g { transform: "translate({cx}, {cy})",
                    polygon {
                        points: "0,-10 8,0 0,10 -8,0",
                        fill: "rgba(45, 212, 191, 0.42)",
                        stroke: "#5EEAD4",
                        "stroke-width": "1.5",
                    }
                    rect {
                        x: "-16",
                        y: "11",
                        width: "32",
                        height: "13",
                        rx: "3",
                        fill: "#042220",
                        stroke: "#2DD4BF",
                        "stroke-width": "1.1",
                    }
                    text {
                        x: "0",
                        y: "20.5",
                        "text-anchor": "middle",
                        fill: "#99F6E4",
                        "font-size": "7.5",
                        "font-weight": "900",
                        "{count_pill}"
                    }
                }
            }
        };
    }

    let is_remove = pulse.kind == InSlotVisualKind::CounterRemove;
    let gem_fill = if is_remove { "#FB923C" } else { "#2DD4BF" };
    let gem_stroke = if is_remove { "#FEF08A" } else { "#CCFBF1" };
    let pill_bg = if is_remove { "#291405" } else { "#042220" };
    let pill_stroke = if is_remove { "#F59E0B" } else { "#2DD4BF" };
    let pill_text = if is_remove { "#FDE68A" } else { "#99F6E4" };
    let motion_vals = if is_remove { "0 4;0 -22" } else { "0 -22;0 4" };
    let opacity_vals = if is_remove { "1;0.85;0" } else { "0;1;0.9" };

    rsx! {
        g { transform: "translate({cx}, {cy})",
            // Landing / lifting ripple ring
            circle {
                cx: "0",
                cy: "2",
                r: "12",
                fill: "none",
                stroke: "{pill_stroke}",
                "stroke-width": "1.5",
                animate {
                    "attributeName": "r",
                    values: if is_remove { "16;7" } else { "7;19" },
                    dur: "1.15s",
                    "repeatCount": "indefinite",
                }
                animate {
                    "attributeName": "opacity",
                    values: "0.85;0",
                    dur: "1.15s",
                    "repeatCount": "indefinite",
                }
            }
            for i in 0..3usize {
                g { key: "cnt-gem-{i}", transform: "translate({gem_xs[i]}, 0)",
                    polygon {
                        points: "0,-6 5,0 0,6 -5,0",
                        fill: "{gem_fill}",
                        stroke: "{gem_stroke}",
                        "stroke-width": "1.1",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "{motion_vals}",
                            dur: "1.15s",
                            begin: "{delays[i]}",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "{opacity_vals}",
                            dur: "1.15s",
                            begin: "{delays[i]}",
                            "repeatCount": "indefinite",
                        }
                    }
                }
            }
            rect {
                x: "-18",
                y: "11",
                width: "36",
                height: "13",
                rx: "3",
                fill: "{pill_bg}",
                stroke: "{pill_stroke}",
                "stroke-width": "1.1",
            }
            text {
                x: "0",
                y: "20.5",
                "text-anchor": "middle",
                fill: "{pill_text}",
                "font-size": "7.5",
                "font-weight": "900",
                "{count_pill}"
            }
        }
    }
}

/// 5. Animated Monster-Side Battle Modifiers (MultiAttack slash fan, Redirect/Lock vector,
///    and horizontal DEF-Position Attack lunging card + cyan lance).
fn render_battle_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;
    // Exact 180° symmetry: Player attacks upward (-1), Opponent attacks downward (+1).
    let dir_y: i32 = if pulse.side == BoardSide::Player {
        -1
    } else {
        1
    };

    rsx! {
        g { transform: "translate({cx}, {cy})",
            match pulse.kind {
                InSlotVisualKind::BattleMultiAttack => {
                    let multi_label = match pulse.count {
                        CountSpec::All => "ALL ⚔".to_string(),
                        CountSpec::Exact(n) if n > 1 => format!("×{n} ⚔"),
                        CountSpec::UpTo(n) if n > 1 => format!("≤{n} ⚔"),
                        _ => "×2+ ⚔".to_string(),
                    };
                    let s1 = format!("M -20 {} Q 0 {} 20 {}", dir_y * 6, dir_y * 26, dir_y * 8);
                    let s2 = format!("M -22 {} Q 0 {} 22 {}", dir_y * 12, dir_y * 34, dir_y * 14);
                    let s3 = format!("M -18 {} Q 0 {} 18 {}", dir_y * 18, dir_y * 40, dir_y * 20);
                    rsx! {
                        for (idx , d_slash , delay , col) in [
                            (0, &s1, "0s", "#FB923C"),
                            (1, &s2, "-0.32s", "#FACC15"),
                            (2, &s3, "-0.64s", "#FEF08A"),
                        ] {
                            path {
                                key: "multi-slash-{idx}",
                                d: "{d_slash}",
                                fill: "none",
                                stroke: "{col}",
                                "stroke-width": "2.8",
                                "stroke-linecap": "round",
                                "stroke-dasharray": "48",
                                animate {
                                    "attributeName": "stroke-dashoffset",
                                    values: "48;0;-48",
                                    dur: "1.05s",
                                    begin: "{delay}",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0;1;0",
                                    dur: "1.05s",
                                    begin: "{delay}",
                                    "repeatCount": "indefinite",
                                }
                            }
                        }
                        rect {
                            x: "-18",
                            y: "-8",
                            width: "36",
                            height: "16",
                            rx: "3.5",
                            fill: "#2A1205",
                            stroke: "#FB923C",
                            "stroke-width": "1.3",
                        }
                        text {
                            x: "0",
                            y: "3.2",
                            "text-anchor": "middle",
                            fill: "#FEF08A",
                            "font-size": "8.2",
                            "font-weight": "900",
                            "{multi_label}"
                        }
                    }
                }
                InSlotVisualKind::BattleRedirectOrLock => {
                    let redir_path = format!(
                        "M -18 {} Q 0 {} 20 {}",
                        dir_y * 18,
                        -dir_y * 8,
                        dir_y * 12
                    );
                    rsx! {
                        // Curved redirection vector with traveling kinetic spark
                        path {
                            d: "{redir_path}",
                            fill: "none",
                            stroke: "#F59E0B",
                            "stroke-width": "2.2",
                            "stroke-dasharray": "5 3",
                            "marker-end": "url(#arrow-redirect)",
                        }
                        circle {
                            r: "3.5",
                            fill: "#FEF08A",
                            animateMotion {
                                dur: "1.1s",
                                "repeatCount": "indefinite",
                                path: "{redir_path}",
                            }
                        }
                        // Clashing / locked crossed-swords ring
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "14",
                            fill: "rgba(244, 63, 94, 0.14)",
                            stroke: "#F43F5E",
                            "stroke-width": "1.6",
                            "stroke-dasharray": "4 2",
                            animate {
                                "attributeName": "r",
                                values: "12;16;12",
                                dur: "1.2s",
                                "repeatCount": "indefinite",
                            }
                        }
                        path {
                            d: "M -7 -7 L 7 7 M 7 -7 L -7 7",
                            stroke: "#FDE68A",
                            "stroke-width": "2.2",
                            "stroke-linecap": "round",
                        }
                    }
                }
                InSlotVisualKind::BattleDefAttack { apply_def } => {
                    let lunge_vals = format!("0 0;0 {};0 0", dir_y * 7);
                    let lance_path = format!("M 0 {} L 0 {}", dir_y * 12, dir_y * 30);
                    let badge_txt = if apply_def { "DEF→ATK" } else { "DEF ⚔" };
                    let badge_w = if apply_def { 40 } else { 32 };
                    rsx! {
                        // Horizontal DEF-position card silhouette lunging forward
                        g {
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "{lunge_vals}",
                                dur: "1.05s",
                                "repeatCount": "indefinite",
                            }
                            rect {
                                x: "-21",
                                y: "-14",
                                width: "42",
                                height: "28",
                                rx: "3",
                                fill: "rgba(56, 189, 248, 0.22)",
                                stroke: "#38BDF8",
                                "stroke-width": "1.8",
                            }
                            rect {
                                x: "-17",
                                y: "-10",
                                width: "16",
                                height: "20",
                                rx: "1.5",
                                fill: "rgba(125, 211, 252, 0.30)",
                                stroke: "#7DD3FC",
                                "stroke-width": "0.9",
                            }
                            path {
                                d: "{lance_path}",
                                fill: "none",
                                stroke: "#7DD3FC",
                                "stroke-width": "2.6",
                                "stroke-linecap": "round",
                                "marker-end": "url(#arrow-def-atk)",
                            }
                        }
                        // Glowing blue DEF battle badge
                        rect {
                            x: "{-badge_w / 2}",
                            y: "{-dir_y * 16 - 6}",
                            width: "{badge_w}",
                            height: "13",
                            rx: "3",
                            fill: "#072036",
                            stroke: "#38BDF8",
                            "stroke-width": "1.2",
                        }
                        text {
                            x: "0",
                            y: "{-dir_y * 16 + 3}",
                            "text-anchor": "middle",
                            fill: "#BAE6FD",
                            "font-size": "7.2",
                            "font-weight": "900",
                            "{badge_txt}"
                        }
                    }
                }
                _ => rsx! {
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "16",
                        fill: "rgba(251, 146, 60, 0.14)",
                        stroke: "#FB923C",
                        "stroke-width": "1.8",
                        animate {
                            "attributeName": "r",
                            values: "13;20;13",
                            dur: "1.2s",
                            "repeatCount": "indefinite",
                        }
                    }
                    text {
                        x: "0",
                        y: "4",
                        "text-anchor": "middle",
                        fill: "#FEF08A",
                        "font-size": "12",
                        "font-weight": "900",
                        "⚔"
                    }
                },
            }
        }
    }
}

/// 6. Animated Property / Effect Copy & Identity Transformation (`CopyEffect`, DNA/ripple morph,
///    Tuner star ring, Material Extension link, and Dual Trap-Monster shimmer).
fn render_property_copy_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;

    rsx! {
        g {
            // Optional mirror/clone transfer arc from copied source card (GY / Opponent Field)
            if pulse.kind == InSlotVisualKind::CopyEffect {
                if let Some((ox, oy)) = pulse.aux_origin {
                    {
                        let mid_x = (ox + cx) / 2;
                        let mid_y = (oy + cy) / 2 - 26;
                        let copy_arc = format!("M {ox} {oy} Q {mid_x} {mid_y} {cx} {cy}");
                        rsx! {
                            path {
                                d: "{copy_arc}",
                                fill: "none",
                                stroke: "rgba(7, 11, 20, 0.8)",
                                "stroke-width": "5",
                                "stroke-linecap": "round",
                            }
                            path {
                                d: "{copy_arc}",
                                fill: "none",
                                stroke: "#C084FC",
                                "stroke-width": "2.4",
                                "stroke-dasharray": "5 3",
                                "marker-end": "url(#arrow-copy)",
                            }
                            rect {
                                x: "-6",
                                y: "-8",
                                width: "12",
                                height: "16",
                                rx: "2",
                                fill: "rgba(192, 132, 252, 0.55)",
                                stroke: "#E9D5FF",
                                "stroke-width": "1.1",
                                animateMotion {
                                    dur: "1.2s",
                                    "repeatCount": "indefinite",
                                    path: "{copy_arc}",
                                }
                            }
                        }
                    }
                }
            }

            g { transform: "translate({cx}, {cy})",
                match pulse.kind {
                    InSlotVisualKind::CopyEffect => rsx! {
                        // Shimmering twin-card mirror hologram splitting inside the slot
                        rect {
                            x: "-12",
                            y: "-17",
                            width: "22",
                            height: "32",
                            rx: "2.5",
                            fill: "rgba(56, 189, 248, 0.22)",
                            stroke: "#38BDF8",
                            "stroke-width": "1.3",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "-1 0;-6 -2;-1 0",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                        }
                        rect {
                            x: "-10",
                            y: "-15",
                            width: "22",
                            height: "32",
                            rx: "2.5",
                            fill: "rgba(192, 132, 252, 0.28)",
                            stroke: "#C084FC",
                            "stroke-width": "1.4",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "1 0;6 2;1 0",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                        }
                        rect {
                            x: "-15",
                            y: "11",
                            width: "30",
                            height: "12",
                            rx: "3",
                            fill: "#1E0B2E",
                            stroke: "#C084FC",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "19.5",
                            "text-anchor": "middle",
                            fill: "#F3E8FF",
                            "font-size": "7.2",
                            "font-weight": "900",
                            "COPY"
                        }
                    },
                    InSlotVisualKind::PropChangeAttrOrRace => rsx! {
                        // Animated DNA double-helix / ripple morph shimmer
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "15",
                            fill: "none",
                            stroke: "#2DD4BF",
                            "stroke-width": "1.2",
                            animate {
                                "attributeName": "r",
                                values: "10;22",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0.85;0",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                        }
                        g { class: "duel-anim-dna-wave",
                            path {
                                d: "M -16 -8 Q -8 -18 0 -8 T 16 -8",
                                fill: "none",
                                stroke: "#2DD4BF",
                                "stroke-width": "2.0",
                            }
                            path {
                                d: "M -16 8 Q -8 18 0 8 T 16 8",
                                fill: "none",
                                stroke: "#A78BFA",
                                "stroke-width": "2.0",
                            }
                            line { x1: "-10", y1: "-11", x2: "-10", y2: "11", stroke: "#99F6E4", "stroke-width": "1" }
                            line { x1: "0", y1: "-8", x2: "0", y2: "8", stroke: "#DDD6FE", "stroke-width": "1" }
                            line { x1: "10", y1: "-11", x2: "10", y2: "11", stroke: "#99F6E4", "stroke-width": "1" }
                        }
                        rect {
                            x: "-18",
                            y: "12",
                            width: "36",
                            height: "12",
                            rx: "3",
                            fill: "#062124",
                            stroke: "#2DD4BF",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "20.5",
                            "text-anchor": "middle",
                            fill: "#CCFBF1",
                            "font-size": "6.8",
                            "font-weight": "900",
                            "MORPH"
                        }
                    },
                    InSlotVisualKind::PropBecomeName => rsx! {
                        // Identity nameplate shimmer ripple
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "16",
                            fill: "none",
                            stroke: "#A78BFA",
                            "stroke-width": "1.4",
                            animate {
                                "attributeName": "r",
                                values: "11;23",
                                dur: "1.35s",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0.9;0",
                                dur: "1.35s",
                                "repeatCount": "indefinite",
                            }
                        }
                        rect {
                            x: "-20",
                            y: "-9",
                            width: "40",
                            height: "18",
                            rx: "4",
                            fill: "#160D2B",
                            stroke: "#A78BFA",
                            "stroke-width": "1.4",
                        }
                        rect {
                            x: "-18",
                            y: "-7",
                            width: "36",
                            height: "14",
                            rx: "3",
                            fill: "url(#stat-shimmer-grad)",
                            animate {
                                "attributeName": "opacity",
                                values: "0.2;0.85;0.2",
                                dur: "1.2s",
                                "repeatCount": "indefinite",
                            }
                        }
                        text {
                            x: "0",
                            y: "3",
                            "text-anchor": "middle",
                            fill: "#F3E8FF",
                            "font-size": "7.2",
                            "font-weight": "900",
                            "\"NAME\""
                        }
                    },
                    InSlotVisualKind::PropTreatAsTuner => rsx! {
                        // Glowing rotating Synchro Tuner star ring
                        g { class: "duel-anim-tuner-spin",
                            circle {
                                cx: "0",
                                cy: "0",
                                r: "18",
                                fill: "none",
                                stroke: "#34D399",
                                "stroke-width": "2.0",
                                "stroke-dasharray": "8 4",
                            }
                            circle {
                                cx: "0",
                                cy: "0",
                                r: "12",
                                fill: "none",
                                stroke: "#FACC15",
                                "stroke-width": "1.3",
                            }
                            for (nx , ny , idx) in [(0, -18, 0), (18, 0, 1), (0, 18, 2), (-18, 0, 3)] {
                                circle {
                                    key: "tuner-node-{idx}",
                                    cx: "{nx}",
                                    cy: "{ny}",
                                    r: "2.8",
                                    fill: "#FEF08A",
                                }
                            }
                        }
                        text {
                            x: "0",
                            y: "3.5",
                            "text-anchor": "middle",
                            fill: "#FEF08A",
                            "font-size": "11",
                            "font-weight": "900",
                            "★"
                        }
                        rect {
                            x: "-17",
                            y: "12",
                            width: "34",
                            height: "12",
                            rx: "3",
                            fill: "#052218",
                            stroke: "#34D399",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "20.5",
                            "text-anchor": "middle",
                            fill: "#A7F3D0",
                            "font-size": "6.8",
                            "font-weight": "900",
                            "TUNER"
                        }
                    },
                    InSlotVisualKind::PropMaterialExtension => rsx! {
                        // Pulsing interlocking material link rings
                        circle {
                            cx: "-8",
                            cy: "0",
                            r: "11",
                            fill: "none",
                            stroke: "#38BDF8",
                            "stroke-width": "2.0",
                            animate {
                                "attributeName": "r",
                                values: "9;13;9",
                                dur: "1.25s",
                                "repeatCount": "indefinite",
                            }
                        }
                        circle {
                            cx: "8",
                            cy: "0",
                            r: "11",
                            fill: "none",
                            stroke: "#818CF8",
                            "stroke-width": "2.0",
                            animate {
                                "attributeName": "r",
                                values: "13;9;13",
                                dur: "1.25s",
                                "repeatCount": "indefinite",
                            }
                        }
                        rect {
                            x: "-15",
                            y: "11",
                            width: "30",
                            height: "12",
                            rx: "3",
                            fill: "#0F1733",
                            stroke: "#818CF8",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "19.5",
                            "text-anchor": "middle",
                            fill: "#C7D2FE",
                            "font-size": "7.2",
                            "font-weight": "900",
                            "MAT+"
                        }
                    },
                    _ => rsx! {
                        // PropTrapMonsterShimmer: dual Trap magenta <-> Monster amber shimmer
                        rect {
                            x: "-14",
                            y: "-19",
                            width: "28",
                            height: "38",
                            rx: "3",
                            fill: "url(#trap-monster-split-grad)",
                            stroke: "#F472B6",
                            "stroke-width": "1.6",
                            animate {
                                "attributeName": "opacity",
                                values: "0.55;1;0.55",
                                dur: "1.2s",
                                "repeatCount": "indefinite",
                            }
                        }
                        line {
                            x1: "-14",
                            y1: "19",
                            x2: "14",
                            y2: "-19",
                            stroke: "#FEF08A",
                            "stroke-width": "1.8",
                        }
                        rect {
                            x: "-19",
                            y: "11",
                            width: "38",
                            height: "12",
                            rx: "3",
                            fill: "#26091B",
                            stroke: "#EC4899",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "19.5",
                            "text-anchor": "middle",
                            fill: "#FBCFE8",
                            "font-size": "6.5",
                            "font-weight": "900",
                            "TRAP/MON"
                        }
                    },
                }
            }
        }
    }
}

/// 7. Animated Information / Reveal / Look / Excavate (`LookAtDeckOrHand` scanning eye & beam,
///    `RevealHandOrDeck` fanning reveal card, and `Excavate` top-N fanned cards sliding out of Deck).
fn render_info_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;
    let dir_y: i32 = if pulse.side == BoardSide::Player {
        -1
    } else {
        1
    };

    rsx! {
        g { transform: "translate({cx}, {cy})",
            match pulse.kind {
                InSlotVisualKind::InfoLookScan => {
                    let sweep_span = if pulse.zone == DuelZone::Hand { 42 } else { 18 };
                    let sweep_vals = format!("-{sweep_span} 0;{sweep_span} 0;-{sweep_span} 0");
                    rsx! {
                        // Sweeping cyan radar scan beam across private Hand / Deck / Extra Deck
                        rect {
                            x: "-14",
                            y: "-24",
                            width: "28",
                            height: "48",
                            rx: "3",
                            fill: "url(#look-scan-grad)",
                            animateTransform {
                                "attributeName": "transform",
                                r#type: "translate",
                                values: "{sweep_vals}",
                                dur: "1.8s",
                                "repeatCount": "indefinite",
                            }
                        }
                        // Animated scanning eye with tracking iris
                        g {
                            path {
                                d: "M -19 0 Q 0 -13 19 0 Q 0 13 -19 0 Z",
                                fill: "rgba(8, 28, 46, 0.90)",
                                stroke: "#22D3EE",
                                "stroke-width": "1.8",
                            }
                            circle {
                                cx: "0",
                                cy: "0",
                                r: "5.2",
                                fill: "#38BDF8",
                                stroke: "#E0F2FE",
                                "stroke-width": "1.1",
                                animateTransform {
                                    "attributeName": "transform",
                                    r#type: "translate",
                                    values: "-6 0;6 0;-6 0",
                                    dur: "1.8s",
                                    "repeatCount": "indefinite",
                                }
                            }
                            circle {
                                cx: "0",
                                cy: "0",
                                r: "2.1",
                                fill: "#070B14",
                                animateTransform {
                                    "attributeName": "transform",
                                    r#type: "translate",
                                    values: "-6 0;6 0;-6 0",
                                    dur: "1.8s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        }
                    }
                }
                InSlotVisualKind::InfoRevealFan => {
                    let fan_cls = if pulse.side == BoardSide::Player {
                        "duel-anim-reveal-fan"
                    } else {
                        "duel-anim-reveal-fan-opp"
                    };
                    rsx! {
                        // Card fanning / flipping open to flash its face and return (180° symmetric)
                        g { class: "{fan_cls}",
                            rect {
                                x: "-12",
                                y: "-17",
                                width: "24",
                                height: "34",
                                rx: "2.5",
                                fill: "#1B2845",
                                stroke: "#FACC15",
                                "stroke-width": "1.7",
                            }
                            rect {
                                x: "-8",
                                y: "-12",
                                width: "16",
                                height: "14",
                                rx: "1.5",
                                fill: "rgba(250, 204, 21, 0.36)",
                                stroke: "#FEF08A",
                                "stroke-width": "0.9",
                            }
                            line {
                                x1: "-7",
                                y1: "8",
                                x2: "7",
                                y2: "8",
                                stroke: "#E2E8F0",
                                "stroke-width": "1.2",
                            }
                        }
                        path {
                            d: "M 12 -19 L 14 -14 L 19 -12 L 14 -10 L 12 -5 L 10 -10 L 5 -12 L 10 -14 Z",
                            fill: "#FEF08A",
                            animate {
                                "attributeName": "opacity",
                                values: "0.2;1;0.2",
                                dur: "1.65s",
                                "repeatCount": "indefinite",
                            }
                        }
                    }
                }
                _ => {
                    // InfoExcavateFan: top-N cards sliding out & fanning open above/below Deck
                    let top_label = match pulse.count {
                        CountSpec::Exact(n) => format!("TOP {n}"),
                        CountSpec::UpTo(n) => format!("TOP ≤{n}"),
                        CountSpec::All => "EXCAV".to_string(),
                        CountSpec::Variable => "TOP N".to_string(),
                    };
                    let slide_y = dir_y * 16;
                    let fan_specs: [(i32, i32, &str); 3] = [
                        (-12, -18, "0s"),
                        (0, 0, "-0.12s"),
                        (12, 18, "-0.24s"),
                    ];
                    rsx! {
                        for (idx , (fx , deg , delay)) in fan_specs.iter().enumerate() {
                            g {
                                key: "excav-card-{idx}",
                                animateTransform {
                                    "attributeName": "transform",
                                    r#type: "translate",
                                    values: "0 0;{fx} {slide_y};{fx} {slide_y};0 0",
                                    "keyTimes": "0;0.38;0.74;1",
                                    dur: "1.7s",
                                    begin: "{delay}",
                                    "repeatCount": "indefinite",
                                }
                                g { transform: "rotate({deg})",
                                    rect {
                                        x: "-9",
                                        y: "-13",
                                        width: "18",
                                        height: "26",
                                        rx: "2",
                                        fill: "#0E223D",
                                        stroke: if idx == 1 { "#FACC15" } else { "#38BDF8" },
                                        "stroke-width": "1.4",
                                    }
                                    rect {
                                        x: "-6",
                                        y: "-9",
                                        width: "12",
                                        height: "10",
                                        rx: "1",
                                        fill: if idx == 1 { "rgba(250, 204, 21, 0.35)" } else { "rgba(56, 189, 248, 0.32)" },
                                    }
                                }
                            }
                        }
                        rect {
                            x: "-17",
                            y: "{-dir_y * INFO_EXCAVATE_PILL_OFFSET_Y - 6}",
                            width: "34",
                            height: "12",
                            rx: "3",
                            fill: "#071E34",
                            stroke: "#38BDF8",
                            "stroke-width": "1.1",
                        }
                        text {
                            x: "0",
                            y: "{-dir_y * INFO_EXCAVATE_PILL_OFFSET_Y + 3}",
                            "text-anchor": "middle",
                            fill: "#BAE6FD",
                            "font-size": "7",
                            "font-weight": "900",
                            "{top_label}"
                        }
                    }
                }
            }
        }
    }
}

/// 8. Animated Targeting Reticle (`TargetCrosshair` contracting & rotating amber lock-on `⌖`) &
///    5 distinct Negation animations (`NegateAttack`, `NegateSummon`, `NegateOnBoard`, `NegateGySeal`,
///    `NegateColumnBeam`, plus `NegateChainLink`).
fn render_target_and_negate_vfx_svg(pulse: &PulseIndicator) -> Element {
    let cx = pulse.cx;
    let cy = pulse.cy;

    if pulse.kind == InSlotVisualKind::NegateColumnBeam {
        let opp_st_cy = board_zone_spec(BoardSide::Opponent, DuelZone::SpellTrapZone).slot_cy;
        let player_st_cy = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone).slot_cy;
        let this_st_cy = if pulse.side == BoardSide::Player {
            player_st_cy
        } else {
            opp_st_cy
        };
        return rsx! {
            g { class: "duel-negate-column-beam",
                if let Some((col_x, draw_other_side_ring)) = pulse.column_beam {
                    // Full vertical sweeping column negation beam spanning Opponent S/T -> Player S/T
                    rect {
                        class: "duel-anim-column-beam",
                        x: "{col_x - 27}",
                        y: "92",
                        width: "54",
                        height: "496",
                        rx: "6",
                        fill: "url(#column-beam-grad)",
                        stroke: "rgba(244, 63, 94, 0.58)",
                        "stroke-width": "1.4",
                        "stroke-dasharray": "6 4",
                    }
                    // Animated sweeping horizontal laser bar traversing the full column
                    line {
                        x1: "{col_x - 25}",
                        y1: "100",
                        x2: "{col_x + 25}",
                        y2: "100",
                        stroke: "#7DD3FC",
                        "stroke-width": "2.4",
                        "stroke-linecap": "round",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 0;0 480;0 0",
                            dur: "2.0s",
                            "repeatCount": "indefinite",
                        }
                    }
                    if draw_other_side_ring {
                        {
                            let other_y = if pulse.side == BoardSide::Player {
                                opp_st_cy
                            } else {
                                player_st_cy
                            };
                            rsx! {
                                g { transform: "translate({col_x}, {other_y})",
                                    circle {
                                        cx: "0",
                                        cy: "0",
                                        r: "14",
                                        fill: "rgba(244, 63, 94, 0.18)",
                                        stroke: "#F43F5E",
                                        "stroke-width": "2.0",
                                        animate {
                                            "attributeName": "r",
                                            values: "12;17;12",
                                            dur: "1.2s",
                                            "repeatCount": "indefinite",
                                        }
                                    }
                                    path {
                                        d: "M -6 -6 L 6 6 M 6 -6 L -6 6",
                                        stroke: "#FFE4E6",
                                        "stroke-width": "2.2",
                                        "stroke-linecap": "round",
                                    }
                                }
                            }
                        }
                    }
                }
                // Animated S/T column negation seal on this side's S/T slot (zero duplicate stacking)
                g { transform: "translate({cx}, {this_st_cy})",
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "14",
                        fill: "rgba(244, 63, 94, 0.18)",
                        stroke: "#F43F5E",
                        "stroke-width": "2.0",
                        animate {
                            "attributeName": "r",
                            values: "12;17;12",
                            dur: "1.2s",
                            "repeatCount": "indefinite",
                        }
                    }
                    path {
                        d: "M -6 -6 L 6 6 M 6 -6 L -6 6",
                        stroke: "#FFE4E6",
                        "stroke-width": "2.2",
                        "stroke-linecap": "round",
                    }
                }
            }
        };
    }

    rsx! {
        g { transform: "translate({cx}, {cy})",
            match pulse.kind {
                InSlotVisualKind::TargetCrosshair => rsx! {
                    // Rotating outer segmented amber reticle ring
                    g { class: "duel-anim-tuner-spin",
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "20",
                            fill: "none",
                            stroke: "#F59E0B",
                            "stroke-width": "1.5",
                            "stroke-dasharray": "7 5",
                        }
                    }
                    // Contracting 4-corner lock-on brackets + cardinal ticks
                    g { class: "duel-anim-target-lock",
                        path {
                            d: "M -16 -9 L -16 -16 L -9 -16 M 9 -16 L 16 -16 L 16 -9 M 16 9 L 16 16 L 9 16 M -9 16 L -16 16 L -16 9",
                            fill: "none",
                            stroke: "#FDE68A",
                            "stroke-width": "2.2",
                            "stroke-linecap": "round",
                            "stroke-linejoin": "round",
                        }
                        path {
                            d: "M 0 -22 L 0 -13 M 0 13 L 0 22 M -22 0 L -13 0 M 13 0 L 22 0",
                            stroke: "#F59E0B",
                            "stroke-width": "1.7",
                            "stroke-linecap": "round",
                        }
                    }
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "3.2",
                        fill: "#FDE68A",
                    }
                },
                InSlotVisualKind::NegateAttack => {
                    let inc_dir: i32 = if pulse.side == BoardSide::Opponent { 1 } else { -1 };
                    let y_start = -inc_dir * 22;
                    let y_hit = -inc_dir * 4;
                    rsx! {
                        // Intercepted incoming attack spear colliding with shatter spark burst
                        line {
                            x1: "0",
                            y1: "{y_start}",
                            x2: "0",
                            y2: "{y_hit}",
                            stroke: "#FB923C",
                            "stroke-width": "2.6",
                            "stroke-linecap": "round",
                        }
                        g { class: "duel-anim-surge-pop",
                            polygon {
                                points: "0,-15 4,-5 14,-8 7,0 14,8 4,5 0,15 -4,5 -14,8 -7,0 -14,-8 -4,-5",
                                fill: "rgba(244, 63, 94, 0.36)",
                                stroke: "#FACC15",
                                "stroke-width": "1.5",
                            }
                            path {
                                d: "M -7 -7 L 7 7 M 7 -7 L -7 7",
                                stroke: "#FFE4E6",
                                "stroke-width": "2.4",
                                "stroke-linecap": "round",
                            }
                        }
                        rect {
                            x: "-16",
                            y: "{inc_dir * 14 - 5}",
                            width: "32",
                            height: "11",
                            rx: "3",
                            fill: "#2A0A14",
                            stroke: "#F43F5E",
                            "stroke-width": "1",
                        }
                        text {
                            x: "0",
                            y: "{inc_dir * 14 + 3}",
                            "text-anchor": "middle",
                            fill: "#FECDD3",
                            "font-size": "6.8",
                            "font-weight": "900",
                            "ATK ✕"
                        }
                    }
                }
                InSlotVisualKind::NegateSummon => rsx! {
                    // Emerging silhouette slammed back down by rejected summon barrier X
                    rect {
                        x: "-11",
                        y: "-14",
                        width: "22",
                        height: "28",
                        rx: "2.5",
                        fill: "rgba(244, 63, 94, 0.16)",
                        stroke: "#FB7185",
                        "stroke-width": "1.2",
                        "stroke-dasharray": "3 2",
                        animateTransform {
                            "attributeName": "transform",
                            r#type: "translate",
                            values: "0 5;0 -4;0 8;0 5",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "15",
                        fill: "none",
                        stroke: "#F43F5E",
                        "stroke-width": "2.0",
                        animate {
                            "attributeName": "r",
                            values: "11;22",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.95;0",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    g { class: "duel-anim-surge-pop",
                        path {
                            d: "M -13 -13 L 13 13 M 13 -13 L -13 13",
                            stroke: "#EF4444",
                            "stroke-width": "3.4",
                            "stroke-linecap": "round",
                        }
                        path {
                            d: "M -12 -12 L 12 12 M 12 -12 L -12 12",
                            stroke: "#FFE4E6",
                            "stroke-width": "1.4",
                            "stroke-linecap": "round",
                        }
                    }
                },
                InSlotVisualKind::NegateGySeal => rsx! {
                    // Rotating arcane violet-crimson GY hex seal
                    g { class: "duel-anim-tuner-spin",
                        polygon {
                            points: "0,-20 17,-10 17,10 0,20 -17,10 -17,-10",
                            fill: "rgba(192, 132, 252, 0.14)",
                            stroke: "#C084FC",
                            "stroke-width": "1.8",
                            "stroke-dasharray": "6 3",
                        }
                    }
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "12",
                        fill: "rgba(244, 63, 94, 0.16)",
                        stroke: "#F43F5E",
                        "stroke-width": "2.0",
                        animate {
                            "attributeName": "r",
                            values: "10;14;10",
                            dur: "1.35s",
                            "repeatCount": "indefinite",
                        }
                    }
                    line {
                        x1: "-8",
                        y1: "8",
                        x2: "8",
                        y2: "-8",
                        stroke: "#FFE4E6",
                        "stroke-width": "2.4",
                        "stroke-linecap": "round",
                    }
                },
                InSlotVisualKind::NegateChainLink => rsx! {
                    // Chain Link node arcane shatter ring + negate X flash
                    g { class: "duel-anim-tuner-spin",
                        circle {
                            cx: "0",
                            cy: "0",
                            r: "16",
                            fill: "rgba(244, 63, 94, 0.14)",
                            stroke: "#A78BFA",
                            "stroke-width": "2.0",
                            "stroke-dasharray": "6 3",
                        }
                    }
                    g { class: "duel-anim-surge-pop",
                        path {
                            d: "M -8 -8 L 8 8 M 8 -8 L -8 8",
                            stroke: "#F43F5E",
                            "stroke-width": "3.0",
                            "stroke-linecap": "round",
                        }
                        path {
                            d: "M -7 -7 L 7 7 M 7 -7 L -7 7",
                            stroke: "#FFE4E6",
                            "stroke-width": "1.2",
                            "stroke-linecap": "round",
                        }
                    }
                },
                _ => rsx! {
                    // NegateOnBoard: snapping diagonal negate chains + crimson-violet seal
                    path {
                        class: "duel-anim-chain-snap",
                        d: "M -20 -24 L 20 24 M 20 -24 L -20 24",
                        fill: "none",
                        stroke: "#A78BFA",
                        "stroke-width": "2.4",
                        "stroke-dasharray": "5 3",
                        "stroke-linecap": "round",
                    }
                    circle {
                        cx: "0",
                        cy: "0",
                        r: "12",
                        fill: "#1B0B1E",
                        stroke: "#F43F5E",
                        "stroke-width": "2.0",
                        animate {
                            "attributeName": "r",
                            values: "10;14;10",
                            dur: "1.25s",
                            "repeatCount": "indefinite",
                        }
                    }
                    path {
                        d: "M -6 -6 L 6 6 M 6 -6 L -6 6",
                        stroke: "#FFE4E6",
                        "stroke-width": "2.2",
                        "stroke-linecap": "round",
                    }
                },
            }
        }
    }
}

/// Renders a dedicated Opponent (top-right) or Player (bottom-left) LP HUD Rail with animated
/// LP gauge bar, delta flash pill, and hexagonal damage-prevention shield when active.
fn render_lp_hud_svg(state: &LpHudState) -> Element {
    let hud = lp_hud_spec(state.side);
    let is_opp = state.side == BoardSide::Opponent;
    let dom_id = if is_opp {
        "opp-lp-hud"
    } else {
        "player-lp-hud"
    };
    let header_title = if is_opp { "OPPONENT LP" } else { "PLAYER LP" };
    let is_active = state.mood != LpHudMood::Idle;

    let (stroke_col, bar_col, delta_bg, delta_fg, mood_slug) = match state.mood {
        LpHudMood::Idle => (
            if is_opp { "#5B3256" } else { "#274463" },
            if is_opp { "#E11D48" } else { "#0284C7" },
            "#0F172A",
            "#94A3B8",
            "idle",
        ),
        LpHudMood::Burn | LpHudMood::DirectHit | LpHudMood::PierceHit => {
            ("#F43F5E", "#F43F5E", "#3B0A18", "#FDA4AF", "burn")
        }
        LpHudMood::Reflect => ("#C084FC", "#A855F7", "#2A1042", "#E9D5FF", "reflect"),
        LpHudMood::Heal => ("#10B981", "#10B981", "#052E23", "#6EE7B7", "heal"),
        LpHudMood::PayCost => ("#F59E0B", "#F59E0B", "#311C06", "#FDE68A", "pay"),
        LpHudMood::Shield => ("#22D3EE", "#06B6D4", "#082F49", "#67E8F9", "shield"),
        LpHudMood::DoubleHit => ("#FB923C", "#F97316", "#381605", "#FDBA74", "double"),
        LpHudMood::HalveHit => ("#818CF8", "#6366F1", "#1B1B4B", "#C7D2FE", "halve"),
    };

    let track_x = hud.x + 12;
    let track_y = hud.y + 42;
    let track_w = hud.w - 24;
    let track_h = 11;
    let fill_w = ((track_w as u32 * state.gauge_pct as u32) / 100) as i32;
    let delta_w = ((track_w as u32 * state.delta_pct as u32) / 100) as i32;
    let delta_x = match state.mood {
        LpHudMood::Heal => (track_x + track_w - delta_w).max(track_x),
        _ => (track_x + fill_w).min(track_x + track_w - delta_w),
    };
    let delta_chunk_fill = match state.mood {
        LpHudMood::Heal => "#34D399",
        LpHudMood::PayCost => "#FBBF24",
        LpHudMood::Reflect => "#C084FC",
        LpHudMood::DoubleHit => "#FB923C",
        LpHudMood::HalveHit => "#818CF8",
        _ => "#FB7185",
    };

    rsx! {
        g {
            id: "{dom_id}",
            class: if is_active { "lp-hud-rail lp-hud-active" } else { "lp-hud-rail" },
            "data-lp-side": "{state.side.id_prefix()}",
            "data-lp-mood": "{mood_slug}",
            "data-lp-delta": "{state.delta_label.as_deref().unwrap_or(\"\")}",

            // Rail Panel Body
            rect {
                x: "{hud.x}",
                y: "{hud.y}",
                width: "{hud.w}",
                height: "{hud.h}",
                rx: "8",
                fill: if is_opp { "rgba(24, 14, 32, 0.92)" } else { "rgba(11, 22, 40, 0.92)" },
                stroke: "{stroke_col}",
                "stroke-width": if is_active { "2.2" } else { "1.3" },
            }
            // Rim Header Strip
            rect {
                x: "{hud.x + 1}",
                y: "{hud.y + 1}",
                width: "{hud.w - 2}",
                height: "17",
                rx: "6",
                fill: "rgba(6, 10, 20, 0.85)",
                stroke: "none",
            }
            // Heart / Life-Meter Emblem
            circle {
                cx: "{hud.x + 13}",
                cy: "{hud.y + 10}",
                r: "4",
                fill: "{bar_col}",
            }
            text {
                x: "{hud.x + 22}",
                y: "{hud.y + 13}",
                "text-anchor": "start",
                fill: if is_opp { "#FCE7F3" } else { "#E0F2FE" },
                "font-size": "8",
                "font-weight": "800",
                "letter-spacing": "0.05em",
                "{header_title}"
            }

            // Baseline 8000 LP Readout
            text {
                x: "{hud.x + 12}",
                y: "{hud.y + 34}",
                "text-anchor": "start",
                fill: if is_active { "#F8FAFC" } else { "#CBD5E1" },
                "font-size": "13",
                "font-family": "monospace",
                "font-weight": "800",
                "8000"
            }
            text {
                x: "{hud.x + 50}",
                y: "{hud.y + 34}",
                "text-anchor": "start",
                fill: "#64748B",
                "font-size": "7.5",
                "font-weight": "700",
                "LP"
            }

            // Active Delta / Status Pill
            if let Some(delta_txt) = state.delta_label.as_deref() {
                {
                    let char_len = delta_txt.chars().count() as i32;
                    let pw = (char_len * 6 + 12).clamp(44, 84);
                    let px = hud.x + hud.w - pw - 8;
                    let py = hud.y + 21;
                    rsx! {
                        rect {
                            x: "{px}",
                            y: "{py}",
                            width: "{pw}",
                            height: "16",
                            rx: "4",
                            fill: "{delta_bg}",
                            stroke: "{stroke_col}",
                            "stroke-width": "1.2",
                        }
                        text {
                            x: "{px + pw / 2}",
                            y: "{py + 11}",
                            "text-anchor": "middle",
                            fill: "{delta_fg}",
                            "font-size": "8.2",
                            "font-family": "monospace",
                            "font-weight": "800",
                            "{delta_txt}"
                        }
                    }
                }
            }

            // Segmented LP Gauge Track & Animated Delta Bar
            rect {
                x: "{track_x}",
                y: "{track_y}",
                width: "{track_w}",
                height: "{track_h}",
                rx: "3.5",
                fill: "rgba(15, 23, 42, 0.95)",
                stroke: "rgba(71, 85, 105, 0.65)",
                "stroke-width": "1",
            }
            if fill_w > 0 {
                rect {
                    x: "{track_x + 1}",
                    y: "{track_y + 1}",
                    width: "{(fill_w - 2).max(2)}",
                    height: "{track_h - 2}",
                    rx: "2.5",
                    fill: "{bar_col}",
                    "fill-opacity": if is_active { "0.92" } else { "0.62" },
                }
            }
            if is_active && delta_w > 0 {
                rect {
                    class: "duel-anim-delta-pulse",
                    x: "{delta_x}",
                    y: "{track_y + 1}",
                    width: "{delta_w.max(4)}",
                    height: "{track_h - 2}",
                    rx: "2.5",
                    fill: "{delta_chunk_fill}",
                    opacity: "0.85",
                }
            }

            // Shimmering Hexagonal Energy Barrier Overlay for PreventDamage (`0 DMG`)
            if state.mood == LpHudMood::Shield {
                g { class: "duel-anim-shield-pulse",
                    polygon {
                        points: "{hud.x + 6},{hud.cy} {hud.x + 28},{hud.y + 4} {hud.x + hud.w - 28},{hud.y + 4} {hud.x + hud.w - 6},{hud.cy} {hud.x + hud.w - 28},{hud.y + hud.h - 4} {hud.x + 28},{hud.y + hud.h - 4}",
                        fill: "rgba(34, 211, 238, 0.14)",
                        stroke: "#22D3EE",
                        "stroke-width": "1.8",
                        "stroke-dasharray": "6 3",
                    }
                    // Deflected incoming damage sparks bouncing off the hexagonal shield
                    g { class: "duel-kinetic-layer",
                        circle {
                            r: "3.2",
                            fill: "#FB7185",
                            stroke: "#FEF08A",
                            "stroke-width": "0.8",
                            animateMotion {
                                dur: "1.05s",
                                "repeatCount": "indefinite",
                                path: if is_opp {
                                    format!("M {} {} L {} {} L {} {}", hud.cx - 30, hud.y + hud.h + 20, hud.cx - 10, hud.y + hud.h, hud.cx - 44, hud.y + hud.h + 11)
                                } else {
                                    format!("M {} {} L {} {} L {} {}", hud.cx + 30, hud.y - 20, hud.cx + 10, hud.y, hud.cx + 44, hud.y - 11)
                                },
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;1;0",
                                dur: "1.05s",
                                "repeatCount": "indefinite",
                            }
                        }
                        circle {
                            r: "2.8",
                            fill: "#F43F5E",
                            animateMotion {
                                dur: "1.05s",
                                begin: "-0.6s",
                                "repeatCount": "indefinite",
                                path: if is_opp {
                                    format!("M {} {} L {} {} L {} {}", hud.cx + 28, hud.y + hud.h + 20, hud.cx + 12, hud.y + hud.h, hud.cx + 44, hud.y + hud.h + 10)
                                } else {
                                    format!("M {} {} L {} {} L {} {}", hud.cx - 28, hud.y - 20, hud.cx - 12, hud.y, hud.cx - 44, hud.y - 10)
                                },
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0;1;1;0",
                                dur: "1.05s",
                                begin: "-0.6s",
                                "repeatCount": "indefinite",
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Renders living SVG trajectory animations for Burn, Heal, Pay LP, Damage Reflection,
/// Direct Attack, Piercing Damage, Prevent Damage, Double Damage, and Halve Damage.
fn render_lp_trajectory_svg(traj: &LpTrajectoryOverlay) -> Element {
    let burn_orb_dur = if traj.kind == LpOverlayVisualKind::Reflect {
        "1.3s"
    } else {
        "1.1s"
    };
    let burn_trail_begin = if traj.kind == LpOverlayVisualKind::Reflect {
        "-1.16s"
    } else {
        "-0.96s"
    };
    let heal_delays = ["0s", "-0.77s", "-0.39s"];
    let pay_delays = ["0s", "-0.58s"];
    let marker_url = match traj.kind {
        LpOverlayVisualKind::Burn | LpOverlayVisualKind::PiercingDamage => "url(#arrow-burn)",
        LpOverlayVisualKind::Heal => "url(#arrow-heal)",
        LpOverlayVisualKind::PayCost => "url(#arrow-cost)",
        LpOverlayVisualKind::Reflect => "url(#arrow-reflect)",
        LpOverlayVisualKind::DirectAttack => "url(#arrow-effect)",
        LpOverlayVisualKind::DoubleDamage => "url(#arrow-double)",
        LpOverlayVisualKind::HalveDamage => "url(#arrow-halve)",
        LpOverlayVisualKind::PreventDamage => "",
    };

    let stroke_w = match traj.kind {
        LpOverlayVisualKind::DoubleDamage => "4.4",
        LpOverlayVisualKind::HalveDamage => "2.4",
        _ => "3.2",
    };

    rsx! {
        g { key: "{traj.key}", class: "lp-trajectory-group",
            // Main trajectory path (omitted for pure PreventDamage shield)
            if !traj.d_path.is_empty() {
                path {
                    d: "{traj.d_path}",
                    fill: "none",
                    stroke: "rgba(7, 11, 20, 0.85)",
                    "stroke-width": "6.5",
                    "stroke-linecap": "round",
                }
                path {
                    d: "{traj.d_path}",
                    fill: "none",
                    stroke: "{traj.stroke_color}",
                    "stroke-width": "{stroke_w}",
                    "stroke-dasharray": if matches!(traj.kind, LpOverlayVisualKind::PayCost | LpOverlayVisualKind::Heal) { "5 4" } else { "none" },
                    "stroke-linecap": "round",
                    "marker-end": "{marker_url}",
                }
            }

            // Shimmering Mirror Barrier for Damage Reflection (Dimension Wall, Mikanko)
            if let Some((mx, my)) = traj.mirror_pt {
                g { class: "lp-mirror-barrier",
                    line {
                        class: "duel-anim-mirror-shimmer",
                        x1: "{mx - 24}",
                        y1: "{my + 12}",
                        x2: "{mx + 24}",
                        y2: "{my - 12}",
                        stroke: "#E0F2FE",
                        "stroke-width": "5",
                        "stroke-linecap": "round",
                        "stroke-opacity": "0.85",
                    }
                    line {
                        x1: "{mx - 24}",
                        y1: "{my + 12}",
                        x2: "{mx + 24}",
                        y2: "{my - 12}",
                        stroke: "#38BDF8",
                        "stroke-width": "2",
                        "stroke-linecap": "round",
                    }
                    circle {
                        class: "duel-kinetic-layer",
                        cx: "{mx}",
                        cy: "{my}",
                        r: "5",
                        fill: "none",
                        stroke: "#E9D5FF",
                        "stroke-width": "1.8",
                        animate {
                            "attributeName": "r",
                            values: "3;15;3",
                            dur: "1.3s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.95;0;0.95",
                            dur: "1.3s",
                            "repeatCount": "indefinite",
                        }
                    }
                }
            }

            // Horizontal DEF-Position Monster Card + Shatter Burst for PiercingDamage
            if let Some((px, py)) = traj.pierce_def_pt {
                g { class: "lp-pierce-def-slot",
                    rect {
                        x: "{px - 22}",
                        y: "{py - 14}",
                        width: "44",
                        height: "28",
                        rx: "3",
                        fill: "rgba(30, 41, 59, 0.92)",
                        stroke: "#FDA4AF",
                        "stroke-width": "1.5",
                    }
                    text {
                        x: "{px}",
                        y: "{py + 3}",
                        "text-anchor": "middle",
                        fill: "#FECDD3",
                        "font-size": "7.5",
                        "font-weight": "800",
                        "DEF"
                    }
                    // Shatter cross lines & burst ring
                    line {
                        x1: "{px - 10}",
                        y1: "{py - 10}",
                        x2: "{px + 10}",
                        y2: "{py + 10}",
                        stroke: "#FEF08A",
                        "stroke-width": "1.6",
                    }
                    line {
                        x1: "{px + 10}",
                        y1: "{py - 10}",
                        x2: "{px - 10}",
                        y2: "{py + 10}",
                        stroke: "#FEF08A",
                        "stroke-width": "1.6",
                    }
                    circle {
                        class: "duel-kinetic-layer",
                        cx: "{px}",
                        cy: "{py}",
                        r: "6",
                        fill: "none",
                        stroke: "#F43F5E",
                        "stroke-width": "2",
                        animate {
                            "attributeName": "r",
                            values: "4;20;4",
                            dur: "1.1s",
                            "repeatCount": "indefinite",
                        }
                        animate {
                            "attributeName": "opacity",
                            values: "0.95;0;0.95",
                            dur: "1.1s",
                            "repeatCount": "indefinite",
                        }
                    }
                }
            }

            // Multiplier Surge (`×2`) or Dampening Ring (`÷2`) at Combat Midpoint
            if let Some((mx, my)) = traj.modifier_pt {
                {
                    let label = if traj.kind == LpOverlayVisualKind::DoubleDamage {
                        "×2"
                    } else {
                        "÷2"
                    };
                    rsx! {
                        g { class: "lp-damage-mod-ring",
                            circle {
                                cx: "{mx}",
                                cy: "{my}",
                                r: "14",
                                fill: "#0B1120",
                                stroke: "{traj.stroke_color}",
                                "stroke-width": "2",
                            }
                            circle {
                                class: "duel-kinetic-layer",
                                cx: "{mx}",
                                cy: "{my}",
                                r: "14",
                                fill: "none",
                                stroke: "{traj.stroke_color}",
                                "stroke-width": "1.5",
                                animate {
                                    "attributeName": "r",
                                    values: if traj.kind == LpOverlayVisualKind::DoubleDamage { "14;24;14" } else { "22;12;22" },
                                    dur: "1.15s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0.9;0.1;0.9",
                                    dur: "1.15s",
                                    "repeatCount": "indefinite",
                                }
                            }
                            text {
                                x: "{mx}",
                                y: "{my + 4}",
                                "text-anchor": "middle",
                                fill: "#F8FAFC",
                                "font-size": "9.5",
                                "font-family": "monospace",
                                "font-weight": "800",
                                "{label}"
                            }
                        }
                    }
                }
            }

            // Living Kinetic Projectiles & Impact Shockwaves
            if !traj.d_path.is_empty() {
                g { class: "duel-kinetic-layer",
                    match traj.kind {
                        LpOverlayVisualKind::Burn | LpOverlayVisualKind::Reflect => rsx! {
                            // Fireball / Ricochet Plasma Bolt + Trailing Ember
                            g {
                                circle { r: "10", fill: "url(#burn-orb-grad)" }
                                circle { r: "4.5", fill: "#FEF08A", stroke: "{traj.stroke_color}", "stroke-width": "1.4" }
                                animateMotion {
                                    dur: "{burn_orb_dur}",
                                    "repeatCount": "indefinite",
                                    path: "{traj.d_path}",
                                }
                            }
                            circle {
                                r: "3.2",
                                fill: "{traj.stroke_color}",
                                opacity: "0.78",
                                animateMotion {
                                    dur: "{burn_orb_dur}",
                                    begin: "{burn_trail_begin}",
                                    "repeatCount": "indefinite",
                                    path: "{traj.d_path}",
                                }
                            }
                            // Impact Shockwave Ring at Target LP Bar
                            circle {
                                cx: "{traj.impact_x}",
                                cy: "{traj.impact_y}",
                                r: "6",
                                fill: "none",
                                stroke: "{traj.stroke_color}",
                                "stroke-width": "2.2",
                                animate {
                                    "attributeName": "r",
                                    values: "4;22;4",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0.95;0;0.95",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        },
                        LpOverlayVisualKind::Heal => rsx! {
                            // 3 Staggered Rising Emerald Heal Motes (`+` sparkle)
                            for (idx, delay) in heal_delays.iter().enumerate() {
                                g { key: "heal-mote-{idx}",
                                    circle { r: "5.5", fill: "rgba(16, 185, 129, 0.28)", stroke: "#34D399", "stroke-width": "1.2" }
                                    line { x1: "-3", y1: "0", x2: "3", y2: "0", stroke: "#ECFDF5", "stroke-width": "1.5" }
                                    line { x1: "0", y1: "-3", x2: "0", y2: "3", stroke: "#ECFDF5", "stroke-width": "1.5" }
                                    animateMotion {
                                        dur: "1.15s",
                                        begin: "{delay}",
                                        "repeatCount": "indefinite",
                                        path: "{traj.d_path}",
                                    }
                                }
                            }
                            circle {
                                cx: "{traj.impact_x}",
                                cy: "{traj.impact_y}",
                                r: "8",
                                fill: "none",
                                stroke: "#34D399",
                                "stroke-width": "1.8",
                                animate {
                                    "attributeName": "r",
                                    values: "5;19;5",
                                    dur: "1.25s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0.85;0;0.85",
                                    dur: "1.25s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        },
                        LpOverlayVisualKind::PayCost => rsx! {
                            // Amber Energy Siphon Orbs Draining OUT of LP Bar
                            for (idx, delay) in pay_delays.iter().enumerate() {
                                circle {
                                    key: "pay-orb-{idx}",
                                    r: "4.6",
                                    fill: "#FDE68A",
                                    stroke: "#F59E0B",
                                    "stroke-width": "1.5",
                                    animateMotion {
                                        dur: "1.15s",
                                        begin: "{delay}",
                                        "repeatCount": "indefinite",
                                        path: "{traj.d_path}",
                                    }
                                }
                            }
                            circle {
                                cx: "{traj.impact_x}",
                                cy: "{traj.impact_y}",
                                r: "6",
                                fill: "none",
                                stroke: "#F59E0B",
                                "stroke-width": "1.8",
                                animate {
                                    "attributeName": "r",
                                    values: "16;4;16",
                                    dur: "1.15s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0.2;0.9;0.2",
                                    dur: "1.15s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        },
                        LpOverlayVisualKind::DirectAttack
                        | LpOverlayVisualKind::PiercingDamage
                        | LpOverlayVisualKind::DoubleDamage
                        | LpOverlayVisualKind::HalveDamage => rsx! {
                            // Combat Lance / Spearhead Streaking Along Path into LP
                            polygon {
                                points: "11,0 -7,-6 -3,0 -7,6",
                                fill: "#FEF08A",
                                stroke: "{traj.stroke_color}",
                                "stroke-width": "1.4",
                                animateMotion {
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                    rotate: "auto",
                                    path: "{traj.d_path}",
                                }
                            }
                            circle {
                                cx: "{traj.impact_x}",
                                cy: "{traj.impact_y}",
                                r: "5",
                                fill: "none",
                                stroke: "{traj.stroke_color}",
                                "stroke-width": "2.2",
                                animate {
                                    "attributeName": "r",
                                    values: "4;21;4",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                                animate {
                                    "attributeName": "opacity",
                                    values: "0.95;0;0.95",
                                    dur: "1.1s",
                                    "repeatCount": "indefinite",
                                }
                            }
                        },
                        LpOverlayVisualKind::PreventDamage => rsx! {},
                    }
                }
            }
        }
    }
}

/// Renders a single floating LP trajectory mechanic pill badge inside the top-most
/// `#board-lp-badge-layer` so sibling trajectory paths/halos never paint over badge text.
fn render_lp_trajectory_badge_svg(traj: &LpTrajectoryOverlay) -> Element {
    rsx! {
        g {
            key: "{traj.key}-badge",
            class: "lp-trajectory-badge",
            rect {
                x: "{traj.badge_x - traj.badge_w / 2}",
                y: "{traj.badge_y - 9}",
                width: "{traj.badge_w}",
                height: "18",
                rx: "4",
                fill: "#0B1120",
                stroke: "{traj.stroke_color}",
                "stroke-width": "1.3",
            }
            text {
                x: "{traj.badge_x}",
                y: "{traj.badge_y + 3}",
                "text-anchor": "middle",
                fill: "#F8FAFC",
                "font-size": "8.5",
                "font-weight": "800",
                "{traj.badge_text}"
            }
        }
    }
}

/// Renders the Center-Stage Tabletop Overlay Widget (Coin Toss, Dice Roll, Card/Property
/// Declaration Seal, or Radiant Alternate Win Condition Sunburst / Countdown Ring).
fn render_center_stage_svg(cs: &CenterStageOverlay) -> Element {
    let r = cs.rect;
    let cx = cs.cx;
    let cy = cs.cy;
    let kind_slug = match cs.kind {
        CenterStageWidgetKind::CoinToss => "coin-toss",
        CenterStageWidgetKind::DiceRoll => "dice-roll",
        CenterStageWidgetKind::Declaration(_) => "declare",
        CenterStageWidgetKind::WinDuel {
            winner: BoardSide::Opponent,
            ..
        } => "opp-win-duel",
        CenterStageWidgetKind::WinDuel {
            winner: BoardSide::Player,
            ..
        } => "win-duel",
    };

    rsx! {
        g {
            id: "center-stage-widget",
            class: "center-stage-widget",
            "data-widget-kind": "{kind_slug}",

            // Dark Glassmorphic Center-Stage Frame
            rect {
                x: "{r.x}",
                y: "{r.y}",
                width: "{r.w}",
                height: "{r.h}",
                rx: "8",
                fill: "#0C1327",
                stroke: "{cs.accent_color}",
                "stroke-width": "1.9",
            }
            // Top Header Strip
            rect {
                x: "{r.x + 1}",
                y: "{r.y + 1}",
                width: "{r.w - 2}",
                height: "15",
                rx: "6",
                fill: "rgba(15, 23, 42, 0.94)",
                stroke: "none",
            }
            text {
                x: "{cx}",
                y: "{r.y + 12}",
                "text-anchor": "middle",
                fill: "{cs.accent_color}",
                "font-size": "7.4",
                "font-weight": "800",
                "letter-spacing": "0.08em",
                "{cs.title}"
            }

            // Mechanic-Specific Living Tabletop SVG Animation
            match cs.kind {
                CenterStageWidgetKind::CoinToss => rsx! {
                    g {
                        circle {
                            cx: "{cx}",
                            cy: "{cy + 1}",
                            r: "22",
                            fill: "none",
                            stroke: "rgba(251, 191, 36, 0.35)",
                            "stroke-width": "1.1",
                            "stroke-dasharray": "4 3",
                        }
                        g { class: "duel-anim-coin-flip",
                            circle {
                                cx: "{cx}",
                                cy: "{cy + 1}",
                                r: "16",
                                fill: "#D97706",
                                stroke: "#FEF08A",
                                "stroke-width": "2.2",
                            }
                            circle {
                                cx: "{cx}",
                                cy: "{cy + 1}",
                                r: "11.5",
                                fill: "none",
                                stroke: "#FDE68A",
                                "stroke-width": "1",
                                "stroke-dasharray": "2 2",
                            }
                            text {
                                x: "{cx}",
                                y: "{cy + 5}",
                                "text-anchor": "middle",
                                fill: "#FFFBEB",
                                "font-size": "10",
                                "font-weight": "900",
                                "H/T"
                            }
                        }
                    }
                },
                CenterStageWidgetKind::DiceRoll => rsx! {
                    g {
                        circle {
                            cx: "{cx}",
                            cy: "{cy + 1}",
                            r: "22",
                            fill: "none",
                            stroke: "rgba(129, 140, 248, 0.35)",
                            "stroke-width": "1.1",
                            "stroke-dasharray": "4 3",
                        }
                        g { class: "duel-anim-die-tumble",
                            rect {
                                x: "{cx - 14}",
                                y: "{cy - 13}",
                                width: "28",
                                height: "28",
                                rx: "5.5",
                                fill: "#1E1B4B",
                                stroke: "#A5B4FC",
                                "stroke-width": "2",
                            }
                            // 5-pip die face
                            circle { cx: "{cx - 7}", cy: "{cy - 6}", r: "2.3", fill: "#F8FAFC" }
                            circle { cx: "{cx + 7}", cy: "{cy - 6}", r: "2.3", fill: "#F8FAFC" }
                            circle { cx: "{cx}", cy: "{cy + 1}", r: "2.3", fill: "#818CF8" }
                            circle { cx: "{cx - 7}", cy: "{cy + 8}", r: "2.3", fill: "#F8FAFC" }
                            circle { cx: "{cx + 7}", cy: "{cy + 8}", r: "2.3", fill: "#F8FAFC" }
                        }
                    }
                },
                CenterStageWidgetKind::Declaration(_) => rsx! {
                    g {
                        // Expanding Concentric Decree Ripple Waves
                        circle {
                            class: "duel-kinetic-layer",
                            cx: "{cx}",
                            cy: "{cy + 1}",
                            r: "10",
                            fill: "none",
                            stroke: "#C084FC",
                            "stroke-width": "1.8",
                            animate {
                                "attributeName": "r",
                                values: "8;26",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0.9;0",
                                dur: "1.4s",
                                "repeatCount": "indefinite",
                            }
                        }
                        circle {
                            class: "duel-kinetic-layer",
                            cx: "{cx}",
                            cy: "{cy + 1}",
                            r: "10",
                            fill: "none",
                            stroke: "#E9D5FF",
                            "stroke-width": "1.4",
                            animate {
                                "attributeName": "r",
                                values: "8;26",
                                dur: "1.4s",
                                begin: "-0.7s",
                                "repeatCount": "indefinite",
                            }
                            animate {
                                "attributeName": "opacity",
                                values: "0.85;0",
                                dur: "1.4s",
                                begin: "-0.7s",
                                "repeatCount": "indefinite",
                            }
                        }
                        // Proclamation Seal Stamp
                        polygon {
                            points: "{cx},{cy - 15} {cx + 14},{cy - 7} {cx + 14},{cy + 9} {cx},{cy + 17} {cx - 14},{cy + 9} {cx - 14},{cy - 7}",
                            fill: "rgba(88, 28, 135, 0.72)",
                            stroke: "#E9D5FF",
                            "stroke-width": "1.7",
                        }
                        text {
                            x: "{cx}",
                            y: "{cy + 5}",
                            "text-anchor": "middle",
                            fill: "#FAF5FF",
                            "font-size": "11",
                            "font-weight": "900",
                            "§"
                        }
                    }
                },
                CenterStageWidgetKind::WinDuel {
                    turn_countdown,
                    winner,
                } => {
                    let is_opp = winner == BoardSide::Opponent;
                    let grad_url = if is_opp {
                        "url(#opp-victory-sun-grad)"
                    } else {
                        "url(#victory-sun-grad)"
                    };
                    let ray_primary = if is_opp { "#FDA4AF" } else { "#FDE047" };
                    let ray_secondary = if is_opp { "#E11D48" } else { "#F59E0B" };
                    let ring_bg = if is_opp { "#240812" } else { "#1C1404" };
                    let ring_track = if is_opp {
                        "rgba(251, 113, 133, 0.35)"
                    } else {
                        "rgba(250, 204, 21, 0.32)"
                    };
                    let ring_stroke = if is_opp { "#FB7185" } else { "#FACC15" };
                    let text_fill = if is_opp { "#FFE4E6" } else { "#FEF08A" };
                    let emblem_fill = if is_opp { "#FDA4AF" } else { "#FEF08A" };
                    let emblem_stroke = if is_opp { "#BE123C" } else { "#D97706" };
                    rsx! {
                        g {
                            circle {
                                cx: "{cx}",
                                cy: "{cy + 1}",
                                r: "26",
                                fill: "{grad_url}",
                            }
                            // Rotating 8-Ray Sunburst (Golden for Player Win, Crimson for Opponent Win)
                            g { class: "duel-anim-sunburst-spin",
                                line { x1: "{cx}", y1: "{cy - 21}", x2: "{cx}", y2: "{cy + 23}", stroke: "{ray_primary}", "stroke-width": "1.8", "stroke-opacity": "0.8" }
                                line { x1: "{cx - 22}", y1: "{cy + 1}", x2: "{cx + 22}", y2: "{cy + 1}", stroke: "{ray_primary}", "stroke-width": "1.8", "stroke-opacity": "0.8" }
                                line { x1: "{cx - 15}", y1: "{cy - 14}", x2: "{cx + 15}", y2: "{cy + 16}", stroke: "{ray_secondary}", "stroke-width": "1.5", "stroke-opacity": "0.75" }
                                line { x1: "{cx + 15}", y1: "{cy - 14}", x2: "{cx - 15}", y2: "{cy + 16}", stroke: "{ray_secondary}", "stroke-width": "1.5", "stroke-opacity": "0.75" }
                            }
                            if let Some(turns) = turn_countdown {
                                circle {
                                    cx: "{cx}",
                                    cy: "{cy + 1}",
                                    r: "14",
                                    fill: "{ring_bg}",
                                    stroke: "{ring_track}",
                                    "stroke-width": "2.2",
                                }
                                circle {
                                    class: "duel-anim-countdown-ring",
                                    cx: "{cx}",
                                    cy: "{cy + 1}",
                                    r: "14",
                                    fill: "none",
                                    stroke: "{ring_stroke}",
                                    "stroke-width": "2.2",
                                    "stroke-dasharray": "88",
                                    "stroke-dashoffset": "0",
                                }
                                text {
                                    x: "{cx}",
                                    y: "{cy + 5}",
                                    "text-anchor": "middle",
                                    fill: "{text_fill}",
                                    "font-size": "11.5",
                                    "font-family": "monospace",
                                    "font-weight": "900",
                                    "{turns}"
                                }
                            } else {
                                // Radiant Star Emblem (Gold for Player Win, Crimson for Opponent Win)
                                polygon {
                                    points: "{cx},{cy - 13} {cx + 4},{cy - 3} {cx + 14},{cy - 3} {cx + 6},{cy + 3} {cx + 9},{cy + 13} {cx},{cy + 7} {cx - 9},{cy + 13} {cx - 6},{cy + 3} {cx - 14},{cy - 3} {cx - 4},{cy - 3}",
                                    fill: "{emblem_fill}",
                                    stroke: "{emblem_stroke}",
                                    "stroke-width": "1.4",
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Caption Strip
            rect {
                x: "{r.x + 2}",
                y: "{r.y + r.h - 17}",
                width: "{r.w - 4}",
                height: "15",
                rx: "5",
                fill: "rgba(12, 19, 39, 0.94)",
                stroke: "none",
            }
            text {
                x: "{cx}",
                y: "{r.y + r.h - 6}",
                "text-anchor": "middle",
                fill: "#F8FAFC",
                "font-size": "7.2",
                "font-weight": "800",
                "letter-spacing": "0.04em",
                "{cs.subtitle}"
            }
        }
    }
}

/// Computes the skip-over jump arc horizontal span `(from_x, to_x)` and SVG path `d` for
/// `PHASE_STRIP_HUD`, if a phase skip, whole-turn skip, or End Battle Phase is active.
fn compute_phase_strip_jump_arc(ps: &PhaseStripState) -> Option<(i32, i32, String)> {
    let hud = PHASE_STRIP_HUD;
    if ps.skips_whole_turn {
        let from_x = phase_pill_cx(DuelPhase::Draw);
        let to_x = phase_pill_cx(DuelPhase::End);
        Some((
            from_x,
            to_x,
            format!("M {from_x} 638 Q {} 614 {to_x} 638", hud.cx),
        ))
    } else if let Some(skip_p) = ps.skipped_phase {
        let idx = skip_p.index();
        let from_x = if idx > 0 {
            phase_pill_cx(DuelPhase::ALL[idx - 1])
        } else {
            hud.x + 8
        };
        let to_x = if idx + 1 < 6 {
            phase_pill_cx(DuelPhase::ALL[idx + 1])
        } else {
            hud.x + hud.w - 8
        };
        let mid_x = (from_x + to_x) / 2;
        Some((
            from_x,
            to_x,
            format!("M {from_x} 638 Q {mid_x} 615 {to_x} 638"),
        ))
    } else if ps.ends_battle_phase {
        // Ending the Battle Phase advances directly to Main Phase 2 (`MP2`), never skipping `MP2` to `EP`.
        let bp_x = phase_pill_cx(DuelPhase::Battle);
        let mp2_x = phase_pill_cx(DuelPhase::Main2);
        let mid_x = (bp_x + mp2_x) / 2;
        Some((
            bp_x,
            mp2_x,
            format!("M {bp_x} 638 Q {mid_x} 615 {mp2_x} 638"),
        ))
    } else {
        None
    }
}

/// Resolves the delayed-resolution clock center `(cx, cy)` and whether it docks inside the
/// right edge of the header strip to avoid colliding with an active skip-over jump arc.
fn compute_phase_strip_clock_pos(ps: &PhaseStripState, phase: DuelPhase) -> (i32, i32, bool) {
    let hud = PHASE_STRIP_HUD;
    let px_center = phase_pill_cx(phase);
    let collides_with_arc = compute_phase_strip_jump_arc(ps)
        .is_some_and(|(ax0, ax1, _)| px_center >= ax0 - 12 && px_center <= ax1 + 12);
    if collides_with_arc {
        (hud.x + hud.w - 11, hud.y + 9, true)
    } else {
        (px_center, 627, false)
    }
}

/// Renders the compact 6-phase Turn / Phase Strip (`DP · SP · MP1 · BP · MP2 · EP`) with
/// animated skip-over jump arcs (`SkipPhaseOrTurn` / `EndBattlePhase`) and pulsing delayed
/// resolution clock markers (`Standby Phase` / `End Phase`).
fn render_phase_strip_svg(ps: &PhaseStripState) -> Element {
    let hud = PHASE_STRIP_HUD;
    let is_skip_or_end = ps.skipped_phase.is_some()
        || ps.skips_whole_turn
        || ps.ends_battle_phase
        || ps.affected_players.is_some();
    let stroke_col = if is_skip_or_end {
        "#FB7185"
    } else if ps.delayed_phase.is_some() {
        "#F59E0B"
    } else {
        "#274463"
    };
    let header_txt = if ps.header_label.is_empty() {
        "TURN PHASES"
    } else {
        ps.header_label.as_str()
    };

    let jump_arc_path = compute_phase_strip_jump_arc(ps).map(|(_, _, d)| d);
    let header_clock_docked = ps
        .delayed_phase
        .is_some_and(|dp| compute_phase_strip_clock_pos(ps, dp).2);
    let header_text_x = if header_clock_docked {
        hud.cx - 8
    } else {
        hud.cx
    };

    rsx! {
        g {
            id: "turn-phase-strip",
            class: if ps.active { "turn-phase-strip phase-strip-active" } else { "turn-phase-strip" },
            "data-phase-active": "{ps.active}",
            "data-phase-header": "{header_txt}",

            // Strip Frame
            rect {
                x: "{hud.x}",
                y: "{hud.y}",
                width: "{hud.w}",
                height: "{hud.h}",
                rx: "8",
                fill: "rgba(11, 20, 36, 0.92)",
                stroke: "{stroke_col}",
                "stroke-width": if ps.active { "2" } else { "1.3" },
            }
            rect {
                x: "{hud.x + 1}",
                y: "{hud.y + 1}",
                width: "{hud.w - 2}",
                height: "16",
                rx: "6",
                fill: "rgba(6, 10, 20, 0.85)",
                stroke: "none",
            }
            text {
                x: "{header_text_x}",
                y: "{hud.y + 12}",
                "text-anchor": "middle",
                fill: if is_skip_or_end { "#FDA4AF" } else if ps.delayed_phase.is_some() { "#FDE68A" } else { "#94A3B8" },
                "font-size": "7.5",
                "font-weight": "800",
                "letter-spacing": "0.06em",
                "{header_txt}"
            }

            // 6 Phase Pills: DP · SP · MP1 · BP · MP2 · EP
            for phase in DuelPhase::ALL {
                {
                    let px_center = phase_pill_cx(phase);
                    let px = px_center - 13;
                    let py = 639;
                    let is_skipped = ps.skips_whole_turn || ps.skipped_phase == Some(phase);
                    let is_ended_bp = ps.ends_battle_phase && phase == DuelPhase::Battle;
                    let is_delayed = ps.delayed_phase == Some(phase);
                    let (clock_cx, clock_cy, clock_docked) = compute_phase_strip_clock_pos(ps, phase);
                    let clock_r = if clock_docked { "5.2" } else { "6.5" };
                    let clock_pulse_vals = if clock_docked { "5;7.8;5" } else { "6;11;6" };
                    let clock_hour_x2 = if clock_docked {
                        format!("{:.1}", f64::from(clock_cx) + 2.2)
                    } else {
                        format!("{}", clock_cx + 3)
                    };
                    let clock_min_y2 = if clock_docked {
                        format!("{:.1}", f64::from(clock_cy) - 3.4)
                    } else {
                        format!("{:.1}", f64::from(clock_cy) - 4.5)
                    };
                    let (pill_fill, pill_stroke, pill_text) = if is_skipped || is_ended_bp {
                        ("#3B0A18", "#FB7185", "#FDA4AF")
                    } else if is_delayed {
                        ("#311C06", "#F59E0B", "#FDE68A")
                    } else {
                        ("rgba(15, 23, 42, 0.88)", "#334155", "#94A3B8")
                    };
                    rsx! {
                        g { key: "phase-pill-{phase.short_label()}",
                            rect {
                                x: "{px}",
                                y: "{py}",
                                width: "26",
                                height: "20",
                                rx: "3.5",
                                fill: "{pill_fill}",
                                stroke: "{pill_stroke}",
                                "stroke-width": if is_skipped || is_ended_bp || is_delayed { "1.5" } else { "1" },
                            }
                            text {
                                x: "{px_center}",
                                y: "{py + 13}",
                                "text-anchor": "middle",
                                fill: "{pill_text}",
                                "font-size": "7.2",
                                "font-family": "monospace",
                                "font-weight": "800",
                                "{phase.short_label()}"
                            }
                            // Crimson X Slash Over Skipped Phase
                            if is_skipped {
                                line {
                                    x1: "{px + 4}",
                                    y1: "{py + 3}",
                                    x2: "{px + 22}",
                                    y2: "{py + 17}",
                                    stroke: "#F43F5E",
                                    "stroke-width": "1.6",
                                    "stroke-opacity": "0.85",
                                }
                                line {
                                    x1: "{px + 22}",
                                    y1: "{py + 3}",
                                    x2: "{px + 4}",
                                    y2: "{py + 17}",
                                    stroke: "#F43F5E",
                                    "stroke-width": "1.6",
                                    "stroke-opacity": "0.85",
                                }
                            }
                            // End Battle Phase Stop-Gate Bar
                            if is_ended_bp {
                                line {
                                    x1: "{px + 26}",
                                    y1: "{py - 3}",
                                    x2: "{px + 26}",
                                    y2: "{py + 22}",
                                    stroke: "#F43F5E",
                                    "stroke-width": "2.4",
                                    "stroke-linecap": "round",
                                }
                            }
                            // Pulsing Delayed Resolution Clock Marker (docks in header corner when a skip arc crosses this pill)
                            if is_delayed {
                                g { class: "phase-delayed-clock",
                                    circle {
                                        class: "duel-kinetic-layer",
                                        cx: "{clock_cx}",
                                        cy: "{clock_cy}",
                                        r: "{clock_r}",
                                        fill: "none",
                                        stroke: "#F59E0B",
                                        "stroke-width": "1.1",
                                        animate {
                                            "attributeName": "r",
                                            values: "{clock_pulse_vals}",
                                            dur: "1.4s",
                                            "repeatCount": "indefinite",
                                        }
                                        animate {
                                            "attributeName": "opacity",
                                            values: "0.9;0.1;0.9",
                                            dur: "1.4s",
                                            "repeatCount": "indefinite",
                                        }
                                    }
                                    circle {
                                        cx: "{clock_cx}",
                                        cy: "{clock_cy}",
                                        r: "{clock_r}",
                                        fill: "#1E1405",
                                        stroke: "#FBBF24",
                                        "stroke-width": "1.2",
                                    }
                                    // Static hour hand
                                    line {
                                        x1: "{clock_cx}",
                                        y1: "{clock_cy}",
                                        x2: "{clock_hour_x2}",
                                        y2: "{clock_cy}",
                                        stroke: "#FDE68A",
                                        "stroke-width": "1.1",
                                        "stroke-linecap": "round",
                                    }
                                    // Sweeping minute hand
                                    line {
                                        class: "duel-anim-clock-sweep",
                                        x1: "{clock_cx}",
                                        y1: "{clock_cy}",
                                        x2: "{clock_cx}",
                                        y2: "{clock_min_y2}",
                                        stroke: "#FEF08A",
                                        "stroke-width": "1.1",
                                        "stroke-linecap": "round",
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Animated Skip-Over Jump Arc
            if let Some(arc_d) = jump_arc_path {
                path {
                    d: "{arc_d}",
                    fill: "none",
                    stroke: "#FB7185",
                    "stroke-width": "2.2",
                    "stroke-dasharray": "4 2.5",
                    "marker-end": "url(#arrow-burn)",
                }
                circle {
                    class: "duel-kinetic-layer",
                    r: "3.4",
                    fill: "#FEF08A",
                    stroke: "#F43F5E",
                    "stroke-width": "1.2",
                    animateMotion {
                        dur: "1.15s",
                        "repeatCount": "indefinite",
                        path: "{arc_d}",
                    }
                }
            }
        }
    }
}

/// Renders authentic Yu-Gi-Oh! playmat interior slots and zone iconography inside `spec`'s slot body.
fn render_zone_slots_svg(spec: &BoardZoneSpec) -> Element {
    let is_player = spec.key.side == BoardSide::Player;
    let cy = spec.slot_cy;

    match spec.key.zone {
        DuelZone::MonsterZone => {
            let slot_w = CARD_SLOT_W;
            let slot_h = CARD_SLOT_H;
            let slot_y = cy - slot_h / 2;
            let def_w = DEF_RETICLE_W;
            let def_h = DEF_RETICLE_H;
            let def_y = cy - def_h / 2;
            rsx! {
                for (s_idx , &slot_cx) in PLAYER_5SLOT_X.iter().enumerate() {
                    {
                        let slot_x = slot_cx - slot_w / 2;
                        let def_x = slot_cx - def_w / 2;
                        rsx! {
                            g { key: "mmz-slot-{s_idx}", class: "playmat-card-slot",
                                rect {
                                    class: "zone-slot-rect",
                                    x: "{slot_x}",
                                    y: "{slot_y}",
                                    width: "{slot_w}",
                                    height: "{slot_h}",
                                    rx: "3.5",
                                    fill: "rgba(10, 16, 30, 0.78)",
                                    stroke: "#334155",
                                    "stroke-width": "1.1",
                                }
                                // Inner horizontal DEF-position card reticle (`48 × 34`) centered inside the `58 × 70` portrait slot
                                rect {
                                    x: "{def_x}",
                                    y: "{def_y}",
                                    width: "{def_w}",
                                    height: "{def_h}",
                                    rx: "2",
                                    fill: "none",
                                    stroke: "rgba(71, 85, 105, 0.45)",
                                    "stroke-width": "0.9",
                                    "stroke-dasharray": "3 2",
                                }
                            }
                        }
                    }
                }
            }
        }
        DuelZone::SpellTrapZone => {
            let slot_w = CARD_SLOT_W;
            let slot_h = CARD_SLOT_H;
            let slot_y = cy - slot_h / 2;
            let inner_w = 42;
            let inner_h = 54;
            let inner_y = cy - inner_h / 2;
            rsx! {
                for (s_idx , &slot_cx) in PLAYER_5SLOT_X.iter().enumerate() {
                    {
                        let slot_x = slot_cx - slot_w / 2;
                        let inner_x = slot_cx - inner_w / 2;
                        let is_left_col = s_idx == 0;
                        let is_right_col = s_idx == 4;
                        // Player Left = Blue Scale, Player Right = Red Scale; mirrored for Opponent
                        let is_blue_scale = (is_player && is_left_col) || (!is_player && is_right_col);
                        let is_red_scale = (is_player && is_right_col) || (!is_player && is_left_col);
                        let diamond_cx = if is_left_col {
                            slot_x + 9
                        } else {
                            slot_x + slot_w - 9
                        };
                        let diamond_cy = cy;
                        let diamond_pts = format!(
                            "{diamond_cx},{} {},{diamond_cy} {diamond_cx},{} {},{diamond_cy}",
                            diamond_cy - 5,
                            diamond_cx + 5,
                            diamond_cy + 5,
                            diamond_cx - 5
                        );
                        rsx! {
                            g { key: "st-slot-{s_idx}", class: "playmat-card-slot",
                                rect {
                                    class: "zone-slot-rect",
                                    x: "{slot_x}",
                                    y: "{slot_y}",
                                    width: "{slot_w}",
                                    height: "{slot_h}",
                                    rx: "3.5",
                                    fill: "rgba(10, 16, 30, 0.78)",
                                    stroke: "#334155",
                                    "stroke-width": "1.1",
                                }
                                rect {
                                    x: "{inner_x}",
                                    y: "{inner_y}",
                                    width: "{inner_w}",
                                    height: "{inner_h}",
                                    rx: "2",
                                    fill: "none",
                                    stroke: "rgba(71, 85, 105, 0.35)",
                                    "stroke-width": "0.8",
                                    "stroke-dasharray": "3 2",
                                }
                                if is_blue_scale {
                                    polygon {
                                        class: "pendulum-scale-diamond scale-blue",
                                        points: "{diamond_pts}",
                                        fill: "rgba(56, 189, 248, 0.32)",
                                        stroke: "#38BDF8",
                                        "stroke-width": "1.2",
                                    }
                                } else if is_red_scale {
                                    polygon {
                                        class: "pendulum-scale-diamond scale-red",
                                        points: "{diamond_pts}",
                                        fill: "rgba(244, 63, 94, 0.32)",
                                        stroke: "#F43F5E",
                                        "stroke-width": "1.2",
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        DuelZone::Hand => {
            const HAND_FAN_DX: [i32; 5] = [-28, -14, 0, 14, 28];
            const HAND_FAN_DY: [i32; 5] = [4, 1, 0, 1, 4];
            const HAND_FAN_DEG: [i32; 5] = [-12, -6, 0, 6, 12];
            let card_w = HAND_CARD_W;
            let card_h = HAND_CARD_H;
            let base_cx = spec.x + spec.w / 2;
            rsx! {
                for s_idx in 0..5usize {
                    {
                        let card_cx = base_cx + HAND_FAN_DX[s_idx];
                        let dy = if is_player {
                            HAND_FAN_DY[s_idx]
                        } else {
                            -HAND_FAN_DY[s_idx]
                        };
                        let card_cy = cy + dy;
                        let angle = if is_player {
                            HAND_FAN_DEG[s_idx]
                        } else {
                            -HAND_FAN_DEG[s_idx]
                        };
                        let card_x = card_cx - card_w / 2;
                        let card_y = card_cy - card_h / 2;
                        let transform_str = format!("rotate({angle}, {card_cx}, {card_cy})");
                        rsx! {
                            g {
                                key: "hand-slot-{s_idx}",
                                class: "hand-fan-card",
                                transform: "{transform_str}",
                                rect {
                                    class: "zone-slot-rect",
                                    x: "{card_x}",
                                    y: "{card_y}",
                                    width: "{card_w}",
                                    height: "{card_h}",
                                    rx: "3",
                                    fill: "#0D1526",
                                    stroke: "#475569",
                                    "stroke-width": "1.1",
                                }
                                rect {
                                    x: "{card_x + 4}",
                                    y: "{card_y + 4}",
                                    width: "{card_w - 8}",
                                    height: "22",
                                    rx: "1.5",
                                    fill: "rgba(30, 41, 59, 0.55)",
                                    stroke: "rgba(100, 116, 139, 0.4)",
                                    "stroke-width": "0.8",
                                }
                                rect {
                                    x: "{card_x + 4}",
                                    y: "{card_y + 29}",
                                    width: "{card_w - 8}",
                                    height: "12",
                                    rx: "1",
                                    fill: "rgba(15, 23, 42, 0.7)",
                                    stroke: "rgba(100, 116, 139, 0.32)",
                                    "stroke-width": "0.7",
                                }
                            }
                        }
                    }
                }
            }
        }
        DuelZone::Deck | DuelZone::ExtraDeck => {
            let cx = spec.x + spec.w / 2;
            let is_extra = spec.key.zone == DuelZone::ExtraDeck;
            let card_w = FLANK_CARD_W;
            let card_h = FLANK_CARD_H;
            let accent_stroke = if is_extra { "#6366F1" } else { "#64748B" };
            rsx! {
                // 3D-stacked vertical portrait Deck layers (`44 × 60`)
                for layer in 0..3 {
                    {
                        let offset = (2 - layer) * 3;
                        let is_top = layer == 2;
                        rsx! {
                            rect {
                                key: "deck-layer-{layer}",
                                class: "zone-slot-rect",
                                x: "{cx - card_w / 2 + offset - 3}",
                                y: "{cy - card_h / 2 - offset + 3}",
                                width: "{card_w}",
                                height: "{card_h}",
                                rx: "3",
                                fill: if is_top { "#0F172A" } else { "#090E1A" },
                                stroke: if is_top { accent_stroke } else { "#334155" },
                                "stroke-width": "1.1",
                            }
                        }
                    }
                }
                ellipse {
                    cx: "{cx - 3}",
                    cy: "{cy + 3}",
                    rx: "9",
                    ry: "14",
                    fill: if is_extra { "rgba(99, 102, 241, 0.14)" } else { "rgba(100, 116, 139, 0.12)" },
                    stroke: "{accent_stroke}",
                    "stroke-width": "0.9",
                }
            }
        }
        DuelZone::Banished => {
            let cx = spec.x + spec.w / 2;
            let card_w = FLANK_CARD_W;
            let card_h = FLANK_CARD_H;
            let pts = format!(
                "{cx},{} {},{cy} {cx},{} {},{cy}",
                cy - 4,
                cx + 4,
                cy + 4,
                cx - 4
            );
            rsx! {
                rect {
                    class: "zone-slot-rect",
                    x: "{cx - card_w / 2}",
                    y: "{cy - card_h / 2}",
                    width: "{card_w}",
                    height: "{card_h}",
                    rx: "3",
                    fill: "rgba(10, 16, 30, 0.78)",
                    stroke: "#475569",
                    "stroke-width": "1.1",
                    "stroke-dasharray": "4 2",
                }
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "12",
                    fill: "rgba(139, 92, 246, 0.08)",
                    stroke: "#64748B",
                    "stroke-width": "1.1",
                    "stroke-dasharray": "3 2",
                }
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "7",
                    fill: "none",
                    stroke: "#8B5CF6",
                    "stroke-width": "0.9",
                    "stroke-dasharray": "2 2",
                }
                polygon {
                    points: "{pts}",
                    fill: "rgba(167, 139, 250, 0.35)",
                    stroke: "#A78BFA",
                    "stroke-width": "1",
                }
            }
        }
        DuelZone::GY => {
            let cx = spec.x + spec.w / 2;
            let card_w = FLANK_CARD_W;
            let card_h = FLANK_CARD_H;
            rsx! {
                rect {
                    class: "zone-slot-rect",
                    x: "{cx - card_w / 2}",
                    y: "{cy - card_h / 2}",
                    width: "{card_w}",
                    height: "{card_h}",
                    rx: "3",
                    fill: "rgba(10, 16, 30, 0.78)",
                    stroke: "#475569",
                    "stroke-width": "1.1",
                }
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "11",
                    fill: "none",
                    stroke: "rgba(100, 116, 139, 0.45)",
                    "stroke-width": "0.9",
                }
                line {
                    x1: "{cx}",
                    y1: "{cy - 8}",
                    x2: "{cx}",
                    y2: "{cy + 8}",
                    stroke: "#64748B",
                    "stroke-width": "1.4",
                }
                line {
                    x1: "{cx - 5}",
                    y1: "{cy - 2}",
                    x2: "{cx + 5}",
                    y2: "{cy - 2}",
                    stroke: "#64748B",
                    "stroke-width": "1.4",
                }
            }
        }
        DuelZone::Field => {
            let cx = spec.x + spec.w / 2;
            let card_w = FLANK_CARD_W;
            let card_h = FLANK_CARD_H;
            let pts = format!(
                "{cx},{} {},{cy} {cx},{} {},{cy}",
                cy - 12,
                cx + 12,
                cy + 12,
                cx - 12
            );
            rsx! {
                rect {
                    class: "zone-slot-rect",
                    x: "{cx - card_w / 2}",
                    y: "{cy - card_h / 2}",
                    width: "{card_w}",
                    height: "{card_h}",
                    rx: "3",
                    fill: "rgba(10, 16, 30, 0.78)",
                    stroke: "#475569",
                    "stroke-width": "1.1",
                }
                polygon {
                    points: "{pts}",
                    fill: "rgba(16, 185, 129, 0.1)",
                    stroke: "#10B981",
                    "stroke-width": "1.1",
                }
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "3",
                    fill: "rgba(16, 185, 129, 0.35)",
                }
            }
        }
        DuelZone::XyzMaterial => rsx! {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::types::{AffectedItemClass, NegateScope, SummonMechanic};

    fn make_step(
        timing: StepTiming,
        action: ActionKind,
        move_reason: Option<MoveReason>,
        from_zones: Vec<DuelZone>,
        to_zone: Option<DuelZone>,
        count: CountSpec,
    ) -> VisualStep {
        VisualStep {
            timing,
            conjunction: None,
            action,
            move_reason,
            subject_label: "test card".to_string(),
            query: None,
            count,
            from_zones,
            to_zone,
            summon_mechanic: SummonMechanic::Standard,
            targets_self: false,
            uses_self_as_material: false,
            uses_opponent_field_as_material: false,
            is_face_down: false,
            is_board_wipe: false,
            from_controller: TargetController::Any,
            to_controller: TargetController::Any,
            affected_controller: TargetController::Any,
            item_class: AffectedItemClass::AnyCard,
            negate_scope: NegateScope::None,
            negates_summon: false,
            negates_activation: false,
            is_any_zone_activation: false,
            is_any_zone_activation_followup: false,
            is_self_summon_drawback: false,
            is_removal: false,
            is_disjunctive: false,
            is_subclause_sibling: false,
            is_anaphoric: false,
            is_plural_anaphora: false,
            sub_detail: SubActionDetail::None,
            lp_amount: LpAmountSpec::Unspecified,
            phase_timing: ygo_psct_core::visualizer::PhaseTimingSpec::default(),
            declaration_kind: DeclarationKind::Unspecified,
        }
    }

    #[test]
    fn modal_branch_state_sync_reset_and_contiguous_frame_runs() {
        // 1. split_contiguous_index_runs never bridges hidden steps across non-contiguous gaps
        assert_eq!(
            split_contiguous_index_runs(&[]),
            Vec::<(usize, usize)>::new()
        );
        assert_eq!(split_contiguous_index_runs(&[1, 2, 3]), vec![(1, 3)]);
        assert_eq!(
            split_contiguous_index_runs(&[0, 1, 3, 5, 6]),
            vec![(0, 2), (3, 1), (5, 2)]
        );

        // 2. Time Wizard modal branch sync:
        //    (a) SPA navigation away to another card clears stale branch choice
        //    (b) Clicking Branch 1's resolution step while Branch 2 is stored persists Branch 1,
        //        so clicking Prev onto shared Step 0 stays on Branch 1 instead of snapping back.
        let desc = "Once per turn: You can toss a coin and call it. If you call it right, destroy all monsters your opponent controls. If you call it wrong, destroy as many monsters you control as possible, and if you do, take damage equal to half the total ATK those destroyed monsters had while face-up on the field.";
        let doc = ygo_psct_core::compile_card_text(
            desc,
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let group = extract_modal_branch_group(Some(&doc), &steps)
            .expect("Time Wizard must emit ModalBranchGroup");
        let tw_id = 71625222u32;
        let ash_id = 14558127u32;
        let total = steps.len();
        let shared_step = group.shared_prefix_indices[0];
        let branch0_step = group.branches[0].step_indices[0];

        // User selects Branch 2 (Wrong / Tails)
        let mut stored = Some((tw_id, total, Some(1usize)));
        assert_eq!(
            resolve_effective_modal_branch(&group, stored, tw_id, total, shared_step),
            Some(1)
        );

        // Navigating to another card clears stale choice
        if let Some(next) = synced_modal_branch_choice_update(None, stored, ash_id, 2, 0) {
            stored = next;
        }
        assert_eq!(stored, None);
        // Returning to Time Wizard at Step 0 resolves to default Branch 1 (Some(0))
        assert_eq!(
            resolve_effective_modal_branch(&group, stored, tw_id, total, shared_step),
            Some(0)
        );

        // Re-select Branch 2, then click Branch 1's resolution step in PsctInspectorView
        stored = Some((tw_id, total, Some(1usize)));
        assert_eq!(
            resolve_effective_modal_branch(&group, stored, tw_id, total, branch0_step),
            Some(0)
        );
        let synced =
            synced_modal_branch_choice_update(Some(&group), stored, tw_id, total, branch0_step);
        assert_eq!(synced, Some(Some((tw_id, total, Some(0)))));
        stored = synced.unwrap();

        // Stepping Prev back to shared preamble Step 0 must stay on Branch 1 (Some(0)), NOT snap back to Branch 2!
        assert_eq!(group.branch_owning_step(shared_step), None);
        assert_eq!(
            resolve_effective_modal_branch(&group, stored, tw_id, total, shared_step),
            Some(0)
        );
    }

    #[test]
    fn active_only_zone_state_and_deltas_contract() {
        // 1. Empty slice: all zones across both sides are inactive (`None`), zero fake baseline numbers.
        let empty_states = compute_active_zone_states(&[]);
        assert!(empty_states.is_empty());
        for side in BoardSide::ALL {
            for zone in DuelZone::ALL {
                assert_eq!(empty_states.get(&BoardZoneKey::new(side, zone)), None);
            }
        }

        // 2. Exact single-source transitions produce accurate signed deltas (`-1`, `+1`, `-2`, `+2`)
        // while leaving all uninvolved zones as `None`.
        let draw_one = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Draw),
            vec![DuelZone::Deck],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        let draw_states = compute_active_zone_states(&[draw_one]);
        assert_eq!(
            draw_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::Deck))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1")
        );
        assert_eq!(
            draw_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::Hand))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );
        assert_eq!(
            draw_states.get(&BoardZoneKey::new(BoardSide::Player, DuelZone::ExtraDeck)),
            None
        );
        assert_eq!(
            draw_states.get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::Deck)),
            None
        );

        // 3. `UpTo(2)` and `All` single-source transitions format accurately (`Up to +2`, `All`).
        let recover_up_to_two = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::AddToHand),
            vec![DuelZone::GY],
            Some(DuelZone::Hand),
            CountSpec::UpTo(2),
        );
        let up_to_states = compute_active_zone_states(&[recover_up_to_two]);
        assert_eq!(
            up_to_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("Up to -2")
        );
        assert_eq!(
            up_to_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::Hand))
                .and_then(|s| s.badge_label.as_deref()),
            Some("Up to +2")
        );

        let mut wipe_opp = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::All,
        );
        wipe_opp.affected_controller = TargetController::Opponent;
        let all_states = compute_active_zone_states(&[wipe_opp]);
        assert_eq!(
            all_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("All")
        );
        assert_eq!(
            all_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("All")
        );

        // 4. Disjunctive multi-source step (e.g., Big Welcome Labrynth Step 1: Hand, Deck, or GY -> MonsterZone)
        // marks all candidate source zones with a choice badge (`1? OR`) without subtracting `-1` from only the first zone.
        let mut big_welcome_step1 = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::SpecialSummon),
            vec![DuelZone::Hand, DuelZone::Deck, DuelZone::GY],
            Some(DuelZone::MonsterZone),
            CountSpec::Exact(1),
        );
        big_welcome_step1.is_disjunctive = true;

        let bw_states = compute_active_zone_states(&[big_welcome_step1]);
        for candidate_zone in [DuelZone::Hand, DuelZone::Deck, DuelZone::GY] {
            let st = bw_states
                .get(&BoardZoneKey::new(BoardSide::Player, candidate_zone))
                .expect("candidate source zone should be active");
            assert!(st.is_from);
            assert!(st.is_disjunctive_choice);
            assert_eq!(st.signed_delta, None);
            assert_eq!(st.badge_label.as_deref(), Some("1? OR"));
        }
        let mz_state = bw_states
            .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
            .expect("destination MonsterZone should be active");
        assert!(mz_state.is_to);
        assert!(!mz_state.is_disjunctive_choice);
        assert_eq!(mz_state.signed_delta, Some(1));
        assert_eq!(mz_state.badge_label.as_deref(), Some("+1"));
    }

    #[test]
    fn controller_aware_routing_invariants() {
        // 1. Costs and self-references stay on `BoardSide::Player`.
        let mut cost_discard = make_step(
            StepTiming::Cost,
            ActionKind::Move,
            Some(MoveReason::Discard),
            vec![DuelZone::Hand],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        cost_discard.targets_self = true;
        let cost_route = resolve_step_zone_route(&cost_discard);
        assert_eq!(
            cost_route.sources,
            vec![BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)]
        );
        assert_eq!(
            cost_route.destination,
            Some(BoardZoneKey::new(BoardSide::Player, DuelZone::GY))
        );

        // 2. `TargetController::Opponent` routes to `BoardSide::Opponent`.
        let mut opp_bounce = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Return),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        opp_bounce.affected_controller = TargetController::Opponent;
        let opp_route = resolve_step_zone_route(&opp_bounce);
        assert_eq!(
            opp_route.sources,
            vec![BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )]
        );
        assert_eq!(
            opp_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand))
        );

        // 3. `uses_opponent_field_as_material` includes `BoardSide::Opponent` in active sources
        // while summoning to `BoardSide::Player`.
        let mut super_poly_summon = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::SpecialSummon),
            vec![DuelZone::ExtraDeck],
            Some(DuelZone::MonsterZone),
            CountSpec::Exact(1),
        );
        super_poly_summon.summon_mechanic = SummonMechanic::Fusion;
        super_poly_summon.uses_self_as_material = true;
        super_poly_summon.uses_opponent_field_as_material = true;
        let mat_route = resolve_step_zone_route(&super_poly_summon);
        assert!(mat_route.sources.contains(&BoardZoneKey::new(
            BoardSide::Opponent,
            DuelZone::MonsterZone
        )));
        assert!(mat_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::ExtraDeck)));
        assert!(mat_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)));
        assert_eq!(
            mat_route.destination,
            Some(BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
        );

        // 4. `TargetController::Either` and `is_board_wipe` affect both sides.
        let mut either_gy_target = make_step(
            StepTiming::Target,
            ActionKind::Target,
            None,
            vec![DuelZone::GY],
            None,
            CountSpec::Exact(1),
        );
        either_gy_target.affected_controller = TargetController::Either;
        let either_route = resolve_step_zone_route(&either_gy_target);
        assert!(either_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)));
        assert!(either_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)));

        let mut zeus_wipe = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Send),
            vec![DuelZone::Field],
            Some(DuelZone::GY),
            CountSpec::All,
        );
        zeus_wipe.is_board_wipe = true;
        let wipe_route = resolve_step_zone_route(&zeus_wipe);
        assert!(wipe_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)));
        assert!(wipe_route.sources.contains(&BoardZoneKey::new(
            BoardSide::Player,
            DuelZone::SpellTrapZone
        )));
        assert!(wipe_route.sources.contains(&BoardZoneKey::new(
            BoardSide::Opponent,
            DuelZone::MonsterZone
        )));
        assert!(wipe_route.sources.contains(&BoardZoneKey::new(
            BoardSide::Opponent,
            DuelZone::SpellTrapZone
        )));
        assert!(wipe_route
            .destinations
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)));
        assert!(wipe_route
            .destinations
            .contains(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)));

        // 5. `ActionKind::ChangeControl` (`TakeControl`, `GiveControl`, `SwitchControl`) routes accurately
        // between Player and Opponent Monster Zones.
        let mut take_ctrl = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeControl,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        take_ctrl.sub_detail = SubActionDetail::TakeControl;
        let take_route = resolve_step_zone_route(&take_ctrl);
        assert_eq!(
            take_route.sources,
            vec![BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )]
        );
        assert_eq!(
            take_route.destination,
            Some(BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
        );

        let mut give_ctrl = take_ctrl.clone();
        give_ctrl.sub_detail = SubActionDetail::GiveControl;
        let give_route = resolve_step_zone_route(&give_ctrl);
        assert_eq!(
            give_route.sources,
            vec![BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)]
        );
        assert_eq!(
            give_route.destination,
            Some(BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            ))
        );

        let mut switch_ctrl = take_ctrl;
        switch_ctrl.sub_detail = SubActionDetail::SwitchControl;
        let switch_route = resolve_step_zone_route(&switch_ctrl);
        assert!(switch_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)));
        assert!(switch_route.sources.contains(&BoardZoneKey::new(
            BoardSide::Opponent,
            DuelZone::MonsterZone
        )));
        assert!(switch_route
            .destinations
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)));
        assert!(switch_route.destinations.contains(&BoardZoneKey::new(
            BoardSide::Opponent,
            DuelZone::MonsterZone
        )));
    }

    #[test]
    fn contextual_xyz_material_detection() {
        let non_xyz_step = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::AddToHand),
            vec![DuelZone::Deck],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        assert!(!is_xyz_material_active(&[]));
        assert!(!is_xyz_material_active(std::slice::from_ref(&non_xyz_step)));

        let detach_step = make_step(
            StepTiming::Cost,
            ActionKind::Move,
            Some(MoveReason::Detach),
            vec![DuelZone::XyzMaterial],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        let player_detach_slice = [non_xyz_step.clone(), detach_step.clone()];
        assert!(is_xyz_material_active(&player_detach_slice));
        let detach_states = compute_active_zone_states(std::slice::from_ref(&detach_step));
        assert_eq!(
            detach_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1")
        );

        let attach_step = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Attach),
            vec![DuelZone::GY],
            Some(DuelZone::XyzMaterial),
            CountSpec::Exact(1),
        );
        let player_attach_slice = [non_xyz_step, attach_step.clone()];
        assert!(is_xyz_material_active(&player_attach_slice));
        let attach_states = compute_active_zone_states(std::slice::from_ref(&attach_step));
        assert_eq!(
            attach_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );
    }

    #[test]
    fn playmat_geometry_symmetry_and_multi_slot_port_invariants() {
        // 0. `BOARD_ZONE_SPECS` contains strictly the 16 physical playmat zones (8 per side, including `Field`)
        // with NO standalone `XyzMaterial` box outside Monster Zone.
        assert_eq!(BOARD_ZONE_SPECS.len(), 16);
        for spec in &BOARD_ZONE_SPECS {
            assert_ne!(
                spec.key.zone,
                DuelZone::XyzMaterial,
                "Standalone XyzMaterial box must not exist in BOARD_ZONE_SPECS: {:?}",
                spec.key
            );
        }
        // 0b. All 5 single-card flank zones (`ExtraDeck`, `Field`, `Deck`, `GY`, `Banished`) on both sides
        // have identical `(w, h) = (96, 94)` and authentic playmat positions:
        // - Player Left Flank (`x = 22`): `Field` (`y = 394`) directly above `ExtraDeck` (`y = 496`)
        // - Player Right Flank (`x = 602`): `Banished` (`y = 292`) directly above `GY` (`y = 394`) directly above `Deck` (`y = 496`)
        // - Opponent side is an exact 180° point-symmetric mirror across `(360, 340)`.
        const {
            assert!(CARD_SLOT_W < CARD_SLOT_H);
            assert!(FLANK_CARD_W < FLANK_CARD_H);
            assert!(HAND_CARD_W < HAND_CARD_H);
            assert!(DEF_RETICLE_W > DEF_RETICLE_H);
        }
        for emz in EMZ_SLOTS {
            assert_eq!((emz.w, emz.h), (CARD_SLOT_W, CARD_SLOT_H));
            assert!(emz.w < emz.h, "EMZ slot must be vertical portrait (w < h)");
            assert_eq!(emz.cy, PLAYMAT_CENTER_Y);
        }
        assert_eq!(EMZ_SLOTS[0].cx, PLAYER_5SLOT_X[1]);
        assert_eq!(EMZ_SLOTS[1].cx, PLAYER_5SLOT_X[3]);
        for side in BoardSide::ALL {
            let ed = board_zone_spec(side, DuelZone::ExtraDeck);
            let fld = board_zone_spec(side, DuelZone::Field);
            let dk = board_zone_spec(side, DuelZone::Deck);
            let gy = board_zone_spec(side, DuelZone::GY);
            let bn = board_zone_spec(side, DuelZone::Banished);
            let mz = board_zone_spec(side, DuelZone::MonsterZone);
            let st = board_zone_spec(side, DuelZone::SpellTrapZone);
            assert_eq!((ed.w, ed.h), (96, 94));
            assert_eq!((fld.w, fld.h), (96, 94));
            assert_eq!((dk.w, dk.h), (96, 94));
            assert_eq!((gy.w, gy.h), (96, 94));
            assert_eq!((bn.w, bn.h), (96, 94));
            assert_eq!(fld.x, ed.x);
            assert_eq!(fld.y, mz.y);
            assert_eq!(ed.y, st.y);
            assert_eq!(bn.x, gy.x);
            assert_eq!(gy.x, dk.x);
            assert_eq!(gy.y, mz.y);
            assert_eq!(dk.y, st.y);
        }
        let p_ed = board_zone_spec(BoardSide::Player, DuelZone::ExtraDeck);
        let p_fld = board_zone_spec(BoardSide::Player, DuelZone::Field);
        let p_dk = board_zone_spec(BoardSide::Player, DuelZone::Deck);
        let p_gy = board_zone_spec(BoardSide::Player, DuelZone::GY);
        let p_bn = board_zone_spec(BoardSide::Player, DuelZone::Banished);
        assert_eq!((p_ed.x, p_ed.y), (22, 496));
        assert_eq!((p_fld.x, p_fld.y), (22, 394));
        assert_eq!((p_dk.x, p_dk.y), (602, 496));
        assert_eq!((p_gy.x, p_gy.y), (602, 394));
        assert_eq!((p_bn.x, p_bn.y), (602, 292));

        let o_ed = board_zone_spec(BoardSide::Opponent, DuelZone::ExtraDeck);
        let o_fld = board_zone_spec(BoardSide::Opponent, DuelZone::Field);
        let o_dk = board_zone_spec(BoardSide::Opponent, DuelZone::Deck);
        let o_gy = board_zone_spec(BoardSide::Opponent, DuelZone::GY);
        let o_bn = board_zone_spec(BoardSide::Opponent, DuelZone::Banished);
        assert_eq!((o_dk.x, o_dk.y), (22, 90));
        assert_eq!((o_gy.x, o_gy.y), (22, 192));
        assert_eq!((o_bn.x, o_bn.y), (22, 294));
        assert_eq!((o_ed.x, o_ed.y), (602, 90));
        assert_eq!((o_fld.x, o_fld.y), (602, 192));

        // 1. Point-symmetry/mirroring between Player and Opponent zones across `(PLAYMAT_CENTER_X, PLAYMAT_CENTER_Y)`.
        for zone in DuelZone::ALL {
            let p = board_zone_spec(BoardSide::Player, zone);
            let o = board_zone_spec(BoardSide::Opponent, zone);
            assert_eq!(p.w, o.w);
            assert_eq!(p.h, o.h);
            assert_eq!(p.x + o.x + p.w, PLAYMAT_WIDTH);
            assert_eq!(p.y + o.y + p.h, PLAYMAT_HEIGHT);
            if zone != DuelZone::Banished {
                assert!(
                    p.y > PLAYMAT_CENTER_Y,
                    "Player zone {zone:?} must be in bottom half"
                );
                assert!(
                    o.y + o.h < PLAYMAT_CENTER_Y,
                    "Opponent zone {zone:?} must be in top half"
                );
            }
        }

        // 2. Non-overlapping bounding boxes across all 18 zones on the 2-player playmat.
        for (i, a) in BOARD_ZONE_SPECS.iter().enumerate() {
            for b in BOARD_ZONE_SPECS.iter().skip(i + 1) {
                assert!(
                    !a.overlaps(b),
                    "Zone {:?} ({},{},{},{}) overlaps {:?}",
                    a.key,
                    a.x,
                    a.y,
                    a.w,
                    a.h,
                    b.key
                );
            }
        }

        // 3. Rim header label placement sits strictly inside the rim strip and outside central slot anchor coordinates.
        for spec in &BOARD_ZONE_SPECS {
            assert!(
                spec.is_title_outside_slot_body(),
                "Zone {:?} title_y={} must be outside slot body {}..{}",
                spec.key,
                spec.title_y,
                spec.slot_body_y,
                spec.slot_body_y + spec.slot_body_h
            );
            for total_ports in 1..=5 {
                for port_idx in 0..total_ports {
                    let (px, py) =
                        resolve_zone_port(spec.key.side, spec.key.zone, port_idx, total_ports);
                    assert!(
                        px > spec.x && px < spec.x + spec.w,
                        "Port ({px}, {py}) out of X bounds for {:?}",
                        spec.key
                    );
                    assert!(
                        py >= spec.slot_body_y && py <= spec.slot_body_y + spec.slot_body_h,
                        "Port ({px}, {py}) must lie inside slot body for {:?}",
                        spec.key
                    );
                    assert!(
                        (py - spec.title_y).abs() >= 10,
                        "Port ({px}, {py}) too close to rim title_y={} for {:?}",
                        spec.title_y,
                        spec.key
                    );
                }
            }
        }

        // 4. Distinct `(x, y)` coordinates when fanning multiple ports (`total_ports > 1`) across a zone,
        // and point-symmetry between Player and Opponent ports.
        for side in BoardSide::ALL {
            for zone in DuelZone::ALL {
                for total_ports in 2..=5 {
                    let mut coords = HashSet::new();
                    for port_idx in 0..total_ports {
                        let pt = resolve_zone_port(side, zone, port_idx, total_ports);
                        assert!(
                            coords.insert(pt),
                            "Duplicate port coordinate {pt:?} for ({side:?}, {zone:?}) port {port_idx}/{total_ports}"
                        );
                        let opp_pt =
                            resolve_zone_port(side.mirrored(), zone, port_idx, total_ports);
                        assert_eq!(pt.0 + opp_pt.0, PLAYMAT_WIDTH);
                        assert_eq!(pt.1 + opp_pt.1, PLAYMAT_HEIGHT);
                    }
                }
            }
        }
    }

    #[test]
    fn compiled_cards_end_to_end_board_routing_and_deltas() {
        // Big Welcome Labrynth: Step 1 is disjunctive across Hand, Deck, or GY
        let bw_doc = ygo_psct_core::compile_card_text(
            "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY, then return 1 monster you control to the hand. You can banish this card from your GY, then target 1 Fiend monster you control; return that card to the hand.",
            None,
            None,
        );
        let bw_steps: Vec<VisualStep> = bw_doc.all_visual_steps().into_iter().cloned().collect();
        assert!(!is_xyz_material_active(&bw_steps));
        let first_step = bw_steps.first().expect("Big Welcome Step 1");
        assert!(first_step.is_disjunctive);
        assert_eq!(
            first_step.from_zones,
            vec![DuelZone::Hand, DuelZone::Deck, DuelZone::GY]
        );
        let step1_states = compute_active_zone_states(&bw_steps[0..1]);
        for z in [DuelZone::Hand, DuelZone::Deck, DuelZone::GY] {
            let st = step1_states
                .get(&BoardZoneKey::new(BoardSide::Player, z))
                .expect("disjunctive source active");
            assert!(st.is_disjunctive_choice);
            assert_eq!(st.signed_delta, None);
            assert_eq!(st.badge_label.as_deref(), Some("1? OR"));
        }
        assert_eq!(
            step1_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );

        // Divine Arsenal AA-ZEUS - Sky Thunder: routes XyzMaterial inside MonsterZone and board-wipes both MonsterZone + SpellTrapZone on both sides
        let zeus_doc = ygo_psct_core::compile_card_text(
            "2 Level 12 monsters\nOnce per turn, if an Xyz Monster battled this turn, you can also Xyz Summon \"Divine Arsenal AA-ZEUS - Sky Thunder\" by using 1 Xyz Monster you control as material. (Transfer its materials to this card.) (Quick Effect): You can detach 2 materials from this card; send all other cards from the field to the GY.",
            None,
            None,
        );
        let zeus_steps: Vec<VisualStep> =
            zeus_doc.all_visual_steps().into_iter().cloned().collect();
        assert!(is_xyz_material_active(&zeus_steps));
        let detach = zeus_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Detach))
            .expect("AA-ZEUS detach step");
        let detach_states = compute_active_zone_states(std::slice::from_ref(detach));
        assert_eq!(
            detach_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-2")
        );
        let wipe = zeus_steps
            .iter()
            .find(|s| s.is_board_wipe)
            .expect("AA-ZEUS board wipe step");
        let wipe_states = compute_active_zone_states(std::slice::from_ref(wipe));
        for side in BoardSide::ALL {
            for field_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert_eq!(
                    wipe_states
                        .get(&BoardZoneKey::new(side, field_zone))
                        .and_then(|s| s.badge_label.as_deref()),
                    Some("All")
                );
            }
        }

        // Lightning Storm (Modern PSCT): one-sided opponent monster & Spell/Trap wipes affect ONLY BoardSide::Opponent
        let ls_doc = ygo_psct_core::compile_card_text(
            "If you control no face-up cards: Activate 1 of these effects;\n● Destroy all Attack Position monsters your opponent controls.\n● Destroy all Spells and Traps your opponent controls.\nYou can only activate 1 \"Lightning Storm\" per turn.",
            None,
            None,
        );
        let ls_steps: Vec<VisualStep> = ls_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(ls_steps.len(), 2);
        let ls_mon_states = compute_active_zone_states(&ls_steps[0..1]);
        assert_eq!(
            ls_mon_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("All")
        );
        assert_eq!(
            ls_mon_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("All")
        );
        assert_eq!(
            ls_mon_states.get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)),
            None
        );
        let ls_st_states = compute_active_zone_states(&ls_steps[1..2]);
        assert_eq!(
            ls_st_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::SpellTrapZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("All")
        );
        assert_eq!(
            ls_st_states.get(&BoardZoneKey::new(
                BoardSide::Player,
                DuelZone::SpellTrapZone
            )),
            None
        );

        // Sky Striker Mecha - Shark Cannon:
        // Step 0 targets Opponent GY; Step 1 banishes Opponent GY -> Opponent Banished;
        // Step 2 cross-side Special Summons Opponent GY -> Player MonsterZone!
        let shark_doc = ygo_psct_core::compile_card_text(
            "If you control no monsters in your Main Monster Zone: Target 1 monster in your opponent's GY; banish that monster, or, if you have 3 or more Spells in your GY, you can Special Summon that monster to your field instead, but it cannot attack.",
            None,
            None,
        );
        let shark_steps: Vec<VisualStep> =
            shark_doc.all_visual_steps().into_iter().cloned().collect();
        assert!(shark_steps.len() >= 3);
        let shark_target_route = resolve_step_zone_route(&shark_steps[0]);
        assert_eq!(
            shark_target_route.sources,
            vec![BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)]
        );
        let shark_banish_route = resolve_step_zone_route(&shark_steps[1]);
        assert_eq!(
            shark_banish_route.sources,
            vec![BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)]
        );
        assert_eq!(
            shark_banish_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Banished))
        );
        let shark_ss_route = resolve_step_zone_route(&shark_steps[2]);
        assert_eq!(
            shark_ss_route.sources,
            vec![BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)]
        );
        assert_eq!(
            shark_ss_route.destination,
            Some(BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
        );

        // Gameciel, the Sea Turtle Kaiju & Lava Golem:
        // Tribute step routes Opponent MonsterZone -> Opponent GY;
        // Special Summon step cross-side routes Player Hand -> Opponent MonsterZone!
        let gameciel_doc = ygo_psct_core::compile_card_text(
            "You can Special Summon this card (from your hand) to your opponent's field in Attack Position, by Tributing 1 monster they control.",
            None,
            None,
        );
        let gameciel_steps: Vec<VisualStep> = gameciel_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let gameciel_ss = gameciel_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Gameciel SpecialSummon step");
        let gameciel_ss_route = resolve_step_zone_route(gameciel_ss);
        assert!(gameciel_ss_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)));
        assert_eq!(
            gameciel_ss_route.destination,
            Some(BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            ))
        );
        let gameciel_trib = gameciel_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Tribute))
            .expect("Gameciel Tribute step");
        let gameciel_trib_route = resolve_step_zone_route(gameciel_trib);
        assert_eq!(
            gameciel_trib_route.sources,
            vec![BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )]
        );
        assert_eq!(
            gameciel_trib_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
        );

        let lava_doc = ygo_psct_core::compile_card_text(
            "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) to your opponent's field by Tributing 2 monsters they control.",
            None,
            None,
        );
        let lava_steps: Vec<VisualStep> =
            lava_doc.all_visual_steps().into_iter().cloned().collect();
        let lava_ss = lava_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Lava Golem SpecialSummon step");
        let lava_ss_route = resolve_step_zone_route(lava_ss);
        assert_eq!(
            lava_ss_route.sources,
            vec![BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)]
        );
        assert_eq!(
            lava_ss_route.destination,
            Some(BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            ))
        );

        // Monster Reborn: Target 1 monster in either GY -> Special Summon it to Player MonsterZone
        let reborn_doc = ygo_psct_core::compile_card_text(
            "Target 1 monster in either GY; Special Summon it.",
            None,
            None,
        );
        let reborn_steps: Vec<VisualStep> =
            reborn_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(reborn_steps.len(), 2);
        let reborn_ss_route = resolve_step_zone_route(&reborn_steps[1]);
        assert!(reborn_ss_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)));
        assert!(reborn_ss_route
            .sources
            .contains(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)));
        assert_eq!(
            reborn_ss_route.destinations,
            vec![BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)]
        );

        // Compulsory Evacuation Device: Target 1 monster on the field; return that target to the hand (same-side parallel owner return from MonsterZone -> Hand)
        let ced_doc = ygo_psct_core::compile_card_text(
            "Target 1 monster on the field; return that target to the hand.",
            None,
            None,
        );
        let ced_steps: Vec<VisualStep> = ced_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(ced_steps.len(), 2);
        let ced_return_route = resolve_step_zone_route(&ced_steps[1]);
        assert!(ced_return_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone),
            BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)
        )));
        assert!(ced_return_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone),
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand)
        )));
        assert!(!ced_return_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone),
            BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)
        )));

        // Opponent-targeted bounce: "Target 1 monster your opponent controls; return it to the hand."
        // Routes strictly Opponent MonsterZone -> Opponent Hand
        let opp_bounce_doc = ygo_psct_core::compile_card_text(
            "Target 1 monster your opponent controls; return it to the hand.",
            None,
            None,
        );
        let opp_bounce_steps: Vec<VisualStep> = opp_bounce_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(opp_bounce_steps.len(), 2);
        let opp_bounce_route = resolve_step_zone_route(&opp_bounce_steps[1]);
        assert_eq!(
            opp_bounce_route.sources,
            vec![BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )]
        );
        assert_eq!(
            opp_bounce_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand))
        );

        // Kashtira Unicorn & Triple Tactics Talent (pool anaphora "from it") + Evenly Matched + Hand Destruction
        let unicorn_doc = ygo_psct_core::compile_card_text(
            "When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can look at your opponent's Extra Deck, and if you do, banish 1 monster from it, face-down.",
            None,
            None,
        );
        let unicorn_steps: Vec<VisualStep> = unicorn_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let unicorn_banish = unicorn_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Kashtira Unicorn banish step");
        let unicorn_banish_route = resolve_step_zone_route(unicorn_banish);
        assert_eq!(
            unicorn_banish_route.sources,
            vec![BoardZoneKey::new(BoardSide::Opponent, DuelZone::ExtraDeck)]
        );
        assert_eq!(
            unicorn_banish_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Banished))
        );

        let ttt_doc = ygo_psct_core::compile_card_text(
            "If your opponent has activated a monster effect during your Main Phase this turn: Activate 1 of these effects;\n● Draw 2 cards.\n● Take control of 1 monster your opponent controls until the End Phase.\n● Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.",
            None,
            None,
        );
        let ttt_steps: Vec<VisualStep> = ttt_doc.all_visual_steps().into_iter().cloned().collect();
        let ttt_shuffle = ttt_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ShuffleIntoDeck)
            .expect("Triple Tactics Talent shuffle step");
        let ttt_shuffle_route = resolve_step_zone_route(ttt_shuffle);
        assert_eq!(
            ttt_shuffle_route.sources,
            vec![BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand)]
        );
        assert_eq!(
            ttt_shuffle_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Deck))
        );

        let evenly_doc = ygo_psct_core::compile_card_text(
            "At the end of the Battle Phase, if your opponent controls more cards than you do: You can make your opponent banish cards from their field face-down so they control the same number of cards as you do.",
            None,
            None,
        );
        let evenly_steps: Vec<VisualStep> =
            evenly_doc.all_visual_steps().into_iter().cloned().collect();
        let evenly_banish_route = resolve_step_zone_route(&evenly_steps[0]);
        assert_eq!(
            evenly_banish_route.sources,
            vec![
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone),
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::SpellTrapZone),
            ]
        );
        assert_eq!(
            evenly_banish_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Banished))
        );

        let hd_doc = ygo_psct_core::compile_card_text(
            "Each player sends 2 cards from their hand to the GY, then draws 2 cards.",
            None,
            None,
        );
        let hd_steps: Vec<VisualStep> = hd_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(hd_steps.len(), 2);
        let hd_send_route = resolve_step_zone_route(&hd_steps[0]);
        assert!(hd_send_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Player, DuelZone::Hand),
            BoardZoneKey::new(BoardSide::Player, DuelZone::GY)
        )));
        assert!(hd_send_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand),
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)
        )));
        let hd_draw_route = resolve_step_zone_route(&hd_steps[1]);
        assert!(hd_draw_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Player, DuelZone::Deck),
            BoardZoneKey::new(BoardSide::Player, DuelZone::Hand)
        )));
        assert!(hd_draw_route.transitions.contains(&(
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::Deck),
            BoardZoneKey::new(BoardSide::Opponent, DuelZone::Hand)
        )));

        // Infinite Impermanence: Step 1 targets Opponent MonsterZone, Step 2 anaphorically negates Opponent MonsterZone
        let imperm_doc = ygo_psct_core::compile_card_text(
            "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated.",
            None,
            None,
        );
        let imperm_steps: Vec<VisualStep> =
            imperm_doc.all_visual_steps().into_iter().cloned().collect();
        assert!(imperm_steps.len() >= 2);
        let imperm_step1_states = compute_active_zone_states(&imperm_steps[0..1]);
        assert_eq!(
            imperm_step1_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("TARGET")
        );
        let imperm_step2_states = compute_active_zone_states(&imperm_steps[1..2]);
        assert_eq!(
            imperm_step2_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("NEGATE")
        );

        // Time Thief Redoer: Step 1 attaches from Opponent Deck (-1) into Player MonsterZone (+1)
        let redoer_doc = ygo_psct_core::compile_card_text(
            "2 Level 4 monsters\nOnce per turn, during the Standby Phase: You can attach the top card of your opponent's Deck to this card as material. (Quick Effect): You can detach up to 3 different types of materials from this card, then apply the following effect(s) depending on what was detached.",
            None,
            None,
        );
        let redoer_steps: Vec<VisualStep> =
            redoer_doc.all_visual_steps().into_iter().cloned().collect();
        let redoer_attach = redoer_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Redoer attach step");
        let redoer_attach_states = compute_active_zone_states(std::slice::from_ref(redoer_attach));
        assert_eq!(
            redoer_attach_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::Deck))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1")
        );
        assert_eq!(
            redoer_attach_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );

        // Fallen of Albaz (#68468459): Step 2 uses self + opponent monster as material -> summons to Player MonsterZone (+1)
        let albaz_doc = ygo_psct_core::compile_card_text(
            "If this card is Normal or Special Summoned (except during the Damage Step): You can discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters on either field as Fusion Material, including this card, but you cannot use other monsters you control as Fusion Material. You can only use this effect of \"Fallen of Albaz\" once per turn.",
            None,
            None,
        );
        let albaz_steps: Vec<VisualStep> =
            albaz_doc.all_visual_steps().into_iter().cloned().collect();
        let albaz_fusion = albaz_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Fallen of Albaz Fusion Summon step");
        let albaz_states = compute_active_zone_states(std::slice::from_ref(albaz_fusion));
        assert_eq!(
            albaz_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );
        assert_eq!(
            albaz_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1")
        );
        assert_eq!(
            albaz_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::ExtraDeck))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1")
        );

        // Tally-ho! Springans (#9175957) simultaneous detach to GY (+1) and add from GY to Hand (-1) -> GY displays "±1" (never None)
        let tally_detach = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Detach),
            vec![DuelZone::XyzMaterial],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        let tally_add = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::AddToHand),
            vec![DuelZone::GY],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        let tally_states = compute_active_zone_states(&[tally_detach, tally_add]);
        assert_eq!(
            tally_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("±1")
        );

        // Underworld Goddess of the Closed World (#98127546) Step 1 MaterialExtension -> "MAT" badge
        let mut goddess_mat = make_step(
            StepTiming::Resolution,
            ActionKind::CopyOrChangeProperty,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        goddess_mat.sub_detail = SubActionDetail::MaterialExtension;
        goddess_mat.affected_controller = TargetController::OpponentControl;
        let goddess_states = compute_active_zone_states(&[goddess_mat]);
        assert_eq!(
            goddess_states
                .get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                ))
                .and_then(|s| s.badge_label.as_deref()),
            Some("MAT")
        );

        // Disjunctive UpTo(n) choice badge formatting ("≤1? OR", "≤2? OR") fits within 6 chars
        let mut up_to_disj = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::Hand, DuelZone::GY],
            Some(DuelZone::Banished),
            CountSpec::UpTo(2),
        );
        up_to_disj.is_disjunctive = true;
        let up_to_disj_states = compute_active_zone_states(&[up_to_disj]);
        assert_eq!(
            up_to_disj_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::Hand))
                .and_then(|s| s.badge_label.as_deref()),
            Some("≤2? OR")
        );

        // Tearlaments Scheiren (#572850) Step 5: multi-source non-wipe step in multi-action clause renders choice badges
        let scheiren_step5 = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Send),
            vec![DuelZone::Hand, DuelZone::GY, DuelZone::Field],
            Some(DuelZone::Deck),
            CountSpec::Exact(1),
        );
        let scheiren_states = compute_active_zone_states(&[scheiren_step5]);
        for z in [
            DuelZone::Hand,
            DuelZone::GY,
            DuelZone::MonsterZone,
            DuelZone::SpellTrapZone,
        ] {
            assert_eq!(
                scheiren_states
                    .get(&BoardZoneKey::new(BoardSide::Player, z))
                    .and_then(|s| s.badge_label.as_deref()),
                Some("1? OR")
            );
        }
        assert_eq!(
            scheiren_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::Deck))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );

        // Sinful Spoils of Subversion - Snake-Eye (#24081957): Step 2 anaphoric PlaceInZone inherits Field -> MonsterZone
        let snake_eye_doc = ygo_psct_core::compile_card_text(
            "Target 1 face-up monster on the field; place it face-up in its owner's Spell & Trap Zone as a Continuous Spell. You can only activate 1 \"Sinful Spoils of Subversion - Snake-Eye\" per turn.",
            None,
            None,
        );
        let snake_eye_steps: Vec<VisualStep> = snake_eye_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(snake_eye_steps.len(), 2);
        assert_eq!(snake_eye_steps[1].from_zones, vec![DuelZone::Field]);
        assert_eq!(snake_eye_steps[1].to_zone, Some(DuelZone::SpellTrapZone));
        let snake_eye_route = resolve_step_zone_route(&snake_eye_steps[1]);
        assert_eq!(
            snake_eye_route.sources,
            vec![
                BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone),
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::MonsterZone),
            ]
        );
        assert_eq!(
            snake_eye_route.destinations,
            vec![
                BoardZoneKey::new(BoardSide::Player, DuelZone::SpellTrapZone),
                BoardZoneKey::new(BoardSide::Opponent, DuelZone::SpellTrapZone),
            ]
        );

        // Triple Tactics Thrust (#35269904): inline conditional "or if your opponent controls a monster" does not pollute Deck source
        let thrust_doc = ygo_psct_core::compile_card_text(
            "If your opponent has activated a monster effect during this turn: Set 1 Normal Spell/Trap directly from your Deck, except \"Triple Tactics Thrust\", or if your opponent controls a monster, you can add it to your hand instead. That Set card cannot be activated this turn. You can only activate 1 \"Triple Tactics Thrust\" per turn.",
            None,
            None,
        );
        let thrust_steps: Vec<VisualStep> =
            thrust_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(thrust_steps.len(), 2);
        assert_eq!(thrust_steps[0].from_zones, vec![DuelZone::Deck]);
        assert_eq!(thrust_steps[0].to_zone, Some(DuelZone::SpellTrapZone));
        assert_eq!(thrust_steps[1].from_zones, vec![DuelZone::Deck]);
        assert_eq!(thrust_steps[1].to_zone, Some(DuelZone::Hand));

        // Explicit Field Spell Zone routing: steps mentioning "Field Zone" or "Field Spell" route directly to `DuelZone::Field`
        let mut field_spell_step = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            None,
            vec![DuelZone::Deck],
            Some(DuelZone::Field),
            CountSpec::Exact(1),
        );
        field_spell_step.sub_detail = SubActionDetail::PlaceInFieldZone;
        field_spell_step.subject_label =
            "place 1 Field Spell from your Deck face-up in your Field Zone".to_string();
        let field_spell_route = resolve_step_zone_route(&field_spell_step);
        assert_eq!(
            field_spell_route.sources,
            vec![BoardZoneKey::new(BoardSide::Player, DuelZone::Deck)]
        );
        assert_eq!(
            field_spell_route.destination,
            Some(BoardZoneKey::new(BoardSide::Player, DuelZone::Field))
        );
    }

    #[test]
    fn rim_compact_titles_and_collision_free_floating_badges_invariants() {
        // 1. Every narrow zone's `compact_title` leaves generous clearance before an 8-char corner pill (`"Up to +3"`).
        let max_pill_w = (8 * 9 / 2 + 10).clamp(24, 46);
        for spec in &BOARD_ZONE_SPECS {
            if spec.w < 200 {
                let est_title_w = (spec.compact_title.len() as i32) * 6;
                let title_right = spec.title_x + est_title_w;
                let pill_left = spec.x + spec.w - max_pill_w - 3;
                assert!(
                    title_right + 4 <= pill_left,
                    "Narrow zone {:?} compact_title '{}' (right={title_right}) too close to pill_left={pill_left}",
                    spec.key,
                    spec.compact_title
                );
            }
        }

        // 2. `resolve_collision_free_badge_pos` never intersects any rim strip, slot watermark strip,
        // center-corridor side indicator, EMZ box, or previously placed badge.
        let mut obstacles = Vec::new();
        obstacles.push(BadgeRect::new(143, 322, 68, 36));
        for emz in EMZ_SLOTS {
            obstacles.push(BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14));
        }
        for spec in &BOARD_ZONE_SPECS {
            obstacles.push(BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h));
        }

        let test_anchors = [
            (360, 340, "Effect: Take Control"),
            (312, 495, "Effect: Special Summon"),
            (360, 400, "Effect: Send (OR)"),
            (546, 350, "Cost: Detach"),
            (70, 396, "Effect: Negate"),
            (360, 280, "Cost: Target"),
        ];
        let mut placed = Vec::new();
        for &(ax, ay, label) in &test_anchors {
            let bw = compute_floating_badge_width(label);
            let (bx, by) = resolve_collision_free_badge_pos(ax, ay, bw, 18, &obstacles, &placed);
            let rect = BadgeRect::from_center(bx, by, bw, 18);
            assert!(rect.x >= 14 && rect.x + rect.w <= PLAYMAT_WIDTH - 14);
            assert!(rect.y >= 14 && rect.y + rect.h <= PLAYMAT_HEIGHT - 14);
            for obs in &obstacles {
                assert!(
                    !rect.intersects(obs, 2),
                    "Badge '{label}' at {rect:?} intersected obstacle {obs:?}"
                );
            }
            for prev in &placed {
                assert!(
                    !rect.intersects(prev, 4),
                    "Badge '{label}' at {rect:?} intersected placed badge {prev:?}"
                );
            }
            placed.push(rect);
        }
    }

    #[test]
    fn same_card_anaphoric_anchoring_and_distinct_slot_fanout_invariants() {
        let assert_overlay_badges_collision_free = |overlays: &BoardOverlayGeometry| {
            let (obstacles, obs_len) = build_playmat_badge_obstacles(
                overlays.chain_link_active,
                overlays.center_stage.as_ref().map(|c| c.rect),
            );
            let obs_slice = &obstacles[..obs_len];
            let mut pulse_rects: Vec<BadgeRect> = Vec::new();
            for p in &overlays.pulses {
                if !p.is_chain_link {
                    let r = BadgeRect::from_center(p.cx, p.cy, 40, 36);
                    if !pulse_rects.contains(&r) {
                        pulse_rects.push(r);
                    }
                }
            }
            let mut label_rects: Vec<(String, BadgeRect)> = Vec::new();
            for p in &overlays.pulses {
                if !p.badge_text.is_empty() {
                    label_rects.push((
                        p.badge_text.clone(),
                        BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18),
                    ));
                }
            }
            for a in &overlays.arcs {
                if a.show_badge && !a.badge_text.is_empty() {
                    label_rects.push((
                        a.badge_text.clone(),
                        BadgeRect::from_center(a.badge_x, a.badge_y, a.badge_w, 18),
                    ));
                }
            }
            for (idx, (label, rect)) in label_rects.iter().enumerate() {
                assert!(
                    rect.x >= 14 && rect.x + rect.w <= PLAYMAT_WIDTH - 14,
                    "Badge '{label}' X out of bounds: {rect:?}"
                );
                assert!(
                    rect.y >= 14 && rect.y + rect.h <= PLAYMAT_HEIGHT - 14,
                    "Badge '{label}' Y out of bounds: {rect:?}"
                );
                for obs in obs_slice {
                    assert!(
                        !rect.intersects(obs, 2),
                        "Badge '{label}' at {rect:?} intersected rim/corridor/chain-link obstacle {obs:?}"
                    );
                }
                for pr in &pulse_rects {
                    assert!(
                        !rect.intersects(pr, 4),
                        "Badge '{label}' at {rect:?} intersected pulse circle {pr:?}"
                    );
                }
                for (other_label, other_rect) in label_rects.iter().skip(idx + 1) {
                    assert!(
                        !rect.intersects(other_rect, 4),
                        "Badge '{label}' at {rect:?} collided with '{other_label}' at {other_rect:?}"
                    );
                }
            }
        };

        // 1. Red-Eyes Dark Dragoon (#37818794) Effect ④ end-to-end:
        // Omni-negate uses the center-corridor Chain Link (`Any Zone`) node, emits ONE single
        // Destroy arrow from the exact Chain Link Negate center into O.GY (with no false Opponent
        // Field highlights), and surfaces `"If negated → Destroy"` & `"If destroyed → Gain ATK/DEF"`
        // causal gates on dependent badges.
        let dragoon_text = "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.";
        let dragoon_doc = ygo_psct_core::compile_card_text(
            dragoon_text,
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::FUSION
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let dragoon_steps: Vec<VisualStep> = dragoon_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let discard_pos = dragoon_steps
            .iter()
            .position(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard)
            })
            .expect("Dragoon Effect 4 starts with Cost: Discard");
        let effect4_full = &dragoon_steps[discard_pos..];
        let effect4_resolution = &dragoon_steps[discard_pos + 1..];
        assert_eq!(effect4_full.len(), 4);
        assert_eq!(effect4_resolution.len(), 3);

        let opp_mz_center = resolve_zone_port(BoardSide::Opponent, DuelZone::MonsterZone, 0, 1);
        let opp_gy_center = resolve_zone_port(BoardSide::Opponent, DuelZone::GY, 0, 1);
        let opp_mz_zi = board_zone_spec_index(BoardSide::Opponent, DuelZone::MonsterZone);
        let opp_st_zi = board_zone_spec_index(BoardSide::Opponent, DuelZone::SpellTrapZone);
        let cl_center = (CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY);

        for slice in [effect4_resolution, effect4_full] {
            let zone_states = compute_active_zone_states(slice);
            assert_eq!(
                zone_states.get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                )),
                None,
                "Omni-negate must NOT falsely light up Opponent Monster Zones"
            );
            assert_eq!(
                zone_states.get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::SpellTrapZone
                )),
                None,
                "Omni-negate must NOT falsely light up Opponent Spell/Trap Zones"
            );
            assert_eq!(
                zone_states
                    .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                    .and_then(|s| s.badge_label.as_deref()),
                Some("+1"),
                "Chained destroy must still mark Opponent GY as +1"
            );

            let overlays = build_board_overlays(slice);
            assert!(overlays.chain_link_active);
            assert_eq!(overlays.port_totals[opp_mz_zi], 0);
            assert_eq!(overlays.port_totals[opp_st_zi], 0);

            let negate_pulse = overlays
                .pulses
                .iter()
                .find(|p| p.is_chain_link)
                .expect("Negate pulse anchored on Chain Link node");
            assert_eq!((negate_pulse.cx, negate_pulse.cy), cl_center);
            assert_eq!(negate_pulse.badge_text, "Effect: Negate Activation");

            let destroy_arcs: Vec<&ArcTransition> = overlays
                .arcs
                .iter()
                .filter(|a| a.kind == TransitionVisualKind::Destroy)
                .collect();
            assert_eq!(
                destroy_arcs.len(),
                1,
                "Omni-negate chained Destroy must emit ONE clean arrow from Chain Link to O.GY"
            );
            assert_eq!(
                (destroy_arcs[0].src_x, destroy_arcs[0].src_y),
                cl_center,
                "Destroy arrow must originate directly from exact center of Chain Link Negate ring"
            );
            assert_eq!(
                (destroy_arcs[0].dst_x, destroy_arcs[0].dst_y),
                opp_gy_center
            );
            assert_eq!(destroy_arcs[0].badge_text, "If negated → Destroy");

            let atk_pulse = overlays
                .pulses
                .iter()
                .find(|p| !p.is_chain_link)
                .expect("Self ATK gain pulse on Player MonsterZone");
            assert_eq!(atk_pulse.badge_text, "If destroyed → Gain ATK/DEF");

            assert_overlay_badges_collision_free(&overlays);
        }

        // 1a. Baronne de Fleur (#84815190) negate effect end-to-end:
        let baronne_doc = ygo_psct_core::compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can target 1 card on the field; destroy it. Once while face-up on the field, when a card or effect is activated (Quick Effect): You can negate the activation, and if you do, destroy that card.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::SYNCHRO
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let baronne_steps: Vec<VisualStep> = baronne_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let baronne_neg_pos = baronne_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Baronne negate step");
        let baronne_neg_slice = &baronne_steps[baronne_neg_pos..];
        let baronne_overlays = build_board_overlays(baronne_neg_slice);
        assert!(baronne_overlays.chain_link_active);
        assert_eq!(baronne_overlays.pulses.len(), 1);
        assert_eq!(
            (baronne_overlays.pulses[0].cx, baronne_overlays.pulses[0].cy),
            cl_center
        );
        assert_eq!(baronne_overlays.arcs.len(), 1);
        assert_eq!(
            (
                baronne_overlays.arcs[0].src_x,
                baronne_overlays.arcs[0].src_y
            ),
            cl_center
        );
        assert_eq!(
            (
                baronne_overlays.arcs[0].dst_x,
                baronne_overlays.arcs[0].dst_y
            ),
            opp_gy_center
        );
        assert_eq!(baronne_overlays.arcs[0].badge_text, "If negated → Destroy");
        assert_overlay_badges_collision_free(&baronne_overlays);

        // 1b. Standalone sequential `, then destroy that card` frame inherits Chain Link + causal gate from prior_steps.
        let mut neg_cl = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        neg_cl.negates_activation = true;
        neg_cl.is_any_zone_activation = true;
        neg_cl.from_controller = TargetController::OpponentControl;
        let mut then_destroy = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::Field],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        then_destroy.conjunction = Some(ConjunctionKind::Then);
        then_destroy.is_anaphoric = true;
        then_destroy.is_any_zone_activation_followup = true;
        then_destroy.from_controller = TargetController::OpponentControl;
        then_destroy.to_controller = TargetController::OpponentControl;

        let seq_overlays = build_board_overlays_with_context(&[neg_cl], &[then_destroy]);
        assert!(seq_overlays.chain_link_active);
        assert_eq!(seq_overlays.arcs.len(), 1);
        assert_eq!(
            (seq_overlays.arcs[0].src_x, seq_overlays.arcs[0].src_y),
            cl_center
        );
        assert_eq!(
            (seq_overlays.arcs[0].dst_x, seq_overlays.arcs[0].dst_y),
            opp_gy_center
        );
        assert_eq!(seq_overlays.arcs[0].badge_text, "If negated → Destroy");
        assert_overlay_badges_collision_free(&seq_overlays);

        // 2. Generic 3-step zone-targeted chain: Target -> Negate -> Destroy on Opponent MonsterZone
        // stays anchored on the board's Opponent MonsterZone center Slot 3 (NOT Chain Link).
        let mut target_step = make_step(
            StepTiming::Target,
            ActionKind::Target,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        target_step.from_controller = TargetController::OpponentControl;
        target_step.affected_controller = TargetController::OpponentControl;

        let mut negate_step = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        negate_step.from_controller = TargetController::OpponentControl;
        negate_step.affected_controller = TargetController::OpponentControl;
        negate_step.is_anaphoric = true;

        let mut destroy_anaphoric = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        destroy_anaphoric.from_controller = TargetController::OpponentControl;
        destroy_anaphoric.to_controller = TargetController::OpponentControl;
        destroy_anaphoric.affected_controller = TargetController::OpponentControl;
        destroy_anaphoric.is_anaphoric = true;
        destroy_anaphoric.conjunction = Some(ConjunctionKind::AndIfYouDo);

        let chain_overlays = build_board_overlays(&[
            target_step.clone(),
            negate_step.clone(),
            destroy_anaphoric.clone(),
        ]);
        assert!(!chain_overlays.chain_link_active);
        assert_eq!(chain_overlays.port_totals[opp_mz_zi], 2);
        assert_eq!(chain_overlays.pulses.len(), 2);
        assert_eq!(chain_overlays.arcs.len(), 1);
        assert_ne!(
            (chain_overlays.pulses[0].cx, chain_overlays.pulses[0].cy),
            (chain_overlays.pulses[1].cx, chain_overlays.pulses[1].cy),
            "Simultaneous in-place pulses on a 5-slot zone must fan onto distinct slots"
        );
        assert_eq!(
            (chain_overlays.arcs[0].src_x, chain_overlays.arcs[0].src_y),
            (chain_overlays.pulses[1].cx, chain_overlays.pulses[1].cy),
            "Anaphoric outgoing transition must still originate from its predecessor's exact slot"
        );
        assert_eq!(chain_overlays.arcs[0].badge_text, "If negated → Destroy");
        assert_overlay_badges_collision_free(&chain_overlays);

        // 3. Non-conditional simultaneous conjunctions (`Also` / `And`) must NOT emit `If ... →`.
        let mut draw_also = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Draw),
            vec![DuelZone::Deck],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        draw_also.conjunction = Some(ConjunctionKind::Also);
        let also_overlays = build_board_overlays(&[destroy_anaphoric.clone(), draw_also]);
        let draw_also_arc = also_overlays
            .arcs
            .iter()
            .find(|a| a.badge_text.ends_with("Draw"))
            .expect("Also draw arc");
        assert_eq!(draw_also_arc.badge_text, "Effect: Draw");

        let mut draw_and = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Draw),
            vec![DuelZone::Deck],
            Some(DuelZone::Hand),
            CountSpec::Exact(1),
        );
        draw_and.conjunction = Some(ConjunctionKind::And);
        let and_overlays = build_board_overlays(&[destroy_anaphoric.clone(), draw_and]);
        let draw_and_arc = and_overlays
            .arcs
            .iter()
            .find(|a| a.badge_text.ends_with("Draw"))
            .expect("And draw arc");
        assert_eq!(draw_and_arc.badge_text, "Effect: Draw");

        // 4. Generic Target -> Destroy and Negate -> Banish pairs co-locate on center Slot 3
        let td_overlays = build_board_overlays(&[target_step, destroy_anaphoric.clone()]);
        assert_eq!(td_overlays.port_totals[opp_mz_zi], 1);
        assert_eq!(
            (td_overlays.pulses[0].cx, td_overlays.pulses[0].cy),
            (td_overlays.arcs[0].src_x, td_overlays.arcs[0].src_y)
        );
        assert_overlay_badges_collision_free(&td_overlays);

        let mut negate_first = negate_step;
        negate_first.is_anaphoric = false;
        let mut banish_anaphoric = destroy_anaphoric.clone();
        banish_anaphoric.move_reason = Some(MoveReason::Banish);
        banish_anaphoric.to_zone = Some(DuelZone::Banished);
        let nb_overlays = build_board_overlays(&[negate_first.clone(), banish_anaphoric]);
        assert_eq!(nb_overlays.port_totals[opp_mz_zi], 1);
        assert_eq!(
            (nb_overlays.pulses[0].cx, nb_overlays.pulses[0].cy),
            (nb_overlays.arcs[0].src_x, nb_overlays.arcs[0].src_y)
        );
        assert_overlay_badges_collision_free(&nb_overlays);

        // 5. Two independent non-anaphoric steps on the same zone MUST still allocate distinct slots and fan out
        let mut indep_destroy = destroy_anaphoric.clone();
        indep_destroy.is_anaphoric = false;
        indep_destroy.conjunction = None;
        let mut indep_banish = indep_destroy.clone();
        indep_banish.move_reason = Some(MoveReason::Banish);
        indep_banish.to_zone = Some(DuelZone::Banished);

        let indep_overlays = build_board_overlays(&[indep_destroy, indep_banish.clone()]);
        assert_eq!(indep_overlays.port_totals[opp_mz_zi], 2);
        assert_eq!(indep_overlays.arcs.len(), 2);
        assert_ne!(
            (indep_overlays.arcs[0].src_x, indep_overlays.arcs[0].src_y),
            (indep_overlays.arcs[1].src_x, indep_overlays.arcs[1].src_y),
            "Independent non-anaphoric steps on the same zone must fan out to separate slots"
        );
        assert_eq!(
            (indep_overlays.arcs[0].src_x, indep_overlays.arcs[0].src_y),
            resolve_zone_port(BoardSide::Opponent, DuelZone::MonsterZone, 0, 2)
        );
        assert_eq!(
            (indep_overlays.arcs[1].src_x, indep_overlays.arcs[1].src_y),
            resolve_zone_port(BoardSide::Opponent, DuelZone::MonsterZone, 1, 2)
        );

        // 6. Mixed: co-located (Negate -> Destroy that card) + independent non-anaphoric Banish
        // Negate & Destroy share slot 0 of 2, while independent Banish fans out to slot 1 of 2.
        let mixed_overlays = build_board_overlays(&[negate_first, destroy_anaphoric, indep_banish]);
        assert_eq!(mixed_overlays.port_totals[opp_mz_zi], 2);
        assert_eq!(
            (mixed_overlays.pulses[0].cx, mixed_overlays.pulses[0].cy),
            (mixed_overlays.arcs[0].src_x, mixed_overlays.arcs[0].src_y)
        );
        assert_ne!(
            (mixed_overlays.arcs[0].src_x, mixed_overlays.arcs[0].src_y),
            (mixed_overlays.arcs[1].src_x, mixed_overlays.arcs[1].src_y)
        );
        assert_overlay_badges_collision_free(&mixed_overlays);

        // 7. Toadally Awesome (#90809975): Negate -> and if you do, Destroy -> then Set.
        // Once Destroy moves the negated card to GY (`to_zone.is_some()`), the subsequent `, then Set`
        // step MUST NOT inherit Chain Link (both in full-card list flags and in standalone frame context).
        let toad_doc = ygo_psct_core::compile_card_text(
            "2 Level 2 Aqua monsters\nOnce per turn, during the Standby Phase: You can detach 1 material from this card; Special Summon 1 \"Frog\" monster from your Deck. Once per turn, when your opponent activates a Spell/Trap Card, or monster effect (Quick Effect): You can send 1 Aqua monster from your hand or face-up field to the GY; negate the activation, and if you do, destroy that card, then you can Set it to your field. If this card is sent to the GY: You can target 1 WATER monster in your GY; add it to your hand.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let toad_steps: Vec<VisualStep> =
            toad_doc.all_visual_steps().into_iter().cloned().collect();
        let toad_neg_idx = toad_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Toadally Awesome negate step");
        let toad_destroy_idx = toad_neg_idx + 1;
        let toad_set_idx = toad_neg_idx + 2;
        assert_eq!(
            toad_steps[toad_destroy_idx].move_reason,
            Some(MoveReason::Destroy)
        );
        assert_eq!(toad_steps[toad_destroy_idx].to_zone, Some(DuelZone::GY));
        assert_eq!(toad_steps[toad_set_idx].move_reason, Some(MoveReason::Set));
        assert_eq!(
            toad_steps[toad_set_idx].conjunction,
            Some(ConjunctionKind::Then)
        );

        let all_toad_flags = resolve_chain_link_step_flags(&[], &toad_steps);
        assert!(all_toad_flags[toad_neg_idx]);
        assert!(all_toad_flags[toad_destroy_idx]);
        assert!(
            !all_toad_flags[toad_set_idx],
            "Toadally Awesome `, then Set` must NOT inherit Chain Link after Destroy moved the card to GY"
        );

        let toad_set_overlays = build_board_overlays_with_context(
            &toad_steps[..toad_set_idx],
            &toad_steps[toad_set_idx..=toad_set_idx],
        );
        assert!(
            !toad_set_overlays.chain_link_active,
            "Standalone `, then Set` frame must NOT activate Chain Link after prior Destroy moved the card to GY"
        );
        assert_overlay_badges_collision_free(&toad_set_overlays);

        // 8. Cross-effect boundary isolation: an independent subsequent effect starting with a
        // non-targeted anaphoric resolution step (`conjunction == None`) right after a Chain Link
        // negate with `to_zone == None` must NOT inherit Chain Link.
        let mut neg_no_move = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        neg_no_move.is_any_zone_activation = true;
        neg_no_move.negates_activation = true;

        let mut next_effect_anaphoric = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::GY],
            Some(DuelZone::Banished),
            CountSpec::Exact(1),
        );
        next_effect_anaphoric.conjunction = None;
        next_effect_anaphoric.is_anaphoric = true;
        next_effect_anaphoric.is_any_zone_activation_followup = true;

        let boundary_flags =
            resolve_chain_link_step_flags(&[], &[neg_no_move, next_effect_anaphoric]);
        assert_eq!(
            boundary_flags,
            vec![true, false],
            "Anaphoric step with conjunction == None marks a new effect and must NOT bleed onto Chain Link"
        );

        // 9. Chain Link removal arc geometric clearance invariant (Dragoon -> O.GY, Invoked Mechaba -> O.BAN, and O.DCK):
        // Every sampled point along the SVG cubic Bezier path must clear `"CHAIN LINK"` header text,
        // `"ANY ZONE"` / `"Field · Hand · GY · Banish"` footer text, `EMZ Left`, `"OPP MONSTER ZONES (1–5)"`
        // rim title, `▲ OPPONENT / ▼ YOU` center divider, `O.GY`/`O.BAN` rims, and `MAIN MONSTER ZONES (1–5)`.
        type Pt = (f32, f32);
        type CubicSeg = (Pt, Pt, Pt, Pt);
        let eval_cubic = |p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f32| {
            let u = 1.0 - t;
            (
                u * u * u * p0.0
                    + 3.0 * u * u * t * p1.0
                    + 3.0 * u * t * t * p2.0
                    + t * t * t * p3.0,
                u * u * u * p0.1
                    + 3.0 * u * u * t * p1.1
                    + 3.0 * u * t * t * p2.1
                    + t * t * t * p3.1,
            )
        };
        let parse_chain_link_cubic_segments = |d: &str| -> Vec<CubicSeg> {
            let nums: Vec<f32> = d
                .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
                .filter(|s| !s.is_empty())
                .map(|s| s.parse::<f32>().expect("numeric SVG coordinate"))
                .collect();
            match nums.as_slice() {
                [x0, y0, x1, y1, x2, y2, mx, my, x4, y4, x3, y3] => {
                    let p0 = (*x0, *y0);
                    let c1 = (*x1, *y1);
                    let c2 = (*x2, *y2);
                    let mid = (*mx, *my);
                    let c3 = (2.0 * mid.0 - c2.0, 2.0 * mid.1 - c2.1);
                    let c4 = (*x4, *y4);
                    let p3 = (*x3, *y3);
                    vec![(p0, c1, c2, mid), (mid, c3, c4, p3)]
                }
                [x0, y0, x1, y1, x2, y2, x3, y3] => {
                    vec![((*x0, *y0), (*x1, *y1), (*x2, *y2), (*x3, *y3))]
                }
                _ => panic!("Unexpected SVG cubic Bezier path `{d}`"),
            }
        };
        let text_and_chrome_obstacles = [
            ("CHAIN_LINK_TEXT", BadgeRect::new(326, 296, 68, 16)),
            ("ANY_ZONE_TEXT", BadgeRect::new(332, 360, 56, 12)),
            ("ANY_ZONE_SUB", BadgeRect::new(314, 373, 92, 11)),
            ("EMZ_LEFT_FULL", BadgeRect::new(240, 293, 58, 82)),
            ("OPP_MZ_TITLE", BadgeRect::new(130, 270, 148, 16)),
            ("OPP_ST_TITLE", BadgeRect::new(130, 168, 170, 16)),
            ("OPP_YOU_BADGE", BadgeRect::new(143, 322, 68, 36)),
            ("PL_MZ_TITLE", BadgeRect::new(130, 394, 148, 16)),
            ("O_GY_RIM", BadgeRect::new(22, 270, 96, 16)),
            ("O_DCK_RIM", BadgeRect::new(22, 168, 96, 16)),
            ("O_BAN_RIM", BadgeRect::new(22, 372, 96, 16)),
        ];
        let assert_chain_link_arc_clears_labels = |label: &str, d_path: &str| {
            let segs = parse_chain_link_cubic_segments(d_path);
            for (p0, p1, p2, p3) in segs {
                for i in 0..=160 {
                    let t = (i as f32) / 160.0;
                    let (x, y) = eval_cubic(p0, p1, p2, p3, t);
                    for (obs_name, obs) in &text_and_chrome_obstacles {
                        let pad = 3.0_f32;
                        let inside = x >= (obs.x as f32) - pad
                            && x <= ((obs.x + obs.w) as f32) + pad
                            && y >= (obs.y as f32) - pad
                            && y <= ((obs.y + obs.h) as f32) + pad;
                        assert!(
                            !inside,
                            "{label} arc `{d_path}` passed through {obs_name} ({obs:?}) at ({x:.1}, {y:.1})"
                        );
                    }
                }
            }
        };

        // Dragoon -> O.GY
        let dragoon_res_overlays = build_board_overlays(effect4_resolution);
        assert_chain_link_arc_clears_labels("Dragoon O.GY", &dragoon_res_overlays.arcs[0].d_path);

        // Invoked Mechaba (#75286621) -> O.BAN
        let mechaba_doc = ygo_psct_core::compile_card_text(
            "\"Aleister the Invoker\" + 1 LIGHT monster\nOnce per turn, when a Spell/Trap Card, or monster effect, is activated (Quick Effect): You can send the same type of card (Monster, Spell, or Trap) from your hand to the GY; negate the activation, and if you do, banish that card.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::FUSION
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let mechaba_steps: Vec<VisualStep> = mechaba_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let mechaba_neg_idx = mechaba_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Invoked Mechaba negate step");
        let mechaba_overlays = build_board_overlays(&mechaba_steps[mechaba_neg_idx..]);
        assert!(mechaba_overlays.chain_link_active);
        assert_eq!(mechaba_overlays.arcs.len(), 1);
        assert_eq!(mechaba_overlays.arcs[0].badge_text, "If negated → Banish");
        assert_chain_link_arc_clears_labels(
            "Invoked Mechaba O.BAN",
            &mechaba_overlays.arcs[0].d_path,
        );
        assert_overlay_badges_collision_free(&mechaba_overlays);

        // Chain Link -> O.DCK (including Tearlaments Cryme #1329620 live card path & clearance across OPP_ST_TITLE)
        let opp_dck = resolve_zone_port(BoardSide::Opponent, DuelZone::Deck, 0, 1);
        let (dck_path, _) = build_chain_link_arc_path(opp_dck.0, opp_dck.1, 0);
        assert_chain_link_arc_clears_labels("Chain Link O.DCK (t_idx=0)", &dck_path);
        let (dck_path_1, _) = build_chain_link_arc_path(opp_dck.0, opp_dck.1, 1);
        assert_chain_link_arc_clears_labels("Chain Link O.DCK (t_idx=1)", &dck_path_1);

        let cryme_doc = ygo_psct_core::compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated, while you control a \"Tearlaments\" monster or \"Visas Starfrost\": Negate the activation, and if you do, shuffle that card into the Deck, then send 1 monster from your hand to the GY. If this card is sent to the GY by card effect: You can target 1 of your banished \"Tearlaments\" monsters; add it to your hand. You can only use 1 \"Tearlaments Cryme\" effect per turn, and only once that turn.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let cryme_steps: Vec<VisualStep> =
            cryme_doc.all_visual_steps().into_iter().cloned().collect();
        let cryme_overlays = build_board_overlays(&cryme_steps[..2]);
        assert!(cryme_overlays.chain_link_active);
        assert_eq!(cryme_overlays.arcs.len(), 1);
        assert_eq!(cryme_overlays.arcs[0].badge_text, "If negated → Return");
        assert_eq!(
            (cryme_overlays.arcs[0].dst_x, cryme_overlays.arcs[0].dst_y),
            opp_dck
        );
        assert_chain_link_arc_clears_labels(
            "Tearlaments Cryme O.DCK",
            &cryme_overlays.arcs[0].d_path,
        );
        assert_overlay_badges_collision_free(&cryme_overlays);

        // 10. Friendly-target activation omni-negates:
        // Mist Valley Apex Avian (#29587993): Return friendly target (Field -> Hand) + Negate on Chain Link
        // + Destroy from Chain Link -> O.GY (NOT player field -> P.GY).
        let apex_doc = ygo_psct_core::compile_card_text(
            "Once per Chain, when a card or effect is activated (Quick Effect): You can target 1 \"Mist Valley\" card you control; return that target to the hand, and if you do, negate the activation, and if you do that, destroy it.",
            Some(
                ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let apex_steps: Vec<VisualStep> =
            apex_doc.all_visual_steps().into_iter().cloned().collect();
        let apex_ret_idx = apex_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Return))
            .expect("Apex Avian Return step");
        let apex_res = &apex_steps[apex_ret_idx..];
        let apex_flags = resolve_chain_link_step_flags(&apex_steps[..apex_ret_idx], apex_res);
        assert_eq!(
            apex_flags,
            vec![false, true, true],
            "Apex Avian: Return is physical field, Negate + Destroy are Chain Link"
        );
        let apex_overlays =
            build_board_overlays_with_context(&apex_steps[..apex_ret_idx], apex_res);
        assert!(apex_overlays.chain_link_active);
        let apex_destroy_arc = apex_overlays
            .arcs
            .iter()
            .find(|a| a.badge_text == "If negated → Destroy")
            .expect("Apex Avian Chain Link destroy arc");
        assert_eq!(
            (apex_destroy_arc.src_x, apex_destroy_arc.src_y),
            (CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY),
            "Apex Avian Destroy arc must originate from Chain Link center"
        );
        assert!(
            apex_destroy_arc.dst_y < PLAYMAT_CENTER_Y,
            "Apex Avian Destroy arc must route to Opponent GY (upper half), got dst_y={}",
            apex_destroy_arc.dst_y
        );

        // Subterror Fiendess (#74762582): Negate on Chain Link, then flip the targeted friendly monster
        // on Player's Monster Zone (NOT Chain Link).
        let fiendess_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): You can send this card from your hand or field to the GY, then target 1 \"Subterror\" monster you control; negate the activation, then change the targeted monster to face-down Defense Position.",
            Some(
                ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let fiendess_steps: Vec<VisualStep> = fiendess_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let fiendess_neg_idx = fiendess_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Subterror Fiendess Negate step");
        let fiendess_flip_idx = fiendess_steps
            .iter()
            .position(|s| s.action == ActionKind::ChangePosition)
            .expect("Subterror Fiendess ChangePosition step");
        let fiendess_all_flags = resolve_chain_link_step_flags(&[], &fiendess_steps);
        assert!(fiendess_all_flags[fiendess_neg_idx]);
        assert!(
            !fiendess_all_flags[fiendess_flip_idx],
            "Subterror Fiendess `, then change the targeted monster` must NOT inherit Chain Link"
        );
        let fiendess_flip_standalone = resolve_chain_link_step_flags(
            &fiendess_steps[..fiendess_flip_idx],
            &fiendess_steps[fiendess_flip_idx..=fiendess_flip_idx],
        );
        assert_eq!(fiendess_flip_standalone, vec![false]);

        // Canonical forward state-machine parity: an intervening non-self, `to_zone == None` step
        // (e.g., `Negate -> then ChangePosition(SelfControl) -> then Destroy(anaphoric)`) must yield
        // identical flags whether evaluated across the full slice or partitioned at any index `k`.
        let mut parity_neg = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        parity_neg.negates_activation = true;
        parity_neg.is_any_zone_activation = true;
        parity_neg.from_controller = TargetController::OpponentControl;

        let mut parity_flip = make_step(
            StepTiming::Resolution,
            ActionKind::ChangePosition,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        parity_flip.conjunction = Some(ConjunctionKind::Then);
        parity_flip.from_controller = TargetController::SelfControl;
        parity_flip.targets_self = false;

        let mut parity_destroy = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::Field],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        parity_destroy.conjunction = Some(ConjunctionKind::Then);
        parity_destroy.is_anaphoric = true;
        parity_destroy.is_any_zone_activation_followup = true;
        parity_destroy.from_controller = TargetController::OpponentControl;
        parity_destroy.to_controller = TargetController::OpponentControl;

        let parity_steps = [parity_neg, parity_flip, parity_destroy];
        let parity_full = resolve_chain_link_step_flags(&[], &parity_steps);
        assert_eq!(
            parity_full,
            vec![true, false, false],
            "Intervening non-self ChangePosition must break Chain Link inheritance for later steps"
        );
        for k in 0..=parity_steps.len() {
            let split = resolve_chain_link_step_flags(&parity_steps[..k], &parity_steps[k..]);
            assert_eq!(
                split,
                parity_full[k..],
                "resolve_chain_link_step_flags must match full-list evaluation at split index {k}"
            );
        }

        // Mannadium Reframing (#18158393): standalone `, then` destroy after multi-comma leading `if`
        // guard must remain anchored on Chain Link and route to Opponent GY (never Player Field/GY).
        let reframing_doc = ygo_psct_core::compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a Synchro Monster: Negate the activation, then if you have \"Visas Starfrost\", or a monster with 1500 ATK/2100 DEF, on your field or in your GY, you can destroy that negated card.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let reframing_steps: Vec<VisualStep> = reframing_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let reframing_destroy_idx = reframing_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Mannadium Reframing Destroy step");
        let reframing_prior = &reframing_steps[..reframing_destroy_idx];
        let reframing_destroy_slice =
            &reframing_steps[reframing_destroy_idx..=reframing_destroy_idx];
        let reframing_states =
            compute_active_zone_states_with_context(reframing_prior, reframing_destroy_slice);
        assert_eq!(
            reframing_states.get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)),
            None,
            "Mannadium Reframing Step 2 must NOT light up Player MonsterZone"
        );
        assert_eq!(
            reframing_states.get(&BoardZoneKey::new(
                BoardSide::Player,
                DuelZone::SpellTrapZone
            )),
            None,
            "Mannadium Reframing Step 2 must NOT light up Player SpellTrapZone"
        );
        assert_eq!(
            reframing_states.get(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)),
            None,
            "Mannadium Reframing Step 2 must NOT route into Player GY"
        );
        assert_eq!(
            reframing_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1"),
            "Mannadium Reframing Step 2 must mark Opponent GY as +1"
        );
        let reframing_overlays =
            build_board_overlays_with_context(reframing_prior, reframing_destroy_slice);
        assert!(reframing_overlays.chain_link_active);
        assert_eq!(reframing_overlays.arcs.len(), 1);
        assert_eq!(
            (
                reframing_overlays.arcs[0].src_x,
                reframing_overlays.arcs[0].src_y
            ),
            cl_center
        );
        assert_eq!(
            (
                reframing_overlays.arcs[0].dst_x,
                reframing_overlays.arcs[0].dst_y
            ),
            opp_gy_center
        );
        assert_eq!(
            reframing_overlays.arcs[0].badge_text,
            "If negated → Destroy"
        );
        assert_overlay_badges_collision_free(&reframing_overlays);

        // Time Thief Retrograde (#76587747): Negate + chained `attach that card to a "Time Thief"
        // Xyz Monster you control as material` must route directly from Chain Link to Player MonsterZone
        // (`+1`) with NO bogus Player GY source highlight.
        let retrograde_doc = ygo_psct_core::compile_card_text(
            "When a Spell/Trap Card is activated while you control a \"Time Thief\" Xyz Monster: Negate the activation, and if you do, attach that card to a \"Time Thief\" Xyz Monster you control as material.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let retrograde_steps: Vec<VisualStep> = retrograde_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let retrograde_neg_idx = retrograde_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Time Thief Retrograde Negate step");
        let retrograde_res = &retrograde_steps[retrograde_neg_idx..];
        let retrograde_states = compute_active_zone_states(retrograde_res);
        assert_eq!(
            retrograde_states.get(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)),
            None,
            "Time Thief Retrograde must NOT falsely highlight Player GY"
        );
        assert_eq!(
            retrograde_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1"),
            "Time Thief Retrograde must mark Player MonsterZone as +1"
        );
        let retrograde_overlays = build_board_overlays(retrograde_res);
        assert!(retrograde_overlays.chain_link_active);
        assert_eq!(retrograde_overlays.arcs.len(), 1);
        assert_eq!(
            (
                retrograde_overlays.arcs[0].src_x,
                retrograde_overlays.arcs[0].src_y
            ),
            cl_center,
            "Time Thief Retrograde Attach arrow must exit directly from Chain Link center"
        );
        assert_eq!(
            (
                retrograde_overlays.arcs[0].dst_x,
                retrograde_overlays.arcs[0].dst_y
            ),
            resolve_zone_port(BoardSide::Player, DuelZone::MonsterZone, 0, 1)
        );
        assert_eq!(
            retrograde_overlays.arcs[0].badge_text,
            "If negated → Attach"
        );
        assert_overlay_badges_collision_free(&retrograde_overlays);

        // Retort (#22747316): name-comparison `"with the same name as one in your Graveyard"` must
        // render Negate + Destroy on Chain Link -> Opponent GY without lighting up Opponent field zones.
        let retort_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a Spell/Trap Card with the same name as one in your Graveyard: Negate the activation, and if you do, destroy that card. Then you can add 1 card with that name from your Graveyard to your hand.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let retort_steps: Vec<VisualStep> =
            retort_doc.all_visual_steps().into_iter().cloned().collect();
        let retort_neg_idx = retort_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Retort Negate step");
        let retort_res = &retort_steps[retort_neg_idx..retort_neg_idx + 2];
        let retort_states = compute_active_zone_states(retort_res);
        assert_eq!(
            retort_states.get(&BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )),
            None
        );
        assert_eq!(
            retort_states.get(&BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::SpellTrapZone
            )),
            None
        );
        assert_eq!(
            retort_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1")
        );
        let retort_overlays = build_board_overlays(retort_res);
        assert!(retort_overlays.chain_link_active);
        assert_eq!(retort_overlays.arcs.len(), 1);
        assert_eq!(
            (retort_overlays.arcs[0].src_x, retort_overlays.arcs[0].src_y),
            cl_center
        );
        assert_eq!(
            (retort_overlays.arcs[0].dst_x, retort_overlays.arcs[0].dst_y),
            opp_gy_center
        );
        assert_eq!(retort_overlays.arcs[0].badge_text, "If negated → Destroy");
        assert_overlay_badges_collision_free(&retort_overlays);

        // Riryoku Field (#70344351) & Graydle Combat (#84442536): passive-voice activation conditions
        // with pre-verb relative targeting clauses (`that targets ... on the field / you control ...
        // is activated`) must activate Chain Link and route `If negated → Destroy` cleanly to O.GY
        // without highlighting Opponent Monster or Spell/Trap Zones.
        for (name, text) in [
            (
                "Riryoku Field",
                "When a Spell Card that targets exactly 1 monster on the field (and no other cards) is activated: Negate the activation, and if you do, destroy it.",
            ),
            (
                "Graydle Combat",
                "When a Spell/Trap Card, or monster effect, that targets exactly 1 \"Graydle\" monster you control (and no other cards) is activated: Activate 1 of these effects;\n● The activated effect becomes \"Destroy that monster\".\n● Negate the activation, and if you do, destroy that card.",
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(
                text,
                Some(
                    ygo_psct_core::types::CardType::TRAP
                        | ygo_psct_core::types::CardType::COUNTER,
                ),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let neg_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} must emit Negate step"));
            let res_slice = &steps[neg_idx..neg_idx + 2];
            let states = compute_active_zone_states(res_slice);
            assert_eq!(
                states.get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                )),
                None,
                "{name} must NOT light up Opponent MonsterZone"
            );
            assert_eq!(
                states.get(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::SpellTrapZone
                )),
                None,
                "{name} must NOT light up Opponent SpellTrapZone"
            );
            assert_eq!(
                states
                    .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                    .and_then(|s| s.badge_label.as_deref()),
                Some("+1"),
                "{name} must mark Opponent GY as +1"
            );
            let overlays = build_board_overlays(res_slice);
            assert!(
                overlays.chain_link_active,
                "{name} must activate Chain Link node"
            );
            assert_eq!(overlays.arcs.len(), 1);
            assert_eq!((overlays.arcs[0].src_x, overlays.arcs[0].src_y), cl_center);
            assert_eq!(
                (overlays.arcs[0].dst_x, overlays.arcs[0].dst_y),
                opp_gy_center
            );
            assert_eq!(overlays.arcs[0].badge_text, "If negated → Destroy");
            assert_overlay_badges_collision_free(&overlays);
        }

        // Red Reboot (#23002292) & Centaur Mina (#33129626): unqualified `Set that card` follow-ups
        // after omni-negate must route from Chain Link UP into Opponent's Spell/Trap Zone (`+1`),
        // NOT down into Player's Spell/Trap Zone.
        let opp_st_center = resolve_zone_port(BoardSide::Opponent, DuelZone::SpellTrapZone, 0, 1);
        for (name, text, card_type) in [
            (
                "Red Reboot",
                "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card face-down, then they can Set 1 other Trap directly from their Deck. For the rest of this turn after this card resolves, your opponent cannot activate Trap Cards. You can activate this card from your hand by paying half your LP.",
                ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER,
            ),
            (
                "Centaur Mina",
                "1 LIGHT Warrior monster + 1 Beast monster\nOnce per turn, during your turn, when your opponent activates a Trap Card (Quick Effect): You can negate the activation, and if you do, Set that card.",
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::FUSION
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(card_type), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let neg_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} Negate step"));
            let res_slice = &steps[neg_idx..neg_idx + 2];
            let states = compute_active_zone_states(res_slice);
            assert_eq!(
                states.get(&BoardZoneKey::new(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone
                )),
                None,
                "{name} must NOT light up Player Spell/Trap Zone"
            );
            assert_eq!(
                states
                    .get(&BoardZoneKey::new(
                        BoardSide::Opponent,
                        DuelZone::SpellTrapZone
                    ))
                    .and_then(|s| s.badge_label.as_deref()),
                Some("+1"),
                "{name} must mark Opponent Spell/Trap Zone as +1"
            );
            let overlays = build_board_overlays(res_slice);
            assert!(overlays.chain_link_active);
            assert_eq!(overlays.arcs.len(), 1);
            assert_eq!((overlays.arcs[0].src_x, overlays.arcs[0].src_y), cl_center);
            assert_eq!(
                (overlays.arcs[0].dst_x, overlays.arcs[0].dst_y),
                opp_st_center,
                "{name} `If negated → Set` arc must land on Opponent Spell/Trap Zone"
            );
            assert_eq!(overlays.arcs[0].badge_text, "If negated → Set");
            assert_overlay_badges_collision_free(&overlays);
        }

        // Number F0: Utopic Draco Future (#26973555): `, then, if that monster is on the field,
        // gain control of it` (`ActionKind::ChangeControl`) must NOT inherit Chain Link; it must
        // render a physical `OPP MONSTER ZONES -> MAIN MONSTER ZONES` transfer and reset the Chain
        // Link state machine cleanly.
        let draco_doc = ygo_psct_core::compile_card_text(
            "3 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1. This card is always treated as a \"Utopic Future\" card.)\nYou can also Xyz Summon this card by using \"Number F0: Utopic Future\" you control as material. (Transfer its materials to this card.) Cannot be destroyed by battle or card effects. Once per turn, when your opponent activates a monster effect (Quick Effect): You can detach 1 material from this card; negate the activation, then, if that monster is on the field, gain control of it.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let draco_steps: Vec<VisualStep> =
            draco_doc.all_visual_steps().into_iter().cloned().collect();
        let draco_neg_idx = draco_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Utopic Draco Future Negate step");
        let draco_ctrl_idx = draco_steps
            .iter()
            .position(|s| s.action == ActionKind::ChangeControl)
            .expect("Utopic Draco Future ChangeControl step");
        let draco_all_flags = resolve_chain_link_step_flags(&[], &draco_steps);
        assert!(draco_all_flags[draco_neg_idx]);
        assert!(
            !draco_all_flags[draco_ctrl_idx],
            "Utopic Draco Future ChangeControl step must NOT inherit Chain Link"
        );
        for k in 0..=draco_steps.len() {
            assert_eq!(
                resolve_chain_link_step_flags(&draco_steps[..k], &draco_steps[k..]),
                draco_all_flags[k..],
                "Utopic Draco Future split parity at index {k}"
            );
        }
        let draco_ctrl_prior = &draco_steps[..draco_ctrl_idx];
        let draco_ctrl_slice = &draco_steps[draco_ctrl_idx..=draco_ctrl_idx];
        let draco_ctrl_states =
            compute_active_zone_states_with_context(draco_ctrl_prior, draco_ctrl_slice);
        assert!(
            draco_ctrl_states.contains_key(&BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )),
            "Utopic Draco Future ChangeControl must highlight Opponent MonsterZone as source"
        );
        assert!(
            draco_ctrl_states
                .contains_key(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)),
            "Utopic Draco Future ChangeControl must highlight Player MonsterZone as destination"
        );
        let draco_ctrl_overlays =
            build_board_overlays_with_context(draco_ctrl_prior, draco_ctrl_slice);
        assert!(
            !draco_ctrl_overlays.chain_link_active,
            "Utopic Draco Future ChangeControl must NOT activate Chain Link node"
        );
        assert_eq!(draco_ctrl_overlays.arcs.len(), 1);
        assert_eq!(
            (
                draco_ctrl_overlays.arcs[0].src_x,
                draco_ctrl_overlays.arcs[0].src_y
            ),
            opp_mz_center,
            "Utopic Draco Future ChangeControl arc must originate from Opponent MonsterZone"
        );
        assert_eq!(
            (
                draco_ctrl_overlays.arcs[0].dst_x,
                draco_ctrl_overlays.arcs[0].dst_y
            ),
            resolve_zone_port(BoardSide::Player, DuelZone::MonsterZone, 0, 1),
            "Utopic Draco Future ChangeControl arc must land on Player MonsterZone"
        );
        assert_overlay_badges_collision_free(&draco_ctrl_overlays);

        // Emergeroid Call (#70628672): `then send all cards with the same name as that card from the
        // activating player's Deck and Extra Deck to the GY` must NOT inherit Chain Link; it must
        // highlight OPP DECK and OPP EXTRA as physical sources with arcs routing to O.GY.
        let emergeroid_doc = ygo_psct_core::compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a \"roid\" Fusion Monster: Negate the activation, then send all cards with the same name as that card from the activating player's Deck and Extra Deck to the GY. You can banish this card from the GY, then target 1 \"roid\" monster in your GY; add it to your hand. You can only use this effect of \"Emergeroid Call\" once per turn.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let emergeroid_steps: Vec<VisualStep> = emergeroid_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let emergeroid_neg_idx = emergeroid_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Emergeroid Call Negate step");
        let emergeroid_send_idx = emergeroid_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Emergeroid Call Send step");
        let emergeroid_all_flags = resolve_chain_link_step_flags(&[], &emergeroid_steps);
        assert!(emergeroid_all_flags[emergeroid_neg_idx]);
        assert!(
            !emergeroid_all_flags[emergeroid_send_idx],
            "Emergeroid Call Deck/ExtraDeck Send step must NOT inherit Chain Link"
        );
        for k in 0..=emergeroid_steps.len() {
            assert_eq!(
                resolve_chain_link_step_flags(&emergeroid_steps[..k], &emergeroid_steps[k..]),
                emergeroid_all_flags[k..],
                "Emergeroid Call split parity at index {k}"
            );
        }
        let emergeroid_send_prior = &emergeroid_steps[..emergeroid_send_idx];
        let emergeroid_send_slice = &emergeroid_steps[emergeroid_send_idx..=emergeroid_send_idx];
        let emergeroid_send_states =
            compute_active_zone_states_with_context(emergeroid_send_prior, emergeroid_send_slice);
        assert!(
            emergeroid_send_states
                .contains_key(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::Deck)),
            "Emergeroid Call Send must activate Opponent Deck as source"
        );
        assert!(
            emergeroid_send_states
                .contains_key(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::ExtraDeck)),
            "Emergeroid Call Send must activate Opponent Extra Deck as source"
        );
        assert!(
            emergeroid_send_states
                .contains_key(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)),
            "Emergeroid Call Send must activate Opponent GY as destination"
        );
        let emergeroid_send_overlays =
            build_board_overlays_with_context(emergeroid_send_prior, emergeroid_send_slice);
        assert!(
            !emergeroid_send_overlays.chain_link_active,
            "Emergeroid Call Send must NOT activate Chain Link node"
        );
        assert_eq!(
            emergeroid_send_overlays.arcs.len(),
            2,
            "Emergeroid Call Send must draw physical arcs from both OPP DECK and OPP EXTRA to O.GY"
        );
        assert!(
            emergeroid_send_overlays
                .arcs
                .iter()
                .all(|a| (a.src_x, a.src_y) != cl_center),
            "Emergeroid Call Send arcs must NOT originate from Chain Link center"
        );
        assert_overlay_badges_collision_free(&emergeroid_send_overlays);

        // Dark Magic Talisman (#71440209): `, and if you do, for the rest of this turn, negate the
        // activated effects of monsters with that same original name` must NOT inherit Chain Link
        // or stack a duplicate pulsing ring at `(360, 340)`.
        let talisman_doc = ygo_psct_core::compile_card_text(
            "You can activate this card the turn it was Set, by revealing 1 Spellcaster monster in your hand. When a monster effect is activated in response to the card or effect activation of a card that mentions \"Dark Magician\": Negate that effect, and if you do, for the rest of this turn, negate the activated effects of monsters with that same original name. If you Special Summon \"Dark Magician\" while this card is in your GY (except during the Damage Step): You can pay 2500 LP; Set this card.",
            Some(ygo_psct_core::types::CardType::TRAP),
            None,
        );
        let talisman_steps: Vec<VisualStep> = talisman_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let talisman_neg_indices: Vec<usize> = talisman_steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.action == ActionKind::Negate).then_some(i))
            .collect();
        assert_eq!(talisman_neg_indices.len(), 2);
        let talisman_all_flags = resolve_chain_link_step_flags(&[], &talisman_steps);
        assert!(talisman_all_flags[talisman_neg_indices[0]]);
        assert!(
            !talisman_all_flags[talisman_neg_indices[1]],
            "Dark Magic Talisman lingering negate step must NOT inherit Chain Link"
        );
        for k in 0..=talisman_steps.len() {
            assert_eq!(
                resolve_chain_link_step_flags(&talisman_steps[..k], &talisman_steps[k..]),
                talisman_all_flags[k..],
                "Dark Magic Talisman split parity at index {k}"
            );
        }
        let talisman_lingering_slice =
            &talisman_steps[talisman_neg_indices[1]..=talisman_neg_indices[1]];
        let talisman_lingering_overlays = build_board_overlays_with_context(
            &talisman_steps[..talisman_neg_indices[1]],
            talisman_lingering_slice,
        );
        assert!(
            !talisman_lingering_overlays.chain_link_active,
            "Dark Magic Talisman lingering negate step alone must NOT activate Chain Link"
        );
        let talisman_pair_overlays = build_board_overlays_with_context(
            &talisman_steps[..talisman_neg_indices[0]],
            &talisman_steps[talisman_neg_indices[0]..=talisman_neg_indices[1]],
        );
        let cl_pulses_on_pair = talisman_pair_overlays
            .pulses
            .iter()
            .filter(|p| (p.cx, p.cy) == cl_center)
            .count();
        assert_eq!(
            cl_pulses_on_pair, 1,
            "Dark Magic Talisman simultaneous negate pair must emit exactly 1 pulse on Chain Link center (never stacked duplicates)"
        );
        assert_overlay_badges_collision_free(&talisman_pair_overlays);

        // Chef's Special Recipe (#87955518): trailing `if you control a monster...` guard on Step 2
        // (`then you can destroy that card if you control...`) must anchor Step 2 on `#chain-link-node`,
        // route to Opponent's GY (`O.GY`), never highlight Player's MonsterZone/GY, and draw
        // `If negated → Destroy` from Chain Link center `(360, 340)` to `O.GY`.
        let recipe_doc = ygo_psct_core::compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a \"Nouvelles\" Ritual Monster: Negate the activation, then you can destroy that card if you control a monster that was Special Summoned by the effect of a \"Nouvelles\" monster. If you Special Summon \"Hungry Burger\": You can banish this card from your GY; Tribute as many monsters your opponent controls as possible. You can only use each effect of \"Chef's Special Recipe\" once per turn.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let recipe_steps: Vec<VisualStep> =
            recipe_doc.all_visual_steps().into_iter().cloned().collect();
        let recipe_neg_idx = recipe_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Chef's Special Recipe Negate step");
        let recipe_des_idx = recipe_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Chef's Special Recipe Destroy step");
        let recipe_all_flags = resolve_chain_link_step_flags(&[], &recipe_steps);
        assert!(recipe_all_flags[recipe_neg_idx]);
        assert!(
            recipe_all_flags[recipe_des_idx],
            "Chef's Special Recipe Step 2 (`destroy that card if you control...`) must anchor on Chain Link"
        );
        for k in 0..=recipe_steps.len() {
            assert_eq!(
                resolve_chain_link_step_flags(&recipe_steps[..k], &recipe_steps[k..]),
                recipe_all_flags[k..],
                "Chef's Special Recipe split parity at index {k}"
            );
        }
        let recipe_des_prior = &recipe_steps[..recipe_des_idx];
        let recipe_des_slice = &recipe_steps[recipe_des_idx..=recipe_des_idx];
        let recipe_des_states =
            compute_active_zone_states_with_context(recipe_des_prior, recipe_des_slice);
        assert!(
            recipe_des_states.contains_key(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY)),
            "Chef's Special Recipe Step 2 must activate Opponent GY as destination"
        );
        assert!(
            !recipe_des_states
                .contains_key(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)),
            "Chef's Special Recipe Step 2 must NOT highlight Player's Monster Zone"
        );
        assert!(
            !recipe_des_states.contains_key(&BoardZoneKey::new(BoardSide::Player, DuelZone::GY)),
            "Chef's Special Recipe Step 2 must NOT highlight Player's GY"
        );
        let recipe_des_overlays =
            build_board_overlays_with_context(recipe_des_prior, recipe_des_slice);
        assert!(
            recipe_des_overlays.chain_link_active,
            "Chef's Special Recipe Step 2 must activate `#chain-link-node`"
        );
        assert_eq!(recipe_des_overlays.arcs.len(), 1);
        assert_eq!(
            (
                recipe_des_overlays.arcs[0].src_x,
                recipe_des_overlays.arcs[0].src_y
            ),
            cl_center
        );
        assert_eq!(
            recipe_des_overlays.arcs[0].badge_text, "If negated → Destroy",
            "Chef's Special Recipe Step 2 arc must carry causal gate label `If negated → Destroy`"
        );
        assert_chain_link_arc_clears_labels(
            "Chef's Special Recipe O.GY",
            &recipe_des_overlays.arcs[0].d_path,
        );
        assert_overlay_badges_collision_free(&recipe_des_overlays);

        // Number 90: Galaxy-Eyes Photon Lord (#8165596): `negate that monster's effect, and if the
        // detached material was a "Galaxy" card, destroy that card` must activate `#chain-link-node`
        // for both Negate and chained Destroy, routing directly from `(360, 340)` to `O.GY`.
        let n90_doc = ygo_psct_core::compile_card_text(
            "2 Level 8 monsters\nIf this card has a \"Photon\" card as material, it cannot be destroyed by card effects. You can only use each of the following effects of \"Number 90: Galaxy-Eyes Photon Lord\" once per turn.\n● When an opponent's monster activates its effect (Quick Effect): You can detach 1 material from this card; negate that monster's effect, and if the detached material was a \"Galaxy\" card, destroy that card.\n● During your opponent's turn (Quick Effect): You can take 1 \"Photon\" or \"Galaxy\" card from your Deck, and either add it to your hand or attach it to this card as material.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let n90_steps: Vec<VisualStep> = n90_doc.all_visual_steps().into_iter().cloned().collect();
        let n90_neg_idx = n90_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Number 90 Negate step");
        let n90_des_idx = n90_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Number 90 Destroy step");
        let n90_all_flags = resolve_chain_link_step_flags(&[], &n90_steps);
        assert!(n90_all_flags[n90_neg_idx]);
        assert!(n90_all_flags[n90_des_idx]);
        let n90_overlays = build_board_overlays_with_context(
            &n90_steps[..n90_neg_idx],
            &n90_steps[n90_neg_idx..=n90_des_idx],
        );
        assert!(
            n90_overlays.chain_link_active,
            "Number 90 Negate+Destroy frame must activate `#chain-link-node`"
        );
        assert_eq!(n90_overlays.arcs.len(), 1);
        assert_eq!(
            (n90_overlays.arcs[0].src_x, n90_overlays.arcs[0].src_y),
            cl_center
        );
        assert_overlay_badges_collision_free(&n90_overlays);

        // Linguriboh (#24842059): `negate that card's effect, and if you do, banish it`
        // must activate `#chain-link-node` and route `If negated → Banish` from `(360, 340)` to `O.BAN`.
        let linguri_doc = ygo_psct_core::compile_card_text(
            "1 Level 4 or lower Cyberse monster\nWhen your opponent activates a Trap Card (Quick Effect): You can Tribute this card; negate that card's effect, and if you do, banish it.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::LINK
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let linguri_steps: Vec<VisualStep> = linguri_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let linguri_neg_idx = linguri_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Linguriboh Negate step");
        let linguri_ban_idx = linguri_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Linguriboh Banish step");
        let linguri_overlays = build_board_overlays_with_context(
            &linguri_steps[..linguri_neg_idx],
            &linguri_steps[linguri_neg_idx..=linguri_ban_idx],
        );
        assert!(linguri_overlays.chain_link_active);
        assert_eq!(linguri_overlays.arcs.len(), 1);
        assert_eq!(
            (
                linguri_overlays.arcs[0].src_x,
                linguri_overlays.arcs[0].src_y
            ),
            cl_center
        );
        assert_eq!(linguri_overlays.arcs[0].badge_text, "If negated → Banish");
        assert_overlay_badges_collision_free(&linguri_overlays);

        // Bystial Dis Pater (#27572350), Libromancer Intervention (#44889144), Illusion of Chaos
        // (#12266229), and Chain Hole (#9581215): each activation negate activates `#chain-link-node`,
        // and Chain Hole's comparative Hand/Deck Banish follow-up stays off `#chain-link-node`.
        let cl_negate_board_cases = [
            (
                "Bystial Dis Pater",
                "1 Tuner + 1+ non-Tuner Dragon monsters\nYou can target 1 banished LIGHT or DARK monster; Special Summon it to your field. When your opponent activates a monster effect (Quick Effect): You can target 1 banished card; shuffle it into the Deck, then if you shuffled it into your Deck, destroy that monster, or if you shuffled it into your opponent's Deck, negate that activated effect. You can only use each effect of \"Bystial Dis Pater\" once per turn.",
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::SYNCHRO
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            (
                "Libromancer Intervention",
                "When your opponent activates a card or effect: Target 1 \"Libromancer\" Ritual Monster you control; return it to the hand, and if you do, negate that activated effect, then you can Special Summon 1 \"Libromancer\" monster from your hand or GY. You can only activate 1 \"Libromancer Intervention\" per turn.",
                ygo_psct_core::types::CardType::TRAP,
            ),
            (
                "Illusion of Chaos",
                "You can Ritual Summon this card with \"Chaos Form\". You can reveal this card in your hand; add 1 \"Dark Magician\", or 1 non-Ritual Monster that mentions it, from your Deck to your hand, then place 1 card from your hand on top of the Deck. When your opponent activates a monster effect (Quick Effect): You can return this card to the hand, and if you do, Special Summon 1 \"Dark Magician\" from your GY, and if you do that, negate that activated effect. You can only use each effect of \"Illusion of Chaos\" once per turn.",
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::RITUAL
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
        ];
        for (name, text, card_type) in cl_negate_board_cases {
            let doc = ygo_psct_core::compile_card_text(text, Some(card_type), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let neg_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} must emit a Negate step"));
            let overlays =
                build_board_overlays_with_context(&steps[..neg_idx], &steps[neg_idx..=neg_idx]);
            assert!(
                overlays.chain_link_active,
                "{name} activation negate step must activate `#chain-link-node`"
            );
            assert_overlay_badges_collision_free(&overlays);
        }

        let chain_hole_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a monster effect in response to a card or effect activation: Negate that opponent's effect, then, your opponent can banish 1 card from their hand or Deck with the same original name as that negated card. If they did not, you can banish 1 random card from their hand.",
            Some(ygo_psct_core::types::CardType::TRAP),
            None,
        );
        let chain_hole_steps: Vec<VisualStep> = chain_hole_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let ch_neg_idx = chain_hole_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Chain Hole Negate step");
        let ch_ban_idx = chain_hole_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Chain Hole comparative Banish step");
        let ch_flags = resolve_chain_link_step_flags(&[], &chain_hole_steps);
        assert!(ch_flags[ch_neg_idx]);
        assert!(
            !ch_flags[ch_ban_idx],
            "Chain Hole comparative Hand/Deck Banish follow-up must NOT inherit Chain Link"
        );
        let ch_neg_overlays = build_board_overlays_with_context(
            &chain_hole_steps[..ch_neg_idx],
            &chain_hole_steps[ch_neg_idx..=ch_neg_idx],
        );
        assert!(ch_neg_overlays.chain_link_active);
        assert_overlay_badges_collision_free(&ch_neg_overlays);

        // Unrelated cost target follow-ups after an omni-negate must NOT be hijacked onto `#chain-link-node`:
        // Step 2 (`negate the activation`) activates Chain Link, while Step 3 (`banish that target` from
        // Opponent's GY / `destroy that target` on Opponent's Monster Zone) routes from its physical zone.
        let gy_target_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): Target 1 monster in your opponent's GY; negate the activation, and if you do, banish that target.",
            Some(ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT),
            None,
        );
        let gy_target_steps: Vec<VisualStep> = gy_target_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let gy_neg_idx = gy_target_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Unrelated GY target Negate step");
        let gy_ban_idx = gy_target_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Unrelated GY target Banish step");
        assert!(gy_target_steps[gy_neg_idx].is_any_zone_activation);
        assert!(!gy_target_steps[gy_ban_idx].is_any_zone_activation_followup);
        let gy_all_flags = resolve_chain_link_step_flags(&[], &gy_target_steps);
        assert!(gy_all_flags[gy_neg_idx]);
        assert!(
            !gy_all_flags[gy_ban_idx],
            "Step 3 (`banish that target`) must NOT inherit Chain Link"
        );
        for k in 0..=gy_target_steps.len() {
            assert_eq!(
                resolve_chain_link_step_flags(&gy_target_steps[..k], &gy_target_steps[k..]),
                gy_all_flags[k..],
                "Unrelated GY target split parity at index {k}"
            );
        }
        let opp_ban_center = resolve_zone_port(BoardSide::Opponent, DuelZone::Banished, 0, 1);
        let gy_ban_prior = &gy_target_steps[..gy_ban_idx];
        let gy_ban_slice = &gy_target_steps[gy_ban_idx..=gy_ban_idx];
        let gy_ban_states = compute_active_zone_states_with_context(gy_ban_prior, gy_ban_slice);
        assert_eq!(
            gy_ban_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
                .and_then(|s| s.badge_label.as_deref()),
            Some("-1"),
            "Step 3 (`banish that target`) must mark Opponent GY as -1"
        );
        assert_eq!(
            gy_ban_states
                .get(&BoardZoneKey::new(BoardSide::Opponent, DuelZone::Banished))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+1"),
            "Step 3 (`banish that target`) must mark Opponent Banished as +1"
        );
        let gy_ban_overlays = build_board_overlays_with_context(gy_ban_prior, gy_ban_slice);
        assert!(
            !gy_ban_overlays.chain_link_active,
            "Standalone Step 3 (`banish that target`) must NOT activate `#chain-link-node`"
        );
        assert_eq!(gy_ban_overlays.arcs.len(), 1);
        assert_eq!(
            (gy_ban_overlays.arcs[0].src_x, gy_ban_overlays.arcs[0].src_y),
            opp_gy_center,
            "Step 3 (`banish that target`) must originate from Opponent GY, never `#chain-link-node`"
        );
        assert_eq!(
            (gy_ban_overlays.arcs[0].dst_x, gy_ban_overlays.arcs[0].dst_y),
            opp_ban_center,
            "Step 3 (`banish that target`) must land on Opponent Banished"
        );
        assert_eq!(gy_ban_overlays.arcs[0].badge_text, "If negated → Banish");
        assert_overlay_badges_collision_free(&gy_ban_overlays);

        // Combined simultaneous resolution frame `[Negate, Banish that target]`:
        // Negate stays on `#chain-link-node` while Banish routes physically `O.GY → O.BAN`.
        let gy_res_overlays = build_board_overlays_with_context(
            &gy_target_steps[..gy_neg_idx],
            &gy_target_steps[gy_neg_idx..=gy_ban_idx],
        );
        assert!(gy_res_overlays.chain_link_active);
        assert_eq!(gy_res_overlays.arcs.len(), 1);
        assert_eq!(
            (gy_res_overlays.arcs[0].src_x, gy_res_overlays.arcs[0].src_y),
            opp_gy_center,
            "Combined resolution frame must route `banish that target` from Opponent GY, never `#chain-link-node`"
        );
        assert_eq!(
            (gy_res_overlays.arcs[0].dst_x, gy_res_overlays.arcs[0].dst_y),
            opp_ban_center
        );
        assert_overlay_badges_collision_free(&gy_res_overlays);

        let field_target_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): Target 1 face-up monster your opponent controls; negate the activation, and if you do, destroy that target.",
            Some(ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT),
            None,
        );
        let field_target_steps: Vec<VisualStep> = field_target_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let ft_neg_idx = field_target_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Unrelated field target Negate step");
        let ft_des_idx = field_target_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Unrelated field target Destroy step");
        assert!(field_target_steps[ft_neg_idx].is_any_zone_activation);
        assert!(!field_target_steps[ft_des_idx].is_any_zone_activation_followup);
        let ft_all_flags = resolve_chain_link_step_flags(&[], &field_target_steps);
        assert!(ft_all_flags[ft_neg_idx]);
        assert!(
            !ft_all_flags[ft_des_idx],
            "Step 3 (`destroy that target`) must NOT inherit Chain Link"
        );
        let ft_des_overlays = build_board_overlays_with_context(
            &field_target_steps[..ft_des_idx],
            &field_target_steps[ft_des_idx..=ft_des_idx],
        );
        assert!(!ft_des_overlays.chain_link_active);
        assert_eq!(ft_des_overlays.arcs.len(), 1);
        assert_eq!(
            (ft_des_overlays.arcs[0].src_x, ft_des_overlays.arcs[0].src_y),
            opp_mz_center,
            "Step 3 (`destroy that target`) must originate from Opponent Monster Zone, never `#chain-link-node`"
        );
        assert_eq!(
            (ft_des_overlays.arcs[0].dst_x, ft_des_overlays.arcs[0].dst_y),
            opp_gy_center
        );
        assert_overlay_badges_collision_free(&ft_des_overlays);
    }

    #[test]
    fn disjunctive_sibling_causal_gate_invariants() {
        let collect_badges = |overlays: &BoardOverlayGeometry| -> Vec<String> {
            overlays
                .arcs
                .iter()
                .filter(|a| a.show_badge && !a.badge_text.is_empty())
                .map(|a| a.badge_text.clone())
                .chain(
                    overlays
                        .pulses
                        .iter()
                        .filter(|p| !p.badge_text.is_empty())
                        .map(|p| p.badge_text.clone()),
                )
                .collect()
        };

        // 1. Bystial Dis Pater (#27572350): `shuffle it into the Deck, then if you shuffled it
        // into your Deck, destroy that monster, or if you shuffled it into your opponent's Deck,
        // negate that activated effect.` Both mutually exclusive branches must gate on `If returned`.
        let dispater_doc = ygo_psct_core::compile_card_text(
            "1 Tuner + 1+ non-Tuner Dragon monsters\nYou can target 1 banished LIGHT or DARK monster; Special Summon it to your field. When your opponent activates a monster effect (Quick Effect): You can target 1 banished card; shuffle it into the Deck, then if you shuffled it into your Deck, destroy that monster, or if you shuffled it into your opponent's Deck, negate that activated effect. You can only use each effect of \"Bystial Dis Pater\" once per turn.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::SYNCHRO
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let dispater_steps: Vec<VisualStep> = dispater_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let dp_destroy_idx = dispater_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Bystial Dis Pater Destroy step");
        let dp_neg_idx = dispater_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Bystial Dis Pater Negate step");
        assert!(!dispater_steps[dp_destroy_idx].is_subclause_sibling);
        assert!(dispater_steps[dp_neg_idx].is_subclause_sibling);
        let dp_destroy_overlays = build_board_overlays_with_context(
            &dispater_steps[..dp_destroy_idx],
            &dispater_steps[dp_destroy_idx..=dp_destroy_idx],
        );
        assert!(
            collect_badges(&dp_destroy_overlays)
                .iter()
                .any(|b| b == "If returned → Destroy"),
            "Bystial Dis Pater Destroy branch must emit `If returned → Destroy`, got {:?}",
            collect_badges(&dp_destroy_overlays)
        );
        let dp_neg_overlays = build_board_overlays_with_context(
            &dispater_steps[..dp_neg_idx],
            &dispater_steps[dp_neg_idx..=dp_neg_idx],
        );
        assert!(dp_neg_overlays.chain_link_active);
        assert!(
            collect_badges(&dp_neg_overlays)
                .iter()
                .any(|b| b == "If returned → Negate Effect"),
            "Bystial Dis Pater Negate branch must emit `If returned → Negate Effect`, got {:?}",
            collect_badges(&dp_neg_overlays)
        );

        // 2. Number 3: Cicada King (#4997565): `negate its effects, then make 1 Insect monster on
        // the field either gain 500 DEF, or change its battle position.` The second alternative
        // must gate on `If negated`, never on the sibling stat change.
        let cicada_doc = ygo_psct_core::compile_card_text(
            "2 Level 3 monsters\nIf the battle position of this card is changed: You can Special Summon 1 Insect monster from your hand or GY in Defense Position. When a monster on the field activates its effect (Quick Effect): You can detach 1 material from this card, then target that monster; negate its effects, then make 1 Insect monster on the field either gain 500 DEF, or change its battle position. You can only use each effect of \"Number 3: Cicada King\" once per turn.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let cicada_steps: Vec<VisualStep> =
            cicada_doc.all_visual_steps().into_iter().cloned().collect();
        let cicada_pos_idx = cicada_steps
            .iter()
            .position(|s| s.action == ActionKind::ChangePosition)
            .expect("Number 3: Cicada King ChangePosition step");
        assert!(cicada_steps[cicada_pos_idx].is_subclause_sibling);
        let cicada_pos_overlays = build_board_overlays_with_context(
            &cicada_steps[..cicada_pos_idx],
            &cicada_steps[cicada_pos_idx..=cicada_pos_idx],
        );
        assert!(
            collect_badges(&cicada_pos_overlays)
                .iter()
                .any(|b| b == "If negated → Change Position"),
            "Number 3: Cicada King must emit `If negated → Change Position`, got {:?}",
            collect_badges(&cicada_pos_overlays)
        );

        // 3. The Continuing Epic of Charles (#11802691): `Special Summon ..., then either equip
        // the revealed card to that monster, or send it to the GY.` The Send branch must gate on
        // `If summoned`, never `If equipped`.
        let charles_doc = ygo_psct_core::compile_card_text(
            "Reveal 1 \"Noble Arms\" Equip Spell in your hand, and if you do, Special Summon 1 \"Infernoble Knight\" monster from your hand or Deck, then either equip the revealed card to that monster, or send it to the GY. You can banish this card from your GY, then target 1 \"Infernoble Knight Emperor Charles\" you control; equip 1 \"Noble Knight\" monster from your hand or Deck to that monster as an Equip Spell that gives it 500 ATK. You can only use each effect of \"The Continuing Epic of Charles\" once per turn.",
            Some(ygo_psct_core::types::CardType::TRAP),
            None,
        );
        let charles_steps: Vec<VisualStep> = charles_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let charles_send_idx = charles_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Send))
            .expect("The Continuing Epic of Charles Send step");
        assert!(charles_steps[charles_send_idx].is_subclause_sibling);
        let charles_send_overlays = build_board_overlays_with_context(
            &charles_steps[..charles_send_idx],
            &charles_steps[charles_send_idx..=charles_send_idx],
        );
        assert!(
            collect_badges(&charles_send_overlays)
                .iter()
                .any(|b| b == "If summoned → Send"),
            "The Continuing Epic of Charles must emit `If summoned → Send`, got {:?}",
            collect_badges(&charles_send_overlays)
        );

        // 4. Rebound (#983995): single-step multi-zone disjunction (`from your opponent's hand
        // (at random) or from their side of the field`) keeps `is_subclause_sibling == false`
        // and preserves `If negated → Send (OR)`.
        let rebound_doc = ygo_psct_core::compile_card_text(
            "When your opponent activates a Spell Card, Trap Card, or monster effect that returns a card(s) from the field to the hand: Negate that effect, and if you do, send 1 card from your opponent's hand (at random) or from their side of the field to the GY. When this Set card is destroyed by your opponent's card effect and sent to the GY: Draw 1 card.",
            Some(ygo_psct_core::types::CardType::TRAP | ygo_psct_core::types::CardType::COUNTER),
            None,
        );
        let rebound_steps: Vec<VisualStep> = rebound_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let rebound_neg_idx = rebound_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Rebound Negate step");
        let rebound_send_idx = rebound_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Rebound Send step");
        assert!(rebound_steps[rebound_send_idx].is_disjunctive);
        assert!(
            !rebound_steps[rebound_send_idx].is_subclause_sibling,
            "Single-step multi-zone disjunction must NOT set is_subclause_sibling"
        );
        let rebound_overlays = build_board_overlays_with_context(
            &rebound_steps[..rebound_neg_idx],
            &rebound_steps[rebound_neg_idx..=rebound_send_idx],
        );
        assert!(
            collect_badges(&rebound_overlays)
                .iter()
                .any(|b| b == "If negated → Send (OR)"),
            "Rebound must preserve `If negated → Send (OR)`, got {:?}",
            collect_badges(&rebound_overlays)
        );

        // 5. Varudras, the Final Bringer of the End Times (#70636044): consecutive separate
        // `, then detach ..., then destroy ...` sub-clauses keep `is_disjunctive_sibling == false`
        // and preserve `If detached → Destroy`.
        let varudras_doc = ygo_psct_core::compile_card_text(
            "2+ Level 10 monsters\nWhen your opponent activates a card or effect (Quick Effect): You can detach 1 material from this card; negate the activation, then you can detach 1 material from this card, then destroy 1 card on the field. At the start of the Damage Step, if this card attacks while it has material: You can destroy 1 card on the field. If this Xyz Summoned card is destroyed: You can destroy 1 card on the field. You can only use each effect of \"Varudras, the Final Bringer of the End Times\" once per turn.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let varudras_steps: Vec<VisualStep> = varudras_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let varudras_neg_idx = varudras_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Varudras Negate step");
        let varudras_res_detach_idx = varudras_neg_idx + 1;
        let varudras_res_destroy_idx = varudras_neg_idx + 2;
        assert_eq!(
            varudras_steps[varudras_res_detach_idx].move_reason,
            Some(MoveReason::Detach)
        );
        assert_eq!(
            varudras_steps[varudras_res_destroy_idx].move_reason,
            Some(MoveReason::Destroy)
        );
        assert!(!varudras_steps[varudras_res_detach_idx].is_subclause_sibling);
        assert!(!varudras_steps[varudras_res_destroy_idx].is_subclause_sibling);
        assert_eq!(
            causal_predecessor_for_step(
                &varudras_steps[..varudras_res_destroy_idx],
                &varudras_steps[varudras_res_destroy_idx..=varudras_res_destroy_idx],
                0,
            ),
            Some(&varudras_steps[varudras_res_detach_idx]),
            "Varudras second `, then` step must gate on the immediately preceding Detach step"
        );
        let varudras_destroy_overlays = build_board_overlays_with_context(
            &varudras_steps[..varudras_res_destroy_idx],
            &varudras_steps[varudras_res_destroy_idx..=varudras_res_destroy_idx],
        );
        assert!(
            collect_badges(&varudras_destroy_overlays)
                .iter()
                .any(|b| b == "If detached → Destroy (OR)"),
            "Varudras must preserve `If detached → Destroy (OR)`, got {:?}",
            collect_badges(&varudras_destroy_overlays)
        );

        // 6. Red-Eyes Dark Dragoon (#37818794): consecutive `, and if you do, destroy ..., and if
        // you do that, this card gains 1000 ATK` preserves `If destroyed → Gain ATK/DEF`.
        let dragoon_doc = ygo_psct_core::compile_card_text(
            "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do that, this card gains 1000 ATK.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::FUSION
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let dragoon_steps: Vec<VisualStep> = dragoon_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let dragoon_neg_idx = dragoon_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Dragoon Negate step");
        let dragoon_overlays = build_board_overlays_with_context(
            &dragoon_steps[..dragoon_neg_idx],
            &dragoon_steps[dragoon_neg_idx..dragoon_neg_idx + 3],
        );
        assert!(
            collect_badges(&dragoon_overlays)
                .iter()
                .any(|b| b == "If destroyed → Gain ATK/DEF"),
            "Red-Eyes Dark Dragoon must preserve `If destroyed → Gain ATK/DEF`, got {:?}",
            collect_badges(&dragoon_overlays)
        );

        // 7. Synthetic 3-way disjunctive sibling chain (`Return -> then A, or B, or C`) across
        // both split (`prior_steps` + standalone `active_slice`) and combined views must resolve
        // all three alternatives against the preceding `Return` step.
        let ret_step = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Return),
            vec![DuelZone::Banished],
            Some(DuelZone::Deck),
            CountSpec::Exact(1),
        );
        let mut opt_a = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        opt_a.conjunction = Some(ConjunctionKind::Then);
        let mut opt_b = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::Banished),
            CountSpec::Exact(1),
        );
        opt_b.conjunction = Some(ConjunctionKind::Then);
        opt_b.is_disjunctive = true;
        opt_b.is_subclause_sibling = true;
        let mut opt_c = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        opt_c.conjunction = Some(ConjunctionKind::Then);
        opt_c.is_disjunctive = true;
        opt_c.is_subclause_sibling = true;

        let three_way = [ret_step.clone(), opt_a, opt_b, opt_c];
        for idx in 1..three_way.len() {
            let split_prev =
                causal_predecessor_for_step(&three_way[..idx], &three_way[idx..=idx], 0);
            let combined_prev = causal_predecessor_for_step(&[], &three_way, idx);
            assert_eq!(
                split_prev,
                Some(&ret_step),
                "Split 3-way disjunctive branch {idx} must resolve to Return prerequisite"
            );
            assert_eq!(
                combined_prev,
                Some(&ret_step),
                "Combined 3-way disjunctive branch {idx} must resolve to Return prerequisite"
            );
        }

        // 8. Non-disjunctive intra-subclause co-action steps must gate on the preceding sub-clause's
        // resolution step rather than sibling step `i - 1`:
        // 8a. Phantom of Chaos (#30312361): `banish that target, and if you do, ... name and original ATK become ..., and replace this effect ...`
        let phantom_doc = ygo_psct_core::compile_card_text(
            "Your opponent takes no battle damage from attacks involving this card. Once per turn: You can target 1 Effect Monster in your GY; banish that target, and if you do, until the End Phase, this card's name and original ATK become that monster's name and original ATK, and replace this effect with that monster's original effects.",
            Some(ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT),
            None,
        );
        let phantom_steps: Vec<VisualStep> = phantom_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let phantom_banish_idx = phantom_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Phantom of Chaos Banish step");
        let phantom_copy_idx = phantom_steps
            .iter()
            .position(|s| s.action == ActionKind::CopyOrChangeProperty)
            .expect("Phantom of Chaos CopyOrChangeProperty step");
        assert!(phantom_steps[phantom_copy_idx].is_subclause_sibling);
        assert_eq!(
            causal_predecessor_for_step(
                &phantom_steps[..phantom_copy_idx],
                &phantom_steps[phantom_copy_idx..=phantom_copy_idx],
                0
            ),
            Some(&phantom_steps[phantom_banish_idx])
        );
        let phantom_copy_overlays = build_board_overlays_with_context(
            &phantom_steps[..phantom_copy_idx],
            &phantom_steps[phantom_copy_idx..=phantom_copy_idx],
        );
        let phantom_copy_badges = collect_badges(&phantom_copy_overlays);
        assert!(
            phantom_copy_badges
                .iter()
                .any(|b| b == "If banished → Copy Effect"),
            "Phantom of Chaos Copy step must render `If banished → Copy Effect`, got {phantom_copy_badges:?}"
        );
        assert!(
            !phantom_copy_badges
                .iter()
                .any(|b| b.starts_with("If changed →")),
            "Phantom of Chaos Copy step must NOT gate on sibling ChangeStat step, got {phantom_copy_badges:?}"
        );

        // 8b. Supreme King Gate Infinity (#22211622): `destroy both it and this card, and if you do, Special Summon ..., but its ATK/DEF become 0, its effects are negated`
        let skgi_doc = ygo_psct_core::compile_card_text(
            "Once per turn: You can target 1 other face-up card you control; destroy both it and this card, and if you do, Special Summon 1 Dragon Xyz or Pendulum Monster from your Extra Deck, but its ATK/DEF become 0, its effects are negated, also it cannot be used as material for a Synchro or Xyz Summon. If this card in the Monster Zone is destroyed by battle or card effect: You can place this card in your Pendulum Zone.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::PENDULUM
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let skgi_steps: Vec<VisualStep> =
            skgi_doc.all_visual_steps().into_iter().cloned().collect();
        let skgi_destroy_idx = skgi_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Supreme King Gate Infinity Destroy step");
        let skgi_neg_idx = skgi_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Supreme King Gate Infinity Negate step");
        assert!(skgi_steps[skgi_neg_idx].is_subclause_sibling);
        assert_eq!(
            causal_predecessor_for_step(
                &skgi_steps[..skgi_neg_idx],
                &skgi_steps[skgi_neg_idx..=skgi_neg_idx],
                0
            ),
            Some(&skgi_steps[skgi_destroy_idx])
        );
        let skgi_neg_overlays = build_board_overlays_with_context(
            &skgi_steps[..skgi_neg_idx],
            &skgi_steps[skgi_neg_idx..=skgi_neg_idx],
        );
        let skgi_neg_badges = collect_badges(&skgi_neg_overlays);
        assert!(
            skgi_neg_badges
                .iter()
                .any(|b| b.starts_with("If destroyed → Negate")),
            "Supreme King Gate Infinity Negate step must gate on Destroy (`If destroyed → Negate...`), got {skgi_neg_badges:?}"
        );
        assert!(
            !skgi_neg_badges
                .iter()
                .any(|b| b.starts_with("If changed →")),
            "Supreme King Gate Infinity Negate step must NOT gate on sibling ChangeStat step, got {skgi_neg_badges:?}"
        );

        // 8c. Power Tool Dragon (#2403771): `reveal 3 Equip Spells from your Deck, then your opponent randomly adds 1 of them to your hand, and shuffle the other cards into the Deck.`
        let ptd_doc = ygo_psct_core::compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can reveal 3 Equip Spells from your Deck, then your opponent randomly adds 1 of them to your hand, and shuffle the other cards into the Deck. If this card would be destroyed while equipped with an Equip Spell(s), you can send 1 of those cards to the GY instead.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::SYNCHRO
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let ptd_steps: Vec<VisualStep> = ptd_doc.all_visual_steps().into_iter().cloned().collect();
        let ptd_reveal_idx = ptd_steps
            .iter()
            .position(|s| s.action == ActionKind::RevealOrLook)
            .expect("Power Tool Dragon Reveal step");
        let ptd_return_idx = ptd_steps
            .iter()
            .position(|s| s.move_reason == Some(MoveReason::Return))
            .expect("Power Tool Dragon Return step");
        assert!(ptd_steps[ptd_return_idx].is_subclause_sibling);
        assert_eq!(
            causal_predecessor_for_step(
                &ptd_steps[..ptd_return_idx],
                &ptd_steps[ptd_return_idx..=ptd_return_idx],
                0
            ),
            Some(&ptd_steps[ptd_reveal_idx])
        );
        let ptd_return_overlays = build_board_overlays_with_context(
            &ptd_steps[..ptd_return_idx],
            &ptd_steps[ptd_return_idx..=ptd_return_idx],
        );
        let ptd_return_badges = collect_badges(&ptd_return_overlays);
        assert!(
            ptd_return_badges
                .iter()
                .any(|b| b == "If revealed → Return"),
            "Power Tool Dragon Return step must render `If revealed → Return`, got {ptd_return_badges:?}"
        );
        assert!(
            !ptd_return_badges
                .iter()
                .any(|b| b.starts_with("If added →")),
            "Power Tool Dragon Return step must NOT gate on sibling AddToHand step, got {ptd_return_badges:?}"
        );

        // 9. Passive-voice unrestricted activation omni-negate board invariant:
        // Ame no Murakumo no Mitsurugi (#19899073) activates `#chain-link-node` on Step 3 (`or that effect is negated`),
        // whereas passive plural/field negates (Number 106: Giant Hand #63746411, Vampire Voivode #4918855 Effect 1) do NOT.
        let murakumo_doc = ygo_psct_core::compile_card_text(
            "You can Ritual Summon this card with \"Mitsurugi Ritual\". If this card is Special Summoned: You can destroy all monsters your opponent controls. When your opponent activates a card or effect (Quick Effect): You can activate this effect; your opponent can discard 1 card, or that effect is negated. If this card is Tributed: You can add 1 \"Mitsurugi\" card from your Deck to your hand, except \"Ame no Murakumo no Mitsurugi\", then you can Special Summon this card. You can only use each effect of \"Ame no Murakumo no Mitsurugi\" once per turn.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::RITUAL
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let murakumo_steps: Vec<VisualStep> = murakumo_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let murakumo_neg_idx = murakumo_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Ame no Murakumo no Mitsurugi Negate step");
        assert!(murakumo_steps[murakumo_neg_idx].is_any_zone_activation);
        let murakumo_overlays = build_board_overlays_with_context(
            &murakumo_steps[..murakumo_neg_idx],
            &murakumo_steps[murakumo_neg_idx..=murakumo_neg_idx],
        );
        assert!(
            murakumo_overlays.chain_link_active,
            "Ame no Murakumo no Mitsurugi passive `that effect is negated` must render #chain-link-node"
        );
        assert!(
            collect_badges(&murakumo_overlays)
                .iter()
                .any(|b| b == "Effect: Negate Effect"),
            "Ame no Murakumo no Mitsurugi Negate step must render `Effect: Negate Effect`, got {:?}",
            collect_badges(&murakumo_overlays)
        );

        let giant_hand_doc = ygo_psct_core::compile_card_text(
            "2 Level 4 monsters\nWhen a monster effect is activated on your opponent's field (Quick Effect): You can detach 2 materials from this card, then target 1 Effect Monster your opponent controls; while this monster is face-up on the field, that Effect Monster's effects are negated, also it cannot change its battle position.",
            Some(
                ygo_psct_core::types::CardType::MONSTER
                    | ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::EFFECT,
            ),
            None,
        );
        let giant_hand_steps: Vec<VisualStep> = giant_hand_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let gh_neg_idx = giant_hand_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Number 106: Giant Hand Negate step");
        let gh_overlays = build_board_overlays_with_context(
            &giant_hand_steps[..gh_neg_idx],
            &giant_hand_steps[gh_neg_idx..=gh_neg_idx],
        );
        assert!(
            !gh_overlays.chain_link_active,
            "Number 106: Giant Hand must NOT activate #chain-link-node"
        );

        let voivode_doc = ygo_psct_core::compile_card_text(
            "If this card is Normal Summoned: You can target up to 2 monsters in your opponent's GY; Special Summon those monsters to your field in Defense Position, but their effects are negated.",
            Some(ygo_psct_core::types::CardType::MONSTER | ygo_psct_core::types::CardType::EFFECT),
            None,
        );
        let voivode_steps: Vec<VisualStep> = voivode_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let vv_neg_idx = voivode_steps
            .iter()
            .position(|s| s.action == ActionKind::Negate)
            .expect("Vampire Voivode Effect 1 Negate step");
        let vv_overlays = build_board_overlays_with_context(
            &voivode_steps[..vv_neg_idx],
            &voivode_steps[vv_neg_idx..=vv_neg_idx],
        );
        assert!(
            !vv_overlays.chain_link_active,
            "Vampire Voivode Effect 1 `but their effects are negated` must NOT activate #chain-link-node"
        );
    }

    #[test]
    fn player_hud_rails_center_stage_and_phase_strip_invariants() {
        use ygo_psct_core::types::CardType;

        // 1. HUD Panel geometry invariants: strict 720x680 bounds, 180-degree point symmetry for
        // Player vs Opponent LP rails, zero overlap with all 16 playmat zones & EMZ slots.
        assert_eq!(PLAYER_LP_HUD.w, OPP_LP_HUD.w);
        assert_eq!(PLAYER_LP_HUD.h, OPP_LP_HUD.h);
        assert_eq!(
            PLAYER_LP_HUD.x + OPP_LP_HUD.x + PLAYER_LP_HUD.w,
            PLAYMAT_WIDTH
        );
        assert_eq!(
            PLAYER_LP_HUD.y + OPP_LP_HUD.y + PLAYER_LP_HUD.h,
            PLAYMAT_HEIGHT
        );
        assert_eq!(PLAYER_LP_HUD.cx + OPP_LP_HUD.cx, PLAYMAT_WIDTH);
        assert_eq!(PLAYER_LP_HUD.cy + OPP_LP_HUD.cy, PLAYMAT_HEIGHT);
        for hud in [PLAYER_LP_HUD, OPP_LP_HUD, PHASE_STRIP_HUD] {
            let hud_rect = BadgeRect::new(hud.x, hud.y, hud.w, hud.h);
            assert!(hud.x >= 8 && hud.x + hud.w <= PLAYMAT_WIDTH - 8);
            assert!(hud.y >= 8 && hud.y + hud.h <= PLAYMAT_HEIGHT - 8);
            for spec in &BOARD_ZONE_SPECS {
                let z_rect = BadgeRect::new(spec.x, spec.y, spec.w, spec.h);
                assert!(
                    !hud_rect.intersects(&z_rect, 0),
                    "HUD panel {hud_rect:?} overlaps playmat zone {:?} ({z_rect:?})",
                    spec.key
                );
            }
            for emz in EMZ_SLOTS {
                let emz_rect = BadgeRect::new(emz.x, emz.y, emz.w, emz.h);
                assert!(!hud_rect.intersects(&emz_rect, 0));
            }
        }
        // Phase pill horizontal centers lie inside PHASE_STRIP_HUD in strictly ascending order.
        let mut prev_x = PHASE_STRIP_HUD.x;
        for phase in DuelPhase::ALL {
            let cx = phase_pill_cx(phase);
            assert!(cx > prev_x && cx < PHASE_STRIP_HUD.x + PHASE_STRIP_HUD.w);
            prev_x = cx;
        }

        // Helper: verify all floating badges across arcs, pulses, and LP trajectories stay in-bounds
        // and collision-free against all obstacles (including HUD rails and Center-Stage widget).
        let assert_all_badges_collision_free = |overlays: &BoardOverlayGeometry| {
            let (obstacles, obs_len) = build_playmat_badge_obstacles(
                overlays.chain_link_active,
                overlays.center_stage.as_ref().map(|c| c.rect),
            );
            let obs_slice = &obstacles[..obs_len];
            let mut label_rects: Vec<(String, BadgeRect)> = Vec::new();
            for p in &overlays.pulses {
                if !p.badge_text.is_empty() {
                    label_rects.push((
                        p.badge_text.clone(),
                        BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18),
                    ));
                }
            }
            for a in &overlays.arcs {
                if a.show_badge && !a.badge_text.is_empty() {
                    label_rects.push((
                        a.badge_text.clone(),
                        BadgeRect::from_center(a.badge_x, a.badge_y, a.badge_w, 18),
                    ));
                }
            }
            for t in &overlays.lp_trajectories {
                if !t.badge_text.is_empty() {
                    label_rects.push((
                        t.badge_text.clone(),
                        BadgeRect::from_center(t.badge_x, t.badge_y, t.badge_w, 18),
                    ));
                }
            }
            let mut traj_widget_rects: Vec<(&'static str, BadgeRect)> = Vec::new();
            for t in &overlays.lp_trajectories {
                if let Some((mx, my)) = t.mirror_pt {
                    traj_widget_rects.push(("mirror_pt", BadgeRect::from_center(mx, my, 56, 34)));
                }
                if let Some((px, py)) = t.pierce_def_pt {
                    traj_widget_rects
                        .push(("pierce_def_pt", BadgeRect::from_center(px, py, 52, 36)));
                }
                if let Some((mx, my)) = t.modifier_pt {
                    traj_widget_rects.push(("modifier_pt", BadgeRect::from_center(mx, my, 38, 38)));
                }
            }
            for (idx, (label, rect)) in label_rects.iter().enumerate() {
                assert!(rect.x >= 14 && rect.x + rect.w <= PLAYMAT_WIDTH - 14);
                assert!(rect.y >= 14 && rect.y + rect.h <= PLAYMAT_HEIGHT - 14);
                for obs in obs_slice {
                    assert!(
                        !rect.intersects(obs, 2),
                        "Badge '{label}' at {rect:?} intersected obstacle {obs:?}"
                    );
                }
                for (wname, wrect) in &traj_widget_rects {
                    assert!(
                        !rect.intersects(wrect, 4),
                        "Badge '{label}' at {rect:?} collided with {wname} at {wrect:?}"
                    );
                }
                for (other_label, other_rect) in label_rects.iter().skip(idx + 1) {
                    assert!(
                        !rect.intersects(other_rect, 4),
                        "Badge '{label}' at {rect:?} collided with '{other_label}' at {other_rect:?}"
                    );
                }
            }
        };

        // 2. Opponent Burn (Ceasefire, Trickstar Lycoris, Mound of the Bound Creator, Magic Cylinder):
        // Routes strictly to OPP_LP_HUD with ZERO MonsterZone/SpellTrapZone fallback pulses.
        for (name, text, ct, expected_delta) in [
            (
                "Ceasefire",
                "If a face-down Defense Position monster or an Effect Monster is on the field: Change all face-down Defense Position monsters on the field to face-up Defense Position (Flip monsters' effects are not activated at this time), also inflict 500 damage to your opponent for each Effect Monster on the field.",
                CardType::TRAP,
                "-500× LP",
            ),
            (
                "Trickstar Lycoris",
                "(Quick Effect): You can reveal this card in your hand, then target 1 \"Trickstar\" monster you control, except \"Trickstar Lycoris\"; Special Summon this card, and if you do, return that monster to the hand. Each time a card(s) is added to your opponent's hand, inflict 200 damage to them for each.",
                CardType::MONSTER | CardType::EFFECT,
                "-200× LP",
            ),
            (
                "Mound of the Bound Creator",
                "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage.",
                CardType::SPELL | CardType::FIELD,
                "-1000 LP",
            ),
            (
                "Magic Cylinder",
                "When an opponent's monster declares an attack: Target the attacking monster; negate the attack, and if you do, inflict damage to your opponent equal to its ATK.",
                CardType::TRAP,
                "-ATK LP",
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let burn_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::DamageLP)
                .unwrap_or_else(|| panic!("{name} must emit DamageLP"));
            let burn_step = &steps[burn_idx];
            assert!(
                compute_active_zone_states(std::slice::from_ref(burn_step)).is_empty(),
                "{name} DamageLP must emit 0 MZ+S/T fallback zone highlights"
            );
            let ov = build_board_overlays(std::slice::from_ref(burn_step));
            assert!(ov.pulses.is_empty(), "{name} DamageLP must emit 0 zone pulses");
            assert_eq!(ov.opp_lp.mood, LpHudMood::Burn, "{name} must target Opp LP");
            assert_eq!(ov.player_lp.mood, LpHudMood::Idle, "{name} must not invert onto Player LP");
            assert_eq!(ov.opp_lp.delta_label.as_deref(), Some(expected_delta));
            assert_eq!(ov.lp_trajectories.len(), 1);
            assert_eq!(ov.lp_trajectories[0].target_side, BoardSide::Opponent);
            assert_eq!(
                (ov.lp_trajectories[0].impact_x, ov.lp_trajectories[0].impact_y),
                (OPP_LP_HUD.port_x, OPP_LP_HUD.port_y)
            );
            assert_all_badges_collision_free(&ov);
        }

        // 3. Self burn vs opponent burn vs both-players burn
        let ring_doc = ygo_psct_core::compile_card_text(
            "During your opponent's turn: Target 1 face-up monster your opponent controls whose ATK is less than or equal to their LP; destroy that face-up monster, and if you do, take damage equal to its original ATK, then inflict damage to your opponent, equal to the damage you took.",
            Some(CardType::TRAP),
            None,
        );
        let ring_burns: Vec<VisualStep> = ring_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::DamageLP)
            .cloned()
            .collect();
        assert_eq!(ring_burns.len(), 2);
        let ring_self_ov = build_board_overlays(&ring_burns[0..1]);
        assert_eq!(ring_self_ov.player_lp.mood, LpHudMood::Burn);
        assert_eq!(ring_self_ov.opp_lp.mood, LpHudMood::Idle);
        let ring_opp_ov = build_board_overlays(&ring_burns[1..2]);
        assert_eq!(ring_opp_ov.opp_lp.mood, LpHudMood::Burn);
        assert_eq!(ring_opp_ov.player_lp.mood, LpHudMood::Idle);

        let both_doc = ygo_psct_core::compile_card_text(
            "Both players take 1000 damage.",
            Some(CardType::SPELL),
            None,
        );
        let both_steps: Vec<VisualStep> =
            both_doc.all_visual_steps().into_iter().cloned().collect();
        let both_ov = build_board_overlays(&both_steps);
        assert_eq!(both_ov.player_lp.mood, LpHudMood::Burn);
        assert_eq!(both_ov.opp_lp.mood, LpHudMood::Burn);
        assert_eq!(both_ov.lp_trajectories.len(), 2);
        assert_all_badges_collision_free(&both_ov);

        // 4. Damage Reflection (Dimension Wall, Ohime): mirror barrier + ricochet into Opp LP
        let dw_doc = ygo_psct_core::compile_card_text(
            "Activate only when an opponent's monster declares an attack. Instead of you, your opponent takes the Battle Damage you would have taken from this battle.",
            Some(CardType::TRAP),
            None,
        );
        let dw_steps: Vec<VisualStep> = dw_doc.all_visual_steps().into_iter().cloned().collect();
        let dw_ov = build_board_overlays(&dw_steps);
        assert!(dw_ov.pulses.is_empty());
        assert_eq!(dw_ov.opp_lp.mood, LpHudMood::Reflect);
        assert_eq!(dw_ov.opp_lp.delta_label.as_deref(), Some("REFLECT"));
        assert_eq!(dw_ov.lp_trajectories[0].kind, LpOverlayVisualKind::Reflect);
        assert!(dw_ov.lp_trajectories[0].mirror_pt.is_some());
        assert_all_badges_collision_free(&dw_ov);

        // 5. LP Recovery (Player: Dian Keto vs Opponent + Delayed Standby Phase: Snatch Steal)
        let dk_doc = ygo_psct_core::compile_card_text(
            "Increase your Life Points by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let dk_steps: Vec<VisualStep> = dk_doc.all_visual_steps().into_iter().cloned().collect();
        let dk_ov = build_board_overlays(&dk_steps);
        assert!(compute_active_zone_states(&dk_steps).is_empty());
        assert_eq!(dk_ov.player_lp.mood, LpHudMood::Heal);
        assert_eq!(dk_ov.player_lp.delta_label.as_deref(), Some("+1000 LP"));
        assert_eq!(dk_ov.opp_lp.mood, LpHudMood::Idle);
        assert_all_badges_collision_free(&dk_ov);

        let snatch_doc = ygo_psct_core::compile_card_text(
            "Equip only to a monster your opponent controls. Take control of the equipped monster. During each of your opponent's Standby Phases: They gain 1000 Life Points.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let snatch_heal: Vec<VisualStep> = snatch_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::RecoverLP)
            .cloned()
            .collect();
        let snatch_ov = build_board_overlays(&snatch_heal);
        assert_eq!(snatch_ov.opp_lp.mood, LpHudMood::Heal);
        assert_eq!(snatch_ov.opp_lp.delta_label.as_deref(), Some("+1000 LP"));
        assert_eq!(
            snatch_ov.phase_strip.delayed_phase,
            Some(DuelPhase::Standby)
        );
        assert!(snatch_ov.phase_strip.active);
        assert_all_badges_collision_free(&snatch_ov);

        // 6. Pay LP Cost (Solemn Judgment half LP; Skill Drain 1000 LP)
        let sj_doc = ygo_psct_core::compile_card_text(
            "When a monster(s) would be Summoned, OR a Spell/Trap Card is activated: Pay half your LP; negate the Summon or activation, and if you do, destroy that card.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let sj_pay: Vec<VisualStep> = sj_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::PayLP)
            .cloned()
            .collect();
        let sj_ov = build_board_overlays(&sj_pay);
        assert!(compute_active_zone_states(&sj_pay).is_empty());
        assert_eq!(sj_ov.player_lp.mood, LpHudMood::PayCost);
        assert_eq!(sj_ov.player_lp.delta_label.as_deref(), Some("-½ LP"));
        assert_eq!(sj_ov.lp_trajectories[0].kind, LpOverlayVisualKind::PayCost);
        assert_all_badges_collision_free(&sj_ov);

        // 7. Combat-to-LP: DirectAttack, PiercingDamage, PreventDamage, Double/Halve
        let inaba_doc = ygo_psct_core::compile_card_text(
            "This monster attacks your opponent's Life Points directly.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let inaba_steps: Vec<VisualStep> =
            inaba_doc.all_visual_steps().into_iter().cloned().collect();
        let inaba_ov = build_board_overlays(&inaba_steps);
        assert_eq!(inaba_ov.opp_lp.mood, LpHudMood::DirectHit);
        assert_eq!(
            inaba_ov.lp_trajectories[0].kind,
            LpOverlayVisualKind::DirectAttack
        );
        assert_all_badges_collision_free(&inaba_ov);

        let pierce_doc = ygo_psct_core::compile_card_text(
            "If the equipped monster attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let pierce_steps: Vec<VisualStep> =
            pierce_doc.all_visual_steps().into_iter().cloned().collect();
        let pierce_ov = build_board_overlays(&pierce_steps);
        assert_eq!(pierce_ov.opp_lp.mood, LpHudMood::PierceHit);
        assert!(pierce_ov.lp_trajectories[0].pierce_def_pt.is_some());
        assert_all_badges_collision_free(&pierce_ov);

        let waboku_doc = ygo_psct_core::compile_card_text(
            "You take no battle damage this turn. Your monsters cannot be destroyed by battle this turn.",
            Some(CardType::TRAP),
            None,
        );
        let waboku_steps: Vec<VisualStep> =
            waboku_doc.all_visual_steps().into_iter().cloned().collect();
        let waboku_ov = build_board_overlays(&waboku_steps);
        assert_eq!(waboku_ov.player_lp.mood, LpHudMood::Shield);
        assert_eq!(waboku_ov.player_lp.delta_label.as_deref(), Some("0 DMG"));
        assert!(waboku_ov.pulses.is_empty());
        assert_all_badges_collision_free(&waboku_ov);

        let mut dbl_step = make_step(
            StepTiming::Resolution,
            ActionKind::BattleModifier,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        dbl_step.sub_detail = SubActionDetail::DoubleBattleDamage;
        dbl_step.affected_controller = TargetController::OpponentControl;
        let dbl_ov = build_board_overlays(std::slice::from_ref(&dbl_step));
        assert_eq!(dbl_ov.opp_lp.mood, LpHudMood::DoubleHit);
        assert!(dbl_ov.lp_trajectories[0].modifier_pt.is_some());
        assert_all_badges_collision_free(&dbl_ov);

        let mut halve_step = dbl_step;
        halve_step.sub_detail = SubActionDetail::HalveBattleDamage;
        halve_step.affected_controller = TargetController::SelfControl;
        let halve_ov = build_board_overlays(std::slice::from_ref(&halve_step));
        assert_eq!(halve_ov.player_lp.mood, LpHudMood::HalveHit);
        assert!(halve_ov.lp_trajectories[0].modifier_pt.is_some());
        assert_all_badges_collision_free(&halve_ov);

        // 8. Center-Stage Tabletop Widgets: CoinToss, DiceRoll, Declaration, WinDuel
        let tw_doc = ygo_psct_core::compile_card_text(
            "Once per turn: You can toss a coin and call it. If you call it right, destroy all monsters your opponent controls.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let tw_coin: Vec<VisualStep> = tw_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::RollOrCoin)
            .cloned()
            .collect();
        let tw_ov = build_board_overlays(&tw_coin);
        assert!(compute_active_zone_states(&tw_coin).is_empty());
        assert!(tw_ov.pulses.is_empty());
        assert_eq!(
            tw_ov.center_stage.as_ref().map(|c| c.kind),
            Some(CenterStageWidgetKind::CoinToss)
        );

        let sh_doc = ygo_psct_core::compile_card_text(
            "You can discard 1 card, then target 1 card on the field; roll a six-sided die, and destroy that target unless you roll a 1 or 6.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let sh_die: Vec<VisualStep> = sh_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::RollOrCoin)
            .cloned()
            .collect();
        let sh_ov = build_board_overlays(&sh_die);
        assert!(sh_ov.pulses.is_empty());
        assert_eq!(
            sh_ov.center_stage.as_ref().map(|c| c.kind),
            Some(CenterStageWidgetKind::DiceRoll)
        );

        let proh_doc = ygo_psct_core::compile_card_text(
            "Activate this card by declaring 1 card name.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let proh_steps: Vec<VisualStep> =
            proh_doc.all_visual_steps().into_iter().cloned().collect();
        let proh_ov = build_board_overlays(&proh_steps);
        assert!(compute_active_zone_states(&proh_steps).is_empty());
        assert_eq!(
            proh_ov.center_stage.as_ref().map(|c| c.kind),
            Some(CenterStageWidgetKind::Declaration(
                DeclarationKind::CardName
            ))
        );

        let fc_doc = ygo_psct_core::compile_card_text(
            "Pay 2000 Life Points. After 20 turns have passed after you activate this card (counting the turn you activate this card as the 1st turn), you win the Duel.",
            Some(CardType::SPELL),
            None,
        );
        let fc_win: Vec<VisualStep> = fc_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::WinDuel)
            .cloned()
            .collect();
        let fc_ov = build_board_overlays(&fc_win);
        assert!(compute_active_zone_states(&fc_win).is_empty());
        let fc_cs = fc_ov
            .center_stage
            .as_ref()
            .expect("Final Countdown must render WinDuel center-stage overlay");
        assert_eq!(
            fc_cs.kind,
            CenterStageWidgetKind::WinDuel {
                turn_countdown: Some(20),
                winner: BoardSide::Player,
            }
        );
        assert_eq!(fc_cs.title, "VICTORY");
        assert_eq!(fc_cs.subtitle, "20 TURNS • WIN");
        assert_eq!(fc_cs.accent_color, "#FACC15");

        // 8b. Opponent-win alternate victory effects (True Exodia #37984331, Relay Soul #42776960)
        // must render distinct crimson/rose Opponent Victory presentation instead of golden Player Victory.
        for (opp_win_name, opp_win_text, opp_win_ct) in [
            (
                "True Exodia",
                "If the only monsters on the field are this card you control and 4 \"Forbidden One\" Normal Monsters with different names, your opponent wins the Duel.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Relay Soul",
                "Special Summon 1 monster from your hand. While it is face-up on your field, you take no damage. When it leaves the field, your opponent wins the Duel.",
                CardType::TRAP,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(opp_win_text, Some(opp_win_ct), None);
            let win_steps: Vec<VisualStep> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.sub_detail == SubActionDetail::WinDuel)
                .cloned()
                .collect();
            assert_eq!(
                win_steps.len(),
                1,
                "{opp_win_name} must emit 1 WinDuel step, got {:?}",
                win_steps
            );
            let ov = build_board_overlays(&win_steps);
            let cs = ov
                .center_stage
                .as_ref()
                .unwrap_or_else(|| panic!("{opp_win_name} must render CenterStage WinDuel overlay"));
            assert_eq!(
                cs.kind,
                CenterStageWidgetKind::WinDuel {
                    turn_countdown: None,
                    winner: BoardSide::Opponent,
                },
                "{opp_win_name} must classify winner as BoardSide::Opponent"
            );
            assert_eq!(cs.title, "OPP VICTORY");
            assert_eq!(cs.subtitle, "OPPONENT WINS");
            assert_eq!(cs.accent_color, "#FB7185");
            assert_eq!(
                format_friendly_step_title(1, &win_steps[0]),
                "Step 1: Opponent Wins the Duel"
            );
            assert_eq!(
                format_step_zone_tag(&win_steps[0], false),
                "Center Stage • Opponent Wins"
            );
        }

        // 9. Turn / Phase Strip: Amorphactor Pain (Skip MP1) & Battle Fader (End Battle Phase)
        let am_doc = ygo_psct_core::compile_card_text(
            "If this card is Ritual Summoned, skip the Main Phase 1 of your opponent's next turn.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let am_steps: Vec<VisualStep> = am_doc.all_visual_steps().into_iter().cloned().collect();
        let am_ov = build_board_overlays(&am_steps);
        assert!(compute_active_zone_states(&am_steps).is_empty());
        assert!(am_ov.pulses.is_empty());
        assert!(am_ov.phase_strip.active);
        assert_eq!(am_ov.phase_strip.skipped_phase, Some(DuelPhase::Main1));
        assert_eq!(
            am_ov.phase_strip.affected_players,
            Some(PhaseStripTarget::Opponent)
        );

        // 9b. SkipPhaseOrTurn regression checks:
        // - Arcana Force XXI - The World: whole-turn skip (`OPP SKIP TURN`), clock docked cleanly
        //   in header corner (y < 617) so skip arc (y >= 624) cannot cross it.
        // - Yata-Garasu: `OPP SKIP: DP`.
        // - Terminal World: `BOTH SKIP: MP2`.
        let world_doc = ygo_psct_core::compile_card_text(
            "When this card is Summoned, toss a coin:\n● Heads: During your End Phase, you can send 2 monsters you control to the Graveyard to skip your opponent's next turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let world_skip: Vec<VisualStep> = world_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .cloned()
            .collect();
        let world_ov = build_board_overlays(&world_skip);
        assert!(world_ov.phase_strip.skips_whole_turn);
        assert_eq!(world_ov.phase_strip.skipped_phase, None);
        assert_eq!(world_ov.phase_strip.header_label, "OPP SKIP TURN");
        assert_eq!(world_ov.phase_strip.delayed_phase, Some(DuelPhase::End));
        let (clk_x, clk_y, clk_docked) =
            compute_phase_strip_clock_pos(&world_ov.phase_strip, DuelPhase::End);
        assert!(
            clk_docked,
            "Delayed EP clock must dock cleanly in header when whole-turn skip arc spans EP"
        );
        assert!(clk_y <= PHASE_STRIP_HUD.y + 12 && clk_x > PHASE_STRIP_HUD.cx + 50);

        let tw_skip_doc = ygo_psct_core::compile_card_text(
            "Activate only during Main Phase 1. While this card is on the field, both players skip their Main Phase 2.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let tw_skip_steps: Vec<VisualStep> = tw_skip_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .cloned()
            .collect();
        let tw_skip_ov = build_board_overlays(&tw_skip_steps);
        assert_eq!(
            tw_skip_ov.phase_strip.affected_players,
            Some(PhaseStripTarget::Both)
        );
        assert_eq!(tw_skip_ov.phase_strip.header_label, "BOTH SKIP: MP2");

        // 9c. Odd-Eyes Pendulum Dragon DoubleBattleDamage routes strictly to Opponent LP (1 trajectory,
        // badge clears ×2 modifier ring), and Player-side PiercingDamage + Reflect mirror cleanly.
        let oe_doc = ygo_psct_core::compile_card_text(
            "If this card battles an opponent's monster, any battle damage this card inflicts to your opponent is doubled.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let oe_steps: Vec<VisualStep> = oe_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::DoubleBattleDamage)
            .cloned()
            .collect();
        let oe_ov = build_board_overlays(&oe_steps);
        assert_eq!(oe_ov.opp_lp.mood, LpHudMood::DoubleHit);
        assert_eq!(oe_ov.player_lp.mood, LpHudMood::Idle);
        assert_eq!(oe_ov.lp_trajectories.len(), 1);
        assert_all_badges_collision_free(&oe_ov);

        let mut player_pierce = make_step(
            StepTiming::Resolution,
            ActionKind::BattleModifier,
            None,
            vec![],
            None,
            CountSpec::Exact(1),
        );
        player_pierce.sub_detail = SubActionDetail::PiercingDamage;
        player_pierce.affected_controller = TargetController::SelfControl;
        let pp_ov = build_board_overlays(std::slice::from_ref(&player_pierce));
        assert_eq!(pp_ov.player_lp.mood, LpHudMood::PierceHit);
        assert!(pp_ov.lp_trajectories[0].badge_y > PLAYMAT_CENTER_Y);
        assert_all_badges_collision_free(&pp_ov);

        let mut player_reflect = make_step(
            StepTiming::Resolution,
            ActionKind::DamageLP,
            None,
            vec![],
            None,
            CountSpec::Exact(1),
        );
        player_reflect.sub_detail = SubActionDetail::ReflectDamage;
        player_reflect.affected_controller = TargetController::SelfControl;
        let pr_ov = build_board_overlays(std::slice::from_ref(&player_reflect));
        assert_eq!(pr_ov.player_lp.mood, LpHudMood::Reflect);
        assert_eq!(
            pr_ov.lp_trajectories[0].mirror_pt,
            Some((PLAYMAT_WIDTH - 290, PLAYMAT_HEIGHT - 438))
        );
        assert_all_badges_collision_free(&pr_ov);

        // Mirror barrier geometry invariant: neither Opponent-targeted nor Player-targeted
        // ReflectDamage mirror barrier bounding boxes (`56 × 34` around `mirror_pt`) may intersect
        // any `BOARD_ZONE_SPECS` rim header or any `EMZ_SLOTS` box.
        for (side_label, refl_ov) in [("Opponent-target", &dw_ov), ("Player-target", &pr_ov)] {
            let (mx, my) = refl_ov.lp_trajectories[0]
                .mirror_pt
                .expect("ReflectDamage must set mirror_pt");
            let mirror_rect = BadgeRect::from_center(mx, my, 56, 34);
            for spec in &BOARD_ZONE_SPECS {
                let rim_rect = BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h);
                assert!(
                    !mirror_rect.intersects(&rim_rect, 0),
                    "{side_label} mirror barrier {mirror_rect:?} intersects rim header of {:?} ({rim_rect:?})",
                    spec.key
                );
            }
            for emz in EMZ_SLOTS {
                let emz_rect = BadgeRect::new(emz.x, emz.y, emz.w, emz.h);
                assert!(
                    !mirror_rect.intersects(&emz_rect, 0),
                    "{side_label} mirror barrier {mirror_rect:?} intersects EMZ ({emz_rect:?})"
                );
            }
        }

        let bf_doc = ygo_psct_core::compile_card_text(
            "When an opponent's monster declares a direct attack: You can Special Summon this card from your hand, then end the Battle Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let bf_end: Vec<VisualStep> = bf_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::EndBattlePhase)
            .cloned()
            .collect();
        let bf_ov = build_board_overlays(&bf_end);
        assert!(compute_active_zone_states(&bf_end).is_empty());
        assert!(bf_ov.phase_strip.active);
        assert!(bf_ov.phase_strip.ends_battle_phase);
        assert_eq!(
            bf_ov.phase_strip.skipped_phase, None,
            "EndBattlePhase must leave MP2 unskipped"
        );
        let (bp_arc_from, bp_arc_to, _) = compute_phase_strip_jump_arc(&bf_ov.phase_strip)
            .expect("EndBattlePhase must emit a BP -> MP2 transition arc");
        assert_eq!(bp_arc_from, phase_pill_cx(DuelPhase::Battle));
        assert_eq!(
            bp_arc_to,
            phase_pill_cx(DuelPhase::Main2),
            "EndBattlePhase arc must land on MP2 (not EP)"
        );

        let scarecrow_doc = ygo_psct_core::compile_card_text(
            "When an opponent's monster declares a direct attack (Quick Effect): You can discard this card; negate the attack, then end the Battle Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let scarecrow_end: Vec<VisualStep> = scarecrow_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::EndBattlePhase)
            .cloned()
            .collect();
        let scarecrow_ov = build_board_overlays(&scarecrow_end);
        let (sc_from, sc_to, _) = compute_phase_strip_jump_arc(&scarecrow_ov.phase_strip)
            .expect("Swift Scarecrow EndBattlePhase jump arc");
        assert_eq!(
            (sc_from, sc_to),
            (
                phase_pill_cx(DuelPhase::Battle),
                phase_pill_cx(DuelPhase::Main2)
            )
        );

        // 10. Mixed simultaneous frame: Ceasefire (Flip Face-Up + Opponent Burn) must keep all
        // badges collision-free and route burn strictly to Opp LP.
        let cf_full_doc = ygo_psct_core::compile_card_text(
            "If a face-down Defense Position monster or an Effect Monster is on the field: Change all face-down Defense Position monsters on the field to face-up Defense Position (Flip monsters' effects are not activated at this time), also inflict 500 damage to your opponent for each Effect Monster on the field.",
            Some(CardType::TRAP),
            None,
        );
        let cf_all: Vec<VisualStep> = cf_full_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let cf_ov = build_board_overlays(&cf_all);
        assert_eq!(cf_ov.opp_lp.mood, LpHudMood::Burn);
        assert_all_badges_collision_free(&cf_ov);

        // 11. Full Burn Corpus Routing + Kind/Side-Scoped Trajectory Key Invariants:
        // Every burn card must emit a non-empty LpOverlayVisualKind::Burn trajectory path,
        // and Tremendous Fire must burn BOTH Opponent LP and Player LP with distinct keys.
        for (card_name, text, card_type, expected_sides) in [
            (
                "Sparks",
                "Inflict 200 points of damage to your opponent's Life Points.",
                CardType::SPELL,
                &[BoardSide::Opponent][..],
            ),
            (
                "Ookazi",
                "Inflict 800 points of damage to your opponent's Life Points.",
                CardType::SPELL,
                &[BoardSide::Opponent][..],
            ),
            (
                "Hinotama",
                "Inflict 500 damage to your opponent.",
                CardType::SPELL,
                &[BoardSide::Opponent][..],
            ),
            (
                "Tremendous Fire",
                "Inflict 1000 points of damage to your opponent's Life Points and 500 points of damage to your Life Points.",
                CardType::SPELL,
                &BoardSide::ALL[..],
            ),
            (
                "Dark Strike Fighter",
                "During your Main Phase 1: You can Tribute 1 monster; inflict damage to your opponent equal to the Tributed monster's Level on the field x 200.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                &[BoardSide::Opponent][..],
            ),
            (
                "Chain Strike",
                "Activate only as Chain Link 2 or higher; inflict 400 damage to your opponent times the Chain Link number of this card.",
                CardType::SPELL | CardType::QUICKPLAY,
                &[BoardSide::Opponent][..],
            ),
            (
                "Poison of the Old Man",
                "Activate 1 of these effects;\n● Gain 1200 LP.\n● Inflict 800 damage to your opponent.",
                CardType::SPELL | CardType::QUICKPLAY,
                &[BoardSide::Opponent][..],
            ),
            (
                "Wave-Motion Cannon",
                "During your Main Phase: You can send this face-up card to the GY; inflict 1000 damage to your opponent for each of your Standby Phases that have passed since this card was activated.",
                CardType::SPELL | CardType::CONTINUOUS,
                &[BoardSide::Opponent][..],
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(card_type), None);
            let burn_steps: Vec<VisualStep> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.action == ActionKind::DamageLP)
                .cloned()
                .collect();
            assert!(
                !burn_steps.is_empty(),
                "{card_name} must produce a DamageLP visual step"
            );
            let ov = build_board_overlays(&burn_steps);
            let sides: Vec<BoardSide> = ov
                .lp_trajectories
                .iter()
                .map(|t| t.target_side)
                .collect();
            assert_eq!(
                sides.as_slice(),
                expected_sides,
                "{card_name} burn trajectory target sides mismatch"
            );
            for traj in &ov.lp_trajectories {
                assert_eq!(traj.kind, LpOverlayVisualKind::Burn);
                assert!(
                    !traj.d_path.is_empty(),
                    "{card_name} burn trajectory must carry a non-empty SVG path for <animateMotion>"
                );
                assert!(
                    traj.key.ends_with(&format!("-burn-{}", traj.target_side.id_prefix())),
                    "{card_name} trajectory key `{}` must encode kind and target side",
                    traj.key
                );
            }
            assert_all_badges_collision_free(&ov);
        }

        // Switching between different LP kinds on step 0 (e.g., Poison of the Old Man Heal -> Burn)
        // must produce distinct DOM keys so Dioxus mounts a fresh SMIL <animateMotion> element.
        let pom_doc = ygo_psct_core::compile_card_text(
            "Activate 1 of these effects;\n● Gain 1200 LP.\n● Inflict 800 damage to your opponent.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let pom_steps: Vec<VisualStep> = pom_doc.all_visual_steps().into_iter().cloned().collect();
        let pom_heal_ov = build_board_overlays(std::slice::from_ref(&pom_steps[0]));
        let pom_burn_ov = build_board_overlays(std::slice::from_ref(&pom_steps[1]));
        assert_ne!(
            pom_heal_ov.lp_trajectories[0].key, pom_burn_ov.lp_trajectories[0].key,
            "Different LP trajectory kinds at step_offset 0 must never share a DOM key"
        );

        // 12. LP delta precision, DEF burn, Reflection, Per-Card Pay, and Damage-Prevention / Halving board checks:
        // - Tremendous Fire: Opponent LP shows `-1000 LP`, Player LP shows `-500 LP`.
        let tf_doc = ygo_psct_core::compile_card_text(
            "Inflict 1000 points of damage to your opponent's Life Points and 500 points of damage to your Life Points.",
            Some(CardType::SPELL),
            None,
        );
        let tf_steps: Vec<VisualStep> = tf_doc.all_visual_steps().into_iter().cloned().collect();
        let tf_ov = build_board_overlays(&tf_steps);
        assert_eq!(tf_ov.opp_lp.delta_label.as_deref(), Some("-1000 LP"));
        assert_eq!(tf_ov.player_lp.delta_label.as_deref(), Some("-500 LP"));
        assert_all_badges_collision_free(&tf_ov);

        // - Cyber Angel Benten: DEF-based burn renders `-DEF LP` (never `-ATK LP`).
        let benten_doc = ygo_psct_core::compile_card_text(
            "You can Ritual Summon this card with \"Machine Angel Ritual\". If this card destroys a monster by battle and sends it to the GY: Inflict damage to your opponent equal to that monster's original DEF in the GY. If this card is Tributed: You can add 1 LIGHT Fairy monster from your Deck to your hand.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let benten_burn: Vec<VisualStep> = benten_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::DamageLP)
            .cloned()
            .collect();
        let benten_ov = build_board_overlays(&benten_burn);
        assert_eq!(benten_ov.opp_lp.delta_label.as_deref(), Some("-DEF LP"));

        // - Barrel Behind the Door & Spell of Pain: purple ReflectDamage with mirror barrier.
        for (rname, rtext, rct) in [
            (
                "Barrel Behind the Door",
                "When a Spell/Trap Card, or monster effect, is activated that would inflict damage to you: Your opponent takes the damage instead.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Spell of Pain",
                "When your opponent activates a card or effect that would inflict effect damage to you: Your opponent takes the effect damage from that card or effect, instead.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let rdoc = ygo_psct_core::compile_card_text(rtext, Some(rct), None);
            let rsteps: Vec<VisualStep> = rdoc.all_visual_steps().into_iter().cloned().collect();
            let rov = build_board_overlays(&rsteps);
            assert_eq!(rov.opp_lp.mood, LpHudMood::Reflect, "{rname} must reflect onto Opp LP");
            assert_eq!(rov.opp_lp.delta_label.as_deref(), Some("REFLECT"));
            assert_eq!(rov.lp_trajectories[0].kind, LpOverlayVisualKind::Reflect);
            assert!(rov.lp_trajectories[0].mirror_pt.is_some());
            assert_all_badges_collision_free(&rov);
        }

        // - Chain Energy: per-card LP cost renders `-500× LP` on both LP rails.
        let ce_doc = ygo_psct_core::compile_card_text(
            "Each player must pay 500 Life Points per card to Normal Summon, Special Summon, Set or activate cards from his/her respective hand.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let ce_pay: Vec<VisualStep> = ce_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::PayLP)
            .cloned()
            .collect();
        let ce_ov = build_board_overlays(&ce_pay);
        assert_eq!(ce_ov.player_lp.delta_label.as_deref(), Some("-500× LP"));
        assert_eq!(ce_ov.opp_lp.delta_label.as_deref(), Some("-500× LP"));
        assert_all_badges_collision_free(&ce_ov);

        // - Damage Diet: HalveHit on Player LP with zero Burn trajectories.
        let dd_doc = ygo_psct_core::compile_card_text(
            "Halve all damage you take this turn. You can banish this card from your Graveyard; halve all effect damage you take this turn. (You cannot halve the same damage twice with this effect.)",
            Some(CardType::TRAP),
            None,
        );
        let dd_steps: Vec<VisualStep> = dd_doc.all_visual_steps().into_iter().cloned().collect();
        let dd_ov = build_board_overlays(&dd_steps[0..1]);
        assert_eq!(dd_ov.player_lp.mood, LpHudMood::HalveHit);
        assert!(dd_ov
            .lp_trajectories
            .iter()
            .all(|t| t.kind == LpOverlayVisualKind::HalveDamage));

        // - Eco, Mystical Spirit of the Forest: Burn onto Opp LP + PreventDamage shields on BOTH LP rails.
        let eco_doc = ygo_psct_core::compile_card_text(
            "When you take damage from an opponent's card effect: You can Special Summon this card from your hand, and if you do, inflict damage to your opponent equal to the damage you took, also both players take no further effect damage this turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let eco_steps: Vec<VisualStep> = eco_doc.all_visual_steps().into_iter().cloned().collect();
        let eco_ov = build_board_overlays(&eco_steps);
        assert_eq!(
            eco_ov
                .lp_trajectories
                .iter()
                .filter(|t| t.kind == LpOverlayVisualKind::Burn)
                .count(),
            1
        );
        assert_eq!(
            eco_ov
                .lp_trajectories
                .iter()
                .filter(|t| t.kind == LpOverlayVisualKind::PreventDamage)
                .count(),
            2
        );
        assert_all_badges_collision_free(&eco_ov);

        // - One Day of Peace: PreventDamage shields on both LP rails.
        let odp_doc = ygo_psct_core::compile_card_text(
            "Each player draws 1 card, and neither player takes damage until the end of the opponent's next turn.",
            Some(CardType::SPELL),
            None,
        );
        let odp_prevent: Vec<VisualStep> = odp_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::PreventDamage)
            .cloned()
            .collect();
        let odp_ov = build_board_overlays(&odp_prevent);
        assert_eq!(odp_ov.player_lp.mood, LpHudMood::Shield);
        assert_eq!(odp_ov.opp_lp.mood, LpHudMood::Shield);
        assert_eq!(odp_ov.lp_trajectories.len(), 2);
        assert_all_badges_collision_free(&odp_ov);

        // - Battlewasp - Halberd the Charge Effect 1: ATK halving produces ZERO LP trajectories.
        let halberd_doc = ygo_psct_core::compile_card_text(
            "1 Insect Tuner + 1+ non-Tuner monsters\nOnce per battle, during damage calculation, if this card attacks an opponent's monster with equal or higher ATK (Quick Effect): You can halve the ATK of that opponent's monster, during that damage calculation only.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let halberd_steps: Vec<VisualStep> = halberd_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let halberd_ov = build_board_overlays(&halberd_steps);
        assert!(halberd_ov.lp_trajectories.is_empty());
        assert_eq!(halberd_ov.player_lp.mood, LpHudMood::Idle);
        assert_eq!(halberd_ov.opp_lp.mood, LpHudMood::Idle);

        // 13. End-to-end board overlay checks for make-0 / long reduce-to-0 prevention,
        // opponent HalveBattleDamage routing, Mikanko & Curse Reflection Doll reflection,
        // and Reckless Greed plural Draw Phases skip.
        let kirin_doc = ygo_psct_core::compile_card_text(
            "You can Tribute this card to make any effect damage you take this turn 0.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let kirin_steps: Vec<VisualStep> =
            kirin_doc.all_visual_steps().into_iter().cloned().collect();
        let kirin_ov = build_board_overlays(&kirin_steps);
        assert_eq!(kirin_ov.player_lp.mood, LpHudMood::Shield);
        assert!(kirin_ov
            .lp_trajectories
            .iter()
            .all(|t| t.kind == LpOverlayVisualKind::PreventDamage));
        assert_all_badges_collision_free(&kirin_ov);

        let antimatter_doc = ygo_psct_core::compile_card_text(
            "2 Level 9 monsters\nAny battle damage this card with material inflicts to your opponent is halved.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let antimatter_steps: Vec<VisualStep> = antimatter_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let antimatter_ov = build_board_overlays(&antimatter_steps);
        assert_eq!(antimatter_ov.opp_lp.mood, LpHudMood::HalveHit);
        assert_eq!(antimatter_ov.player_lp.mood, LpHudMood::Idle);
        assert_all_badges_collision_free(&antimatter_ov);

        for (rname, rtext, rct) in [
            (
                "Hu-Li the Jewel Mikanko",
                "If this card is equipped with an Equip Card, it cannot be destroyed by battle and your opponent takes any battle damage you would have taken from battles involving this card.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Curse Reflection Doll",
                "When a monster effect is activated that would inflict damage to you: Your opponent takes that damage instead.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let rdoc = ygo_psct_core::compile_card_text(rtext, Some(rct), None);
            let rsteps: Vec<VisualStep> = rdoc.all_visual_steps().into_iter().cloned().collect();
            let rov = build_board_overlays(&rsteps);
            assert_eq!(rov.opp_lp.mood, LpHudMood::Reflect, "{rname} must reflect onto Opp LP");
            assert!(rov.lp_trajectories[0].mirror_pt.is_some());
            assert_all_badges_collision_free(&rov);
        }

        let rg_doc = ygo_psct_core::compile_card_text(
            "Draw 2 cards and skip your next 2 Draw Phases.",
            Some(CardType::TRAP),
            None,
        );
        let rg_steps: Vec<VisualStep> = rg_doc.all_visual_steps().into_iter().cloned().collect();
        assert_eq!(rg_steps.len(), 2);
        let rg_ov = build_board_overlays(&rg_steps);
        assert!(rg_ov.phase_strip.active);
        assert_eq!(rg_ov.phase_strip.skipped_phase, Some(DuelPhase::Draw));
        assert!(compute_phase_strip_jump_arc(&rg_ov.phase_strip).is_some());

        // 14. End-to-end board overlay checks for post-nominal symmetric heal (Rain of Mercy,
        // Morale Boost), active halve owner LP (Dirge of the Lost Dragon), bare Main Phase skip
        // (Master Peace, the True Dracoverlord), and Spell/Trap + Pendulum Scale declarations.
        let rom_doc = ygo_psct_core::compile_card_text(
            "Increase the Life Points of both players by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let rom_steps: Vec<VisualStep> = rom_doc.all_visual_steps().into_iter().cloned().collect();
        let rom_ov = build_board_overlays(&rom_steps);
        assert_eq!(rom_ov.player_lp.mood, LpHudMood::Heal);
        assert_eq!(rom_ov.opp_lp.mood, LpHudMood::Heal);
        assert_eq!(rom_ov.player_lp.delta_label.as_deref(), Some("+1000 LP"));
        assert_eq!(rom_ov.opp_lp.delta_label.as_deref(), Some("+1000 LP"));
        assert_eq!(rom_ov.lp_trajectories.len(), 2);
        assert_all_badges_collision_free(&rom_ov);

        let dirge_doc = ygo_psct_core::compile_card_text(
            "Activate this card by declaring 1 card name. Each time the declared card, or its effect, is activated, halve its owner's LP immediately after it resolves. During the End Phase, if this card halved a player's LP this turn, send this card to the GY. While your opponent controls a monster, this card cannot be destroyed by card effects.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let dirge_pay: Vec<VisualStep> = dirge_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::PayLP)
            .cloned()
            .collect();
        let dirge_ov = build_board_overlays(&dirge_pay);
        assert_eq!(dirge_ov.player_lp.mood, LpHudMood::PayCost);
        assert_eq!(dirge_ov.opp_lp.mood, LpHudMood::PayCost);
        assert_eq!(dirge_ov.player_lp.delta_label.as_deref(), Some("-½ LP"));
        assert_eq!(dirge_ov.opp_lp.delta_label.as_deref(), Some("-½ LP"));
        assert_eq!(dirge_ov.lp_trajectories.len(), 2);
        assert_all_badges_collision_free(&dirge_ov);

        let mp_doc = ygo_psct_core::compile_card_text(
            "Requires 3 Tributes to Normal Summon (cannot be Normal Set). To Tribute Summon this card face-up, you can Tribute Continuous Spells/Traps you control, as well as monsters. You can only use each of the following effects of \"Master Peace, the True Dracoverlord\" once per turn. When your opponent activates a monster effect in their hand or field and you control this Tribute Summoned card (Quick Effect): You can negate the activation, and if you do, destroy that monster. If this Tribute Summoned card is destroyed by battle, or is destroyed by an opponent's card effect while in its owner's Monster Zone: You can activate this effect; your opponent skips their next Main Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let mp_skip: Vec<VisualStep> = mp_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .cloned()
            .collect();
        let mp_ov = build_board_overlays(&mp_skip);
        assert!(mp_ov.phase_strip.active);
        assert_eq!(mp_ov.phase_strip.skipped_phase, Some(DuelPhase::Main1));
        assert_eq!(
            mp_ov.phase_strip.affected_players,
            Some(PhaseStripTarget::Opponent)
        );
        assert_eq!(mp_ov.phase_strip.header_label, "OPP SKIP: MP1");
        let (mp_from, mp_to, _) = compute_phase_strip_jump_arc(&mp_ov.phase_strip)
            .expect("Master Peace bare Main Phase skip must emit SP -> BP skip-over arc");
        assert_eq!(
            (mp_from, mp_to),
            (
                phase_pill_cx(DuelPhase::Standby),
                phase_pill_cx(DuelPhase::Battle)
            )
        );

        for (dname, dtext, dct, expected_kind) in [
            (
                "Chow Len the Prophet",
                "Once per turn: You can declare either Spell or Trap, then target 1 Set card in your opponent's Spell & Trap Zone; look at that target, and if it is the declared card type, that card cannot be activated this turn.",
                CardType::MONSTER | CardType::EFFECT,
                DeclarationKind::CardCategory,
            ),
            (
                "The Despair Uranus",
                "When this card is Tribute Summoned while you control no Spells/Traps: You can activate this effect; your opponent declares either Continuous Spell or Continuous Trap, then you Set 1 card of that type directly from your Deck. This card gains 300 ATK for each face-up Spell/Trap you control. Face-up cards in your Spell & Trap Zone cannot be destroyed by card effects.",
                CardType::MONSTER | CardType::EFFECT,
                DeclarationKind::CardCategory,
            ),
            (
                "Pendulum Shift",
                "Target 1 card in either player's Pendulum Zone and declare a Pendulum Scale from 1 to 10; this turn, that card becomes that Pendulum Scale.",
                CardType::SPELL,
                DeclarationKind::LevelOrNumber,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(dtext, Some(dct), None);
            let decl_steps: Vec<VisualStep> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.sub_detail == SubActionDetail::DeclareCardOrType)
                .cloned()
                .collect();
            let ov = build_board_overlays(&decl_steps);
            assert_eq!(
                ov.center_stage.as_ref().map(|c| c.kind),
                Some(CenterStageWidgetKind::Declaration(expected_kind)),
                "{dname} must render Declaration widget with {expected_kind:?}"
            );
        }
    }

    #[test]
    fn duel_board_living_animations_css_invariants() {
        use crate::components::requirement_drawer::tests::{
            find_rule_prop, parse_css_blocks_in_scope, strip_css_comments, ParsedCssRule,
        };

        let css_raw = include_str!("../../../../web/styles.css");
        let css_clean = strip_css_comments(css_raw);
        let mut rules: Vec<ParsedCssRule<'_>> = Vec::new();
        parse_css_blocks_in_scope(&css_clean, None, &mut rules);

        let reduced_media = Some("(prefers-reduced-motion: reduce)");

        // 1. Living kinetic SVG layers (burn fireball, heal motes, pay orbs, reflect bolt,
        // combat lances, shield sparks, decree ripples, phase jump arcs) must NEVER be hidden
        // with `display: none` under base CSS or `prefers-reduced-motion: reduce`.
        for kinetic_sel in [".duel-kinetic-only", ".duel-kinetic-layer"] {
            assert_eq!(
                find_rule_prop(&rules, None, kinetic_sel, "display"),
                None,
                "{kinetic_sel} must not set display in base CSS"
            );
            assert_eq!(
                find_rule_prop(&rules, reduced_media, kinetic_sel, "display"),
                None,
                "{kinetic_sel} must never be hidden with display: none under prefers-reduced-motion: reduce"
            );
        }

        // 2. All 35 living Duel Board CSS mechanic animations (Tickets 1 + 2 + 3) must remain
        // active at their normal snappy 1.0x durations, `@media (prefers-reduced-motion: reduce)`
        // must neither disable, hide, nor slow them down, and zero resting elements may carry
        // `will-change` layer promotions.
        let parse_css_seconds = |token: &str| -> Option<f64> {
            let trimmed = token.trim();
            if let Some(ms) = trimmed.strip_suffix("ms") {
                ms.parse::<f64>().ok().map(|v| v / 1000.0)
            } else if let Some(s) = trimmed.strip_suffix('s') {
                s.parse::<f64>().ok()
            } else {
                None
            }
        };

        for (anim_sel, expected_base_secs) in [
            (".duel-anim-coin-flip", 1.35),
            (".duel-anim-die-tumble", 1.5),
            (".duel-anim-sunburst-spin", 9.0),
            (".duel-anim-clock-sweep", 2.4),
            (".duel-anim-shield-pulse", 1.5),
            (".duel-anim-delta-pulse", 0.9),
            (".duel-anim-mirror-shimmer", 0.95),
            (".duel-anim-countdown-ring", 2.4),
            (".duel-anim-card-flip-x", 1.8),
            (".duel-anim-flip-front", 1.8),
            (".duel-anim-flip-back", 1.8),
            (".duel-anim-target-lock", 1.15),
            (".duel-anim-nontarget-pulse", 1.6),
            (".duel-anim-surge-pop", 1.1),
            (".duel-anim-chain-snap", 1.25),
            (".duel-anim-column-beam", 1.5),
            (".duel-anim-tuner-spin", 3.2),
            (".duel-anim-dna-wave", 1.4),
            (".duel-anim-reveal-fan", 1.65),
            (".duel-anim-reveal-fan-opp", 1.65),
            (".duel-anim-shatter-burst", 1.05),
            (".duel-anim-rift-spin", 2.6),
            (".duel-anim-tribute-beam", 1.25),
            (".duel-anim-tribute-beam-opp", 1.25),
            (".duel-anim-flight-flip", 1.15),
            (".duel-anim-boomerang-dash", 1.4),
            (".duel-anim-token-materialize", 1.45),
            (".duel-anim-xyz-stack", 1.8),
            (".duel-anim-summon-vortex", 2.8),
            (".duel-anim-synchro-rings", 1.5),
            (".duel-anim-link-circuit", 1.35),
            (".duel-anim-ritual-flame", 1.3),
            (".duel-anim-equip-tether", 1.1),
            (".duel-anim-deck-riffle", 1.15),
            (".duel-anim-search-scan", 1.25),
            (".duel-anim-column-hop", 1.3),
            (".duel-anim-floodgate-barrier", 1.6),
            (".duel-anim-zone-lock-x", 1.45),
            (".duel-anim-self-lock-pulse", 1.9),
            (".duel-anim-aegis-shimmer", 2.1),
            (".duel-anim-aegis-prism", 2.4),
            (".duel-anim-intercept-flash", 1.55),
            (".duel-anim-redirect-stream", 1.2),
            (".duel-anim-unrespondable-wave", 1.7),
            (".duel-anim-extra-ns-halo", 2.8),
            (".duel-anim-fasttrack-bolt", 1.15),
            (".duel-anim-origin-beacon", 1.85),
        ] {
            let base_anim = find_rule_prop(&rules, None, anim_sel, "animation");
            let base_anim_val = base_anim.unwrap_or_else(|| {
                panic!("{anim_sel} must define a live base animation");
            });
            assert!(
                !base_anim_val.starts_with("none"),
                "{anim_sel} must define a live base animation"
            );
            assert_eq!(
                find_rule_prop(&rules, None, anim_sel, "will-change"),
                None,
                "{anim_sel} must not set `will-change` on resting elements"
            );
            // In CSS `animation` shorthand, the first `<time>` token is `animation-duration`.
            let base_secs = base_anim_val
                .split_whitespace()
                .find_map(parse_css_seconds)
                .unwrap_or_else(|| {
                    panic!(
                        "{anim_sel} base `animation` must include a parseable duration, got `{base_anim_val}`"
                    )
                });
            assert!(
                (base_secs - expected_base_secs).abs() < 1e-6,
                "{anim_sel} base animation duration must remain at normal speed ({expected_base_secs}s), got {base_secs}s (`{base_anim_val}`)"
            );
            for forbidden_prop in [
                "animation",
                "animation-duration",
                "animation-play-state",
                "display",
                "will-change",
            ] {
                assert_eq!(
                    find_rule_prop(&rules, reduced_media, anim_sel, forbidden_prop),
                    None,
                    "{anim_sel} must not override `{forbidden_prop}` under prefers-reduced-motion: reduce"
                );
            }
        }

        // 3. No Duel Board CSS rule (`.duel-*`) anywhere in `web/styles.css` may set `will-change`
        // on resting elements.
        for rule in &rules {
            let is_duel_rule = rule.selectors.iter().any(|sel| {
                sel.split(|c: char| {
                    !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
                })
                .any(|tok| tok.starts_with(".duel-"))
            });
            if is_duel_rule {
                assert!(
                    !rule
                        .declarations
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case("will-change")),
                    "Duel Board CSS rule `{:?}` must not declare `will-change` on resting elements",
                    rule.selectors
                );
            }
        }
    }

    #[test]
    fn coexisting_lp_and_combat_modifier_badges_never_occlude_anchor_widgets() {
        use ygo_psct_core::types::CardType;

        let assert_no_badge_occludes_anchor_widgets =
            |label: &str, overlays: &BoardOverlayGeometry| {
                let mut badge_rects: Vec<(String, BadgeRect)> = Vec::new();
                for p in &overlays.pulses {
                    if !p.badge_text.is_empty() {
                        badge_rects.push((
                            p.badge_text.clone(),
                            BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18),
                        ));
                    }
                }
                for a in &overlays.arcs {
                    if a.show_badge && !a.badge_text.is_empty() {
                        badge_rects.push((
                            a.badge_text.clone(),
                            BadgeRect::from_center(a.badge_x, a.badge_y, a.badge_w, 18),
                        ));
                    }
                }
                for t in &overlays.lp_trajectories {
                    if !t.badge_text.is_empty() {
                        badge_rects.push((
                            t.badge_text.clone(),
                            BadgeRect::from_center(t.badge_x, t.badge_y, t.badge_w, 18),
                        ));
                    }
                }

                let mut anchor_rects: Vec<(&'static str, BadgeRect)> = Vec::new();
                for t in &overlays.lp_trajectories {
                    if let Some((mx, my)) = t.mirror_pt {
                        anchor_rects.push(("mirror_pt", BadgeRect::from_center(mx, my, 56, 34)));
                    }
                    if let Some((px, py)) = t.pierce_def_pt {
                        anchor_rects
                            .push(("pierce_def_pt", BadgeRect::from_center(px, py, 52, 36)));
                    }
                    if let Some((mx, my)) = t.modifier_pt {
                        anchor_rects.push(("modifier_pt", BadgeRect::from_center(mx, my, 38, 38)));
                    }
                    if t.kind == LpOverlayVisualKind::PreventDamage {
                        anchor_rects.push((
                            "prevent_damage_sparks",
                            compute_prevent_damage_spark_rect(t.target_side),
                        ));
                    }
                }

                for (a_idx, (a_name, a_rect)) in anchor_rects.iter().enumerate() {
                    for (b_name, b_rect) in anchor_rects.iter().skip(a_idx + 1) {
                        assert!(
                            !a_rect.intersects(b_rect, 2),
                            "{label}: anchor widget {a_name} at {a_rect:?} collided with {b_name} at {b_rect:?}"
                        );
                    }
                }

                for (b_idx, (b_text, b_rect)) in badge_rects.iter().enumerate() {
                    for (w_name, w_rect) in &anchor_rects {
                        assert!(
                            !b_rect.intersects(w_rect, 4),
                            "{label}: floating badge '{b_text}' at {b_rect:?} occluded {w_name} at {w_rect:?}"
                        );
                    }
                    for (o_text, o_rect) in badge_rects.iter().skip(b_idx + 1) {
                        assert!(
                            !b_rect.intersects(o_rect, 4),
                            "{label}: floating badge '{b_text}' at {b_rect:?} collided with '{o_text}' at {o_rect:?}"
                        );
                    }
                }
            };

        for (name, text, ct, expected_mod) in [
            (
                "Split Mirror of the Underworld (#42952160)",
                "When you take damage from your opponent's card effect or their monster's attack: Apply the appropriate effect based on the type of damage.\n● Battle: Special Summon 1 monster from your GY, with ATK less than or equal to the damage, and if you do, end the Battle Phase after the Damage Step.\n● Effect: Inflict double the damage you took to your opponent.\nYou can only activate 1 \"Split Mirror of the Underworld\" per turn.",
                CardType::TRAP,
                LpOverlayVisualKind::DoubleDamage,
            ),
            (
                "Volcanic Emission (#58143766)",
                "Activate 1 of these effects (but you can only use each effect of \"Volcanic Emission\" once per turn);\n● Take 1 \"Volcanic\" monster from your Deck, and either add it to your hand or Special Summon it, ignoring its Summoning conditions, but return it to the hand during the End Phase.\n● Target 1 Pyro monster on the field; inflict damage to your opponent equal to that monster's original ATK, or if you targeted a monster you control, the damage is halved.",
                CardType::TRAP,
                LpOverlayVisualKind::HalveDamage,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let all_steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();

            // Verify every conjunction playback frame is collision-free.
            for (f_idx, frame) in build_conjunction_playback_frames(&all_steps)
                .iter()
                .enumerate()
            {
                let start = frame.indices.first().copied().unwrap_or(0);
                let count = frame.indices.len();
                let ov = build_board_overlays_with_context(
                    &all_steps[..start],
                    &all_steps[start..start + count],
                );
                assert_no_badge_occludes_anchor_widgets(
                    &format!("{name} playback frame {f_idx}"),
                    &ov,
                );
            }

            // Verify every sub-clause and sentence active_slice (matching PsctInspectorView /
            // CardDossierView clause selection) is collision-free and confirm Burn + modifier coexist.
            let mut saw_coexisting_slice = false;
            for (b_idx, block) in doc.all_blocks().enumerate() {
                for (s_idx, sent) in block.all_sentences().enumerate() {
                    let mut sent_steps = Vec::new();
                    sent.collect_visual_steps(&mut sent_steps);
                    let sent_owned: Vec<VisualStep> = sent_steps.into_iter().cloned().collect();
                    if !sent_owned.is_empty() {
                        let ov = build_board_overlays(&sent_owned);
                        assert_no_badge_occludes_anchor_widgets(
                            &format!("{name} block {b_idx} sentence {s_idx}"),
                            &ov,
                        );
                        let has_burn = ov
                            .lp_trajectories
                            .iter()
                            .any(|t| t.kind == LpOverlayVisualKind::Burn);
                        let has_mod = ov
                            .lp_trajectories
                            .iter()
                            .any(|t| t.kind == expected_mod && t.modifier_pt.is_some());
                        if has_burn && has_mod {
                            saw_coexisting_slice = true;
                        }
                    }
                    for (sc_idx, sub) in sent.resolution.sub_clauses.iter().enumerate() {
                        if !sub.visual_steps.is_empty() {
                            let ov = build_board_overlays(&sub.visual_steps);
                            assert_no_badge_occludes_anchor_widgets(
                                &format!("{name} block {b_idx} sentence {s_idx} sub {sc_idx}"),
                                &ov,
                            );
                        }
                    }
                }
            }

            assert!(
                saw_coexisting_slice,
                "{name} must have a sentence active_slice where DamageLP (Burn) and {expected_mod:?} coexist; steps = {all_steps:#?}"
            );

            // Also verify the full combined step list remains collision-free.
            let combined_ov = build_board_overlays(&all_steps);
            assert_no_badge_occludes_anchor_widgets(&format!("{name} combined"), &combined_ov);
        }

        // Also verify pre-reservation for `mirror_pt` (ReflectDamage) and `pierce_def_pt`
        // (PiercingDamage) when preceded by a sibling DamageLP step in the same `active_slice`.
        let burn_doc = ygo_psct_core::compile_card_text(
            "Inflict 1000 damage to your opponent.",
            Some(CardType::SPELL),
            None,
        );
        let burn_step = burn_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .cloned()
            .expect("burn step");
        let reflect_doc = ygo_psct_core::compile_card_text(
            "When an opponent's monster declares an attack: Your opponent takes any battle damage you would have taken from this battle instead.",
            Some(CardType::TRAP),
            None,
        );
        let reflect_step = reflect_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::ReflectDamage)
            .cloned()
            .expect("reflect step");
        let pierce_doc = ygo_psct_core::compile_card_text(
            "If this card attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let pierce_step = pierce_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::PiercingDamage)
            .cloned()
            .expect("pierce step");

        let burn_plus_reflect = build_board_overlays(&[burn_step.clone(), reflect_step]);
        assert!(burn_plus_reflect
            .lp_trajectories
            .iter()
            .any(|t| t.mirror_pt.is_some()));
        assert_no_badge_occludes_anchor_widgets("Burn + ReflectDamage", &burn_plus_reflect);

        let burn_plus_pierce = build_board_overlays(&[burn_step, pierce_step]);
        assert!(burn_plus_pierce
            .lp_trajectories
            .iter()
            .any(|t| t.pierce_def_pt.is_some()));
        assert_no_badge_occludes_anchor_widgets("Burn + PiercingDamage", &burn_plus_pierce);

        // Coexisting DirectAttack + HalveBattleDamage (Crystal Beast Amethyst Cat, Dragunity Pilum)
        // and PiercingDamage + DoubleBattleDamage (Blue-Eyes Chaos MAX Dragon) must render without
        // badge or anchor collisions (including `pierce_def_pt` vs `modifier_pt`).
        for (name, text, ct, primary_kind, scale_kind) in [
            (
                "Crystal Beast Amethyst Cat (#32933942)",
                "This card can attack your opponent directly, but when it uses this effect, any battle damage it inflicts to your opponent is halved. If this face-up card is destroyed in a Monster Zone, you can place it face-up in your Spell & Trap Zone as a Continuous Spell, instead of sending it to the GY.",
                CardType::MONSTER | CardType::EFFECT,
                LpOverlayVisualKind::DirectAttack,
                LpOverlayVisualKind::HalveDamage,
            ),
            (
                "Dragunity Pilum (#52977572)",
                "When this card is Normal Summoned: You can Special Summon 1 Winged Beast \"Dragunity\" monster from your hand, then equip it with this card. While this card is equipped to a monster, that monster can attack your opponent directly, but when it does so using this effect, the battle damage inflicted to your opponent is halved.",
                CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
                LpOverlayVisualKind::DirectAttack,
                LpOverlayVisualKind::HalveDamage,
            ),
            (
                "Blue-Eyes Chaos MAX Dragon (#55410871)",
                "You can Ritual Summon this card with \"Chaos Form\". Must be Ritual Summoned. Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. If this card attacks a Defense Position monster, inflict double piercing battle damage.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                LpOverlayVisualKind::PiercingDamage,
                LpOverlayVisualKind::DoubleDamage,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            for (f_idx, frame) in build_conjunction_playback_frames(&steps).iter().enumerate() {
                let start = frame.indices.first().copied().unwrap_or(0);
                let count = frame.indices.len();
                let ov = build_board_overlays_with_context(
                    &steps[..start],
                    &steps[start..start + count],
                );
                assert_no_badge_occludes_anchor_widgets(&format!("{name} frame {f_idx}"), &ov);
            }
            let mut saw_coexisting = false;
            for (b_idx, block) in doc.all_blocks().enumerate() {
                for (s_idx, sent) in block.all_sentences().enumerate() {
                    let mut sent_steps = Vec::new();
                    sent.collect_visual_steps(&mut sent_steps);
                    let sent_owned: Vec<VisualStep> = sent_steps.into_iter().cloned().collect();
                    if !sent_owned.is_empty() {
                        let ov = build_board_overlays(&sent_owned);
                        assert_no_badge_occludes_anchor_widgets(
                            &format!("{name} block {b_idx} sentence {s_idx}"),
                            &ov,
                        );
                        let has_primary = ov.lp_trajectories.iter().any(|t| t.kind == primary_kind);
                        let has_scale = ov
                            .lp_trajectories
                            .iter()
                            .any(|t| t.kind == scale_kind && t.modifier_pt.is_some());
                        if has_primary && has_scale {
                            saw_coexisting = true;
                        }
                    }
                    for (sc_idx, sub) in sent.resolution.sub_clauses.iter().enumerate() {
                        if !sub.visual_steps.is_empty() {
                            let ov = build_board_overlays(&sub.visual_steps);
                            assert_no_badge_occludes_anchor_widgets(
                                &format!("{name} block {b_idx} sentence {s_idx} sub {sc_idx}"),
                                &ov,
                            );
                        }
                    }
                }
            }
            assert!(
                saw_coexisting,
                "{name} must render coexisting {primary_kind:?} + {scale_kind:?} in the same sentence active_slice"
            );
            let combined_ov = build_board_overlays(&steps);
            assert_no_badge_occludes_anchor_widgets(&format!("{name} combined"), &combined_ov);
        }

        // Doble Passe (#79997591): Sentence 1 routes DirectAttack lance to Player LP (#player-lp-hud)
        // and Burn to Opponent LP (#opp-lp-hud); Sentence 2 routes DirectAttack lance to Opponent LP.
        let doble_doc = ygo_psct_core::compile_card_text(
            "When an opponent's monster declares an attack on a face-up Attack Position monster you control: Make your opponent's attack a direct attack instead and inflict damage to your opponent equal to the ATK of the attack target you control. Also, that monster you control can attack your opponent directly this turn.",
            Some(CardType::TRAP),
            None,
        );
        let doble_steps: Vec<VisualStep> =
            doble_doc.all_visual_steps().into_iter().cloned().collect();
        let doble_frames = build_conjunction_playback_frames(&doble_steps);
        let mut saw_player_direct = false;
        let mut saw_opp_direct = false;
        for (f_idx, frame) in doble_frames.iter().enumerate() {
            let start = frame.indices.first().copied().unwrap_or(0);
            let count = frame.indices.len();
            let ov = build_board_overlays_with_context(
                &doble_steps[..start],
                &doble_steps[start..start + count],
            );
            assert_no_badge_occludes_anchor_widgets(&format!("Doble Passe frame {f_idx}"), &ov);
            for t in &ov.lp_trajectories {
                if t.kind == LpOverlayVisualKind::DirectAttack {
                    if t.target_side == BoardSide::Player {
                        saw_player_direct = true;
                    } else if t.target_side == BoardSide::Opponent {
                        saw_opp_direct = true;
                    }
                }
            }
        }
        assert!(
            saw_player_direct && saw_opp_direct,
            "Doble Passe must route Step 1 DirectAttack to Player LP and Step 2 DirectAttack to Opponent LP"
        );
    }

    #[test]
    fn prevent_damage_badge_clears_deflected_spark_trajectory_box() {
        use ygo_psct_core::types::CardType;

        // 1. Verify spark bounding boxes strictly cover the animated spark trajectories on both sides.
        for side in BoardSide::ALL {
            let hud = lp_hud_spec(side);
            let spark_rect = compute_prevent_damage_spark_rect(side);
            if side == BoardSide::Player {
                // Spark 1/2 launch at y = hud.y - 20 with r <= 3.6 -> top >= hud.y - 24 = 576
                assert!(spark_rect.y <= hud.y - 24);
                assert!(spark_rect.y + spark_rect.h >= hud.y);
            } else {
                // Mirrored: launch at y = hud.y + hud.h + 20 with r <= 3.6 -> bottom <= hud.y + hud.h + 24 = 104
                assert!(spark_rect.y <= hud.y + hud.h);
                assert!(spark_rect.y + spark_rect.h >= hud.y + hud.h + 24);
            }
            assert!(spark_rect.x <= hud.cx - 48);
            assert!(spark_rect.x + spark_rect.w >= hud.cx + 48);
        }

        // 2. Hu-Li the Jewel Mikanko (#6327734) Step 0 (Player PreventDamage), Opponent PreventDamage,
        // and One Day of Peace (Both sides PreventDamage): zero intersection between PreventDamage
        // floating badge rect and deflected spark trajectory bounding box.
        for (name, text, ct) in [
            (
                "Hu-Li the Jewel Mikanko (#6327734)",
                "If this card is not equipped with an Equip Card, you take no damage from battles involving this card. If this card is equipped with an Equip Card, it cannot be destroyed by battle and your opponent takes any battle damage you would have taken from battles involving this card.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Opponent PreventDamage",
                "Your opponent takes no battle damage from attacks involving this card.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "One Day of Peace (#73628505)",
                "Each player draws 1 card, and neither player takes damage until the end of the opponent's next turn.",
                CardType::SPELL,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let prev_steps: Vec<VisualStep> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.sub_detail == SubActionDetail::PreventDamage)
                .cloned()
                .collect();
            assert!(!prev_steps.is_empty(), "{name} must emit PreventDamage");
            let ov = build_board_overlays(&prev_steps);
            for traj in &ov.lp_trajectories {
                assert_eq!(traj.kind, LpOverlayVisualKind::PreventDamage);
                let spark_rect = compute_prevent_damage_spark_rect(traj.target_side);
                if !traj.badge_text.is_empty() {
                    let badge_rect =
                        BadgeRect::from_center(traj.badge_x, traj.badge_y, traj.badge_w, 18);
                    assert!(
                        !badge_rect.intersects(&spark_rect, 4),
                        "{name}: PreventDamage badge {badge_rect:?} overlaps deflected spark zone {spark_rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn combat_to_lp_step_zone_tag_matches_resolved_target_sides() {
        use ygo_psct_core::types::CardType;

        // 1. Real Modern PSCT card: Doble Passe (#79997591)
        // Step 2 (index 1) routes opponent's direct attack into Player LP;
        // Step 3 (index 2) lets your monster attack Opponent LP directly.
        let doble_doc = ygo_psct_core::compile_card_text(
            "When an opponent's monster declares an attack on a face-up Attack Position monster you control: Make your opponent's attack a direct attack instead and inflict damage to your opponent equal to the ATK of the attack target you control. Also, that monster you control can attack your opponent directly this turn.",
            Some(CardType::TRAP),
            None,
        );
        let doble_steps: Vec<VisualStep> =
            doble_doc.all_visual_steps().into_iter().cloned().collect();
        assert!(
            doble_steps.len() >= 3,
            "Doble Passe must produce at least 3 visual steps, got {}",
            doble_steps.len()
        );
        assert_eq!(
            format_step_zone_tag(&doble_steps[1], false),
            "Monster → Player LP",
            "Doble Passe Step 2 must route DirectAttack zone tag to Player LP"
        );
        assert_eq!(
            format_step_zone_tag(&doble_steps[2], false),
            "Monster → Opponent LP",
            "Doble Passe Step 3 must route DirectAttack zone tag to Opponent LP"
        );

        // 2. Invariant across all target controllers for both DirectAttack and PiercingDamage:
        // `format_step_zone_tag` must always agree with `resolve_lp_target_sides`.
        let make_combat_step = |sub_detail: SubActionDetail, controller: TargetController| {
            let mut s = doble_steps[1].clone();
            s.action = ActionKind::BattleModifier;
            s.sub_detail = sub_detail;
            s.affected_controller = controller;
            s
        };

        for (controller, expected_who) in [
            (TargetController::SelfControl, "Player LP"),
            (TargetController::OpponentControl, "Opponent LP"),
            (TargetController::Either, "Both LP"),
        ] {
            let direct = make_combat_step(SubActionDetail::DirectAttack, controller);
            assert_eq!(
                format_step_zone_tag(&direct, false),
                format!("Monster → {expected_who}"),
                "DirectAttack zone tag must match resolved side for {controller:?}"
            );

            let piercing = make_combat_step(SubActionDetail::PiercingDamage, controller);
            assert_eq!(
                format_step_zone_tag(&piercing, false),
                format!("DEF Monster → {expected_who}"),
                "PiercingDamage zone tag must match resolved side for {controller:?}"
            );
        }
    }

    #[test]
    fn in_slot_stat_and_pendulum_scale_vfx_invariants() {
        use std::collections::HashSet;
        use ygo_psct_core::types::CardType;

        // 1. All 7 ChangeStat SubActionDetails map to distinct InSlotVisualKinds, unique slugs,
        // and expected role badges, distinguishing permanent vs temporary boosts.
        let mut seen_slugs = HashSet::new();
        for (detail, expected_kind, expected_badge) in [
            (
                SubActionDetail::StatGain,
                InSlotVisualKind::StatGain,
                "ATK+",
            ),
            (
                SubActionDetail::StatLose,
                InSlotVisualKind::StatLose,
                "ATK-",
            ),
            (
                SubActionDetail::StatSetZero,
                InSlotVisualKind::StatSetZero,
                "=0",
            ),
            (
                SubActionDetail::StatDouble,
                InSlotVisualKind::StatDouble,
                "×2",
            ),
            (
                SubActionDetail::StatHalve,
                InSlotVisualKind::StatHalve,
                "÷2",
            ),
            (
                SubActionDetail::StatSwitch,
                InSlotVisualKind::StatSwitch,
                "A⇄D",
            ),
            (
                SubActionDetail::StatBecome,
                InSlotVisualKind::StatBecome,
                "=VAL",
            ),
        ] {
            let mut perm_step = make_step(
                StepTiming::Resolution,
                ActionKind::ChangeStat,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            perm_step.sub_detail = detail;
            let perm_ov = build_board_overlays(&[perm_step.clone()]);
            assert_eq!(perm_ov.pulses.len(), 1);
            let p = &perm_ov.pulses[0];
            assert_eq!(p.kind, expected_kind);
            assert!(
                !p.is_temporary,
                "{detail:?} without delayed_phase must be permanent"
            );
            assert_eq!(
                in_place_role_badge(&perm_step, false).as_deref(),
                Some(expected_badge)
            );
            assert!(seen_slugs.insert(p.kind.id_slug()));

            let mut temp_step = perm_step;
            temp_step.phase_timing.delayed_phase = Some(DuelPhase::End);
            let temp_ov = build_board_overlays(&[temp_step]);
            assert_eq!(temp_ov.pulses.len(), 1);
            assert!(
                temp_ov.pulses[0].is_temporary,
                "{detail:?} with delayed_phase must flag is_temporary = true"
            );
        }

        // 2. Monster Level/Rank vs Pendulum Scale S/T slots 1 & 5 routing and 180° symmetry.
        let (p_blue, p_red) = pendulum_scale_slot_centers(BoardSide::Player);
        let (o_blue, o_red) = pendulum_scale_slot_centers(BoardSide::Opponent);
        assert_eq!(
            p_blue, PLAYER_5SLOT_X[0],
            "Player Blue Scale must anchor on S/T slot 1"
        );
        assert_eq!(
            p_red, PLAYER_5SLOT_X[4],
            "Player Red Scale must anchor on S/T slot 5"
        );
        assert_eq!(
            p_blue + o_blue,
            PLAYMAT_WIDTH,
            "Blue Scale must be 180° symmetric"
        );
        assert_eq!(
            p_red + o_red,
            PLAYMAT_WIDTH,
            "Red Scale must be 180° symmetric"
        );

        // Monster Level Increase routes to MonsterZone (never S/T slots 1 & 5).
        let mut lvl_step = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeLevelRankScale,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        lvl_step.item_class = AffectedItemClass::Monster;
        lvl_step.sub_detail = SubActionDetail::IncreaseLevel;
        let lvl_ov = build_board_overlays_for_card(
            &[],
            &[lvl_step.clone()],
            0,
            0,
            Some(CardType::MONSTER | CardType::EFFECT),
            &[],
        );
        assert_eq!(lvl_ov.pulses.len(), 1);
        assert_eq!(lvl_ov.pulses[0].zone, DuelZone::MonsterZone);
        assert_eq!(lvl_ov.pulses[0].kind, InSlotVisualKind::LevelIncrease);
        assert_eq!(lvl_ov.pulses[0].scale_pair_cx, None);

        // Pendulum Scale modulation in a Pendulum block routes strictly to SpellTrapZone slots 1 & 5.
        for (detail, expected_kind, expected_badge) in [
            (
                SubActionDetail::IncreaseLevel,
                InSlotVisualKind::PendulumScaleIncrease,
                "SC+",
            ),
            (
                SubActionDetail::DecreaseLevel,
                InSlotVisualKind::PendulumScaleDecrease,
                "SC-",
            ),
            (
                SubActionDetail::None,
                InSlotVisualKind::PendulumScaleModulate,
                "SCALE",
            ),
        ] {
            let mut scale_step = make_step(
                StepTiming::Resolution,
                ActionKind::ChangeLevelRankScale,
                None,
                vec![DuelZone::Field],
                None,
                CountSpec::Exact(1),
            );
            scale_step.sub_detail = detail;
            scale_step.from_controller = TargetController::SelfControl;
            let ov = build_board_overlays_for_card(
                &[],
                &[scale_step.clone()],
                0,
                1,
                Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
                &[],
            );
            assert_eq!(ov.pulses.len(), 1);
            assert_eq!(ov.pulses[0].zone, DuelZone::SpellTrapZone);
            assert_eq!(ov.pulses[0].kind, expected_kind);
            assert_eq!(ov.pulses[0].scale_pair_cx, Some((p_blue, p_red)));
            assert_eq!(
                in_place_role_badge(&scale_step, true).as_deref(),
                Some(expected_badge)
            );
        }

        // Opponent Pendulum Scale mirrors to Opponent S/T slots 1 & 5.
        let mut opp_scale = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeLevelRankScale,
            None,
            vec![DuelZone::SpellTrapZone],
            None,
            CountSpec::Exact(1),
        );
        opp_scale.sub_detail = SubActionDetail::DecreaseLevel;
        opp_scale.from_controller = TargetController::OpponentControl;
        let opp_ov = build_board_overlays(&[opp_scale]);
        assert_eq!(opp_ov.pulses.len(), 1);
        assert_eq!(opp_ov.pulses[0].side, BoardSide::Opponent);
        assert_eq!(opp_ov.pulses[0].zone, DuelZone::SpellTrapZone);
        assert_eq!(opp_ov.pulses[0].scale_pair_cx, Some((o_blue, o_red)));
    }

    #[test]
    fn in_slot_position_battle_and_control_vfx_invariants() {
        // 1. All 5 ChangePosition SubActionDetails map to distinct animated rotation / flip kinds.
        for (detail, is_fd, expected_kind, expected_badge) in [
            (
                SubActionDetail::ToDefensePosition,
                false,
                InSlotVisualKind::PosToDefense,
                "→DEF",
            ),
            (
                SubActionDetail::ToAttackPosition,
                false,
                InSlotVisualKind::PosToAttack,
                "→ATK",
            ),
            (
                SubActionDetail::SwitchBattlePosition,
                false,
                InSlotVisualKind::PosSwitch,
                "POS",
            ),
            (
                SubActionDetail::FlipFaceDown,
                true,
                InSlotVisualKind::PosFlipFaceDown,
                "FLIP▼",
            ),
            (
                SubActionDetail::FlipFaceUp,
                false,
                InSlotVisualKind::PosFlipFaceUp,
                "FLIP▲",
            ),
            (
                SubActionDetail::SwitchBattlePosition,
                true,
                InSlotVisualKind::PosFlipFaceDown,
                "POS",
            ),
        ] {
            let mut step = make_step(
                StepTiming::Resolution,
                ActionKind::ChangePosition,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            step.sub_detail = detail;
            step.is_face_down = is_fd;
            let ov = build_board_overlays(&[step.clone()]);
            assert_eq!(ov.pulses.len(), 1);
            assert_eq!(ov.pulses[0].kind, expected_kind);
            assert_eq!(ov.pulses[0].zone, DuelZone::MonsterZone);
            assert_eq!(
                in_place_role_badge(&step, false).as_deref(),
                Some(expected_badge)
            );
        }

        // 2. Monster-side BattleModifier variants stay on ZoneBoard (MonsterZone) with distinct VFX.
        for (detail, expected_kind, expected_badge) in [
            (
                SubActionDetail::MultiAttack,
                InSlotVisualKind::BattleMultiAttack,
                "×ATK",
            ),
            (
                SubActionDetail::RedirectOrForceAttack,
                InSlotVisualKind::BattleRedirectOrLock,
                "⚔LOCK",
            ),
            (
                SubActionDetail::DefensePositionAttack,
                InSlotVisualKind::BattleDefAttack { apply_def: false },
                "DEF⚔",
            ),
            (
                SubActionDetail::DefensePositionAttackApplyDef,
                InSlotVisualKind::BattleDefAttack { apply_def: true },
                "DEF⚔",
            ),
        ] {
            let mut step = make_step(
                StepTiming::Resolution,
                ActionKind::BattleModifier,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            step.sub_detail = detail;
            assert_eq!(
                classify_step_visual_channel(&step),
                StepVisualChannel::ZoneBoard
            );
            let ov = build_board_overlays(&[step.clone()]);
            assert_eq!(ov.pulses.len(), 1);
            assert_eq!(ov.pulses[0].kind, expected_kind);
            assert_eq!(ov.pulses[0].zone, DuelZone::MonsterZone);
            assert_eq!(
                in_place_role_badge(&step, false).as_deref(),
                Some(expected_badge)
            );
        }

        // 3. ChangeControl: TakeControl (Opp->Player), GiveControl (Player->Opp), SwitchControl (bidirectional).
        let p_mz = resolve_zone_port(BoardSide::Player, DuelZone::MonsterZone, 0, 1);
        let o_mz = resolve_zone_port(BoardSide::Opponent, DuelZone::MonsterZone, 0, 1);

        let mut take = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeControl,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        take.sub_detail = SubActionDetail::TakeControl;
        let take_ov = build_board_overlays(&[take.clone()]);
        assert_eq!(take_ov.arcs.len(), 1);
        assert_eq!((take_ov.arcs[0].src_x, take_ov.arcs[0].src_y), o_mz);
        assert_eq!((take_ov.arcs[0].dst_x, take_ov.arcs[0].dst_y), p_mz);
        assert_eq!(take_ov.arcs[0].badge_text, "Effect: Take Control");

        let mut give = take.clone();
        give.sub_detail = SubActionDetail::GiveControl;
        let give_ov = build_board_overlays(&[give]);
        assert_eq!(give_ov.arcs.len(), 1);
        assert_eq!((give_ov.arcs[0].src_x, give_ov.arcs[0].src_y), p_mz);
        assert_eq!((give_ov.arcs[0].dst_x, give_ov.arcs[0].dst_y), o_mz);
        assert_eq!(give_ov.arcs[0].badge_text, "Effect: Give Control");

        let mut swap = take;
        swap.sub_detail = SubActionDetail::SwitchControl;
        let swap_ov = build_board_overlays(&[swap]);
        assert_eq!(
            swap_ov.arcs.len(),
            2,
            "SwitchControl must emit bidirectional transfer arcs"
        );
        assert_eq!(swap_ov.arcs[0].badge_text, "Effect: Switch Control");
        assert!(
            swap_ov.arcs[0].src_y < PLAYMAT_CENTER_Y && swap_ov.arcs[0].dst_y > PLAYMAT_CENTER_Y
        );
        assert!(
            swap_ov.arcs[1].src_y > PLAYMAT_CENTER_Y && swap_ov.arcs[1].dst_y < PLAYMAT_CENTER_Y
        );
    }

    #[test]
    fn in_slot_counter_info_and_property_vfx_invariants() {
        use ygo_psct_core::types::CardType;

        // 1. CounterAction eliminates bogus MZ+S/T fallback pulses and routes cleanly by card/item class.
        for (detail, expected_kind, expected_badge) in [
            (
                SubActionDetail::PlaceCounter,
                InSlotVisualKind::CounterPlace,
                "+◆",
            ),
            (
                SubActionDetail::RemoveCounter,
                InSlotVisualKind::CounterRemove,
                "-◆",
            ),
            (
                SubActionDetail::DistributeCounters,
                InSlotVisualKind::CounterDistribute,
                "◆⋯◆",
            ),
        ] {
            let mut step = make_step(
                StepTiming::Resolution,
                ActionKind::CounterAction,
                None,
                vec![DuelZone::Field],
                None,
                CountSpec::Exact(1),
            );
            step.sub_detail = detail;
            step.from_controller = TargetController::SelfControl;
            let ov = build_board_overlays(&[step.clone()]);
            assert_eq!(
                ov.pulses.len(),
                1,
                "CounterAction ({detail:?}) must never emit bogus MZ+S/T dual fallback pulses"
            );
            assert_eq!(ov.pulses[0].kind, expected_kind);
            assert_eq!(ov.pulses[0].zone, DuelZone::MonsterZone);
            assert_eq!(
                in_place_role_badge(&step, false).as_deref(),
                Some(expected_badge)
            );
        }

        // Self-targeted Field Spell counter routes to Field Zone; self-targeted Continuous Spell -> S/T.
        let mut self_ctr = make_step(
            StepTiming::Resolution,
            ActionKind::CounterAction,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        self_ctr.sub_detail = SubActionDetail::PlaceCounter;
        self_ctr.targets_self = true;
        self_ctr.from_controller = TargetController::SelfControl;

        let field_ctr_ov = build_board_overlays_for_card(
            &[],
            &[self_ctr.clone()],
            0,
            0,
            Some(CardType::SPELL | CardType::FIELD),
            &[],
        );
        assert_eq!(field_ctr_ov.pulses.len(), 1);
        assert_eq!(field_ctr_ov.pulses[0].zone, DuelZone::Field);

        let st_ctr_ov = build_board_overlays_for_card(
            &[],
            &[self_ctr],
            0,
            0,
            Some(CardType::SPELL | CardType::CONTINUOUS),
            &[],
        );
        assert_eq!(st_ctr_ov.pulses.len(), 1);
        assert_eq!(st_ctr_ov.pulses[0].zone, DuelZone::SpellTrapZone);

        // 2. Information mechanics: LookAtDeckOrHand, RevealHandOrDeck, Excavate + 180° symmetry.
        let mut look_opp = make_step(
            StepTiming::Resolution,
            ActionKind::RevealOrLook,
            None,
            vec![DuelZone::Hand],
            None,
            CountSpec::All,
        );
        look_opp.sub_detail = SubActionDetail::LookAtDeckOrHand;
        look_opp.from_controller = TargetController::OpponentControl;
        let mut look_self = look_opp.clone();
        look_self.from_controller = TargetController::SelfControl;
        let look_opp_ov = build_board_overlays(&[look_opp]);
        let look_self_ov = build_board_overlays(&[look_self]);
        assert_eq!(look_opp_ov.pulses[0].kind, InSlotVisualKind::InfoLookScan);
        assert_eq!(look_self_ov.pulses[0].kind, InSlotVisualKind::InfoLookScan);
        assert_eq!(
            look_opp_ov.pulses[0].cx + look_self_ov.pulses[0].cx,
            PLAYMAT_WIDTH
        );
        assert_eq!(
            look_opp_ov.pulses[0].cy + look_self_ov.pulses[0].cy,
            PLAYMAT_HEIGHT
        );

        let mut reveal = make_step(
            StepTiming::Cost,
            ActionKind::RevealOrLook,
            None,
            vec![DuelZone::Hand],
            None,
            CountSpec::Exact(1),
        );
        reveal.sub_detail = SubActionDetail::RevealHandOrDeck;
        reveal.from_controller = TargetController::SelfControl;
        let reveal_ov = build_board_overlays(&[reveal]);
        assert_eq!(reveal_ov.pulses[0].kind, InSlotVisualKind::InfoRevealFan);

        let mut excavate = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Excavate),
            vec![DuelZone::Deck],
            None,
            CountSpec::Exact(3),
        );
        excavate.from_controller = TargetController::SelfControl;
        let excavate_ov = build_board_overlays(&[excavate]);
        assert_eq!(
            excavate_ov.pulses[0].kind,
            InSlotVisualKind::InfoExcavateFan
        );
        assert_eq!(excavate_ov.pulses[0].zone, DuelZone::Deck);

        // 3. CopyOrChangeProperty: CopyEffect (+ aux_origin from GY), Attr/Race, Name, Tuner, Mat, Trap-Monster.
        let mut target_gy = make_step(
            StepTiming::Target,
            ActionKind::Target,
            None,
            vec![DuelZone::GY],
            None,
            CountSpec::Exact(1),
        );
        target_gy.from_controller = TargetController::SelfControl;
        let mut copy_eff = make_step(
            StepTiming::Resolution,
            ActionKind::CopyOrChangeProperty,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        copy_eff.sub_detail = SubActionDetail::CopyEffect;
        copy_eff.from_controller = TargetController::SelfControl;
        let copy_ov = build_board_overlays_with_context(&[target_gy], &[copy_eff]);
        assert_eq!(copy_ov.pulses[0].kind, InSlotVisualKind::CopyEffect);
        assert_eq!(
            copy_ov.pulses[0].aux_origin,
            Some(resolve_zone_port(BoardSide::Player, DuelZone::GY, 0, 1)),
            "CopyEffect preceded by GY Target must emit mirror-transfer aux_origin from GY"
        );

        for (detail, card_type, item_class, expected_kind) in [
            (
                SubActionDetail::ChangeAttributeOrRace,
                CardType::MONSTER | CardType::EFFECT,
                AffectedItemClass::Monster,
                InSlotVisualKind::PropChangeAttrOrRace,
            ),
            (
                SubActionDetail::BecomeName,
                CardType::MONSTER | CardType::EFFECT,
                AffectedItemClass::Monster,
                InSlotVisualKind::PropBecomeName,
            ),
            (
                SubActionDetail::TreatAsTuner,
                CardType::MONSTER | CardType::EFFECT,
                AffectedItemClass::Monster,
                InSlotVisualKind::PropTreatAsTuner,
            ),
            (
                SubActionDetail::MaterialExtension,
                CardType::MONSTER | CardType::EFFECT,
                AffectedItemClass::Monster,
                InSlotVisualKind::PropMaterialExtension,
            ),
            (
                SubActionDetail::ChangeAttributeOrRace,
                CardType::TRAP | CardType::CONTINUOUS,
                AffectedItemClass::SpellTrap,
                InSlotVisualKind::PropTrapMonsterShimmer,
            ),
        ] {
            let mut prop = make_step(
                StepTiming::Resolution,
                ActionKind::CopyOrChangeProperty,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            prop.sub_detail = detail;
            prop.item_class = item_class;
            let ov = build_board_overlays_for_card(&[], &[prop], 0, 0, Some(card_type), &[]);
            assert_eq!(ov.pulses[0].kind, expected_kind);
        }
    }

    #[test]
    fn in_slot_target_negate_symmetry_and_collision_invariants() {
        use ygo_psct_core::types::{ConjunctionKind, NegateScope};

        // 1. TargetCrosshair vs non-targeting selection outline.
        let mut target_opp = make_step(
            StepTiming::Target,
            ActionKind::Target,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        target_opp.from_controller = TargetController::OpponentControl;
        let target_ov = build_board_overlays(&[target_opp.clone()]);
        assert_eq!(target_ov.pulses[0].kind, InSlotVisualKind::TargetCrosshair);
        assert!(!target_ov.pulses[0].is_non_targeting);

        let mut nontarget_halve = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeStat,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        nontarget_halve.sub_detail = SubActionDetail::StatHalve;
        nontarget_halve.from_controller = TargetController::OpponentControl;
        let nontarget_ov = build_board_overlays(&[nontarget_halve.clone()]);
        assert_eq!(nontarget_ov.pulses[0].kind, InSlotVisualKind::StatHalve);
        assert!(
            nontarget_ov.pulses[0].is_non_targeting,
            "Opponent-field resolution without prior Target must flag is_non_targeting = true"
        );
        let targeted_halve_ov =
            build_board_overlays_with_context(&[target_opp.clone()], &[nontarget_halve]);
        assert!(
            !targeted_halve_ov.pulses[0].is_non_targeting,
            "Resolution preceded by Target must NOT flag is_non_targeting"
        );

        // 2. All 6 Negate VFX kinds: Attack, Summon, OnBoard, GySeal, ColumnBeam, ChainLink.
        let mut neg_atk = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        neg_atk.negate_scope = NegateScope::Attack;
        neg_atk.from_controller = TargetController::OpponentControl;
        assert_eq!(
            build_board_overlays(&[neg_atk]).pulses[0].kind,
            InSlotVisualKind::NegateAttack
        );

        let mut neg_sum = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        neg_sum.negate_scope = NegateScope::Summon;
        neg_sum.negates_summon = true;
        neg_sum.from_controller = TargetController::OpponentControl;
        assert_eq!(
            build_board_overlays(&[neg_sum]).pulses[0].kind,
            InSlotVisualKind::NegateSummon
        );

        let mut neg_board = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::All,
        );
        neg_board.from_controller = TargetController::Either;
        let neg_board_ov = build_board_overlays(&[neg_board]);
        assert_eq!(neg_board_ov.pulses.len(), 2);
        assert!(neg_board_ov
            .pulses
            .iter()
            .all(|p| p.kind == InSlotVisualKind::NegateOnBoard));

        let mut neg_gy = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::GY],
            None,
            CountSpec::All,
        );
        neg_gy.from_controller = TargetController::Either;
        let neg_gy_ov = build_board_overlays(&[neg_gy]);
        assert_eq!(neg_gy_ov.pulses.len(), 2);
        assert!(neg_gy_ov
            .pulses
            .iter()
            .all(|p| p.kind == InSlotVisualKind::NegateGySeal));

        // Column negate (Infinite Impermanence pattern: S/T Negate with Then after Monster Target).
        let mut neg_col = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::SpellTrapZone],
            None,
            CountSpec::All,
        );
        neg_col.item_class = AffectedItemClass::SpellTrap;
        neg_col.conjunction = Some(ConjunctionKind::Then);
        neg_col.from_controller = TargetController::Either;
        let neg_col_ov = build_board_overlays_with_context(&[target_opp.clone()], &[neg_col]);
        assert!(neg_col_ov
            .pulses
            .iter()
            .all(|p| p.kind == InSlotVisualKind::NegateColumnBeam));
        assert!(
            neg_col_ov.pulses.iter().any(|p| p.column_beam.is_some()),
            "Column negate must populate column_beam geometry"
        );

        let mut neg_cl = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::Field],
            None,
            CountSpec::Exact(1),
        );
        neg_cl.is_any_zone_activation = true;
        neg_cl.negates_activation = true;
        let neg_cl_ov = build_board_overlays(&[neg_cl]);
        assert_eq!(neg_cl_ov.pulses.len(), 1);
        assert!(neg_cl_ov.pulses[0].is_chain_link);
        assert_eq!(neg_cl_ov.pulses[0].kind, InSlotVisualKind::NegateChainLink);

        // 3. 180° Player/Opponent anchor symmetry across all physical zones.
        for zone in [
            DuelZone::MonsterZone,
            DuelZone::SpellTrapZone,
            DuelZone::GY,
            DuelZone::Deck,
            DuelZone::Hand,
            DuelZone::Field,
        ] {
            let mut p_step = make_step(
                StepTiming::Target,
                ActionKind::Target,
                None,
                vec![zone],
                None,
                CountSpec::Exact(1),
            );
            p_step.from_controller = TargetController::SelfControl;
            let mut o_step = p_step.clone();
            o_step.from_controller = TargetController::OpponentControl;
            let p_ov = build_board_overlays(&[p_step]);
            let o_ov = build_board_overlays(&[o_step]);
            assert_eq!(
                p_ov.pulses[0].cx + o_ov.pulses[0].cx,
                PLAYMAT_WIDTH,
                "180° X symmetry violated for {zone:?}"
            );
            assert_eq!(
                p_ov.pulses[0].cy + o_ov.pulses[0].cy,
                PLAYMAT_HEIGHT,
                "180° Y symmetry violated for {zone:?}"
            );
        }

        // 4. Multi-step in-slot slice floating badges never collide and remain within playmat bounds.
        let mut s1 = target_opp;
        s1.from_controller = TargetController::OpponentControl;
        let mut s2 = make_step(
            StepTiming::Resolution,
            ActionKind::ChangeStat,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        s2.sub_detail = SubActionDetail::StatHalve;
        s2.from_controller = TargetController::OpponentControl;
        let mut s3 = make_step(
            StepTiming::Resolution,
            ActionKind::Negate,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        s3.from_controller = TargetController::OpponentControl;
        let multi_ov = build_board_overlays(&[s1, s2, s3]);
        let badge_rects: Vec<BadgeRect> = multi_ov
            .pulses
            .iter()
            .filter(|p| !p.badge_text.is_empty())
            .map(|p| BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18))
            .collect();
        assert_eq!(badge_rects.len(), 3);
        for (i, a) in badge_rects.iter().enumerate() {
            assert!(a.x >= 0 && a.x + a.w <= PLAYMAT_WIDTH);
            assert!(a.y >= 0 && a.y + a.h <= PLAYMAT_HEIGHT);
            for b in badge_rects.iter().skip(i + 1) {
                assert!(
                    !a.intersects(b, 4),
                    "Multi-step in-slot badges collided: {a:?} vs {b:?}"
                );
            }
        }
    }

    #[test]
    fn ticket2_compiled_modern_psct_representative_cards_invariants() {
        use ygo_psct_core::types::CardType;

        let compile_all_pulses_and_arcs = |name: &str, text: &str, ct: CardType| {
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let pend_count = count_pendulum_visual_steps(&doc);
            let effect_starts = collect_effect_step_starts(&doc);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let mut all_pulses = Vec::new();
            let mut all_arcs = Vec::new();
            for (f_idx, frame) in build_conjunction_playback_frames(&steps).iter().enumerate() {
                let start = frame.indices.first().copied().unwrap_or(0);
                let count = frame.indices.len();
                let ov = build_board_overlays_for_card(
                    &steps[..start],
                    &steps[start..start + count],
                    start,
                    pend_count,
                    Some(ct),
                    &effect_starts,
                );
                // Verify zero floating badge collisions on every playback frame.
                let mut rects = Vec::new();
                for p in &ov.pulses {
                    if !p.badge_text.is_empty() {
                        rects.push((
                            p.badge_text.clone(),
                            BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18),
                        ));
                    }
                }
                for a in &ov.arcs {
                    if a.show_badge && !a.badge_text.is_empty() {
                        rects.push((
                            a.badge_text.clone(),
                            BadgeRect::from_center(a.badge_x, a.badge_y, a.badge_w, 18),
                        ));
                    }
                }
                for (i, (la, ra)) in rects.iter().enumerate() {
                    for (lb, rb) in rects.iter().skip(i + 1) {
                        assert!(
                            !ra.intersects(rb, 4),
                            "{name} frame {f_idx}: badge '{la}' collided with '{lb}'"
                        );
                    }
                }
                all_pulses.extend(ov.pulses);
                all_arcs.extend(ov.arcs);
            }
            (all_pulses, all_arcs)
        };

        // 1. Book of Moon (#14087893): TargetCrosshair + PosFlipFaceDown on MonsterZone.
        let (bom_p, _) = compile_all_pulses_and_arcs(
            "Book of Moon",
            "Target 1 face-up monster on the field; change that target to face-down Defense Position.",
            CardType::SPELL | CardType::QUICKPLAY,
        );
        assert!(bom_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::TargetCrosshair));
        assert!(bom_p.iter().any(
            |p| p.kind == InSlotVisualKind::PosFlipFaceDown && p.zone == DuelZone::MonsterZone
        ));

        // 2. Accesscode Talker (#86066372): permanent StatGain.
        let (acc_p, _) = compile_all_pulses_and_arcs(
            "Accesscode Talker",
            "2+ Effect Monsters\nYour opponent cannot activate cards or effects in response to this card's effect activations. If this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000. You can banish 1 Link Monster from your field or GY; destroy 1 card your opponent controls, also for the rest of this turn, you cannot banish monsters with that same Attribute to activate this effect of \"Accesscode Talker\".",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
        );
        assert!(acc_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::StatGain && !p.is_temporary));

        // 3. Apollousa, Bow of the Goddess (#4280258): StatLose + NegateChainLink.
        let (apo_p, _) = compile_all_pulses_and_arcs(
            "Apollousa",
            "2+ monsters with different names, except Tokens\nYou can only control 1 \"Apollousa, Bow of the Goddess\". The original ATK of this card becomes 800 x the number of Link Materials used for its Link Summon. Once per Chain, when your opponent activates a monster effect (Quick Effect): You can make this card lose exactly 800 ATK, and if you do, negate the activation.",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
        );
        assert!(apo_p.iter().any(|p| p.kind == InSlotVisualKind::StatLose));
        assert!(apo_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateChainLink && p.is_chain_link));

        // 4. Forbidden Droplet (#24299458): non-targeting StatHalve + NegateOnBoard (temporary).
        let (drop_p, _) = compile_all_pulses_and_arcs(
            "Forbidden Droplet",
            "Send any number of other cards from your hand and/or field to the GY; choose that many Effect Monsters your opponent controls, and until the end of this turn, their ATK is halved, also their effects are negated. In response to this card's activation, your opponent cannot activate cards, or the effects of cards, with the same original type (Monster/Spell/Trap) as the cards sent to the GY to activate this card. You can only activate 1 \"Forbidden Droplet\" per turn.",
            CardType::SPELL | CardType::QUICKPLAY,
        );
        assert!(
            drop_p
                .iter()
                .any(|p| p.kind == InSlotVisualKind::StatHalve && p.is_non_targeting),
            "Forbidden Droplet pulses: {drop_p:#?}"
        );
        assert!(
            drop_p
                .iter()
                .any(|p| p.kind == InSlotVisualKind::NegateOnBoard && p.is_non_targeting),
            "Forbidden Droplet pulses: {drop_p:#?}"
        );

        // 5. Infinite Impermanence (#10045474): TargetCrosshair + NegateOnBoard + NegateColumnBeam.
        let (imp_p, _) = compile_all_pulses_and_arcs(
            "Infinite Impermanence",
            "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
            CardType::TRAP,
        );
        assert!(imp_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::TargetCrosshair));
        assert!(imp_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateOnBoard));
        assert!(imp_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateColumnBeam && p.column_beam.is_some()));

        // 6. Skill Drain (#82732705) & Necrovalley (#47355498): NegateOnBoard vs NegateGySeal.
        let (sd_p, _) = compile_all_pulses_and_arcs(
            "Skill Drain",
            "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field (but their effects can still be activated).",
            CardType::TRAP | CardType::CONTINUOUS,
        );
        assert!(sd_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateOnBoard && p.zone == DuelZone::MonsterZone));

        let (nv_p, _) = compile_all_pulses_and_arcs(
            "Necrovalley",
            "All \"Gravekeeper's\" monsters gain 500 ATK/DEF. Cards in the GY cannot be banished. Negate any card effect that would move a card in the GY to a different place. Negate any card effect that changes Types or Attributes in the GY.",
            CardType::SPELL | CardType::FIELD,
        );
        assert!(nv_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateGySeal && p.zone == DuelZone::GY));

        // 7. Spell Power Mastery (#38943357): CounterPlace without bogus MZ+S/T fallback.
        let (spm_p, _) = compile_all_pulses_and_arcs(
            "Spell Power Mastery",
            "Add 1 \"Endymion\" card from your Deck to your hand, then you can count the number of \"Spell Power Mastery\" and \"Spell Power Grasp\" you control and/or have in your GY, and place that many Spell Counters among card(s) you control that you can place a Spell Counter on. You can only activate 1 \"Spell Power Mastery\" per turn.",
            CardType::SPELL,
        );
        let spm_ctrs: Vec<_> = spm_p
            .iter()
            .filter(|p| p.kind == InSlotVisualKind::CounterPlace)
            .collect();
        assert_eq!(
            spm_ctrs.len(),
            1,
            "Spell Power Mastery must emit a single CounterPlace slot without MZ+S/T dual fallback"
        );

        // 8. Triple Tactics Talent (#25311006): InfoLookScan + TakeControl arc.
        let (ttt_p, ttt_a) = compile_all_pulses_and_arcs(
            "Triple Tactics Talent",
            "If your opponent has activated a monster effect during your Main Phase this turn: Activate 1 of these effects;\n● Draw 2 cards.\n● Take control of 1 monster your opponent controls until the End Phase.\n● Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.\nYou can only activate 1 \"Triple Tactics Talent\" per turn.",
            CardType::SPELL,
        );
        assert!(ttt_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::InfoLookScan && p.side == BoardSide::Opponent));
        assert!(
            ttt_a.iter().any(|a| a.badge_text == "Effect: Take Control"),
            "Triple Tactics Talent arcs: {ttt_a:#?}"
        );

        // 9. Magic Cylinder (#62279055): NegateAttack strictly on MonsterZone (no bogus S/T pulse).
        let (mc_p, _) = compile_all_pulses_and_arcs(
            "Magic Cylinder",
            "When an opponent's monster declares an attack: Target the attacking monster; negate the attack, and if you do, inflict damage to your opponent equal to its ATK.",
            CardType::TRAP,
        );
        let mc_neg_atk: Vec<_> = mc_p
            .iter()
            .filter(|p| p.kind == InSlotVisualKind::NegateAttack)
            .collect();
        assert_eq!(
            mc_neg_atk.len(),
            1,
            "Magic Cylinder NegateAttack must route strictly to MonsterZone without S/T pulse"
        );
        assert_eq!(mc_neg_atk[0].zone, DuelZone::MonsterZone);

        // 10. Invoked Cocytus (#85908279): BattleDefAttack on MonsterZone.
        let (coc_p, _) = compile_all_pulses_and_arcs(
            "Invoked Cocytus",
            "\"Aleister the Invoker\" + 1 WATER monster\nCannot be destroyed by your opponent's card effects. Your opponent cannot target this card with card effects. This card can attack while in face-up Defense Position. If it does, apply its ATK for damage calculation.",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
        );
        assert!(coc_p
            .iter()
            .any(|p| matches!(p.kind, InSlotVisualKind::BattleDefAttack { .. })));

        // 11. Performapal Trumpanda (#32787239): Pendulum Scale modulation routes to S/T slots 1 & 5
        // (never MonsterZone), while Monster Effect routes NegateAttack cleanly.
        let (tr_p, _) = compile_all_pulses_and_arcs(
            "Performapal Trumpanda",
            "[ Pendulum Effect ]\nOnce per turn: You can increase this card's Pendulum Scale by 1 (max. 12).\n----------------------------------------\n[ Monster Effect ]\nWhen your Pendulum Monster is targeted for an attack: You can negate the attack. You can only use this effect of \"Performapal Trumpanda\" once per turn.",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
        );
        assert!(tr_p.iter().any(|p| {
            p.kind == InSlotVisualKind::PendulumScaleIncrease
                && p.zone == DuelZone::SpellTrapZone
                && p.scale_pair_cx == Some(pendulum_scale_slot_centers(BoardSide::Player))
        }));
        assert!(tr_p
            .iter()
            .any(|p| p.kind == InSlotVisualKind::NegateAttack));

        // 12. Creature Swap (#31036355): bidirectional SwitchControl arcs.
        let (_, swap_a) = compile_all_pulses_and_arcs(
            "Creature Swap",
            "Each player chooses 1 monster they control and switches control of those monsters with each other. Those monsters cannot change their battle positions for the rest of this turn.",
            CardType::SPELL,
        );
        assert!(
            swap_a.len() >= 2
                && swap_a
                    .iter()
                    .any(|a| a.badge_text == "Effect: Switch Control"),
            "Creature Swap arcs: {swap_a:#?}"
        );
    }

    #[test]
    fn ticket2_regression_simultaneous_fanout_counter_scoping_column_and_scale_badges() {
        use ygo_psct_core::types::CardType;

        // 1. Defect 1: Forbidden Droplet simultaneous StatHalve + NegateOnBoard pulses on Opponent
        //    MonsterZone must fan onto distinct (cx, cy) centers so neither occludes the other.
        {
            let text = "Send any number of other cards from your hand and/or field to the GY; choose that many Effect Monsters your opponent controls, and until the end of this turn, their ATK is halved, also their effects are negated. In response to this card's activation, your opponent cannot activate cards, or the effects of cards, with the same original type (Monster/Spell/Trap) as the cards sent to the GY to activate this card. You can only activate 1 \"Forbidden Droplet\" per turn.";
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);
            let frames = build_conjunction_playback_frames(&steps);
            let mut checked_simultaneous = false;
            for frame in &frames {
                let start = frame.indices.first().copied().unwrap_or(0);
                let count = frame.indices.len();
                let ov = build_board_overlays_for_card(
                    &steps[..start],
                    &steps[start..start + count],
                    start,
                    0,
                    Some(ct),
                    &starts,
                );
                let halve = ov
                    .pulses
                    .iter()
                    .find(|p| p.kind == InSlotVisualKind::StatHalve);
                let negate = ov
                    .pulses
                    .iter()
                    .find(|p| p.kind == InSlotVisualKind::NegateOnBoard);
                if let (Some(h), Some(n)) = (halve, negate) {
                    checked_simultaneous = true;
                    assert_eq!(h.side, BoardSide::Opponent);
                    assert_eq!(h.zone, DuelZone::MonsterZone);
                    assert_eq!(n.side, BoardSide::Opponent);
                    assert_eq!(n.zone, DuelZone::MonsterZone);
                    assert_ne!(
                        (h.cx, h.cy),
                        (n.cx, n.cy),
                        "Forbidden Droplet StatHalve and NegateOnBoard must not stack at identical coordinates"
                    );
                }
            }
            assert!(
                checked_simultaneous,
                "Expected a simultaneous Forbidden Droplet frame containing both StatHalve and NegateOnBoard"
            );
        }

        // 2. Defect 2: CounterDistribute floating badge never intersects either scatter landing
        //    circle rect or arc apex band, and outer edge slots (177 / 543) never self-loop.
        {
            for &slot_cx in &PLAYER_5SLOT_X {
                let (dst_a, dst_b) = counter_distribute_target_xs(slot_cx, DuelZone::MonsterZone);
                assert_ne!(
                    dst_a, slot_cx,
                    "Left scatter arc must not self-loop at x={slot_cx}"
                );
                assert_ne!(
                    dst_b, slot_cx,
                    "Right scatter arc must not self-loop at x={slot_cx}"
                );
                assert_ne!(
                    dst_a, dst_b,
                    "Scatter targets must be distinct at x={slot_cx}"
                );
                assert!(
                    (PLAYER_5SLOT_X[0]..=PLAYER_5SLOT_X[4]).contains(&dst_a)
                        && (PLAYER_5SLOT_X[0]..=PLAYER_5SLOT_X[4]).contains(&dst_b),
                    "Scatter targets ({dst_a}, {dst_b}) must lie within 5-slot bounds"
                );
            }

            let text = "Each time an A-Counter(s) is removed from a card on the field, place 1 A-Counter on this card. If this card is destroyed: Distribute A-Counters among face-up monsters on the field, equal to the number of A-Counters this card had on the field.";
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);
            let mut checked_distribute = false;
            for frame in build_conjunction_playback_frames(&steps) {
                let start = frame.indices.first().copied().unwrap_or(0);
                let count = frame.indices.len();
                let ov = build_board_overlays_for_card(
                    &steps[..start],
                    &steps[start..start + count],
                    start,
                    0,
                    Some(ct),
                    &starts,
                );
                for p in &ov.pulses {
                    if p.kind == InSlotVisualKind::CounterDistribute && !p.badge_text.is_empty() {
                        checked_distribute = true;
                        let badge_rect =
                            BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18);
                        let (dst_a, dst_b) = counter_distribute_target_xs(p.cx, p.zone);
                        for dst_x in [dst_a, dst_b] {
                            let landing_rect = BadgeRect::from_center(dst_x, p.cy, 24, 24);
                            assert!(
                                !badge_rect.intersects(&landing_rect, 2),
                                "CounterDistribute badge {badge_rect:?} collided with scatter landing ring {landing_rect:?}"
                            );
                        }
                    }
                }
            }
            assert!(
                checked_distribute,
                "Expected CounterDistribute pulse on \"A\" Cell Incubator"
            );
        }

        // 3. Defect 3: Effect-scoped backward context lookups prevent cross-effect leaks across
        //    all 4 helpers (non-targeting, column negate, copy-source origin, pendulum scale).
        {
            let mut eff1_target_mon = make_step(
                StepTiming::Target,
                ActionKind::Target,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            eff1_target_mon.item_class = AffectedItemClass::Monster;
            eff1_target_mon.from_controller = TargetController::OpponentControl;

            // (a) Effect 2 non-targeting Opponent ChangeStat after Effect 1 Target
            let mut eff2_stat = make_step(
                StepTiming::Resolution,
                ActionKind::ChangeStat,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            eff2_stat.sub_detail = SubActionDetail::StatHalve;
            eff2_stat.from_controller = TargetController::OpponentControl;
            let ov_stat = build_board_overlays_for_card(
                &[eff1_target_mon.clone()],
                &[eff2_stat],
                1,
                0,
                None,
                &[0, 1],
            );
            assert!(
                ov_stat.pulses[0].is_non_targeting,
                "Effect 1 Target must NOT suppress non-targeting outline on Effect 2"
            );

            // (b) Effect 2 Spell/Trap Negate after Effect 1 monster Target must NOT become NegateColumnBeam
            let mut eff2_st_neg = make_step(
                StepTiming::Resolution,
                ActionKind::Negate,
                None,
                vec![DuelZone::SpellTrapZone],
                None,
                CountSpec::Exact(1),
            );
            eff2_st_neg.item_class = AffectedItemClass::SpellTrap;
            eff2_st_neg.from_controller = TargetController::OpponentControl;
            eff2_st_neg.conjunction = Some(ConjunctionKind::Then);
            let ov_st_neg = build_board_overlays_for_card(
                &[eff1_target_mon],
                &[eff2_st_neg],
                1,
                0,
                None,
                &[0, 1],
            );
            assert_eq!(
                ov_st_neg.pulses[0].kind,
                InSlotVisualKind::NegateOnBoard,
                "Effect 1 monster Target must NOT trigger NegateColumnBeam on unrelated Effect 2 S/T Negate"
            );
            assert!(
                ov_st_neg.pulses[0].is_non_targeting,
                "Effect 2 non-targeting Opponent S/T Negate must keep is_non_targeting=true"
            );

            // (c) Effect 2 CopyEffect after Effect 1 GY Target must NOT inherit Effect 1's GY origin
            let mut eff1_target_gy = make_step(
                StepTiming::Target,
                ActionKind::Target,
                None,
                vec![DuelZone::GY],
                None,
                CountSpec::Exact(1),
            );
            eff1_target_gy.from_controller = TargetController::SelfControl;
            let mut eff2_copy = make_step(
                StepTiming::Resolution,
                ActionKind::CopyOrChangeProperty,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            eff2_copy.sub_detail = SubActionDetail::CopyEffect;
            eff2_copy.from_controller = TargetController::SelfControl;
            let ov_copy =
                build_board_overlays_for_card(&[eff1_target_gy], &[eff2_copy], 1, 0, None, &[0, 1]);
            assert_eq!(
                ov_copy.pulses[0].aux_origin, None,
                "Effect 1 GY Target must NOT leak a copy-transfer arc into unrelated Effect 2"
            );

            // (d) Effect 2 anaphoric monster ChangeLevelRankScale after Effect 1 S/T Target must NOT become PendulumScale
            let mut eff1_target_st = make_step(
                StepTiming::Target,
                ActionKind::Target,
                None,
                vec![DuelZone::SpellTrapZone],
                None,
                CountSpec::Exact(1),
            );
            eff1_target_st.item_class = AffectedItemClass::SpellTrap;
            let mut eff2_lvl = make_step(
                StepTiming::Resolution,
                ActionKind::ChangeLevelRankScale,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            eff2_lvl.sub_detail = SubActionDetail::IncreaseLevel;
            eff2_lvl.is_anaphoric = true;
            let ov_lvl =
                build_board_overlays_for_card(&[eff1_target_st], &[eff2_lvl], 1, 0, None, &[0, 1]);
            assert_eq!(
                ov_lvl.pulses[0].kind,
                InSlotVisualKind::LevelIncrease,
                "Effect 1 S/T Target must NOT leak Pendulum Scale routing into unrelated Effect 2"
            );

            // (e) Compiled multi-effect card: Destiny HERO - Dark Angel (#26964762)
            let dark_angel_text = "If you have 3 or more \"Destiny HERO\" monsters in your GY: You can discard this card, then target 1 \"Destiny HERO\" monster in your GY; Special Summon it to your opponent's field in Defense Position. When a Spell Card or effect you activate resolves, negate that effect, and if you do, or if it did not have an effect, destroy that card. During your Standby Phase, if this card is in your GY: You can banish this card and 1 \"Destiny HERO\" monster from your GY; each player chooses 1 Normal Spell from their Deck and places it on top of their Deck.";
            let ct = CardType::MONSTER | CardType::EFFECT;
            let doc = ygo_psct_core::compile_card_text(dark_angel_text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);
            assert!(
                starts.len() >= 2,
                "Destiny HERO - Dark Angel must have distinct effect boundaries: {starts:?}"
            );
            let neg_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::Negate)
                .expect("Dark Angel Effect 2 Negate step");
            assert!(
                effect_start_for(&starts, neg_idx) > 0,
                "Dark Angel Effect 2 Negate must start after Effect 1"
            );
            let ov_da = build_board_overlays_for_card(
                &steps[..neg_idx],
                &steps[neg_idx..neg_idx + 1],
                neg_idx,
                0,
                Some(ct),
                &starts,
            );
            assert!(
                ov_da
                    .pulses
                    .iter()
                    .all(|p| p.kind != InSlotVisualKind::NegateColumnBeam),
                "Dark Angel Effect 2 must never leak Effect 1 monster target into NegateColumnBeam"
            );
            if ov_da
                .pulses
                .iter()
                .any(|p| p.side == BoardSide::Opponent && !p.is_chain_link)
            {
                assert!(
                    ov_da
                        .pulses
                        .iter()
                        .filter(|p| p.side == BoardSide::Opponent && !p.is_chain_link)
                        .all(|p| p.is_non_targeting),
                    "Dark Angel Effect 2 Opponent Negate must keep is_non_targeting=true: {:?}",
                    ov_da.pulses
                );
            }
        }

        // 4. Defect 4: Infinite Impermanence Step 3 (NegateColumnBeam) highlights Spell/Trap zones
        //    (not Opponent MonsterZone), anchors leader_y on SpellTrapZone, and clears both seals.
        {
            let imp_text = "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.";
            let ct = CardType::TRAP;
            let doc = ygo_psct_core::compile_card_text(imp_text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);
            let col_idx = steps
                .iter()
                .rposition(|s| s.action == ActionKind::Negate)
                .expect("Infinite Impermanence column negate step");
            let chain_flags =
                resolve_chain_link_step_flags(&steps[..col_idx], &steps[col_idx..col_idx + 1]);
            let ctx = OverlayBuildContext {
                range_start: col_idx,
                pendulum_step_count: 0,
                card_type: Some(ct),
                effect_step_starts: &starts,
                has_xyz_material: false,
                aura_state: None,
            };
            let zone_states = compute_active_zone_states_with_full_context(
                &steps[..col_idx],
                &steps[col_idx..col_idx + 1],
                &chain_flags,
                ctx,
            );
            assert!(
                zone_states.contains_key(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::SpellTrapZone
                )),
                "Infinite Impermanence column negate must highlight Opponent SpellTrapZone"
            );
            assert!(
                zone_states.contains_key(&BoardZoneKey::new(
                    BoardSide::Player,
                    DuelZone::SpellTrapZone
                )),
                "Infinite Impermanence column negate must highlight Player SpellTrapZone"
            );
            assert!(
                !zone_states.contains_key(&BoardZoneKey::new(
                    BoardSide::Opponent,
                    DuelZone::MonsterZone
                )),
                "Infinite Impermanence column negate must NOT highlight empty Opponent MonsterZone"
            );

            let ov = build_board_overlays_with_context_and_flags(
                &steps[..col_idx],
                &steps[col_idx..col_idx + 1],
                &chain_flags,
                ctx,
            );
            assert_eq!(ov.pulses.len(), 2);
            let opp_st_cy = board_zone_spec(BoardSide::Opponent, DuelZone::SpellTrapZone).slot_cy;
            let player_st_cy = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone).slot_cy;
            assert!(ov
                .pulses
                .iter()
                .all(|p| p.kind == InSlotVisualKind::NegateColumnBeam
                    && p.zone == DuelZone::SpellTrapZone));
            let badge_pulse = ov
                .pulses
                .iter()
                .find(|p| !p.badge_text.is_empty())
                .expect("Column negate floating badge pulse");
            assert!(
                badge_pulse.leader_y == opp_st_cy || badge_pulse.leader_y == player_st_cy,
                "Column negate badge leader must point to Spell/Trap column (got leader_y={})",
                badge_pulse.leader_y
            );
            let badge_rect = BadgeRect::from_center(
                badge_pulse.badge_x,
                badge_pulse.badge_y,
                badge_pulse.badge_w,
                18,
            );
            for sy in [opp_st_cy, player_st_cy] {
                let seal_rect = BadgeRect::from_center(badge_pulse.cx, sy, 34, 34);
                assert!(
                    !badge_rect.intersects(&seal_rect, 2),
                    "Column negate badge {badge_rect:?} collided with S/T column seal {seal_rect:?}"
                );
            }
        }

        // 5. Defect 5: Pendulum Scale modulation floating badges read "Increase/Decrease/Modulate Pendulum Scale"
        //    instead of generic "Lv/Rk/Scale".
        {
            let compile_pulses = |text: &str, ct: CardType| -> Vec<PulseIndicator> {
                let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
                let pend_count = count_pendulum_visual_steps(&doc);
                let starts = collect_effect_step_starts(&doc);
                let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
                let mut out = Vec::new();
                for frame in build_conjunction_playback_frames(&steps) {
                    let start = frame.indices.first().copied().unwrap_or(0);
                    let count = frame.indices.len();
                    let ov = build_board_overlays_for_card(
                        &steps[..start],
                        &steps[start..start + count],
                        start,
                        pend_count,
                        Some(ct),
                        &starts,
                    );
                    out.extend(ov.pulses);
                }
                out
            };

            let kepler_text = "[ Pendulum Effect ]\nYou cannot Pendulum Summon monsters, except \"D/D\" monsters. This effect cannot be negated. Once per turn, during your Standby Phase: Reduce this card's Pendulum Scale by 2 (min. 1), then destroy all monsters you control with a Level greater than or equal to this card's Pendulum Scale, except \"D/D\" monsters.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Normal or Special Summoned: You can activate 1 of these effects. You can only use this effect of \"D/D Savant Kepler\" once per turn.\n● Target 1 other \"D/D\" card you control; return it to the hand.\n● Add 1 \"Dark Contract\" card from your Deck to your hand.";
            let kepler_ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let kepler_p = compile_pulses(kepler_text, kepler_ct);
            assert!(
                kepler_p.iter().any(|p| {
                    p.kind == InSlotVisualKind::PendulumScaleDecrease
                        && p.badge_text == "Effect: Decrease Pendulum Scale"
                }),
                "D/D Savant Kepler floating badge must read 'Effect: Decrease Pendulum Scale': {:?}",
                kepler_p
                    .iter()
                    .map(|p| (&p.kind, &p.badge_text))
                    .collect::<Vec<_>>()
            );

            let shift_text = "Target 1 card in either player's Pendulum Zone and declare a Pendulum Scale from 1 to 10; this turn, that card becomes that Pendulum Scale.";
            let shift_ct = CardType::SPELL | CardType::QUICKPLAY;
            let shift_p = compile_pulses(shift_text, shift_ct);
            assert!(
                shift_p.iter().any(|p| {
                    p.kind == InSlotVisualKind::PendulumScaleModulate
                        && p.badge_text == "Effect: Modulate Pendulum Scale"
                }),
                "Pendulum Shift floating badge must read 'Effect: Modulate Pendulum Scale': {:?}",
                shift_p
                    .iter()
                    .map(|p| (&p.kind, &p.badge_text))
                    .collect::<Vec<_>>()
            );

            let trumpanda_text = "[ Pendulum Effect ]\nOnce per turn: You can increase this card's Pendulum Scale by 1 (max. 12).\n----------------------------------------\n[ Monster Effect ]\nWhen your Pendulum Monster is targeted for an attack: You can negate the attack. You can only use this effect of \"Performapal Trumpanda\" once per turn.";
            let trumpanda_ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let tr_p = compile_pulses(trumpanda_text, trumpanda_ct);
            assert!(
                tr_p.iter().any(|p| {
                    p.kind == InSlotVisualKind::PendulumScaleIncrease
                        && p.badge_text == "Effect: Increase Pendulum Scale"
                }),
                "Performapal Trumpanda floating badge must read 'Effect: Increase Pendulum Scale': {:?}",
                tr_p.iter()
                    .map(|p| (&p.kind, &p.badge_text))
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn waw2_critic_pass2_defect_regressions() {
        // 1. Defect 1: Infinite Impermanence (#10045474) step-list heading & zone tag match
        //    the routed NegateColumnBeam Spell/Trap column on Step 3 (and do not alter Steps 1-2).
        {
            let imp_text = "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.";
            let ct = CardType::TRAP;
            let doc = ygo_psct_core::compile_card_text(imp_text, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);
            let cl_flags = resolve_chain_link_step_flags(&[], &steps);
            let col_idx = steps
                .iter()
                .rposition(|s| s.action == ActionKind::Negate)
                .expect("Infinite Impermanence column negate step");

            let eff_start = effect_start_for(&starts, col_idx);
            let (heading, zone_tag) = format_step_list_heading_and_zone(
                col_idx,
                &steps[col_idx],
                cl_flags[col_idx],
                false,
                Some(ct),
                &steps[eff_start..col_idx],
            );
            assert_eq!(
                heading,
                format!("Step {}: Negate on Spell/Trap Column", col_idx + 1),
                "Step-list heading must reflect Spell/Trap Column negation on Infinite Impermanence"
            );
            assert_eq!(
                zone_tag, "Spell/Trap Column (Both)",
                "Step-list zone tag must reflect Spell/Trap Column (Both) on Infinite Impermanence"
            );

            // Earlier monster target/negate steps must keep Monster Zone tags (no false override).
            for idx in 0..col_idx {
                let s_start = effect_start_for(&starts, idx);
                let (h, z) = format_step_list_heading_and_zone(
                    idx,
                    &steps[idx],
                    cl_flags[idx],
                    false,
                    Some(ct),
                    &steps[s_start..idx],
                );
                assert!(
                    !h.contains("Spell/Trap Column") && z != "Spell/Trap Column (Both)",
                    "Step {} must NOT be misclassified as column negate: heading={h:?} zone={z:?}",
                    idx + 1
                );
            }
        }

        // 2. Defect 2: Simultaneous Excavate frames on Adamancipator Researcher (#85914562) and
        //    Pot of Prosperity (#84211599) must NOT stack a same-zone Move GenericPulse on Deck
        //    at (650, 551) on top of InfoExcavateFan, nor displace a redundant Send badge over GY.
        {
            let researcher_text = "If you control a Rock monster, except \"Adamancipator Researcher\": You can Special Summon this card from your hand. During your Main Phase: You can excavate the top 5 cards of your Deck, and if you do, you can Special Summon 1 excavated Level 4 or lower non-Tuner Rock monster, also place the rest on the bottom of your Deck in any order. You can only use each effect of \"Adamancipator Researcher\" once per turn.";
            let prosperity_text = "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.";

            let deck_center = resolve_zone_port(BoardSide::Player, DuelZone::Deck, 0, 1);
            let gy_spec = board_zone_spec(BoardSide::Player, DuelZone::GY);
            let gy_rect = BadgeRect::new(gy_spec.x, gy_spec.y, gy_spec.w, gy_spec.h);

            for (name, text, ct) in [
                (
                    "Adamancipator Researcher",
                    researcher_text,
                    CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
                ),
                ("Pot of Prosperity", prosperity_text, CardType::SPELL),
            ] {
                let doc = ygo_psct_core::compile_card_text(text, Some(ct), None);
                let starts = collect_effect_step_starts(&doc);
                let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
                let frames = build_conjunction_playback_frames(&steps);
                let mut found_excavate_frame = false;

                for frame in frames {
                    let start = frame.indices[0];
                    let count = frame.indices.len();
                    let active = &steps[start..start + count];
                    if !active
                        .iter()
                        .any(|s| s.move_reason == Some(MoveReason::Excavate))
                    {
                        continue;
                    }
                    found_excavate_frame = true;
                    let ov = build_board_overlays_for_card(
                        &steps[..start],
                        active,
                        start,
                        0,
                        Some(ct),
                        &starts,
                    );
                    let deck_pulses: Vec<&PulseIndicator> = ov
                        .pulses
                        .iter()
                        .filter(|p| p.side == BoardSide::Player && p.zone == DuelZone::Deck)
                        .collect();
                    assert_eq!(
                        deck_pulses.len(),
                        1,
                        "{name}: expected exactly 1 Deck pulse (InfoExcavateFan) with zero stacked GenericPulse, got: {:?}",
                        deck_pulses
                            .iter()
                            .map(|p| (&p.kind, p.cx, p.cy, &p.badge_text))
                            .collect::<Vec<_>>()
                    );
                    assert_eq!(deck_pulses[0].kind, InSlotVisualKind::InfoExcavateFan);
                    assert_eq!(
                        (deck_pulses[0].cx, deck_pulses[0].cy),
                        deck_center,
                        "{name}: InfoExcavateFan must remain centered at Deck port {deck_center:?}"
                    );
                    for p in &ov.pulses {
                        if !p.badge_text.is_empty() {
                            let brect = BadgeRect::from_center(p.badge_x, p.badge_y, p.badge_w, 18);
                            assert!(
                                !brect.intersects(&gy_rect, 0),
                                "{name}: pulse badge {:?} at {brect:?} must not intrude into inactive GY {gy_rect:?}",
                                p.badge_text
                            );
                        }
                    }
                }
                assert!(found_excavate_frame, "{name}: expected an Excavate frame");
            }
        }

        // 3. Defect 3: NegateColumnBeam aligns both Opponent and Player S/T seals onto the
        //    exact same `col_x` as the vertical column beam even when Opponent SpellTrapZone
        //    has asymmetric `port_totals` due to another simultaneous step.
        {
            let mut prior_mon_target = make_step(
                StepTiming::Target,
                ActionKind::Target,
                None,
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
            );
            prior_mon_target.from_controller = TargetController::OpponentControl;

            let mut sibling_opp_st = make_step(
                StepTiming::Resolution,
                ActionKind::CounterAction,
                None,
                vec![DuelZone::SpellTrapZone],
                None,
                CountSpec::Exact(1),
            );
            sibling_opp_st.sub_detail = SubActionDetail::PlaceCounter;
            sibling_opp_st.from_controller = TargetController::OpponentControl;

            let mut col_negate = make_step(
                StepTiming::Resolution,
                ActionKind::Negate,
                None,
                vec![DuelZone::SpellTrapZone],
                None,
                CountSpec::All,
            );
            col_negate.item_class = AffectedItemClass::SpellTrap;
            col_negate.from_controller = TargetController::Either;
            col_negate.conjunction = Some(ConjunctionKind::Then);

            let ov = build_board_overlays_for_card(
                &[prior_mon_target],
                &[sibling_opp_st, col_negate],
                1,
                0,
                Some(CardType::TRAP),
                &[0],
            );

            assert_eq!(
                ov.port_totals[board_zone_spec_index(BoardSide::Opponent, DuelZone::SpellTrapZone)],
                2,
                "Opponent SpellTrapZone should have port_totals == 2"
            );
            assert_eq!(
                ov.port_totals[board_zone_spec_index(BoardSide::Player, DuelZone::SpellTrapZone)],
                1,
                "Player SpellTrapZone should have port_totals == 1"
            );

            let col_pulses: Vec<&PulseIndicator> = ov
                .pulses
                .iter()
                .filter(|p| p.kind == InSlotVisualKind::NegateColumnBeam)
                .collect();
            assert_eq!(col_pulses.len(), 2, "Expected 2 NegateColumnBeam seals");

            let (beam_x, draw_other) = col_pulses[0]
                .column_beam
                .expect("Primary NegateColumnBeam pulse must carry column_beam geometry");
            assert!(
                !draw_other,
                "Both sides have explicit pulses so draw_other_side_ring must be false"
            );
            assert!(
                col_pulses[1].column_beam.is_none(),
                "Secondary NegateColumnBeam pulse must not draw a second vertical beam"
            );
            assert_eq!(
                col_pulses[0].cx, beam_x,
                "Opponent S/T seal cx must match beam_x"
            );
            assert_eq!(
                col_pulses[1].cx, beam_x,
                "Player S/T seal cx ({}) must stay horizontally aligned with Opponent beam_x ({beam_x})",
                col_pulses[1].cx
            );
            let opp_st_cy = board_zone_spec(BoardSide::Opponent, DuelZone::SpellTrapZone).slot_cy;
            let player_st_cy = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone).slot_cy;
            assert_eq!(col_pulses[0].cy, opp_st_cy);
            assert_eq!(col_pulses[1].cy, player_st_cy);
        }

        // 4. Defect 4: `collect_effect_step_starts` isolates mutually exclusive modal bullets
        //    when leading `sentences` emit only a shared cost (`main_steps > 0`, no Target/Negate),
        //    while preserving shared Target context on cards like Tri-Brigade Roar (#10793085).
        {
            let shared_cost_modal = "Once per turn: You can discard 1 card, then activate 1 of these effects;\n● Target 1 face-up monster your opponent controls; negate its effects.\n● Change 1 monster your opponent controls to face-down Defense Position.";
            let modal_ct = CardType::MONSTER | CardType::EFFECT;
            let doc = ygo_psct_core::compile_card_text(shared_cost_modal, Some(modal_ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let starts = collect_effect_step_starts(&doc);

            // Confirm the compiled AST actually exercises the `main_steps > 0` + 2-bullet shape.
            let has_shared_cost_bullets = doc.all_blocks().any(|b| match b {
                Block::NumberedEffect {
                    sentences, bullets, ..
                } => {
                    let main_n: usize = sentences.iter().map(count_sentence_visual_steps).sum();
                    main_n > 0
                        && !sentences.iter().any(sentence_has_shared_target_or_negate)
                        && bullets.len() == 2
                }
                _ => false,
            });
            assert!(
                has_shared_cost_bullets,
                "Expected NumberedEffect with shared cost (main_steps > 0, no Target/Negate) and 2 bullets"
            );

            let b1_target_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::Target)
                .expect("Bullet 1 Target step");
            let b2_flip_idx = steps
                .iter()
                .position(|s| s.action == ActionKind::ChangePosition)
                .expect("Bullet 2 non-targeting Opponent ChangePosition step");
            assert!(
                effect_start_for(&starts, b2_flip_idx) > b1_target_idx,
                "Bullet 2 boundary must isolate it from Bullet 1 Target: starts={starts:?}, b1_target={b1_target_idx}, b2_flip={b2_flip_idx}"
            );

            let ov_b2 = build_board_overlays_for_card(
                &steps[..b2_flip_idx],
                &steps[b2_flip_idx..b2_flip_idx + 1],
                b2_flip_idx,
                0,
                Some(modal_ct),
                &starts,
            );
            assert!(
                !ov_b2.pulses.is_empty() && ov_b2.pulses.iter().all(|p| p.is_non_targeting),
                "Bullet 2 non-targeting Opponent step must NOT inherit Bullet 1's Target: {:?}",
                ov_b2.pulses
            );

            // Contrast check: Tri-Brigade Roar (#10793085) has a shared Target in leading sentences,
            // so its bullets must STILL inherit that shared Target (is_non_targeting == false).
            let roar_text = "If you control a Link Monster: Send 1 \"Tri-Brigade\" card from your Deck or Extra Deck to the GY, then target 1 Effect Monster on the field; apply the following effect based on the type of card sent to the GY.\n● Monster: Change the targeted monster's ATK to 0 until the end of this turn.\n● Spell: Negate its effects until the end of this turn.\n● Trap: Return it to the hand.\nYou can only activate 1 \"Tri-Brigade Roar\" per turn.";
            let roar_ct = CardType::SPELL | CardType::QUICKPLAY;
            let roar_doc = ygo_psct_core::compile_card_text(roar_text, Some(roar_ct), None);
            let roar_steps: Vec<VisualStep> =
                roar_doc.all_visual_steps().into_iter().cloned().collect();
            let roar_starts = collect_effect_step_starts(&roar_doc);
            let target_idx = roar_steps
                .iter()
                .position(|s| s.action == ActionKind::Target)
                .expect("Tri-Brigade Roar shared Target step");
            let atk_idx = roar_steps
                .iter()
                .position(|s| s.action == ActionKind::ChangeStat)
                .expect("Tri-Brigade Roar Monster bullet ChangeStat step");
            assert!(
                effect_start_for(&roar_starts, atk_idx) <= target_idx,
                "Tri-Brigade Roar bullet must stay in the same effect scope as its shared Target: starts={roar_starts:?}, target={target_idx}, atk={atk_idx}"
            );
            let ov_roar = build_board_overlays_for_card(
                &roar_steps[..atk_idx],
                &roar_steps[atk_idx..atk_idx + 1],
                atk_idx,
                0,
                Some(roar_ct),
                &roar_starts,
            );
            assert!(
                ov_roar.pulses.iter().all(|p| !p.is_non_targeting),
                "Tri-Brigade Roar bullet inherits shared Target and must have is_non_targeting == false"
            );
        }
    }

    #[test]
    fn ticket3_typed_transitions_facedown_boardwipe_and_temp_banish_invariants() {
        // 1. 180° point-symmetry invariants across every Ticket 3 sub-zone coordinate helper.
        let p_emz = EMZ_SLOTS[emz_slot_for_side(BoardSide::Player)];
        let o_emz = EMZ_SLOTS[emz_slot_for_side(BoardSide::Opponent)];
        assert_eq!(p_emz.cx + o_emz.cx, PLAYMAT_WIDTH);
        assert_eq!(p_emz.cy + o_emz.cy, PLAYMAT_HEIGHT);

        let ((p_col_sx, p_col_sy), (p_col_dx, p_col_dy)) =
            move_monster_column_pair(BoardSide::Player);
        let ((o_col_sx, o_col_sy), (o_col_dx, o_col_dy)) =
            move_monster_column_pair(BoardSide::Opponent);
        assert_eq!(p_col_sx + o_col_sx, PLAYMAT_WIDTH);
        assert_eq!(p_col_sy + o_col_sy, PLAYMAT_HEIGHT);
        assert_eq!(p_col_dx + o_col_dx, PLAYMAT_WIDTH);
        assert_eq!(p_col_dy + o_col_dy, PLAYMAT_HEIGHT);
        assert_ne!(p_col_sx, p_col_dx, "MoveColumn must shift horizontally");

        let ((p_att_sx, p_att_sy), (p_att_dx, p_att_dy)) =
            xyz_attach_same_zone_pair(BoardSide::Player);
        let ((o_att_sx, o_att_sy), (o_att_dx, o_att_dy)) =
            xyz_attach_same_zone_pair(BoardSide::Opponent);
        assert_eq!(p_att_sx + o_att_sx, PLAYMAT_WIDTH);
        assert_eq!(p_att_sy + o_att_sy, PLAYMAT_HEIGHT);
        assert_eq!(p_att_dx + o_att_dx, PLAYMAT_WIDTH);
        assert_eq!(p_att_dy + o_att_dy, PLAYMAT_HEIGHT);

        for count in [
            CountSpec::Exact(1),
            CountSpec::Exact(2),
            CountSpec::Exact(3),
            CountSpec::Exact(4),
            CountSpec::All,
        ] {
            let p_slots = token_spawn_slot_centers(BoardSide::Player, count);
            let o_slots = token_spawn_slot_centers(BoardSide::Opponent, count);
            assert_eq!(p_slots.len(), o_slots.len());
            for (&(px, py), &(ox, oy)) in p_slots.iter().zip(o_slots.iter()) {
                assert_eq!(px + ox, PLAYMAT_WIDTH);
                assert_eq!(py + oy, PLAYMAT_HEIGHT);
            }
        }

        for idx in 0..2 {
            let (px, py) = pendulum_place_slot_center(BoardSide::Player, idx);
            let (ox, oy) = pendulum_place_slot_center(BoardSide::Opponent, idx);
            assert_eq!(px + ox, PLAYMAT_WIDTH);
            assert_eq!(py + oy, PLAYMAT_HEIGHT);
        }

        for dk in [
            TransitionVisualKind::DeckStackTop,
            TransitionVisualKind::DeckStackBottom,
            TransitionVisualKind::ReturnSpin,
        ] {
            let p_geo = build_deck_stack_loop_path(BoardSide::Player, dk);
            let o_geo = build_deck_stack_loop_path(BoardSide::Opponent, dk);
            assert_eq!(p_geo.src.0 + o_geo.src.0, PLAYMAT_WIDTH);
            assert_eq!(p_geo.src.1 + o_geo.src.1, PLAYMAT_HEIGHT);
            assert_eq!(p_geo.dst.0 + o_geo.dst.0, PLAYMAT_WIDTH);
            assert_eq!(p_geo.dst.1 + o_geo.dst.1, PLAYMAT_HEIGHT);
            assert_eq!(p_geo.anchor.0 + o_geo.anchor.0, PLAYMAT_WIDTH);
            assert_eq!(p_geo.anchor.1 + o_geo.anchor.1, PLAYMAT_HEIGHT);
        }

        // 2. Typed MoveReason transitions preserve distinct TransitionVisualKind & accents.
        let mut destroy_step = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        destroy_step.affected_controller = TargetController::OpponentControl;
        let destroy_ov = build_board_overlays(&[destroy_step]);
        assert_eq!(destroy_ov.arcs.len(), 1);
        assert_eq!(destroy_ov.arcs[0].kind, TransitionVisualKind::Destroy);
        assert_eq!(destroy_ov.arcs[0].stroke_color, "#F43F5E");

        let mut tribute_step = make_step(
            StepTiming::Cost,
            ActionKind::Move,
            Some(MoveReason::Tribute),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::Exact(1),
        );
        tribute_step.affected_controller = TargetController::SelfControl;
        let tribute_ov = build_board_overlays(&[tribute_step]);
        assert_eq!(tribute_ov.arcs[0].kind, TransitionVisualKind::Tribute);
        assert_eq!(tribute_ov.arcs[0].stroke_color, "#FBBF24");

        // 3. Face-down banish carries `is_face_down` and emits `▼ FD` sub-zone indicator on Banished.
        let mut fd_banish = make_step(
            StepTiming::Cost,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::Deck],
            Some(DuelZone::Banished),
            CountSpec::Exact(10),
        );
        fd_banish.is_face_down = true;
        let fd_ov = build_board_overlays(&[fd_banish]);
        assert_eq!(fd_ov.arcs.len(), 1);
        assert_eq!(fd_ov.arcs[0].kind, TransitionVisualKind::Banish);
        assert!(fd_ov.arcs[0].is_face_down);
        assert!(
            fd_ov
                .sub_zone_indicators
                .iter()
                .any(|ind| ind.zone == DuelZone::Banished && ind.label == "▼ FD"),
            "Face-down banish must emit ▼ FD sub-zone indicator on Banished"
        );

        // 4. Board wipe emits synchronized 5-slot fan-out paths.
        let mut wipe = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Destroy),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::GY),
            CountSpec::All,
        );
        wipe.is_board_wipe = true;
        wipe.affected_controller = TargetController::OpponentControl;
        let wipe_ov = build_board_overlays(&[wipe]);
        assert_eq!(wipe_ov.arcs.len(), 1);
        assert!(wipe_ov.arcs[0].is_board_wipe);
        assert_eq!(
            wipe_ov.arcs[0].wipe_paths.len(),
            5,
            "Board wipe across MonsterZone must emit 5 synchronized slot sweep paths"
        );

        // 5. Temporary Banish emits violet banish arc + pulsing dotted boomerang return path.
        let mut temp_banish = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::Banished),
            CountSpec::Exact(1),
        );
        temp_banish.sub_detail = SubActionDetail::TemporaryBanishUntilEndPhase;
        let temp_ov = build_board_overlays(&[temp_banish]);
        assert_eq!(temp_ov.arcs.len(), 1);
        assert_eq!(temp_ov.arcs[0].kind, TransitionVisualKind::BanishTemp);
        assert!(
            temp_ov.arcs[0].boomerang_path.is_some(),
            "TemporaryBanishUntilEndPhase must emit boomerang return path"
        );
        assert!(
            temp_ov
                .sub_zone_indicators
                .iter()
                .any(|i| i.zone == DuelZone::Banished && i.label == "EP ↩"),
            "TemporaryBanishUntilEndPhase must emit deduplicated `EP ↩` sub-zone indicator"
        );
    }

    #[test]
    fn ticket3_token_xyz_extra_deck_and_subzone_routing_invariants() {
        // 1. Token Spawn routing: empty `from_zones` never falls back to Field -> MonsterZone.
        let mut token_opp = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::SpecialSummon),
            Vec::new(),
            Some(DuelZone::MonsterZone),
            CountSpec::Exact(1),
        );
        token_opp.summon_mechanic = SummonMechanic::Token;
        token_opp.to_controller = TargetController::OpponentControl;
        let tok_route = resolve_step_zone_route(&token_opp);
        assert!(
            tok_route.sources.is_empty(),
            "Token Summon must not invent bogus Field/Player sources"
        );
        assert!(
            tok_route.transitions.is_empty(),
            "Token Summon must not emit bogus Player MZ -> Opponent MZ transfer arrow"
        );
        assert_eq!(
            tok_route.destinations,
            vec![BoardZoneKey::new(
                BoardSide::Opponent,
                DuelZone::MonsterZone
            )]
        );
        let tok_ov = build_board_overlays(&[token_opp]);
        assert_eq!(tok_ov.token_spawns.len(), 1);
        assert_eq!(tok_ov.token_spawns[0].side, BoardSide::Opponent);
        assert_eq!(tok_ov.token_spawns[0].slots.len(), 1);
        assert!(tok_ov.arcs.is_empty());

        // 2. Same-zone Xyz Attach (Field/MZ -> XyzMaterial) emits live under-tuck arc + peeking Xyz stack.
        let mut same_attach = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Attach),
            vec![DuelZone::MonsterZone],
            Some(DuelZone::XyzMaterial),
            CountSpec::Exact(1),
        );
        same_attach.from_controller = TargetController::SelfControl;
        same_attach.to_controller = TargetController::SelfControl;
        let att_route = resolve_step_zone_route(&same_attach);
        assert_eq!(
            att_route.transitions.len(),
            1,
            "Same-zone Xyz Attach must NOT be dropped"
        );
        let att_ov = build_board_overlays(&[same_attach.clone()]);
        assert_eq!(att_ov.arcs.len(), 1);
        assert_eq!(att_ov.arcs[0].kind, TransitionVisualKind::XyzAttach);
        assert_eq!(att_ov.xyz_stacks.len(), 1);
        assert!(att_ov.xyz_stacks[0].is_attaching);
        let att_states = compute_active_zone_states(&[same_attach]);
        assert_eq!(
            att_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("+OVL")
        );

        // 3. Extra Deck Summons anchor directly onto EMZ (Player -> EMZ Left, Opponent -> EMZ Right)
        //    with frame-colored accents and converging material trails.
        for mech in [
            SummonMechanic::Fusion,
            SummonMechanic::Synchro,
            SummonMechanic::Xyz,
            SummonMechanic::Link,
        ] {
            let mut ed_step = make_step(
                StepTiming::Resolution,
                ActionKind::Move,
                Some(MoveReason::SpecialSummon),
                vec![DuelZone::ExtraDeck],
                Some(DuelZone::MonsterZone),
                CountSpec::Exact(1),
            );
            ed_step.summon_mechanic = mech;
            ed_step.uses_self_as_material = true;
            let ov = build_board_overlays(&[ed_step]);
            assert_eq!(ov.arcs.len(), 1);
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::SpecialSummon(mech));
            assert_eq!(ov.arcs[0].target_emz, Some(0));
            assert_eq!(
                (ov.arcs[0].dst_x, ov.arcs[0].dst_y),
                (EMZ_SLOTS[0].cx, EMZ_SLOTS[0].cy),
                "{mech:?} Summon must land directly on EMZ Left"
            );
            assert!(ov.emz_summon_accent[0].is_some());
            assert!(
                !ov.arcs[0].material_trails.is_empty(),
                "{mech:?} with uses_self_as_material must emit converging material trail"
            );
            if mech == SummonMechanic::Xyz {
                assert!(
                    ov.xyz_stacks.iter().any(|s| s.on_emz),
                    "Xyz Summon on EMZ must render peeking overlay stack beneath EMZ"
                );
            }
        }

        // 4. MoveMonsterZone emits sideways column-hop transition + SHIFT badge (0 dropped!).
        let mut col_shift = make_step(
            StepTiming::Resolution,
            ActionKind::DeclareOrRule,
            None,
            vec![DuelZone::MonsterZone],
            None,
            CountSpec::Exact(1),
        );
        col_shift.sub_detail = SubActionDetail::MoveMonsterZone;
        let col_route = resolve_step_zone_route(&col_shift);
        assert_eq!(
            col_route.transitions.len(),
            1,
            "MoveMonsterZone must emit live sideways transition"
        );
        let col_ov = build_board_overlays(&[col_shift.clone()]);
        assert_eq!(col_ov.arcs.len(), 1);
        assert_eq!(col_ov.arcs[0].kind, TransitionVisualKind::MoveColumn);
        assert!(col_ov.arcs[0].column_shift_pair.is_some());
        assert_ne!(col_ov.arcs[0].src_x, col_ov.arcs[0].dst_x);
        let col_states = compute_active_zone_states(&[col_shift]);
        assert_eq!(
            col_states
                .get(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone))
                .and_then(|s| s.badge_label.as_deref()),
            Some("SHIFT")
        );

        // 5. PlaceInFieldZone routes strictly to DuelZone::Field even without "field zone" text!
        let mut p_field = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Send),
            vec![DuelZone::Deck],
            Some(DuelZone::Field),
            CountSpec::Exact(1),
        );
        p_field.sub_detail = SubActionDetail::PlaceInFieldZone;
        p_field.subject_label = "place 1 card from your Deck".to_string();
        p_field.to_controller = TargetController::OpponentControl;
        let pf_route = resolve_step_zone_route(&p_field);
        assert_eq!(
            pf_route.destination,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Field)),
            "PlaceInFieldZone must NEVER misroute to SpellTrapZone"
        );
        let pf_ov = build_board_overlays(&[p_field]);
        assert_eq!(pf_ov.arcs.len(), 1);
        assert_eq!(pf_ov.arcs[0].kind, TransitionVisualKind::PlaceFieldZone);

        // 6. PlaceInPendulumZone anchors directly onto S/T Scale slot 1 (Blue) / 5 (Red).
        let mut p_pend = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Send),
            vec![DuelZone::Deck],
            Some(DuelZone::SpellTrapZone),
            CountSpec::Exact(1),
        );
        p_pend.sub_detail = SubActionDetail::PlaceInPendulumZone;
        let pp_ov = build_board_overlays(&[p_pend]);
        let (blue_x, _) = pendulum_scale_slot_centers(BoardSide::Player);
        assert_eq!(pp_ov.arcs.len(), 1);
        assert_eq!(pp_ov.arcs[0].kind, TransitionVisualKind::PlacePendulum);
        assert_eq!(
            pp_ov.arcs[0].dst_x, blue_x,
            "PlaceInPendulumZone must land directly on Pendulum Scale slot 1"
        );

        // 7. Deck -> Deck Top / Bottom / Shuffle loops are NEVER dropped!
        for (sub_detail, item_class, expected_kind, expected_ind) in [
            (
                SubActionDetail::PlaceOnTopOrBottomOfDeck,
                AffectedItemClass::TopOfDeck,
                TransitionVisualKind::DeckStackTop,
                Some("▲ TOP"),
            ),
            (
                SubActionDetail::PlaceOnTopOrBottomOfDeck,
                AffectedItemClass::AnyCard,
                TransitionVisualKind::DeckStackBottom,
                Some("▼ BTM"),
            ),
            (
                SubActionDetail::ShuffleIntoDeck,
                AffectedItemClass::AnyCard,
                TransitionVisualKind::ReturnSpin,
                None,
            ),
        ] {
            let mut dd = make_step(
                StepTiming::Resolution,
                ActionKind::Move,
                Some(MoveReason::Send),
                vec![DuelZone::Deck],
                Some(DuelZone::Deck),
                CountSpec::Exact(1),
            );
            dd.sub_detail = sub_detail;
            dd.item_class = item_class;
            let dd_route = resolve_step_zone_route(&dd);
            assert_eq!(
                dd_route.transitions.len(),
                1,
                "Deck -> Deck ({sub_detail:?}) must NOT be dropped"
            );
            let dd_ov = build_board_overlays(&[dd]);
            assert_eq!(dd_ov.arcs.len(), 1);
            assert_eq!(dd_ov.arcs[0].kind, expected_kind);
            if let Some(lbl) = expected_ind {
                assert!(
                    dd_ov
                        .sub_zone_indicators
                        .iter()
                        .any(|i| i.zone == DuelZone::Deck && i.label == lbl),
                    "Expected Deck sub-zone indicator {lbl}"
                );
            }
        }

        // 8. Equip Spell & Equip-as-Removal emit pulsing energy tether to the equipped MonsterZone.
        let mut equip_spell = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Equip),
            vec![DuelZone::Field],
            Some(DuelZone::SpellTrapZone),
            CountSpec::Exact(1),
        );
        equip_spell.item_class = AffectedItemClass::SpellTrap;
        equip_spell.affected_controller = TargetController::OpponentControl;
        let eq_ov = build_board_overlays(&[equip_spell]);
        assert_eq!(eq_ov.arcs.len(), 1);
        assert_eq!(eq_ov.arcs[0].kind, TransitionVisualKind::Equip);
        let opp_mz_cy = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone).slot_cy;
        assert_eq!(
            eq_ov.arcs[0].equip_tether,
            Some((PLAYMAT_CENTER_X, opp_mz_cy))
        );
    }

    #[test]
    fn ticket3_compiled_modern_psct_representative_cards_invariants() {
        let assert_badges_inside_playmat = |label: &str, ov: &BoardOverlayGeometry| {
            for arc in &ov.arcs {
                if arc.show_badge && !arc.badge_text.is_empty() {
                    let r = BadgeRect::from_center(arc.badge_x, arc.badge_y, arc.badge_w, 18);
                    assert!(
                        r.x >= 10
                            && r.x + r.w <= PLAYMAT_WIDTH - 10
                            && r.y >= 10
                            && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                        "{label}: arc badge {:?} clipped outside playmat: {r:?}",
                        arc.badge_text
                    );
                }
            }
            for sp in &ov.token_spawns {
                if !sp.badge_text.is_empty() {
                    let r = BadgeRect::from_center(sp.badge_x, sp.badge_y, sp.badge_w, 18);
                    assert!(
                        r.x >= 10
                            && r.x + r.w <= PLAYMAT_WIDTH - 10
                            && r.y >= 10
                            && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                        "{label}: token badge {:?} clipped outside playmat: {r:?}",
                        sp.badge_text
                    );
                    for &(tx, ty) in &sp.slots {
                        let slot_r = BadgeRect::from_center(tx, ty, 44, 56);
                        assert!(
                            !r.intersects(&slot_r, 0),
                            "{label}: token badge {:?} at {r:?} collided with Token frame {slot_r:?}",
                            sp.badge_text
                        );
                    }
                }
            }
        };

        // 1. Pot of Desires: Face-Down Banish 10 from Deck + Draw 2
        {
            let doc = ygo_psct_core::compile_card_text(
                "Banish 10 cards from the top of your Deck, face-down; draw 2 cards. You can only activate 1 \"Pot of Desires\" per turn.",
                Some(CardType::SPELL),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let banish = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Banish))
                .expect("Pot of Desires Banish step");
            let ov = build_board_overlays(std::slice::from_ref(banish));
            assert_eq!(ov.arcs.len(), 1);
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::Banish);
            assert!(ov.arcs[0].is_face_down);
            assert!(ov
                .sub_zone_indicators
                .iter()
                .any(|i| i.zone == DuelZone::Banished && i.label == "▼ FD"));
            assert_eq!(
                format_step_zone_tag(banish, false),
                "Deck → Banished (Face-Down)"
            );
            assert_badges_inside_playmat("Pot of Desires", &ov);
        }

        // 2. Raigeki & Harpie's Feather Duster: 5-slot synchronized board-wipe waves
        for (name, text, expected_src) in [
            (
                "Raigeki",
                "Destroy all monsters your opponent controls.",
                DuelZone::MonsterZone,
            ),
            (
                "Harpie's Feather Duster",
                "Destroy all Spells and Traps your opponent controls.",
                DuelZone::SpellTrapZone,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(CardType::SPELL), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let ov = build_board_overlays(&steps[0..1]);
            assert_eq!(ov.arcs.len(), 1, "{name}: expected 1 board-wipe arc");
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::Destroy);
            assert_eq!(ov.arcs[0].src_zone, expected_src);
            assert!(ov.arcs[0].is_board_wipe);
            assert_eq!(ov.arcs[0].wipe_paths.len(), 5);
            assert_badges_inside_playmat(name, &ov);
        }

        // 3. Scapegoat: 4 holographic Token silhouettes directly in Player MonsterZone (0 dropped!)
        {
            let doc = ygo_psct_core::compile_card_text(
                "Special Summon 4 \"Sheep Tokens\" (Beast/EARTH/Level 1/ATK 0/DEF 0) in Defense Position. They cannot be Tributed for a Tribute Summon. You cannot Summon other monsters the turn you activate this card (but you can Normal Set).",
                Some(CardType::SPELL | CardType::QUICKPLAY),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let tok_step = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Token)
                .expect("Scapegoat Token step");
            let ov = build_board_overlays(std::slice::from_ref(tok_step));
            assert_eq!(ov.token_spawns.len(), 1);
            assert_eq!(ov.token_spawns[0].side, BoardSide::Player);
            assert_eq!(ov.token_spawns[0].slots.len(), 4);
            assert!(ov.arcs.is_empty());
            assert_eq!(
                format_step_zone_tag(tok_step, false),
                "Token → Monster Zone"
            );
            assert_badges_inside_playmat("Scapegoat", &ov);
        }

        // 4. Nibiru, the Primal Being: Board-wipe Tribute + Token spawn ONLY on Opponent MZ (no Player MZ -> Opp MZ arrow!)
        {
            let doc = ygo_psct_core::compile_card_text(
                "During the Main Phase, if your opponent Normal or Special Summoned 5 or more monsters this turn (Quick Effect): You can Tribute as many face-up monsters on the field as possible, and if you do, Special Summon this card from your hand, then Special Summon 1 \"Primal Being Token\" (Rock/LIGHT/Level 11/ATK ?/DEF ?) to your opponent's field.",
                Some(CardType::MONSTER | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let trib = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Tribute))
                .expect("Nibiru Tribute step");
            let trib_ov = build_board_overlays(std::slice::from_ref(trib));
            assert!(trib_ov
                .arcs
                .iter()
                .all(|a| a.kind == TransitionVisualKind::Tribute));

            let tok = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Token)
                .expect("Nibiru Token step");
            let tok_route = resolve_step_zone_route(tok);
            assert!(tok_route.sources.is_empty());
            assert!(tok_route.transitions.is_empty());
            let tok_states = compute_active_zone_states(std::slice::from_ref(tok));
            assert!(
                !tok_states
                    .contains_key(&BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone)),
                "Nibiru Token step must NOT light up Player MonsterZone"
            );
            assert_eq!(
                tok_states
                    .get(&BoardZoneKey::new(
                        BoardSide::Opponent,
                        DuelZone::MonsterZone
                    ))
                    .and_then(|s| s.badge_label.as_deref()),
                Some("+1")
            );
            let tok_ov = build_board_overlays(std::slice::from_ref(tok));
            assert_eq!(tok_ov.token_spawns.len(), 1);
            assert_eq!(tok_ov.token_spawns[0].side, BoardSide::Opponent);
            assert_badges_inside_playmat("Nibiru Token", &tok_ov);
        }

        // 5. Number 101: Silent Honor ARK (Detach + Cross-zone Opponent MZ -> Xyz Overlay Attach)
        {
            let doc = ygo_psct_core::compile_card_text(
                "2 Level 4 monsters\nYou can detach 2 materials from this card, then target 1 Special Summoned monster your opponent controls in face-up Attack Position; attach it to this card as material. You can only use this effect of \"Number 101: Silent Honor ARK\" once per turn.",
                Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(is_xyz_material_active(&steps));
            let detach = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Detach))
                .expect("Number 101 Detach");
            let det_ov = build_board_overlays(std::slice::from_ref(detach));
            assert_eq!(det_ov.arcs[0].kind, TransitionVisualKind::XyzDetach);
            assert!(det_ov.xyz_stacks.iter().any(|s| s.is_detaching));

            let attach = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Attach))
                .expect("Number 101 Attach");
            let att_ov = build_board_overlays(std::slice::from_ref(attach));
            assert_eq!(att_ov.arcs[0].kind, TransitionVisualKind::XyzAttach);
            assert_eq!(att_ov.arcs[0].src_side, BoardSide::Opponent);
            assert_eq!(att_ov.arcs[0].dst_side, BoardSide::Player);
            assert!(att_ov.xyz_stacks.iter().any(|s| s.is_attaching));
            assert_badges_inside_playmat("Number 101 Attach", &att_ov);
        }

        // 6. Zoodiac Drident (Xyz Summon onto EMZ + Detach from under Xyz Overlay stack)
        {
            let doc = ygo_psct_core::compile_card_text(
                "4 Level 4 monsters\nOnce per turn, you can also Xyz Summon \"Zoodiac Drident\" by using 1 \"Zoodiac\" monster you control with a different name as material. (Transfer its materials to this card.) Once per turn (Quick Effect): You can detach 1 material from this card, then target 1 face-up card on the field; destroy it.",
                Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let xyz_ss = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Xyz)
                .expect("Zoodiac Drident Xyz Summon step");
            let ss_ov = build_board_overlays(std::slice::from_ref(xyz_ss));
            assert_eq!(
                ss_ov.arcs[0].kind,
                TransitionVisualKind::SpecialSummon(SummonMechanic::Xyz)
            );
            assert_eq!(ss_ov.arcs[0].target_emz, Some(0));
            assert!(ss_ov.xyz_stacks.iter().any(|s| s.on_emz));
            assert_badges_inside_playmat("Zoodiac Drident Xyz", &ss_ov);
        }

        // 7. Super Polymerization (Discard + Fusion Summon onto EMZ with Opponent + Player material trails)
        {
            let doc = ygo_psct_core::compile_card_text(
                "Discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from either field as Fusion Material. Neither player can activate cards or effects in response to this card's activation.",
                Some(CardType::SPELL | CardType::QUICKPLAY),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let fus = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Fusion)
                .expect("Super Polymerization Fusion Summon step");
            let fus_ov = build_board_overlays(std::slice::from_ref(fus));
            assert!(fus_ov.arcs.iter().any(|a| a.kind
                == TransitionVisualKind::SpecialSummon(SummonMechanic::Fusion)
                && a.target_emz == Some(0)));
            assert!(
                fus_ov.arcs.iter().any(|a| !a.material_trails.is_empty()),
                "Super Polymerization must emit converging material trails"
            );
            assert_badges_inside_playmat("Super Polymerization", &fus_ov);
        }

        // 8. S:P Little Knight & PSY-Framelord Omega (Temporary Banish boomerang)
        {
            let doc = ygo_psct_core::compile_card_text(
                "2 Effect Monsters\nWhen your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase.",
                Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let temp_b = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase)
                .expect("S:P Little Knight TemporaryBanishUntilEndPhase step");
            let ov = build_board_overlays(std::slice::from_ref(temp_b));
            assert!(!ov.arcs.is_empty());
            assert!(ov
                .arcs
                .iter()
                .all(|a| a.kind == TransitionVisualKind::BanishTemp && a.boomerang_path.is_some()));
            assert_badges_inside_playmat("S:P Little Knight", &ov);
        }

        // 9. Vaylantz World - Shinra Bansho (PlaceInFieldZone routes cleanly to Opponent DuelZone::Field)
        {
            let doc = ygo_psct_core::compile_card_text(
                "When this card is activated: Place 1 \"Vaylantz\" Field Spell from your Deck face-up in your opponent's Field Zone, except \"Vaylantz World - Shinra Bansho\".",
                Some(CardType::SPELL | CardType::FIELD),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let pf = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::PlaceInFieldZone)
                .expect("Shinra Bansho PlaceInFieldZone step");
            let route = resolve_step_zone_route(pf);
            assert_eq!(
                route.destination,
                Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::Field)),
                "Shinra Bansho must place directly into Opponent Field Zone (never S/T)"
            );
            let ov = build_board_overlays(std::slice::from_ref(pf));
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::PlaceFieldZone);
            assert_badges_inside_playmat("Vaylantz World - Shinra Bansho", &ov);
        }

        // 10. Senet Switch & Mekk-Knight Indigo Eclipse (MoveMonsterZone sideways column hop)
        {
            let doc = ygo_psct_core::compile_card_text(
                "Once per turn: You can target 1 monster in your Main Monster Zone and choose 1 of its unused adjacent (horizontal) Monster Zones; move that target to the chosen adjacent zone.",
                Some(CardType::SPELL | CardType::CONTINUOUS),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let mv = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::MoveMonsterZone)
                .expect("Senet Switch MoveMonsterZone step");
            let ov = build_board_overlays(std::slice::from_ref(mv));
            assert_eq!(ov.arcs.len(), 1);
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::MoveColumn);
            assert_eq!(
                format_step_zone_tag(mv, false),
                "Monster Zone (Column Shift)"
            );
            assert_badges_inside_playmat("Senet Switch", &ov);
        }

        // 11. Heavymetalfoes Electrumite (AddToExtraDeckFaceUp -> ▲ FU sub-zone indicator)
        {
            let doc = ygo_psct_core::compile_card_text(
                "2 Pendulum Monsters\nIf this card is Link Summoned: You can add 1 Pendulum Monster from your Deck to your Extra Deck face-up.",
                Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let fu = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::AddToExtraDeckFaceUp)
                .expect("Electrumite AddToExtraDeckFaceUp step");
            let ov = build_board_overlays(std::slice::from_ref(fu));
            assert_eq!(ov.arcs[0].kind, TransitionVisualKind::AddExtraFaceUp);
            assert!(ov
                .sub_zone_indicators
                .iter()
                .any(|i| i.zone == DuelZone::ExtraDeck && i.label == "▲ FU"));
            assert_eq!(
                format_step_zone_tag(fu, false),
                "Deck → Extra Deck (Face-Up)"
            );
            assert_badges_inside_playmat("Heavymetalfoes Electrumite", &ov);
        }

        // 12. Snatch Steal & Relinquished (Equip pulsing energy tether)
        {
            let rel_doc = ygo_psct_core::compile_card_text(
                "Once per turn: You can target 1 monster your opponent controls; equip that target to this card (max. 1).",
                Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
                None,
            );
            let rel_steps: Vec<VisualStep> =
                rel_doc.all_visual_steps().into_iter().cloned().collect();
            let rel_eq = rel_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Equip))
                .expect("Relinquished Equip step");
            let rel_ov = build_board_overlays(std::slice::from_ref(rel_eq));
            assert_eq!(rel_ov.arcs[0].kind, TransitionVisualKind::Equip);
            assert!(
                rel_ov.arcs[0].equip_tether.is_some(),
                "Relinquished Equip must emit pulsing energy tether to equipped MonsterZone"
            );
            assert_badges_inside_playmat("Relinquished", &rel_ov);
        }

        // 13. I:P Masquerena (Link Summon onto EMZ with Link Arrows + material convergence)
        {
            let doc = ygo_psct_core::compile_card_text(
                "2 non-Link Monsters\nDuring your opponent's Main Phase, you can (Quick Effect): Immediately after this effect resolves, Link Summon 1 Link Monster using materials you control, including this card.",
                Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let link_ss = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Link)
                .expect("I:P Masquerena Link Summon step");
            let ov = build_board_overlays(std::slice::from_ref(link_ss));
            assert_eq!(
                ov.arcs[0].kind,
                TransitionVisualKind::SpecialSummon(SummonMechanic::Link)
            );
            assert_eq!(ov.arcs[0].target_emz, Some(0));
            assert!(ov.emz_summon_accent[0].is_some());
            assert_badges_inside_playmat("I:P Masquerena", &ov);
        }
    }

    #[test]
    fn ticket3_defect_fixes_dedup_emz_subzone_and_tribute_invariants() {
        // 1. Defect 1: Extra Deck summons with `uses_opponent_field_as_material` (Super Polymerization & Fallen of Albaz)
        // must emit a single ExtraDeck -> EMZ summon arc, converging Opponent + Player material trails,
        // and exactly 1 deduplicated Fusion summon sigil at EMZ Left.
        for (name, text, ctype) in [
            (
                "Super Polymerization",
                "Discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from either field as Fusion Material. Neither player can activate cards or effects in response to this card's activation.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Fallen of Albaz",
                "If this card is Normal or Special Summoned (except during the Damage Step): You can discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters on either field as Fusion Material, including this card, but you cannot use other monsters you control as Fusion Material. You can only use this effect of \"Fallen of Albaz\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ctype), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let fus = steps
                .iter()
                .find(|s| s.summon_mechanic == SummonMechanic::Fusion)
                .unwrap_or_else(|| panic!("{name}: expected Fusion Summon step"));
            let ov = build_board_overlays(std::slice::from_ref(fus));

            assert_eq!(
                ov.arcs.len(),
                1,
                "{name}: expected exactly 1 primary ExtraDeck -> EMZ arc (Opponent MZ must be a MaterialTrail, not a duplicate summon card flight)"
            );
            assert_eq!(ov.arcs[0].src_zone, DuelZone::ExtraDeck);
            assert_eq!(
                ov.arcs[0].kind,
                TransitionVisualKind::SpecialSummon(SummonMechanic::Fusion)
            );
            assert_eq!(ov.arcs[0].target_emz, Some(0));
            assert!(
                ov.arcs[0].show_badge && !ov.arcs[0].badge_text.is_empty(),
                "{name}: primary Extra Deck summon arc must display its step badge"
            );
            assert!(
                ov.arcs[0].material_trails.len() >= 2,
                "{name}: expected converging MaterialTrails from both Opponent MZ and Player MZ, got {}",
                ov.arcs[0].material_trails.len()
            );
            let opp_mz_cy = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone).slot_cy;
            assert!(
                ov.arcs[0]
                    .material_trails
                    .iter()
                    .any(|t| t.d_path.contains(&format!(" {opp_mz_cy} "))),
                "{name}: expected Opponent MonsterZone converging material trail"
            );

            let sigils: Vec<&DestVfxItem> = ov
                .dest_vfx_items
                .iter()
                .filter(|d| d.kind == DestVfxKind::SummonSigil(SummonMechanic::Fusion))
                .collect();
            assert_eq!(
                sigils.len(),
                1,
                "{name}: must stamp exactly 1 Fusion summon sigil at EMZ Left"
            );
            assert_eq!(sigils[0].x, EMZ_SLOTS[0].cx);
            assert_eq!(sigils[0].y, EMZ_SLOTS[0].cy);

            // Defect 4 check on the same Extra Deck summon: only EMZ Left lights up; EMZ Right stays inactive.
            assert!(is_emz_slot_lit(true, &ov.emz_summon_accent, 0));
            assert!(!is_emz_slot_lit(true, &ov.emz_summon_accent, 1));
        }

        // 2. Defect 2: Multi-source transitions into single-slot flank zones (`Banished`, `O.BAN`)
        // deduplicate destination VFX (`BanishRift`, `FaceDownLanding`) centered on `(spec.x + spec.w / 2, spec.slot_cy)`
        // and route `EP ↩`/`SP ↩` through deduplicated `sub_zone_indicators` with zero collision against `▼ FD`.
        {
            // Evenly Matched: multi-source face-down banish (Opp MZ + Opp ST -> O.BAN)
            let doc = ygo_psct_core::compile_card_text(
                "At the end of the Battle Phase, if your opponent controls more cards than you do: You can make your opponent banish cards from their field face-down so they control the same number of cards as you do. If you control no cards, you can activate this card from your hand.",
                Some(CardType::TRAP),
                None,
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let ban = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Banish) && s.is_face_down)
                .expect("Evenly Matched face-down banish step");
            let ov = build_board_overlays(std::slice::from_ref(ban));
            assert!(
                ov.arcs.len() >= 2,
                "Evenly Matched should fan from multiple opponent field zones"
            );
            let oban_spec = board_zone_spec(BoardSide::Opponent, DuelZone::Banished);
            let oban_cx = oban_spec.x + oban_spec.w / 2;
            let rifts: Vec<&DestVfxItem> = ov
                .dest_vfx_items
                .iter()
                .filter(|d| d.kind == DestVfxKind::BanishRift && d.dst_side == BoardSide::Opponent)
                .collect();
            let fd_landings: Vec<&DestVfxItem> = ov
                .dest_vfx_items
                .iter()
                .filter(|d| {
                    d.kind == DestVfxKind::FaceDownLanding && d.dst_side == BoardSide::Opponent
                })
                .collect();
            assert_eq!(rifts.len(), 1, "O.BAN must render exactly 1 BanishRift");
            assert_eq!((rifts[0].x, rifts[0].y), (oban_cx, oban_spec.slot_cy));
            assert_eq!(
                fd_landings.len(),
                1,
                "O.BAN must render exactly 1 FaceDownLanding"
            );
            assert_eq!(
                (fd_landings[0].x, fd_landings[0].y),
                (oban_cx, oban_spec.slot_cy)
            );
        }
        {
            // PSY-Framelord Omega multi-source temporary banish into O.BAN: 1 BanishRift + 1 `SP ↩` / `EP ↩` pill
            let mut omega_step = make_step(
                StepTiming::Resolution,
                ActionKind::Move,
                Some(MoveReason::Banish),
                vec![
                    DuelZone::MonsterZone,
                    DuelZone::Hand,
                    DuelZone::SpellTrapZone,
                ],
                Some(DuelZone::Banished),
                CountSpec::Exact(2),
            );
            omega_step.affected_controller = TargetController::OpponentControl;
            omega_step.sub_detail = SubActionDetail::TemporaryBanishUntilEndPhase;
            omega_step.phase_timing.delayed_phase = Some(DuelPhase::Standby);
            omega_step.is_face_down = true;
            let ov = build_board_overlays(&[omega_step]);
            assert_eq!(ov.arcs.len(), 3);
            let oban_spec = board_zone_spec(BoardSide::Opponent, DuelZone::Banished);
            let oban_cx = oban_spec.x + oban_spec.w / 2;
            let rifts: Vec<&DestVfxItem> = ov
                .dest_vfx_items
                .iter()
                .filter(|d| d.kind == DestVfxKind::BanishRift)
                .collect();
            assert_eq!(rifts.len(), 1);
            assert_eq!((rifts[0].x, rifts[0].y), (oban_cx, oban_spec.slot_cy));
            let oban_inds: Vec<&SubZoneIndicator> = ov
                .sub_zone_indicators
                .iter()
                .filter(|i| i.side == BoardSide::Opponent && i.zone == DuelZone::Banished)
                .collect();
            assert_eq!(
                oban_inds.len(),
                2,
                "Expected exactly 1 `▼ FD` and 1 `SP ↩` sub-zone indicator on O.BAN"
            );
            assert!(oban_inds.iter().any(|i| i.label == "▼ FD"));
            assert!(oban_inds.iter().any(|i| i.label == "SP ↩"));
            let r0 = BadgeRect::from_center(oban_inds[0].x, oban_inds[0].y, 44, 14);
            let r1 = BadgeRect::from_center(oban_inds[1].x, oban_inds[1].y, 44, 14);
            assert!(
                !r0.intersects(&r1, 4),
                "Co-located `▼ FD` ({r0:?}) and `SP ↩` ({r1:?}) must never overlap"
            );
            for r in [r0, r1] {
                assert!(
                    r.y >= oban_spec.slot_body_y
                        && r.y + r.h <= oban_spec.slot_body_y + oban_spec.slot_body_h,
                    "SubZoneIndicator {r:?} must stay inside O.BAN slot body"
                );
            }
        }

        // 3. Defect 3: Co-located `InfoExcavateFan` + `SubZoneIndicator` on Pot of Prosperity & Adamancipator Researcher
        // plus distinct co-located `SubZoneIndicator` pairs (`▲ TOP` + `▼ BTM`) on both Player and Opponent sides.
        for (name, text, ctype) in [
            (
                "Pot of Prosperity",
                "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order.",
                CardType::SPELL,
            ),
            (
                "Adamancipator Researcher",
                "If you control a Rock monster: You can Special Summon this card from your hand. During your Main Phase: You can excavate the top 5 cards of your Deck, and if you do, you can Special Summon 1 excavated Level 4 or lower non-Tuner Rock monster, also place the rest on the bottom of your Deck in any order.",
                CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            ),
        ] {
            let doc = ygo_psct_core::compile_card_text(text, Some(ctype), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let frames = build_conjunction_playback_frames(&steps);
            let mut verified_co_located = false;
            for frame in frames {
                let Some(&start) = frame.indices.first() else {
                    continue;
                };
                let end = frame.indices.last().copied().unwrap_or(start) + 1;
                let ov = build_board_overlays_for_card(
                    &steps[..start],
                    &steps[start..end],
                    start,
                    0,
                    Some(ctype),
                    &[],
                );
                let excav_pulses: Vec<&PulseIndicator> = ov
                    .pulses
                    .iter()
                    .filter(|p| p.kind == InSlotVisualKind::InfoExcavateFan && p.zone == DuelZone::Deck)
                    .collect();
                let deck_inds: Vec<&SubZoneIndicator> = ov
                    .sub_zone_indicators
                    .iter()
                    .filter(|i| i.zone == DuelZone::Deck)
                    .collect();
                if !excav_pulses.is_empty() && !deck_inds.is_empty() {
                    verified_co_located = true;
                    for pulse in &excav_pulses {
                        let top_r = info_excavate_top_pill_rect(pulse.side, pulse.cx, pulse.cy);
                        let spec = board_zone_spec(pulse.side, DuelZone::Deck);
                        for ind in deck_inds.iter().filter(|i| i.side == pulse.side) {
                            let ind_r = BadgeRect::from_center(ind.x, ind.y, 44, 14);
                            assert!(
                                !top_r.intersects(&ind_r, 3),
                                "{name}: InfoExcavateFan TOP pill {top_r:?} collided with SubZoneIndicator {:?} {ind_r:?}",
                                ind.label
                            );
                            assert!(
                                ind_r.y >= spec.slot_body_y
                                    && ind_r.y + ind_r.h <= spec.slot_body_y + spec.slot_body_h,
                                "{name}: SubZoneIndicator {ind_r:?} clipped outside Deck slot body"
                            );
                        }
                    }
                }
            }
            assert!(
                verified_co_located,
                "{name}: expected at least one simultaneous Excavate + Deck sub-zone indicator frame"
            );
        }

        // Verify exact 180° symmetry & zero overlap for dual SubZoneIndicators (`▲ TOP` + `▼ BTM`) on Player vs Opponent Deck.
        {
            let mut p_inds = Vec::new();
            let mut o_inds = Vec::new();
            let mut p_placed = Vec::new();
            let mut o_placed = Vec::new();
            for (lbl, col) in [("▼ BTM", "#818CF8"), ("▲ TOP", "#818CF8")] {
                push_unique_sub_zone_indicator(
                    &mut p_inds,
                    BoardSide::Player,
                    DuelZone::Deck,
                    lbl,
                    col,
                    &mut p_placed,
                );
                push_unique_sub_zone_indicator(
                    &mut o_inds,
                    BoardSide::Opponent,
                    DuelZone::Deck,
                    lbl,
                    col,
                    &mut o_placed,
                );
            }
            assert_eq!(p_inds.len(), 2);
            assert_eq!(o_inds.len(), 2);
            assert_ne!(p_inds[0].y, p_inds[1].y);
            assert_eq!(p_inds[0].y + o_inds[0].y, PLAYMAT_HEIGHT);
            assert_eq!(p_inds[1].y + o_inds[1].y, PLAYMAT_HEIGHT);
            // Also verify Opponent Deck `InfoExcavateFan` TOP pill clears both Opponent sub-zone indicators by >= 3px.
            let o_deck = board_zone_spec(BoardSide::Opponent, DuelZone::Deck);
            let o_top_r = info_excavate_top_pill_rect(
                BoardSide::Opponent,
                o_deck.x + o_deck.w / 2,
                o_deck.slot_cy,
            );
            for ind in &o_inds {
                let ind_r = BadgeRect::from_center(ind.x, ind.y, 44, 14);
                assert!(!o_top_r.intersects(&ind_r, 3));
            }
        }

        // 4. Defect 4: `is_emz_slot_lit` scopes active state to anchored EMZ slot(s) only.
        {
            let player_only = [Some(("#C084FC", SummonMechanic::Fusion)), None];
            assert!(is_emz_slot_lit(true, &player_only, 0));
            assert!(!is_emz_slot_lit(true, &player_only, 1));

            let opp_only = [None, Some(("#38BDF8", SummonMechanic::Link))];
            assert!(!is_emz_slot_lit(true, &opp_only, 0));
            assert!(is_emz_slot_lit(true, &opp_only, 1));

            let none_specific: [Option<(&'static str, SummonMechanic)>; 2] = [None, None];
            assert!(is_emz_slot_lit(true, &none_specific, 0));
            assert!(is_emz_slot_lit(true, &none_specific, 1));
            assert!(!is_emz_slot_lit(false, &none_specific, 0));
        }

        // 5A. Defect 5A: Opponent Tribute beam, downward chevron, gradient, and animation class are 180°-symmetric and aligned.
        {
            let p_mz_cy = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone).slot_cy;
            let o_mz_cy = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone).slot_cy;
            let (p_by, p_cb, p_ct, p_grad, p_cls) =
                tribute_origin_beam_geometry(BoardSide::Player, p_mz_cy);
            let (o_by, o_cb, o_ct, o_grad, o_cls) =
                tribute_origin_beam_geometry(BoardSide::Opponent, o_mz_cy);

            assert_eq!(p_grad, "url(#tribute-beam-grad)");
            assert_eq!(o_grad, "url(#tribute-beam-grad-opp)");
            assert_eq!(p_cls, "duel-anim-tribute-beam");
            assert_eq!(o_cls, "duel-anim-tribute-beam-opp");

            // Chevron must sit strictly inside its own beam rect `[beam_y, beam_y + 38]` on BOTH sides!
            assert!(p_ct >= p_by && p_cb <= p_by + 38 && p_ct < p_cb);
            assert!(o_cb >= o_by && o_ct <= o_by + 38 && o_ct > o_cb);
            // Exact 180° point-symmetry across `PLAYMAT_HEIGHT`.
            assert_eq!(p_by + (o_by + 38), PLAYMAT_HEIGHT);
            assert_eq!(p_cb + o_cb, PLAYMAT_HEIGHT);
            assert_eq!(p_ct + o_ct, PLAYMAT_HEIGHT);

            // Compiled Gameciel, the Sea Turtle Kaiju produces an Opponent-side Tribute arc.
            let gameciel = ygo_psct_core::compile_card_text(
                "You can Special Summon this card (from your hand) to your opponent's field in Attack Position, by Tributing 1 monster they control.",
                Some(CardType::MONSTER | CardType::EFFECT),
                None,
            );
            let g_steps: Vec<VisualStep> =
                gameciel.all_visual_steps().into_iter().cloned().collect();
            let g_trib = g_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Tribute))
                .expect("Gameciel Tribute step");
            let g_ov = build_board_overlays(std::slice::from_ref(g_trib));
            assert!(g_ov
                .arcs
                .iter()
                .any(|a| a.kind == TransitionVisualKind::Tribute
                    && a.src_side == BoardSide::Opponent));
        }

        // 5B. Defect 5B: Fanned cross-zone Xyz Attach/Detach (`port_totals[MonsterZone] >= 2`) reserves the
        // actual resolved non-center `XyzStackVisual` slot rect rather than hardcoding `PLAYMAT_CENTER_X`.
        {
            let step_a = make_step(
                StepTiming::Resolution,
                ActionKind::Move,
                Some(MoveReason::SpecialSummon),
                vec![DuelZone::GY],
                Some(DuelZone::MonsterZone),
                CountSpec::Exact(1),
            );

            let step_attach = make_step(
                StepTiming::Resolution,
                ActionKind::Move,
                Some(MoveReason::Attach),
                vec![DuelZone::GY],
                Some(DuelZone::XyzMaterial),
                CountSpec::Exact(1),
            );

            let ov = build_board_overlays(&[step_a, step_attach]);
            assert_eq!(ov.xyz_stacks.len(), 1);
            let stack = &ov.xyz_stacks[0];
            assert_ne!(
                stack.cx, PLAYMAT_CENTER_X,
                "Fanned cross-zone Attach with port_totals[MZ] >= 2 must sit on a non-center MonsterZone slot"
            );
            let stack_rect = BadgeRect::from_center(stack.cx, stack.cy, 56, 72);
            for arc in &ov.arcs {
                if arc.show_badge && !arc.badge_text.is_empty() {
                    let badge_r = BadgeRect::from_center(arc.badge_x, arc.badge_y, arc.badge_w, 18);
                    assert!(
                        !badge_r.intersects(&stack_rect, 0),
                        "Arc badge {:?} ({badge_r:?}) collided with fanned XyzStackVisual at {stack_rect:?}",
                        arc.badge_text
                    );
                }
            }
        }
    }

    #[test]
    fn ticket3_facedown_banish_flip_and_smil_warp_never_share_same_g_element() {
        use dioxus::core::{AttributeValue, DynamicNode, TemplateAttribute, TemplateNode, VNode};

        #[derive(Default)]
        struct FlyingTokenAudit {
            has_flip_g: bool,
            has_animate_transform: bool,
            flip_and_warp_same_g: bool,
            animate_transform_wraps_flip_g: bool,
        }

        fn vnode_has_direct_animate_transform(vnode: &VNode, node: &TemplateNode) -> bool {
            let TemplateNode::Element { children, .. } = node else {
                return false;
            };
            children.iter().any(|child| match child {
                TemplateNode::Element { tag, .. } => *tag == "animateTransform",
                TemplateNode::Dynamic { id } => match &vnode.dynamic_nodes[*id] {
                    DynamicNode::Fragment(nodes) => nodes.iter().any(|sub| {
                        sub.template
                            .roots
                            .iter()
                            .any(|r| matches!(r, TemplateNode::Element { tag, .. } if *tag == "animateTransform"))
                    }),
                    _ => false,
                },
                _ => false,
            })
        }

        fn element_has_class(vnode: &VNode, attrs: &[TemplateAttribute], needle: &str) -> bool {
            attrs.iter().any(|attr| match attr {
                TemplateAttribute::Static { name, value, .. } => {
                    *name == "class" && value.split_whitespace().any(|tok| tok == needle)
                }
                TemplateAttribute::Dynamic { id } => vnode.dynamic_attrs[*id].iter().any(|da| {
                    da.name == "class"
                        && matches!(
                            &da.value,
                            AttributeValue::Text(t) if t.split_whitespace().any(|tok| tok == needle)
                        )
                }),
            })
        }

        fn audit_node(
            vnode: &VNode,
            node: &TemplateNode,
            ancestor_has_animate_transform: bool,
            out: &mut FlyingTokenAudit,
        ) {
            match node {
                TemplateNode::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => {
                    if *tag == "animateTransform" {
                        out.has_animate_transform = true;
                    }
                    let is_flip_g =
                        *tag == "g" && element_has_class(vnode, attrs, "duel-anim-flight-flip");
                    let has_direct_warp =
                        *tag == "g" && vnode_has_direct_animate_transform(vnode, node);
                    if is_flip_g {
                        out.has_flip_g = true;
                        if has_direct_warp {
                            out.flip_and_warp_same_g = true;
                        }
                        if ancestor_has_animate_transform {
                            out.animate_transform_wraps_flip_g = true;
                        }
                    }
                    let next_ancestor_warp = ancestor_has_animate_transform || has_direct_warp;
                    for child in *children {
                        audit_node(vnode, child, next_ancestor_warp, out);
                    }
                }
                TemplateNode::Dynamic { id } => {
                    if let DynamicNode::Fragment(nodes) = &vnode.dynamic_nodes[*id] {
                        for sub in nodes {
                            for root in sub.template.roots {
                                audit_node(sub, root, ancestor_has_animate_transform, out);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Pot of Desires (35261759) Step 1: non-wipe face-down Banish from Deck -> Banished.
        let desires = ygo_psct_core::compile_card_text(
            "Banish 10 cards from the top of your Deck, face-down; draw 2 cards. You can only activate 1 \"Pot of Desires\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let desires_steps: Vec<VisualStep> =
            desires.all_visual_steps().into_iter().cloned().collect();
        let banish_fd = desires_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish) && s.is_face_down)
            .expect("Pot of Desires face-down banish step");
        let ov = build_board_overlays(std::slice::from_ref(banish_fd));
        assert_eq!(ov.arcs.len(), 1);
        assert!(ov.arcs[0].is_face_down);
        assert_eq!(ov.arcs[0].kind, TransitionVisualKind::Banish);

        let rendered = render_flying_card_token_svg(&ov.arcs[0])
            .expect("render_flying_card_token_svg must return a VNode");
        let mut audit = FlyingTokenAudit::default();
        for root in rendered.template.roots {
            audit_node(&rendered, root, false, &mut audit);
        }
        assert!(
            audit.has_flip_g,
            "Face-down Banish must render an inner `<g class=\"duel-anim-flight-flip\">`"
        );
        assert!(
            audit.has_animate_transform,
            "Face-down Banish must render a SMIL `<animateTransform type=\"scale\">` warp"
        );
        assert!(
            !audit.flip_and_warp_same_g,
            "CSS `.duel-anim-flight-flip` and SMIL `<animateTransform>` must NOT be placed on the same `<g>` element"
        );
        assert!(
            audit.animate_transform_wraps_flip_g,
            "Outer `<g>` carrying SMIL `<animateTransform>` must wrap inner `<g class=\"duel-anim-flight-flip\">`"
        );

        // Also verify face-down BanishTemp follows the exact same nested `<g>` composition.
        let mut temp_fd = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Banish),
            vec![DuelZone::Hand],
            Some(DuelZone::Banished),
            CountSpec::Exact(1),
        );
        temp_fd.is_face_down = true;
        temp_fd.sub_detail = SubActionDetail::TemporaryBanishUntilEndPhase;
        let temp_ov = build_board_overlays(&[temp_fd]);
        let temp_rendered = render_flying_card_token_svg(&temp_ov.arcs[0])
            .expect("render_flying_card_token_svg must return a VNode for BanishTemp");
        let mut temp_audit = FlyingTokenAudit::default();
        for root in temp_rendered.template.roots {
            audit_node(&temp_rendered, root, false, &mut temp_audit);
        }
        assert!(temp_audit.has_flip_g);
        assert!(temp_audit.has_animate_transform);
        assert!(!temp_audit.flip_and_warp_same_g);
        assert!(temp_audit.animate_transform_wraps_flip_g);
    }

    #[test]
    fn ticket3_multi_source_xyz_attach_converges_onto_single_stack() {
        // Divine Arsenal AA-ZEUS - Sky Thunder (90448279) Step 4:
        // "Attach 1 card from your hand, Deck, or Extra Deck to this card as material."
        let zeus = ygo_psct_core::compile_card_text(
            "2 Level 12 monsters\nOnce per turn, if an Xyz Monster battled this turn, you can also Xyz Summon \"Divine Arsenal AA-ZEUS - Sky Thunder\" by using 1 Xyz Monster you control as material. (Transfer its materials to this card.) (Quick Effect): You can detach 2 materials from this card; send all other cards from the field to the GY. Once per turn, if another card(s) you control is destroyed by battle or an opponent's card effect: You can attach 1 card from your hand, Deck, or Extra Deck to this card as material.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let zeus_steps: Vec<VisualStep> = zeus.all_visual_steps().into_iter().cloned().collect();
        let attach_step = zeus_steps
            .iter()
            .find(|s| {
                (s.move_reason == Some(MoveReason::Attach)
                    || s.to_zone == Some(DuelZone::XyzMaterial))
                    && s.from_zones.len() >= 3
            })
            .expect("Divine Arsenal AA-ZEUS multi-source XyzAttach step");

        let ov = build_board_overlays(std::slice::from_ref(attach_step));
        assert_eq!(
            ov.xyz_stacks.len(),
            1,
            "AA-ZEUS Step 4 must render exactly 1 deduplicated XyzStackVisual, got {}",
            ov.xyz_stacks.len()
        );
        assert!(
            ov.arcs.len() >= 3,
            "AA-ZEUS Step 4 must emit attach arcs from Hand, Deck, and Extra Deck"
        );
        let expected_stack_x = PLAYER_5SLOT_X[2];
        let expected_stack_y = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone).slot_cy;
        assert_eq!(
            (ov.xyz_stacks[0].cx, ov.xyz_stacks[0].cy),
            (expected_stack_x, expected_stack_y),
            "Solo multi-source XyzAttach must anchor at Player center MMZ slot"
        );
        let expected_dst = (ov.arcs[0].dst_x, ov.arcs[0].dst_y);
        assert_eq!(expected_dst, (expected_stack_x, expected_stack_y + 14));
        for arc in &ov.arcs {
            assert_eq!(arc.kind, TransitionVisualKind::XyzAttach);
            assert_eq!(
                (arc.dst_x, arc.dst_y),
                expected_dst,
                "All candidate source attach arcs must converge to the exact same (dst_x, dst_y)"
            );
        }
        let stack_rect = BadgeRect::from_center(expected_stack_x, expected_stack_y, 56, 72);
        for arc in &ov.arcs {
            if arc.show_badge && !arc.badge_text.is_empty() {
                let badge_r = BadgeRect::from_center(arc.badge_x, arc.badge_y, arc.badge_w, 18);
                assert!(
                    !badge_r.intersects(&stack_rect, 0),
                    "AA-ZEUS Step 4 badge {:?} ({badge_r:?}) collided with XyzStackVisual ({stack_rect:?})",
                    arc.badge_text
                );
                assert!(
                    badge_r.x >= 2
                        && badge_r.x + badge_r.w <= PLAYMAT_WIDTH - 2
                        && badge_r.y >= 2
                        && badge_r.y + badge_r.h <= PLAYMAT_HEIGHT - 2,
                    "AA-ZEUS Step 4 badge {:?} ({badge_r:?}) escaped playmat bounds",
                    arc.badge_text
                );
            }
        }

        // Verify exact 180° mirror for Opponent-side multi-source XyzAttach.
        let mut opp_attach = attach_step.clone();
        opp_attach.affected_controller = TargetController::OpponentControl;
        opp_attach.to_controller = TargetController::OpponentControl;
        let opp_ov = build_board_overlays(&[opp_attach]);
        assert_eq!(opp_ov.xyz_stacks.len(), 1);
        let opp_stack_x = PLAYMAT_WIDTH - PLAYER_5SLOT_X[2];
        let opp_stack_y = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone).slot_cy;
        assert_eq!(
            (opp_ov.xyz_stacks[0].cx, opp_ov.xyz_stacks[0].cy),
            (opp_stack_x, opp_stack_y)
        );
        for arc in &opp_ov.arcs {
            assert_eq!((arc.dst_x, arc.dst_y), (opp_stack_x, opp_stack_y - 14));
        }

        // Mixed same-zone (MonsterZone) + cross-zone (GY) XyzAttach in one step also converges onto 1 stack.
        let mixed_attach = make_step(
            StepTiming::Resolution,
            ActionKind::Move,
            Some(MoveReason::Attach),
            vec![DuelZone::MonsterZone, DuelZone::GY],
            Some(DuelZone::XyzMaterial),
            CountSpec::Exact(1),
        );
        let mixed_ov = build_board_overlays(&[mixed_attach]);
        assert_eq!(mixed_ov.xyz_stacks.len(), 1);
        assert_eq!(mixed_ov.arcs.len(), 2);
        assert_eq!(
            (mixed_ov.arcs[0].dst_x, mixed_ov.arcs[0].dst_y),
            (mixed_ov.arcs[1].dst_x, mixed_ov.arcs[1].dst_y)
        );
    }

    #[test]
    fn ticket4_aura_badge_layer_renders_after_lp_overlay_layer_in_svg_tree() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Attribute, CardData, Race};

        #[derive(Props, Clone)]
        struct BoardZOrderHarnessProps {
            visual_steps: Rc<[VisualStep]>,
            card_type: CardType,
            document: Rc<CardDocument>,
            gist: Rc<CardGist>,
        }
        impl PartialEq for BoardZOrderHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.visual_steps, &other.visual_steps)
                    && self.card_type == other.card_type
            }
        }

        #[component]
        fn BoardZOrderHarness(props: BoardZOrderHarnessProps) -> Element {
            let active_step_idx = use_signal(|| Some(0usize));
            let active_step_range = use_signal(|| (0usize, 1usize));
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let is_playing = use_signal(|| false);
            rsx! {
                DuelBoardView {
                    visual_steps: props.visual_steps,
                    active_step_idx,
                    active_step_range,
                    active_query,
                    is_playing,
                    card_id: 269012,
                    card_name: "Mound of the Bound Creator".to_string(),
                    card_type: Some(props.card_type),
                    document: Some(props.document),
                    gist: Some(props.gist),
                }
            }
        }

        // Mound of the Bound Creator (#269012): Step 1 renders BOTH an LP Burn Damage trajectory
        // (`#board-lp-overlay-layer`) AND protection shield badges (`#board-aura-badge-layer`).
        let ct = CardType::SPELL | CardType::FIELD;
        let desc = "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage. When this card on the field is destroyed by card effect and sent to the GY: You can add 1 DIVINE monster from your Deck to your hand.";
        let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let card = CardData {
            id: 269012,
            alias: 0,
            conditional_alias: None,
            name: "Mound of the Bound Creator".to_string(),
            card_type: ct,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let gist = extract_card_gist(&card, &doc, &steps);

        let mut vdom = VirtualDom::new_with_props(
            BoardZOrderHarness,
            BoardZOrderHarnessProps {
                visual_steps: Rc::from(steps),
                card_type: ct,
                document: Rc::new(doc),
                gist: Rc::new(gist),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let id_order: Vec<String> = dom
            .find_by_attr(0, "id", None)
            .into_iter()
            .filter_map(|nid| dom.attr(nid, "id").map(str::to_string))
            .collect();

        let lp_idx = id_order
            .iter()
            .position(|id| id == "board-lp-overlay-layer")
            .expect("Mound of the Bound Creator Step 1 must render #board-lp-overlay-layer");
        let aura_badge_idx = id_order
            .iter()
            .position(|id| id == "board-aura-badge-layer")
            .expect("Mound of the Bound Creator Step 1 must render #board-aura-badge-layer");
        assert!(
            aura_badge_idx > lp_idx,
            "#board-aura-badge-layer (pos {aura_badge_idx}) must render AFTER #board-lp-overlay-layer (pos {lp_idx}) so LP beams/projectiles never occlude aura badge text"
        );
    }

    #[test]
    fn ticket4_crazy_box_self_lock_badge_stays_inside_player_monster_zone() {
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Attribute, CardData, Race};

        // Number 85: Crazy Box (#42421606):
        // "This card cannot attack. Once per turn: You can detach 1 Xyz Material from this card; roll a six-sided die and apply the result."
        let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let desc = "2 Level 4 monsters\nThis card cannot attack. Once per turn: You can detach 1 Xyz Material from this card; roll a six-sided die and apply the result.\n1: Halve your Life Points.\n2: Draw 1 card.\n3: Your opponent discards 1 card.\n4: Negate the effects of 1 face-up card on the field until the end of this turn.\n5: Destroy 1 card on the field.\n6: Destroy this card.";
        let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        assert!(
            steps.len() >= 2,
            "Number 85: Crazy Box must compile multiple visual steps, got {}",
            steps.len()
        );
        let card = CardData {
            id: 42421606,
            alias: 0,
            conditional_alias: None,
            name: "Number 85: Crazy Box".to_string(),
            card_type: ct,
            atk: 3000,
            def: 300,
            level: 4,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let gist = extract_card_gist(&card, &doc, &steps);
        let card_has_xyz = is_xyz_material_active(&steps);
        assert!(
            card_has_xyz,
            "Number 85: Crazy Box must detect active Xyz Material across the card"
        );
        let player_mz_interior = BadgeRect::new(
            PLAYER_MONSTER_SPEC.x,
            PLAYER_MONSTER_SPEC.slot_body_y,
            PLAYER_MONSTER_SPEC.w,
            PLAYER_MONSTER_SPEC.slot_body_h,
        );
        let player_st_rect = BadgeRect::new(
            PLAYER_ST_SPEC.x,
            PLAYER_ST_SPEC.y,
            PLAYER_ST_SPEC.w,
            PLAYER_ST_SPEC.h,
        );

        for step_idx in 0..steps.len() {
            let aura_state =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (step_idx, 1));
            let prior_slice = &steps[..step_idx];
            let active_slice = &steps[step_idx..=step_idx];
            let chain_flags = resolve_chain_link_step_flags(prior_slice, active_slice);
            let ov = build_board_overlays_with_context_and_flags(
                prior_slice,
                active_slice,
                &chain_flags,
                OverlayBuildContext {
                    range_start: step_idx,
                    pendulum_step_count: 0,
                    card_type: Some(ct),
                    effect_step_starts: &[],
                    has_xyz_material: card_has_xyz,
                    aura_state: Some(&aura_state),
                },
            );
            assert!(
                !ov.xyz_stacks.is_empty(),
                "Number 85: Crazy Box step {step_idx} must render an Xyz Overlay stack"
            );

            let self_lock = ov
                .aura_overlays
                .locks
                .iter()
                .find(|lk| {
                    lk.is_self_lock
                        && lk.side == BoardSide::Player
                        && lk.zone == DuelZone::MonsterZone
                        && lk.show_badge
                })
                .unwrap_or_else(|| {
                    panic!(
                        "Number 85: Crazy Box step {step_idx} must lay out a Player MonsterZone SELF LOCK badge"
                    )
                });

            let badge_rect =
                BadgeRect::from_center(self_lock.badge_x, self_lock.badge_y, self_lock.badge_w, 18);
            assert!(
                badge_rect.x >= player_mz_interior.x
                    && badge_rect.x + badge_rect.w <= player_mz_interior.x + player_mz_interior.w
                    && badge_rect.y >= player_mz_interior.y
                    && badge_rect.y + badge_rect.h <= player_mz_interior.y + player_mz_interior.h,
                "Crazy Box step {step_idx} SELF LOCK badge ({badge_rect:?}) escaped PLAYER_MONSTER_SPEC interior ({player_mz_interior:?})"
            );
            assert!(
                !badge_rect.intersects(&player_st_rect, 0),
                "Crazy Box step {step_idx} SELF LOCK badge ({badge_rect:?}) illegally intersected PLAYER_ST_SPEC ({player_st_rect:?})"
            );
            for stack in &ov.xyz_stacks {
                let stack_rect = BadgeRect::from_center(stack.cx, stack.cy, 56, 72);
                assert!(
                    !badge_rect.intersects(&stack_rect, 0),
                    "Crazy Box step {step_idx} SELF LOCK badge ({badge_rect:?}) overlapped Xyz Overlay stack ({stack_rect:?})"
                );
            }
        }
    }

    #[test]
    fn ticket4_xyz_fallback_stack_never_overlaps_aura_badges() {
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Attribute, CardData, Race};

        let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;

        let collect_aura_badge_rects =
            |ov: &BoardOverlayGeometry| -> Vec<(&'static str, BadgeRect)> {
                let mut out = Vec::new();
                for sh in &ov.aura_overlays.shields {
                    if sh.show_badge {
                        out.push((
                            sh.badge_text,
                            BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                        ));
                    }
                }
                for lk in &ov.aura_overlays.locks {
                    if lk.show_badge {
                        out.push((
                            lk.badge_text,
                            BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                        ));
                    }
                }
                for rd in &ov.aura_overlays.redirects {
                    if rd.show_badge {
                        out.push((
                            rd.badge_text,
                            BadgeRect::from_center(rd.badge_x, rd.badge_y, rd.badge_w, 18),
                        ));
                    }
                }
                for rm in &ov.aura_overlays.rule_modifiers {
                    out.push((
                        rm.badge_text,
                        BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                    ));
                }
                out
            };

        let cards: [(&str, u32, &str); 3] = [
            (
                "Kashtira Shangri-Ira",
                73542331,
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
            ),
            (
                "Number 41: Bagooska the Terribly Tired Tapir",
                90590303,
                "2 Level 4 monsters\nOnce per turn, during your Standby Phase, detach 1 material from this card. If you cannot, destroy it. This Attack Position card cannot be destroyed by your opponent's card effects. Your opponent cannot target this Attack Position card with card effects. While this card is in face-up Defense Position, change all face-up monsters on the field to Defense Position, also negate the activated effects of monsters that were in Defense Position when that effect was activated.",
            ),
            (
                "Dingirsu, the Orcust of the Evening Star",
                93854893,
                "2 Level 8 monsters\nYou can only Special Summon \"Dingirsu, the Orcust of the Evening Star(s)\" once per turn. You can also Xyz Summon this card by using an \"Orcust\" Link Monster you control as material. If a card(s) you control would be destroyed by battle or card effect, you can detach 1 material from this card instead. If this card is Special Summoned: You can activate 1 of these effects;\n● Send 1 card your opponent controls to the GY.\n● Attach 1 of your banished Machine monsters to this card as material.",
            ),
        ];

        for (name, id, desc) in cards {
            let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(!steps.is_empty(), "{name} must compile visual steps");
            let card = CardData {
                id,
                alias: 0,
                conditional_alias: None,
                name: name.to_string(),
                card_type: ct,
                atk: 2500,
                def: 2000,
                level: 7,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: desc.to_string(),
                art: None,
                release_date: 0,
            };
            let gist = extract_card_gist(&card, &doc, &steps);
            let card_has_xyz = is_xyz_material_active(&steps);
            assert!(card_has_xyz, "{name} must detect active Xyz Material");

            for step_idx in 0..steps.len() {
                let aura_state = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                let prior_slice = &steps[..step_idx];
                let active_slice = &steps[step_idx..=step_idx];
                let chain_flags = resolve_chain_link_step_flags(prior_slice, active_slice);
                let ov = build_board_overlays_with_context_and_flags(
                    prior_slice,
                    active_slice,
                    &chain_flags,
                    OverlayBuildContext {
                        range_start: step_idx,
                        pendulum_step_count: 0,
                        card_type: Some(ct),
                        effect_step_starts: &[],
                        has_xyz_material: card_has_xyz,
                        aura_state: Some(&aura_state),
                    },
                );
                assert!(
                    !ov.xyz_stacks.is_empty(),
                    "{name} step {step_idx} must render an Xyz Overlay stack"
                );
                let aura_badges = collect_aura_badge_rects(&ov);
                if name == "Kashtira Shangri-Ira" && step_idx == 0 {
                    assert!(
                        aura_badges.len() >= 2,
                        "Kashtira Shangri-Ira Step 1 must render DESTROY REPLACE and ZONE LOCKED badges, got {aura_badges:?}"
                    );
                }
                for stack in &ov.xyz_stacks {
                    let stack_rect = BadgeRect::from_center(stack.cx, stack.cy, 56, 72);
                    for &(label, badge_rect) in &aura_badges {
                        assert!(
                            !badge_rect.intersects(&stack_rect, 0),
                            "{name} step {step_idx} aura badge {label:?} ({badge_rect:?}) overlapped Xyz Overlay stack ({stack_rect:?})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn ticket4_lock_padlocks_and_origin_beacons_clear_all_floating_step_and_aura_badges() {
        use crate::components::duel_board_aura::{
            lock_padlock_center, locked_slot_xs, AuraFloodgateKind, AuraRuleModifierKind,
        };
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{Attribute, CardData, Race};

        let cards: [(&str, u32, CardType, &str); 6] = [
            (
                "Artifact Lancea",
                34267821,
                CardType::MONSTER | CardType::EFFECT,
                "You can Set this card from your hand to your Spell & Trap Zone as a Spell. During your opponent's turn, if this Set card in the Spell & Trap Zone is destroyed and sent to your GY: Special Summon it. During your opponent's turn (Quick Effect): You can Tribute this card from your hand or face-up field; neither player can banish cards for the rest of this turn.",
            ),
            (
                "S:P Little Knight",
                29301450,
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.",
            ),
            (
                "Mystic Mine",
                76375976,
                CardType::SPELL | CardType::FIELD,
                "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
            ),
            (
                "Vanity's Emptiness",
                5851097,
                CardType::TRAP | CardType::CONTINUOUS,
                "Neither player can Special Summon monsters. If a card is sent from the Deck or the field to your Graveyard: Destroy this card.",
            ),
            (
                "Kashtira Shangri-Ira",
                73542331,
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
            ),
            (
                "Infinite Impermanence",
                10045474,
                CardType::TRAP,
                "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
            ),
        ];

        for (name, id, ct, desc) in cards {
            let doc = ygo_psct_core::compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(!steps.is_empty(), "{name} must compile visual steps");
            let card = CardData {
                id,
                alias: 0,
                conditional_alias: None,
                name: name.to_string(),
                card_type: ct,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: desc.to_string(),
                art: None,
                release_date: 0,
            };
            let gist = extract_card_gist(&card, &doc, &steps);
            let card_has_xyz = is_xyz_material_active(&steps);

            for step_idx in 0..steps.len() {
                let aura_state = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                let prior_slice = &steps[..step_idx];
                let active_slice = &steps[step_idx..=step_idx];
                let chain_flags = resolve_chain_link_step_flags(prior_slice, active_slice);
                let ov = build_board_overlays_with_context_and_flags(
                    prior_slice,
                    active_slice,
                    &chain_flags,
                    OverlayBuildContext {
                        range_start: step_idx,
                        pendulum_step_count: 0,
                        card_type: Some(ct),
                        effect_step_starts: &[],
                        has_xyz_material: card_has_xyz,
                        aura_state: if aura_state.is_empty() {
                            None
                        } else {
                            Some(&aura_state)
                        },
                    },
                );

                // Collect every floating badge emitted across step transitions, pulses, LP beams, and auras.
                let mut floating_badges: Vec<(String, BadgeRect)> = Vec::new();
                for arc in &ov.arcs {
                    if arc.show_badge {
                        floating_badges.push((
                            format!("arc({})", arc.badge_text),
                            BadgeRect::from_center(arc.badge_x, arc.badge_y, arc.badge_w, 18),
                        ));
                    }
                }
                for pulse in &ov.pulses {
                    floating_badges.push((
                        format!("pulse({})", pulse.badge_text),
                        BadgeRect::from_center(pulse.badge_x, pulse.badge_y, pulse.badge_w, 18),
                    ));
                }
                for lp in &ov.lp_trajectories {
                    floating_badges.push((
                        format!("lp({})", lp.badge_text),
                        BadgeRect::from_center(lp.badge_x, lp.badge_y, lp.badge_w, 18),
                    ));
                }
                for sh in ov.aura_overlays.shields.iter().filter(|s| s.show_badge) {
                    floating_badges.push((
                        format!("shield({})", sh.badge_text),
                        BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                    ));
                }
                for lk in ov.aura_overlays.locks.iter().filter(|l| l.show_badge) {
                    floating_badges.push((
                        format!("lock({})", lk.badge_text),
                        BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                    ));
                }
                for rd in ov.aura_overlays.redirects.iter().filter(|r| r.show_badge) {
                    floating_badges.push((
                        format!("redirect({})", rd.badge_text),
                        BadgeRect::from_center(rd.badge_x, rd.badge_y, rd.badge_w, 18),
                    ));
                }
                for rm in &ov.aura_overlays.rule_modifiers {
                    if rm.kind != AuraRuleModifierKind::Unrespondable {
                        floating_badges.push((
                            format!("rule({})", rm.badge_text),
                            BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                        ));
                    }
                }
                for ob in ov
                    .aura_overlays
                    .origin_beacons
                    .iter()
                    .filter(|o| o.show_badge)
                {
                    floating_badges.push((
                        format!("origin({})", ob.badge_text),
                        BadgeRect::from_center(ob.badge_x, ob.badge_y, ob.badge_w, 18),
                    ));
                }

                // Collect every lock padlock medallion rect (corner + ZoneLock central slots).
                let mut vfx_emblems: Vec<(String, BadgeRect)> = Vec::new();
                for lk in &ov.aura_overlays.locks {
                    if lk.kind == AuraFloodgateKind::ZoneLock {
                        let spec = board_zone_spec(lk.side, lk.zone);
                        let slots = if lk.locked_slots.is_empty() {
                            locked_slot_xs(lk.side, 1)
                        } else {
                            lk.locked_slots.clone()
                        };
                        for sx in slots {
                            vfx_emblems.push((
                                format!("{}@slot({sx})", lk.key),
                                BadgeRect::from_center(sx, spec.slot_cy, 22, 22),
                            ));
                        }
                    } else {
                        let (px, py) = lock_padlock_center(lk.side, lk.zone);
                        vfx_emblems.push((
                            format!("{}@padlock({px},{py})", lk.key),
                            BadgeRect::from_center(px, py, 22, 22),
                        ));
                    }
                }
                // Collect every origin beacon core diamond rect.
                for ob in &ov.aura_overlays.origin_beacons {
                    vfx_emblems.push((
                        format!("{}@core({},{})", ob.key, ob.cx, ob.cy),
                        BadgeRect::from_center(ob.cx, ob.cy, 18, 18),
                    ));
                }

                for (badge_label, badge_rect) in &floating_badges {
                    for (emblem_label, emblem_rect) in &vfx_emblems {
                        assert!(
                            !badge_rect.intersects(emblem_rect, 0),
                            "{name} step {step_idx}: floating badge {badge_label:?} ({badge_rect:?}) overlapped {emblem_label:?} ({emblem_rect:?})"
                        );
                    }
                }
            }
        }
    }
}
