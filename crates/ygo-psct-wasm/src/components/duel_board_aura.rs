use crate::components::duel_board::{
    board_zone_spec, compute_floating_badge_width, resolve_collision_free_badge_pos,
    step_action_verb, BadgeRect, BoardSide, BoardZoneSpec, CenterStageOverlay, CARD_SLOT_H,
    CARD_SLOT_W, CHAIN_LINK_NODE_CX, CHAIN_LINK_NODE_CY, PLAYER_5SLOT_X, PLAYMAT_CENTER_X,
    PLAYMAT_CENTER_Y, PLAYMAT_HEIGHT, PLAYMAT_WIDTH,
};
use dioxus::prelude::*;
use ygo_psct_core::gist::{CardGist, RecipeLocation, TacticalRoleTag};
use ygo_psct_core::query::{CardCategoryFilter, CardQuery};
use ygo_psct_core::types::{
    AffectedItemClass, AnnotatedSpan, Block, CardDocument, CardType, ClauseActor, ClausePolarity,
    EntitySpan, NegateScope, ParsedSentence, ResolutionSubClause, TargetController,
};
use ygo_psct_core::visualizer::{ActionKind, DuelZone, MoveReason, SubActionDetail, VisualStep};

/// Ambient protection / immunity aura motif projected onto a playmat zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraProtectionKind {
    Unaffected,
    TargetImmune,
    DestructionImmune,
    BattleIndestructible,
    DestructionReplacement,
    DamagePrevention,
}

impl AuraProtectionKind {
    #[inline]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Unaffected => "UNAFFECTED",
            Self::TargetImmune => "UNTARGETABLE",
            Self::DestructionImmune => "INDESTRUCTIBLE",
            Self::BattleIndestructible => "BATTLE SHIELD",
            Self::DestructionReplacement => "DESTROY REPLACE",
            Self::DamagePrevention => "DMG SHIELD",
        }
    }

    #[inline]
    pub const fn accent_color(self) -> &'static str {
        match self {
            Self::Unaffected => "#C084FC",
            Self::TargetImmune => "#38BDF8",
            Self::DestructionImmune => "#10B981",
            Self::BattleIndestructible => "#60A5FA",
            Self::DestructionReplacement => "#FBBF24",
            Self::DamagePrevention => "#2DD4BF",
        }
    }

    /// Priority for picking the primary visual dome style when multiple immunities coexist on one zone.
    #[inline]
    const fn priority(self) -> u8 {
        match self {
            Self::Unaffected => 6,
            Self::DestructionReplacement => 5,
            Self::TargetImmune => 4,
            Self::DestructionImmune => 3,
            Self::BattleIndestructible => 2,
            Self::DamagePrevention => 1,
        }
    }
}

/// Floodgate, physical zone lock, or restriction barrier motif projected onto a playmat zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraFloodgateKind {
    ZoneLock,
    SummonLock,
    ActivationLock,
    BanishLock,
    AttackLock,
    GenericFloodgate,
}

impl AuraFloodgateKind {
    #[inline]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::ZoneLock => "ZONE LOCKED",
            Self::SummonLock => "NO SUMMON",
            Self::ActivationLock => "NO ACTIVATE",
            Self::BanishLock => "NO BANISH",
            Self::AttackLock => "NO ATTACK",
            Self::GenericFloodgate => "FLOODGATE",
        }
    }
}

/// Destination of a continuous GY-replacement detour stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraRedirectDest {
    Banished,
    Deck,
}

impl AuraRedirectDest {
    #[inline]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Banished => "GY → BANISH",
            Self::Deck => "GY → DECK",
        }
    }

    #[inline]
    pub const fn accent_color(self) -> &'static str {
        match self {
            Self::Banished => "#C084FC",
            Self::Deck => "#38BDF8",
        }
    }
}

/// Table-wide chain or rule modifier aura (Unrespondable, Extra Normal Summon, Fast-Track Trap).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraRuleModifierKind {
    Unrespondable,
    ExtraNormalSummon,
    TrapFromHand,
    TrapSetTurn,
}

/// Zone from which this card itself activates (SelfRange beacon).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelfOriginKind {
    Hand,
    Gy,
    Banished,
    Deck,
    ExtraDeck,
    Field,
}

impl SelfOriginKind {
    #[inline]
    pub const fn duel_zone(self) -> DuelZone {
        match self {
            Self::Hand => DuelZone::Hand,
            Self::Gy => DuelZone::GY,
            Self::Banished => DuelZone::Banished,
            Self::Deck => DuelZone::Deck,
            Self::ExtraDeck => DuelZone::ExtraDeck,
            Self::Field => DuelZone::Field,
        }
    }

    #[inline]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Hand => "ORIGIN: HAND",
            Self::Gy => "ORIGIN: GY",
            Self::Banished => "ORIGIN: BANISH",
            Self::Deck => "ORIGIN: DECK",
            Self::ExtraDeck => "ORIGIN: EXTRA",
            Self::Field => "ORIGIN: FIELD",
        }
    }

    #[inline]
    pub const fn accent_color(self) -> &'static str {
        match self {
            Self::Hand => "#38BDF8",
            Self::Gy => "#A78BFA",
            Self::Banished => "#E879F9",
            Self::Deck => "#818CF8",
            Self::ExtraDeck => "#C084FC",
            Self::Field => "#FBBF24",
        }
    }
}

/// Visual accent state projected onto a playmat zone box when continuous auras are active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuraZoneMood {
    #[default]
    None,
    Protected,
    Locked,
    SelfLocked,
    Origin,
    Redirect,
}

/// Structured protection aura descriptor before SVG layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraShieldSpec {
    pub primary_kind: AuraProtectionKind,
    pub flags_mask: u8,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub badge_label: &'static str,
}

/// Structured floodgate / zone-lock / self-lock descriptor before SVG layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraLockSpec {
    pub kind: AuraFloodgateKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub is_self_lock: bool,
    pub locked_slot_count: u8,
    pub badge_label: &'static str,
}

/// Structured GY-redirect descriptor before SVG layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuraRedirectSpec {
    pub side: BoardSide,
    pub dest: AuraRedirectDest,
}

/// Structured summary card rendered in `#visual-steps-list` on 0-step cards (and as ambient pills).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraSummaryItem {
    pub badge_label: &'static str,
    pub badge_class: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub zone_tag: String,
}

/// Complete structured aura, lock, protection, redirect, rule-modifier, and origin-beacon state
/// extracted purely from `CardDocument` + `CardGist` + `VisualStep` (zero string matching).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardAuraState {
    pub shields: Vec<AuraShieldSpec>,
    pub locks: Vec<AuraLockSpec>,
    pub redirects: Vec<AuraRedirectSpec>,
    pub rule_modifiers: Vec<AuraRuleModifierKind>,
    pub origin_beacons: Vec<SelfOriginKind>,
    pub summary_items: Vec<AuraSummaryItem>,
}

impl BoardAuraState {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.shields.is_empty()
            && self.locks.is_empty()
            && self.redirects.is_empty()
            && self.rule_modifiers.is_empty()
            && self.origin_beacons.is_empty()
    }
}

/// Laid-out SVG geometry for a single protection shield dome.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraShieldOverlay {
    pub key: String,
    pub kind: AuraProtectionKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a floodgate barrier, physical zone lock, or self-lock.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraLockOverlay {
    pub key: String,
    pub kind: AuraFloodgateKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub is_self_lock: bool,
    pub locked_slots: Vec<i32>,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a GY-to-Banished or GY-to-Deck detour stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraRedirectOverlay {
    pub key: String,
    pub dest: AuraRedirectDest,
    pub intercept_x: i32,
    pub intercept_y: i32,
    pub d_approach: String,
    pub d_detour: String,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Laid-out SVG geometry for a chain or rule modifier (Unrespondable, Extra NS, Fast-Track Trap).
#[derive(Debug, Clone, PartialEq)]
pub struct AuraRuleModifierOverlay {
    pub key: String,
    pub kind: AuraRuleModifierKind,
    pub cx: i32,
    pub cy: i32,
    pub rect: BadgeRect,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub subtitle: &'static str,
    pub accent_color: &'static str,
}

/// Laid-out SVG geometry for a Self-Activation Origin beacon.
#[derive(Debug, Clone, PartialEq)]
pub struct SelfOriginBeaconOverlay {
    pub key: String,
    pub zone: DuelZone,
    pub cx: i32,
    pub cy: i32,
    pub accent_color: &'static str,
    pub badge_x: i32,
    pub badge_y: i32,
    pub badge_w: i32,
    pub badge_text: &'static str,
    pub show_badge: bool,
}

/// Complete laid-out SVG geometry for all Ticket 4 ambient / passive overlays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardAuraGeometry {
    pub shields: Vec<AuraShieldOverlay>,
    pub locks: Vec<AuraLockOverlay>,
    pub redirects: Vec<AuraRedirectOverlay>,
    pub rule_modifiers: Vec<AuraRuleModifierOverlay>,
    pub origin_beacons: Vec<SelfOriginBeaconOverlay>,
    pub zone_moods: [AuraZoneMood; 16],
}

impl BoardAuraGeometry {
    #[inline]
    pub fn has_any(&self) -> bool {
        !self.shields.is_empty()
            || !self.locks.is_empty()
            || !self.redirects.is_empty()
            || !self.rule_modifiers.is_empty()
            || !self.origin_beacons.is_empty()
    }
}

/// Modal or RNG branching mode detected from structured `CardDocument` blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalBranchMode {
    /// Mutually exclusive `●` modal bullet choices (Triple Tactics Talent, Arrive in Light, Dingirsu).
    ExclusiveChoice,
    /// Sequential `●` bullet effects applied in order (Agave Dragon) — supports `All` + per-bullet focus.
    SequentialBullets,
    /// Coin-toss / dice-roll outcome branches (Time Wizard).
    RngOutcome,
}

/// A single selectable branch option mapping to exact `visual_steps` indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalBranchOption {
    pub label: String,
    pub step_indices: Vec<usize>,
}

/// Structured branch plan for interactive branch tabs in `DuelBoardView`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalBranchGroup {
    pub mode: ModalBranchMode,
    pub header_label: &'static str,
    /// Preamble steps (condition/cost/target/coin-toss) shared across all branches of this effect.
    pub shared_prefix_indices: Vec<usize>,
    /// Steps from other non-modal effects on the same card before the modal block.
    pub leading_outer_indices: Vec<usize>,
    /// Steps from other non-modal effects on the same card after the modal block.
    pub trailing_outer_indices: Vec<usize>,
    pub branches: Vec<ModalBranchOption>,
}

impl ModalBranchGroup {
    /// Default selected branch index: `None` means "All (In Sequence)" for `SequentialBullets`,
    /// `Some(0)` means Option 1 for exclusive modal choices and RNG outcomes.
    #[inline]
    pub const fn default_selected(&self) -> Option<usize> {
        match self.mode {
            ModalBranchMode::SequentialBullets => None,
            ModalBranchMode::ExclusiveChoice | ModalBranchMode::RngOutcome => Some(0),
        }
    }

    /// Returns the sorted, deduplicated list of `visual_steps` indices visible for `selected`.
    pub fn visible_step_indices(&self, selected: Option<usize>) -> Vec<usize> {
        let mut out = Vec::with_capacity(
            self.leading_outer_indices.len()
                + self.shared_prefix_indices.len()
                + self.trailing_outer_indices.len()
                + 4,
        );
        out.extend_from_slice(&self.leading_outer_indices);
        out.extend_from_slice(&self.shared_prefix_indices);
        match selected.and_then(|idx| self.branches.get(idx)) {
            Some(branch) => out.extend_from_slice(&branch.step_indices),
            None => {
                for b in &self.branches {
                    out.extend_from_slice(&b.step_indices);
                }
            }
        }
        out.extend_from_slice(&self.trailing_outer_indices);
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Returns the preferred step index to jump to when the user clicks branch `selected`.
    pub fn entry_step_for_selection(&self, selected: Option<usize>) -> Option<usize> {
        match selected.and_then(|idx| self.branches.get(idx)) {
            Some(branch) => branch
                .step_indices
                .first()
                .copied()
                .or_else(|| self.shared_prefix_indices.first().copied())
                .or_else(|| self.leading_outer_indices.first().copied()),
            None => self
                .shared_prefix_indices
                .first()
                .copied()
                .or_else(|| {
                    self.branches
                        .first()
                        .and_then(|b| b.step_indices.first().copied())
                })
                .or_else(|| self.leading_outer_indices.first().copied()),
        }
    }

    /// Finds which branch owns `step_idx`, if `step_idx` belongs exclusively to one branch.
    pub fn branch_owning_step(&self, step_idx: usize) -> Option<usize> {
        self.branches
            .iter()
            .position(|b| b.step_indices.contains(&step_idx))
    }

    /// Returns `true` when the half-open step range `[start .. start + count)` intersects
    /// this modal group's own steps (`shared_prefix_indices` or any branch's `step_indices`),
    /// excluding unrelated outer effects (`leading_outer_indices` / `trailing_outer_indices`).
    #[inline]
    pub fn intersects_range(&self, start: usize, count: usize) -> bool {
        let end = start.saturating_add(count);
        if start >= end {
            return false;
        }
        self.shared_prefix_indices
            .iter()
            .any(|&i| i >= start && i < end)
            || self
                .branches
                .iter()
                .any(|b| b.step_indices.iter().any(|&i| i >= start && i < end))
    }

    /// Returns the inclusive-exclusive `(min_start, max_end)` bounds spanned by this modal
    /// group's own steps (`shared_prefix_indices` and all branches), or `None` if empty.
    pub fn own_step_bounds(&self) -> Option<(usize, usize)> {
        let mut min_i = usize::MAX;
        let mut max_i = 0usize;
        let mut found = false;
        for &i in &self.shared_prefix_indices {
            min_i = min_i.min(i);
            max_i = max_i.max(i);
            found = true;
        }
        for b in &self.branches {
            for &i in &b.step_indices {
                min_i = min_i.min(i);
                max_i = max_i.max(i);
                found = true;
            }
        }
        if found {
            Some((min_i, max_i + 1))
        } else {
            None
        }
    }

    /// Returns the sorted, deduplicated `visual_steps` indices visible for `selected`
    /// intersected strictly with the active effect's half-open step range `[eff_start .. eff_end)`.
    pub fn scoped_visible_step_indices(
        &self,
        selected: Option<usize>,
        eff_start: usize,
        eff_end: usize,
    ) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .visible_step_indices(selected)
            .into_iter()
            .filter(|&i| i >= eff_start && i < eff_end)
            .collect();
        if out.is_empty() && eff_start < eff_end {
            out.extend(eff_start..eff_end);
        }
        out
    }

    /// Returns the preferred entry step for `selected` constrained to `[eff_start .. eff_end)`.
    pub fn scoped_entry_step_for_selection(
        &self,
        selected: Option<usize>,
        eff_start: usize,
        eff_end: usize,
    ) -> Option<usize> {
        self.entry_step_for_selection(selected)
            .filter(|&i| i >= eff_start && i < eff_end)
            .or_else(|| {
                self.scoped_visible_step_indices(selected, eff_start, eff_end)
                    .first()
                    .copied()
            })
    }
}

#[inline]
const fn protection_bit(kind: AuraProtectionKind) -> u8 {
    match kind {
        AuraProtectionKind::Unaffected => 1 << 0,
        AuraProtectionKind::TargetImmune => 1 << 1,
        AuraProtectionKind::DestructionImmune => 1 << 2,
        AuraProtectionKind::BattleIndestructible => 1 << 3,
        AuraProtectionKind::DestructionReplacement => 1 << 4,
        AuraProtectionKind::DamagePrevention => 1 << 5,
    }
}

fn combined_protection_badge(primary: AuraProtectionKind, mask: u8) -> &'static str {
    let has_target = (mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0;
    let has_destroy = (mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0;
    let has_battle = (mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0;
    let has_unaffected = (mask & protection_bit(AuraProtectionKind::Unaffected)) != 0;
    let has_replace = (mask & protection_bit(AuraProtectionKind::DestructionReplacement)) != 0;

    if has_unaffected {
        "UNAFFECTED"
    } else if has_target && has_destroy && has_battle {
        "FULL AEGIS"
    } else if has_target && has_destroy {
        "NO TARGET • DESTROY"
    } else if has_target && has_battle {
        "NO TARGET • BATTLE"
    } else if has_destroy && has_battle {
        "NO BATTLE • EFFECT"
    } else if has_replace {
        "DESTROY REPLACE"
    } else {
        primary.short_badge()
    }
}

/// Recursively inspects a structured `CardQuery` to determine which board zones it scopes to.
fn collect_zones_from_query(query: &CardQuery, out: &mut Vec<DuelZone>) {
    match query {
        CardQuery::Category(cat) => {
            let zone = match cat {
                CardCategoryFilter::FieldSpell => DuelZone::Field,
                CardCategoryFilter::Spell
                | CardCategoryFilter::Trap
                | CardCategoryFilter::SpellOrTrap
                | CardCategoryFilter::NormalSpell
                | CardCategoryFilter::QuickPlaySpell
                | CardCategoryFilter::ContinuousSpell
                | CardCategoryFilter::EquipSpell
                | CardCategoryFilter::RitualSpell
                | CardCategoryFilter::NormalTrap
                | CardCategoryFilter::ContinuousTrap
                | CardCategoryFilter::CounterTrap => DuelZone::SpellTrapZone,
                CardCategoryFilter::ExtraDeckMonster
                | CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster => DuelZone::ExtraDeck,
                CardCategoryFilter::Monster
                | CardCategoryFilter::MainDeckMonster
                | CardCategoryFilter::NormalMonster
                | CardCategoryFilter::EffectMonster
                | CardCategoryFilter::RitualMonster
                | CardCategoryFilter::PendulumMonster
                | CardCategoryFilter::GeminiMonster
                | CardCategoryFilter::SpiritMonster
                | CardCategoryFilter::UnionMonster
                | CardCategoryFilter::FlipMonster
                | CardCategoryFilter::ToonMonster
                | CardCategoryFilter::Tuner => DuelZone::MonsterZone,
                CardCategoryFilter::MainDeckCard => DuelZone::Deck,
            };
            if !out.contains(&zone) {
                out.push(zone);
            }
        }
        CardQuery::And(items) | CardQuery::Or(items) => {
            for q in items {
                collect_zones_from_query(q, out);
            }
        }
        CardQuery::Except(base, _) => collect_zones_from_query(base, out),
        CardQuery::NamedCard(_)
        | CardQuery::Archetype { .. }
        | CardQuery::MentionsCard(_)
        | CardQuery::Attribute(_)
        | CardQuery::Race(_)
        | CardQuery::LevelRankLink { .. }
        | CardQuery::Stat { .. }
        | CardQuery::TextContains(_) => {}
    }
}

fn push_unique_zone(out: &mut Vec<DuelZone>, z: DuelZone) {
    let norm = match z {
        DuelZone::XyzMaterial => DuelZone::MonsterZone,
        other => other,
    };
    if !out.contains(&norm) {
        out.push(norm);
    }
}

fn infer_item_class_zones(ic: AffectedItemClass, out: &mut Vec<DuelZone>) {
    match ic {
        AffectedItemClass::Monster
        | AffectedItemClass::MainDeckMonster
        | AffectedItemClass::Token => {
            push_unique_zone(out, DuelZone::MonsterZone);
        }
        AffectedItemClass::ExtraDeckMonster => {
            push_unique_zone(out, DuelZone::ExtraDeck);
            push_unique_zone(out, DuelZone::MonsterZone);
        }
        AffectedItemClass::SpellTrap => {
            push_unique_zone(out, DuelZone::SpellTrapZone);
        }
        AffectedItemClass::AnyCard => {
            push_unique_zone(out, DuelZone::MonsterZone);
            push_unique_zone(out, DuelZone::SpellTrapZone);
        }
        AffectedItemClass::HandCard => {
            push_unique_zone(out, DuelZone::Hand);
        }
        AffectedItemClass::TopOfDeck => {
            push_unique_zone(out, DuelZone::Deck);
        }
        AffectedItemClass::Unspecified => {}
    }
}

fn infer_protection_item_class_zones(
    ic: AffectedItemClass,
    card_type: Option<CardType>,
    targets_self: bool,
    out: &mut Vec<DuelZone>,
) {
    let is_non_pendulum_monster = card_type.is_some_and(|ct| ct.is_monster() && !ct.is_pendulum());
    let is_self_monster = targets_self && card_type.is_some_and(|ct| ct.is_monster());
    if ic == AffectedItemClass::AnyCard && (is_non_pendulum_monster || is_self_monster) {
        push_unique_zone(out, DuelZone::MonsterZone);
        return;
    }
    infer_item_class_zones(ic, out);
}

fn infer_negate_scope_zones(scope: NegateScope, out: &mut Vec<DuelZone>) {
    match scope {
        NegateScope::MonsterEffect
        | NegateScope::BoardCardEffects
        | NegateScope::Summon
        | NegateScope::Attack => push_unique_zone(out, DuelZone::MonsterZone),
        NegateScope::SpellTrapCardOrEffect => push_unique_zone(out, DuelZone::SpellTrapZone),
        NegateScope::OmniCardOrEffect
        | NegateScope::ConditionalCardOrEffect
        | NegateScope::ActivationOnly => {
            push_unique_zone(out, DuelZone::MonsterZone);
            push_unique_zone(out, DuelZone::SpellTrapZone);
        }
        NegateScope::None => {}
    }
}

fn resolve_damage_prevention_sides(sub: &ResolutionSubClause) -> &'static [BoardSide] {
    match sub.location_semantics.actor {
        ClauseActor::Opponent => &[BoardSide::Opponent],
        ClauseActor::Both => &[BoardSide::Player, BoardSide::Opponent],
        ClauseActor::You => &[BoardSide::Player],
    }
}

fn resolve_protection_sides(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    prior_sub_ctrl: Option<TargetController>,
) -> &'static [BoardSide] {
    let has_card_protection = sub.is_unaffected
        || sub.is_target_immune
        || sub.is_destruction_immune
        || sub.is_battle_indestructible
        || sub.is_attack_target_immune;

    let cost_ctrl = sent
        .cost_or_target
        .as_ref()
        .map(|c| c.target_controller)
        .unwrap_or(TargetController::Any);
    let from_ctrl = sub.location_semantics.explicit_from_controller;
    let to_ctrl = sub.location_semantics.explicit_to_controller;
    let anaphoric_prior_player = sub.location_semantics.is_anaphoric_object
        && matches!(
            prior_sub_ctrl,
            Some(TargetController::SelfControl | TargetController::SelfCard)
        );

    // When both players are the prohibited actors on a symmetric card-protection clause (e.g.,
    // "neither player can target monsters their opponent controls" -> actor=Both,
    // explicit_from_controller=OpponentControl), shield both sides unless the protected card is
    // explicitly Player-owned (e.g., "Neither player can target this card with card effects",
    // or an anaphoric sibling clause referring back to "[X] you control").
    if has_card_protection
        && sub.location_semantics.actor == ClauseActor::Both
        && !matches!(
            from_ctrl,
            TargetController::SelfCard | TargetController::SelfControl
        )
        && !matches!(
            to_ctrl,
            TargetController::SelfCard | TargetController::SelfControl
        )
        && !matches!(
            cost_ctrl,
            TargetController::SelfCard | TargetController::SelfControl
        )
        && !anaphoric_prior_player
    {
        return &[BoardSide::Player, BoardSide::Opponent];
    }

    // When `sent.cost_or_target` or an anaphoric prior sibling sub-clause explicitly identifies
    // Player-owned cards (`SelfControl` / `SelfCard`), do not let
    // `explicit_from_controller == OpponentControl | Either` (which names the opponent's
    // attacking monster or card effect source) override the Player-owned target.
    if has_card_protection
        && (matches!(
            cost_ctrl,
            TargetController::SelfControl | TargetController::SelfCard
        ) || anaphoric_prior_player)
        && matches!(
            from_ctrl,
            TargetController::OpponentControl | TargetController::Either
        )
        && to_ctrl != TargetController::OpponentControl
    {
        return &[BoardSide::Player];
    }

    // When `sent.cost_or_target` explicitly targets any card on the field (`AllOnField`) and the
    // protection sub-clause refers anaphorically to that target while mentioning an opponent source,
    // preserve symmetric shields across both sides (e.g. Aqua Story - Urashima).
    if has_card_protection
        && cost_ctrl == TargetController::AllOnField
        && sub.location_semantics.is_anaphoric_object
        && matches!(
            from_ctrl,
            TargetController::OpponentControl | TargetController::Either
        )
        && to_ctrl != TargetController::OpponentControl
    {
        return &[BoardSide::Player, BoardSide::Opponent];
    }

    let ctrl = if from_ctrl.is_specified() {
        from_ctrl
    } else if to_ctrl.is_specified() {
        to_ctrl
    } else if cost_ctrl.is_specified() {
        cost_ctrl
    } else if anaphoric_prior_player {
        TargetController::SelfControl
    } else {
        TargetController::Any
    };

    let cost_targets_opponent = sent
        .cost_or_target
        .as_ref()
        .is_some_and(|c| c.targets && c.target_controller == TargetController::OpponentControl);

    // Across all card-protection flags (`is_unaffected`, `is_target_immune`,
    // `is_destruction_immune`, `is_battle_indestructible`, `is_attack_target_immune`), clauses
    // like "cannot be destroyed by battle with an opponent's monster", "cannot be destroyed by
    // your opponent's card effects", "your opponent cannot target ... you control", or "unaffected
    // by your opponent's effects" set `explicit_from_controller` to `OpponentControl` or `Either`
    // for the prohibited attacker/effect source. Keep the shield on Player's side unless both
    // players are actors or the opponent's cards are explicitly targeted.
    if has_card_protection
        && matches!(
            ctrl,
            TargetController::OpponentControl | TargetController::Either
        )
        && matches!(
            from_ctrl,
            TargetController::OpponentControl | TargetController::Either
        )
        && sub.location_semantics.actor != ClauseActor::Both
        && to_ctrl != TargetController::OpponentControl
        && !cost_targets_opponent
    {
        return &[BoardSide::Player];
    }

    match ctrl {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::AllOnField | TargetController::Either => {
            &[BoardSide::Player, BoardSide::Opponent]
        }
        TargetController::SelfControl | TargetController::SelfCard => &[BoardSide::Player],
        TargetController::Any => match sub.location_semantics.actor {
            ClauseActor::Both => &[BoardSide::Player, BoardSide::Opponent],
            // Pure damage prevention is handled separately via `resolve_damage_prevention_sides`,
            // so `ClauseActor::Opponent` names the prohibited opponent acting against Player's cards.
            ClauseActor::Opponent | ClauseActor::You => &[BoardSide::Player],
        },
    }
}

fn resolve_floodgate_sides(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    prior_ctrl: Option<TargetController>,
) -> &'static [BoardSide] {
    let ctrl = if sub
        .location_semantics
        .explicit_from_controller
        .is_specified()
    {
        sub.location_semantics.explicit_from_controller
    } else if sub.location_semantics.explicit_to_controller.is_specified() {
        sub.location_semantics.explicit_to_controller
    } else if let Some(cost) = &sent.cost_or_target {
        if cost.target_controller.is_specified() {
            cost.target_controller
        } else {
            prior_ctrl.unwrap_or(TargetController::Any)
        }
    } else {
        prior_ctrl.unwrap_or(TargetController::Any)
    };

    match ctrl {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::SelfControl | TargetController::SelfCard => {
            if sub.is_floodgate {
                &[BoardSide::Player, BoardSide::Opponent]
            } else {
                &[BoardSide::Player]
            }
        }
        TargetController::AllOnField | TargetController::Either => {
            &[BoardSide::Player, BoardSide::Opponent]
        }
        TargetController::Any => match sub.location_semantics.actor {
            ClauseActor::Opponent => &[BoardSide::Opponent],
            ClauseActor::Both => &[BoardSide::Player, BoardSide::Opponent],
            ClauseActor::You => {
                if sent
                    .condition
                    .as_ref()
                    .is_some_and(|c| c.is_opponent_trigger)
                    && !sub.is_floodgate
                {
                    &[BoardSide::Opponent]
                } else {
                    &[BoardSide::Player, BoardSide::Opponent]
                }
            }
        },
    }
}

fn upsert_shield(
    shields: &mut Vec<AuraShieldSpec>,
    kind: AuraProtectionKind,
    side: BoardSide,
    zone: DuelZone,
) {
    let bit = protection_bit(kind);
    if let Some(existing) = shields
        .iter_mut()
        .find(|s| s.side == side && s.zone == zone)
    {
        existing.flags_mask |= bit;
        if kind.priority() > existing.primary_kind.priority() {
            existing.primary_kind = kind;
        }
        existing.badge_label =
            combined_protection_badge(existing.primary_kind, existing.flags_mask);
    } else {
        shields.push(AuraShieldSpec {
            primary_kind: kind,
            flags_mask: bit,
            side,
            zone,
            badge_label: kind.short_badge(),
        });
    }
}

