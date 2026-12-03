//! Semantic duel-board zone routing and visual-channel classification for `VisualStep`s.
//!
//! All card-effect semantics—mapping logical `DuelZone`s onto physical board zones, resolving
//! 2-player controller routing (`StepZoneRoute`), classifying player-level vs. zone-board
//! channels, Pendulum Scale routing, column-negate detection, copy-source zone resolution,
//! non-targeting selection detection, and Extra Monster Zone anchoring—live exclusively in the
//! compiler crate so the WASM visualizer strictly renders structured IR with zero string matching.

use crate::board_aura::BoardSide;
use crate::types::{
    AffectedItemClass, Block, CardDocument, CardType, ConjunctionKind, NegateScope, ParsedSentence,
    SummonMechanic, TargetController,
};
use crate::visualizer::{
    ActionKind, CountSpec, DeclarationKind, DuelPhase, DuelZone, MoveReason, StepTiming,
    SubActionDetail, TurnOffset, VisualStep,
};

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
        target_phase_is_any_main: bool,
        skips_whole_turn: bool,
        skip_count: Option<u8>,
        turn_offset: TurnOffset,
        affected_players: PhaseStripTarget,
    },
    CannotConductPhase {
        target_phase: DuelPhase,
        turn_offset: TurnOffset,
        affected_players: PhaseStripTarget,
    },
    AdvanceToPhase {
        target_phase: DuelPhase,
        turn_offset: TurnOffset,
        affected_players: PhaseStripTarget,
    },
    EndBattlePhase {
        affected_players: Option<PhaseStripTarget>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepVisualChannel {
    ZoneBoard,
    LpRail(LpRailVisualKind),
    CombatToLp(CombatLpVisualKind),
    CenterStage(CenterStageWidgetKind),
    PhaseStrip(PhaseStripVisualKind),
}

/// Resolved 2-player board zone route for a single `VisualStep`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepZoneRoute {
    pub sources: Vec<BoardZoneKey>,
    pub destination: Option<BoardZoneKey>,
    pub destinations: Vec<BoardZoneKey>,
    pub transitions: Vec<(BoardZoneKey, BoardZoneKey)>,
}

#[inline]
fn push_unique_zone(vec: &mut Vec<BoardZoneKey>, key: BoardZoneKey) {
    if !vec.contains(&key) {
        vec.push(key);
    }
}

#[inline]
pub const fn sides_for_controller(ctrl: TargetController) -> &'static [BoardSide] {
    match ctrl {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::Either | TargetController::AllOnField => &BoardSide::ALL,
        TargetController::SelfControl | TargetController::SelfCard | TargetController::Any => {
            &[BoardSide::Player]
        }
    }
}

/// Pure structured-IR discriminator deciding whether a `ChangeLevelRankScale` step modulates
/// Pendulum Scale (routing to S/T Scale slots 1 & 5) vs. Monster Level/Rank (routing to `MonsterZone`).
#[inline]
pub fn is_pendulum_scale_step(
    step: &VisualStep,
    in_pendulum_block: bool,
    prior_steps: &[VisualStep],
) -> bool {
    is_pendulum_scale_step_with_prefix(step, in_pendulum_block, prior_steps, &[])
}

