use crate::components::psct_inspector::{deck_zone_scope_for_visual_step, AnnotatedTextSliceView};
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::types::{AffectedItemClass, ConjunctionKind, TargetController};
use ygo_psct_core::visualizer::{
    build_conjunction_playback_frames, ActionKind, CountSpec, DuelZone, MoveReason, StepTiming,
    SubActionDetail, VisualStep,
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
            if is_explicit_field_spell_zone_step(step) {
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
            } else if step.item_class == AffectedItemClass::Monster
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
                    && step.move_reason != Some(MoveReason::Set))
            {
                &[DuelZone::MonsterZone]
            } else if step.item_class == AffectedItemClass::SpellTrap
                || matches!(
                    step.sub_detail,
                    SubActionDetail::PlaceInFieldZone
                        | SubActionDetail::PlaceInSpellTrapZone
                        | SubActionDetail::PlaceInPendulumZone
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
        if src_sides.len() == 2 && dst_sides.len() == 2 {
            for &side in src_sides {
                for &mapped_tz in mapped_tzs {
                    let dst_key = BoardZoneKey::new(side, mapped_tz);
                    for &fz in base_from {
                        for &mapped_fz in expand_step_board_zones(step, fz, false) {
                            let src_key = BoardZoneKey::new(side, mapped_fz);
                            if src_key != dst_key && !transitions.contains(&(src_key, dst_key)) {
                                transitions.push((src_key, dst_key));
                            }
                        }
                    }
                }
            }
        } else {
            for &src_key in &sources {
                for &dst_key in &destinations {
                    if src_key != dst_key && !transitions.contains(&(src_key, dst_key)) {
                        transitions.push((src_key, dst_key));
                    }
                }
            }
        }
    }
    let destination = destinations.first().copied();
    StepZoneRoute {
        sources,
        destination,
        destinations,
        transitions,
    }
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