fn upsert_lock(
    locks: &mut Vec<AuraLockSpec>,
    kind: AuraFloodgateKind,
    side: BoardSide,
    zone: DuelZone,
    is_self_lock: bool,
    locked_slot_count: u8,
) {
    let badge_label = if is_self_lock {
        "SELF LOCK"
    } else if kind == AuraFloodgateKind::ZoneLock {
        match locked_slot_count {
            3 => "LOCK ×3",
            2 => "LOCK ×2",
            _ => "ZONE LOCKED",
        }
    } else {
        kind.short_badge()
    };

    if let Some(existing) = locks
        .iter_mut()
        .find(|l| l.side == side && l.zone == zone && l.is_self_lock == is_self_lock)
    {
        if kind == AuraFloodgateKind::ZoneLock {
            existing.kind = AuraFloodgateKind::ZoneLock;
            existing.locked_slot_count = existing.locked_slot_count.max(locked_slot_count);
            existing.badge_label = badge_label;
        } else if existing.kind == AuraFloodgateKind::GenericFloodgate {
            existing.kind = kind;
            existing.badge_label = badge_label;
        }
    } else {
        locks.push(AuraLockSpec {
            kind,
            side,
            zone,
            is_self_lock,
            locked_slot_count,
            badge_label,
        });
    }
}

fn push_unique_redirect(
    redirects: &mut Vec<AuraRedirectSpec>,
    side: BoardSide,
    dest: AuraRedirectDest,
) {
    let spec = AuraRedirectSpec { side, dest };
    if !redirects.contains(&spec) {
        redirects.push(spec);
    }
}

fn push_unique_rule(rules: &mut Vec<AuraRuleModifierKind>, kind: AuraRuleModifierKind) {
    if !rules.contains(&kind) {
        rules.push(kind);
    }
}

fn push_unique_origin(origins: &mut Vec<SelfOriginKind>, kind: SelfOriginKind) {
    if !origins.contains(&kind) {
        origins.push(kind);
    }
}

fn collect_zones_from_leaves(leaves: &[AnnotatedSpan], out: &mut Vec<DuelZone>) {
    for leaf in leaves {
        if let EntitySpan::Requirement { query, .. } = &leaf.entity {
            collect_zones_from_query(query, out);
        }
    }
}

fn infer_sub_clause_zones(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    fallback_block_zones: &[DuelZone],
    card_type: Option<CardType>,
    is_boardwide_floodgate: bool,
) -> Vec<DuelZone> {
    let mut zones = Vec::with_capacity(3);
    for q in &sub.queries {
        collect_zones_from_query(q, &mut zones);
    }
    collect_zones_from_leaves(&sub.leaves, &mut zones);
    for st in &sub.visual_steps {
        let mut step_yielded_concrete = false;
        for &fz in &st.from_zones {
            if fz != DuelZone::Field {
                push_unique_zone(&mut zones, fz);
                step_yielded_concrete = true;
            }
        }
        if let Some(tz) = st.to_zone {
            if tz != DuelZone::Field {
                push_unique_zone(&mut zones, tz);
                step_yielded_concrete = true;
            }
        }
        if !step_yielded_concrete {
            infer_item_class_zones(st.item_class, &mut zones);
        }
    }
    infer_negate_scope_zones(sub.passive_negate_scope, &mut zones);

    if zones.is_empty() {
        if let Some(cost) = &sent.cost_or_target {
            for &tz in &cost.target_zones {
                if tz != DuelZone::Field {
                    push_unique_zone(&mut zones, tz);
                }
            }
            for q in &cost.queries {
                collect_zones_from_query(q, &mut zones);
            }
            collect_zones_from_leaves(&cost.leaves, &mut zones);
            if zones.is_empty() {
                infer_item_class_zones(cost.target_item_class, &mut zones);
            }
        }
    }
    if zones.is_empty() {
        if let Some(cond) = &sent.condition {
            for q in &cond.queries {
                collect_zones_from_query(q, &mut zones);
            }
            collect_zones_from_leaves(&cond.leaves, &mut zones);
            if zones.is_empty() {
                infer_item_class_zones(cond.context_item_class, &mut zones);
            }
        }
    }
    if zones.is_empty() && !fallback_block_zones.is_empty() {
        for &z in fallback_block_zones {
            push_unique_zone(&mut zones, z);
        }
    }
    if zones.is_empty() {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
        if is_boardwide_floodgate && card_type.is_some_and(|ct| ct.is_spell() || ct.is_trap()) {
            push_unique_zone(&mut zones, DuelZone::SpellTrapZone);
        }
    }
    zones
}

/// Infers candidate protection zones for a card-protection `ResolutionSubClause` strictly from
/// structured IR fields, preventing `AffectedItemClass::AnyCard` on non-Pendulum monsters,
/// auxiliary `ChangeStat` steps, or `Equip` steps from leaking `DuelZone::SpellTrapZone`.
fn infer_protection_zones(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    fallback_block_zones: &[DuelZone],
    card_type: Option<CardType>,
) -> Vec<DuelZone> {
    let mut zones = Vec::with_capacity(3);
    for q in &sub.queries {
        collect_zones_from_query(q, &mut zones);
    }
    collect_zones_from_leaves(&sub.leaves, &mut zones);

    let cost_targets_monster = sent.cost_or_target.as_ref().is_some_and(|c| {
        c.targets
            && matches!(
                c.target_item_class,
                AffectedItemClass::Monster
                    | AffectedItemClass::MainDeckMonster
                    | AffectedItemClass::ExtraDeckMonster
                    | AffectedItemClass::Token
            )
    });

    for st in &sub.visual_steps {
        let mut step_yielded_concrete = false;
        for &fz in &st.from_zones {
            if fz != DuelZone::Field {
                push_unique_zone(&mut zones, fz);
                step_yielded_concrete = true;
            }
        }
        if let Some(tz) = st.to_zone {
            if tz != DuelZone::Field && st.move_reason != Some(MoveReason::Equip) {
                push_unique_zone(&mut zones, tz);
                step_yielded_concrete = true;
            }
        }
        if !step_yielded_concrete {
            if cost_targets_monster
                && st.action == ActionKind::ChangeStat
                && matches!(
                    st.item_class,
                    AffectedItemClass::SpellTrap | AffectedItemClass::AnyCard
                )
            {
                push_unique_zone(&mut zones, DuelZone::MonsterZone);
            } else {
                infer_protection_item_class_zones(
                    st.item_class,
                    card_type,
                    st.targets_self,
                    &mut zones,
                );
            }
        }
    }
    infer_negate_scope_zones(sub.passive_negate_scope, &mut zones);

    if zones.is_empty() {
        if let Some(cost) = &sent.cost_or_target {
            if cost.targets {
                for &tz in &cost.target_zones {
                    if tz != DuelZone::Field {
                        push_unique_zone(&mut zones, tz);
                    }
                }
                for q in &cost.queries {
                    collect_zones_from_query(q, &mut zones);
                }
                collect_zones_from_leaves(&cost.leaves, &mut zones);
                if zones.is_empty() {
                    if cost.target_controller != TargetController::SelfCard {
                        infer_item_class_zones(cost.target_item_class, &mut zones);
                    } else {
                        infer_protection_item_class_zones(
                            cost.target_item_class,
                            card_type,
                            true,
                            &mut zones,
                        );
                    }
                }
            }
        }
    }
    if zones.is_empty() {
        if let Some(cond) = &sent.condition {
            let skip_opponent_trigger_cond = cond.is_opponent_trigger
                && card_type.is_some_and(|ct| ct.is_monster() && !ct.is_pendulum());
            if !skip_opponent_trigger_cond {
                for q in &cond.queries {
                    collect_zones_from_query(q, &mut zones);
                }
                collect_zones_from_leaves(&cond.leaves, &mut zones);
                if zones.is_empty() {
                    infer_protection_item_class_zones(
                        cond.context_item_class,
                        card_type,
                        false,
                        &mut zones,
                    );
                }
            }
        }
    }
    if zones.is_empty() && !fallback_block_zones.is_empty() {
        for &z in fallback_block_zones {
            push_unique_zone(&mut zones, z);
        }
    }
    if zones.is_empty() {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
    }
    zones
}

/// Normalizes inferred protection zones to on-field zones only.
/// Fusion/Synchro/Xyz/Link monster queries yield `DuelZone::ExtraDeck`, which refers to
/// on-field monsters (`DuelZone::MonsterZone`) when protected from targeting/destruction/battle/effects.
fn normalize_protection_zones(
    raw_zones: Vec<DuelZone>,
    card_type: Option<CardType>,
    monster_only_protection: bool,
) -> Vec<DuelZone> {
    if monster_only_protection {
        return vec![DuelZone::MonsterZone];
    }
    let mut normalized = Vec::with_capacity(raw_zones.len().max(1));
    for z in raw_zones {
        let mapped = match z {
            DuelZone::ExtraDeck | DuelZone::XyzMaterial => DuelZone::MonsterZone,
            DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field => z,
            // Protection domes only shield on-field cards, never GY/Hand/Deck/Banished.
            DuelZone::GY | DuelZone::Hand | DuelZone::Deck | DuelZone::Banished => continue,
        };
        if !normalized.contains(&mapped) {
            normalized.push(mapped);
        }
    }
    if normalized.is_empty() {
        normalized.push(
            if card_type.is_some_and(|ct| ct.contains(CardType::FIELD)) {
                DuelZone::Field
            } else if card_type.is_some_and(|ct| {
                (ct.is_spell() || ct.is_trap()) && ct.contains(CardType::CONTINUOUS)
            }) {
                DuelZone::SpellTrapZone
            } else {
                DuelZone::MonsterZone
            },
        );
    }
    normalized
}

/// Infers self-lock zones strictly from the self-lock `ResolutionSubClause` itself,
/// preventing unrelated cost/condition/sibling-clause zones (such as GY costs or Hand discards)
/// from leaking into the self-lock barrier.
fn infer_self_lock_zones(sub: &ResolutionSubClause) -> Vec<DuelZone> {
    let mut zones = Vec::with_capacity(2);
    for q in &sub.queries {
        collect_zones_from_query(q, &mut zones);
    }
    collect_zones_from_leaves(&sub.leaves, &mut zones);
    for st in &sub.visual_steps {
        for &fz in &st.from_zones {
            if fz != DuelZone::Field {
                push_unique_zone(&mut zones, fz);
            }
        }
        if let Some(tz) = st.to_zone {
            if tz != DuelZone::Field {
                push_unique_zone(&mut zones, tz);
            }
        }
        infer_item_class_zones(st.item_class, &mut zones);
    }
    infer_negate_scope_zones(sub.passive_negate_scope, &mut zones);
    if zones.is_empty() {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
    }
    zones
}

fn detect_gy_redirect_dest(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
) -> Option<(AuraRedirectDest, &'static [BoardSide])> {
    for st in &sub.visual_steps {
        if st.action != ActionKind::Move {
            continue;
        }
        let dest = if sub.is_floodgate
            && st.move_reason == Some(MoveReason::Banish)
            && st.to_zone == Some(DuelZone::Banished)
        {
            Some(AuraRedirectDest::Banished)
        } else if st.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
            && st.to_zone == Some(DuelZone::Deck)
            && st.from_zones.contains(&DuelZone::GY)
            && (sub.is_floodgate || !sent.is_activated())
        {
            Some(AuraRedirectDest::Deck)
        } else {
            None
        };

        if let Some(d) = dest {
            let explicit_ctrl = if sub
                .location_semantics
                .explicit_from_controller
                .is_specified()
            {
                sub.location_semantics.explicit_from_controller
            } else if sub.location_semantics.explicit_to_controller.is_specified() {
                sub.location_semantics.explicit_to_controller
            } else {
                TargetController::Any
            };
            let sides: &'static [BoardSide] = match explicit_ctrl {
                TargetController::OpponentControl => &[BoardSide::Opponent],
                TargetController::SelfControl | TargetController::SelfCard => &[BoardSide::Player],
                _ => &[BoardSide::Player, BoardSide::Opponent],
            };
            return Some((d, sides));
        }
    }
    None
}

fn classify_floodgate_kind(sub: &ResolutionSubClause, zones: &[DuelZone]) -> AuraFloodgateKind {
    if sub.passive_negate_scope != NegateScope::None {
        return AuraFloodgateKind::ActivationLock;
    }
    for st in &sub.visual_steps {
        match st.action {
            ActionKind::Move => match st.move_reason {
                Some(MoveReason::Banish) => return AuraFloodgateKind::BanishLock,
                Some(MoveReason::SpecialSummon | MoveReason::NormalSummon) => {
                    return AuraFloodgateKind::SummonLock;
                }
                _ => {}
            },
            ActionKind::BattleModifier => return AuraFloodgateKind::AttackLock,
            ActionKind::Negate => return AuraFloodgateKind::ActivationLock,
            _ => {}
        }
    }
    if zones.contains(&DuelZone::Banished) || zones.contains(&DuelZone::GY) {
        AuraFloodgateKind::BanishLock
    } else if zones.contains(&DuelZone::ExtraDeck) {
        AuraFloodgateKind::SummonLock
    } else if zones.contains(&DuelZone::SpellTrapZone) && !zones.contains(&DuelZone::MonsterZone) {
        AuraFloodgateKind::ActivationLock
    } else {
        AuraFloodgateKind::GenericFloodgate
    }
}

fn count_sentence_visual_steps_local(sent: &ParsedSentence) -> usize {
    let c = sent
        .condition
        .as_ref()
        .map(|x| x.visual_steps.len())
        .unwrap_or(0);
    let cost = sent
        .cost_or_target
        .as_ref()
        .map(|x| x.visual_steps.len())
        .unwrap_or(0);
    let res: usize = sent
        .resolution
        .sub_clauses
        .iter()
        .map(|s| s.visual_steps.len())
        .sum();
    c + cost + res
}

fn collect_sentence_origins(
    sent: &ParsedSentence,
    card_type: Option<CardType>,
    origins: &mut Vec<SelfOriginKind>,
) {
    let is_extra_deck = card_type.is_some_and(|ct| ct.is_extra_deck());
    let is_spell_or_trap = card_type.is_some_and(|ct| ct.is_spell() || ct.is_trap());

    if sent.is_trap_hand_activation && !is_extra_deck {
        push_unique_origin(origins, SelfOriginKind::Hand);
    }
    if sent.is_trap_set_turn_activation {
        return;
    }

    let cond_self_on_field = sent.condition.as_ref().is_some_and(|c| c.self_on_field);
    let cost_has_explicit_off_field_self = sent.cost_or_target.as_ref().is_some_and(|c| {
        c.activates_from_hand_self
            || c.banishes_self_from_gy
            || c.visual_steps
                .iter()
                .any(|st| st.targets_self && st.move_reason == Some(MoveReason::Discard))
    });
    if cond_self_on_field && !cost_has_explicit_off_field_self {
        return;
    }

    let mut cond_has_explicit_self_loc = false;
    if let Some(cond) = &sent.condition {
        if cond.self_in_hand && !is_extra_deck {
            push_unique_origin(origins, SelfOriginKind::Hand);
            cond_has_explicit_self_loc = true;
        }
        if cond.self_in_gy || (cond.is_gy_or_banished_self && !cond.self_in_banished) {
            push_unique_origin(origins, SelfOriginKind::Gy);
            cond_has_explicit_self_loc = true;
        }
        if cond.self_in_banished {
            push_unique_origin(origins, SelfOriginKind::Banished);
            cond_has_explicit_self_loc = true;
        }
    }

    if let Some(cost) = &sent.cost_or_target {
        if cost.activates_from_hand_self && !is_extra_deck {
            push_unique_origin(origins, SelfOriginKind::Hand);
        }
        if cost.banishes_self_from_gy {
            push_unique_origin(origins, SelfOriginKind::Gy);
        }
        for st in &cost.visual_steps {
            if st.targets_self {
                if (st.move_reason == Some(MoveReason::Discard)
                    || st.from_zones.contains(&DuelZone::Hand))
                    && !is_extra_deck
                {
                    push_unique_origin(origins, SelfOriginKind::Hand);
                }
                if st.from_zones.contains(&DuelZone::GY) {
                    push_unique_origin(origins, SelfOriginKind::Gy);
                }
                if st.from_zones.contains(&DuelZone::Banished) {
                    push_unique_origin(origins, SelfOriginKind::Banished);
                }
            }
        }
    }

    for sub in &sent.resolution.sub_clauses {
        for st in &sub.visual_steps {
            if st.sub_detail == SubActionDetail::ActivateFromHandRule && !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
            if !st.targets_self || st.is_self_summon_drawback {
                continue;
            }
            let is_self_origin_move = st.move_reason == Some(MoveReason::SpecialSummon)
                || (sent.is_destruction_replacement && st.move_reason == Some(MoveReason::Banish));
            if !is_self_origin_move {
                continue;
            }
            if cond_has_explicit_self_loc && st.move_reason == Some(MoveReason::SpecialSummon) {
                continue;
            }
            if st.move_reason == Some(MoveReason::SpecialSummon)
                && st.from_zones.len() > 1
                && !st.is_disjunctive
            {
                continue;
            }
            let allow_hand_from_resolution = !is_extra_deck
                && !(is_spell_or_trap && st.move_reason == Some(MoveReason::SpecialSummon));
            if allow_hand_from_resolution && st.from_zones.contains(&DuelZone::Hand) {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
            if st.from_zones.contains(&DuelZone::GY) {
                push_unique_origin(origins, SelfOriginKind::Gy);
            }
            if st.from_zones.contains(&DuelZone::Banished) {
                push_unique_origin(origins, SelfOriginKind::Banished);
            }
            if st.from_zones.contains(&DuelZone::Deck) && !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Deck);
            }
            if st.from_zones.contains(&DuelZone::ExtraDeck) && is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::ExtraDeck);
            }
        }
    }
}

fn collect_recipe_location_origins(
    loc: RecipeLocation,
    card_type: Option<CardType>,
    origins: &mut Vec<SelfOriginKind>,
) {
    let is_extra_deck = card_type.is_some_and(|ct| ct.is_extra_deck());
    match loc {
        RecipeLocation::Hand => {
            if !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
        }
        RecipeLocation::Gy => push_unique_origin(origins, SelfOriginKind::Gy),
        RecipeLocation::Banished => push_unique_origin(origins, SelfOriginKind::Banished),
        RecipeLocation::HandOrGy => {
            if !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
            push_unique_origin(origins, SelfOriginKind::Gy);
        }
        RecipeLocation::HandOrField => {
            if !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
        }
        RecipeLocation::FieldOrGy => push_unique_origin(origins, SelfOriginKind::Gy),
        RecipeLocation::GyOrBanished => {
            push_unique_origin(origins, SelfOriginKind::Gy);
            push_unique_origin(origins, SelfOriginKind::Banished);
        }
        RecipeLocation::ExtraDeckOrGy => {
            if is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::ExtraDeck);
            }
            push_unique_origin(origins, SelfOriginKind::Gy);
        }
        RecipeLocation::FieldOrDefault => {}
    }
}

fn format_zone_tag_for_sides(sides: &[BoardSide], zone: DuelZone) -> String {
    let z = match zone {
        DuelZone::MonsterZone | DuelZone::XyzMaterial => "Monster Zone",
        DuelZone::SpellTrapZone => "Spell & Trap Zone",
        DuelZone::Field => "Field Zone",
        DuelZone::Hand => "Hand",
        DuelZone::Deck => "Deck",
        DuelZone::ExtraDeck => "Extra Deck",
        DuelZone::GY => "GY",
        DuelZone::Banished => "Banished",
    };
    if sides.len() == 2 {
        format!("Both {z}s")
    } else if sides.first() == Some(&BoardSide::Opponent) {
        format!("Opp {z}")
    } else {
        format!("Your {z}")
    }
}

