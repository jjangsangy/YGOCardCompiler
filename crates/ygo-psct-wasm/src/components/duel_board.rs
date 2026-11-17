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

/// Looks up the physical `BoardZoneSpec` for `(side, zone)` in $O(1)$.
/// `DuelZone::XyzMaterial` resolves directly onto `MonsterZone` without a standalone box.
#[inline]
pub const fn board_zone_spec(side: BoardSide, zone: DuelZone) -> &'static BoardZoneSpec {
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
    &BOARD_ZONE_SPECS[base + offset]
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

/// Computes active-only zone states and delta/choice badges scoped strictly to `steps`.
/// Inactive zones are omitted (`None`), eliminating all fake baseline counts.
pub fn compute_active_zone_states(steps: &[VisualStep]) -> HashMap<BoardZoneKey, ZoneActiveState> {
    let mut states: HashMap<BoardZoneKey, ZoneActiveState> = HashMap::new();

    for step in steps {
        if step.timing == StepTiming::Condition {
            continue;
        }

        let route = resolve_step_zone_route(step);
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
    let w = (text.len() as i32 * 56) / 10 + 18;
    if w < 88 {
        88
    } else if w > 212 {
        212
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

#[derive(Clone, PartialEq)]
struct ArcTransition {
    key: String,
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

#[derive(Clone, PartialEq)]
struct PulseIndicator {
    key: String,
    cx: i32,
    cy: i32,
    badge_x: i32,
    badge_y: i32,
    badge_w: i32,
    stroke_color: &'static str,
    badge_text: String,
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
            ActionKind::PayLP => "Pay LP",
            ActionKind::DamageLP => "Burn Damage",
            ActionKind::RecoverLP => "Gain LP",
            ActionKind::ChangeStat => "Change ATK/DEF",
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

    let active_slice: &[VisualStep] = if range_count > 0 && range_start < total_steps {
        &visual_steps[range_start..range_start + range_count]
    } else {
        &[]
    };

    let active_indices: HashSet<usize> = (range_start..range_start + range_count).collect();
    let zone_states = compute_active_zone_states(active_slice);

    // Pre-count total anchor port usages per `BoardZoneKey` across `active_slice`
    // so multiple arrows fan out cleanly across adjacent card slots.
    let step_routes: Vec<StepZoneRoute> =
        active_slice.iter().map(resolve_step_zone_route).collect();
    let mut port_totals: HashMap<BoardZoneKey, usize> = HashMap::new();
    for route in &step_routes {
        if !route.transitions.is_empty() {
            for &(src_k, dst_k) in &route.transitions {
                *port_totals.entry(src_k).or_insert(0) += 1;
                *port_totals.entry(dst_k).or_insert(0) += 1;
            }
        } else {
            for &src_k in &route.sources {
                *port_totals.entry(src_k).or_insert(0) += 1;
            }
        }
    }
    let mut port_cursors: HashMap<BoardZoneKey, usize> = HashMap::new();
    let mut next_port_coords = |key: BoardZoneKey| -> (i32, i32) {
        let total = port_totals.get(&key).copied().unwrap_or(1);
        let cursor = port_cursors.entry(key).or_insert(0);
        let idx = *cursor;
        *cursor += 1;
        resolve_zone_port(key.side, key.zone, idx, total)
    };

    // Build stack-allocated obstacle list for collision-free floating badge placement:
    // 1. Every visible zone's rim header strip (protects all titles, subtitles, and corner delta pills)
    // 2. Center-corridor side indicator (`▲ OPPONENT` / `▼ YOU`) and shared EMZ slots (`EMZ L` / `EMZ R` + captions)
    let mut obstacles = [BadgeRect::new(0, 0, 0, 0); 24];
    let mut obs_len = 0usize;
    obstacles[obs_len] = BadgeRect::new(143, 322, 68, 36);
    obs_len += 1;
    for emz in EMZ_SLOTS {
        obstacles[obs_len] = BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14);
        obs_len += 1;
    }
    for spec in BOARD_ZONE_SPECS.iter() {
        obstacles[obs_len] = BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h);
        obs_len += 1;
    }
    let mut placed_badges: Vec<BadgeRect> = Vec::with_capacity(8);

    let mut arcs: Vec<ArcTransition> = Vec::new();
    let mut pulses: Vec<PulseIndicator> = Vec::new();

    for (step_offset, (step, route)) in active_slice.iter().zip(step_routes.iter()).enumerate() {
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
        let reason_str = step_action_verb(step);
        let timing_label = if is_cost_or_target { "Cost" } else { "Effect" };
        let badge_text = if is_step_disjunctive_multi_source(step, route) {
            format!("{timing_label}: {reason_str} (OR)")
        } else {
            format!("{timing_label}: {reason_str}")
        };
        let badge_w = compute_floating_badge_width(&badge_text);

        if !route.transitions.is_empty() {
            for (t_idx, &(src_key, dst_key)) in route.transitions.iter().enumerate() {
                let (src_x, src_y) = next_port_coords(src_key);
                let (dst_x, dst_y) = next_port_coords(dst_key);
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
                        &obstacles[..obs_len],
                        &placed_badges,
                    );
                    placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
                    pos
                } else {
                    (anchor_x, anchor_y)
                };

                arcs.push(ArcTransition {
                    key: format!("arc-{step_offset}-{t_idx}"),
                    d_path,
                    stroke_color,
                    marker_url,
                    anchor_x,
                    anchor_y,
                    badge_x,
                    badge_y,
                    badge_w,
                    badge_text: badge_text.clone(),
                    show_badge,
                });
            }
        } else {
            for (s_idx, &src_key) in route.sources.iter().enumerate() {
                let (cx, cy) = next_port_coords(src_key);
                placed_badges.push(BadgeRect::from_center(cx, cy, 40, 36));
                let show_pulse_badge = s_idx == 0;
                let (badge_x, badge_y) = if show_pulse_badge {
                    let pos = resolve_collision_free_badge_pos(
                        cx,
                        cy - 8,
                        badge_w,
                        18,
                        &obstacles[..obs_len],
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
                    badge_x,
                    badge_y,
                    badge_w,
                    stroke_color,
                    badge_text: if show_pulse_badge {
                        badge_text.clone()
                    } else {
                        String::new()
                    },
                });
            }
        }
    }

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
                    line {
                        x1: "306",
                        y1: "{PLAYMAT_CENTER_Y}",
                        x2: "414",
                        y2: "{PLAYMAT_CENTER_Y}",
                        stroke: "#334155",
                        "stroke-width": "1.2",
                        "stroke-dasharray": "5 4",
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
                                    + (pulse.badge_y - pulse.cy).pow(2);
                                rsx! {
                                    g { key: "{pulse.key}",
                                        circle {
                                            cx: "{pulse.cx}",
                                            cy: "{pulse.cy}",
                                            r: "18",
                                            fill: "none",
                                            stroke: "{pulse.stroke_color}",
                                            "stroke-width": "2.4",
                                            "stroke-dasharray": "5 3",
                                            animate {
                                                "attributeName": "r",
                                                values: "14;24;14",
                                                dur: "1.2s",
                                                "repeatCount": "indefinite",
                                            }
                                        }
                                        if !pulse.badge_text.is_empty() {
                                            if leader_dist_sq > 324 {
                                                line {
                                                    x1: "{pulse.cx}",
                                                    y1: "{pulse.cy}",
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
                            let step_heading = format_friendly_step_title(idx + 1, step);
                            let from_str = format_zone_list(&step.from_zones, " / ");
                            let zone_str = if let Some(tz) = step.to_zone {
                                format!("{from_str} → {}", friendly_zone_name(tz))
                            } else {
                                from_str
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
            is_self_summon_drawback: false,
            is_removal: false,
            is_disjunctive: false,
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
}