fn in_place_role_badge(step: &VisualStep) -> Option<String> {
    let label = match step.action {
        ActionKind::Target => "TARGET",
        ActionKind::Negate => "NEGATE",
        ActionKind::ChangeStat => "ATK/DEF",
        ActionKind::ChangeLevelRankScale => "LV/RK",
        ActionKind::ChangePosition => "POS",
        ActionKind::CounterAction => "COUNTER",
        ActionKind::RevealOrLook => "REVEAL",
        ActionKind::CopyOrChangeProperty => {
            if step.sub_detail == SubActionDetail::MaterialExtension {
                "MAT"
            } else {
                "EFFECT"
            }
        }
        ActionKind::BattleModifier => "BATTLE",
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
) -> String {
    let verb = step_action_verb(step);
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
    let mut states: HashMap<BoardZoneKey, ZoneActiveState> = HashMap::new();

    for (step, &is_chain_link) in steps.iter().zip(chain_flags.iter()) {
        if step.timing == StepTiming::Condition {
            continue;
        }

        let route = resolve_step_zone_route(step);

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
            let role_badge = in_place_role_badge(step);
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
struct ArcTransition {
    key: String,
    #[cfg(test)]
    src_x: i32,
    #[cfg(test)]
    src_y: i32,
    #[cfg(test)]
    dst_x: i32,
    #[cfg(test)]
    dst_y: i32,
    d_path: String,
    stroke_color: &'static str,
    marker_url: &'static str,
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
    cx: i32,
    cy: i32,
    leader_y: i32,
    is_chain_link: bool,
    badge_x: i32,
    badge_y: i32,
    badge_w: i32,
    stroke_color: &'static str,
    badge_text: String,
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
) -> StepAnchorSlots {
    let mut port_totals = [0usize; 16];
    let mut prior_step_anchors: [Option<usize>; 16] = [None; 16];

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
            for &(src_k, dst_k) in &route.transitions {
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
                let dst_slot = port_totals[dst_zi];
                port_totals[dst_zi] += 1;
                step_anchors[dst_zi] = Some(dst_slot);

                transition_slots.push((src_slot, dst_slot));
            }
        } else {
            for &src_k in &route.sources {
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

fn build_playmat_badge_obstacles(chain_link_active: bool) -> ([BadgeRect; 24], usize) {
    // 1. Center-corridor side indicator (`▲ OPPONENT` / `▼ YOU`), shared EMZ slots, and optional Chain Link node
    // 2. Every visible zone's rim header strip (protects all titles, subtitles, and corner delta pills)
    let mut obstacles = [BadgeRect::new(0, 0, 0, 0); 24];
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
    for spec in BOARD_ZONE_SPECS.iter() {
        obstacles[obs_len] = BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h);
        obs_len += 1;
    }
    (obstacles, obs_len)
}

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, PartialEq)]
struct BoardOverlayGeometry {
    arcs: Vec<ArcTransition>,
    pulses: Vec<PulseIndicator>,
    chain_link_active: bool,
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
    build_board_overlays_with_flags(prior_steps, active_slice, &chain_flags)
}

fn build_board_overlays_with_flags(
    prior_steps: &[VisualStep],
    active_slice: &[VisualStep],
    chain_flags: &[bool],
) -> BoardOverlayGeometry {
    let step_routes: Vec<StepZoneRoute> =
        active_slice.iter().map(resolve_step_zone_route).collect();
    let chain_link_active = chain_flags.iter().any(|&f| f);
    let anchor_slots = resolve_step_anchor_slots(active_slice, &step_routes, chain_flags);
    let (obstacles, obs_len) = build_playmat_badge_obstacles(chain_link_active);
    let obs_slice = &obstacles[..obs_len];

    let mut placed_badges: Vec<BadgeRect> =
        Vec::with_capacity(anchor_slots.pulse_slots.len() + active_slice.len() + 1);

    // Pre-reserve every physical-zone pulse circle bounding box so neither sibling pulse badges
    // nor co-located arc badges overlap any pulsing circle on the playmat.
    let mut pre_pulse_cursor = 0usize;
    for (route, &is_chain_link) in step_routes.iter().zip(chain_flags.iter()) {
        if !is_chain_link && route.transitions.is_empty() {
            for &src_key in &route.sources {
                let slot_idx = anchor_slots.pulse_slots[pre_pulse_cursor];
                pre_pulse_cursor += 1;
                let total =
                    anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                let (cx, cy) = resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                let circle_rect = BadgeRect::from_center(cx, cy, 40, 36);
                if !placed_badges.contains(&circle_rect) {
                    placed_badges.push(circle_rect);
                }
            }
        }
    }

    let mut arcs: Vec<ArcTransition> = Vec::with_capacity(anchor_slots.transition_slots.len());
    let mut pulses: Vec<PulseIndicator> =
        Vec::with_capacity(anchor_slots.pulse_slots.len() + usize::from(chain_link_active));
    let mut trans_cursor = 0usize;
    let mut pulse_cursor = 0usize;

    for (step_offset, ((step, route), &is_chain_link)) in active_slice
        .iter()
        .zip(step_routes.iter())
        .zip(chain_flags.iter())
        .enumerate()
    {
        let is_cost_or_target = matches!(step.timing, StepTiming::Cost | StepTiming::Target);
        let stroke_color = if is_cost_or_target {
            "#F59E0B"
        } else {
            "#38BDF8"
        };
        let marker_url = if is_cost_or_target {
            "url(#arrow-cost)"
        } else {
            "url(#arrow-effect)"
        };
        let prev_causal = causal_predecessor_for_step(prior_steps, active_slice, step_offset);
        let is_disjunctive = !is_chain_link && is_step_disjunctive_multi_source(step, route);
        let badge_text = format_step_overlay_badge(step, prev_causal, is_disjunctive);
        let badge_w = compute_floating_badge_width(&badge_text);
        let mut badge_text_opt = Some(badge_text);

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
                        #[cfg(test)]
                        src_x,
                        #[cfg(test)]
                        src_y,
                        #[cfg(test)]
                        dst_x,
                        #[cfg(test)]
                        dst_y,
                        d_path,
                        stroke_color,
                        marker_url,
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
                pulses.push(PulseIndicator {
                    key: format!("pulse-{step_offset}-cl"),
                    cx: src_x,
                    cy: src_y,
                    leader_y,
                    is_chain_link: true,
                    badge_x,
                    badge_y,
                    badge_w,
                    stroke_color,
                    badge_text: badge_text_opt.take().unwrap_or_default(),
                });
            }
            continue;
        }

        if !route.transitions.is_empty() {
            for (t_idx, &(src_key, dst_key)) in route.transitions.iter().enumerate() {
                let (src_slot, dst_slot) = anchor_slots.transition_slots[trans_cursor];
                trans_cursor += 1;
                let src_total =
                    anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                let dst_total =
                    anchor_slots.port_totals[board_zone_spec_index(dst_key.side, dst_key.zone)];
                let (src_x, src_y) =
                    resolve_zone_port(src_key.side, src_key.zone, src_slot, src_total);
                let (dst_x, dst_y) =
                    resolve_zone_port(dst_key.side, dst_key.zone, dst_slot, dst_total);
                let arc_offset = (step_offset as i32) * 18 + (t_idx as i32) * 12;
                let mid_x = (src_x + dst_x) / 2;
                let mid_y = (src_y + dst_y) / 2;

                let (ctrl_x, ctrl_y) = if (src_y - dst_y).abs() <= 10 {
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

                let d_path = format!("M {src_x} {src_y} Q {ctrl_x} {ctrl_y} {dst_x} {dst_y}");
                let anchor_x = (src_x + 2 * ctrl_x + dst_x) / 4;
                let anchor_y = (src_y + 2 * ctrl_y + dst_y) / 4;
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
                    #[cfg(test)]
                    src_x,
                    #[cfg(test)]
                    src_y,
                    #[cfg(test)]
                    dst_x,
                    #[cfg(test)]
                    dst_y,
                    d_path,
                    stroke_color,
                    marker_url,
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
            for (s_idx, &src_key) in route.sources.iter().enumerate() {
                let slot_idx = anchor_slots.pulse_slots[pulse_cursor];
                pulse_cursor += 1;
                let total =
                    anchor_slots.port_totals[board_zone_spec_index(src_key.side, src_key.zone)];
                let (cx, cy) = resolve_zone_port(src_key.side, src_key.zone, slot_idx, total);
                let show_pulse_badge = s_idx == 0;
                let (badge_x, badge_y) = if show_pulse_badge {
                    let pos = resolve_collision_free_badge_pos(
                        cx,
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
                    cx,
                    cy,
                    leader_y: cy,
                    is_chain_link: false,
                    badge_x,
                    badge_y,
                    badge_w,
                    stroke_color,
                    badge_text: if show_pulse_badge {
                        badge_text_opt.take().unwrap_or_default()
                    } else {
                        String::new()
                    },
                });
            }
        }
    }

    BoardOverlayGeometry {
        arcs,
        pulses,
        chain_link_active,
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

fn step_action_verb(step: &VisualStep) -> &'static str {
    match step.move_reason {
        Some(MoveReason::SpecialSummon) => "Special Summon",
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
                } else {
                    "Negate"
                }
            }
            ActionKind::PayLP => "Pay LP",
            ActionKind::DamageLP => "Burn Damage",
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
            ActionKind::ChangeLevelRankScale => "Modulate Lv/Rk/Scale",
            ActionKind::ChangePosition => "Change Position",
            ActionKind::ChangeControl => match step.sub_detail {
                SubActionDetail::TakeControl => "Take Control",
                SubActionDetail::GiveControl => "Give Control",
                SubActionDetail::SwitchControl => "Switch Control",
                _ => "Change Control",
            },
            ActionKind::CounterAction => "Counter Action",
            ActionKind::BattleModifier => "Battle Modifier",
            ActionKind::RevealOrLook => "Reveal / Inspect",
            ActionKind::RollOrCoin => "Dice / Coin Effect",
            ActionKind::CopyOrChangeProperty => "Modify Property / Copy",
            ActionKind::DeclareOrRule => "Declare / Rule Effect",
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

    if step.action == ActionKind::PayLP {
        format!("Step {step_num}: Pay LP")
    } else if step.action == ActionKind::RollOrCoin {
        format!("Step {step_num}: Dice / Coin Effect")
    } else if step.action == ActionKind::ChangeControl {
        format!("Step {step_num}: {verb} on Monster Zone")
    } else if step.move_reason == Some(MoveReason::SpecialSummon) {
        format!("Step {step_num}: Special Summon from {from_str}")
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
    children: Element,
) -> Element {
    if !is_visible {
        return rsx! {
            section { class: "panel panel-right", {children} }
        };
    }

    let total_steps = visual_steps.len();
    let (range_start, range_count) = if total_steps == 0 {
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
    let zone_states = compute_active_zone_states_with_flags(active_slice, active_chain_link_flags);
    let BoardOverlayGeometry {
        arcs,
        pulses,
        chain_link_active,
        ..
    } = build_board_overlays_with_flags(prior_steps, active_slice, active_chain_link_flags);

    let emz_active = active_slice.iter().any(|st| {
        st.summon_mechanic.is_extra_deck_summon()
            || st.from_zones.contains(&DuelZone::ExtraDeck)
                && st.to_zone == Some(DuelZone::MonsterZone)
    });

    let frames = build_conjunction_playback_frames(&visual_steps);

    rsx! {
        section { class: "panel panel-right",
            div { class: "panel-header",
                div {
                    h2 { "Step-by-Step Board Playthrough" }
                    span { class: "brand-sub", id: "board-cadence-badge",
                        "Step through how this card moves cards across the 2-player field, hand, Deck, and GY."
                    }
                }
                div { class: "board-controls",
                    button {
                        class: "secondary-btn scrubber-btn",
                        id: "step-prev-btn",
                        r#type: "button",
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_prev = visual_steps.clone();
                            move |_| {
                                if !steps_prev.is_empty() {
                                    is_playing.set(false);
                                    let prev_idx = if range_start == 0 {
                                        steps_prev.len() - 1
                                    } else {
                                        range_start - 1
                                    };
                                    let r = resolve_highlighted_step_range(&steps_prev, prev_idx, 1);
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
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_play = visual_steps.clone();
                            move |_| {
                                if !steps_play.is_empty() {
                                    let next_play = !is_playing();
                                    if next_play {
                                        let r = resolve_highlighted_step_range(&steps_play, 0, 1);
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
                        disabled: total_steps == 0,
                        onclick: {
                            let steps_next = visual_steps.clone();
                            move |_| {
                                if !steps_next.is_empty() {
                                    is_playing.set(false);
                                    let next_idx = (range_start + range_count.max(1)) % steps_next.len();
                                    let r = resolve_highlighted_step_range(&steps_next, next_idx, 1);
                                    active_step_idx.set(Some(r.0));
                                    active_step_range.set(r);
                                }
                            }
                        },
                        "Next ▶"
                    }
                }
            }

            if !frames.is_empty() {
                div { class: "step-scrubber-bar", role: "group", "aria-label": "Step Scrubber Pills",
                    span { class: "preset-label", "Playthrough:" }
                    for (f_idx , frame) in frames.into_iter().enumerate() {
                        {
                            let first_step = frame.indices.first().copied().unwrap_or(0);
                            let count = frame.indices.len();
                            let is_active_pill = frame.indices.iter().any(|i| active_indices.contains(i));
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
                    if !chain_link_active {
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
                    for emz in EMZ_SLOTS {
                        {
                            let emz_cls = if emz_active {
                                "emz-slot emz-active playmat-card-slot"
                            } else {
                                "emz-slot playmat-card-slot"
                            };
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
                                        fill: if emz_active { "#7DD3FC" } else { "#64748B" },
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
                                        fill: if emz_active { "rgba(56, 189, 248, 0.2)" } else { "rgba(10, 16, 30, 0.82)" },
                                        stroke: if emz_active { "#38BDF8" } else { "#475569" },
                                        "stroke-width": "1.3",
                                    }
                                    // Inner horizontal DEF-position card reticle (identical to Main Monster Zone slots)
                                    rect {
                                        x: "{def_x}",
                                        y: "{def_y}",
                                        width: "{DEF_RETICLE_W}",
                                        height: "{DEF_RETICLE_H}",
                                        rx: "2",
                                        fill: "none",
                                        stroke: if emz_active { "rgba(125, 211, 252, 0.55)" } else { "rgba(71, 85, 105, 0.45)" },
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

                    // Dynamic Bezier Transition Overlay
                    g { id: "board-transition-layer",
                        for arc in arcs {
                            g { key: "{arc.key}",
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
                                    "stroke-dasharray": "6 4",
                                    "marker-end": "{arc.marker_url}",
                                }
                                g {
                                    rect {
                                        x: "-7",
                                        y: "-10",
                                        width: "14",
                                        height: "20",
                                        rx: "2.5",
                                        fill: "{arc.stroke_color}",
                                        stroke: "#FFFFFF",
                                        "stroke-width": "1.2",
                                        animateMotion {
                                            dur: "1.15s",
                                            "repeatCount": "indefinite",
                                            path: "{arc.d_path}",
                                        }
                                    }
                                }
                                if arc.show_badge {
                                    {
                                        let bw = arc.badge_w;
                                        let leader_dist_sq = (arc.badge_x - arc.anchor_x).pow(2)
                                            + (arc.badge_y - arc.anchor_y).pow(2);
                                        rsx! {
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

                        for pulse in pulses {
                            {
                                let bw = pulse.badge_w;
                                let leader_dist_sq = (pulse.badge_x - pulse.cx).pow(2)
                                    + (pulse.badge_y - pulse.leader_y).pow(2);
                                let pulse_r = if pulse.is_chain_link { "14" } else { "18" };
                                let pulse_anim = if pulse.is_chain_link {
                                    "12;17;12"
                                } else {
                                    "14;24;14"
                                };
                                rsx! {
                                    g { key: "{pulse.key}",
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
                                        if !pulse.badge_text.is_empty() {
                                            if leader_dist_sq > 324 {
                                                line {
                                                    x1: "{pulse.cx}",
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
                            }
                        }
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
                    div { class: "visual-step-card visual-step-empty",
                        span { "Continuous / Passive Effect (No Zone Transition)" }
                    }
                } else {
                    for (idx , step) in visual_steps.iter().enumerate() {
                        {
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
                            } else {
                                format_friendly_step_title(idx + 1, step)
                            };
                            let zone_str = if is_cl_step {
                                if let Some(tz) = step.to_zone {
                                    format!("Chain Link → {}", friendly_zone_name(tz))
                                } else {
                                    "Chain Link (Any Zone)".to_string()
                                }
                            } else {
                                let from_str = format_zone_list(&step.from_zones, " / ");
                                if let Some(tz) = step.to_zone {
                                    format!("{from_str} → {}", friendly_zone_name(tz))
                                } else {
                                    from_str
                                }
                            };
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
        }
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
            let (obstacles, obs_len) = build_playmat_badge_obstacles(overlays.chain_link_active);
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
                .filter(|a| a.stroke_color == "#38BDF8")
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
        assert_eq!(chain_overlays.port_totals[opp_mz_zi], 1);
        assert_eq!(chain_overlays.pulses.len(), 2);
        assert_eq!(chain_overlays.arcs.len(), 1);
        assert_eq!(
            (chain_overlays.pulses[0].cx, chain_overlays.pulses[0].cy),
            opp_mz_center
        );
        assert_eq!(
            (chain_overlays.pulses[1].cx, chain_overlays.pulses[1].cy),
            opp_mz_center
        );
        assert_eq!(
            (chain_overlays.arcs[0].src_x, chain_overlays.arcs[0].src_y),
            opp_mz_center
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
                .any(|b| b == "If banished → Modify Property / Copy"),
            "Phantom of Chaos Copy step must render `If banished → Modify Property / Copy`, got {phantom_copy_badges:?}"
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
}