/// Extracts all continuous/passive auras, floodgates, physical zone locks, protections,
/// GY redirects, rule modifiers, and self-activation origin beacons strictly from the
/// structured `CardDocument`, `CardGist`, and `VisualStep` IR.
pub fn extract_board_aura_state(
    doc: Option<&CardDocument>,
    gist: Option<&CardGist>,
    visual_steps: &[VisualStep],
    card_type: Option<CardType>,
    active_range: (usize, usize),
) -> BoardAuraState {
    let mut state = BoardAuraState::default();

    let active_has_prevent_damage_step =
        if active_range.1 > 0 && active_range.0 < visual_steps.len() {
            let end = (active_range.0 + active_range.1).min(visual_steps.len());
            visual_steps[active_range.0..end]
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::PreventDamage)
        } else {
            false
        };

    let mut active_effect_origins: Vec<SelfOriginKind> = Vec::new();
    let mut card_wide_origins: Vec<SelfOriginKind> = Vec::new();

    if let Some(doc) = doc {
        let mut step_cursor = 0usize;
        // Track an immediately preceding non-activated empty-step selection sentence
        // (e.g. Ojama King / Ground Collapse `"Select 2 Main Monster Zones on the field."`)
        // across consecutive `NumberedEffect` blocks for ZoneLock inheritance.
        let mut prior_empty_selection_ctrl: Option<TargetController> = None;
        let mut saw_prior_empty_selection = false;
        for block in doc.all_blocks() {
            match block {
                Block::SummonCondition {
                    summons_from_gy_or_banished,
                    has_self_lock,
                    visual_steps: blk_steps,
                    ..
                }
                | Block::InherentSummon {
                    summons_from_gy_or_banished,
                    has_self_lock,
                    visual_steps: blk_steps,
                    ..
                } => {
                    let blk_start = step_cursor;
                    let blk_end = blk_start + blk_steps.len();
                    step_cursor = blk_end;

                    let is_active_block = active_range.1 > 0
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;

                    if *summons_from_gy_or_banished {
                        push_unique_origin(&mut card_wide_origins, SelfOriginKind::Gy);
                        if is_active_block {
                            push_unique_origin(&mut active_effect_origins, SelfOriginKind::Gy);
                        }
                    }
                    for st in blk_steps {
                        if st.targets_self && !st.is_self_summon_drawback {
                            if st.from_zones.contains(&DuelZone::Hand)
                                && !card_type.is_some_and(|ct| ct.is_extra_deck())
                            {
                                push_unique_origin(&mut card_wide_origins, SelfOriginKind::Hand);
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::Hand,
                                    );
                                }
                            }
                            if st.from_zones.contains(&DuelZone::GY) {
                                push_unique_origin(&mut card_wide_origins, SelfOriginKind::Gy);
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::Gy,
                                    );
                                }
                            }
                            if st.from_zones.contains(&DuelZone::Banished) {
                                push_unique_origin(
                                    &mut card_wide_origins,
                                    SelfOriginKind::Banished,
                                );
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::Banished,
                                    );
                                }
                            }
                        }
                    }
                    if *has_self_lock {
                        upsert_lock(
                            &mut state.locks,
                            AuraFloodgateKind::SummonLock,
                            BoardSide::Player,
                            DuelZone::MonsterZone,
                            true,
                            0,
                        );
                    }
                }
                Block::RestrictionBlock { is_self_lock, .. } => {
                    if *is_self_lock {
                        upsert_lock(
                            &mut state.locks,
                            AuraFloodgateKind::SummonLock,
                            BoardSide::Player,
                            DuelZone::MonsterZone,
                            true,
                            0,
                        );
                    }
                }
                Block::NumberedEffect {
                    sentences,
                    bullets,
                    trailing_sentences,
                    ..
                } => {
                    let is_umbrella_negator = sentences
                        .iter()
                        .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));

                    let blk_start = step_cursor;
                    let mut blk_steps = 0usize;
                    for s in sentences {
                        blk_steps += count_sentence_visual_steps_local(s);
                    }
                    if !is_umbrella_negator {
                        for b in bullets {
                            for s in b.all_sentences() {
                                blk_steps += count_sentence_visual_steps_local(s);
                            }
                        }
                    }
                    for s in trailing_sentences {
                        blk_steps += count_sentence_visual_steps_local(s);
                    }
                    let blk_end = blk_start + blk_steps;
                    step_cursor = blk_end;

                    let is_active_block = active_range.1 > 0
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;

                    // Track explicit zones mentioned in the block (e.g. Anti-Spell Fragrance's Set Spell step),
                    // keeping a stricter protection-zone view that excludes `AnyCard` self-moves/battle-modifiers
                    // and `Equip` destination slots (`SpellTrapZone`) from leaking onto monster protection shields.
                    let mut block_inferred_zones: Vec<DuelZone> = Vec::new();
                    let mut block_protection_zones: Vec<DuelZone> = Vec::new();
                    for s in sentences.iter() {
                        for sub in &s.resolution.sub_clauses {
                            for q in &sub.queries {
                                collect_zones_from_query(q, &mut block_inferred_zones);
                                collect_zones_from_query(q, &mut block_protection_zones);
                            }
                            collect_zones_from_leaves(&sub.leaves, &mut block_inferred_zones);
                            collect_zones_from_leaves(&sub.leaves, &mut block_protection_zones);
                            for st in &sub.visual_steps {
                                let mut concrete = false;
                                if let Some(tz) = st.to_zone {
                                    if tz != DuelZone::Field {
                                        push_unique_zone(&mut block_inferred_zones, tz);
                                        concrete = true;
                                    }
                                }
                                if !concrete {
                                    infer_item_class_zones(
                                        st.item_class,
                                        &mut block_inferred_zones,
                                    );
                                }

                                if st.move_reason == Some(MoveReason::Equip) {
                                    infer_protection_item_class_zones(
                                        st.item_class,
                                        card_type,
                                        st.targets_self,
                                        &mut block_protection_zones,
                                    );
                                } else {
                                    let mut prot_concrete = false;
                                    for &fz in &st.from_zones {
                                        if fz != DuelZone::Field {
                                            push_unique_zone(&mut block_protection_zones, fz);
                                            prot_concrete = true;
                                        }
                                    }
                                    if let Some(tz) = st.to_zone {
                                        if tz != DuelZone::Field {
                                            push_unique_zone(&mut block_protection_zones, tz);
                                            prot_concrete = true;
                                        }
                                    }
                                    if !prot_concrete && st.action != ActionKind::BattleModifier {
                                        infer_protection_item_class_zones(
                                            st.item_class,
                                            card_type,
                                            st.targets_self,
                                            &mut block_protection_zones,
                                        );
                                    }
                                }
                            }
                        }
                    }

                    let mut preamble_target_zones: Vec<DuelZone> = Vec::new();
                    if !bullets.is_empty() {
                        for s in sentences.iter() {
                            if let Some(cost) = &s.cost_or_target {
                                if cost.targets
                                    && cost.target_controller != TargetController::SelfCard
                                {
                                    let mut cost_zones = Vec::with_capacity(2);
                                    for &tz in &cost.target_zones {
                                        if tz != DuelZone::Field {
                                            push_unique_zone(&mut cost_zones, tz);
                                        }
                                    }
                                    for q in &cost.queries {
                                        collect_zones_from_query(q, &mut cost_zones);
                                    }
                                    collect_zones_from_leaves(&cost.leaves, &mut cost_zones);
                                    if cost_zones.is_empty() {
                                        infer_item_class_zones(
                                            cost.target_item_class,
                                            &mut cost_zones,
                                        );
                                    }
                                    for z in cost_zones {
                                        push_unique_zone(&mut preamble_target_zones, z);
                                    }
                                }
                            }
                        }
                    }

                    let all_block_sentences = sentences
                        .iter()
                        .map(|s| (s, false))
                        .chain(
                            bullets
                                .iter()
                                .filter(|_| !is_umbrella_negator)
                                .flat_map(|b| b.all_sentences())
                                .map(|s| (s, true)),
                        )
                        .chain(trailing_sentences.iter().map(|s| (s, false)));

                    for (sent, is_bullet_sent) in all_block_sentences {
                        collect_sentence_origins(sent, card_type, &mut card_wide_origins);
                        if is_active_block {
                            collect_sentence_origins(sent, card_type, &mut active_effect_origins);
                        }

                        if sent.is_trap_hand_activation {
                            push_unique_rule(
                                &mut state.rule_modifiers,
                                AuraRuleModifierKind::TrapFromHand,
                            );
                        }
                        if sent.is_trap_set_turn_activation {
                            push_unique_rule(
                                &mut state.rule_modifiers,
                                AuraRuleModifierKind::TrapSetTurn,
                            );
                        }
                        if sent.is_destruction_replacement {
                            let mut rep_zones: Vec<DuelZone> = Vec::with_capacity(2);
                            for sub in &sent.resolution.sub_clauses {
                                for q in &sub.queries {
                                    collect_zones_from_query(q, &mut rep_zones);
                                }
                                collect_zones_from_leaves(&sub.leaves, &mut rep_zones);
                            }
                            if let Some(cond) = &sent.condition {
                                for q in &cond.queries {
                                    collect_zones_from_query(q, &mut rep_zones);
                                }
                                collect_zones_from_leaves(&cond.leaves, &mut rep_zones);
                                if rep_zones.is_empty() {
                                    infer_protection_item_class_zones(
                                        cond.context_item_class,
                                        card_type,
                                        false,
                                        &mut rep_zones,
                                    );
                                }
                            }
                            // Destruction replacement only shields on-field cards (never GY/Hand/Deck/Banished),
                            // normalizing Extra Deck monster filters (Fusion/Synchro/Xyz/Link) to MonsterZone.
                            let rep_zones = normalize_protection_zones(rep_zones, card_type, false);
                            for z in rep_zones {
                                upsert_shield(
                                    &mut state.shields,
                                    AuraProtectionKind::DestructionReplacement,
                                    BoardSide::Player,
                                    z,
                                );
                            }
                        }

                        let mut sent_was_empty_selection = !sent.is_activated()
                            && sent.condition.is_none()
                            && !sent.resolution.sub_clauses.is_empty();
                        let mut sent_selection_ctrl = TargetController::Any;
                        let mut prior_sub_ctrl: Option<TargetController> = None;
                        let sent_has_protection_sub = sent.resolution.sub_clauses.iter().any(|s| {
                            s.is_unaffected
                                || s.is_target_immune
                                || (s.is_destruction_immune && !sent.is_destruction_replacement)
                                || s.is_battle_indestructible
                                || s.is_attack_target_immune
                                || (s.is_damage_prevention && !active_has_prevent_damage_step)
                        });

                        for sub in &sent.resolution.sub_clauses {
                            let prev_sub_ctrl = prior_sub_ctrl;
                            if sub
                                .location_semantics
                                .explicit_from_controller
                                .is_specified()
                            {
                                prior_sub_ctrl =
                                    Some(sub.location_semantics.explicit_from_controller);
                            } else if sub.location_semantics.explicit_to_controller.is_specified() {
                                prior_sub_ctrl =
                                    Some(sub.location_semantics.explicit_to_controller);
                            }

                            if !sub.visual_steps.is_empty()
                                || !sub.queries.is_empty()
                                || sub.polarity != ClausePolarity::ActiveAction
                                || sub.is_floodgate
                                || sub.is_self_lock
                                || sub.is_extra_normal_summon
                                || sub.is_unrespondable
                                || sub.location_semantics.explicit_from_controller
                                    == TargetController::SelfCard
                            {
                                sent_was_empty_selection = false;
                            }
                            if sub
                                .location_semantics
                                .explicit_from_controller
                                .is_specified()
                            {
                                sent_selection_ctrl =
                                    sub.location_semantics.explicit_from_controller;
                            }

                            // 1. Rule Modifiers
                            if sub.is_unrespondable || sub.polarity == ClausePolarity::Unrespondable
                            {
                                push_unique_rule(
                                    &mut state.rule_modifiers,
                                    AuraRuleModifierKind::Unrespondable,
                                );
                            }
                            if sub.is_extra_normal_summon {
                                push_unique_rule(
                                    &mut state.rule_modifiers,
                                    AuraRuleModifierKind::ExtraNormalSummon,
                                );
                            }
                            if sub
                                .visual_steps
                                .iter()
                                .any(|st| st.sub_detail == SubActionDetail::ActivateFromHandRule)
                            {
                                push_unique_rule(
                                    &mut state.rule_modifiers,
                                    AuraRuleModifierKind::TrapFromHand,
                                );
                            }

                            // 2. GY-Replacement Detour Streams (Macro Cosmos, Dimensional Fissure,
                            //    Dimension Shifter, Amazoness Trainee)
                            if let Some((dest, sides)) = detect_gy_redirect_dest(sent, sub) {
                                for &side in sides {
                                    push_unique_redirect(&mut state.redirects, side, dest);
                                }
                                continue;
                            }

                            // 3. Protections & Immunities
                            let has_card_protection = sub.is_unaffected
                                || sub.is_target_immune
                                || (sub.is_destruction_immune && !sent.is_destruction_replacement)
                                || sub.is_battle_indestructible
                                || sub.is_attack_target_immune;
                            let has_damage_prevention =
                                sub.is_damage_prevention && !active_has_prevent_damage_step;
                            let has_protection = has_card_protection || has_damage_prevention;

                            if has_card_protection {
                                let sides = resolve_protection_sides(sent, sub, prev_sub_ctrl);
                                let fallback_zones: &[DuelZone] = if is_bullet_sent
                                    && sent.cost_or_target.is_none()
                                    && !preamble_target_zones.is_empty()
                                {
                                    &preamble_target_zones
                                } else {
                                    &block_protection_zones
                                };
                                let raw_zones =
                                    infer_protection_zones(sent, sub, fallback_zones, card_type);
                                let monster_only_protection = (sub.is_battle_indestructible
                                    || sub.is_attack_target_immune)
                                    && !sub.is_unaffected
                                    && !sub.is_target_immune
                                    && !(sub.is_destruction_immune
                                        && !sent.is_destruction_replacement);
                                let zones = normalize_protection_zones(
                                    raw_zones,
                                    card_type,
                                    monster_only_protection,
                                );
                                for &side in sides {
                                    for &z in &zones {
                                        if sub.is_unaffected {
                                            upsert_shield(
                                                &mut state.shields,
                                                AuraProtectionKind::Unaffected,
                                                side,
                                                z,
                                            );
                                        }
                                        if sub.is_target_immune {
                                            upsert_shield(
                                                &mut state.shields,
                                                AuraProtectionKind::TargetImmune,
                                                side,
                                                z,
                                            );
                                        }
                                        if sub.is_destruction_immune
                                            && !sent.is_destruction_replacement
                                        {
                                            upsert_shield(
                                                &mut state.shields,
                                                AuraProtectionKind::DestructionImmune,
                                                side,
                                                z,
                                            );
                                        }
                                        if sub.is_battle_indestructible
                                            || sub.is_attack_target_immune
                                        {
                                            upsert_shield(
                                                &mut state.shields,
                                                AuraProtectionKind::BattleIndestructible,
                                                side,
                                                z,
                                            );
                                        }
                                    }
                                }
                            }

                            if has_damage_prevention {
                                let dmg_sides = resolve_damage_prevention_sides(sub);
                                for &side in dmg_sides {
                                    upsert_shield(
                                        &mut state.shields,
                                        AuraProtectionKind::DamagePrevention,
                                        side,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }

                            // 4. Physical Zone Locks (Kashtira Shangri-Ira, Ojama King, Ground Collapse)
                            let cost_zone_lock = sent.cost_or_target.as_ref().is_some_and(|c| {
                                !c.targets
                                    && c.visual_steps.is_empty()
                                    && c.target_item_class != AffectedItemClass::Unspecified
                            }) && sub.polarity == ClausePolarity::Prohibition
                                && !sub.is_self_lock
                                && sub.visual_steps.is_empty()
                                && sub.passive_negate_scope == NegateScope::None
                                && !has_protection
                                && !sub.is_unrespondable;

                            let prior_selection_zone_lock = saw_prior_empty_selection
                                && sent.condition.is_none()
                                && sub.polarity == ClausePolarity::Prohibition
                                && !sent_has_protection_sub
                                && (sub.location_semantics.is_anaphoric_object
                                    || (!sub
                                        .location_semantics
                                        .explicit_from_controller
                                        .is_specified()
                                        && !sub
                                            .location_semantics
                                            .explicit_to_controller
                                            .is_specified()))
                                && !sub.is_self_lock
                                && sub.visual_steps.is_empty()
                                && sub.passive_negate_scope == NegateScope::None
                                && sub.queries.is_empty()
                                && !has_protection
                                && !sub.is_unrespondable;

                            if cost_zone_lock || prior_selection_zone_lock {
                                let zones = infer_sub_clause_zones(
                                    sent,
                                    sub,
                                    &block_inferred_zones,
                                    card_type,
                                    false,
                                );
                                let sides = resolve_floodgate_sides(
                                    sent,
                                    sub,
                                    if prior_selection_zone_lock {
                                        prior_empty_selection_ctrl
                                    } else {
                                        None
                                    },
                                );
                                let slot_count: u8 = if cost_zone_lock {
                                    1
                                } else if card_type.is_some_and(|ct| ct.contains(CardType::FUSION))
                                {
                                    3
                                } else {
                                    2
                                };
                                for &side in sides {
                                    for &z in &zones {
                                        if matches!(
                                            z,
                                            DuelZone::MonsterZone | DuelZone::SpellTrapZone
                                        ) {
                                            upsert_lock(
                                                &mut state.locks,
                                                AuraFloodgateKind::ZoneLock,
                                                side,
                                                z,
                                                false,
                                                slot_count,
                                            );
                                        }
                                    }
                                }
                                continue;
                            }

                            // 5. Floodgates & Self-Locks
                            if sub.is_self_lock
                                && sub.location_semantics.explicit_from_controller
                                    != TargetController::OpponentControl
                            {
                                let zones = infer_self_lock_zones(sub);
                                let kind = classify_floodgate_kind(sub, &zones);
                                for &z in &zones {
                                    upsert_lock(
                                        &mut state.locks,
                                        kind,
                                        BoardSide::Player,
                                        z,
                                        true,
                                        0,
                                    );
                                }
                            } else if sub.is_floodgate {
                                let zones = infer_sub_clause_zones(
                                    sent,
                                    sub,
                                    &block_inferred_zones,
                                    card_type,
                                    true,
                                );
                                let kind = classify_floodgate_kind(sub, &zones);
                                let sides = resolve_floodgate_sides(sent, sub, None);
                                for &side in sides {
                                    for &z in &zones {
                                        upsert_lock(&mut state.locks, kind, side, z, false, 0);
                                    }
                                }
                            } else if sub.polarity == ClausePolarity::Prohibition
                                && !has_protection
                                && !sub.is_unrespondable
                                && sub.visual_steps.is_empty()
                                && sub.passive_negate_scope != NegateScope::None
                            {
                                let zones = infer_sub_clause_zones(
                                    sent,
                                    sub,
                                    &block_inferred_zones,
                                    card_type,
                                    false,
                                );
                                let sides = resolve_floodgate_sides(sent, sub, None);
                                for &side in sides {
                                    for &z in &zones {
                                        upsert_lock(
                                            &mut state.locks,
                                            AuraFloodgateKind::ActivationLock,
                                            side,
                                            z,
                                            false,
                                            0,
                                        );
                                    }
                                }
                            }
                        }

                        if sent_was_empty_selection
                            && matches!(
                                sent_selection_ctrl,
                                TargetController::OpponentControl | TargetController::AllOnField
                            )
                        {
                            saw_prior_empty_selection = true;
                            prior_empty_selection_ctrl = Some(sent_selection_ctrl);
                        } else {
                            saw_prior_empty_selection = false;
                            prior_empty_selection_ctrl = None;
                        }
                    }
                }
                Block::HeaderMarker { .. }
                | Block::MaterialLine { .. }
                | Block::FlavorOrReminder { .. }
                | Block::TriviaGap { .. } => {}
            }
        }
    }

    // Supplement from `CardGist` structured role tags and `RecipeLocation` when available.
    if let Some(gist) = gist {
        for recipe in &gist.recipes {
            let is_active_recipe = recipe.step_count > 0
                && active_range.1 > 0
                && active_range.0 >= recipe.step_start
                && active_range.0 < recipe.step_start + recipe.step_count;
            collect_recipe_location_origins(recipe.location, card_type, &mut card_wide_origins);
            if is_active_recipe {
                collect_recipe_location_origins(
                    recipe.location,
                    card_type,
                    &mut active_effect_origins,
                );
            }
        }

        if gist.role_mask.contains(TacticalRoleTag::Unrespondable) {
            push_unique_rule(
                &mut state.rule_modifiers,
                AuraRuleModifierKind::Unrespondable,
            );
        }
        if gist.role_mask.contains(TacticalRoleTag::ExtraNormalSummon) {
            push_unique_rule(
                &mut state.rule_modifiers,
                AuraRuleModifierKind::ExtraNormalSummon,
            );
        }
        if state.shields.is_empty() {
            if gist.role_mask.contains(TacticalRoleTag::Unaffected) {
                upsert_shield(
                    &mut state.shields,
                    AuraProtectionKind::Unaffected,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                );
            }
            if gist.role_mask.contains(TacticalRoleTag::TargetImmune) {
                upsert_shield(
                    &mut state.shields,
                    AuraProtectionKind::TargetImmune,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                );
            }
            if gist
                .role_mask
                .contains(TacticalRoleTag::DestructionProtection)
            {
                upsert_shield(
                    &mut state.shields,
                    AuraProtectionKind::DestructionImmune,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                );
            }
            if gist.role_mask.contains(TacticalRoleTag::BattleProtection) {
                upsert_shield(
                    &mut state.shields,
                    AuraProtectionKind::BattleIndestructible,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                );
            }
            if gist
                .role_mask
                .contains(TacticalRoleTag::DestructionReplacement)
            {
                upsert_shield(
                    &mut state.shields,
                    AuraProtectionKind::DestructionReplacement,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                );
            }
        }
        if state.locks.is_empty() && state.redirects.is_empty() {
            if gist.role_mask.contains(TacticalRoleTag::Floodgate) {
                for side in BoardSide::ALL {
                    upsert_lock(
                        &mut state.locks,
                        AuraFloodgateKind::GenericFloodgate,
                        side,
                        DuelZone::MonsterZone,
                        false,
                        0,
                    );
                }
            } else if gist.role_mask.contains(TacticalRoleTag::SelfLock) {
                upsert_lock(
                    &mut state.locks,
                    AuraFloodgateKind::SummonLock,
                    BoardSide::Player,
                    DuelZone::MonsterZone,
                    true,
                    0,
                );
            }
        }
    }

    // Scope origin beacons strictly to the active effect when viewing a specific step;
    // only fall back to card-wide origins for 0-step cards or when no specific step is active.
    state.origin_beacons = if active_range.1 > 0 {
        active_effect_origins
    } else {
        card_wide_origins
    };

    // For zero-step Field Spell auras with no off-field origin, show a subtle Field origin beacon.
    if visual_steps.is_empty()
        && !state.is_empty()
        && state.origin_beacons.is_empty()
        && card_type.is_some_and(|ct| ct.contains(CardType::FIELD))
    {
        state.origin_beacons.push(SelfOriginKind::Field);
    }

    // Build structured summary cards for `#visual-steps-list` (especially 0-step always-on aura frames).
    build_aura_summary_items(&mut state);
    state
}

fn build_aura_summary_items(state: &mut BoardAuraState) {
    // 1. Redirects (group by dest)
    for dest in [AuraRedirectDest::Banished, AuraRedirectDest::Deck] {
        let sides: Vec<BoardSide> = state
            .redirects
            .iter()
            .filter(|r| r.dest == dest)
            .map(|r| r.side)
            .collect();
        if !sides.is_empty() {
            let zone_tag = if sides.len() == 2 {
                format!("Both {}", dest.badge_label())
            } else if sides[0] == BoardSide::Opponent {
                format!("Opp {}", dest.badge_label())
            } else {
                format!("Your {}", dest.badge_label())
            };
            let (title, detail) = match dest {
                AuraRedirectDest::Banished => (
                    "GY Replacement Redirect",
                    "Cards sent to the GY are intercepted and banished instead.",
                ),
                AuraRedirectDest::Deck => (
                    "GY-to-Deck Redirect",
                    "Cards leaving the field are shunted into the Deck instead of the GY.",
                ),
            };
            state.summary_items.push(AuraSummaryItem {
                badge_label: "Redirect",
                badge_class: "step-badge-aura-redirect",
                title,
                detail,
                zone_tag,
            });
        }
    }

    // 2. Floodgates & Zone Locks (group by (kind, zone, is_self_lock))
    let mut emitted_locks: Vec<(AuraFloodgateKind, DuelZone, bool)> = Vec::new();
    for lock in &state.locks {
        let key = (lock.kind, lock.zone, lock.is_self_lock);
        if emitted_locks.contains(&key) {
            continue;
        }
        emitted_locks.push(key);
        let sides: Vec<BoardSide> = state
            .locks
            .iter()
            .filter(|l| {
                l.kind == lock.kind && l.zone == lock.zone && l.is_self_lock == lock.is_self_lock
            })
            .map(|l| l.side)
            .collect();
        let mut zone_tag = format_zone_tag_for_sides(&sides, lock.zone);
        if lock.kind == AuraFloodgateKind::ZoneLock && lock.locked_slot_count > 0 {
            zone_tag.push_str(" (×");
            zone_tag.push(char::from(b'0' + lock.locked_slot_count.min(5)));
            zone_tag.push(')');
        }
        let (badge_label, badge_class, title, detail) = if lock.is_self_lock {
            (
                "Self-Lock",
                "step-badge-aura-selflock",
                "Self-Imposed Restriction",
                "Restricts your own summons, activations, or attacks while active.",
            )
        } else {
            match lock.kind {
                AuraFloodgateKind::ZoneLock => (
                    "Zone Lock",
                    "step-badge-aura-lock",
                    "Unusable Card Zones",
                    "Selected board slots are sealed and cannot be used.",
                ),
                AuraFloodgateKind::SummonLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Summon Restriction Barrier",
                    "Restricts Special or Normal Summons across the affected zones.",
                ),
                AuraFloodgateKind::ActivationLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Activation / Effect Lock",
                    "Blocks or negates card activations and effects across the locked zones.",
                ),
                AuraFloodgateKind::BanishLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Banish / GY Lockdown",
                    "Prevents banishing or moving cards out of the affected zone.",
                ),
                AuraFloodgateKind::AttackLock => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Attack Restriction Barrier",
                    "Prevents monsters in the affected zone from declaring attacks.",
                ),
                AuraFloodgateKind::GenericFloodgate => (
                    "Floodgate",
                    "step-badge-aura-lock",
                    "Continuous Floodgate Lock",
                    "Enforces an active board-wide restriction while face-up.",
                ),
            }
        };
        state.summary_items.push(AuraSummaryItem {
            badge_label,
            badge_class,
            title,
            detail,
            zone_tag,
        });
    }

    // 3. Protections (group by (primary_kind, flags_mask, zone))
    let mut emitted_shields: Vec<(u8, DuelZone)> = Vec::new();
    for shield in &state.shields {
        let key = (shield.flags_mask, shield.zone);
        if emitted_shields.contains(&key) {
            continue;
        }
        emitted_shields.push(key);
        let sides: Vec<BoardSide> = state
            .shields
            .iter()
            .filter(|s| s.flags_mask == shield.flags_mask && s.zone == shield.zone)
            .map(|s| s.side)
            .collect();
        let zone_tag = format_zone_tag_for_sides(&sides, shield.zone);
        let (title, detail) = match shield.primary_kind {
            AuraProtectionKind::Unaffected => (
                "Unaffected Immunity Aura",
                "Protected cards are unaffected by other card effects.",
            ),
            AuraProtectionKind::DestructionReplacement => (
                "Destruction Replacement Shield",
                "Intercepts destruction by applying an alternative replacement action.",
            ),
            AuraProtectionKind::TargetImmune => (
                "Targeting Protection Aegis",
                "Protected cards cannot be targeted by card effects.",
            ),
            AuraProtectionKind::DestructionImmune => (
                "Effect Destruction Shield",
                "Protected cards cannot be destroyed by card effects.",
            ),
            AuraProtectionKind::BattleIndestructible => (
                "Battle Immunity Shield",
                "Protected monsters cannot be destroyed by battle or targeted for attacks.",
            ),
            AuraProtectionKind::DamagePrevention => (
                "Damage Prevention Barrier",
                "Prevents incoming battle or effect damage.",
            ),
        };
        state.summary_items.push(AuraSummaryItem {
            badge_label: "Protection",
            badge_class: "step-badge-aura-shield",
            title,
            detail,
            zone_tag,
        });
    }

    // 4. Chain & Rule Modifiers
    for &rule in &state.rule_modifiers {
        let (title, detail, zone_tag) = match rule {
            AuraRuleModifierKind::Unrespondable => (
                "Unrespondable Chain Lock",
                "Cards or effects cannot be activated in response to this activation.",
                "Center Stage • Chain",
            ),
            AuraRuleModifierKind::ExtraNormalSummon => (
                "Extra Normal Summon (+1 NS)",
                "Grants an additional Normal Summon/Set this turn.",
                "Your Monster Zone",
            ),
            AuraRuleModifierKind::TrapFromHand => (
                "Fast-Track Hand Trap Activation",
                "Can be activated directly from your hand under its condition.",
                "Your Hand → S/T Zone",
            ),
            AuraRuleModifierKind::TrapSetTurn => (
                "Same-Turn Set Trap Activation",
                "Allows activating a Trap Card the same turn it was Set.",
                "Your Spell & Trap Zone",
            ),
        };
        state.summary_items.push(AuraSummaryItem {
            badge_label: "Rule",
            badge_class: "step-badge-aura-rule",
            title,
            detail,
            zone_tag: zone_tag.to_string(),
        });
    }

    // 5. Self-Activation Origin Beacons
    for &origin in &state.origin_beacons {
        let zone_tag = format_zone_tag_for_sides(&[BoardSide::Player], origin.duel_zone());
        state.summary_items.push(AuraSummaryItem {
            badge_label: "Origin",
            badge_class: "step-badge-aura-origin",
            title: "Self-Activation Origin Zone",
            detail: "This card activates or triggers directly from this zone.",
            zone_tag,
        });
    }
}

/// Extracts interactive modal bullet branches (`●`) or Coin/Die RNG outcome branches strictly
/// from the structured `CardDocument` AST (`Block::NumberedEffect.bullets` / `RollOrCoin` sentences).
pub fn extract_modal_branch_group(
    doc: Option<&CardDocument>,
    visual_steps: &[VisualStep],
) -> Option<ModalBranchGroup> {
    let doc = doc?;
    if visual_steps.len() < 2 {
        return None;
    }

    let mut step_cursor = 0usize;
    let total = visual_steps.len();

    for block in doc.all_blocks() {
        match block {
            Block::SummonCondition {
                visual_steps: blk_steps,
                ..
            }
            | Block::InherentSummon {
                visual_steps: blk_steps,
                ..
            } => {
                step_cursor += blk_steps.len();
            }
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                let is_umbrella_negator = sentences
                    .iter()
                    .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));

                let block_start = step_cursor;
                let mut preamble_indices = Vec::new();
                for s in sentences {
                    let n = count_sentence_visual_steps_local(s);
                    for i in step_cursor..(step_cursor + n).min(total) {
                        preamble_indices.push(i);
                    }
                    step_cursor += n;
                }

                // Case A: Structured Modal Bullets (`●`) with >= 2 step-bearing branches (excluding umbrella negators like Ash Blossom).
                if !is_umbrella_negator && bullets.len() >= 2 {
                    let is_sequential = sentences.iter().any(|s| {
                        s.resolution.is_sequential_bullet_preamble
                            || s.cost_or_target
                                .as_ref()
                                .is_some_and(|c| c.is_sequential_bullet_preamble)
                    });

                    let mut branches = Vec::with_capacity(bullets.len());
                    for (b_idx, bullet) in bullets.iter().enumerate() {
                        let mut b_indices = Vec::new();
                        for s in bullet.all_sentences() {
                            let n = count_sentence_visual_steps_local(s);
                            for i in step_cursor..(step_cursor + n).min(total) {
                                b_indices.push(i);
                            }
                            step_cursor += n;
                        }
                        if !b_indices.is_empty() {
                            let first_step = &visual_steps[b_indices[0]];
                            let short_action = step_action_verb(first_step);
                            let prefix = if is_sequential { "Effect" } else { "Option" };
                            branches.push(ModalBranchOption {
                                label: format!("● {prefix} {}: {short_action}", b_idx + 1),
                                step_indices: b_indices,
                            });
                        }
                    }

                    let bullets_end = step_cursor;
                    let mut trailing_block_end = step_cursor;
                    for s in trailing_sentences {
                        trailing_block_end += count_sentence_visual_steps_local(s);
                    }
                    step_cursor = trailing_block_end;

                    if branches.len() >= 2 {
                        let leading_outer_indices: Vec<usize> =
                            (0..block_start.min(total)).collect();
                        let trailing_outer_indices: Vec<usize> =
                            (bullets_end.min(total)..total).collect();
                        return Some(ModalBranchGroup {
                            mode: if is_sequential {
                                ModalBranchMode::SequentialBullets
                            } else {
                                ModalBranchMode::ExclusiveChoice
                            },
                            header_label: if is_sequential {
                                "Sequential Bullets:"
                            } else {
                                "Modal Branch:"
                            },
                            shared_prefix_indices: preamble_indices,
                            leading_outer_indices,
                            trailing_outer_indices,
                            branches,
                        });
                    }
                    continue;
                }

                // Advance cursor past any non-branching bullets & trailing sentences.
                if !is_umbrella_negator {
                    for b in bullets {
                        for s in b.all_sentences() {
                            step_cursor += count_sentence_visual_steps_local(s);
                        }
                    }
                }
                for s in trailing_sentences {
                    step_cursor += count_sentence_visual_steps_local(s);
                }
            }
            Block::HeaderMarker { .. }
            | Block::MaterialLine { .. }
            | Block::RestrictionBlock { .. }
            | Block::FlavorOrReminder { .. }
            | Block::TriviaGap { .. } => {}
        }
    }

    // Pass 2: Detect Coin Toss / Dice Roll RNG Outcome branches across sentence boundaries
    // (a RollOrCoin sentence followed immediately by 2+ non-activated outcome sentences, whether
    // inside the same NumberedEffect or across consecutive NumberedEffect blocks like Time Wizard).
    let mut flat_sents: Vec<(usize, usize, bool, bool)> = Vec::new();
    let mut flat_cur = 0usize;
    for block in doc.all_blocks() {
        match block {
            Block::SummonCondition {
                visual_steps: blk_steps,
                ..
            }
            | Block::InherentSummon {
                visual_steps: blk_steps,
                ..
            } => {
                flat_cur += blk_steps.len();
            }
            Block::NumberedEffect {
                sentences,
                bullets,
                trailing_sentences,
                ..
            } => {
                let is_umbrella_negator = sentences
                    .iter()
                    .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));
                for s in sentences {
                    let n = count_sentence_visual_steps_local(s);
                    let start = flat_cur.min(total);
                    let end = (flat_cur + n).min(total);
                    let has_rng = visual_steps[start..end]
                        .iter()
                        .any(|st| st.action == ActionKind::RollOrCoin);
                    flat_sents.push((start, end, has_rng, s.is_activated()));
                    flat_cur += n;
                }
                if !is_umbrella_negator {
                    for b in bullets {
                        for s in b.all_sentences() {
                            let n = count_sentence_visual_steps_local(s);
                            let start = flat_cur.min(total);
                            let end = (flat_cur + n).min(total);
                            flat_sents.push((start, end, false, s.is_activated()));
                            flat_cur += n;
                        }
                    }
                }
                for s in trailing_sentences {
                    let n = count_sentence_visual_steps_local(s);
                    let start = flat_cur.min(total);
                    let end = (flat_cur + n).min(total);
                    flat_sents.push((start, end, false, s.is_activated()));
                    flat_cur += n;
                }
            }
            _ => {}
        }
    }

    for (idx, &(rng_start, rng_end, has_rng, _)) in flat_sents.iter().enumerate() {
        if !has_rng {
            continue;
        }
        let mut outcomes: Vec<(usize, usize)> = Vec::new();
        let mut group_end = rng_end;
        for &(s, e, next_rng, is_act) in &flat_sents[idx + 1..] {
            if is_act || next_rng {
                break;
            }
            if e > s {
                outcomes.push((s, e));
                group_end = e;
            }
        }
        if outcomes.len() >= 2 {
            let is_coin = visual_steps[rng_start..rng_end]
                .iter()
                .any(|st| st.sub_detail == SubActionDetail::CoinToss);
            let mut branches = Vec::with_capacity(outcomes.len());
            for (o_idx, (s, e)) in outcomes.into_iter().enumerate() {
                let short_action = step_action_verb(&visual_steps[s]);
                let label = if is_coin && o_idx == 0 {
                    format!("Right / Heads: {short_action}")
                } else if is_coin && o_idx == 1 {
                    format!("Wrong / Tails: {short_action}")
                } else {
                    format!("Outcome {}: {short_action}", o_idx + 1)
                };
                branches.push(ModalBranchOption {
                    label,
                    step_indices: (s..e).collect(),
                });
            }
            return Some(ModalBranchGroup {
                mode: ModalBranchMode::RngOutcome,
                header_label: if is_coin {
                    "Coin Outcome:"
                } else {
                    "RNG Outcome:"
                },
                shared_prefix_indices: (rng_start..rng_end).collect(),
                leading_outer_indices: (0..rng_start).collect(),
                trailing_outer_indices: (group_end..total).collect(),
                branches,
            });
        }
    }

    None
}

/// Computes exact 180° point-symmetric locked slot X centers for a `ZoneLock` overlay.
pub fn locked_slot_xs(side: BoardSide, count: u8) -> Vec<i32> {
    let base: &[usize] = match count {
        0 => &[],
        1 => &[2],
        2 => &[1, 3],
        3 => &[1, 2, 3],
        4 => &[0, 1, 3, 4],
        _ => &[0, 1, 2, 3, 4],
    };
    base.iter()
        .map(|&idx| match side {
            BoardSide::Player => PLAYER_5SLOT_X[idx],
            BoardSide::Opponent => PLAYMAT_WIDTH - PLAYER_5SLOT_X[idx],
        })
        .collect()
}

/// Returns the center `(mid_x, crest_y)` of a protection shield's Aegis crest polygon so both
/// `pre_reserve_aura_vfx_obstacles` and `render_protection_shield_svg` share the exact same geometry.
#[inline]
pub(crate) const fn shield_crest_center(side: BoardSide, zone: DuelZone) -> (i32, i32) {
    let spec = board_zone_spec(side, zone);
    let mid_x = spec.x + spec.w / 2;
    let crest_y = match side {
        BoardSide::Player => spec.slot_body_y + 20,
        BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 20,
    };
    (mid_x, crest_y)
}

/// Returns the center `(padlock_x, padlock_y)` of a non-`ZoneLock` floodgate/self-lock corner
/// padlock medallion so both `pre_reserve_aura_vfx_obstacles` and `render_lock_barrier_svg` share
/// the exact same geometry.
#[inline]
pub(crate) const fn lock_padlock_center(side: BoardSide, zone: DuelZone) -> (i32, i32) {
    let spec = board_zone_spec(side, zone);
    let padlock_x = match side {
        BoardSide::Player => spec.x + spec.w - 16,
        BoardSide::Opponent => spec.x + 16,
    };
    let padlock_y = match side {
        BoardSide::Player => spec.slot_body_y + 15,
        BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 15,
    };
    (padlock_x, padlock_y)
}