#[inline]
pub fn is_pendulum_scale_step_with_prefix(
    step: &VisualStep,
    in_pendulum_block: bool,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> bool {
    if step.action != ActionKind::ChangeLevelRankScale {
        return false;
    }
    match step.level_rank_scale_target {
        crate::visualizer::LevelRankScaleTarget::PendulumScale => return true,
        crate::visualizer::LevelRankScaleTarget::Level
        | crate::visualizer::LevelRankScaleTarget::Rank => return false,
        crate::visualizer::LevelRankScaleTarget::Unknown => {}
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
                    target_phase_is_any_main: step.phase_timing.target_phase_is_any_main,
                    skips_whole_turn: step.phase_timing.skips_whole_turn,
                    skip_count: step.phase_timing.skip_count,
                    turn_offset: step.phase_timing.target_turn_offset,
                    affected_players,
                })
            }
            SubActionDetail::CannotConductPhase => {
                let affected_players = match step.affected_controller {
                    TargetController::OpponentControl => PhaseStripTarget::Opponent,
                    TargetController::AllOnField | TargetController::Either => {
                        PhaseStripTarget::Both
                    }
                    _ => PhaseStripTarget::Player,
                };
                StepVisualChannel::PhaseStrip(PhaseStripVisualKind::CannotConductPhase {
                    target_phase: match step.phase_timing.target_phase {
                        Some(p) => p,
                        None => DuelPhase::Battle,
                    },
                    turn_offset: step.phase_timing.target_turn_offset,
                    affected_players,
                })
            }
            SubActionDetail::AdvanceToPhase => {
                let affected_players = match step.affected_controller {
                    TargetController::OpponentControl => PhaseStripTarget::Opponent,
                    TargetController::AllOnField | TargetController::Either => {
                        PhaseStripTarget::Both
                    }
                    _ => PhaseStripTarget::Player,
                };
                StepVisualChannel::PhaseStrip(PhaseStripVisualKind::AdvanceToPhase {
                    target_phase: match step.phase_timing.target_phase {
                        Some(p) => p,
                        None => DuelPhase::Battle,
                    },
                    turn_offset: step.phase_timing.target_turn_offset,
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
                let affected_players = match step.affected_controller {
                    TargetController::OpponentControl => Some(PhaseStripTarget::Opponent),
                    TargetController::SelfControl | TargetController::SelfCard => {
                        Some(PhaseStripTarget::Player)
                    }
                    TargetController::AllOnField | TargetController::Either => {
                        Some(PhaseStripTarget::Both)
                    }
                    TargetController::Any => None,
                };
                StepVisualChannel::PhaseStrip(PhaseStripVisualKind::EndBattlePhase {
                    affected_players,
                })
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

/// Maps logical `DuelZone` values (`Field`, `XyzMaterial`, etc.) onto the 8 physical playmat zones:
/// - `DuelZone::XyzMaterial` routes directly into `DuelZone::MonsterZone` (Xyz materials are attached to a monster in the Monster Zone).
/// - `DuelZone::Field` routes directly to `DuelZone::Field` (the Field Spell Zone tile above Extra Deck)
///   when `step.sub_detail == SubActionDetail::PlaceInFieldZone` or `step.targets_field_spell_zone`,
///   and otherwise routes generic `"on the field"` actions to `MonsterZone`, `SpellTrapZone`, or
///   `[MonsterZone, SpellTrapZone]`.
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
            if step.sub_detail == SubActionDetail::PlaceInFieldZone || step.targets_field_spell_zone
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

/// Full-context board zone router accounting for Pendulum block scope, `CardType`, prior steps,
/// and active simultaneous step prefixes.
pub fn resolve_step_zone_route_with_full_context(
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

    let self_field_zone = if step.targets_self {
        if in_pendulum_block {
            Some(DuelZone::SpellTrapZone)
        } else if let Some(ct) = card_type {
            if ct.contains(CardType::FIELD) {
                Some(DuelZone::Field)
            } else if ct.is_spell() || ct.is_trap() {
                Some(DuelZone::SpellTrapZone)
            } else if ct.is_monster() {
                Some(DuelZone::MonsterZone)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let mut sources = Vec::with_capacity(base_from.len() * src_sides.len());
    for &side in src_sides {
        for &fz in base_from {
            if fz == DuelZone::Field {
                if let Some(own_zone) = self_field_zone {
                    push_unique_zone(&mut sources, BoardZoneKey::new(side, own_zone));
                    continue;
                }
            }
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

/// Detects a column-based Spell/Trap negate follow-up (e.g., Infinite Impermanence).
pub fn is_column_negate_step(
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

/// Resolves the semantic source zone of a `CopyEffect` step from prior targeting/movement steps
/// or the step's own `from_zones`.
pub fn resolve_copy_source_origin(
    step: &VisualStep,
    dst_key: BoardZoneKey,
    prior_steps: &[VisualStep],
    active_prefix: &[VisualStep],
) -> Option<BoardZoneKey> {
    for prev in active_prefix.iter().rev().chain(prior_steps.iter().rev()) {
        if matches!(
            prev.action,
            ActionKind::Target | ActionKind::Move | ActionKind::RevealOrLook
        ) {
            let prev_route = resolve_step_zone_route(prev);
            for &src in &prev_route.sources {
                if src != dst_key {
                    return Some(src);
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
                return Some(cand);
            }
        }
    }
    None
}

/// Returns `true` when an in-place resolution step selects an opponent's card without a prior
/// targeting step (e.g., non-targeting stat/negate/position modulation).
pub fn is_non_targeting_selection_step(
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

/// Returns `true` when a transition into `MonsterZone` should anchor to an Extra Monster Zone (EMZ).
#[inline]
pub const fn should_anchor_extra_deck_emz(
    step: &VisualStep,
    src_zone: DuelZone,
    dst_zone: DuelZone,
) -> bool {
    matches!(dst_zone, DuelZone::MonsterZone)
        && (step.summon_mechanic.is_extra_deck_summon()
            || (matches!(src_zone, DuelZone::ExtraDeck)
                && matches!(step.move_reason, Some(MoveReason::SpecialSummon))))
}

/// Returns `true` when an on-field `targets_self` action/pulse/transition on `(Player, MonsterZone)`
/// belongs to a Link Monster (`CardType::LINK`), which physically resides in Extra Monster Zone Left
/// rather than Main Monster Zone Slot 3.
#[inline]
pub const fn is_self_link_monster_emz(
    card_type: Option<CardType>,
    side: BoardSide,
    zone: DuelZone,
    targets_self: bool,
) -> bool {
    matches!(side, BoardSide::Player)
        && matches!(zone, DuelZone::MonsterZone)
        && targets_self
        && match card_type {
            Some(ct) => ct.contains(CardType::LINK),
            None => false,
        }
}

/// Counts the `VisualStep`s emitted by a single `ParsedSentence` without heap allocation.
pub fn count_sentence_visual_steps(sentence: &ParsedSentence) -> usize {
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
pub fn sentence_has_shared_target_or_negate(sentence: &ParsedSentence) -> bool {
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
pub fn collect_effect_step_starts(doc: &CardDocument) -> Vec<usize> {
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
            | Block::InherentSummon { visual_steps, .. }
            | Block::RestrictionBlock { visual_steps, .. } => {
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

    starts
}

/// Counts the leading `VisualStep`s belonging to `doc.pendulum_blocks` (structured `CardDocument` IR)
/// without heap allocation.
pub fn count_pendulum_visual_steps(doc: &CardDocument) -> usize {
    let mut total = 0usize;
    for block in &doc.pendulum_blocks {
        match block {
            Block::SummonCondition { visual_steps, .. }
            | Block::InherentSummon { visual_steps, .. }
            | Block::RestrictionBlock { visual_steps, .. } => {
                total += visual_steps.len();
            }
            Block::NumberedEffect { .. } => {
                for sentence in block.all_sentences() {
                    total += count_sentence_visual_steps(sentence);
                }
            }
            _ => {}
        }
    }
    total
}

/// Returns `true` when `step` draws from multiple disjunctive candidate source zones rather than
/// performing a simultaneous multi-zone board wipe or material collection.
#[inline]
pub fn is_step_disjunctive_multi_source(step: &VisualStep, route: &StepZoneRoute) -> bool {
    if step.is_board_wipe
        || step.count == CountSpec::All
        || route.sources.len() <= 1
        || route.destinations.is_empty()
        || step.action == ActionKind::ChangeControl
        || step.uses_opponent_field_as_material
        || step.uses_self_as_material
        || step.summon_mechanic.is_extra_deck_summon()
    {
        return false;
    }
    // Symmetric player-wide Draw / Discard (`"Each player draws 1 card"`, `"Each player discards 1"`)
    // are simultaneous across both players rather than picking one side.
    if route.destinations.len() > 1
        && matches!(
            step.move_reason,
            Some(MoveReason::Draw | MoveReason::Discard)
        )
        && !step.is_disjunctive
    {
        return false;
    }
    if step.from_zones.len() > 1 {
        return step.is_disjunctive;
    }
    let is_either_or_all_field = matches!(
        step.from_controller,
        TargetController::Either | TargetController::AllOnField
    ) || (!step.from_controller.is_specified()
        && matches!(
            step.affected_controller,
            TargetController::Either | TargetController::AllOnField
        ));
    if route.sources.len() > 1
        && (step.is_disjunctive || is_either_or_all_field)
        && (route.destinations.len() == 1 || route.destinations.len() == 2)
    {
        return true;
    }
    // When `DuelZone::Field` expands to both `MonsterZone` and `SpellTrapZone` on a non-wipe
    // move step (e.g., destroying/banishing/sending 1 card from the field), the two field zones
    // are disjunctive candidate sources (`1? OR` / `≤N? OR`) rather than subtracting from both.
    (step.from_zones.is_empty() || step.from_zones == [DuelZone::Field])
        && expand_step_board_zones(step, DuelZone::Field, false).len() > 1
}

/// Returns `true` when `step` is a genuinely disjunctive multi-source transition converging into
/// one destination zone (or two owner-matched destination zones, each with >= 2 candidate sources)
/// with at least 2 distinct candidate sources per destination.
/// Non-disjunctive simultaneous multi-source moves (`step.is_disjunctive == false` across distinct
/// explicit `from_zones`) intentionally return `false` so parallel arcs remain uncollapsed.
#[inline]
pub fn is_step_or_junction_routed(
    step: &VisualStep,
    route: &StepZoneRoute,
    is_chain_link: bool,
) -> bool {
    if is_chain_link
        || step.is_board_wipe
        || step.action == ActionKind::ChangeControl
        || step.summon_mechanic == SummonMechanic::Token
        || step.summon_mechanic.is_extra_deck_summon()
        || step.sub_detail == SubActionDetail::MoveMonsterZone
        || !(route.destinations.len() == 1 || route.destinations.len() == 2)
        || !is_step_disjunctive_multi_source(step, route)
    {
        return false;
    }
    let is_either_or_all_field = matches!(
        step.from_controller,
        TargetController::Either | TargetController::AllOnField
    ) || (!step.from_controller.is_specified()
        && matches!(
            step.affected_controller,
            TargetController::Either | TargetController::AllOnField
        ));
    let is_field_expansion = (step.from_zones.is_empty() || step.from_zones == [DuelZone::Field])
        && expand_step_board_zones(step, DuelZone::Field, false).len() > 1;
    if !(step.is_disjunctive || is_either_or_all_field || is_field_expansion) {
        return false;
    }
    let is_xyz_attach =
        step.move_reason == Some(MoveReason::Attach) || step.to_zone == Some(DuelZone::XyzMaterial);
    // Every destination in `route.destinations` must have at least 2 distinct candidate sources.
    for &dst_key in &route.destinations {
        let mut first_src: Option<BoardZoneKey> = None;
        let mut has_two_sources = false;
        for &(src_key, t_dst) in &route.transitions {
            if t_dst != dst_key {
                continue;
            }
            if src_key == dst_key && !(is_xyz_attach && src_key.zone == DuelZone::MonsterZone) {
                continue;
            }
            match first_src {
                None => first_src = Some(src_key),
                Some(prev) if prev != src_key => {
                    has_two_sources = true;
                    break;
                }
                _ => {}
            }
        }
        if !has_two_sources {
            return false;
        }
    }
    true
}

/// Canonical single-step transition for the center-corridor **Chain Link / Activated Card**
/// (`Any Zone`) state machine. Used identically across both `prior_steps` and `active_slice`
/// so slice-level board rendering and full-list step summaries can never diverge.
#[inline]
pub fn advance_chain_link_state(step: &VisualStep, chain_anchor_active: &mut bool) -> bool {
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
pub fn resolve_chain_link_step_flags(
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

/// Resolves the causal prerequisite resolution step for `active_slice[step_offset]` when `step`
/// carries a directional causal conjunction (`AndIfYouDo` / `Then`). For secondary steps emitted
/// from the same `ResolutionSubClause` (`is_subclause_sibling == true`), walks backward past all
/// contiguous intra-subclause sibling steps and the leading step of that same sub-clause so every
/// step within that sub-clause gates on the preceding sub-clause's resolution step rather than a
/// sibling step.
pub fn causal_predecessor_for_step<'a>(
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
    let mut prev_idx = cur;
    while prev_idx > 0 {
        prev_idx -= 1;
        let cand = step_at(prev_idx);
        if matches!(
            cand.sub_detail,
            SubActionDetail::TemporaryBanishReturn | SubActionDetail::CompanionMaterialMove
        ) {
            continue;
        }
        return (cand.timing == StepTiming::Resolution).then_some(cand);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_card_text;
    use crate::visualizer::{LpAmountSpec, PhaseTimingSpec};

    fn blank_step() -> VisualStep {
        VisualStep {
            timing: StepTiming::Resolution,
            conjunction: None,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Destroy),
            subject_label: "test card".to_string(),
            query: None,
            count: CountSpec::Exact(1),
            from_zones: vec![DuelZone::Field],
            to_zone: Some(DuelZone::GY),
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
            phase_timing: PhaseTimingSpec::default(),
            declaration_kind: DeclarationKind::Unspecified,
            targets_field_spell_zone: false,
            is_summon_time_stat_setter: false,
            stat_axis: crate::visualizer::StatAxis::Unknown,
            level_rank_scale_target: crate::visualizer::LevelRankScaleTarget::Unknown,
            starts_new_sentence: false,
        }
    }

    #[test]
    fn field_spell_zone_routes_via_structured_flag_not_subject_string() {
        // Even if subject_label says "Field Spell", without structured flag or PlaceInFieldZone
        // it must not string-match subject_label; conversely with targets_field_spell_zone=true
        // it routes to DuelZone::Field regardless of subject_label wording.
        let mut step = blank_step();
        step.subject_label = "1 Field Spell".to_string();
        step.targets_field_spell_zone = false;
        assert_eq!(
            expand_step_board_zones(&step, DuelZone::Field, false),
            &[DuelZone::MonsterZone, DuelZone::SpellTrapZone]
        );

        step.subject_label = "generic label".to_string();
        step.targets_field_spell_zone = true;
        assert_eq!(
            expand_step_board_zones(&step, DuelZone::Field, false),
            &[DuelZone::Field]
        );

        // End-to-end compile check: Set Rotation / Terraforming / Field Spell destruction populates
        // `targets_field_spell_zone` structurally from lexer tokens.
        let doc = compile_card_text(
            "Target 1 card in the Field Zone; destroy it.",
            Some(CardType::SPELL),
            None,
        );
        let mut steps = Vec::new();
        for b in &doc.monster_blocks {
            b.collect_visual_steps(&mut steps);
        }
        let target_step = steps
            .iter()
            .find(|s| s.action == ActionKind::Target)
            .expect("expected target step");
        assert!(
            target_step.targets_field_spell_zone,
            "lexer tokens for 'Field Zone' must set targets_field_spell_zone"
        );
        let route = resolve_step_zone_route(target_step);
        assert!(
            route.sources.iter().all(|k| k.zone == DuelZone::Field),
            "Field Zone target must route strictly to DuelZone::Field, got {:?}",
            route.sources
        );
    }

    #[test]
    fn board_route_channels_and_emz_invariants() {
        let mut burn = blank_step();
        burn.action = ActionKind::DamageLP;
        burn.move_reason = None;
        burn.affected_controller = TargetController::OpponentControl;
        assert_eq!(
            classify_step_visual_channel(&burn),
            StepVisualChannel::LpRail(LpRailVisualKind::Burn)
        );
        assert_eq!(resolve_lp_target_sides(&burn), &[BoardSide::Opponent]);
        assert!(resolve_step_zone_route(&burn).sources.is_empty());

        let mut link_summon = blank_step();
        link_summon.move_reason = Some(MoveReason::SpecialSummon);
        link_summon.summon_mechanic = SummonMechanic::Link;
        link_summon.from_zones = vec![DuelZone::ExtraDeck];
        link_summon.to_zone = Some(DuelZone::MonsterZone);
        assert!(should_anchor_extra_deck_emz(
            &link_summon,
            DuelZone::ExtraDeck,
            DuelZone::MonsterZone
        ));
        assert!(!should_anchor_extra_deck_emz(
            &link_summon,
            DuelZone::ExtraDeck,
            DuelZone::GY
        ));
    }

    #[test]
    fn copy_source_origin_resolves_semantic_board_zone_key() {
        let mut target = blank_step();
        target.timing = StepTiming::Target;
        target.action = ActionKind::Target;
        target.move_reason = None;
        target.from_zones = vec![DuelZone::GY];
        target.to_zone = None;
        target.from_controller = TargetController::OpponentControl;

        let mut copy = blank_step();
        copy.action = ActionKind::CopyOrChangeProperty;
        copy.move_reason = None;
        copy.sub_detail = SubActionDetail::CopyEffect;
        copy.from_zones = vec![DuelZone::MonsterZone];
        copy.to_zone = None;

        let dst = BoardZoneKey::new(BoardSide::Player, DuelZone::MonsterZone);
        let origin = resolve_copy_source_origin(&copy, dst, &[target], &[]);
        assert_eq!(
            origin,
            Some(BoardZoneKey::new(BoardSide::Opponent, DuelZone::GY))
        );
    }

    #[test]
    fn migrated_step_traversal_disjunctive_chain_link_and_causal_helpers() {
        // 1. collect_effect_step_starts & count_pendulum_visual_steps
        let pend_doc = compile_card_text(
            "[ Pendulum Effect ]\nOnce per turn: You can destroy 1 card you control; draw 1 card.\n[ Monster Effect ]\nIf this card is Normal Summoned: You can add 1 Spell from your Deck to your hand. If this card is sent to the GY: Draw 1 card.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let pend_count = count_pendulum_visual_steps(&pend_doc);
        assert!(
            pend_count >= 2,
            "expected >=2 pendulum steps, got {pend_count}"
        );
        let starts = collect_effect_step_starts(&pend_doc);
        assert_eq!(starts.first().copied(), Some(0));
        assert!(
            starts.contains(&pend_count),
            "monster effect boundary ({pend_count}) must appear in starts {starts:?}"
        );
        assert!(starts.windows(2).all(|w| w[0] < w[1]));

        // 2. is_step_disjunctive_multi_source & is_step_or_junction_routed
        let mut disj_step = blank_step();
        disj_step.from_zones = vec![DuelZone::Hand, DuelZone::GY];
        disj_step.to_zone = Some(DuelZone::Banished);
        disj_step.is_disjunctive = true;
        let disj_route = resolve_step_zone_route(&disj_step);
        assert!(is_step_disjunctive_multi_source(&disj_step, &disj_route));
        assert!(is_step_or_junction_routed(&disj_step, &disj_route, false));
        assert!(!is_step_or_junction_routed(&disj_step, &disj_route, true));

        let mut wipe_step = blank_step();
        wipe_step.is_board_wipe = true;
        wipe_step.count = CountSpec::All;
        let wipe_route = resolve_step_zone_route(&wipe_step);
        assert!(!is_step_disjunctive_multi_source(&wipe_step, &wipe_route));
        assert!(!is_step_or_junction_routed(&wipe_step, &wipe_route, false));

        // 3. advance_chain_link_state & resolve_chain_link_step_flags
        let mut negate_act = blank_step();
        negate_act.action = ActionKind::Negate;
        negate_act.move_reason = None;
        negate_act.to_zone = None;
        negate_act.is_any_zone_activation = true;

        let mut destroy_followup = blank_step();
        destroy_followup.conjunction = Some(ConjunctionKind::AndIfYouDo);
        destroy_followup.is_any_zone_activation_followup = true;
        destroy_followup.to_zone = Some(DuelZone::GY);

        let mut unrelated_draw = blank_step();
        unrelated_draw.action = ActionKind::Move;
        unrelated_draw.move_reason = Some(MoveReason::Draw);
        unrelated_draw.from_zones = vec![DuelZone::Deck];
        unrelated_draw.to_zone = Some(DuelZone::Hand);

        let flags = resolve_chain_link_step_flags(
            &[negate_act.clone()],
            &[destroy_followup.clone(), unrelated_draw.clone()],
        );
        assert_eq!(flags, vec![true, false]);

        // 4. causal_predecessor_for_step across primary and intra-subclause sibling steps
        let mut sibling_followup = destroy_followup.clone();
        sibling_followup.is_subclause_sibling = true;
        let active = [destroy_followup.clone(), sibling_followup];
        let pred_primary =
            causal_predecessor_for_step(std::slice::from_ref(&negate_act), &active, 0);
        let pred_sibling =
            causal_predecessor_for_step(std::slice::from_ref(&negate_act), &active, 1);
        assert_eq!(pred_primary, Some(&negate_act));
        assert_eq!(
            pred_sibling,
            Some(&negate_act),
            "intra-subclause sibling must gate on the preceding sub-clause's step, not its own sibling"
        );
    }

    #[test]
    fn ticket2_critic2_disjunctive_conjunctive_and_self_field_routing_invariants() {
        // D2.4: Single-card Either / AllOnField transitions with 2 paired destinations
        // (Mystical Space Typhoon, Compulsory Evacuation Device, Baronne de Fleur, Knightmare Unicorn)
        let mst_doc = compile_card_text(
            "Target 1 Spell/Trap on the field; destroy that target.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let mst_steps: Vec<VisualStep> = mst_doc.all_visual_steps().into_iter().cloned().collect();
        let mst_destroy = mst_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("MST destroy step");
        let mst_route = resolve_step_zone_route_with_full_context(
            mst_destroy,
            false,
            Some(CardType::SPELL | CardType::QUICKPLAY),
            &mst_steps[..1],
            &[],
        );
        assert!(
            is_step_disjunctive_multi_source(mst_destroy, &mst_route),
            "MST single-card Either destroy must be disjunctive across both sides"
        );

        let baronne_doc = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can target 1 card on the field; destroy it.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let baronne_steps: Vec<VisualStep> = baronne_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        let baronne_destroy = baronne_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Baronne destroy step");
        let baronne_route = resolve_step_zone_route_with_full_context(
            baronne_destroy,
            false,
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            &baronne_steps[..1],
            &[],
        );
        assert!(
            is_step_disjunctive_multi_source(baronne_destroy, &baronne_route),
            "Baronne single-card AllOnField destroy must be disjunctive"
        );
        assert!(
            is_step_or_junction_routed(baronne_destroy, &baronne_route, false),
            "Baronne 2-destination destroy with 2 candidate sources per side must route via per-destination OR hubs"
        );

        // D2.4: Cyber Dragon Infinity mixed cross-side + same-zone XyzAttach routes via OR junction
        let cdi_doc = compile_card_text(
            "3 Level 6 LIGHT Machine monsters\nOnce per turn: You can target 1 face-up Attack Position monster on the field; attach it to this card as material.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let cdi_steps: Vec<VisualStep> = cdi_doc.all_visual_steps().into_iter().cloned().collect();
        let cdi_attach = cdi_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Cyber Dragon Infinity attach step");
        let cdi_route = resolve_step_zone_route_with_full_context(
            cdi_attach,
            false,
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            &cdi_steps[..1],
            &[],
        );
        assert!(
            is_step_or_junction_routed(cdi_attach, &cdi_route, false),
            "Cyber Dragon Infinity cross-side + same-zone XyzAttach must route through an OR junction"
        );

        // D2.4 negative guard: symmetric "Each player draws 1 card" is NOT disjunctive
        let mut each_draw = blank_step();
        each_draw.move_reason = Some(MoveReason::Draw);
        each_draw.from_zones = vec![DuelZone::Deck];
        each_draw.to_zone = Some(DuelZone::Hand);
        each_draw.affected_controller = TargetController::AllOnField;
        each_draw.from_controller = TargetController::AllOnField;
        each_draw.to_controller = TargetController::AllOnField;
        each_draw.count = CountSpec::Exact(1);
        each_draw.is_disjunctive = false;
        let each_draw_route = resolve_step_zone_route(&each_draw);
        assert!(
            !is_step_disjunctive_multi_source(&each_draw, &each_draw_route),
            "Symmetric Each player draws 1 card must not be treated as disjunctive"
        );

        // D2.5: Conjunctive multi-zone moves (`is_disjunctive == false`) must NOT be disjunctive
        let omega_doc = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn, during the Main Phase (Quick Effect): You can banish both this face-up card from the field and 1 random card from your opponent's hand, face-up, until your next Standby Phase.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let omega_steps: Vec<VisualStep> =
            omega_doc.all_visual_steps().into_iter().cloned().collect();
        let omega_banish = omega_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase)
            .expect("PSY-Framelord Omega banish step");
        let omega_route = resolve_step_zone_route_with_full_context(
            omega_banish,
            false,
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            &[],
            &[],
        );
        assert!(!omega_banish.is_disjunctive);
        assert!(
            !is_step_disjunctive_multi_source(omega_banish, &omega_route),
            "Conjunctive multi-zone banish (Omega) must NOT be disjunctive"
        );

        // D2.6: Self-referential field move on a Monster card resolves strictly to MonsterZone
        let robina_doc = compile_card_text(
            "If this face-up card would leave the field, banish it instead.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let robina_steps: Vec<VisualStep> =
            robina_doc.all_visual_steps().into_iter().cloned().collect();
        for step in &robina_steps {
            if step.targets_self && step.from_zones.contains(&DuelZone::Field) {
                let route = resolve_step_zone_route_with_full_context(
                    step,
                    false,
                    Some(CardType::MONSTER | CardType::EFFECT),
                    &[],
                    &[],
                );
                assert!(
                    route.sources.iter().all(|k| k.zone == DuelZone::MonsterZone),
                    "Self-referential field move on Monster must resolve only to MonsterZone, got {:?}",
                    route.sources
                );
                assert!(
                    !is_step_or_junction_routed(step, &route, false),
                    "Self-referential Monster field move must NOT emit an OR junction"
                );
            }
        }
    }
}