/// Computes the Center-Stage or corridor obstacle rect for a rule modifier so `build_board_overlays`
/// can pre-reserve it BEFORE placing floating arc/pulse/LP badges.
pub fn pre_reserve_aura_vfx_obstacles(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    placed_badges: &mut Vec<BadgeRect>,
) {
    for &rule in &aura.rule_modifiers {
        match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (_, _, rect) = unrespondable_layout(chain_link_active, center_stage);
                placed_badges.push(rect);
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, mz.slot_cy, 62, 54));
            }
            AuraRuleModifierKind::TrapFromHand => {
                let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let bolt_cy = (hand.y + 8 + st.slot_cy + 16) / 2;
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, bolt_cy, 26, 42));
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                placed_badges.push(BadgeRect::from_center(PLAYMAT_CENTER_X, st.slot_cy, 58, 52));
            }
        }
    }
    for redir in &aura.redirects {
        let (ix, iy) = redirect_intercept_point(redir.side);
        placed_badges.push(BadgeRect::from_center(ix, iy, 28, 36));
    }
    for sh in &aura.shields {
        let (mid_x, crest_y) = shield_crest_center(sh.side, sh.zone);
        placed_badges.push(BadgeRect::from_center(mid_x, crest_y, 26, 26));
    }
    for lk in &aura.locks {
        if lk.kind == AuraFloodgateKind::ZoneLock {
            let spec = board_zone_spec(lk.side, lk.zone);
            for sx in locked_slot_xs(lk.side, lk.locked_slot_count.max(1)) {
                placed_badges.push(BadgeRect::from_center(sx, spec.slot_cy, 22, 22));
            }
        } else {
            let (px, py) = lock_padlock_center(lk.side, lk.zone);
            placed_badges.push(BadgeRect::from_center(px, py, 22, 22));
        }
    }
    for &origin in &aura.origin_beacons {
        let spec = board_zone_spec(BoardSide::Player, origin.duel_zone());
        let cx = spec.x + spec.w / 2;
        let cy = spec.slot_cy;
        placed_badges.push(BadgeRect::from_center(cx, cy, 18, 18));
    }
}

#[inline]
const fn unrespondable_layout(
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
) -> (i32, i32, BadgeRect) {
    if !chain_link_active && center_stage.is_none() {
        let cx = CHAIN_LINK_NODE_CX;
        let cy = CHAIN_LINK_NODE_CY;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 40))
    } else if chain_link_active && center_stage.is_some() {
        // Both center (360,340) and right corridor (540,340) are occupied; sit cleanly inside the
        // open left corridor above the battle-line badge (x=122..236, y=288..320), clearing
        // OPP_MONSTER_SPEC (..286), Battle-Line (322..358), OPP_BANISHED (..118), and EMZ Left (240..).
        let cx = 179;
        let cy = 304;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 32))
    } else {
        let cx = 540;
        let cy = PLAYMAT_CENTER_Y;
        (cx, cy, BadgeRect::from_center(cx, cy, 114, 40))
    }
}

#[inline]
const fn redirect_intercept_point(side: BoardSide) -> (i32, i32) {
    let player_gy = board_zone_spec(BoardSide::Player, DuelZone::GY);
    let px = player_gy.x + 2;
    let py = player_gy.slot_cy;
    match side {
        BoardSide::Player => (px, py),
        BoardSide::Opponent => (PLAYMAT_WIDTH - px, PLAYMAT_HEIGHT - py),
    }
}

#[inline]
const fn zone_mood_index(side: BoardSide, zone: DuelZone) -> usize {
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
    match side {
        BoardSide::Player => base,
        BoardSide::Opponent => base + 8,
    }
}

/// Searches for a collision-free badge center strictly inside the owning zone's slot body
/// before falling back to global `resolve_collision_free_badge_pos`. Prevents zone-attached
/// shield/lock badges on 5-slot zones from jumping across a header rim into an unrelated zone
/// when the center slot is occupied (e.g., by an Xyz Overlay stack).
fn resolve_zone_attached_badge_pos(
    spec: &BoardZoneSpec,
    ideal_cx: i32,
    ideal_cy: i32,
    bw: i32,
    bh: i32,
    obstacles: &[BadgeRect],
    placed: &[BadgeRect],
) -> (i32, i32) {
    let min_cx = (spec.x + 6 + bw / 2).max(14 + bw / 2);
    let max_cx = (spec.x + spec.w - 6 - bw / 2).min(PLAYMAT_WIDTH - 14 - bw / 2);
    let min_cy = (spec.slot_body_y + bh / 2).max(14 + bh / 2);
    let max_cy = (spec.slot_body_y + spec.slot_body_h - bh / 2).min(PLAYMAT_HEIGHT - 14 - bh / 2);

    if min_cx <= max_cx && min_cy <= max_cy {
        let is_valid_interior = |cx: i32, cy: i32| -> bool {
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
        if is_valid_interior(clamped_cx, clamped_cy) {
            return (clamped_cx, clamped_cy);
        }

        let y_candidates = [
            clamped_cy,
            (spec.slot_body_y + 12).clamp(min_cy, max_cy),
            (spec.slot_body_y + spec.slot_body_h - 12).clamp(min_cy, max_cy),
            spec.slot_cy.clamp(min_cy, max_cy),
            (clamped_cy - 10).clamp(min_cy, max_cy),
            (clamped_cy + 10).clamp(min_cy, max_cy),
            min_cy,
            max_cy,
        ];
        const DX_STEPS: [i32; 21] = [
            0, -24, 24, -48, 48, -72, 72, -90, 90, -108, 108, -135, 135, -162, 162, -180, 180,
            -196, 196, -210, 210,
        ];

        let mut best_pos: Option<(i32, i32)> = None;
        let mut best_cost = i64::MAX;

        for &cy in &y_candidates {
            for &dx in &DX_STEPS {
                let cx = (clamped_cx + dx).clamp(min_cx, max_cx);
                if is_valid_interior(cx, cy) {
                    let ddx = (cx - ideal_cx) as i64;
                    let ddy = (cy - ideal_cy) as i64;
                    let cost = ddx * ddx + ddy * ddy * 2;
                    if cost < best_cost {
                        best_cost = cost;
                        best_pos = Some((cx, cy));
                    }
                }
            }
            if spec.slot_count == 5 {
                for &slot_x in &PLAYER_5SLOT_X {
                    let cx = slot_x.clamp(min_cx, max_cx);
                    if is_valid_interior(cx, cy) {
                        let ddx = (cx - ideal_cx) as i64;
                        let ddy = (cy - ideal_cy) as i64;
                        let cost = ddx * ddx + ddy * ddy * 2;
                        if cost < best_cost {
                            best_cost = cost;
                            best_pos = Some((cx, cy));
                        }
                    }
                }
            }
        }

        if let Some(pos) = best_pos {
            return pos;
        }
    }

    resolve_collision_free_badge_pos(ideal_cx, ideal_cy, bw, bh, obstacles, placed)
}

/// Lays out all Ticket 4 ambient/passive aura overlays using the shared `obstacles` and
/// `placed_badges` collision solver so ZERO aura badges collide with step badges, HUD panels,
/// zone rims, or playmat boundaries.
pub fn layout_board_aura_overlays(
    aura: &BoardAuraState,
    chain_link_active: bool,
    center_stage: Option<&CenterStageOverlay>,
    obstacles: &[BadgeRect],
    placed_badges: &mut Vec<BadgeRect>,
) -> BoardAuraGeometry {
    let mut geom = BoardAuraGeometry::default();
    if aura.is_empty() {
        return geom;
    }

    // 1. Protections & Immunities (Aegis Shield Domes)
    let mut shield_badge_emitted_for_zone: Vec<(DuelZone, &'static str)> = Vec::new();
    for (idx, sh) in aura.shields.iter().enumerate() {
        let spec = board_zone_spec(sh.side, sh.zone);
        geom.zone_moods[zone_mood_index(sh.side, sh.zone)] = AuraZoneMood::Protected;

        let badge_w = compute_floating_badge_width(sh.badge_label);
        let badge_key = (sh.zone, sh.badge_label);
        let show_badge =
            !shield_badge_emitted_for_zone.contains(&badge_key) || sh.side == BoardSide::Player;
        if show_badge && !shield_badge_emitted_for_zone.contains(&badge_key) {
            shield_badge_emitted_for_zone.push(badge_key);
        }
        let ideal_x = spec.x + spec.w / 2;
        let ideal_y = match sh.side {
            BoardSide::Player => spec.slot_body_y + 12,
            BoardSide::Opponent => spec.slot_body_y + spec.slot_body_h - 12,
        };
        let (bx, by) = if show_badge {
            let pos = resolve_zone_attached_badge_pos(
                spec,
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_x, ideal_y)
        };
        geom.shields.push(AuraShieldOverlay {
            key: format!("aura-shield-{idx}"),
            kind: sh.primary_kind,
            side: sh.side,
            zone: sh.zone,
            accent_color: sh.primary_kind.accent_color(),
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text: sh.badge_label,
            show_badge,
        });
    }

    // 2. Floodgates, Zone Locks & Self-Locks
    let mut lock_badge_emitted: Vec<(AuraFloodgateKind, DuelZone, bool)> = Vec::new();
    for (idx, lk) in aura.locks.iter().enumerate() {
        let spec = board_zone_spec(lk.side, lk.zone);
        let mood = if lk.is_self_lock {
            AuraZoneMood::SelfLocked
        } else {
            AuraZoneMood::Locked
        };
        geom.zone_moods[zone_mood_index(lk.side, lk.zone)] = mood;

        let locked_slots = if lk.kind == AuraFloodgateKind::ZoneLock {
            locked_slot_xs(lk.side, lk.locked_slot_count.max(1))
        } else {
            Vec::new()
        };

        let key_tuple = (lk.kind, lk.zone, lk.is_self_lock);
        let show_badge = !lock_badge_emitted.contains(&key_tuple);
        if show_badge {
            lock_badge_emitted.push(key_tuple);
        }
        let badge_w = compute_floating_badge_width(lk.badge_label);
        let ideal_x = spec.x + spec.w / 2;
        let ideal_y = match lk.side {
            BoardSide::Player => spec.slot_body_y + spec.slot_body_h - 12,
            BoardSide::Opponent => spec.slot_body_y + 12,
        };
        let (bx, by) = if show_badge {
            let pos = resolve_zone_attached_badge_pos(
                spec,
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_x, ideal_y)
        };

        geom.locks.push(AuraLockOverlay {
            key: format!("aura-lock-{idx}"),
            kind: lk.kind,
            side: lk.side,
            zone: lk.zone,
            is_self_lock: lk.is_self_lock,
            locked_slots,
            accent_color: if lk.is_self_lock {
                "#F59E0B"
            } else {
                "#F43F5E"
            },
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text: lk.badge_label,
            show_badge,
        });
    }

    // 3. GY-Replacement Detour Streams (180° point-symmetric)
    let mut redirect_badge_emitted: Vec<AuraRedirectDest> = Vec::new();
    for (idx, redir) in aura.redirects.iter().enumerate() {
        let dest_zone = match redir.dest {
            AuraRedirectDest::Banished => DuelZone::Banished,
            AuraRedirectDest::Deck => DuelZone::Deck,
        };
        geom.zone_moods[zone_mood_index(redir.side, DuelZone::GY)] = AuraZoneMood::Redirect;
        geom.zone_moods[zone_mood_index(redir.side, dest_zone)] = AuraZoneMood::Redirect;

        let p_gy = board_zone_spec(BoardSide::Player, DuelZone::GY);
        let p_dst = board_zone_spec(BoardSide::Player, dest_zone);
        // Player base geometry (right flank x=602..698):
        let p_src_x = p_gy.x - 22;
        let p_src_y = p_gy.slot_cy;
        let p_int_x = p_gy.x + 2;
        let p_int_y = p_gy.slot_cy;
        let p_ctrl_x = p_gy.x - 24;
        let p_ctrl_y = (p_gy.slot_cy + p_dst.slot_cy) / 2;
        let p_dst_x = p_dst.x + 22;
        let p_dst_y = p_dst.slot_cy;

        let (src_x, src_y, int_x, int_y, ctrl_x, ctrl_y, dst_x, dst_y) = match redir.side {
            BoardSide::Player => (
                p_src_x, p_src_y, p_int_x, p_int_y, p_ctrl_x, p_ctrl_y, p_dst_x, p_dst_y,
            ),
            BoardSide::Opponent => (
                PLAYMAT_WIDTH - p_src_x,
                PLAYMAT_HEIGHT - p_src_y,
                PLAYMAT_WIDTH - p_int_x,
                PLAYMAT_HEIGHT - p_int_y,
                PLAYMAT_WIDTH - p_ctrl_x,
                PLAYMAT_HEIGHT - p_ctrl_y,
                PLAYMAT_WIDTH - p_dst_x,
                PLAYMAT_HEIGHT - p_dst_y,
            ),
        };

        let d_approach = format!("M {src_x} {src_y} L {int_x} {int_y}");
        let d_detour = format!("M {int_x} {int_y} Q {ctrl_x} {ctrl_y} {dst_x} {dst_y}");

        let show_badge = !redirect_badge_emitted.contains(&redir.dest);
        if show_badge {
            redirect_badge_emitted.push(redir.dest);
        }
        let badge_text = redir.dest.badge_label();
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_bx = match redir.side {
            BoardSide::Player => p_gy.x - 46,
            BoardSide::Opponent => PLAYMAT_WIDTH - (p_gy.x - 46),
        };
        let ideal_by = ctrl_y;
        let (bx, by) = if show_badge {
            let pos = resolve_collision_free_badge_pos(
                ideal_bx,
                ideal_by,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        } else {
            (ideal_bx, ideal_by)
        };

        geom.redirects.push(AuraRedirectOverlay {
            key: format!("aura-redir-{idx}"),
            dest: redir.dest,
            intercept_x: int_x,
            intercept_y: int_y,
            d_approach,
            d_detour,
            accent_color: redir.dest.accent_color(),
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            show_badge,
        });
    }

    // 4. Chain & Rule Modifiers
    for (idx, &rule) in aura.rule_modifiers.iter().enumerate() {
        let (cx, cy, rect, badge_text, subtitle, accent_color) = match rule {
            AuraRuleModifierKind::Unrespondable => {
                let (ux, uy, r) = unrespondable_layout(chain_link_active, center_stage);
                (ux, uy, r, "UNRESPONDABLE", "NO CHAIN RESPONSE", "#FB7185")
            }
            AuraRuleModifierKind::ExtraNormalSummon => {
                let mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = mz.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 62, 54);
                (
                    ux,
                    uy,
                    r,
                    "NS +1 • EXTRA SUMMON",
                    "+1 NORMAL SUMMON",
                    "#FBBF24",
                )
            }
            AuraRuleModifierKind::TrapFromHand => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (
                    ux,
                    uy,
                    r,
                    "ACTIVATE FROM HAND",
                    "FAST-TRACK TRAP",
                    "#EC4899",
                )
            }
            AuraRuleModifierKind::TrapSetTurn => {
                let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                let ux = PLAYMAT_CENTER_X;
                let uy = st.slot_cy;
                let r = BadgeRect::from_center(ux, uy, 58, 52);
                (ux, uy, r, "SET-TURN TRAP ACT", "NO 1-TURN WAIT", "#F59E0B")
            }
        };

        let badge_w = compute_floating_badge_width(badge_text);
        let (bx, by) = if rule == AuraRuleModifierKind::Unrespondable {
            // Unrespondable renders its text directly inside its Center-Stage medallion rect.
            (cx, cy)
        } else {
            let (ideal_x, ideal_y) = match rule {
                AuraRuleModifierKind::TrapFromHand => {
                    // Anchor beside the Hand -> S/T lightning bolt inside the lower S/T / transition band
                    // so the pill stays visually attached to the bolt instead of floating into MonsterZone.
                    let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
                    let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
                    (cx + badge_w / 2 + 22, (hand.y + st.slot_cy) / 2 - 2)
                }
                AuraRuleModifierKind::TrapSetTurn => {
                    // Anchor beside the S/T fast-track box inside the S/T slot body so it clears the S/T rim.
                    (cx + badge_w / 2 + 34, cy)
                }
                _ => (cx, cy - 30),
            };
            let pos = resolve_collision_free_badge_pos(
                ideal_x,
                ideal_y,
                badge_w,
                18,
                obstacles,
                placed_badges,
            );
            placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));
            pos
        };

        geom.rule_modifiers.push(AuraRuleModifierOverlay {
            key: format!("aura-rule-{idx}"),
            kind: rule,
            cx,
            cy,
            rect,
            badge_x: bx,
            badge_y: by,
            badge_w,
            badge_text,
            subtitle,
            accent_color,
        });
    }

    // 5. Self-Activation Origin Beacons (Hand / GY / Banished / Deck / ExtraDeck / Field)
    for (idx, &origin) in aura.origin_beacons.iter().enumerate() {
        let zone = origin.duel_zone();
        let spec = board_zone_spec(BoardSide::Player, zone);
        let mood_slot = &mut geom.zone_moods[zone_mood_index(BoardSide::Player, zone)];
        if *mood_slot == AuraZoneMood::None {
            *mood_slot = AuraZoneMood::Origin;
        }
        let cx = spec.x + spec.w / 2;
        let cy = spec.slot_cy;
        let badge_text = origin.badge_label();
        let badge_w = compute_floating_badge_width(badge_text);
        let ideal_y = if zone == DuelZone::Hand {
            spec.y - 10
        } else {
            spec.slot_body_y + spec.slot_body_h - 10
        };
        let pos =
            resolve_collision_free_badge_pos(cx, ideal_y, badge_w, 18, obstacles, placed_badges);
        placed_badges.push(BadgeRect::from_center(pos.0, pos.1, badge_w, 18));

        geom.origin_beacons.push(SelfOriginBeaconOverlay {
            key: format!("aura-origin-{idx}"),
            zone,
            cx,
            cy,
            accent_color: origin.accent_color(),
            badge_x: pos.0,
            badge_y: pos.1,
            badge_w,
            badge_text,
            show_badge: true,
        });
    }

    geom
}

/// Renders the ambient aura underlay layer (Zone Lock X-out laser bars, Floodgate/Self-Lock
/// perimeter barriers, Protection Aegis domes, GY Redirect detour streams, Self-Activation
/// Origin sonar beacons, and in-zone Rule Modifier halos/lightning arcs).
pub fn render_aura_underlay_svg(geom: &BoardAuraGeometry) -> Element {
    rsx! {
        g { id: "board-aura-layer", class: "board-aura-layer",
            // 1. Self-Activation Origin Beacons (soft pulsing sonar halo on Hand / GY / Banished / Field)
            for beacon in &geom.origin_beacons {
                {render_origin_beacon_svg(beacon)}
            }

            // 2. Protection / Immunity Shimmering Aegis Domes
            for shield in &geom.shields {
                {render_protection_shield_svg(shield)}
            }

            // 3. Floodgate Barriers, Self-Lock Perimeters & Physical Zone Lock X-Out Laser Bars
            for lock in &geom.locks {
                {render_lock_barrier_svg(lock)}
            }

            // 4. GY-Replacement Detour Streams (Intercept barrier + flowing detour curve)
            for redir in &geom.redirects {
                {render_redirect_stream_svg(redir)}
            }

            // 5. In-Zone Rule Modifiers (Extra NS +1 halo, Trap-in-Hand / Set-Turn lightning arcs)
            for rule in &geom.rule_modifiers {
                if rule.kind != AuraRuleModifierKind::Unrespondable {
                    {render_rule_modifier_vfx_svg(rule)}
                }
            }
        }
    }
}

/// Renders floating aura badges and Center-Stage Unrespondable padlock shockwave above transitions.
pub fn render_aura_foreground_svg(geom: &BoardAuraGeometry) -> Element {
    rsx! {
        g { id: "board-aura-badge-layer", class: "board-aura-badge-layer",
            // Center-Stage Unrespondable padlock wave
            for rule in &geom.rule_modifiers {
                if rule.kind == AuraRuleModifierKind::Unrespondable {
                    {render_unrespondable_medallion_svg(rule)}
                }
            }

            // Collision-free floating badges for Shields, Locks, Redirects, Rule Modifiers & Origin Beacons
            for shield in &geom.shields {
                if shield.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", shield.key),
                        shield.badge_x,
                        shield.badge_y,
                        shield.badge_w,
                        shield.accent_color,
                        shield.badge_text,
                    )}
                }
            }
            for lock in &geom.locks {
                if lock.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", lock.key),
                        lock.badge_x,
                        lock.badge_y,
                        lock.badge_w,
                        lock.accent_color,
                        lock.badge_text,
                    )}
                }
            }
            for redir in &geom.redirects {
                if redir.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", redir.key),
                        redir.badge_x,
                        redir.badge_y,
                        redir.badge_w,
                        redir.accent_color,
                        redir.badge_text,
                    )}
                }
            }
            for rule in &geom.rule_modifiers {
                if rule.kind != AuraRuleModifierKind::Unrespondable {
                    {render_aura_pill_svg(
                        &format!("{}-badge", rule.key),
                        rule.badge_x,
                        rule.badge_y,
                        rule.badge_w,
                        rule.accent_color,
                        rule.badge_text,
                    )}
                }
            }
            for beacon in &geom.origin_beacons {
                if beacon.show_badge {
                    {render_aura_pill_svg(
                        &format!("{}-badge", beacon.key),
                        beacon.badge_x,
                        beacon.badge_y,
                        beacon.badge_w,
                        beacon.accent_color,
                        beacon.badge_text,
                    )}
                }
            }
        }
    }
}

fn render_aura_pill_svg(
    key_id: &str,
    bx: i32,
    by: i32,
    bw: i32,
    accent: &str,
    label: &str,
) -> Element {
    rsx! {
        g { key: "{key_id}", class: "board-aura-badge",
            rect {
                x: "{bx - bw / 2}",
                y: "{by - 9}",
                width: "{bw}",
                height: "18",
                rx: "9",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.25",
            }
            text {
                x: "{bx}",
                y: "{by + 3}",
                "text-anchor": "middle",
                fill: "#F8FAFC",
                "font-size": "7.5",
                "font-weight": "800",
                "letter-spacing": "0.04em",
                "{label}"
            }
        }
    }
}

fn render_origin_beacon_svg(beacon: &SelfOriginBeaconOverlay) -> Element {
    let cx = beacon.cx;
    let cy = beacon.cy;
    let accent = beacon.accent_color;
    let r_inner = if beacon.zone == DuelZone::Hand {
        14
    } else {
        18
    };
    let r_outer = if beacon.zone == DuelZone::Hand {
        26
    } else {
        30
    };

    rsx! {
        g {
            key: "{beacon.key}",
            id: "{beacon.key}",
            class: "board-origin-beacon",
            "data-origin-zone": "{beacon.zone.id_str()}",
            // Expanding sonar ring 1 (CSS transform animation — no SMIL animateTransform on same <g>)
            g { class: "duel-anim-origin-beacon",
                circle {
                    cx: "{cx}",
                    cy: "{cy}",
                    r: "{r_outer}",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "1.7",
                    "stroke-dasharray": "5 3",
                    opacity: "0.78",
                }
            }
            // Inner steady pulsing halo
            circle {
                cx: "{cx}",
                cy: "{cy}",
                r: "{r_inner}",
                fill: "{accent}",
                "fill-opacity": "0.14",
                stroke: "{accent}",
                "stroke-width": "1.4",
                animate {
                    attribute_name: "fill-opacity",
                    values: "0.08;0.24;0.08",
                    dur: "1.8s",
                    repeat_count: "indefinite",
                }
            }
            // Crisp origin diamond beacon core
            polygon {
                points: "{cx},{cy - 7} {cx + 7},{cy} {cx},{cy + 7} {cx - 7},{cy}",
                fill: "{accent}",
                "fill-opacity": "0.85",
                stroke: "#F8FAFC",
                "stroke-width": "1",
            }
        }
    }
}

fn render_protection_shield_svg(shield: &AuraShieldOverlay) -> Element {
    let spec = board_zone_spec(shield.side, shield.zone);
    let accent = shield.accent_color;
    let x1 = spec.x + 6;
    let x2 = spec.x + spec.w - 6;
    let (mid_x, crest_y) = shield_crest_center(shield.side, shield.zone);

    // 180° point-symmetric Aegis dome arch facing the center battle line
    let (dome_path, dome_fill_path) = match shield.side {
        BoardSide::Player => {
            let base_y = spec.slot_body_y + spec.slot_body_h - 6;
            let arch_y = spec.slot_body_y - 10;
            (
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y}"),
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y} L {x2} {base_y} Z"),
            )
        }
        BoardSide::Opponent => {
            let base_y = spec.slot_body_y + 6;
            let arch_y = spec.slot_body_y + spec.slot_body_h + 10;
            (
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y}"),
                format!("M {x1} {base_y} Q {mid_x} {arch_y} {x2} {base_y} L {x2} {base_y} Z"),
            )
        }
    };

    let anim_cls = match shield.kind {
        AuraProtectionKind::Unaffected => "duel-anim-aegis-prism",
        AuraProtectionKind::DestructionReplacement => "duel-anim-intercept-flash",
        _ => "duel-anim-aegis-shimmer",
    };

    let fill_grad = if shield.kind == AuraProtectionKind::Unaffected {
        "url(#aegis-prism-grad)"
    } else {
        "url(#aegis-dome-grad)"
    };

    // Shield crest polygon centered at (mid_x, crest_y)
    let crest_pts = format!(
        "{},{y0} {},{y1} {},{y2} {},{y3} {},{y2} {},{y1}",
        mid_x,
        mid_x + 11,
        mid_x + 9,
        mid_x,
        mid_x - 9,
        mid_x - 11,
        y0 = crest_y - 12,
        y1 = crest_y - 7,
        y2 = crest_y + 4,
        y3 = crest_y + 12
    );

    rsx! {
        g {
            key: "{shield.key}",
            id: "{shield.key}",
            class: "board-aura-shield",
            "data-protection-kind": "{shield.badge_text}",
            // Shimmering dome canopy
            g { class: "{anim_cls}",
                path {
                    d: "{dome_fill_path}",
                    fill: "{fill_grad}",
                    stroke: "none",
                }
                path {
                    d: "{dome_path}",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "2.4",
                    "stroke-linecap": "round",
                }
                // Inner protective perimeter aura
                rect {
                    x: "{spec.x + 3}",
                    y: "{spec.slot_body_y + 3}",
                    width: "{spec.w - 6}",
                    height: "{spec.slot_body_h - 6}",
                    rx: "6",
                    fill: "{accent}",
                    "fill-opacity": "0.07",
                    stroke: "{accent}",
                    "stroke-width": "1.35",
                    "stroke-dasharray": if shield.kind == AuraProtectionKind::Unaffected { "none" } else { "6 3" },
                }
            }
            // Central Aegis shield crest icon
            polygon {
                points: "{crest_pts}",
                fill: "rgba(9, 13, 24, 0.85)",
                stroke: "{accent}",
                "stroke-width": "1.6",
            }
            if shield.kind == AuraProtectionKind::Unaffected {
                // Prismatic inner star core for Towers-style unaffected immunity
                circle {
                    cx: "{mid_x}",
                    cy: "{crest_y}",
                    r: "4.2",
                    fill: "#F0ABFC",
                    stroke: "#38BDF8",
                    "stroke-width": "1.1",
                }
            } else if shield.kind == AuraProtectionKind::TargetImmune {
                // Deflected crosshair slash inside shield crest
                line {
                    x1: "{mid_x - 5}",
                    y1: "{crest_y + 5}",
                    x2: "{mid_x + 5}",
                    y2: "{crest_y - 5}",
                    stroke: "#38BDF8",
                    "stroke-width": "1.6",
                    "stroke-linecap": "round",
                }
                circle {
                    cx: "{mid_x}",
                    cy: "{crest_y}",
                    r: "4.5",
                    fill: "none",
                    stroke: "#F8FAFC",
                    "stroke-width": "1.1",
                }
            } else if shield.kind == AuraProtectionKind::DestructionReplacement {
                // Intercept flash chevron inside shield crest
                polyline {
                    points: "{mid_x - 5},{crest_y} {mid_x - 1},{crest_y + 4} {mid_x + 6},{crest_y - 4}",
                    fill: "none",
                    stroke: "#FBBF24",
                    "stroke-width": "1.8",
                    "stroke-linecap": "round",
                    "stroke-linejoin": "round",
                }
            } else {
                // Inner shield diamond core
                polygon {
                    points: "{mid_x},{crest_y - 4} {mid_x + 4},{crest_y} {mid_x},{crest_y + 4} {mid_x - 4},{crest_y}",
                    fill: "{accent}",
                }
            }
        }
    }
}

fn render_lock_barrier_svg(lock: &AuraLockOverlay) -> Element {
    let spec = board_zone_spec(lock.side, lock.zone);
    let accent = lock.accent_color;

    if lock.kind == AuraFloodgateKind::ZoneLock && !lock.locked_slots.is_empty() {
        let half_w = CARD_SLOT_W / 2 - 2;
        let half_h = CARD_SLOT_H / 2 - 2;
        let cy = spec.slot_cy;
        return rsx! {
            g {
                key: "{lock.key}",
                id: "{lock.key}",
                class: "board-aura-zone-lock",
                "data-locked-slots": "{lock.locked_slots.len()}",
                for (s_idx , &sx) in lock.locked_slots.iter().enumerate() {
                    g {
                        key: "{lock.key}-slot-{s_idx}",
                        class: "board-zone-lock-slot",
                        // Crimson lockdown hatch backdrop
                        rect {
                            x: "{sx - half_w}",
                            y: "{cy - half_h}",
                            width: "{half_w * 2}",
                            height: "{half_h * 2}",
                            rx: "5",
                            fill: "rgba(225, 29, 72, 0.22)",
                            stroke: "{accent}",
                            "stroke-width": "1.7",
                            "stroke-dasharray": "5 3",
                            class: "duel-anim-floodgate-barrier",
                        }
                        // Animated X-out lockdown laser beams
                        g { class: "duel-anim-zone-lock-x",
                            line {
                                x1: "{sx - half_w + 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx + half_w - 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FB7185",
                                "stroke-width": "3.4",
                                "stroke-linecap": "round",
                                opacity: "0.45",
                            }
                            line {
                                x1: "{sx - half_w + 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx + half_w - 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FFE4E6",
                                "stroke-width": "1.5",
                                "stroke-linecap": "round",
                            }
                            line {
                                x1: "{sx + half_w - 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx - half_w + 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FB7185",
                                "stroke-width": "3.4",
                                "stroke-linecap": "round",
                                opacity: "0.45",
                            }
                            line {
                                x1: "{sx + half_w - 5}",
                                y1: "{cy - half_h + 6}",
                                x2: "{sx - half_w + 5}",
                                y2: "{cy + half_h - 6}",
                                stroke: "#FFE4E6",
                                "stroke-width": "1.5",
                                "stroke-linecap": "round",
                            }
                        }
                        // Central padlock medallion
                        circle {
                            cx: "{sx}",
                            cy: "{cy}",
                            r: "9.5",
                            fill: "rgba(15, 23, 42, 0.94)",
                            stroke: "{accent}",
                            "stroke-width": "1.5",
                        }
                        path {
                            d: "M {sx - 3} {cy - 1} V {cy - 4} A 3 3 0 0 1 {sx + 3} {cy - 4} V {cy - 1}",
                            fill: "none",
                            stroke: "#FFE4E6",
                            "stroke-width": "1.4",
                        }
                        rect {
                            x: "{sx - 5}",
                            y: "{cy - 1}",
                            width: "10",
                            height: "7",
                            rx: "1.5",
                            fill: "{accent}",
                        }
                    }
                }
            }
        };
    }

    // Floodgate or Self-Lock pulsing perimeter barrier + corner padlock emblem
    let anim_cls = if lock.is_self_lock {
        "duel-anim-self-lock-pulse"
    } else {
        "duel-anim-floodgate-barrier"
    };
    let fill_tint = if lock.is_self_lock {
        "rgba(245, 158, 11, 0.08)"
    } else {
        "rgba(244, 63, 94, 0.09)"
    };
    let (padlock_x, padlock_y) = lock_padlock_center(lock.side, lock.zone);

    rsx! {
        g {
            key: "{lock.key}",
            id: "{lock.key}",
            class: if lock.is_self_lock { "board-aura-self-lock" } else { "board-aura-floodgate" },
            rect {
                x: "{spec.x + 2}",
                y: "{spec.slot_body_y + 2}",
                width: "{spec.w - 4}",
                height: "{spec.slot_body_h - 4}",
                rx: "6",
                fill: "{fill_tint}",
                stroke: "{accent}",
                "stroke-width": if lock.is_self_lock { "1.6" } else { "2.1" },
                "stroke-dasharray": if lock.is_self_lock { "4 4" } else { "8 4" },
                class: "{anim_cls}",
            }
            // Corner padlock / prohibition emblem (⊘)
            circle {
                cx: "{padlock_x}",
                cy: "{padlock_y}",
                r: "9.5",
                fill: "rgba(9, 13, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.5",
            }
            path {
                d: "M {padlock_x - 3} {padlock_y - 1} V {padlock_y - 4} A 3 3 0 0 1 {padlock_x + 3} {padlock_y - 4} V {padlock_y - 1}",
                fill: "none",
                stroke: "#F8FAFC",
                "stroke-width": "1.3",
            }
            rect {
                x: "{padlock_x - 5}",
                y: "{padlock_y - 1}",
                width: "10",
                height: "7",
                rx: "1.5",
                fill: "{accent}",
            }
        }
    }
}

fn render_redirect_stream_svg(redir: &AuraRedirectOverlay) -> Element {
    let ix = redir.intercept_x;
    let iy = redir.intercept_y;
    let accent = redir.accent_color;
    let marker = match redir.dest {
        AuraRedirectDest::Banished => "url(#arrow-banish)",
        AuraRedirectDest::Deck => "url(#arrow-effect)",
    };

    rsx! {
        g {
            key: "{redir.key}",
            id: "{redir.key}",
            class: "board-aura-redirect",
            "data-redirect-dest": "{redir.badge_text}",
            // Approaching dimmed path toward GY (gets cut off by intercept barrier)
            path {
                d: "{redir.d_approach}",
                fill: "none",
                stroke: "#94A3B8",
                "stroke-width": "2.2",
                "stroke-dasharray": "4 4",
                opacity: "0.75",
            }
            // Pulsing crimson-violet intercept barrier bar across GY entrance
            line {
                x1: "{ix}",
                y1: "{iy - 16}",
                x2: "{ix}",
                y2: "{iy + 16}",
                stroke: "#F43F5E",
                "stroke-width": "3.6",
                "stroke-linecap": "round",
                class: "duel-anim-zone-lock-x",
            }
            circle {
                cx: "{ix}",
                cy: "{iy}",
                r: "5.5",
                fill: "#0F172A",
                stroke: "{accent}",
                "stroke-width": "1.8",
            }
            // Flowing glowing detour stream shunting straight to Banished / Deck
            path {
                d: "{redir.d_detour}",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "4.8",
                "stroke-linecap": "round",
                opacity: "0.24",
            }
            path {
                d: "{redir.d_detour}",
                fill: "none",
                stroke: "{accent}",
                "stroke-width": "2.4",
                "stroke-dasharray": "7 5",
                "stroke-linecap": "round",
                "marker-end": "{marker}",
                class: "duel-anim-redirect-stream",
            }
            // Kinetic glowing card-shard packets racing along the detour curve
            for (p_idx , begin_s) in ["0s", "0.6s"].iter().enumerate() {
                circle {
                    key: "{redir.key}-pkt-{p_idx}",
                    r: "3.4",
                    fill: "#F8FAFC",
                    stroke: "{accent}",
                    "stroke-width": "1.4",
                    class: "duel-kinetic-only",
                    animateMotion {
                        path: "{redir.d_detour}",
                        dur: "1.2s",
                        begin: "{begin_s}",
                        repeat_count: "indefinite",
                    }
                }
            }
        }
    }
}

fn render_rule_modifier_vfx_svg(rule: &AuraRuleModifierOverlay) -> Element {
    match rule.kind {
        AuraRuleModifierKind::ExtraNormalSummon => {
            let cx = rule.cx;
            let cy = rule.cy;
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-extra-ns",
                    // Rotating golden summon halo (CSS rotation on inner <g>)
                    g { class: "duel-anim-extra-ns-halo",
                        circle {
                            cx: "{cx}",
                            cy: "{cy}",
                            r: "24",
                            fill: "rgba(251, 191, 36, 0.12)",
                            stroke: "#FBBF24",
                            "stroke-width": "2",
                            "stroke-dasharray": "7 4",
                        }
                        circle {
                            cx: "{cx}",
                            cy: "{cy}",
                            r: "18",
                            fill: "none",
                            stroke: "#FEF08A",
                            "stroke-width": "1.2",
                            "stroke-dasharray": "3 5",
                        }
                    }
                    // Crisp NS +1 center emblem
                    circle {
                        cx: "{cx}",
                        cy: "{cy}",
                        r: "14",
                        fill: "rgba(9, 13, 24, 0.94)",
                        stroke: "#FBBF24",
                        "stroke-width": "1.6",
                    }
                    text {
                        x: "{cx}",
                        y: "{cy + 4}",
                        "text-anchor": "middle",
                        fill: "#FEF08A",
                        "font-size": "9.5",
                        "font-weight": "900",
                        "NS +1"
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapFromHand => {
            let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let cx = PLAYMAT_CENTER_X;
            let y1 = hand.y + 8;
            let y2 = st.slot_cy + 16;
            let mid_y = (y1 + y2) / 2;
            let bolt_d = format!(
                "M {cx} {y1} L {} {} L {} {} L {cx} {y2}",
                cx - 9,
                mid_y + 10,
                cx + 9,
                mid_y - 8
            );
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#EC4899",
                        "stroke-width": "5",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        opacity: "0.28",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#F472B6",
                        "stroke-width": "2.2",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    circle {
                        r: "3.6",
                        fill: "#FCE7F3",
                        stroke: "#EC4899",
                        "stroke-width": "1.3",
                        class: "duel-kinetic-only",
                        animateMotion {
                            path: "{bolt_d}",
                            dur: "1.1s",
                            repeat_count: "indefinite",
                        }
                    }
                }
            }
        }
        AuraRuleModifierKind::TrapSetTurn => {
            let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
            let cx = PLAYMAT_CENTER_X;
            let cy = st.slot_cy;
            let bolt_d = format!(
                "M {} {} L {} {} L {} {} L {} {}",
                cx - 26,
                cy + 8,
                cx - 6,
                cy - 8,
                cx + 4,
                cy + 6,
                cx + 26,
                cy - 8
            );
            rsx! {
                g {
                    key: "{rule.key}",
                    id: "{rule.key}",
                    class: "board-aura-fasttrack",
                    rect {
                        x: "{cx - 22}",
                        y: "{cy - 18}",
                        width: "44",
                        height: "36",
                        rx: "5",
                        fill: "rgba(245, 158, 11, 0.14)",
                        stroke: "#F59E0B",
                        "stroke-width": "1.4",
                        "stroke-dasharray": "4 3",
                    }
                    path {
                        d: "{bolt_d}",
                        fill: "none",
                        stroke: "#FBBF24",
                        "stroke-width": "2.4",
                        "stroke-linecap": "round",
                        "stroke-linejoin": "round",
                        class: "duel-anim-fasttrack-bolt",
                    }
                    circle {
                        r: "3.4",
                        fill: "#FEF9C3",
                        stroke: "#F59E0B",
                        "stroke-width": "1.3",
                        class: "duel-kinetic-only",
                        animateMotion {
                            path: "{bolt_d}",
                            dur: "1.1s",
                            repeat_count: "indefinite",
                        }
                    }
                }
            }
        }
        AuraRuleModifierKind::Unrespondable => rsx! {},
    }
}

fn render_unrespondable_medallion_svg(rule: &AuraRuleModifierOverlay) -> Element {
    let cx = rule.cx;
    let cy = rule.cy;
    let w = rule.rect.w;
    let h = rule.rect.h;
    let x = rule.rect.x;
    let y = rule.rect.y;
    let accent = rule.accent_color;

    rsx! {
        g {
            key: "{rule.key}",
            id: "aura-unrespondable-wave",
            class: "board-aura-unrespondable",
            // Expanding padlock shockwave halo
            g { class: "duel-anim-unrespondable-wave",
                rect {
                    x: "{x - 5}",
                    y: "{y - 5}",
                    width: "{w + 10}",
                    height: "{h + 10}",
                    rx: "14",
                    fill: "none",
                    stroke: "{accent}",
                    "stroke-width": "1.8",
                    opacity: "0.75",
                }
            }
            // Crisp Center-Stage medallion box
            rect {
                x: "{x}",
                y: "{y}",
                width: "{w}",
                height: "{h}",
                rx: "10",
                fill: "rgba(15, 10, 24, 0.94)",
                stroke: "{accent}",
                "stroke-width": "1.8",
            }
            // Padlock icon on left of medallion with clean breathing room before label
            path {
                d: "M {x + 9} {cy - 1} V {cy - 5} A 3.5 3.5 0 0 1 {x + 16} {cy - 5} V {cy - 1}",
                fill: "none",
                stroke: "#FFE4E6",
                "stroke-width": "1.5",
            }
            rect {
                x: "{x + 7}",
                y: "{cy - 1}",
                width: "11",
                height: "8",
                rx: "2",
                fill: "{accent}",
            }
            // Labels
            text {
                x: "{cx + 11}",
                y: "{cy - 3}",
                "text-anchor": "middle",
                fill: "#FFE4E6",
                "font-size": "7.4",
                "font-weight": "900",
                "letter-spacing": "0.05em",
                "{rule.badge_text}"
            }
            text {
                x: "{cx + 11}",
                y: "{cy + 9}",
                "text-anchor": "middle",
                fill: "#FDA4AF",
                "font-size": "6.0",
                "font-weight": "700",
                "letter-spacing": "0.04em",
                "{rule.subtitle}"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::duel_board::{
        BOARD_ZONE_SPECS, EMZ_SLOTS, OPP_LP_HUD, PHASE_STRIP_HUD, PLAYER_LP_HUD,
    };
    use ygo_psct_core::gist::extract_card_gist;
    use ygo_psct_core::types::{Attribute, CardData, Race};

    fn compile_with_gist(
        name: &str,
        desc: &str,
        card_type: CardType,
    ) -> (CardDocument, CardGist, Vec<VisualStep>) {
        let doc = ygo_psct_core::compile_card_text(desc, Some(card_type), None);
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let card = CardData {
            id: 10000001,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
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
        (doc, gist, steps)
    }

    fn test_playmat_obstacles(chain_link_active: bool) -> Vec<BadgeRect> {
        let mut obs = Vec::new();
        obs.push(BadgeRect::new(143, 322, 68, 36));
        for emz in EMZ_SLOTS {
            obs.push(BadgeRect::new(emz.x, emz.y - 12, emz.w, emz.h + 14));
        }
        if chain_link_active {
            obs.push(BadgeRect::new(
                CHAIN_LINK_NODE_CX - 52,
                CHAIN_LINK_NODE_CY - 44,
                104,
                88,
            ));
        }
        for hud in [PLAYER_LP_HUD, OPP_LP_HUD, PHASE_STRIP_HUD] {
            obs.push(BadgeRect::new(hud.x, hud.y, hud.w, hud.h));
        }
        for spec in BOARD_ZONE_SPECS.iter() {
            obs.push(BadgeRect::new(spec.x, spec.rim_y, spec.w, spec.rim_h));
        }
        obs
    }

    #[test]
    fn ticket4_zero_step_continuous_auras_floodgates_protections_and_rules() {
        // 1. Anti-Spell Fragrance (0 steps -> live Floodgate Aura frame on Spell/Trap Zones)
        {
            let (doc, gist, steps) = compile_with_gist(
                "Anti-Spell Fragrance",
                "Both players must Set Spell Cards before activating them. If either player Sets a Spell Card, that Spell Card cannot be activated until their next turn.",
                CardType::TRAP | CardType::CONTINUOUS,
            );
            let aura = extract_board_aura_state(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(CardType::TRAP | CardType::CONTINUOUS),
                (0, 0),
            );
            assert!(
                !aura.locks.is_empty(),
                "Anti-Spell Fragrance must emit Floodgate lock aura"
            );
            assert!(
                aura.locks.iter().any(|l| !l.is_self_lock
                    && l.side == BoardSide::Player
                    && l.zone == DuelZone::SpellTrapZone),
                "Anti-Spell Fragrance must lock Player Spell & Trap Zone, got {:?}",
                aura.locks
            );
            assert!(
                aura.locks.iter().any(|l| !l.is_self_lock
                    && l.side == BoardSide::Opponent
                    && l.zone == DuelZone::SpellTrapZone),
                "Anti-Spell Fragrance must symmetrically lock Opponent Spell & Trap Zone, got {:?}",
                aura.locks
            );
            assert!(!aura.summary_items.is_empty());
        }

        // 2. Mystic Mine (Floodgate + Self-Lock)
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mystic Mine",
                "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks
                    .iter()
                    .any(|l| !l.is_self_lock && l.side == BoardSide::Opponent),
                "Mystic Mine must emit opponent floodgate lock, got {:?}",
                aura.locks
            );
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.is_self_lock && l.side == BoardSide::Player),
                "Mystic Mine must emit player self-lock, got {:?}",
                aura.locks
            );
        }

        // 3. Amazoness Queen (0 steps -> BattleIndestructible Aegis shield on Player MZ)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Amazoness Queen",
                "\"Amazoness\" monsters you control cannot be destroyed by battle.",
                ct,
            );
            assert!(
                steps.is_empty(),
                "Amazoness Queen is a 0-step continuous monster"
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert_eq!(aura.shields.len(), 1);
            assert_eq!(
                aura.shields[0].primary_kind,
                AuraProtectionKind::BattleIndestructible
            );
            assert_eq!(aura.shields[0].side, BoardSide::Player);
            assert_eq!(aura.shields[0].zone, DuelZone::MonsterZone);
            assert!(!aura.summary_items.is_empty());
        }

        // 4. Aria the Melodious Diva (0 steps -> Aegis shield on Player MZ) & Red-Eyes Dark Dragoon (combined Target+Destroy Aegis)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Aria the Melodious Diva",
                "While this Special Summoned card is on the field, \"Melodious\" monsters you control cannot be targeted by card effects, or be destroyed by battle.",
                ct,
            );
            assert!(steps.is_empty());
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert_eq!(aura.shields.len(), 1);
            assert_eq!(aura.shields[0].side, BoardSide::Player);
            assert_eq!(aura.shields[0].zone, DuelZone::MonsterZone);
            assert_eq!(
                aura.shields[0].primary_kind,
                AuraProtectionKind::TargetImmune
            );
        }
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Red-Eyes Dark Dragoon",
                "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.side == BoardSide::Player && s.badge_label == "NO TARGET • DESTROY"),
                "Dragoon must combine TargetImmune + DestructionImmune into NO TARGET • DESTROY, got {:?}",
                aura.shields
            );
        }

        // 5. Double Summon (0 steps -> Extra Normal Summon NS +1 halo)
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Double Summon",
                "You can conduct 2 Normal Summons/Sets this turn, not just 1.",
                ct,
            );
            assert!(steps.is_empty());
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura
                .rule_modifiers
                .contains(&AuraRuleModifierKind::ExtraNormalSummon));
            assert!(!aura.summary_items.is_empty());
        }

        // 6. Ground Collapse & Ojama King (0 steps -> Physical Zone Lock X-out bars)
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Ground Collapse",
                "Select 2 Main Monster Zones on the field. Neither player can use the selected zones. You cannot select a zone that is occupied by a Monster Card.",
                ct,
            );
            assert!(steps.is_empty());
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock && l.locked_slot_count == 2),
                "Ground Collapse must emit 2-slot ZoneLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Ojama King",
                "\"Ojama Green\" + \"Ojama Yellow\" + \"Ojama Black\"\nChoose up to 3 of your opponent's unused Monster Zones. Those zones cannot be used.",
                ct,
            );
            assert!(steps.is_empty());
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Opponent
                        && l.locked_slot_count == 3
                }),
                "Ojama King must emit 3-slot Opponent ZoneLock, got {:?}",
                aura.locks
            );
        }

        // 7. Vanilla Normal Monster must remain clean (`aura.is_empty()`)
        {
            let ct = CardType::MONSTER | CardType::NORMAL;
            let (doc, gist, steps) = compile_with_gist(
                "Blue-Eyes White Dragon",
                "This legendary dragon is a powerful engine of destruction. Virtually invincible, very few have faced this awesome creature and lived to tell the tale.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.is_empty(),
                "Vanilla Normal Monster must not emit false auras: {aura:?}"
            );
        }
    }

    #[test]
    fn ticket4_compiled_modern_psct_zone_locks_redirects_shields_rules_and_origins() {
        // 1. Kashtira Shangri-Ira: ZoneLock on MZ & S&T + DestructionReplacement shield
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Kashtira Shangri-Ira",
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock
                        && l.zone == DuelZone::MonsterZone),
                "Kashtira Shangri-Ira must emit ZoneLock on MonsterZone, got {:?}",
                aura.locks
            );
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock
                        && l.zone == DuelZone::SpellTrapZone),
                "Kashtira Shangri-Ira must emit ZoneLock on SpellTrapZone, got {:?}",
                aura.locks
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.primary_kind == AuraProtectionKind::DestructionReplacement
                        && s.zone == DuelZone::MonsterZone
                }),
                "Kashtira Shangri-Ira must emit DestructionReplacement shield on MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().all(|s| s.zone != DuelZone::GY),
                "DestructionReplacement shield must never leak onto GY, got {:?}",
                aura.shields
            );
        }

        // 2. Macro Cosmos, Dimensional Fissure, Dimension Shifter: Symmetric GY -> Banished Detour Streams
        for (name, desc, ct, expect_hand_origin) in [
            (
                "Macro Cosmos",
                "When this card is activated: You can Special Summon 1 \"Helios - The Primordial Sun\" from your hand or Deck. While this card is face-up on the field, any card sent to the GY is banished instead.",
                CardType::TRAP | CardType::CONTINUOUS,
                false,
            ),
            (
                "Dimensional Fissure",
                "Any monster sent to the GY is banished instead.",
                CardType::SPELL | CardType::CONTINUOUS,
                false,
            ),
            (
                "Dimension Shifter",
                "If you have no cards in your GY (Quick Effect): You can send this card from your hand to the GY; until the end of the next turn, any card sent to the GY is banished instead.",
                CardType::MONSTER | CardType::EFFECT,
                true,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.redirects.contains(&AuraRedirectSpec {
                    side: BoardSide::Player,
                    dest: AuraRedirectDest::Banished,
                }) && aura.redirects.contains(&AuraRedirectSpec {
                    side: BoardSide::Opponent,
                    dest: AuraRedirectDest::Banished,
                }),
                "{name} must emit symmetric Player+Opponent GY->Banished redirect streams, got {:?}",
                aura.redirects
            );
            if expect_hand_origin {
                assert!(
                    aura.origin_beacons.contains(&SelfOriginKind::Hand),
                    "{name} must emit Hand origin beacon, got {:?}",
                    aura.origin_beacons
                );
            }
        }

        // 3. Mound of the Bound Creator: Symmetric Aegis protection shields on BOTH Player & Opponent MZ
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mound of the Bound Creator",
                "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage. When this card on the field is destroyed by card effect and sent to the GY: You can add 1 DIVINE monster from your Deck to your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && s.primary_kind == AuraProtectionKind::TargetImmune
                }),
                "Mound must emit Player MZ Aegis protection shield, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.zone == DuelZone::MonsterZone
                        && s.primary_kind == AuraProtectionKind::TargetImmune
                }),
                "Mound must symmetrically emit Opponent MZ Aegis protection shield, got {:?}",
                aura.shields
            );
        }

        // 4. The Arrival Cyberse @Ignister: Unaffected prismatic Towers shield
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "The Arrival Cyberse @Ignister",
                "3+ monsters with different Attributes\nYou can only control 1 \"The Arrival Cyberse @Ignister\". The original ATK of this card becomes 1000 x the number of Link Materials used for its Link Summon. Unaffected by other cards' effects. Once per turn: You can target 1 other monster on the field; destroy it, and if you do, Special Summon 1 \"@Ignister Token\" (Cyberse/DARK/Level 1/ATK 0/DEF 0) to your zone this card points to.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.primary_kind == AuraProtectionKind::Unaffected),
                "The Arrival must emit Unaffected shield, got {:?}",
                aura.shields
            );
        }

        // 5. Super Polymerization & Accesscode Talker: Unrespondable Center-Stage padlock wave
        for (name, desc, ct) in [
            (
                "Super Polymerization",
                "Discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from either field as Fusion Material. Neither player can activate cards or effects in response to this card's activation.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Accesscode Talker",
                "2+ Effect Monsters\nYour opponent cannot activate cards or effects in response to this card's effect activations. If this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.rule_modifiers.contains(&AuraRuleModifierKind::Unrespondable),
                "{name} must emit Unrespondable modifier, got {:?}",
                aura.rule_modifiers
            );
        }

        // 6. Infinite Impermanence (TrapFromHand + Hand origin), Traptrix Holeutea (TrapSetTurn),
        //    and Labrynth Cooclock (effect-scoped Hand -> GY Self-Activation Origin Beacons)
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Infinite Impermanence",
                "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(aura
                .rule_modifiers
                .contains(&AuraRuleModifierKind::TrapFromHand));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Hand));
        }
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Traptrix Holeutea",
                "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.) You can banish this card from your GY, then target 1 \"Traptrix\" monster in your GY; Special Summon it. You can only use 1 \"Traptrix Holeutea\" effect per turn, and only once that turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::TrapSetTurn),
                "Traptrix Holeutea must emit TrapSetTurn fast-track lightning arc, got {:?}",
                aura.rule_modifiers
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Labrynth Cooclock",
                "(Quick Effect): You can discard this card; this turn, you can activate 1 Normal Trap Card that was Set this turn, if you control a \"Labrynth\" monster. If a card(s) is sent from your hand to the GY to activate your Normal Trap Card or your \"Labrynth\" card or effect, except \"Labrynth Cooclock\", while this card is in your GY (except during the Damage Step): You can add this card to your hand or Special Summon it. You can only use each effect of \"Labrynth Cooclock\" once per turn.",
                ct,
            );
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(aura_eff1.origin_beacons.contains(&SelfOriginKind::Hand));
            let last_idx = steps.len().saturating_sub(1);
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(
                aura_eff2.origin_beacons.contains(&SelfOriginKind::Gy),
                "Labrynth Cooclock effect 2 must surface GY origin beacon, got {:?}",
                aura_eff2.origin_beacons
            );
        }

        // 7. Ash Blossom & Joyous Spring: Hand Origin Beacon AND must NOT emit modal choice tabs
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::TUNER;
            let (doc, gist, steps) = compile_with_gist(
                "Ash Blossom & Joyous Spring",
                "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card(s) from the Deck to the hand.\n● Special Summon a Monster Card(s) from the Deck.\n● Send a card(s) from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Hand));
            assert!(
                extract_modal_branch_group(Some(&doc), &steps).is_none(),
                "Ash Blossom umbrella negator bullets must NOT split into modal resolution tabs"
            );
        }
    }

    #[test]
    fn ticket4_modal_branching_selection_switching_and_rng_outcomes() {
        // 1. Triple Tactics Talent: 3 mutually exclusive modal branches
        {
            let ct = CardType::SPELL;
            let (doc, _gist, steps) = compile_with_gist(
                "Triple Tactics Talent",
                "If your opponent has activated a monster effect during your Main Phase this turn: Activate 1 of these effects;\n● Draw 2 cards.\n● Take control of 1 monster your opponent controls until the End Phase.\n● Look at your opponent's hand, and choose 1 card from it to shuffle into the Deck.\nYou can only activate 1 \"Triple Tactics Talent\" per turn.",
                ct,
            );
            let group = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Triple Tactics Talent must emit ModalBranchGroup");
            assert_eq!(group.mode, ModalBranchMode::ExclusiveChoice);
            assert_eq!(group.branches.len(), 3);
            assert_eq!(group.default_selected(), Some(0));

            let vis0 = group.visible_step_indices(Some(0));
            let vis1 = group.visible_step_indices(Some(1));
            let vis2 = group.visible_step_indices(Some(2));
            assert!(!vis0.is_empty() && !vis1.is_empty() && !vis2.is_empty());
            assert!(
                vis0.iter().all(|i| !vis1.contains(i) && !vis2.contains(i)),
                "Exclusive modal branches must partition step indices cleanly: {vis0:?} / {vis1:?} / {vis2:?}"
            );
            assert_eq!(group.branch_owning_step(vis1[0]), Some(1));
            assert_eq!(group.entry_step_for_selection(Some(2)), Some(vis2[0]));
        }

        // 2. Arrive in Light: non-modal Effect 1 preserved alongside 2 exclusive modal bullets
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, _gist, steps) = compile_with_gist(
                "Arrive in Light",
                "When this card is activated: Place 1 Level 1 Dragon monster from your hand or Deck on top of the Deck. Neither player can return \"Stardust Dragon\", or a Synchro Monster that lists \"Stardust Dragon\" in its text, from the field to the Extra Deck. If a Synchro Monster(s) is Special Summoned (except during the Damage Step): You can apply 1 of these effects, but you cannot apply that same effect of \"Arrive in Light\" again this turn.\n● Draw 1 card.\n● Special Summon 1 Tuner from your hand.",
                ct,
            );
            let group = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Arrive in Light must emit ModalBranchGroup");
            assert_eq!(group.mode, ModalBranchMode::ExclusiveChoice);
            assert_eq!(group.branches.len(), 2);
            assert!(
                !group.leading_outer_indices.is_empty(),
                "Arrive in Light must keep Effect 1 in leading_outer_indices"
            );
            let vis0 = group.visible_step_indices(Some(0));
            let vis1 = group.visible_step_indices(Some(1));
            assert!(vis0.contains(&group.leading_outer_indices[0]));
            assert!(vis1.contains(&group.leading_outer_indices[0]));
            assert_ne!(vis0, vis1);
        }

        // 3. Agave Dragon: Sequential bullets default to All (`None`) + per-bullet isolation
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, _gist, steps) = compile_with_gist(
                "Agave Dragon",
                "2+ monsters, except Tokens\nIf this card is Link Summoned: You can apply these effects in sequence, depending on the Types of monsters in the GYs (skip over any that do not apply). You can only use this effect of \"Agave Dragon\" once per turn.\n● Inflict 100 damage to your opponent for each Dragon.\n● Gain 200 LP for each Dinosaur.\n● All monsters your opponent currently controls lose 300 ATK for each Sea Serpent.\n● This card gains 400 ATK for each Wyrm.",
                ct,
            );
            let group = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Agave Dragon must emit SequentialBullets group");
            assert_eq!(group.mode, ModalBranchMode::SequentialBullets);
            assert_eq!(group.default_selected(), None);
            assert_eq!(group.branches.len(), 4);
            let all_vis = group.visible_step_indices(None);
            let only_b2 = group.visible_step_indices(Some(2));
            assert!(all_vis.len() >= 4);
            assert!(only_b2.len() < all_vis.len());
        }

        // 4. Time Wizard: Coin Toss shared prefix + 2 RNG Outcome branches
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, _gist, steps) = compile_with_gist(
                "Time Wizard",
                "Once per turn: You can toss a coin and call it. If you call it right, destroy all monsters your opponent controls. If you call it wrong, destroy as many monsters you control as possible, and if you do, take damage equal to half the total ATK those destroyed monsters had while face-up on the field.",
                ct,
            );
            let group = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Time Wizard must emit RngOutcome branch group");
            assert_eq!(group.mode, ModalBranchMode::RngOutcome);
            assert_eq!(group.branches.len(), 2);
            assert!(!group.shared_prefix_indices.is_empty());
            let heads = group.visible_step_indices(Some(0));
            let tails = group.visible_step_indices(Some(1));
            assert!(heads.contains(&group.shared_prefix_indices[0]));
            assert!(tails.contains(&group.shared_prefix_indices[0]));
            assert_ne!(heads, tails);
        }
    }

    #[test]
    fn ticket4_180_symmetry_and_collision_free_badge_invariants() {
        // 1. Exact 180° symmetry of locked slot centers for counts 1..=5
        for count in 1u8..=5 {
            let p_xs = locked_slot_xs(BoardSide::Player, count);
            let o_xs = locked_slot_xs(BoardSide::Opponent, count);
            assert_eq!(p_xs.len(), o_xs.len());
            for (&px, &ox) in p_xs.iter().zip(o_xs.iter()) {
                assert_eq!(
                    px + ox,
                    PLAYMAT_WIDTH,
                    "Locked slot X must be 180° symmetric for count={count}: {px} + {ox} != {PLAYMAT_WIDTH}"
                );
            }
        }

        // 2. Exact 180° symmetry of GY-Redirect intercept points
        let (pix, piy) = redirect_intercept_point(BoardSide::Player);
        let (oix, oiy) = redirect_intercept_point(BoardSide::Opponent);
        assert_eq!(pix + oix, PLAYMAT_WIDTH);
        assert_eq!(piy + oiy, PLAYMAT_HEIGHT);

        // 3. Stress-test simultaneous crowded auras (Shields + ZoneLock + Redirects + Unrespondable + ExtraNS + Origin)
        //    under active Chain Link: zero badge overlaps, zero HUD/rim overlaps, zero out-of-bounds clips!
        let mut crowded = BoardAuraState::default();
        upsert_shield(
            &mut crowded.shields,
            AuraProtectionKind::Unaffected,
            BoardSide::Player,
            DuelZone::MonsterZone,
        );
        upsert_shield(
            &mut crowded.shields,
            AuraProtectionKind::TargetImmune,
            BoardSide::Opponent,
            DuelZone::MonsterZone,
        );
        upsert_lock(
            &mut crowded.locks,
            AuraFloodgateKind::ZoneLock,
            BoardSide::Opponent,
            DuelZone::SpellTrapZone,
            false,
            2,
        );
        upsert_lock(
            &mut crowded.locks,
            AuraFloodgateKind::SummonLock,
            BoardSide::Player,
            DuelZone::ExtraDeck,
            true,
            0,
        );
        push_unique_redirect(
            &mut crowded.redirects,
            BoardSide::Player,
            AuraRedirectDest::Banished,
        );
        push_unique_redirect(
            &mut crowded.redirects,
            BoardSide::Opponent,
            AuraRedirectDest::Banished,
        );
        push_unique_rule(
            &mut crowded.rule_modifiers,
            AuraRuleModifierKind::Unrespondable,
        );
        push_unique_rule(
            &mut crowded.rule_modifiers,
            AuraRuleModifierKind::ExtraNormalSummon,
        );
        push_unique_origin(&mut crowded.origin_beacons, SelfOriginKind::Hand);

        let obstacles = test_playmat_obstacles(true);
        let mut placed = Vec::new();
        pre_reserve_aura_vfx_obstacles(&crowded, true, None, &mut placed);
        let geom = layout_board_aura_overlays(&crowded, true, None, &obstacles, &mut placed);

        // Verify every floating aura badge lies strictly inside the playmat and doesn't collide with obstacles or sibling badges
        let mut badge_rects: Vec<(&str, BadgeRect)> = Vec::new();
        for s in &geom.shields {
            if s.show_badge {
                badge_rects.push((
                    s.badge_text,
                    BadgeRect::from_center(s.badge_x, s.badge_y, s.badge_w, 18),
                ));
            }
        }
        for l in &geom.locks {
            if l.show_badge {
                badge_rects.push((
                    l.badge_text,
                    BadgeRect::from_center(l.badge_x, l.badge_y, l.badge_w, 18),
                ));
            }
        }
        for r in &geom.redirects {
            if r.show_badge {
                badge_rects.push((
                    r.badge_text,
                    BadgeRect::from_center(r.badge_x, r.badge_y, r.badge_w, 18),
                ));
            }
        }
        for m in &geom.rule_modifiers {
            if m.kind != AuraRuleModifierKind::Unrespondable {
                badge_rects.push((
                    m.badge_text,
                    BadgeRect::from_center(m.badge_x, m.badge_y, m.badge_w, 18),
                ));
            } else {
                // Verify Unrespondable shifted cleanly into right corridor when Chain Link is active
                assert_eq!(m.cx, 540);
                assert_eq!(m.cy, PLAYMAT_CENTER_Y);
            }
        }
        for b in &geom.origin_beacons {
            if b.show_badge {
                badge_rects.push((
                    b.badge_text,
                    BadgeRect::from_center(b.badge_x, b.badge_y, b.badge_w, 18),
                ));
            }
        }

        for (i, (label, r)) in badge_rects.iter().enumerate() {
            assert!(
                r.x >= 10
                    && r.x + r.w <= PLAYMAT_WIDTH - 10
                    && r.y >= 10
                    && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                "Aura badge {label:?} clipped outside playmat: {r:?}"
            );
            for (_j, (other_label, other_r)) in badge_rects.iter().enumerate().skip(i + 1) {
                assert!(
                    !r.intersects(other_r, 0),
                    "Aura badges {label:?} ({r:?}) and {other_label:?} ({other_r:?}) overlapped!"
                );
            }
        }

        // 4. Audit rendered SVG VNode trees: never place both CSS `duel-anim-*` and SMIL `<animateTransform>` on the same element.
        fn audit_no_mixed_css_and_smil_transform(node: &dioxus::dioxus_core::VNode) {
            for root_idx in 0..node.template.roots.len() {
                audit_t_node(node, &node.template.roots[root_idx]);
            }
        }
        fn audit_t_node(
            vnode: &dioxus::dioxus_core::VNode,
            tn: &dioxus::dioxus_core::TemplateNode,
        ) {
            if let dioxus::dioxus_core::TemplateNode::Element {
                attrs, children, ..
            } = tn
            {
                let mut has_css_anim = false;
                for attr in *attrs {
                    if let dioxus::dioxus_core::TemplateAttribute::Static { name, value, .. } = attr
                    {
                        if *name == "class" && value.contains("duel-anim-") {
                            has_css_anim = true;
                        }
                    } else if let dioxus::dioxus_core::TemplateAttribute::Dynamic { id } = attr {
                        for dyn_attr in &*vnode.dynamic_attrs[*id] {
                            if dyn_attr.name == "class" {
                                if let dioxus::dioxus_core::AttributeValue::Text(t) =
                                    &dyn_attr.value
                                {
                                    if t.contains("duel-anim-") {
                                        has_css_anim = true;
                                    }
                                }
                            }
                        }
                    }
                }
                let has_direct_animate_transform = children.iter().any(|c| {
                    matches!(
                        c,
                        dioxus::dioxus_core::TemplateNode::Element {
                            tag: "animateTransform",
                            ..
                        }
                    )
                });
                assert!(
                    !(has_css_anim && has_direct_animate_transform),
                    "SVG element must never combine CSS duel-anim-* and SMIL <animateTransform> on the same node"
                );
                for ch in *children {
                    audit_t_node(vnode, ch);
                }
            } else if let dioxus::dioxus_core::TemplateNode::Dynamic { id } = tn {
                match &vnode.dynamic_nodes[*id] {
                    dioxus::dioxus_core::DynamicNode::Fragment(list) => {
                        for child in list {
                            audit_no_mixed_css_and_smil_transform(child);
                        }
                    }
                    dioxus::dioxus_core::DynamicNode::Component(comp) => {
                        let _ = comp;
                    }
                    _ => {}
                }
            }
        }

        if let Ok(vnode) = render_aura_underlay_svg(&geom) {
            audit_no_mixed_css_and_smil_transform(&vnode);
        }
        if let Ok(vnode) = render_aura_foreground_svg(&geom) {
            audit_no_mixed_css_and_smil_transform(&vnode);
        }
    }

    #[test]
    fn ticket4_protection_shields_normalize_extra_deck_to_on_field_only() {
        let on_field_only = |shields: &[AuraShieldSpec]| {
            shields.iter().all(|s| {
                matches!(
                    s.zone,
                    DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field
                )
            })
        };

        // 1. Dragonmaid Cehrmba: "Dragon Fusion Monsters you control cannot be destroyed by your opponent's card effects."
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dragonmaid Cehrmba",
                "Dragon Fusion Monsters you control cannot be destroyed by your opponent's card effects. You can only use each of the following effects of \"Dragonmaid Cehrmba\" once per turn. You can discard this card; Special Summon 1 \"Dragonmaid\" monster from your GY or banishment, except \"Dragonmaid Cehrmba\". At the end of the Battle Phase: You can return this card to the hand, and if you do, Special Summon 1 Level 4 or lower \"Dragonmaid\" monster from your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && s.primary_kind == AuraProtectionKind::DestructionImmune
                }),
                "Dragonmaid Cehrmba must shield Player MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                on_field_only(&aura.shields),
                "Dragonmaid Cehrmba shields must never leak onto ExtraDeck or off-field zones: {:?}",
                aura.shields
            );
        }

        // 2. Shiranui Skillsaga Supremacy: Synchro protection + FIRE battle protection -> MonsterZone only
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Shiranui Skillsaga Supremacy",
                "2+ Zombie monsters\nSynchro Monsters you control cannot be destroyed by card effects. FIRE monsters you control cannot be destroyed by battle. During your opponent's turn (Quick Effect): You can target 1 of your banished Zombie Synchro Monsters; Special Summon it to your zone this card points to. You can only use this effect of \"Shiranui Skillsaga Supremacy\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone),
                "Shiranui Skillsaga Supremacy must shield Player MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                on_field_only(&aura.shields),
                "Shiranui Skillsaga Supremacy shields must stay on-field only: {:?}",
                aura.shields
            );
        }

        // 3. Code Hack & Time Thief Hack: Link / Xyz monster protections on Trap/Spell cards -> MonsterZone only
        for (name, desc, ct) in [
            (
                "Code Hack",
                "Cyberse Link Monsters you control cannot be destroyed by your opponent's card effects.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Time Thief Hack",
                "During the turn they are Special Summoned, Xyz Monsters you control cannot be destroyed by your opponent's card effects, also your opponent cannot target them with card effects.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone),
                "{name} must normalize Extra Deck monster protection to Player MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                on_field_only(&aura.shields),
                "{name} shields must never leak onto ExtraDeck or off-field zones: {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn ticket4_origin_beacons_strictly_scoped_per_active_effect() {
        // 1. Big Welcome Labrynth: Effect 1 (on-field Trap) has NO GY origin beacon; Effect 2 (GY banish) has GY origin beacon
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Big Welcome Labrynth",
                "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY, then return 1 monster you control to the hand. You can banish this card from your GY, then target 1 Fiend monster you control, or, if you control a Level 8 or higher Fiend monster, you can target 1 card your opponent controls instead; return that card to the hand. You can only use 1 \"Big Welcome Labrynth\" effect per turn, and only once that turn.",
                ct,
            );
            assert!(steps.len() >= 3);
            let aura_eff1_s0 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let aura_eff1_s1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (1, 1));
            assert!(
                aura_eff1_s0.origin_beacons.is_empty() && aura_eff1_s1.origin_beacons.is_empty(),
                "Big Welcome Labrynth Effect 1 (on-field) must not inherit GY origin beacon: s0={:?}, s1={:?}",
                aura_eff1_s0.origin_beacons,
                aura_eff1_s1.origin_beacons
            );
            let last_idx = steps.len() - 1;
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(
                aura_eff2.origin_beacons.contains(&SelfOriginKind::Gy),
                "Big Welcome Labrynth Effect 2 must emit GY origin beacon, got {:?}",
                aura_eff2.origin_beacons
            );
        }

        // 2. Tri-Brigade Fraktall: Effect 1 has Hand origin; Effect 2 (on-field Ignition) must NOT inherit Hand origin
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Tri-Brigade Fraktall",
                "You can send this card from your hand or field to the GY; send 1 Level 3 or lower Beast, Beast-Warrior, or Winged Beast monster from your Deck to the GY. You can banish any number of Beast, Beast-Warrior, and/or Winged Beast monsters in your GY; Special Summon 1 Beast, Beast-Warrior, or Winged Beast Link Monster from your Extra Deck, with Link Rating equal to the number banished, also you can only use Beast, Beast-Warrior, and Winged Beast monsters as Link Material for the rest of this turn. You can only use each effect of \"Tri-Brigade Fraktall\" once per turn.",
                ct,
            );
            assert!(steps.len() >= 4);
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura_eff1.origin_beacons.contains(&SelfOriginKind::Hand),
                "Tri-Brigade Fraktall Effect 1 must emit Hand origin beacon, got {:?}",
                aura_eff1.origin_beacons
            );
            let last_idx = steps.len() - 1;
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(
                !aura_eff2.origin_beacons.contains(&SelfOriginKind::Hand),
                "Tri-Brigade Fraktall Effect 2 (on-field Ignition) must not inherit Hand origin beacon, got {:?}",
                aura_eff2.origin_beacons
            );
        }
    }

    #[test]
    fn ticket4_self_locks_do_not_leak_sibling_or_cost_zones() {
        let forbidden_leak_zones = [DuelZone::GY, DuelZone::Hand, DuelZone::SpellTrapZone];

        // 1. Branded Opening: self-lock must never leak GY, Hand, or Spell & Trap Zone; also Effect 1 has no GY origin leak
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Branded Opening",
                "Discard 1 card, then take 1 \"Despia\" monster from your Deck, and either add it to your hand or Special Summon it in Defense Position, also for the rest of this turn after this card resolves, you cannot Special Summon monsters from the Extra Deck, except Fusion Monsters. If a Fusion Monster(s) you control would be destroyed by card effect, you can banish this card from your GY instead. You can only use each effect of \"Branded Opening\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                !self_locks.is_empty(),
                "Branded Opening must emit a self-lock, got {:?}",
                aura.locks
            );
            for lk in &self_locks {
                assert!(
                    !forbidden_leak_zones.contains(&lk.zone),
                    "Branded Opening self-lock leaked unrelated zone {:?}: {:?}",
                    lk.zone,
                    self_locks
                );
            }
            assert!(
                !aura.origin_beacons.contains(&SelfOriginKind::Gy),
                "Branded Opening Effect 1 must not inherit GY origin from Effect 2: {:?}",
                aura.origin_beacons
            );
            assert!(
                aura.shields.iter().all(|s| s.zone == DuelZone::MonsterZone),
                "Branded Opening DestructionReplacement shield for Fusion Monsters must stay on MonsterZone, got {:?}",
                aura.shields
            );
        }

        // 2. Splash Mage: GY target cost must not leak GY into the Cyberse Special Summon self-lock
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Splash Mage",
                "2 Cyberse monsters\nYou can target 1 Cyberse monster in your GY; Special Summon it in Defense Position, but negate its effects, also you cannot Special Summon monsters for the rest of this turn, except Cyberse monsters. You can only use this effect of \"Splash Mage\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                self_locks.iter().any(|l| l.zone == DuelZone::MonsterZone),
                "Splash Mage must self-lock Player MonsterZone, got {:?}",
                self_locks
            );
            for lk in &self_locks {
                assert!(
                    !forbidden_leak_zones.contains(&lk.zone),
                    "Splash Mage self-lock leaked unrelated zone {:?}: {:?}",
                    lk.zone,
                    self_locks
                );
            }
        }
    }

    #[test]
    fn ticket4_modal_branch_group_preserves_trailing_sentence_steps() {
        // Construct a Block::NumberedEffect with a preamble sentence, 2 modal bullets,
        // AND a step-bearing trailing_sentences entry, plus a following Block::NumberedEffect.
        let (doc_draw, _, _) = compile_with_gist("S1", "Draw 1 card.", CardType::SPELL);
        let (doc_pop, _, _) = compile_with_gist(
            "S2",
            "Destroy 1 monster your opponent controls.",
            CardType::SPELL,
        );
        let (doc_banish, _, _) =
            compile_with_gist("S3", "Banish 1 card from your GY.", CardType::SPELL);
        let (doc_discard, _, _) = compile_with_gist("S4", "Discard 1 card.", CardType::SPELL);

        let first_sent = |d: &CardDocument| match d.all_blocks().next().unwrap() {
            Block::NumberedEffect { sentences, .. } => sentences[0].clone(),
            other => panic!("expected NumberedEffect, got {other:?}"),
        };

        let preamble_sent = first_sent(&doc_discard);
        let bullet_a_sent = first_sent(&doc_draw);
        let bullet_b_sent = first_sent(&doc_pop);
        let trailing_sent = first_sent(&doc_banish);
        let outer_after_sent = first_sent(&doc_draw);

        let modal_block = Block::NumberedEffect {
            index: 1,
            span: ygo_psct_core::types::Span::new(0, 10),
            sentences: vec![preamble_sent],
            bullets: vec![
                ygo_psct_core::types::ModalBullet {
                    leading_trivia_and_marker: ygo_psct_core::types::Span::new(10, 12),
                    span: ygo_psct_core::types::Span::new(10, 20),
                    sentence: bullet_a_sent,
                    trailing_sentences: vec![],
                },
                ygo_psct_core::types::ModalBullet {
                    leading_trivia_and_marker: ygo_psct_core::types::Span::new(20, 22),
                    span: ygo_psct_core::types::Span::new(20, 30),
                    sentence: bullet_b_sent,
                    trailing_sentences: vec![],
                },
            ],
            trailing_sentences: vec![trailing_sent],
        };
        let outer_block = Block::NumberedEffect {
            index: 2,
            span: ygo_psct_core::types::Span::new(30, 40),
            sentences: vec![outer_after_sent],
            bullets: vec![],
            trailing_sentences: vec![],
        };
        let synthetic_doc = CardDocument {
            raw_text: String::new(),
            pendulum_blocks: vec![],
            monster_blocks: vec![modal_block, outer_block],
            unclassified_warnings: vec![],
        };
        let steps: Vec<VisualStep> = synthetic_doc
            .all_visual_steps()
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(
            steps.len(),
            5,
            "Expected 5 steps (preamble + 2 bullets + trailing_sentence + outer_block)"
        );

        let group = extract_modal_branch_group(Some(&synthetic_doc), &steps)
            .expect("Synthetic modal block with trailing sentence must emit ModalBranchGroup");
        assert_eq!(group.shared_prefix_indices, vec![0]);
        assert_eq!(group.branches.len(), 2);
        assert_eq!(group.branches[0].step_indices, vec![1]);
        assert_eq!(group.branches[1].step_indices, vec![2]);
        assert_eq!(
            group.trailing_outer_indices,
            vec![3, 4],
            "trailing_sentences step (3) and subsequent block step (4) must both be preserved"
        );
        assert_eq!(group.visible_step_indices(Some(0)), vec![0, 1, 3, 4]);
        assert_eq!(group.visible_step_indices(Some(1)), vec![0, 2, 3, 4]);
    }

    #[test]
    fn ticket4_unrespondable_dual_crowded_and_trap_from_hand_geometry_invariants() {
        // 1. Unrespondable with BOTH chain_link_active == true AND center_stage.is_some():
        //    must have ZERO overlap with OPP_MONSTER_SPEC, PLAYER_MONSTER_SPEC, EMZ_SLOTS,
        //    CHAIN_LINK_NODE, Battle-Line indicator, OPP_BANISHED, and center_stage.rect.
        let cs = CenterStageOverlay {
            kind: crate::components::duel_board::CenterStageWidgetKind::CoinToss,
            cx: 540,
            cy: PLAYMAT_CENTER_Y,
            rect: BadgeRect::from_center(
                540,
                PLAYMAT_CENTER_Y,
                crate::components::duel_board::CHAIN_LINK_NODE_W,
                crate::components::duel_board::CHAIN_LINK_NODE_H,
            ),
            title: "COIN TOSS",
            subtitle: "HEADS / TAILS".to_string(),
            accent_color: "#FBBF24",
        };
        let mut unresp_aura = BoardAuraState::default();
        push_unique_rule(
            &mut unresp_aura.rule_modifiers,
            AuraRuleModifierKind::Unrespondable,
        );
        let mut obstacles = test_playmat_obstacles(true);
        obstacles.push(cs.rect);
        let mut placed = Vec::new();
        pre_reserve_aura_vfx_obstacles(&unresp_aura, true, Some(&cs), &mut placed);
        let geom =
            layout_board_aura_overlays(&unresp_aura, true, Some(&cs), &obstacles, &mut placed);
        let m = geom
            .rule_modifiers
            .iter()
            .find(|r| r.kind == AuraRuleModifierKind::Unrespondable)
            .expect("Unrespondable overlay must be laid out");

        let opp_mz = board_zone_spec(BoardSide::Opponent, DuelZone::MonsterZone);
        let player_mz = board_zone_spec(BoardSide::Player, DuelZone::MonsterZone);
        let opp_ban = board_zone_spec(BoardSide::Opponent, DuelZone::Banished);
        let must_clear: [(&str, BadgeRect); 8] = [
            (
                "OPP_MONSTER_SPEC",
                BadgeRect::new(opp_mz.x, opp_mz.y, opp_mz.w, opp_mz.h),
            ),
            (
                "PLAYER_MONSTER_SPEC",
                BadgeRect::new(player_mz.x, player_mz.y, player_mz.w, player_mz.h),
            ),
            (
                "OPP_BANISHED",
                BadgeRect::new(opp_ban.x, opp_ban.y, opp_ban.w, opp_ban.h),
            ),
            ("BATTLE_LINE", BadgeRect::new(143, 322, 68, 36)),
            (
                "EMZ_LEFT",
                BadgeRect::new(
                    EMZ_SLOTS[0].x,
                    EMZ_SLOTS[0].y - 12,
                    EMZ_SLOTS[0].w,
                    EMZ_SLOTS[0].h + 14,
                ),
            ),
            (
                "EMZ_RIGHT",
                BadgeRect::new(
                    EMZ_SLOTS[1].x,
                    EMZ_SLOTS[1].y - 12,
                    EMZ_SLOTS[1].w,
                    EMZ_SLOTS[1].h + 14,
                ),
            ),
            (
                "CHAIN_LINK_NODE",
                BadgeRect::new(CHAIN_LINK_NODE_CX - 52, CHAIN_LINK_NODE_CY - 44, 104, 88),
            ),
            ("CENTER_STAGE", cs.rect),
        ];
        for (name, obs_rect) in must_clear {
            assert!(
                !m.rect.intersects(&obs_rect, 0),
                "Unrespondable medallion ({:?}) overlapped {name} ({obs_rect:?}) under chain_link + center_stage!",
                m.rect
            );
        }

        // 2. Red Reboot (TrapFromHand) & Traptrix Holeutea (TrapSetTurn):
        //    badges must remain inside the S/T + Hand transition band and never float up into MonsterZone.
        let st = board_zone_spec(BoardSide::Player, DuelZone::SpellTrapZone);
        let hand = board_zone_spec(BoardSide::Player, DuelZone::Hand);
        for (name, desc, ct, expected_kind) in [
            (
                "Red Reboot",
                "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card face-down, then they can Set 1 other Trap directly from their Deck. For the rest of this turn after this card resolves, your opponent cannot activate Trap Cards. You can activate this card from your hand by paying half your LP.",
                CardType::TRAP | CardType::COUNTER,
                AuraRuleModifierKind::TrapFromHand,
            ),
            (
                "Traptrix Holeutea",
                "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.) You can banish this card from your GY, then target 1 \"Traptrix\" monster in your GY; Special Summon it. You can only use 1 \"Traptrix Holeutea\" effect per turn, and only once that turn.",
                CardType::TRAP,
                AuraRuleModifierKind::TrapSetTurn,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            let obs = test_playmat_obstacles(false);
            let mut placed_trap = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed_trap);
            let g = layout_board_aura_overlays(&aura, false, None, &obs, &mut placed_trap);
            let rule_ov = g
                .rule_modifiers
                .iter()
                .find(|r| r.kind == expected_kind)
                .unwrap_or_else(|| panic!("{name} must lay out {expected_kind:?}"));
            let badge_rect =
                BadgeRect::from_center(rule_ov.badge_x, rule_ov.badge_y, rule_ov.badge_w, 18);
            assert!(
                badge_rect.y >= st.slot_body_y && badge_rect.y + badge_rect.h <= hand.y,
                "{name} {expected_kind:?} badge ({badge_rect:?}) drifted outside S/T..Hand transition band ({}..{})",
                st.slot_body_y,
                hand.y
            );
            for ob in &obs {
                assert!(
                    !badge_rect.intersects(ob, 0),
                    "{name} {expected_kind:?} badge ({badge_rect:?}) collided with playmat obstacle ({ob:?})"
                );
            }
        }
    }

    #[test]
    fn ticket4_no_false_hand_origin_beacons_regression() {
        // 1. Labrynth Cooclock (#2511):
        //    Effect 1 discards self from Hand -> Hand origin.
        //    Effect 2 triggers when another card is sent from hand to GY while this card is in GY ->
        //    must emit ONLY SelfOriginKind::Gy (never SelfOriginKind::Hand).
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Labrynth Cooclock",
                "(Quick Effect): You can discard this card; this turn, you can activate 1 Normal Trap Card that was Set this turn, if you control a \"Labrynth\" monster. If a card(s) is sent from your hand to the GY to activate your Normal Trap Card or your \"Labrynth\" card or effect, except \"Labrynth Cooclock\", while this card is in your GY (except during the Damage Step): You can add this card to your hand, or Special Summon it. You can only use each effect of \"Labrynth Cooclock\" once per turn.",
                ct,
            );
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert_eq!(
                aura_eff1.origin_beacons,
                vec![SelfOriginKind::Hand],
                "Labrynth Cooclock Effect 1 must emit only Hand origin"
            );
            let last_idx = steps.len().saturating_sub(1);
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert_eq!(
                aura_eff2.origin_beacons,
                vec![SelfOriginKind::Gy],
                "Labrynth Cooclock Effect 2 must emit ONLY SelfOriginKind::Gy (never Hand), got {:?}",
                aura_eff2.origin_beacons
            );
        }

        // 2. Infernity Barrier (#9059700):
        //    Counter Trap mentioning "have no cards in your hand" -> zero Hand origin beacons.
        {
            let ct = CardType::TRAP | CardType::COUNTER;
            let (doc, gist, steps) = compile_with_gist(
                "Infernity Barrier",
                "When your opponent activates a Spell/Trap Card, or monster effect, while you control a face-up Attack Position \"Infernity\" monster and have no cards in your hand: Negate the activation, and if you do, destroy that card.",
                ct,
            );
            for range in [(0, 1), (0, 0)] {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    !aura.origin_beacons.contains(&SelfOriginKind::Hand),
                    "Infernity Barrier (range={range:?}) must emit zero Hand origin beacons, got {:?}",
                    aura.origin_beacons
                );
            }
        }

        // 3. Traptrix Holeutea (#74577599):
        //    Trap Monster with Set-turn activation + self Special Summon on Effect 1, GY banish on Effect 2.
        //    Effect 1 must emit ZERO Hand origin beacons; Effect 2 emits GY only.
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Traptrix Holeutea",
                "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.) You can banish this card from your GY, then target 1 \"Traptrix\" monster in your GY; Special Summon it. You can only use 1 \"Traptrix Holeutea\" effect per turn, and only once that turn.",
                ct,
            );
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                !aura_eff1.origin_beacons.contains(&SelfOriginKind::Hand),
                "Traptrix Holeutea Effect 1 must emit zero Hand origin beacons, got {:?}",
                aura_eff1.origin_beacons
            );
            assert!(
                aura_eff1
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::TrapSetTurn),
                "Traptrix Holeutea must still retain TrapSetTurn rule modifier"
            );
            let last_idx = steps.len().saturating_sub(1);
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert_eq!(
                aura_eff2.origin_beacons,
                vec![SelfOriginKind::Gy],
                "Traptrix Holeutea Effect 2 must emit only GY origin beacon, got {:?}",
                aura_eff2.origin_beacons
            );
        }

        // 4. The Phantom Knights of Shade Brigandine (#98827725):
        //    Trap Monster activated from Set S/T Zone -> zero Hand origin beacons.
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "The Phantom Knights of Shade Brigandine",
                "Special Summon this card in Defense Position as a Normal Monster (Warrior/DARK/Level 4/ATK 0/DEF 300). (This card is NOT treated as a Trap.) If you have no Traps in your GY, you can activate this card the turn it was Set. You can only activate 1 \"The Phantom Knights of Shade Brigandine\" per turn.",
                ct,
            );
            for range in [(0, 1), (0, 0)] {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    !aura.origin_beacons.contains(&SelfOriginKind::Hand),
                    "The Phantom Knights of Shade Brigandine (range={range:?}) must emit zero Hand origin beacons, got {:?}",
                    aura.origin_beacons
                );
                assert!(
                    aura.rule_modifiers
                        .contains(&AuraRuleModifierKind::TrapSetTurn),
                    "Shade Brigandine must still retain TrapSetTurn rule modifier"
                );
            }
        }
    }

    #[test]
    fn ticket4_opponent_prohibited_protections_stay_on_player_monster_zone() {
        // Clauses like "your opponent cannot target this card/it/them with card effects" or
        // "their monsters cannot target monsters for attacks, except this one" have
        // `ClauseActor::Opponent` as the prohibited actor—NOT the protected controller.
        // All 4 cards must emit zero Opponent shields and combine shields on Player MonsterZone.
        let cases: [(&str, &str, CardType, &str); 4] = [
            (
                "Time Thief Hack",
                "During the turn they are Special Summoned, Xyz Monsters you control cannot be destroyed by your opponent's card effects, also your opponent cannot target them with card effects. You can target 1 face-up Xyz Monster you control; it gains 300 ATK for each material currently attached to it, until the end of this turn, and if it does, and also has a material that is owned by your opponent, it can attack directly this turn (even if this card leaves the field). You can only use this effect of \"Time Thief Hack\" once per turn.",
                CardType::SPELL | CardType::CONTINUOUS,
                "NO TARGET • DESTROY",
            ),
            (
                "Black Luster Soldier - Soldier of Chaos",
                "3 monsters with different names\nIf this card was Link Summoned using a Level 7 or higher monster(s) as material, your opponent cannot target it with card effects, also it cannot be destroyed by your opponent's card effects. When this card destroys an opponent's monster by battle: You can activate 1 of these effects;\n● This card gains 1500 ATK.\n● This card can make a second attack during the Battle Phase of your next turn.\n● Banish 1 card on the field.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "NO TARGET • DESTROY",
            ),
            (
                "Mekk-Knight Crusadia Avramax",
                "2+ monsters Special Summoned from the Extra Deck\nWhile this Link Summoned card is on the field, your opponent cannot target this card with card effects, also their monsters cannot target monsters for attacks, except this one. Once per battle, during damage calculation, if this card battles a Special Summoned monster (Quick Effect): You can make this card gain ATK equal to that opponent's monster's ATK during that damage calculation only. If this Link Summoned card you control is sent to your GY by your opponent: You can shuffle 1 card on the field into the Deck.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "NO TARGET • BATTLE",
            ),
            (
                "Number 41: Bagooska the Terribly Tired Tapir",
                "2 Level 4 monsters\nOnce per turn, during your Standby Phase, detach 1 material from this card. If you cannot, destroy it. This Attack Position card cannot be destroyed by your opponent's card effects. Your opponent cannot target this Attack Position card with card effects. While this card is in face-up Defense Position, change all face-up monsters on the field to Defense Position, also negate the activated effects of monsters that were in Defense Position when that effect was activated.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                "NO TARGET • DESTROY",
            ),
        ];

        for (name, desc, ct, expected_badge) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && s.badge_label == expected_badge
                }),
                "{name} must combine Player MonsterZone protection into {expected_badge:?}, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn ticket4_attack_target_immunity_either_controller_stays_on_player_side() {
        // Clauses phrased as "Monsters your opponent controls cannot target [X] monsters you
        // control for attacks" mention both the prohibited attacker and the protected defender,
        // so the compiler emits `explicit_from_controller == TargetController::Either`.
        // The protection shield must stay strictly on Player's side with zero Opponent shields.
        let cases: [(&str, &str, CardType); 4] = [
            (
                "Zodiac Sign",
                "All \"Zoodiac\" monsters you control gain 300 ATK and DEF. Monsters your opponent controls cannot target face-up Beast-Warrior-Type monsters you control for attacks, except the Beast-Warrior-Type monster you control with the highest ATK (either, if tied). Once per turn, if a \"Zoodiac\" monster(s) you control would be destroyed by card effect, you can destroy 1 monster in your hand or field instead of 1 \"Zoodiac\" monster.",
                CardType::SPELL | CardType::FIELD,
            ),
            (
                "Altergeist Fifinellag",
                "Monsters your opponent controls cannot target \"Altergeist\" monsters you control for attacks, except \"Altergeist Fifinellag\", also your opponent cannot target \"Altergeist\" monsters you control with card effects, except \"Altergeist Fifinellag\".",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
            ),
            (
                "Cyberse Magician",
                "You can Ritual Summon this card with \"Cynet Ritual\". Any damage you take is halved. (You cannot halve the same damage twice this way.) While you control a Link Monster, monsters your opponent controls cannot target monsters you control for attacks, except this one, also your opponent cannot target monsters you control with card effects, except this one. If this card battles a Link Monster, it gains 1000 ATK during that damage calculation only. If this card in your possession is destroyed by an opponent's card effect: You can add 1 Cyberse monster from your Deck to your hand.",
                CardType::MONSTER | CardType::EFFECT | CardType::RITUAL,
            ),
            (
                "Dyna, Hero Fur Hire",
                "If this card is Special Summoned: You can banish cards from your opponent's GY, up to the number of monsters \"Fur Hire\" you control with different names. You can only use this effect of \"Dyna, Hero Fur Hire\" once per turn. Monsters your opponent controls cannot target monsters \"Fur Hire\" you control for attacks, except this one.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ];

        for (name, desc, ct) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "{name} must emit a Player MonsterZone BattleIndestructible protection shield, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn ticket4_pure_damage_prevention_resolves_from_clause_actor() {
        // Pure damage-prevention clauses ("your opponent / you / neither player takes no damage")
        // must resolve the protected side from `sub.location_semantics.actor` rather than from
        // the battle monster's controller or an earlier target's controller in the same sentence.
        let cases: [(&str, &str, CardType, &[BoardSide]); 6] = [
            (
                "Marincess Bubble Ring",
                "When a monster declares an attack: Negate the attack, and if you do, Special Summon 1 \"Marincess Crystal Heart\" from your Extra Deck or GY. You can banish this card from your GY, then target 1 Link-2 or higher \"Marincess\" monster you control; it can attack a number of times each Battle Phase this turn, up to its Link Rating, also your opponent takes no battle damage from attacks involving it this turn. You can only activate 1 \"Marincess Bubble Ring\" per turn.",
                CardType::TRAP,
                &[BoardSide::Opponent],
            ),
            (
                "Xyz Universe",
                "Target 2 face-up Xyz Monsters on the field; send both monsters to the GY, then Special Summon 1 Xyz Monster from your Extra Deck, except a \"Number\" monster, whose Rank is equal to, or 1 less than, the combined original Ranks of those 2 Xyz Monsters, and if you do, attach this card to it as material, also, for the rest of this turn after this card resolves, your opponent takes no damage.",
                CardType::TRAP,
                &[BoardSide::Opponent],
            ),
            (
                "Xiangsheng Magician",
                "[ Pendulum Effect ]\nOnce per turn: You can target 1 face-up Xyz Monster you control, and 1 Level 5 or higher monster you control; that Xyz Monster's Rank becomes equal to the Level of that Level 5 or higher monster, until the end of this turn (even if this card leaves the field). While you control more cards than your opponent does, this card's Pendulum Scale becomes 4.\n----------------------------------------\n[ Monster Effect ]\nYour opponent takes no battle damage from attacks involving this card. Once per turn: You can target 1 other face-up monster you control; this card's ATK becomes equal to that monster's current ATK, until the end of this turn.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
                &[BoardSide::Opponent],
            ),
            (
                "Waboku",
                "You take no battle damage this turn. Your monsters cannot be destroyed by battle this turn.",
                CardType::TRAP,
                &[BoardSide::Player],
            ),
            (
                "Cyber Dragon Sieger",
                "2 Machine monsters, including \"Cyber Dragon\"\nThis card's name becomes \"Cyber Dragon\" while on the field or in the GY. During each Battle Phase, if this card has not declared an attack (Quick Effect): You can target 1 Machine monster you control with 2100 or more ATK; for the rest of this turn, that monster gains 2100 ATK/DEF, also neither player takes any battle damage from attacks involving this monster. You can only use this effect of \"Cyber Dragon Sieger\" once per turn.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                &[BoardSide::Player, BoardSide::Opponent],
            ),
            (
                "Amorphage Pride",
                "[ Pendulum Effect ]\nWhile you control an \"Amorphage\" monster, neither player takes any effect damage. Once per turn, during your Standby Phase, Tribute 1 monster or destroy this card.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Pendulum Summoned or flipped face-up, neither player can Special Summon monsters from the Extra Deck while this card is face-up on the field, except \"Amorphage\" monsters.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
                &[BoardSide::Player, BoardSide::Opponent],
            ),
        ];

        for (name, desc, ct, expected_sides) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let mut ranges = vec![(0usize, 0usize)];
            if steps
                .first()
                .is_some_and(|s| s.sub_detail != SubActionDetail::PreventDamage)
            {
                ranges.push((0, 1));
            }
            for range in ranges {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                let dmg_sides: Vec<BoardSide> = aura
                    .shields
                    .iter()
                    .filter(|s| {
                        (s.flags_mask & protection_bit(AuraProtectionKind::DamagePrevention)) != 0
                    })
                    .map(|s| s.side)
                    .collect();
                for &side in expected_sides {
                    assert!(
                        dmg_sides.contains(&side),
                        "{name} (range={range:?}) must emit DamagePrevention shield on {side:?}, got shields={:?}",
                        aura.shields
                    );
                }
                for &side in &dmg_sides {
                    assert!(
                        expected_sides.contains(&side),
                        "{name} (range={range:?}) must NOT emit DamagePrevention shield on {side:?}, expected {expected_sides:?}, got shields={:?}",
                        aura.shields
                    );
                }
            }
        }
    }

    #[test]
    fn ticket4_battle_and_damage_shields_anchor_strictly_to_monster_zone() {
        // Damage-prevention and battle-only protection sub-clauses must anchor strictly to
        // MonsterZone and never leak onto SpellTrapZone (or Field) via `AffectedItemClass::AnyCard`
        // from "this card" or sibling block zones.
        let cases: [(&str, &str, CardType, &[BoardSide]); 5] = [
            (
                "Xiangsheng Magician",
                "[ Pendulum Effect ]\nOnce per turn: You can target 1 face-up Xyz Monster you control, and 1 Level 5 or higher monster you control; that Xyz Monster's Rank becomes equal to the Level of that Level 5 or higher monster, until the end of this turn (even if this card leaves the field). While you control more cards than your opponent does, this card's Pendulum Scale becomes 4.\n----------------------------------------\n[ Monster Effect ]\nYour opponent takes no battle damage from attacks involving this card. Once per turn: You can target 1 other face-up monster you control; this card's ATK becomes equal to that monster's current ATK, until the end of this turn.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
                &[BoardSide::Opponent],
            ),
            (
                "Gabrion, the Timelord",
                "Cannot be Special Summoned from the Deck. If you control no monsters, you can Normal Summon this card without Tributing. Cannot be destroyed by battle or card effects. You take no battle damage from attacks involving this card. At the end of the Battle Phase, if this card battled: Shuffle as many cards your opponent controls as possible into the Deck(s), then they draw cards equal to the number shuffled into their Main Deck. Once per turn, during your Standby Phase: Shuffle this card into the Deck.",
                CardType::MONSTER | CardType::EFFECT,
                &[BoardSide::Player],
            ),
            (
                "Number F0: Utopic Future",
                "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                &[BoardSide::Player],
            ),
            (
                "Kikinagashi Fucho",
                "2 Level 1 monsters\nUnaffected by other cards' effects. Once per turn (Quick Effect): You can detach 2 materials from this card; for the rest of this turn, this card cannot be destroyed by battle, also you take no battle damage from attacks involving this card.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                &[BoardSide::Player],
            ),
            (
                "Consecrated Light",
                "Neither player can Normal or Special Summon DARK monsters or declare an attack with a DARK monster. This card cannot be destroyed by battle with a DARK monster, also you take no battle damage from that battle.",
                CardType::MONSTER | CardType::EFFECT,
                &[BoardSide::Player],
            ),
        ];

        for (name, desc, ct, expected_sides) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let mut ranges = vec![(0usize, 0usize)];
            if !steps.is_empty() {
                ranges.push((0, 1));
            }
            for range in ranges {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    aura.shields
                        .iter()
                        .all(|s| s.zone != DuelZone::SpellTrapZone && s.zone != DuelZone::Field),
                    "{name} (range={range:?}) must emit ZERO SpellTrapZone/Field protection shields, got {:?}",
                    aura.shields
                );
                for &side in expected_sides {
                    assert!(
                        aura.shields
                            .iter()
                            .any(|s| s.side == side && s.zone == DuelZone::MonsterZone),
                        "{name} (range={range:?}) must emit a MonsterZone shield on {side:?}, got {:?}",
                        aura.shields
                    );
                }
            }
        }
    }

    #[test]
    fn ticket4_unaffected_by_opponent_effects_stays_on_player_side() {
        // Clauses phrased "unaffected by your opponent's [activated] effects" mention the opponent
        // as the prohibited effect source, not the protected controller. Player-owned cards and
        // "[X] monsters you control" must shield Player's MonsterZone only, while genuine
        // field-wide / any-target unaffected cards preserve Both MonsterZones.
        let player_only_cases: [(&str, &str, CardType); 5] = [
            (
                "Expurrely Noir",
                "2 Level 7 monsters\nYou can also Xyz Summon this card by using a Rank 2 monster you control with 5 or more materials. (Transfer its materials to this card.) This card is unaffected by your opponent's activated effects while it has 5 or more materials. You can detach 2 materials from this card, then target 1 card your opponent controls or in their GY; place it on the bottom of the Deck. This is a Quick Effect if this card has a Level 1 \"Purrely\" monster as material.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
            ),
            (
                "Psychic End Punisher",
                "1 Tuner + 1+ non-Tuner monsters\nWhile your LP are less than or equal to your opponent's, this Synchro Summoned card is unaffected by your opponent's activated effects. Once per turn: You can pay 1000 LP, then target 1 monster you control and 1 card your opponent controls; banish them. At the start of the Battle Phase: You can make this card gain ATK equal to the difference in your LP and your opponent's.",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
            ),
            (
                "Cyberdark End Dragon",
                "\"Cyberdark Dragon\" + \"Cyber End Dragon\"\nMust be either Fusion Summoned, or Special Summoned by Tributing 1 Level 10 or lower \"Cyberdark\" Fusion Monster equipped with \"Cyber End Dragon\". Unaffected by your opponent's activated effects. Once per turn: You can equip 1 monster from either GY to this card. This card can attack a number of times each Battle Phase, up to the number of Equip Cards equipped to it.",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
            ),
            (
                "Sangen Summoning",
                "During your Main Phase 1, FIRE Dragon monsters you control are unaffected by your opponent's activated effects. During your Main Phase: You can add 1 \"Tenpai Dragon\" monster from your Deck to your hand, then discard 1 card. You can only use this effect of \"Sangen Summoning\" once per turn. If this card is destroyed during the Battle Phase: You can target 1 Dragon Synchro Monster you control; double its ATK.",
                CardType::SPELL | CardType::FIELD,
            ),
            (
                "Miscellaneousaurus",
                "During the Main Phase (Quick Effect): You can send this card from your hand to the GY; during this Main Phase, Dinosaur monsters you control are unaffected by your opponent's activated effects. You can banish any number of Dinosaur monsters from your GY, including this card; Special Summon 1 Dinosaur monster from your Deck with a Level equal to the total number of monsters banished to activate this effect, but destroy it during the End Phase. You can only use this effect of \"Miscellaneousaurus\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ];

        for (name, desc, ct) in player_only_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent UNAFFECTED shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0
                }),
                "{name} must emit a Player MonsterZone UNAFFECTED shield, got {:?}",
                aura.shields
            );
        }

        let both_side_cases: [(&str, &str, CardType); 3] = [
            (
                "Aqua Story - Urashima",
                "If you have an \"Aquaactress\" monster in your GY: Target 1 monster on the field; until the end of this turn, its effects are negated, its ATK/DEF become 100, also it is unaffected by your opponent's card effects.",
                CardType::TRAP,
            ),
            (
                "Forbidden Lance",
                "Target 1 face-up monster on the field; until the end of this turn, that target loses 800 ATK, but is unaffected by the effects of other Spells/Traps.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Magnet Force",
                "This turn, all monsters on the field whose original Types are Machine or Rock, are unaffected by your opponent's monster effects (except their own).",
                CardType::TRAP,
            ),
        ];

        for (name, desc, ct) in both_side_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone == DuelZone::MonsterZone
                            && (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0
                    }),
                    "{name} must preserve Both-side MonsterZone UNAFFECTED shields (missing {side:?}), got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn ticket4_protection_zones_do_not_leak_spell_trap_on_monsters_and_equips() {
        // 1. Forbidden Lance: Quick-Play targeting 1 monster on the field whose ChangeStat step
        //    carries `item_class: SpellTrap` must shield BOTH MonsterZones ONLY (zero SpellTrapZone).
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Forbidden Lance",
                "Target 1 face-up monster on the field; until the end of this turn, that target loses 800 ATK, but is unaffected by the effects of other Spells/Traps.",
                ct,
            );
            for range in [(0usize, 0usize), (0, 1)] {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    aura.shields
                        .iter()
                        .all(|s| s.zone == DuelZone::MonsterZone),
                    "Forbidden Lance (range={range:?}) must emit ONLY MonsterZone shields (zero SpellTrapZone), got {:?}",
                    aura.shields
                );
                for side in [BoardSide::Player, BoardSide::Opponent] {
                    assert!(
                        aura.shields.iter().any(|s| {
                            s.side == side
                                && s.zone == DuelZone::MonsterZone
                                && (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected))
                                    != 0
                        }),
                        "Forbidden Lance (range={range:?}) must emit UNAFFECTED on {side:?} MonsterZone, got {:?}",
                        aura.shields
                    );
                }
            }
        }

        // 2. Non-Pendulum Monster & Equip Spell protection cards must never leak SpellTrapZone
        //    from `AffectedItemClass::AnyCard`, auxiliary `ChangeStat` steps, or `Equip` clauses.
        let monster_or_equip_cases: [(&str, CardType, &str, AuraProtectionKind); 8] = [
            (
                "Eldlich the Golden Lord",
                CardType::MONSTER | CardType::EFFECT,
                "You can send this card and 1 Spell/Trap from your hand to the GY, then target 1 card on the field; send it to the GY. If this card is in your GY: You can send 1 Spell/Trap you control to the GY; add this card to your hand, then you can Special Summon 1 Zombie monster from your hand, and if you do, until the end of your opponent's turn, it gains 1000 ATK/DEF and cannot be destroyed by card effects. You can only use each effect of \"Eldlich the Golden Lord\" once per turn.",
                AuraProtectionKind::DestructionImmune,
            ),
            (
                "Bloom Diva the Melodious Choir",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
                "1 \"Melodious Maestra\" monster + 1 \"Melodious\" monster\nCannot be destroyed by battle or card effects, also you take no battle damage from attacks involving this card. If this card battles a Special Summoned monster, after damage calculation: You can inflict damage to your opponent equal to the difference between the original ATK of that opponent's monster and this card, and if you do, destroy that opponent's monster.",
                AuraProtectionKind::DestructionImmune,
            ),
            (
                "Evilswarm Thanatos",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                "2 Level 4 DARK monsters\nOnce per turn (Quick Effect): You can detach 1 material from this card; this face-up card is unaffected by other monster effects this turn.",
                AuraProtectionKind::Unaffected,
            ),
            (
                "A-Assault Core",
                CardType::MONSTER | CardType::EFFECT | CardType::UNION,
                "Once per turn, you can either: Target 1 LIGHT Machine monster you control; equip this card to that target, OR: Unequip this card and Special Summon it. A monster equipped with this card is unaffected by your opponent's monster effects (except its own), also if the equipped monster would be destroyed by battle or card effect, destroy this card instead. If this card is sent from the field to the GY: You can add 1 other Union monster from your GY to your hand.",
                AuraProtectionKind::Unaffected,
            ),
            (
                "B-Buster Drake",
                CardType::MONSTER | CardType::EFFECT | CardType::UNION,
                "Once per turn, you can either: Target 1 LIGHT Machine monster you control; equip this card to that target, OR: Unequip this card and Special Summon it. A monster equipped with this card is unaffected by your opponent's Spell effects, also if the equipped monster would be destroyed by battle or card effect, destroy this card instead. If this card is sent from the field to the GY: You can add 1 Union monster from your Deck to your hand.",
                AuraProtectionKind::Unaffected,
            ),
            (
                "C-Crush Wyvern",
                CardType::MONSTER | CardType::EFFECT | CardType::UNION,
                "Once per turn, you can either: Target 1 LIGHT Machine monster you control; equip this card to that target, OR: Unequip this card and Special Summon it. A monster equipped with this card is unaffected by your opponent's Trap effects, also if the equipped monster would be destroyed by battle or card effect, destroy this card instead. If this card is sent from the field to the GY: You can Special Summon 1 Union monster from your hand.",
                AuraProtectionKind::Unaffected,
            ),
            (
                "F.A. Motorhome Transport",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner monsters\nGains ATK equal to its Level x 300. Each time a \"F.A.\" Spell/Trap Card or effect is activated: You can increase this card's Level by 1. This card gains the following effect(s), based on its current Level.\n● Level 11 or higher: Cannot be destroyed by battle or card effects.\n● Level 13 or higher: Once per turn: You can target 1 \"F.A.\" monster in your GY; Special Summon it.",
                AuraProtectionKind::DestructionImmune,
            ),
            (
                "Mordschlag",
                CardType::SPELL | CardType::EQUIP,
                "Equip only to a Normal Summoned/Set monster you control. It is unaffected by your opponent's activated effects of Special Summoned monsters. During damage calculation, if the equipped monster battles an opponent's Special Summoned monster: That opponent's monster loses ATK/DEF equal to the equipped monster's original ATK, during that damage calculation only.",
                AuraProtectionKind::Unaffected,
            ),
        ];

        for (name, ct, desc, expected_kind) in monster_or_equip_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            for range in [(0usize, 0usize), (0, 1)] {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    aura.shields.iter().all(|s| s.zone != DuelZone::SpellTrapZone),
                    "{name} (range={range:?}) must emit ZERO SpellTrapZone protection shields, got {:?}",
                    aura.shields
                );
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone == DuelZone::MonsterZone
                            && (s.flags_mask & protection_bit(expected_kind)) != 0
                    }),
                    "{name} (range={range:?}) must emit Player MonsterZone {expected_kind:?} shield, got {:?}",
                    aura.shields
                );
            }
        }

        // 3. Positive control: a protection clause that explicitly targets a Spell/Trap
        //    (structured `cost.targets == true` + `target_item_class == SpellTrap`) must still
        //    resolve to SpellTrapZone even on a non-Pendulum Monster card.
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Spell/Trap Target Guard",
                "Once per turn: You can target 1 Spell/Trap you control; it cannot be destroyed by card effects this turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::SpellTrapZone
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0
                }),
                "Explicit Spell/Trap-targeting protection must preserve Player SpellTrapZone, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn ticket4_protection_sides_prohibited_opponent_actor_and_both_actor_invariants() {
        // 1. Prohibited opponent attacker / effect source clauses across all card-protection flags
        //    must stay strictly on Player's side with zero Opponent shields.
        let player_only_cases: [(&str, CardType, &str, u8); 9] = [
            (
                "El Shaddoll Wendigo",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
                "1 \"Shaddoll\" monster + 1 WIND monster\nMust first be Fusion Summoned. (Quick Effect): You can target 1 monster you control; this turn, it cannot be destroyed by battle with an opponent's Special Summoned monster. You can only use this effect of \"El Shaddoll Wendigo\" once per turn. If this card is sent to the GY: You can target 1 \"Shaddoll\" Spell/Trap in your GY; add it to your hand.",
                protection_bit(AuraProtectionKind::BattleIndestructible),
            ),
            (
                "F.A. Sonic Meister",
                CardType::MONSTER | CardType::EFFECT,
                "Gains ATK equal to its Level x 300. Cannot be destroyed by battle with an opponent's monster whose original Level/Rank is lower than this card's Level. Each time a \"F.A.\" Spell/Trap Card or effect is activated: You can increase this card's Level by 1. If this card is Level 7 or higher, it can make up to 2 attacks on monsters during each Battle Phase.",
                protection_bit(AuraProtectionKind::BattleIndestructible),
            ),
            (
                "Elemental HERO Spirit of Neos",
                CardType::MONSTER | CardType::EFFECT,
                "When an opponent's monster declares an attack: You can Special Summon this card from your hand in Defense Position, and if you do, it cannot be destroyed by battle. If this card is Special Summoned: You can add from your Deck to your hand 1 \"Polymerization\" or 1 Spell/Trap that mentions an \"Elemental HERO\" monster's card name. During your Main Phase: You can shuffle this card into the Deck, and if you do, Special Summon 1 \"Elemental HERO\" Normal Monster from your Deck. You can only use each effect of \"Elemental HERO Spirit of Neos\" once per turn.",
                protection_bit(AuraProtectionKind::BattleIndestructible),
            ),
            (
                "Lockout Gardna",
                CardType::MONSTER | CardType::EFFECT,
                "When an opponent's monster declares a direct attack: You can Special Summon this card from your hand in Attack Position, and if you do, it cannot be destroyed by battle this turn. Once per Chain, when an effect of a monster your opponent controls is activated that targets 1 Cyberse monster you control (and no other cards) (Quick Effect): You can negate the effects of both that Cyberse monster you control and that opponent's monster until the end of this turn.",
                protection_bit(AuraProtectionKind::BattleIndestructible),
            ),
            (
                "Darkuriboh",
                CardType::MONSTER | CardType::EFFECT,
                "When a Fiend monster(s) and/or Fusion Monster(s) you control are targeted for an attack, or a card or effect is activated that targets them (Quick Effect): You can discard this card, then target 1 of those monsters; until the end of this turn, it cannot be destroyed by battle or card effects, also its effects activated in the Monster Zone cannot be negated. If this card is sent from the hand to the GY by card effect: You can add 1 \"Polymerization\" from your Deck or GY to your hand. You can only use each effect of \"Darkuriboh\" once per turn.",
                protection_bit(AuraProtectionKind::DestructionImmune)
                    | protection_bit(AuraProtectionKind::BattleIndestructible),
            ),
            (
                "Noctovision Dragon",
                CardType::MONSTER | CardType::EFFECT,
                "When your opponent activates a card or effect that targets a face-down card(s) you control (Quick Effect): You can banish this card from your GY; negate that effect, also your opponent cannot target that face-down card(s) with card effects for the rest of this turn. You can only use each of the following effects of \"Noctovision Dragon\" once per turn.\n● If a DARK Dragon monster(s) is Special Summoned to your field (except during the Damage Step): You can Special Summon this card from your hand.\n● If this card is sent to the GY as Link Material: You can draw 1 card.",
                protection_bit(AuraProtectionKind::TargetImmune),
            ),
            (
                "Spiral Reborn",
                CardType::TRAP,
                "Target 1 Level 7 or lower Dragon monster in your GY; Special Summon it. If you Special Summoned a \"Gaia the Dragon Champion\" by this effect, your opponent cannot target it with card effects, and it cannot be destroyed by their card effects. You can only activate 1 \"Spiral Reborn\" per turn.",
                protection_bit(AuraProtectionKind::TargetImmune),
            ),
            (
                "The Crimson King",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner DARK monsters\nIf this card is Synchro Summoned: You can add 1 card that mentions \"Red Dragon Archfiend\" from your Deck to your hand. When your opponent activates a monster effect (Quick Effect): You can banish this card you control; Special Summon 1 \"Red Dragon Archfiend\" from your Extra Deck (this is treated as a Synchro Summon), and if you do, its ATK becomes doubled, also it cannot be destroyed by your opponent's card effects. You can only use each effect of \"The Crimson King\" once per turn.",
                protection_bit(AuraProtectionKind::DestructionImmune),
            ),
            (
                "Noble Knight Drystan",
                CardType::MONSTER | CardType::EFFECT,
                "While you control another \"Noble Knight\" monster, your opponent cannot target monsters you control with less than 1800 ATK, except this card, with card effects, and their monsters cannot target them with attacks. If a \"Noble Arms\" Equip Spell becomes equipped to this card: Target 1 face-up card on the field; destroy that target. You can only use this effect of \"Noble Knight Drystan\" once per turn.",
                protection_bit(AuraProtectionKind::TargetImmune),
            ),
        ];

        for (name, ct, desc, expected_mask) in player_only_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().all(|s| s.zone == DuelZone::MonsterZone),
                "{name} must shield MonsterZone only, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && (s.flags_mask & expected_mask) == expected_mask
                }),
                "{name} must emit Player MonsterZone shield with mask {expected_mask:#x}, got {:?}",
                aura.shields
            );
        }

        // 2. Magical Mid-Breaker Field (`actor = Both`, `explicit_from_controller = OpponentControl`):
        //    "neither player can target monsters their opponent controls" must shield BOTH MonsterZones.
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.zone == DuelZone::MonsterZone),
                "Magical Mid-Breaker Field must shield MonsterZones only, got {:?}",
                aura.shields
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone == DuelZone::MonsterZone
                            && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune))
                                != 0
                    }),
                    "Magical Mid-Breaker Field must emit TargetImmune on {side:?} MonsterZone, got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn ticket4_combined_card_protection_and_damage_prevention_resolve_sides_independently() {
        // Number F0: Utopic Future (`65305468`):
        // "Cannot be destroyed by battle, and neither player takes any battle damage from attacks
        // involving this card."
        // Single sub-clause sets BOTH `is_battle_indestructible` (Player's monster) AND
        // `is_damage_prevention` (`actor = ClauseActor::Both` -> both players).
        let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let (doc, gist, steps) = compile_with_gist(
            "Number F0: Utopic Future",
            "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
            ct,
        );
        assert!(
            steps.len() >= 3,
            "Expected at least 3 visual steps for Number F0: Utopic Future, got {}",
            steps.len()
        );

        let btl_bit = protection_bit(AuraProtectionKind::BattleIndestructible);
        let dmg_bit = protection_bit(AuraProtectionKind::DamagePrevention);

        // Verify at full-overview range (0, 0), Step 2 (index 1), and Step 3 (index 2).
        for range in [(0usize, 0usize), (1, 1), (2, 1)] {
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields
                    .iter()
                    .all(|s| s.zone == DuelZone::MonsterZone),
                "Number F0: Utopic Future (range={range:?}) must anchor all shields to MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone == DuelZone::MonsterZone
                        && (s.flags_mask & btl_bit) != 0
                        && (s.flags_mask & dmg_bit) != 0
                }),
                "Number F0: Utopic Future (range={range:?}) must emit BattleIndestructible + DamagePrevention on Player MonsterZone, got {:?}",
                aura.shields
            );
            let opp_mz = aura
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .unwrap_or_else(|| {
                    panic!(
                        "Number F0: Utopic Future (range={range:?}) must emit DamagePrevention on Opponent MonsterZone, got {:?}",
                        aura.shields
                    )
                });
            assert_ne!(
                opp_mz.flags_mask & dmg_bit,
                0,
                "Opponent MonsterZone shield (range={range:?}) must carry DamagePrevention, got {opp_mz:?}"
            );
            assert_eq!(
                opp_mz.flags_mask & btl_bit,
                0,
                "Opponent MonsterZone shield (range={range:?}) must NOT inherit BattleIndestructible, got {opp_mz:?}"
            );
        }
    }

    #[test]
    fn ticket4_zone_lock_gating_excludes_activation_clauses_and_preserves_true_zone_locks() {
        // 1. Non-zone-locking cards with an opening "Activate this card ..." sentence must NEVER
        //    emit `AuraFloodgateKind::ZoneLock`.
        let non_zone_lock_cases: [(&str, CardType, &str); 2] = [
            (
                "Magical Mid-Breaker Field",
                CardType::SPELL | CardType::FIELD,
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
            ),
            (
                "Talisman of Trap Sealing",
                CardType::TRAP | CardType::CONTINUOUS,
                "Activate this card only if you control \"Sealmaster Meisei\". Trap Cards, and their effects on the field, cannot be activated. Negate all Trap effects on the field. If you do not control \"Sealmaster Meisei\", destroy this card.",
            ),
        ];

        for (name, ct, desc) in non_zone_lock_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.locks
                    .iter()
                    .all(|l| l.kind != AuraFloodgateKind::ZoneLock),
                "{name} must emit ZERO AuraFloodgateKind::ZoneLock locks, got {:?}",
                aura.locks
            );
        }

        // 2. Genuine Physical Zone Lock cards must remain intact.
        // Ojama King (90140980): Opponent MonsterZone ×3
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::FUSION;
            let (doc, gist, steps) = compile_with_gist(
                "Ojama King",
                "\"Ojama Green\" + \"Ojama Yellow\" + \"Ojama Black\"\nChoose up to 3 of your opponent's unused Monster Zones. Those zones cannot be used.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                        && l.locked_slot_count == 3
                }),
                "Ojama King must emit Opponent MonsterZone ZoneLock (×3), got {:?}",
                aura.locks
            );
        }

        // Ojama Knight (40391316): Opponent MonsterZone ×2 (Fusion) / ZoneLock preserved
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::FUSION;
            let (doc, gist, steps) = compile_with_gist(
                "Ojama Knight",
                "2 \"Ojama\" monsters\nChoose up to 2 of your opponent's unused Monster Zones. Those zones cannot be used.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Ojama Knight must emit Opponent MonsterZone ZoneLock, got {:?}",
                aura.locks
            );
        }

        // Ground Collapse (90502999): Both MonsterZones ×2
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Ground Collapse",
                "Select 2 Main Monster Zones on the field. Neither player can use the selected zones. You cannot select a zone that is occupied by a Monster Card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::ZoneLock
                            && l.side == side
                            && l.zone == DuelZone::MonsterZone
                            && l.locked_slot_count == 2
                    }),
                    "Ground Collapse must emit {side:?} MonsterZone ZoneLock (×2), got {:?}",
                    aura.locks
                );
            }
        }

        // Kashtira Shangri-Ira (73542331): ZoneLock (×1)
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Kashtira Shangri-Ira",
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock && l.locked_slot_count == 1),
                "Kashtira Shangri-Ira must emit ZoneLock (×1), got {:?}",
                aura.locks
            );
        }
    }

    #[test]
    fn ticket4_anaphoric_both_actor_sibling_protections_stay_on_player_side() {
        // Clauses of the form "[X] you control cannot be destroyed by card effects, also neither
        // player can target them with card effects" carry an anaphoric `ClauseActor::Both` sibling
        // sub-clause referring back to the Player-owned subject of SUB.0. They must emit ZERO
        // Opponent shields while preserving Player's combined Target + Destruction shield.
        let dest_and_target_mask = protection_bit(AuraProtectionKind::DestructionImmune)
            | protection_bit(AuraProtectionKind::TargetImmune);

        let player_only_cases: [(&str, CardType, &str, Option<DuelZone>); 3] = [
            (
                "March of the Monarchs",
                CardType::SPELL | CardType::CONTINUOUS,
                "Tribute Summoned monsters you control cannot be destroyed by card effects, also neither player can target them with card effects. You cannot Special Summon monsters from the Extra Deck.",
                Some(DuelZone::MonsterZone),
            ),
            (
                "Altergeist Emulatelf",
                CardType::TRAP | CardType::CONTINUOUS,
                "Special Summon this card as an Effect Monster (Spellcaster/LIGHT/Level 4/ATK 1400/DEF 1800). (This card is also still a Trap.) If Summoned this way, while it is in the Monster Zone, other \"Altergeist\" Traps you control cannot be destroyed by card effects, also neither player can target them with card effects.",
                None,
            ),
            (
                "Madolche Fresh Sistart",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2 \"Madolche\" monsters\nWhile this card points to a \"Madolche\" monster, \"Madolche\" Spells/Traps you control cannot be destroyed by card effects, also neither player can target them with card effects. If this card on the field would be destroyed by battle or card effect, you can shuffle 1 \"Madolche\" monster from your GY into the Deck instead.",
                None,
            ),
        ];

        for (name, ct, desc, expected_zone) in player_only_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && expected_zone.is_none_or(|ez| s.zone == ez)
                        && (s.flags_mask & dest_and_target_mask) == dest_and_target_mask
                }),
                "{name} must shield Player ({expected_zone:?}) with DestructionImmune + TargetImmune, got {:?}",
                aura.shields
            );
        }

        // Positive symmetric control: Magical Mid-Breaker Field must still shield BOTH MonsterZones.
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone == DuelZone::MonsterZone
                            && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune))
                                != 0
                    }),
                    "Magical Mid-Breaker Field must preserve {side:?} MonsterZone TargetImmune shield, got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn ticket4_explicit_any_card_targeting_monsters_preserve_spell_trap_zone_protection() {
        // Non-Pendulum monsters whose targeting cost explicitly targets any card you control
        // (`cost.targets == true` and `cost.target_item_class == AffectedItemClass::AnyCard`)
        // must shield BOTH Player MonsterZone AND Player SpellTrapZone.
        let cases: [(&str, CardType, &str); 2] = [
            (
                "Stardust Spark Dragon",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner monsters\nOnce per turn (Quick Effect): You can target 1 face-up card you control; once during this turn, it cannot be destroyed by battle or card effects.",
            ),
            (
                "Number 66: Master Key Beetle",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                "2 Level 4 DARK monsters\nOnce per turn: You can detach 1 material from this card, then target 1 other card you control; this card gains the following effects.\n● The targeted card cannot be destroyed by card effects.\n● If this card would be destroyed by battle or card effect, you can send the targeted card to the GY instead.",
            ),
        ];

        for (name, ct, desc) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            for expected_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone == expected_zone
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionImmune))
                                != 0
                    }),
                    "{name} must emit DestructionImmune shield on Player {expected_zone:?}, got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn ticket4_asymmetric_shield_badges_render_distinct_labels_without_collision() {
        // 1. Number F0: Utopic Future (Step 2, range=(1, 1)):
        //    Player MonsterZone carries `DESTROY REPLACE` while Opponent MonsterZone carries
        //    `DMG SHIELD` -> BOTH must emit `show_badge == true` with zero badge/HUD/rim overlaps.
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Number F0: Utopic Future",
                "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (1, 1));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Number F0 Step 2 must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Number F0 Step 2 must lay out Opponent MonsterZone shield");

            assert_eq!(player_sh.badge_text, "DESTROY REPLACE");
            assert_eq!(opp_sh.badge_text, "DMG SHIELD");
            assert!(
                player_sh.show_badge,
                "Player DESTROY REPLACE shield must show its badge"
            );
            assert!(
                opp_sh.show_badge,
                "Opponent DMG SHIELD shield must show its distinct badge"
            );

            let p_rect =
                BadgeRect::from_center(player_sh.badge_x, player_sh.badge_y, player_sh.badge_w, 18);
            let o_rect = BadgeRect::from_center(opp_sh.badge_x, opp_sh.badge_y, opp_sh.badge_w, 18);
            assert!(
                !p_rect.intersects(&o_rect, 0),
                "DESTROY REPLACE ({p_rect:?}) and DMG SHIELD ({o_rect:?}) badges must not overlap"
            );
            for (label, r) in [("DESTROY REPLACE", p_rect), ("DMG SHIELD", o_rect)] {
                assert!(
                    r.x >= 10
                        && r.x + r.w <= PLAYMAT_WIDTH - 10
                        && r.y >= 10
                        && r.y + r.h <= PLAYMAT_HEIGHT - 10,
                    "{label} badge ({r:?}) clipped outside playmat"
                );
                for ob in &obstacles {
                    assert!(
                        !r.intersects(ob, 0),
                        "{label} badge ({r:?}) overlapped obstacle ({ob:?})"
                    );
                }
            }
        }

        // 2. Dragon Shield (63300440): Player `NO BATTLE • EFFECT` vs Opponent `DMG SHIELD`
        //    must also show both distinct badges.
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Dragon Shield",
                "Equip only to a Dragon-Type monster. It cannot be destroyed by battle or by card effects. Neither player takes any battle damage from attacks involving it.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Dragon Shield must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Dragon Shield must lay out Opponent MonsterZone shield");
            assert_ne!(player_sh.badge_text, opp_sh.badge_text);
            assert!(player_sh.show_badge);
            assert!(opp_sh.show_badge);
        }

        // 3. Symmetric identical shield control (Magical Mid-Breaker Field):
        //    identical `(MonsterZone, badge_label)` on both sides remains deduplicated to 1 pill.
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let player_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Player && s.zone == DuelZone::MonsterZone)
                .expect("Magical Mid-Breaker Field must lay out Player MonsterZone shield");
            let opp_sh = geom
                .shields
                .iter()
                .find(|s| s.side == BoardSide::Opponent && s.zone == DuelZone::MonsterZone)
                .expect("Magical Mid-Breaker Field must lay out Opponent MonsterZone shield");
            assert_eq!(player_sh.badge_text, opp_sh.badge_text);
            assert!(player_sh.show_badge);
            assert!(
                !opp_sh.show_badge,
                "Symmetric identical shield on Opponent side must remain deduplicated"
            );
        }
    }

    #[test]
    fn ticket4_shield_crest_obstacles_prevent_shield_and_step_badge_occlusion() {
        // Every Aegis shield crest polygon (22x24 centered at `shield_crest_center`, reserved as
        // 26x26 in `pre_reserve_aura_vfx_obstacles`) must have ZERO intersection with:
        //   1. Floating step badges placed after `pre_reserve_aura_vfx_obstacles`,
        //   2. Every visible zone-attached protection shield pill on Player & Opponent sides, and
        //   3. Any coexisting lock/rule aura pills.
        struct ShieldCrestCase {
            name: &'static str,
            desc: &'static str,
            ct: CardType,
            range: (usize, usize),
            step_badge_label: Option<&'static str>,
        }
        let cases = [
            ShieldCrestCase {
                name: "Mound of the Bound Creator",
                desc: "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage. When this card on the field is destroyed by card effect and sent to the GY: You can add 1 DIVINE monster from your Deck to your hand.",
                ct: CardType::SPELL | CardType::FIELD,
                range: (0, 1),
                step_badge_label: Some("Effect: Burn 1000"),
            },
            ShieldCrestCase {
                name: "March of the Monarchs",
                desc: "Tribute Summoned monsters you control cannot be targeted by, or destroyed by, card effects. You cannot Special Summon monsters from the Extra Deck.",
                ct: CardType::SPELL | CardType::CONTINUOUS,
                range: (0, 0),
                step_badge_label: None,
            },
            ShieldCrestCase {
                name: "Number F0: Utopic Future",
                desc: "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                range: (1, 1),
                step_badge_label: Some("Effect: Take Control"),
            },
            ShieldCrestCase {
                name: "Magical Mid-Breaker Field",
                desc: "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct: CardType::SPELL | CardType::FIELD,
                range: (0, 0),
                step_badge_label: None,
            },
            ShieldCrestCase {
                name: "Dragon Shield",
                desc: "Equip only to a Dragon-Type monster. It cannot be destroyed by battle or by card effects. Neither player takes any battle damage from attacks involving it.",
                ct: CardType::SPELL | CardType::EQUIP,
                range: (0, 0),
                step_badge_label: None,
            },
        ];

        for ShieldCrestCase {
            name,
            desc,
            ct,
            range,
            step_badge_label,
        } in cases
        {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                !aura.shields.is_empty(),
                "{name} must emit at least one protection shield"
            );

            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

            // Simulate floating step badges anchored directly at each shield crest center
            // (matching the order in `build_board_overlays_with_context_and_flags`).
            let mut step_badge_rects: Vec<(String, BadgeRect)> = Vec::new();
            if let Some(step_label) = step_badge_label {
                let step_bw = compute_floating_badge_width(step_label);
                for sh in &aura.shields {
                    let (cx, cy) = shield_crest_center(sh.side, sh.zone);
                    let (bx, by) =
                        resolve_collision_free_badge_pos(cx, cy, step_bw, 18, &obstacles, &placed);
                    let r = BadgeRect::from_center(bx, by, step_bw, 18);
                    placed.push(r);
                    step_badge_rects.push((format!("{step_label} ({:?})", sh.side), r));
                }
            }

            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let crest_rects: Vec<(BoardSide, DuelZone, BadgeRect, BadgeRect)> = geom
                .shields
                .iter()
                .map(|sh| {
                    let (mid_x, crest_y) = shield_crest_center(sh.side, sh.zone);
                    (
                        sh.side,
                        sh.zone,
                        BadgeRect::from_center(mid_x, crest_y, 22, 24),
                        BadgeRect::from_center(mid_x, crest_y, 26, 26),
                    )
                })
                .collect();

            // 1. Every visible shield badge must clear every shield crest rect and stay inside its zone.
            for sh in geom.shields.iter().filter(|s| s.show_badge) {
                let badge_rect = BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18);
                let spec = board_zone_spec(sh.side, sh.zone);
                if spec.slot_count == 5 {
                    assert!(
                        badge_rect.x >= spec.x
                            && badge_rect.x + badge_rect.w <= spec.x + spec.w
                            && badge_rect.y >= spec.slot_body_y
                            && badge_rect.y + badge_rect.h <= spec.slot_body_y + spec.slot_body_h,
                        "{name} {:?} shield badge {:?} ({badge_rect:?}) escaped its 5-slot zone body ({:?})",
                        sh.side,
                        sh.badge_text,
                        (spec.x, spec.slot_body_y, spec.w, spec.slot_body_h)
                    );
                }
                for &(c_side, c_zone, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !badge_rect.intersects(&poly_rect, 0)
                            && !badge_rect.intersects(&reserved_rect, 0),
                        "{name} {:?} shield badge {:?} ({badge_rect:?}) overlapped {:?} {:?} Aegis crest ({poly_rect:?} / {reserved_rect:?})",
                        sh.side,
                        sh.badge_text,
                        c_side,
                        c_zone
                    );
                }
                for ob in &obstacles {
                    assert!(
                        !badge_rect.intersects(ob, 0),
                        "{name} {:?} shield badge {:?} ({badge_rect:?}) overlapped obstacle ({ob:?})",
                        sh.side,
                        sh.badge_text
                    );
                }
            }

            // 2. Every floating step badge placed after pre-reservation must clear every shield crest rect.
            for (step_label, step_rect) in &step_badge_rects {
                for &(c_side, c_zone, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !step_rect.intersects(&poly_rect, 0)
                            && !step_rect.intersects(&reserved_rect, 0),
                        "{name} step badge {step_label:?} ({step_rect:?}) overlapped {:?} {:?} Aegis crest ({poly_rect:?} / {reserved_rect:?})",
                        c_side,
                        c_zone
                    );
                }
            }

            // 3. Coexisting lock badges must also clear every shield crest rect.
            for lk in geom.locks.iter().filter(|l| l.show_badge) {
                let lock_rect = BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18);
                for &(c_side, c_zone, poly_rect, reserved_rect) in &crest_rects {
                    assert!(
                        !lock_rect.intersects(&poly_rect, 0)
                            && !lock_rect.intersects(&reserved_rect, 0),
                        "{name} {:?} lock badge {:?} ({lock_rect:?}) overlapped {:?} {:?} Aegis crest ({poly_rect:?} / {reserved_rect:?})",
                        lk.side,
                        lk.badge_text,
                        c_side,
                        c_zone
                    );
                }
            }
        }
    }

    #[test]
    fn ticket4_lock_padlock_obstacles_prevent_step_and_aura_badge_occlusion() {
        // Every non-ZoneLock corner padlock medallion (`lock_padlock_center`, reserved as 22x22)
        // and every ZoneLock central slot padlock medallion (`(sx, spec.slot_cy)`, reserved as
        // 22x22) must be pre-reserved in `pre_reserve_aura_vfx_obstacles` so neither floating
        // step badges nor aura pills can overlap or clip the padlock emblems.
        struct LockCase {
            name: &'static str,
            desc: &'static str,
            ct: CardType,
            step_badge_label: &'static str,
        }

        let cases = [
            LockCase {
                name: "Artifact Lancea",
                desc: "You can Set this card from your hand to your Spell & Trap Zone as a Spell. During your opponent's turn, if this Set card in the Spell & Trap Zone is destroyed and sent to your GY: Special Summon it. During your opponent's turn (Quick Effect): You can Tribute this card from your hand or face-up field; neither player can banish cards for the rest of this turn.",
                ct: CardType::MONSTER | CardType::EFFECT,
                step_badge_label: "Effect: Special Summon",
            },
            LockCase {
                name: "S:P Little Knight",
                desc: "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                step_badge_label: "Cost: Target",
            },
            LockCase {
                name: "Mystic Mine",
                desc: "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
                ct: CardType::SPELL | CardType::FIELD,
                step_badge_label: "Effect: Destroy (OR)",
            },
            LockCase {
                name: "Vanity's Emptiness",
                desc: "Neither player can Special Summon monsters. If a card is sent from the Deck or the field to your Graveyard: Destroy this card.",
                ct: CardType::TRAP | CardType::CONTINUOUS,
                step_badge_label: "Effect: Destroy (OR)",
            },
            LockCase {
                name: "Kashtira Shangri-Ira",
                desc: "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct: CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                step_badge_label: "Effect: Special Summon",
            },
        ];

        for LockCase {
            name,
            desc,
            ct,
            step_badge_label,
        } in cases
        {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            assert!(!steps.is_empty(), "{name} must compile visual steps");
            let mut saw_lock = false;
            let step_bw = compute_floating_badge_width(step_badge_label);

            for step_idx in 0..steps.len() {
                let aura = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                if aura.locks.is_empty() {
                    continue;
                }
                saw_lock = true;

                let obstacles = test_playmat_obstacles(false);
                let mut placed = Vec::new();
                pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

                // Collect every padlock obstacle rect (corner padlocks + ZoneLock central padlocks).
                let mut padlock_rects: Vec<(String, BadgeRect)> = Vec::new();
                for (lk_idx, lk) in aura.locks.iter().enumerate() {
                    if lk.kind == AuraFloodgateKind::ZoneLock {
                        let spec = board_zone_spec(lk.side, lk.zone);
                        for sx in locked_slot_xs(lk.side, lk.locked_slot_count.max(1)) {
                            let r = BadgeRect::from_center(sx, spec.slot_cy, 22, 22);
                            assert!(
                                placed.contains(&r),
                                "{name} step {step_idx} must pre-reserve ZoneLock slot padlock {r:?}"
                            );
                            padlock_rects.push((format!("zone-lock-{lk_idx}@{sx}"), r));
                        }
                    } else {
                        let (px, py) = lock_padlock_center(lk.side, lk.zone);
                        let r = BadgeRect::from_center(px, py, 22, 22);
                        assert!(
                            placed.contains(&r),
                            "{name} step {step_idx} must pre-reserve corner padlock {r:?}"
                        );
                        padlock_rects
                            .push((format!("lock-{lk_idx}({:?},{:?})", lk.side, lk.zone), r));
                    }
                }

                // Simulate floating step badges anchored directly on each padlock center.
                let mut all_badges: Vec<(String, BadgeRect)> = Vec::new();
                for (pad_label, pad_rect) in &padlock_rects {
                    let cx = pad_rect.x + pad_rect.w / 2;
                    let cy = pad_rect.y + pad_rect.h / 2;
                    let (bx, by) =
                        resolve_collision_free_badge_pos(cx, cy, step_bw, 18, &obstacles, &placed);
                    let r = BadgeRect::from_center(bx, by, step_bw, 18);
                    placed.push(r);
                    all_badges.push((format!("step({step_badge_label})@{pad_label}"), r));
                }

                let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);
                for sh in geom.shields.iter().filter(|s| s.show_badge) {
                    all_badges.push((
                        format!("shield({})", sh.badge_text),
                        BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                    ));
                }
                for lk in geom.locks.iter().filter(|l| l.show_badge) {
                    all_badges.push((
                        format!("lock({})", lk.badge_text),
                        BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                    ));
                }
                for rd in geom.redirects.iter().filter(|r| r.show_badge) {
                    all_badges.push((
                        format!("redirect({})", rd.badge_text),
                        BadgeRect::from_center(rd.badge_x, rd.badge_y, rd.badge_w, 18),
                    ));
                }
                for rm in &geom.rule_modifiers {
                    if rm.kind != AuraRuleModifierKind::Unrespondable {
                        all_badges.push((
                            format!("rule({})", rm.badge_text),
                            BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                        ));
                    }
                }
                for ob in geom.origin_beacons.iter().filter(|o| o.show_badge) {
                    all_badges.push((
                        format!("origin({})", ob.badge_text),
                        BadgeRect::from_center(ob.badge_x, ob.badge_y, ob.badge_w, 18),
                    ));
                }

                for (badge_label, badge_rect) in &all_badges {
                    for (pad_label, pad_rect) in &padlock_rects {
                        assert!(
                            !badge_rect.intersects(pad_rect, 0),
                            "{name} step {step_idx}: badge {badge_label:?} ({badge_rect:?}) overlapped padlock {pad_label:?} ({pad_rect:?})"
                        );
                    }
                }
            }

            assert!(
                saw_lock,
                "{name} must emit at least one lock overlay across its steps"
            );
        }
    }

    #[test]
    fn ticket4_origin_beacon_core_obstacles_prevent_origin_and_step_badge_occlusion() {
        // 1. Infinite Impermanence (#10045474): across ALL steps, `ORIGIN: HAND` and every other
        //    floating badge must have ZERO intersection with the Player Hand origin beacon core
        //    diamond (`BadgeRect::from_center(cx, cy, 18, 18)`), even when `TrapFromHand` bolt
        //    displaces `ORIGIN: HAND` away from the Hand/S&T corridor.
        {
            let ct = CardType::TRAP;
            let desc = "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.";
            let (doc, gist, steps) = compile_with_gist("Infinite Impermanence", desc, ct);
            assert!(
                !steps.is_empty(),
                "Infinite Impermanence must compile visual steps"
            );
            let hand_spec = board_zone_spec(BoardSide::Player, DuelZone::Hand);
            let hand_core_rect =
                BadgeRect::from_center(hand_spec.x + hand_spec.w / 2, hand_spec.slot_cy, 18, 18);
            let mut saw_hand_origin = false;

            for step_idx in 0..steps.len() {
                let aura = extract_board_aura_state(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (step_idx, 1),
                );
                let obstacles = test_playmat_obstacles(false);
                let mut placed = Vec::new();
                pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);

                if aura.origin_beacons.contains(&SelfOriginKind::Hand) {
                    saw_hand_origin = true;
                    assert!(
                        placed.contains(&hand_core_rect),
                        "Infinite Impermanence step {step_idx} must pre-reserve Player Hand origin core {hand_core_rect:?}"
                    );
                }

                let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

                let origin_core_rects: Vec<(DuelZone, BadgeRect)> = geom
                    .origin_beacons
                    .iter()
                    .map(|b| (b.zone, BadgeRect::from_center(b.cx, b.cy, 18, 18)))
                    .collect();

                let mut badges: Vec<(String, BadgeRect)> = Vec::new();
                for ob in geom.origin_beacons.iter().filter(|o| o.show_badge) {
                    badges.push((
                        ob.badge_text.to_string(),
                        BadgeRect::from_center(ob.badge_x, ob.badge_y, ob.badge_w, 18),
                    ));
                }
                for rm in &geom.rule_modifiers {
                    if rm.kind != AuraRuleModifierKind::Unrespondable {
                        badges.push((
                            rm.badge_text.to_string(),
                            BadgeRect::from_center(rm.badge_x, rm.badge_y, rm.badge_w, 18),
                        ));
                    }
                }
                for sh in geom.shields.iter().filter(|s| s.show_badge) {
                    badges.push((
                        sh.badge_text.to_string(),
                        BadgeRect::from_center(sh.badge_x, sh.badge_y, sh.badge_w, 18),
                    ));
                }
                for lk in geom.locks.iter().filter(|l| l.show_badge) {
                    badges.push((
                        lk.badge_text.to_string(),
                        BadgeRect::from_center(lk.badge_x, lk.badge_y, lk.badge_w, 18),
                    ));
                }

                for (badge_label, badge_rect) in &badges {
                    for &(zone, core_rect) in &origin_core_rects {
                        assert!(
                            !badge_rect.intersects(&core_rect, 0),
                            "Infinite Impermanence step {step_idx}: badge {badge_label:?} ({badge_rect:?}) overlapped {zone:?} origin beacon core ({core_rect:?})"
                        );
                    }
                    for ob in &obstacles {
                        assert!(
                            !badge_rect.intersects(ob, 0),
                            "Infinite Impermanence step {step_idx}: badge {badge_label:?} ({badge_rect:?}) overlapped obstacle ({ob:?})"
                        );
                    }
                }
            }

            assert!(
                saw_hand_origin,
                "Infinite Impermanence must emit a Player Hand origin beacon"
            );
        }

        // 2. GY origin beacon (Labrynth Cooclock Effect 2): verify `ORIGIN: GY` clears the
        //    18x18 GY origin core without being displaced out of its ideal bottom-of-GY anchor.
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let desc = "(Quick Effect): You can discard this card; this turn, you can activate 1 Normal Trap Card that was Set this turn, if you control a \"Labrynth\" monster. If a card(s) is sent from your hand to the GY to activate your Normal Trap Card or your \"Labrynth\" card or effect, except \"Labrynth Cooclock\", while this card is in your GY (except during the Damage Step): You can add this card to your hand or Special Summon it. You can only use each effect of \"Labrynth Cooclock\" once per turn.";
            let (doc, gist, steps) = compile_with_gist("Labrynth Cooclock", desc, ct);
            let last_idx = steps.len().saturating_sub(1);
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Gy));

            let obstacles = test_playmat_obstacles(false);
            let mut placed = Vec::new();
            pre_reserve_aura_vfx_obstacles(&aura, false, None, &mut placed);
            let geom = layout_board_aura_overlays(&aura, false, None, &obstacles, &mut placed);

            let gy_beacon = geom
                .origin_beacons
                .iter()
                .find(|b| b.zone == DuelZone::GY)
                .expect("Labrynth Cooclock GY step must lay out GY origin beacon");
            let gy_core = BadgeRect::from_center(gy_beacon.cx, gy_beacon.cy, 18, 18);
            let gy_pill =
                BadgeRect::from_center(gy_beacon.badge_x, gy_beacon.badge_y, gy_beacon.badge_w, 18);
            assert!(
                !gy_pill.intersects(&gy_core, 0),
                "ORIGIN: GY pill ({gy_pill:?}) must not overlap GY origin core ({gy_core:?})"
            );
        }
    }
}
