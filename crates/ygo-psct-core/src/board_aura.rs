use crate::gist::{CardGist, RecipeLocation, TacticalRoleTag};
use crate::query::{CardCategoryFilter, CardQuery};
use crate::types::{
    duel_zone_mask_bit, for_each_zone_in_mask, AffectedItemClass, AnnotatedSpan, Block,
    CardDocument, CardType, ClauseActor, ClausePolarity, EntitySpan, LinkMarkers, NegateScope,
    ParsedSentence, ResolutionSubClause, Span, TargetController,
};
use crate::visualizer::{
    ActionKind, DuelZone, DurationExpirySpec, MoveReason, StepTiming, SubActionDetail, VisualStep,
};

/// Controller side on the 2-player Yu-Gi-Oh! duel field.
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

/// Cardinality / board scope of a protection shield or restriction lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AuraScope {
    /// Applies strictly to a single card (e.g. `"this card"`, `"that target"`, `"1 monster"`).
    SingleCard,
    /// Applies strictly to the Main Monster Zone slots pointed to by a Link Monster's Link Arrows
    /// (5-bit mask over MMZ slots 0..5, left-to-right from Player's perspective).
    LinkedSlots(u8),
    /// Applies to a filtered/plural group of cards on the field (e.g. `"FIRE Dragon monsters you control"`,
    /// `"Set cards on the field"`, `"monsters this card points to"`).
    MultiCardGroup,
    /// Applies across an entire zone or player-wide rule (e.g. `"Your monsters"`, `"Neither player can..."`).
    #[default]
    EntireZone,
}

/// Computes the 5-bit Main Monster Zone slot mask (bits 0..5, left-to-right from Player's POV)
/// pointed to by a Link Monster anchored in EMZ Left (`BOTTOM_LEFT -> slot 0`, `BOTTOM -> slot 1`,
/// `BOTTOM_RIGHT -> slot 2`), falling back to horizontal markers (`LEFT -> slot 1`, `RIGHT -> slot 3`)
/// when the Link Monster has no downward arrows (e.g., `Protocol Gardna`).
#[inline]
pub const fn linked_mmz_slots_mask(markers: LinkMarkers) -> u8 {
    let mut mask = 0u8;
    if markers.contains(LinkMarkers::BOTTOM_LEFT) {
        mask |= 1 << 0;
    }
    if markers.contains(LinkMarkers::BOTTOM) {
        mask |= 1 << 1;
    }
    if markers.contains(LinkMarkers::BOTTOM_RIGHT) {
        mask |= 1 << 2;
    }
    if mask == 0 {
        if markers.contains(LinkMarkers::LEFT) {
            mask |= 1 << 1;
        }
        if markers.contains(LinkMarkers::RIGHT) {
            mask |= 1 << 3;
        }
    }
    mask
}

/// Target surface for a protection aura: either an on-field card zone or a player's LP gauge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraShieldTarget {
    Zone(DuelZone),
    PlayerLp,
}

/// Ambient protection / immunity aura semantic kind projected onto a duel zone or LP gauge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraProtectionKind {
    Unaffected,
    TargetImmune,
    DestructionImmune,
    BattleIndestructible,
    AttackTargetImmune,
    BanishImmune,
    TributeImmune,
    ControlSwitchImmune,
    DestructionReplacement,
    DamagePrevention,
}

impl AuraProtectionKind {
    #[inline]
    pub const fn bit(self) -> u16 {
        match self {
            Self::Unaffected => 1 << 0,
            Self::TargetImmune => 1 << 1,
            Self::DestructionImmune => 1 << 2,
            Self::BattleIndestructible => 1 << 3,
            Self::DestructionReplacement => 1 << 4,
            Self::DamagePrevention => 1 << 5,
            Self::AttackTargetImmune => 1 << 6,
            Self::BanishImmune => 1 << 7,
            Self::TributeImmune => 1 << 8,
            Self::ControlSwitchImmune => 1 << 9,
        }
    }

    /// Priority for picking the primary immunity style when multiple immunities coexist on one zone.
    #[inline]
    pub const fn priority(self) -> u8 {
        match self {
            Self::Unaffected => 10,
            Self::DestructionReplacement => 9,
            Self::TargetImmune => 8,
            Self::DestructionImmune => 7,
            Self::BattleIndestructible => 6,
            Self::AttackTargetImmune => 5,
            Self::BanishImmune => 4,
            Self::TributeImmune => 3,
            Self::ControlSwitchImmune => 2,
            Self::DamagePrevention => 1,
        }
    }
}

#[inline]
pub const fn protection_bit(kind: AuraProtectionKind) -> u16 {
    kind.bit()
}

/// Floodgate, physical zone lock, or restriction barrier semantic kind projected onto a duel zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraFloodgateKind {
    ZoneLock,
    SummonLock,
    ActivationLock,
    EffectNegate,
    BanishLock,
    AttackLock,
    MaterialLock,
    GenericFloodgate,
}

/// Destination of a continuous GY-replacement redirect aura.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraRedirectDest {
    Banished,
    Deck,
}

/// Table-wide chain or rule modifier aura (Unrespondable, Negation Immune, Extra Normal Summon, Fast-Track Trap/Spell, Hand Reveal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraRuleModifierKind {
    Unrespondable,
    NegationImmune,
    ExtraNormalSummon,
    TrapFromHand,
    SpellFromHand,
    TrapSetTurn,
    HandReveal(BoardSide),
    CostExemption,
}

/// Zone from which this card itself activates (SelfRange origin).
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
}

/// Structured protection aura descriptor (pure compiler semantics, no UI styling).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuraShieldSpec {
    pub primary_kind: AuraProtectionKind,
    pub flags_mask: u16,
    pub side: BoardSide,
    pub target: AuraShieldTarget,
    pub scope: AuraScope,
    /// `true` when this `SingleCard` shield anchors to the Extra Monster Zone (Link Monsters,
    /// material-granted Link recipients, or Extra Deck Monsters summoned to EMZ in the active step).
    pub on_emz: bool,
    /// Temporary expiry boundary for lingering turn-bound protections (`None` = continuous / rest of Duel).
    pub duration_expiry: Option<DurationExpirySpec>,
}

impl AuraShieldSpec {
    #[inline]
    pub const fn zone(&self) -> Option<DuelZone> {
        match self.target {
            AuraShieldTarget::Zone(z) => Some(z),
            AuraShieldTarget::PlayerLp => None,
        }
    }

    #[inline]
    pub const fn is_temporary(&self) -> bool {
        match self.duration_expiry {
            Some(d) => d.is_temporary(),
            None => false,
        }
    }
}

/// Structured floodgate / zone-lock / self-lock descriptor (pure compiler semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuraLockSpec {
    pub kind: AuraFloodgateKind,
    pub side: BoardSide,
    pub zone: DuelZone,
    pub is_self_lock: bool,
    pub locked_slot_count: u8,
    pub scope: AuraScope,
    /// `true` when this `SingleCard` self-lock anchors to the Extra Monster Zone (Link Monsters
    /// or Extra Deck Monsters summoned to EMZ in the active step).
    pub on_emz: bool,
    /// Temporary expiry boundary for lingering turn-bound locks (`None` = continuous / rest of Duel).
    pub duration_expiry: Option<DurationExpirySpec>,
}

impl AuraLockSpec {
    #[inline]
    pub const fn is_temporary(&self) -> bool {
        match self.duration_expiry {
            Some(d) => d.is_temporary(),
            None => false,
        }
    }
}

/// Structured GY-redirect descriptor (pure compiler semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuraRedirectSpec {
    pub side: BoardSide,
    pub dest: AuraRedirectDest,
    /// Temporary expiry boundary for lingering turn-bound redirects (`None` = continuous while face-up).
    pub duration_expiry: Option<DurationExpirySpec>,
}

impl AuraRedirectSpec {
    #[inline]
    pub const fn is_temporary(&self) -> bool {
        match self.duration_expiry {
            Some(d) => d.is_temporary(),
            None => false,
        }
    }
}

/// Complete structured aura, lock, protection, redirect, rule-modifier, and origin-beacon state
/// extracted purely from `CardDocument` + `CardGist` + `VisualStep` (zero string matching).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardAuraState {
    pub shields: Vec<AuraShieldSpec>,
    pub locks: Vec<AuraLockSpec>,
    pub redirects: Vec<AuraRedirectSpec>,
    pub rule_modifiers: Vec<AuraRuleModifierKind>,
    /// Temporary expiry boundaries attached to lingering turn/phase-scoped `rule_modifiers`
    /// (empty for permanent continuous rules -> zero heap allocation in the common case).
    pub rule_modifier_expiries: Vec<(AuraRuleModifierKind, DurationExpirySpec)>,
    pub origin_beacons: Vec<SelfOriginKind>,
    /// Coarse board zones scoped by continuous auras, floodgates, protections, redirects,
    /// and passive property/rule modifiers on this card.
    pub aura_scope_zones: Vec<DuelZone>,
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

    pub fn upsert_shield(
        &mut self,
        kind: AuraProtectionKind,
        side: BoardSide,
        target: AuraShieldTarget,
        scope: AuraScope,
    ) {
        upsert_shield(&mut self.shields, kind, side, target, scope);
    }

    pub fn upsert_lock(
        &mut self,
        kind: AuraFloodgateKind,
        side: BoardSide,
        zone: DuelZone,
        is_self_lock: bool,
        locked_slot_count: u8,
        scope: AuraScope,
    ) {
        upsert_lock(
            &mut self.locks,
            kind,
            side,
            zone,
            is_self_lock,
            locked_slot_count,
            scope,
        );
    }

    pub fn push_redirect(&mut self, side: BoardSide, dest: AuraRedirectDest) {
        push_unique_redirect(&mut self.redirects, side, dest);
    }

    pub fn push_rule_modifier(&mut self, kind: AuraRuleModifierKind) {
        push_unique_rule(&mut self.rule_modifiers, kind);
    }

    pub fn push_rule_modifier_with_expiry(
        &mut self,
        kind: AuraRuleModifierKind,
        expiry: Option<DurationExpirySpec>,
    ) {
        push_unique_rule(&mut self.rule_modifiers, kind);
        if let Some(exp) = expiry.filter(|e| e.is_temporary()) {
            if let Some(existing) = self
                .rule_modifier_expiries
                .iter_mut()
                .find(|(k, _)| *k == kind)
            {
                existing.1 = exp;
            } else {
                self.rule_modifier_expiries.push((kind, exp));
            }
        }
    }

    #[inline]
    pub fn rule_modifier_expiry(&self, kind: AuraRuleModifierKind) -> Option<DurationExpirySpec> {
        self.rule_modifier_expiries
            .iter()
            .find_map(|&(k, exp)| (k == kind).then_some(exp))
    }

    pub fn push_origin_beacon(&mut self, kind: SelfOriginKind) {
        push_unique_origin(&mut self.origin_beacons, kind);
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
    /// 0-based index into `Block::NumberedEffect.bullets` when this option originates from
    /// a `●` bullet (including 0-step passive/aura/rule bullets). `None` for non-bullet RNG branches.
    pub bullet_index: Option<usize>,
}

/// Structured branch plan for interactive modal/RNG effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalBranchGroup {
    pub mode: ModalBranchMode,
    pub header_label: &'static str,
    /// Primary `Block::NumberedEffect` span owning this modal group (used to scope 0-step passive
    /// modal branches cleanly).
    pub block_span: Option<Span>,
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

    /// Returns the preferred step index to jump to when selecting branch `selected`.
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
        let selected_is_passive_branch = selected
            .and_then(|idx| self.branches.get(idx))
            .is_some_and(|b| b.step_indices.is_empty());
        if out.is_empty() && !selected_is_passive_branch && eff_start < eff_end {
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

/// Concise action verb describing a `VisualStep` purely from its structured IR fields.
pub fn visual_step_action_verb(step: &VisualStep) -> &'static str {
    match step.sub_detail {
        SubActionDetail::MoveMonsterZone => return "Move Zone",
        SubActionDetail::PlaceInFieldZone => return "Place in Field Zone",
        SubActionDetail::PlaceInPendulumZone => return "Place in Pend. Zone",
        SubActionDetail::PlaceInSpellTrapZone => return "Place in S/T",
        SubActionDetail::AddToExtraDeckFaceUp => return "Add Face-Up to ED",
        SubActionDetail::TemporaryBanishUntilEndPhase => return "Temp. Banish",
        SubActionDetail::TemporaryBanishReturn => return "Return",
        SubActionDetail::PlaceOnTopOrBottomOfDeck => {
            return if step.item_class == AffectedItemClass::TopOfDeck {
                "Stack Top"
            } else {
                "Place on Deck"
            };
        }
        SubActionDetail::ShuffleIntoDeck if step.to_zone != Some(DuelZone::ExtraDeck) => {
            return "Spin";
        }
        _ => {}
    }
    match step.move_reason {
        Some(MoveReason::SpecialSummon) => {
            if step.summon_mechanic == crate::types::SummonMechanic::Standard && !step.targets_self
            {
                if step.from_zones.as_slice() == [DuelZone::Deck] {
                    "Recruit"
                } else if step.from_zones.as_slice() == [DuelZone::GY] {
                    "Reborn"
                } else {
                    "Special Summon"
                }
            } else {
                step.summon_mechanic.verb_label()
            }
        }
        Some(MoveReason::NormalSummon) => "Normal Summon",
        Some(MoveReason::AddToHand) => {
            let has_deck = step.from_zones.contains(&DuelZone::Deck);
            let has_rec = step
                .from_zones
                .iter()
                .any(|z| matches!(z, DuelZone::GY | DuelZone::Banished | DuelZone::ExtraDeck));
            if has_deck && has_rec {
                "Search / Recover"
            } else if has_deck {
                "Search"
            } else if has_rec {
                "Recover"
            } else {
                "Add to Hand"
            }
        }
        Some(MoveReason::Send) => {
            if step.to_zone == Some(DuelZone::GY) {
                let has_deck = step.from_zones.contains(&DuelZone::Deck);
                let has_ed = step.from_zones.contains(&DuelZone::ExtraDeck);
                let has_other = step
                    .from_zones
                    .iter()
                    .any(|z| !matches!(z, DuelZone::Deck | DuelZone::ExtraDeck));
                if has_deck
                    && step.item_class == AffectedItemClass::TopOfDeck
                    && !has_ed
                    && !has_other
                {
                    "Mill"
                } else if (has_deck || has_ed) && !has_other {
                    "Dump"
                } else {
                    "Send"
                }
            } else {
                "Send"
            }
        }
        Some(MoveReason::Return) => {
            if step.sub_detail == SubActionDetail::ReturnBanishedToGy
                || step.to_zone == Some(DuelZone::GY)
            {
                "Return to GY"
            } else if step.to_zone == Some(DuelZone::Hand) {
                "Bounce"
            } else if step.to_zone == Some(DuelZone::Deck) {
                "Spin"
            } else if step.to_zone == Some(DuelZone::ExtraDeck) {
                "Return to ED"
            } else {
                "Return"
            }
        }
        Some(MoveReason::Destroy) => "Pop",
        Some(MoveReason::Banish) => {
            if step.is_face_down {
                "Banish (FD)"
            } else {
                "Banish"
            }
        }
        Some(MoveReason::Equip) => "Equip",
        Some(MoveReason::Excavate) => "Excavate",
        Some(r) => r.as_str(),
        None => match step.action {
            ActionKind::Negate => {
                if step.negates_summon && step.negates_activation {
                    "Negate Summon/Act"
                } else if step.negates_activation {
                    "Negate Activation"
                } else if step.negate_scope == NegateScope::Attack {
                    "Negate Attack"
                } else if step.negates_summon || step.negate_scope == NegateScope::Summon {
                    "Negate Summon"
                } else if step.is_any_zone_activation {
                    "Negate Effect"
                } else {
                    "Negate"
                }
            }
            ActionKind::PayLP => {
                if step.timing == StepTiming::Cost {
                    "Pay LP"
                } else {
                    "Lose LP"
                }
            }
            ActionKind::DamageLP => {
                if step.sub_detail == SubActionDetail::ReflectDamage {
                    "Reflect Damage"
                } else if step.sub_detail == SubActionDetail::StatHalve
                    || step.lp_amount == crate::visualizer::LpAmountSpec::HalfLp
                {
                    "Halve LP"
                } else if step.affected_controller.is_either_or_both() {
                    "Both Take Dmg"
                } else if step.affected_controller == TargetController::SelfControl {
                    "Take Damage"
                } else {
                    "Burn"
                }
            }
            ActionKind::RecoverLP => "Gain LP",
            ActionKind::ChangeStat => match (step.sub_detail, step.stat_axis) {
                (SubActionDetail::StatGain, crate::visualizer::StatAxis::Atk) => "Gain ATK",
                (SubActionDetail::StatGain, crate::visualizer::StatAxis::Def) => "Gain DEF",
                (SubActionDetail::StatGain, _) => "Gain ATK/DEF",
                (SubActionDetail::StatLose, crate::visualizer::StatAxis::Atk) => "Lose ATK",
                (SubActionDetail::StatLose, crate::visualizer::StatAxis::Def) => "Lose DEF",
                (SubActionDetail::StatLose, _) => "Lose ATK/DEF",
                (SubActionDetail::StatSetZero, crate::visualizer::StatAxis::Atk) => "ATK to 0",
                (SubActionDetail::StatSetZero, crate::visualizer::StatAxis::Def) => "DEF to 0",
                (SubActionDetail::StatSetZero, _) => "ATK/DEF to 0",
                (SubActionDetail::StatDouble, crate::visualizer::StatAxis::Atk) => "Double ATK",
                (SubActionDetail::StatDouble, crate::visualizer::StatAxis::Def) => "Double DEF",
                (SubActionDetail::StatDouble, _) => "Double ATK/DEF",
                (SubActionDetail::StatHalve, crate::visualizer::StatAxis::Atk) => "Halve ATK",
                (SubActionDetail::StatHalve, crate::visualizer::StatAxis::Def) => "Halve DEF",
                (SubActionDetail::StatHalve, _) => "Halve ATK/DEF",
                (SubActionDetail::StatSwitch, _) => "Switch ATK/DEF",
                (SubActionDetail::StatBecome, crate::visualizer::StatAxis::Atk) => "Set ATK",
                (SubActionDetail::StatBecome, crate::visualizer::StatAxis::Def) => "Set DEF",
                (SubActionDetail::StatBecome, _) => "Set ATK/DEF",
                (_, crate::visualizer::StatAxis::Atk) => "Change ATK",
                (_, crate::visualizer::StatAxis::Def) => "Change DEF",
                (_, _) => "Change ATK/DEF",
            },
            ActionKind::ChangeLevelRankScale => {
                let is_scale = match step.level_rank_scale_target {
                    crate::visualizer::LevelRankScaleTarget::PendulumScale => true,
                    crate::visualizer::LevelRankScaleTarget::Level
                    | crate::visualizer::LevelRankScaleTarget::Rank => false,
                    crate::visualizer::LevelRankScaleTarget::Unknown => {
                        step.from_zones.contains(&DuelZone::SpellTrapZone)
                            || step.item_class == AffectedItemClass::SpellTrap
                            || (step.summon_mechanic == crate::types::SummonMechanic::Pendulum
                                && step.item_class != AffectedItemClass::Monster)
                    }
                };
                if is_scale {
                    match step.sub_detail {
                        SubActionDetail::IncreaseLevel => "Raise Scale",
                        SubActionDetail::DecreaseLevel => "Lower Scale",
                        _ => "Change Scale",
                    }
                } else {
                    match step.sub_detail {
                        SubActionDetail::IncreaseLevel => "Raise Lv/Rk",
                        SubActionDetail::DecreaseLevel => "Lower Lv/Rk",
                        _ => "Change Lv/Rk",
                    }
                }
            }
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
                _ => "Counters",
            },
            ActionKind::BattleModifier => match step.sub_detail {
                SubActionDetail::DirectAttack => "Direct Attack",
                SubActionDetail::PiercingDamage => "Piercing",
                SubActionDetail::PreventDamage => "Prevent Damage",
                SubActionDetail::DoubleBattleDamage => "2× Battle Damage",
                SubActionDetail::HalveBattleDamage => "Halve Damage",
                SubActionDetail::EndBattlePhase => "End Battle Phase",
                SubActionDetail::MultiAttack => "Multi-Attack",
                SubActionDetail::RedirectOrForceAttack => "Redirect/Lock Attack",
                SubActionDetail::DefensePositionAttack => "Attack in DEF",
                SubActionDetail::DefensePositionAttackApplyDef => "Attack Using DEF",
                _ => "Battle Effect",
            },
            ActionKind::RevealOrLook => match step.sub_detail {
                SubActionDetail::LookAtDeckOrHand => "Look",
                SubActionDetail::RevealHandOrDeck => "Reveal",
                SubActionDetail::KeepDeckOrder => {
                    if step.item_class == AffectedItemClass::TopOfDeck {
                        "Return to Top"
                    } else {
                        "Keep Deck Order"
                    }
                }
                _ => "Reveal / Look",
            },
            ActionKind::RollOrCoin => match step.sub_detail {
                SubActionDetail::CoinToss => "Coin Toss",
                SubActionDetail::DiceRoll => "Dice Roll",
                _ => "Coin / Die",
            },
            ActionKind::CopyOrChangeProperty => match step.sub_detail {
                SubActionDetail::CopyEffect => "Copy Effect",
                SubActionDetail::BecomeName => "Change Name",
                SubActionDetail::TreatAsTuner => "Treat as Tuner",
                SubActionDetail::TreatAsNonTuner => "Treat as Non-Tuner",
                SubActionDetail::ChangeAttributeOrRace => "Change Type/Attr",
                SubActionDetail::MaterialExtension => "Material Rule",
                _ => "Copy / Modify",
            },
            ActionKind::DeclareOrRule => match step.sub_detail {
                SubActionDetail::DeclareCardOrType => match step.declaration_kind {
                    crate::visualizer::DeclarationKind::CardName => "Declare Name",
                    crate::visualizer::DeclarationKind::MonsterType => "Declare Type",
                    crate::visualizer::DeclarationKind::Attribute => "Declare Attr.",
                    crate::visualizer::DeclarationKind::LevelOrNumber => "Declare Lv/Num",
                    crate::visualizer::DeclarationKind::CardCategory => "Declare Card Type",
                    crate::visualizer::DeclarationKind::Unspecified => "Declare",
                },
                SubActionDetail::ActivateFromHandRule => "Activate from Hand",
                SubActionDetail::ShuffleDeck => "Shuffle Deck",
                SubActionDetail::WinDuel => {
                    if step.affected_controller == TargetController::OpponentControl {
                        "Opp Wins"
                    } else {
                        "Win Duel"
                    }
                }
                SubActionDetail::SkipPhaseOrTurn => {
                    if step.phase_timing.skips_whole_turn {
                        "Skip Turn"
                    } else {
                        "Skip Phase"
                    }
                }
                SubActionDetail::CannotConductPhase => "No Phase",
                SubActionDetail::AdvanceToPhase => "Jump to Phase",
                _ => "Declare / Rule",
            },
            a => a.as_str(),
        },
    }
}

fn query_contains_field_spell(query: &CardQuery) -> bool {
    match query {
        CardQuery::Category(CardCategoryFilter::FieldSpell) => true,
        CardQuery::And(items) | CardQuery::Or(items) => {
            items.iter().any(query_contains_field_spell)
        }
        CardQuery::Except(base, _) => query_contains_field_spell(base),
        _ => false,
    }
}

/// Recursively inspects a structured `CardQuery` to determine which board zones it scopes to.
pub fn collect_zones_from_query(query: &CardQuery, out: &mut Vec<DuelZone>) {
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
        CardQuery::And(items) => {
            let has_field_spell = items.iter().any(query_contains_field_spell);
            for q in items {
                if has_field_spell
                    && matches!(
                        q,
                        CardQuery::Category(
                            CardCategoryFilter::Spell | CardCategoryFilter::SpellOrTrap
                        )
                    )
                {
                    continue;
                }
                collect_zones_from_query(q, out);
            }
        }
        CardQuery::Or(items) => {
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

fn push_unique_zones_from_mask(mask: u16, skip_field: bool, out: &mut Vec<DuelZone>) {
    for_each_zone_in_mask(mask, |z| {
        if !skip_field || z != DuelZone::Field {
            push_unique_zone(out, z);
        }
    });
}

pub fn infer_item_class_zones(ic: AffectedItemClass, out: &mut Vec<DuelZone>) {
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
    narrow_any_card_to_monster: bool,
    out: &mut Vec<DuelZone>,
) {
    let is_monster_card = card_type.is_some_and(|ct| ct.is_monster());
    if ic == AffectedItemClass::AnyCard && narrow_any_card_to_monster && is_monster_card {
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

/// Extracts the pre-verb grammatical subject token slice of a protection sub-clause,
/// skipping any leading `if`/`while`/`when`/`during`/`until`/`at`/`once` adverbial phrase
/// up to its top-level comma and stopping at `cannot`/`can't`/`unaffected`/`;`/`.`.
fn protection_subject_tokens<'a>(
    sub_toks: &'a [crate::lexer::SpannedToken<'a>],
) -> &'a [crate::lexer::SpannedToken<'a>] {
    use crate::lexer::Token;

    let mut start = 0usize;
    if let Some(first_idx) = sub_toks.iter().position(|t| !t.in_paren) {
        if sub_toks[first_idx]
            .is_any_word(&["if", "while", "when", "during", "until", "at", "once"])
        {
            if let Some(rel_comma) = sub_toks[first_idx..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::Comma)
            {
                start = first_idx + rel_comma + 1;
            }
        }
    }
    let mut end = sub_toks.len();
    for (rel, t) in sub_toks[start..].iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["cannot", "can't", "unaffected"])
            || matches!(t.tok, Token::Semicolon | Token::Period)
        {
            end = start + rel;
            break;
        }
    }
    &sub_toks[start..end]
}

/// Returns `true` when the pre-verb subject of a passive protection/restriction sub-clause
/// (`cannot be ...`, `can't be ...`, `unaffected`) names opponent-controlled cards
/// (`"monsters your opponent (currently) controls"`, `"your opponent's monsters"`),
/// as opposed to active-voice attacker subjects (`"Monsters your opponent controls cannot target
/// ... you control for attacks"`), instrumental opponent sources (`"by your opponent's card
/// effects"`), or actor prefixes (`"your opponent cannot ..."`).
fn has_opponent_controlled_protection_subject(sub_toks: &[crate::lexer::SpannedToken<'_>]) -> bool {
    use crate::lexer::{ClauseTokenView, Token};

    // Require a passive protection predicate (`cannot/can't be` or `unaffected`) after the subject.
    let mut start = 0usize;
    if let Some(first_idx) = sub_toks.iter().position(|t| !t.in_paren) {
        if sub_toks[first_idx].is_any_word(&[
            "if", "while", "when", "during", "until", "at", "once", "for",
        ]) {
            if let Some(rel_comma) = sub_toks[first_idx..]
                .iter()
                .position(|t| !t.in_paren && t.tok == Token::Comma)
            {
                start = first_idx + rel_comma + 1;
            }
        }
    }
    let mut passive_end: Option<usize> = None;
    for (rel, t) in sub_toks[start..].iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if matches!(t.tok, Token::Semicolon | Token::Period) {
            break;
        }
        if t.is_word("unaffected") {
            passive_end = Some(start + rel);
            break;
        }
        if t.is_word("would") {
            let mut rem = sub_toks[start + rel + 1..].iter().filter(|n| !n.in_paren);
            if rem.next().is_some_and(|n| n.is_word("be"))
                && rem.next().is_some_and(|n| n.is_word("destroyed"))
            {
                passive_end = Some(start + rel);
                break;
            }
        }
        if t.is_any_word(&["is", "are"]) {
            let mut rem = sub_toks[start + rel + 1..].iter().filter(|n| !n.in_paren);
            if rem.next().is_some_and(|n| n.is_word("not"))
                && rem.next().is_some_and(|n| n.is_word("destroyed"))
            {
                passive_end = Some(start + rel);
                break;
            }
        }
        if t.is_any_word(&["cannot", "can't"]) {
            let next_is_be = sub_toks[start + rel + 1..]
                .iter()
                .find(|n| !n.in_paren)
                .is_some_and(|n| n.is_word("be"));
            if next_is_be {
                passive_end = Some(start + rel);
            }
            break;
        }
    }
    let Some(end) = passive_end else {
        return false;
    };
    let subj = &sub_toks[start..end];
    if subj.is_empty() {
        return false;
    }
    let sv = ClauseTokenView::from_tokens(subj);
    if sv.has_any_seq(&[&["you", "control"], &["this", "card"]]) {
        return false;
    }
    if sv.has_any_seq(&[
        &["opponent", "controls"],
        &["opponent", "currently", "controls"],
        &["opponent", "control"],
        &["opponent", "currently", "control"],
        &["controlled", "by", "your", "opponent"],
    ]) {
        return true;
    }
    // Possessive `"opponent's <... monster/card/spell/trap/zone>"` in the pre-verb subject
    let mut saw_opp_possessive = false;
    for t in subj {
        if t.in_paren {
            continue;
        }
        if t.is_word("opponent's") {
            saw_opp_possessive = true;
            continue;
        }
        if saw_opp_possessive {
            if matches!(t.tok, Token::Comma)
                || t.is_any_word(&[
                    "turn", "main", "battle", "standby", "draw", "end", "phase", "step", "effect",
                    "effects",
                ])
            {
                saw_opp_possessive = false;
                continue;
            }
            if matches!(t.tok, Token::HeadCategory(_) | Token::Zone(_)) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when the pre-verb subject of a protection sub-clause explicitly scopes to
/// Player-owned cards via `"you"` or `"your"` (excluding `"your opponent"`).
fn has_player_possessive_protection_subject(sub_toks: &[crate::lexer::SpannedToken<'_>]) -> bool {
    let subj = protection_subject_tokens(sub_toks);
    let mut iter = subj.iter().filter(|t| !t.in_paren).peekable();
    while let Some(t) = iter.next() {
        if t.is_word("you") {
            return true;
        }
        if t.is_word("your") {
            let next_is_opp = iter
                .peek()
                .is_some_and(|n| n.is_any_word(&["opponent", "opponent's"]));
            if !next_is_opp {
                return true;
            }
        }
    }
    false
}

fn resolve_protection_sides(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    sub_toks: &[crate::lexer::SpannedToken<'_>],
    prior_sub_ctrl: Option<TargetController>,
    is_field_zone_prot: bool,
    prior_sub_prot_sides: Option<&'static [BoardSide]>,
    prior_sub_took_control_to_player: bool,
) -> &'static [BoardSide] {
    let has_card_protection = sub.is_unaffected
        || sub.is_target_immune
        || sub.is_destruction_immune
        || sub.is_battle_indestructible
        || sub.is_attack_target_immune
        || (sub.is_banish_immune && !sub.is_floodgate)
        || sub.is_unreleasable
        || sub.is_control_switch_immune;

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
    let opp_controlled_subject = has_opponent_controlled_protection_subject(sub_toks);

    // Controller-unqualified Field Zone / Field Spell protections (`"Zombie World" in the Field
    // Zone cannot be destroyed...`, `Face-up Field Spells cannot be destroyed...`) and
    // controller-unqualified plural field-group protections (`Set Spells/Traps cannot be destroyed
    // by card effects`) apply symmetrically to both players' zones unless restricted to one
    // controller, self, or a Player-owned anaphoric antecedent.
    if has_card_protection
        && (is_field_zone_prot
            || (sub.location_semantics.is_plural_field_group
                && !sub.location_semantics.is_anaphoric_object
                && !sub.is_linked_target_protection
                && !has_player_possessive_protection_subject(sub_toks)))
        && !sub.is_self_card_protection
        && from_ctrl == TargetController::Any
        && to_ctrl == TargetController::Any
        && cost_ctrl == TargetController::Any
        && !anaphoric_prior_player
    {
        return &[BoardSide::Player, BoardSide::Opponent];
    }

    // Propagate symmetric sides across coordinated anaphoric sibling protection clauses
    // (e.g. `Necroworld Banshee`: `"...in the Field Zone cannot be destroyed..., also ... it ..."`).
    if has_card_protection
        && sub.location_semantics.is_anaphoric_object
        && !sub.is_self_card_protection
        && !from_ctrl.is_specified()
        && !to_ctrl.is_specified()
        && !cost_ctrl.is_specified()
        && prior_sub_prot_sides == Some(&[BoardSide::Player, BoardSide::Opponent])
    {
        return &[BoardSide::Player, BoardSide::Opponent];
    }

    // When both players are the prohibited actors on a symmetric card-protection clause (e.g.,
    // "neither player can target monsters their opponent controls" -> actor=Both,
    // explicit_from_controller=OpponentControl), shield both sides unless the protected card is
    // explicitly Player-owned (e.g., "Neither player can target this card with card effects",
    // or an anaphoric sibling clause referring back to "[X] you control").
    if has_card_protection
        && sub.location_semantics.actor == ClauseActor::Both
        && !sub.is_self_card_protection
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

    if has_card_protection
        && sub.is_self_card_protection
        && to_ctrl != TargetController::OpponentControl
        && cost_ctrl != TargetController::OpponentControl
    {
        return &[BoardSide::Player];
    }

    // When an earlier sub-clause in the same sentence transferred control of the opponent's
    // target to the Player (`Mind Control`: `"take control of that target, but it cannot declare
    // an attack or be Tributed"`), anaphoric protections/restrictions on the stolen monster apply
    // on the Player's side rather than falling back to `cost_ctrl == OpponentControl`.
    if has_card_protection
        && prior_sub_took_control_to_player
        && sub.location_semantics.is_anaphoric_object
        && to_ctrl != TargetController::OpponentControl
    {
        return &[BoardSide::Player];
    }

    let cost_targets_opponent = sent
        .cost_or_target
        .as_ref()
        .is_some_and(|c| c.targets && c.target_controller == TargetController::OpponentControl);

    // When `sent.cost_or_target` or an anaphoric prior sibling sub-clause explicitly identifies
    // Player-owned cards (`SelfControl` / `SelfCard`), do not let
    // `explicit_from_controller == OpponentControl | Either` (which names the opponent's
    // attacking monster or card effect source) override the Player-owned target.
    if has_card_protection
        && (matches!(
            cost_ctrl,
            TargetController::SelfControl | TargetController::SelfCard
        ) || (anaphoric_prior_player && !cost_targets_opponent))
        && matches!(
            from_ctrl,
            TargetController::OpponentControl | TargetController::Either
        )
        && to_ctrl != TargetController::OpponentControl
        && !opp_controlled_subject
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

    let ctrl = if sub.location_semantics.is_anaphoric_object
        && !sub.is_self_card_protection
        && cost_targets_opponent
        && to_ctrl != TargetController::SelfControl
    {
        TargetController::OpponentControl
    } else if from_ctrl.is_specified() {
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
        && !opp_controlled_subject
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
    let from_ctrl = sub.location_semantics.explicit_from_controller;
    let to_ctrl = sub.location_semantics.explicit_to_controller;

    if sub.location_semantics.actor == ClauseActor::Both {
        if prior_ctrl == Some(TargetController::OpponentControl) {
            return &[BoardSide::Opponent];
        }
        if prior_ctrl == Some(TargetController::SelfControl) {
            return &[BoardSide::Player];
        }
        return &[BoardSide::Player, BoardSide::Opponent];
    }
    if from_ctrl == TargetController::OpponentControl {
        return &[BoardSide::Opponent];
    }
    if sub.location_semantics.actor == ClauseActor::Opponent
        && !matches!(
            from_ctrl,
            TargetController::AllOnField | TargetController::Either
        )
        && !matches!(
            to_ctrl,
            TargetController::AllOnField | TargetController::Either
        )
    {
        return &[BoardSide::Opponent];
    }

    let ctrl = if from_ctrl.is_specified() {
        from_ctrl
    } else if to_ctrl.is_specified() {
        to_ctrl
    } else if let Some(cost) = &sent.cost_or_target {
        if cost.target_controller.is_specified()
            && !(sub.is_floodgate && cost.target_controller == TargetController::SelfCard)
        {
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

pub fn upsert_shield(
    shields: &mut Vec<AuraShieldSpec>,
    kind: AuraProtectionKind,
    side: BoardSide,
    target: AuraShieldTarget,
    scope: AuraScope,
) {
    upsert_shield_anchored(shields, kind, side, target, scope, false);
}

pub fn upsert_shield_anchored(
    shields: &mut Vec<AuraShieldSpec>,
    kind: AuraProtectionKind,
    side: BoardSide,
    target: AuraShieldTarget,
    scope: AuraScope,
    on_emz: bool,
) {
    let bit = kind.bit();
    let scopes_merge = |a: AuraScope, b: AuraScope| -> bool {
        a == b
            || matches!(
                (a, b),
                (AuraScope::EntireZone, AuraScope::MultiCardGroup)
                    | (AuraScope::MultiCardGroup, AuraScope::EntireZone)
            )
    };
    if let Some(existing) = shields.iter_mut().find(|s| {
        s.side == side && s.target == target && scopes_merge(s.scope, scope) && s.on_emz == on_emz
    }) {
        existing.flags_mask |= bit;
        if kind.priority() > existing.primary_kind.priority() {
            existing.primary_kind = kind;
        }
        if matches!(scope, AuraScope::MultiCardGroup) {
            existing.scope = AuraScope::MultiCardGroup;
        }
    } else {
        shields.push(AuraShieldSpec {
            primary_kind: kind,
            flags_mask: bit,
            side,
            target,
            scope,
            on_emz,
            duration_expiry: None,
        });
    }
}

pub fn upsert_lock(
    locks: &mut Vec<AuraLockSpec>,
    kind: AuraFloodgateKind,
    side: BoardSide,
    zone: DuelZone,
    is_self_lock: bool,
    locked_slot_count: u8,
    scope: AuraScope,
) {
    upsert_lock_anchored(
        locks,
        kind,
        side,
        zone,
        is_self_lock,
        locked_slot_count,
        scope,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_lock_anchored(
    locks: &mut Vec<AuraLockSpec>,
    kind: AuraFloodgateKind,
    side: BoardSide,
    zone: DuelZone,
    is_self_lock: bool,
    locked_slot_count: u8,
    scope: AuraScope,
    on_emz: bool,
) {
    if let Some(existing) = locks.iter_mut().find(|l| {
        l.side == side
            && l.zone == zone
            && l.is_self_lock == is_self_lock
            && l.scope == scope
            && l.on_emz == on_emz
            && (l.kind == kind
                || l.kind == AuraFloodgateKind::GenericFloodgate
                || kind == AuraFloodgateKind::GenericFloodgate
                || kind == AuraFloodgateKind::ZoneLock)
    }) {
        if kind == AuraFloodgateKind::ZoneLock {
            existing.kind = AuraFloodgateKind::ZoneLock;
            existing.locked_slot_count = existing.locked_slot_count.max(locked_slot_count);
        } else if existing.kind == AuraFloodgateKind::GenericFloodgate {
            existing.kind = kind;
        }
    } else {
        locks.push(AuraLockSpec {
            kind,
            side,
            zone,
            is_self_lock,
            locked_slot_count,
            scope,
            on_emz,
            duration_expiry: None,
        });
    }
}

pub fn push_unique_redirect(
    redirects: &mut Vec<AuraRedirectSpec>,
    side: BoardSide,
    dest: AuraRedirectDest,
) {
    if !redirects.iter().any(|r| r.side == side && r.dest == dest) {
        redirects.push(AuraRedirectSpec {
            side,
            dest,
            duration_expiry: None,
        });
    }
}

pub fn push_unique_rule(rules: &mut Vec<AuraRuleModifierKind>, kind: AuraRuleModifierKind) {
    if !rules.contains(&kind) {
        rules.push(kind);
    }
}

fn resolve_hand_reveal_sides(sub: &ResolutionSubClause) -> &'static [BoardSide] {
    match sub.location_semantics.actor {
        ClauseActor::Both => &[BoardSide::Player, BoardSide::Opponent],
        ClauseActor::Opponent => &[BoardSide::Opponent],
        ClauseActor::You => {
            if sub.location_semantics.explicit_from_controller == TargetController::OpponentControl
                || sub.location_semantics.explicit_to_controller
                    == TargetController::OpponentControl
            {
                &[BoardSide::Opponent]
            } else {
                &[BoardSide::Player]
            }
        }
    }
}

fn extract_sentence_rule_temp_expiry(
    doc: &CardDocument,
    sent: &ParsedSentence,
) -> Option<DurationExpirySpec> {
    for sub in &sent.resolution.sub_clauses {
        if sub.location_semantics.has_rest_of_duel_duration {
            continue;
        }
        if let Some(exp) = sub
            .visual_steps
            .iter()
            .find_map(|st| st.phase_timing.duration_expiry)
            .filter(|d| d.is_temporary())
        {
            return Some(exp);
        }
        let sub_toks = crate::lexer::tokenize_psct(sub.body_span().slice(&doc.raw_text));
        let sub_v = crate::lexer::ClauseTokenView::from_tokens_with_parens(&sub_toks);
        // Distinguish explicit turn-scoped lingering grants ("this turn", "during this turn",
        // "until the end of this turn") from permanent continuous rules ("the turn it was Set").
        if sub_v.has_any_seq(&[
            &["this", "turn"],
            &["during", "this", "turn"],
            &["during", "that", "turn"],
            &["during", "this", "main", "phase"],
            &["during", "that", "main", "phase"],
            &["during", "this", "battle", "phase"],
            &["during", "that", "battle", "phase"],
            &["for", "that", "battle"],
            &["during", "that", "battle"],
            &["for", "the", "rest", "of", "this", "turn"],
            &["for", "the", "rest", "of", "the", "turn"],
            &["until", "the", "end", "of", "this", "turn"],
            &["until", "the", "end", "of", "the", "next", "turn"],
            &["until", "the", "end", "phase"],
        ]) {
            if let Some(parsed) = crate::visualizer::parse_duration_expiry_in_view(
                &sub_v,
                ActionKind::ChangeStat,
                SubActionDetail::None,
            )
            .filter(|d| d.is_temporary())
            {
                return Some(parsed);
            }
            return Some(DurationExpirySpec::EndOfCurrentTurn);
        }
    }
    None
}

pub fn push_unique_origin(origins: &mut Vec<SelfOriginKind>, kind: SelfOriginKind) {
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
    _card_type: Option<CardType>,
    is_boardwide_floodgate: bool,
) -> Vec<DuelZone> {
    let mut zones = Vec::with_capacity(3);

    // 1. Explicit banish prohibitions always lock Banished (plus GY when named, e.g. Necrovalley).
    if sub.is_banish_prohibition {
        push_unique_zone(&mut zones, DuelZone::Banished);
        if (sub.location_semantics.explicit_prohibition_zones_mask
            & duel_zone_mask_bit(DuelZone::GY))
            != 0
        {
            push_unique_zone(&mut zones, DuelZone::GY);
        }
        return zones;
    }

    // 2. Explicit grammatical prohibition zones (GY, Banished, ExtraDeck, Hand, Deck, etc.).
    let proh_mask = sub.location_semantics.explicit_prohibition_zones_mask;
    if proh_mask != 0
        && (is_boardwide_floodgate
            || sub.is_floodgate
            || sub.polarity == ClausePolarity::Prohibition)
    {
        let non_field_proh = proh_mask
            & !(duel_zone_mask_bit(DuelZone::Field)
                | duel_zone_mask_bit(DuelZone::MonsterZone)
                | duel_zone_mask_bit(DuelZone::SpellTrapZone));
        if non_field_proh != 0 {
            push_unique_zones_from_mask(non_field_proh, true, &mut zones);
            if !zones.is_empty() {
                return zones;
            }
        }
        let concrete_board_proh = proh_mask
            & (duel_zone_mask_bit(DuelZone::MonsterZone)
                | duel_zone_mask_bit(DuelZone::SpellTrapZone));
        let has_generic_field = (proh_mask & duel_zone_mask_bit(DuelZone::Field)) != 0;
        if concrete_board_proh != 0 && !has_generic_field {
            push_unique_zones_from_mask(concrete_board_proh, true, &mut zones);
            if !zones.is_empty() {
                return zones;
            }
        }
    }

    // 3. Direct summon locks (without ExtraDeck-only mask) and pure attack locks target MonsterZone only.
    if (sub.is_direct_summon_prohibition && !sub.is_activation_prohibition)
        || (sub.is_attack_lock && !sub.is_activation_prohibition)
    {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
        return zones;
    }

    // 4. Prohibition predicate item class (ignoring leading `"If ...,"` condition nouns like
    //    `Secret Village of the Spellcasters` and trailing `"when ..."` nouns like `Branded Lost`).
    if sub.prohibition_item_class != AffectedItemClass::Unspecified
        && (is_boardwide_floodgate
            || sub.is_floodgate
            || sub.is_self_lock
            || sub.polarity == ClausePolarity::Prohibition)
    {
        infer_item_class_zones(sub.prohibition_item_class, &mut zones);
        if !zones.is_empty() {
            return zones;
        }
    }

    // 5. Continuous passive effect negation (`Skill Drain`, `Imperial Order`, `Necrovalley`).
    if sub.passive_negate_scope != NegateScope::None {
        for q in &sub.queries {
            collect_zones_from_query(q, &mut zones);
        }
        collect_zones_from_leaves(&sub.leaves, &mut zones);
        if zones
            .iter()
            .any(|z| matches!(z, DuelZone::GY | DuelZone::Banished))
        {
            zones.retain(|z| matches!(z, DuelZone::GY | DuelZone::Banished));
            return zones;
        }
        zones.clear();
        infer_negate_scope_zones(sub.passive_negate_scope, &mut zones);
        if !zones.is_empty() {
            return zones;
        }
    }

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
    }
    zones
}

/// Extracts explicit on-field zones coordinated with `"this card"` in a protection subject
/// (e.g. `"this card, and any card in your Field Zone, cannot be destroyed"`), ignoring any
/// zones mentioned inside leading `"if ..."` / `"while ..."` conditions before `"this card"`.
fn coordinated_self_extra_zones(sub_toks: &[crate::lexer::SpannedToken<'_>]) -> Vec<DuelZone> {
    use crate::lexer::{HeadCategory, Token};

    let mut out = Vec::with_capacity(2);
    let mut i = 0usize;
    while i < sub_toks.len() {
        if sub_toks[i].in_paren {
            i += 1;
            continue;
        }
        if sub_toks[i].is_word("this") {
            // Skip optional modifiers like `"face-up"` / `"linked"` between `"this"` and `"card"`/`"monster"`.
            let mut j = i + 1;
            let mut found_head = false;
            let mut steps = 0usize;
            while j < sub_toks.len() && steps < 3 {
                if sub_toks[j].in_paren {
                    j += 1;
                    continue;
                }
                if matches!(
                    sub_toks[j].tok,
                    Token::HeadCategory(HeadCategory::Card | HeadCategory::Monster)
                ) {
                    found_head = true;
                    j += 1;
                    break;
                }
                if sub_toks[j].is_any_word(&["face-up", "linked", "equipped", "set"])
                    || matches!(sub_toks[j].tok, Token::SubType(_))
                {
                    j += 1;
                    steps += 1;
                    continue;
                }
                break;
            }
            if found_head {
                while j < sub_toks.len()
                    && (sub_toks[j].in_paren || sub_toks[j].tok == Token::Comma)
                {
                    j += 1;
                }
                if j < sub_toks.len() && sub_toks[j].is_any_word(&["and", "or"]) {
                    j += 1;
                    while j < sub_toks.len() {
                        if sub_toks[j].in_paren {
                            j += 1;
                            continue;
                        }
                        if sub_toks[j].is_any_word(&[
                            "cannot",
                            "can't",
                            "is",
                            "are",
                            "unaffected",
                            "neither",
                        ]) || matches!(sub_toks[j].tok, Token::Semicolon | Token::Period)
                        {
                            break;
                        }
                        if let Token::Zone(
                            z @ (DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field),
                        ) = sub_toks[j].tok
                        {
                            push_unique_zone(&mut out, z);
                        }
                        j += 1;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Returns `true` when the protection subject before `cannot`/`can't`/`unaffected` (excluding
/// leading `if`/`while` conditions) explicitly names a Field Spell (`Token::SubType(Field)`
/// immediately followed by `Token::HeadCategory(Spell)`, e.g. `Malefic Stardust Dragon`:
/// `"Face-up Field Spells cannot be destroyed by card effects."`).
fn has_subject_field_spell_tokens(sub_toks: &[crate::lexer::SpannedToken<'_>]) -> bool {
    use crate::lexer::{HeadCategory, SubTypeToken, Token};

    let mut start = 0usize;
    if sub_toks
        .first()
        .is_some_and(|t| !t.in_paren && t.is_any_word(&["if", "while", "when"]))
    {
        if let Some(comma) = sub_toks
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::Comma)
        {
            start = comma + 1;
        }
    }
    let mut prev_field_sub = false;
    for t in &sub_toks[start..] {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&["cannot", "can't", "unaffected"])
            || matches!(t.tok, Token::Semicolon | Token::Period)
        {
            break;
        }
        if prev_field_sub && matches!(t.tok, Token::HeadCategory(HeadCategory::Spell)) {
            return true;
        }
        prev_field_sub = matches!(t.tok, Token::SubType(SubTypeToken::Field));
    }
    false
}

/// When a protection sub-clause begins with a leading non-parenthetical `While ...,` condition
/// clause, extracts protected board zones strictly from the main-clause tail after that comma
/// (via tail `sub.leaves` and non-instrumental `HeadCategory`/`Zone` tokens) so monster/card
/// references inside the `While` condition cannot hijack the protected zone set (e.g.,
/// `Madolche Fresh Sistart`: `"While this card points to a \"Madolche\" monster, \"Madolche\"
/// Spells/Traps you control cannot be destroyed by card effects"`).
/// Returns `true` if at least one concrete zone was extracted from the tail.
fn collect_while_tail_protection_zones(
    sub: &ResolutionSubClause,
    sub_toks: &[crate::lexer::SpannedToken<'_>],
    out: &mut Vec<DuelZone>,
) -> bool {
    use crate::lexer::{HeadCategory, SubTypeToken, Token};

    let Some(first_idx) = sub_toks.iter().position(|t| !t.in_paren) else {
        return false;
    };
    if !sub_toks[first_idx].is_word("while") {
        return false;
    }
    let Some(rel_comma) = sub_toks[first_idx..]
        .iter()
        .position(|t| !t.in_paren && t.tok == Token::Comma)
    else {
        return false;
    };
    let tail_start = first_idx + rel_comma + 1;
    let tail_toks = &sub_toks[tail_start..];
    let Some(first_tail) = tail_toks.iter().find(|t| !t.in_paren) else {
        return false;
    };
    let tail_start_abs = sub.body_span().start + first_tail.span.start;

    let before_len = out.len();
    for leaf in &sub.leaves {
        if leaf.span.start >= tail_start_abs {
            if let EntitySpan::Requirement { query, .. } = &leaf.entity {
                collect_zones_from_query(query, out);
            }
        }
    }

    let mut in_instrumental = false;
    let mut prev_field_sub = false;
    let mut non_paren_iter = tail_toks.iter().filter(|t| !t.in_paren).peekable();
    while let Some(t) = non_paren_iter.next() {
        if matches!(t.tok, Token::Semicolon | Token::Period) {
            break;
        }
        if matches!(t.tok, Token::Comma) {
            in_instrumental = false;
            prev_field_sub = false;
            continue;
        }
        if t.is_any_word(&["with", "by", "from"]) {
            in_instrumental = true;
            prev_field_sub = false;
            continue;
        }
        if in_instrumental {
            prev_field_sub = false;
            continue;
        }
        if matches!(t.tok, Token::SubType(SubTypeToken::Field)) {
            prev_field_sub = true;
            continue;
        }
        let next_is_effect = non_paren_iter
            .peek()
            .is_some_and(|n| n.is_any_word(&["effect", "effects"]));
        if !next_is_effect {
            match t.tok {
                Token::Zone(
                    z @ (DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field),
                ) => push_unique_zone(out, z),
                Token::HeadCategory(
                    HeadCategory::Monster | HeadCategory::Tuner | HeadCategory::NonTuner,
                ) => push_unique_zone(out, DuelZone::MonsterZone),
                Token::HeadCategory(HeadCategory::Spell) => push_unique_zone(
                    out,
                    if prev_field_sub {
                        DuelZone::Field
                    } else {
                        DuelZone::SpellTrapZone
                    },
                ),
                Token::HeadCategory(HeadCategory::Trap | HeadCategory::SpellOrTrap) => {
                    push_unique_zone(out, DuelZone::SpellTrapZone);
                }
                _ => {}
            }
        }
        prev_field_sub = false;
    }

    out.len() > before_len
}

/// Infers candidate protection zones for a card-protection `ResolutionSubClause` strictly from
/// structured IR fields, preventing `AffectedItemClass::AnyCard` on non-Pendulum monsters,
/// auxiliary `ChangeStat` steps, or `Equip` steps from leaking `DuelZone::SpellTrapZone`.
#[allow(clippy::too_many_arguments)]
fn infer_protection_zones(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    sub_toks: &[crate::lexer::SpannedToken<'_>],
    fallback_block_zones: &[DuelZone],
    card_type: Option<CardType>,
    in_pendulum_block: bool,
    is_self_or_equip_prot: bool,
    sub_effective_equip_ctx: bool,
    inherited_self_card_prot: bool,
    is_monster_granted_bullet: bool,
    has_explicit_field_zone_token: bool,
) -> Vec<DuelZone> {
    let non_while_field_zone = has_explicit_field_zone_token
        && (sub.location_semantics.while_presence_zones_mask & duel_zone_mask_bit(DuelZone::Field))
            == 0;
    let concrete_field_mask = duel_zone_mask_bit(DuelZone::MonsterZone)
        | duel_zone_mask_bit(DuelZone::SpellTrapZone)
        | if non_while_field_zone {
            duel_zone_mask_bit(DuelZone::Field)
        } else {
            0
        };
    let explicit_concrete_field_mask = (sub.location_semantics.explicit_prohibition_zones_mask
        | (sub.location_semantics.explicit_source_zones_mask
            & !sub.location_semantics.while_presence_zones_mask))
        & concrete_field_mask;

    // Spell/Trap bullets whose preamble grants or applies effects to a monster on the field
    // (e.g., `Blaze Cannon`, `Forbidden Crown`) anchor their self/subjectless protections on
    // `MonsterZone` rather than the Spell/Trap's own zone (unlike self-preamble Field Spells
    // like `Ancient City - Rainbow Ruins`).
    if is_monster_granted_bullet
        && (sub.is_self_card_protection || inherited_self_card_prot || is_self_or_equip_prot)
        && (explicit_concrete_field_mask
            & (duel_zone_mask_bit(DuelZone::SpellTrapZone) | duel_zone_mask_bit(DuelZone::Field)))
            == 0
    {
        return vec![DuelZone::MonsterZone];
    }

    // Single-monster equip protections (`Max Metalmorph`: `"your opponent cannot target it with
    // monster effects or Spell Cards or effects"`, `Two Toads with One Sting`) always shield the
    // equipped monster in `MonsterZone` — never let instrumental source phrases (`"with Spell Cards"`)
    // leak `DuelZone::SpellTrapZone`.
    if (sub_effective_equip_ctx || sub.is_continuous_equip_subject_rule)
        && (is_self_or_equip_prot
            || sub.is_continuous_equip_subject_rule
            || sub.location_semantics.is_anaphoric_object)
        && (explicit_concrete_field_mask
            & (duel_zone_mask_bit(DuelZone::SpellTrapZone) | duel_zone_mask_bit(DuelZone::Field)))
            == 0
    {
        return vec![DuelZone::MonsterZone];
    }

    let anaphoric_targets_cost_target = sub.location_semantics.is_anaphoric_object
        && sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.targets && c.target_controller != TargetController::SelfCard);

    // Non-equip Spell/Trap self-protections (`"this card cannot be destroyed..."` on Field Spells
    // like `The Most Distant, Deepest Depths` / `The Seal of Orichalcos` or Continuous Spells/Traps
    // like `F.A. Winners`) protect the card in its own Field or Spell/Trap Zone, never MonsterZone.
    let is_non_equip_st_self_card = !is_monster_granted_bullet
        && !sub_effective_equip_ctx
        && !sub.is_continuous_equip_subject_rule
        && !anaphoric_targets_cost_target
        && card_type.is_some_and(|ct| (ct.is_spell() || ct.is_trap()) && !ct.is_monster())
        && (sub.is_self_card_protection
            || inherited_self_card_prot
            || (is_self_or_equip_prot
                && (sub.location_semantics.explicit_from_controller
                    == TargetController::SelfCard
                    || sub.visual_steps.iter().any(|st| st.targets_self))));
    if is_non_equip_st_self_card {
        return vec![
            if card_type.is_some_and(|ct| ct.contains(CardType::FIELD)) {
                DuelZone::Field
            } else {
                DuelZone::SpellTrapZone
            },
        ];
    }

    // Monster self-card protections (outside `[ Pendulum Effect ]` blocks and non-equip contexts)
    // always shield `MonsterZone` (plus any explicitly coordinated subject zone such as
    // `"this card, and any card in your Field Zone"` on `Gravekeeper's Supernaturalist`), preventing
    // instrumental S/T queries (`"Hole" Normal Traps` on Traptrix monsters) or condition Field Zone
    // clauses (`if face-up cards are in both Field Zones` on `Meowseclick`) from hijacking the zone.
    let is_monster_self_card = !in_pendulum_block
        && !sub_effective_equip_ctx
        && !sub.is_continuous_equip_subject_rule
        && !anaphoric_targets_cost_target
        && card_type.is_some_and(|ct| ct.is_monster())
        && (sub.is_self_card_protection
            || inherited_self_card_prot
            || (is_self_or_equip_prot
                && (sub.location_semantics.explicit_from_controller
                    == TargetController::SelfCard
                    || sub.visual_steps.iter().any(|st| st.targets_self))));
    if is_monster_self_card {
        let mut out = vec![DuelZone::MonsterZone];
        for z in coordinated_self_extra_zones(sub_toks) {
            push_unique_zone(&mut out, z);
        }
        return out;
    }

    // Prioritize explicit on-field target zones (`in your Pendulum Zones`,
    // `in your Monster Zones and Pendulum Zones`, `in the Field Zone`) for non-self
    // protections so earlier card-type queries or fallback search-step zones cannot drop or
    // override them (`Pendulum Call`, `Dinoster Power`, `Necroworld Banshee`).
    if !sub.is_self_card_protection
        && !inherited_self_card_prot
        && !sub_effective_equip_ctx
        && !sub.is_continuous_equip_subject_rule
    {
        if explicit_concrete_field_mask != 0 {
            let mut explicit_zones = Vec::with_capacity(3);
            push_unique_zones_from_mask(explicit_concrete_field_mask, false, &mut explicit_zones);
            if !explicit_zones.is_empty() {
                return explicit_zones;
            }
        } else if non_while_field_zone || has_subject_field_spell_tokens(sub_toks) {
            return vec![DuelZone::Field];
        }
    }

    let mut zones = Vec::with_capacity(3);
    let used_while_tail = collect_while_tail_protection_zones(sub, sub_toks, &mut zones);
    if !used_while_tail {
        for q in &sub.queries {
            collect_zones_from_query(q, &mut zones);
        }
        collect_zones_from_leaves(&sub.leaves, &mut zones);
    }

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

    if !used_while_tail {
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
                        st.targets_self || is_self_or_equip_prot,
                        &mut zones,
                    );
                }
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
                        is_self_or_equip_prot,
                        &mut zones,
                    );
                }
            }
        }
    }
    if zones.is_empty()
        && !is_self_or_equip_prot
        && !matches!(
            sub.prohibition_item_class,
            AffectedItemClass::Unspecified | AffectedItemClass::AnyCard
        )
    {
        infer_item_class_zones(sub.prohibition_item_class, &mut zones);
    }
    if zones.is_empty()
        && !sub.is_self_card_protection
        && !inherited_self_card_prot
        && !sub_effective_equip_ctx
    {
        let field_proh_mask =
            sub.location_semantics.explicit_prohibition_zones_mask & concrete_field_mask;
        let field_src_mask = (sub.location_semantics.explicit_source_zones_mask
            & !sub.location_semantics.while_presence_zones_mask)
            & concrete_field_mask;
        if field_proh_mask != 0 {
            push_unique_zones_from_mask(field_proh_mask, false, &mut zones);
        } else if field_src_mask != 0 {
            push_unique_zones_from_mask(field_src_mask, false, &mut zones);
        } else if has_explicit_field_zone_token
            && (sub.location_semantics.while_presence_zones_mask
                & duel_zone_mask_bit(DuelZone::Field))
                == 0
        {
            push_unique_zone(&mut zones, DuelZone::Field);
        }
    }
    if zones.is_empty() && !fallback_block_zones.is_empty() {
        for &z in fallback_block_zones {
            push_unique_zone(&mut zones, z);
        }
    }
    // Plural/field-wide "card(s)" protections on a monster (`Lord of the Heavenly Prison`:
    // "Set cards on the field cannot be destroyed by card effects") protect Monsters, S/Ts, and Field Spells
    // only when no narrower explicit on-field zone (such as Spell & Trap Zone or Field Zone) was already resolved.
    if zones.is_empty()
        && !is_self_or_equip_prot
        && !sub.is_linked_target_protection
        && sub.location_semantics.is_plural_field_group
        && sub.prohibition_item_class == AffectedItemClass::AnyCard
    {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
        push_unique_zone(&mut zones, DuelZone::SpellTrapZone);
        push_unique_zone(&mut zones, DuelZone::Field);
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

/// Infers explicit self-lock zones strictly from the self-lock `ResolutionSubClause` itself,
/// returning an empty `Vec` when the restriction has no concrete zone (e.g., generic
/// "cannot Special Summon monsters, except Cyberse monsters").
fn infer_explicit_self_lock_zones(sub: &ResolutionSubClause) -> Vec<DuelZone> {
    let mut zones = Vec::with_capacity(2);
    if sub.is_banish_prohibition {
        push_unique_zone(&mut zones, DuelZone::Banished);
        return zones;
    }
    push_unique_zones_from_mask(
        sub.location_semantics.explicit_prohibition_zones_mask,
        true,
        &mut zones,
    );
    if !zones.is_empty() {
        return zones;
    }
    if sub.prohibition_item_class != AffectedItemClass::Unspecified {
        infer_item_class_zones(sub.prohibition_item_class, &mut zones);
        if !zones.is_empty() {
            return zones;
        }
    }
    if sub.polarity == ClausePolarity::Prohibition {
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
    }
    infer_negate_scope_zones(sub.passive_negate_scope, &mut zones);
    zones
}

/// Infers self-lock zones strictly from the self-lock `ResolutionSubClause` itself,
/// preventing unrelated cost/condition/sibling-clause zones (such as GY costs or Hand discards)
/// from leaking into the self-lock barrier.
fn infer_self_lock_zones(sub: &ResolutionSubClause) -> Vec<DuelZone> {
    let mut zones = infer_explicit_self_lock_zones(sub);
    if zones.is_empty() {
        push_unique_zone(&mut zones, DuelZone::MonsterZone);
    }
    zones
}

fn resolve_gy_redirect_sides(
    sub: &ResolutionSubClause,
    sub_v: Option<&crate::lexer::ClauseTokenView<'_>>,
) -> &'static [BoardSide] {
    // Battle-partner redirects (`"Monsters destroyed by battle with \"Kozmo\" monsters you control
    // are shuffled into the Deck instead of going to the Graveyard."`) name `"you control"` inside
    // the `"with ..."` battle partner phrase rather than restricting the destroyed monster's side.
    let is_battle_partner_redirect = sub_v.is_some_and(|v| {
        v.has_any_seq(&[
            &["destroyed", "by", "battle", "with"],
            &["by", "battle", "with"],
        ]) && !v.has_any_seq(&[
            &["to", "your", "opponent's", "gy"],
            &["to", "your", "opponent's", "graveyard"],
            &["to", "your", "gy"],
            &["to", "your", "graveyard"],
            &["monsters", "you", "control", "destroyed", "by", "battle"],
            &[
                "monsters",
                "your",
                "opponent",
                "controls",
                "destroyed",
                "by",
                "battle",
            ],
            &["opponent's", "monsters", "destroyed", "by", "battle"],
        ])
    });
    let explicit_ctrl = if is_battle_partner_redirect {
        TargetController::Any
    } else if sub
        .location_semantics
        .explicit_from_controller
        .is_specified()
    {
        sub.location_semantics.explicit_from_controller
    } else if sub.location_semantics.explicit_to_controller.is_specified() {
        sub.location_semantics.explicit_to_controller
    } else if sub_v.is_some_and(|v| {
        v.has_any_seq(&[
            &["monster", "you", "control"],
            &["monsters", "you", "control"],
            &["card", "you", "control"],
            &["cards", "you", "control"],
            &["to", "your", "gy"],
            &["to", "your", "graveyard"],
        ]) && !v.has_any_word(&["opponent", "opponent's"])
    }) {
        TargetController::SelfControl
    } else if !sub.is_floodgate
        && ((!sub.visual_steps.is_empty() && sub.visual_steps.iter().all(|st| st.targets_self))
            || sub_v.is_some_and(|v| {
                v.has_any_seq(&[
                    &["if", "this", "card"],
                    &["if", "this", "face-up", "card"],
                    &["send", "this", "card"],
                    &["sending", "this", "card"],
                    &["banish", "this", "card"],
                ]) && !v.has_any_word(&["opponent", "opponent's"])
                    && !v.has_any_seq(&[
                        &["any", "card"],
                        &["while", "this", "card"],
                        &["while", "this", "face-up", "card"],
                    ])
            }))
    {
        TargetController::SelfCard
    } else {
        TargetController::Any
    };
    match explicit_ctrl {
        TargetController::OpponentControl => &[BoardSide::Opponent],
        TargetController::SelfControl | TargetController::SelfCard => &[BoardSide::Player],
        _ => &[BoardSide::Player, BoardSide::Opponent],
    }
}

fn detect_gy_redirect_dest(
    sub: &ResolutionSubClause,
    sent_in_activated_context: bool,
    sent_is_destruction_replacement: bool,
    sub_v: Option<&crate::lexer::ClauseTokenView<'_>>,
) -> Option<(AuraRedirectDest, &'static [BoardSide])> {
    if sent_is_destruction_replacement && !sub.is_gy_replacement_redirect {
        return None;
    }
    for st in &sub.visual_steps {
        if st.action != ActionKind::Move {
            continue;
        }
        let dest = if (sub.is_floodgate
            || sub.is_gy_replacement_redirect
            || (!sent_in_activated_context
                && sub.location_semantics.has_restricted_sent_from_source))
            && st.move_reason == Some(MoveReason::Banish)
            && st.to_zone == Some(DuelZone::Banished)
        {
            Some(AuraRedirectDest::Banished)
        } else if st.to_zone == Some(DuelZone::Deck)
            && (st.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                || st.move_reason == Some(MoveReason::Return))
            && (sub.is_gy_replacement_redirect || st.from_zones.contains(&DuelZone::GY))
            && (sub.is_floodgate || sub.is_gy_replacement_redirect || !sent_in_activated_context)
        {
            Some(AuraRedirectDest::Deck)
        } else {
            None
        };

        if let Some(d) = dest {
            return Some((d, resolve_gy_redirect_sides(sub, sub_v)));
        }
    }
    if sub.is_gy_replacement_redirect {
        if (sub.location_semantics.explicit_dest_zones_mask
            & duel_zone_mask_bit(DuelZone::Banished))
            != 0
            || sub_v.is_some_and(|v| {
                v.has_any_seq(&[
                    &["is", "banished", "instead"],
                    &["are", "banished", "instead"],
                    &["banished", "instead", "of"],
                ])
            })
        {
            return Some((
                AuraRedirectDest::Banished,
                resolve_gy_redirect_sides(sub, sub_v),
            ));
        }
        if (sub.location_semantics.explicit_dest_zones_mask & duel_zone_mask_bit(DuelZone::Deck))
            != 0
        {
            return Some((
                AuraRedirectDest::Deck,
                resolve_gy_redirect_sides(sub, sub_v),
            ));
        }
    }
    None
}

fn extract_block_self_lock_temp_expiry(raw_block_text: &str) -> Option<DurationExpirySpec> {
    let r_toks = crate::lexer::tokenize_psct(raw_block_text);
    let r_v = crate::lexer::ClauseTokenView::from_tokens_with_parens(&r_toks);
    if r_v.has_any_seq(&[
        &["for", "the", "rest", "of", "this", "duel"],
        &["for", "the", "rest", "of", "the", "duel"],
    ]) {
        None
    } else {
        crate::visualizer::parse_duration_expiry_in_view(
            &r_v,
            ActionKind::ChangeStat,
            SubActionDetail::None,
        )
        .filter(|d| d.is_temporary())
        .or_else(|| {
            r_v.has_any_seq(&[
                &["the", "turn", "you", "activate"],
                &["the", "turn", "you", "activated"],
                &["the", "turn", "you", "special", "summon"],
                &["the", "turn", "you", "normal", "summon"],
                &["the", "turn", "you", "summon"],
                &["the", "turn", "this", "card", "is"],
                &["the", "turn", "this", "effect", "is"],
                &["the", "turn", "it", "is"],
                &["during", "the", "turn", "you", "activate"],
                &["this", "turn"],
                &["for", "the", "rest", "of", "this", "turn"],
                &["for", "the", "rest", "of", "the", "turn"],
            ])
            .then_some(DurationExpirySpec::EndOfCurrentTurn)
        })
    }
}

fn classify_floodgate_kind(sub: &ResolutionSubClause, zones: &[DuelZone]) -> AuraFloodgateKind {
    if sub.is_banish_prohibition {
        return AuraFloodgateKind::BanishLock;
    }
    if zones == [DuelZone::ExtraDeck] && (sub.is_direct_summon_prohibition || sub.is_summon_lock) {
        return AuraFloodgateKind::SummonLock;
    }
    if sub.is_attack_lock && !sub.is_activation_prohibition {
        return AuraFloodgateKind::AttackLock;
    }
    if sub.is_activation_prohibition {
        return AuraFloodgateKind::ActivationLock;
    }
    if sub.is_material_lock && !sub.is_direct_summon_prohibition {
        return AuraFloodgateKind::MaterialLock;
    }
    if sub.is_direct_summon_prohibition {
        return AuraFloodgateKind::SummonLock;
    }
    if sub.passive_negate_scope != NegateScope::None {
        return AuraFloodgateKind::EffectNegate;
    }
    if sub.is_summon_lock {
        return AuraFloodgateKind::SummonLock;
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
            ActionKind::Negate => return AuraFloodgateKind::EffectNegate,
            _ => {}
        }
    }
    if zones.contains(&DuelZone::Banished) || zones.contains(&DuelZone::GY) {
        AuraFloodgateKind::BanishLock
    } else if zones.contains(&DuelZone::ExtraDeck)
        && (sub.is_summon_lock || sub.is_direct_summon_prohibition)
    {
        AuraFloodgateKind::SummonLock
    } else if zones.contains(&DuelZone::SpellTrapZone) && !zones.contains(&DuelZone::MonsterZone) {
        AuraFloodgateKind::ActivationLock
    } else {
        AuraFloodgateKind::GenericFloodgate
    }
}

fn query_contains_named_card(q: &CardQuery) -> bool {
    match q {
        CardQuery::NamedCard(_) => true,
        CardQuery::And(qs) | CardQuery::Or(qs) => qs.iter().any(query_contains_named_card),
        CardQuery::Except(base, _) => query_contains_named_card(base),
        _ => false,
    }
}

/// Resolves whether a card protection clause protects a single card (`SingleCard`), linked
/// Monster Zone slots (`LinkedSlots`), a filtered plural group (`MultiCardGroup`), or an entire
/// zone (`EntireZone`), strictly from AST fields.
fn resolve_protection_scope(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    card_type: Option<CardType>,
    sub_effective_equip_ctx: bool,
    link_markers: Option<LinkMarkers>,
) -> AuraScope {
    if sub.is_linked_target_protection {
        if let Some(markers) = link_markers {
            let mask = linked_mmz_slots_mask(markers);
            if mask != 0 {
                return AuraScope::LinkedSlots(mask);
            }
        }
        return AuraScope::MultiCardGroup;
    }

    if sub.is_self_attack_target_immune || sub.is_self_card_protection {
        return AuraScope::SingleCard;
    }

    if (sub_effective_equip_ctx || sub.is_continuous_equip_subject_rule)
        && (sub.is_continuous_equip_subject_rule
            || sub.location_semantics.is_anaphoric_object
            || !sub.location_semantics.is_plural_field_group)
    {
        return AuraScope::SingleCard;
    }

    let has_plural_group = sub.location_semantics.is_plural_field_group
        || sub.is_each_monster_count_prot
        || (sub.is_attack_target_immune
            && sub.is_field_wide_attack_lock
            && sub.location_semantics.explicit_from_controller != TargetController::SelfCard);
    if has_plural_group {
        let has_group_filter = !sub.queries.is_empty()
            || sub.leaves.iter().any(|l| {
                matches!(
                    l.entity,
                    EntitySpan::Requirement { .. }
                        | EntitySpan::Archetype { .. }
                        | EntitySpan::Card { .. }
                )
            });
        return if has_group_filter {
            AuraScope::MultiCardGroup
        } else {
            AuraScope::EntireZone
        };
    }

    if !sub.is_self_card_protection
        && !sub_effective_equip_ctx
        && sub.location_semantics.explicit_from_controller != TargetController::SelfCard
        && !sub.visual_steps.iter().any(|st| st.targets_self)
        && (sub.queries.iter().any(query_contains_named_card)
            || sub
                .leaves
                .iter()
                .any(|l| matches!(l.entity, EntitySpan::Card { .. })))
    {
        return AuraScope::MultiCardGroup;
    }

    let cost_targets_single = sent.cost_or_target.as_ref().is_some_and(|c| {
        c.targets
            && !c.visual_steps.is_empty()
            && c.visual_steps.iter().all(|st| {
                matches!(
                    st.count,
                    crate::visualizer::CountSpec::Exact(1) | crate::visualizer::CountSpec::UpTo(1)
                )
            })
    });

    if sub.location_semantics.explicit_from_controller == TargetController::SelfCard
        || sub.is_single_target_protection
        || sub.visual_steps.iter().any(|st| st.targets_self)
        || sub_effective_equip_ctx
        || sub.is_continuous_equip_subject_rule
        || cost_targets_single
        || sub.location_semantics.is_anaphoric_object
        || card_type.is_some_and(|ct| ct.is_monster())
    {
        AuraScope::SingleCard
    } else {
        AuraScope::EntireZone
    }
}

/// Resolves whether a self-lock sub-clause restricts a single card (`SingleCard`) vs the player/zone.
fn resolve_self_lock_scope(sub: &ResolutionSubClause) -> AuraScope {
    if sub.location_semantics.explicit_from_controller == TargetController::SelfCard
        || (sub.is_attack_lock
            && !sub.is_field_wide_attack_lock
            && !sub.location_semantics.is_plural_field_group)
        || (sub.location_semantics.is_anaphoric_object
            && !sub.is_summon_lock
            && !sub.location_semantics.is_plural_field_group)
    {
        AuraScope::SingleCard
    } else {
        AuraScope::EntireZone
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

    let is_equip_spell = card_type.is_some_and(|ct| ct.contains(CardType::EQUIP));
    let is_pendulum = card_type.is_some_and(|ct| ct.contains(CardType::PENDULUM));
    let cond_self_on_field_only = sent.condition.as_ref().is_some_and(|c| {
        c.self_on_field
            && !c.self_in_hand
            && !c.self_in_gy
            && !c.self_in_banished
            && !c.is_gy_or_banished_self
            && !(!is_pendulum
                && (c.self_tributed_end_phase_delayed || c.self_destroyed_while_equipped))
            && !(is_equip_spell && sent.is_activated() && c.self_destroyed)
    });
    let cost_has_explicit_off_field_self = sent.cost_or_target.as_ref().is_some_and(|c| {
        c.activates_from_hand_self
            || c.banishes_self_from_gy
            || c.visual_steps
                .iter()
                .any(|st| st.targets_self && st.move_reason == Some(MoveReason::Discard))
    });
    if cond_self_on_field_only && !cost_has_explicit_off_field_self {
        return;
    }

    let is_non_quickplay_spell = card_type
        .is_some_and(|ct| ct.contains(CardType::SPELL) && !ct.contains(CardType::QUICKPLAY));
    let mut cond_has_explicit_self_loc = false;
    if let Some(cond) = &sent.condition {
        if !(cond.is_bullet_label_only && is_spell_or_trap) {
            if cond.self_in_hand && !is_extra_deck {
                push_unique_origin(origins, SelfOriginKind::Hand);
                cond_has_explicit_self_loc = true;
            }
            if cond.self_in_gy
                || (cond.is_gy_or_banished_self && !cond.self_in_banished)
                || (!is_pendulum
                    && (cond.self_tributed_end_phase_delayed || cond.self_destroyed_while_equipped))
                || (is_equip_spell && sent.is_activated() && cond.self_destroyed)
            {
                push_unique_origin(origins, SelfOriginKind::Gy);
                cond_has_explicit_self_loc = true;
            }
            if cond.self_in_banished {
                push_unique_origin(origins, SelfOriginKind::Banished);
                cond_has_explicit_self_loc = true;
            }
        }
    }

    let mut cost_self_dest_mask: u16 = 0;
    if let Some(cost) = &sent.cost_or_target {
        if cost.activates_from_hand_self && !is_extra_deck && !is_non_quickplay_spell {
            push_unique_origin(origins, SelfOriginKind::Hand);
        }
        if cost.banishes_self_from_gy {
            push_unique_origin(origins, SelfOriginKind::Gy);
        }
        for st in &cost.visual_steps {
            if st.targets_self {
                if let Some(dst) = st.to_zone {
                    cost_self_dest_mask |= duel_zone_mask_bit(dst);
                }
                let single_or_disj = st.from_zones.len() == 1 || st.is_disjunctive;
                if (st.move_reason == Some(MoveReason::Discard)
                    || (st.from_zones.contains(&DuelZone::Hand) && single_or_disj))
                    && !is_extra_deck
                {
                    push_unique_origin(origins, SelfOriginKind::Hand);
                }
                if st.from_zones.contains(&DuelZone::GY)
                    && (!st.from_zones.contains(&DuelZone::Field)
                        || st.is_disjunctive
                        || cost.banishes_self_from_gy)
                {
                    push_unique_origin(origins, SelfOriginKind::Gy);
                }
                if st.from_zones.contains(&DuelZone::Banished) && single_or_disj {
                    push_unique_origin(origins, SelfOriginKind::Banished);
                }
            }
        }
    }

    for sub in &sent.resolution.sub_clauses {
        for st in &sub.visual_steps {
            if st.sub_detail == SubActionDetail::ActivateFromHandRule
                && st.targets_self
                && !is_extra_deck
                && !is_non_quickplay_spell
            {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
            if !st.targets_self || st.is_self_summon_drawback {
                continue;
            }
            let is_self_origin_move = st.move_reason == Some(MoveReason::SpecialSummon)
                || (sent.is_destruction_replacement && st.move_reason == Some(MoveReason::Banish))
                || (is_equip_spell
                    && st.move_reason == Some(MoveReason::Equip)
                    && st.from_zones.as_slice() == [DuelZone::GY]);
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
            // If paying the cost moved `this card` into zone Z (e.g. `Union Pilot` returns self
            // from S/T Zone to Hand as cost then Special Summons self from Hand; `Infernoble
            // Knight Astolfo` banishes self from GY as cost then Special Summons this banished
            // card), Z is the post-cost location rather than the card's activation range.
            let allow_hand_from_resolution = !is_extra_deck
                && !(is_spell_or_trap && st.move_reason == Some(MoveReason::SpecialSummon))
                && (cost_self_dest_mask & duel_zone_mask_bit(DuelZone::Hand)) == 0;
            if allow_hand_from_resolution && st.from_zones.contains(&DuelZone::Hand) {
                push_unique_origin(origins, SelfOriginKind::Hand);
            }
            if (cost_self_dest_mask & duel_zone_mask_bit(DuelZone::GY)) == 0
                && st.from_zones.contains(&DuelZone::GY)
            {
                push_unique_origin(origins, SelfOriginKind::Gy);
            }
            if (cost_self_dest_mask & duel_zone_mask_bit(DuelZone::Banished)) == 0
                && st.from_zones.contains(&DuelZone::Banished)
            {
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

fn query_has_category(q: &CardQuery, pred: &impl Fn(CardCategoryFilter) -> bool) -> bool {
    match q {
        CardQuery::Category(cat) => pred(*cat),
        CardQuery::And(items) | CardQuery::Or(items) => {
            items.iter().any(|item| query_has_category(item, pred))
        }
        _ => false,
    }
}

fn classify_hand_activation_rules(
    doc: &CardDocument,
    sent: &ParsedSentence,
    card_type: Option<CardType>,
) -> (bool, bool) {
    let sent_toks = crate::lexer::tokenize_psct(sent.span.slice(&doc.raw_text));
    let sent_v = crate::lexer::ClauseTokenView::from_tokens(&sent_toks);
    let is_dual_spell_trap_text = sent_toks.iter().any(|t| {
        !t.in_paren
            && t.tok == crate::lexer::Token::HeadCategory(crate::lexer::HeadCategory::SpellOrTrap)
    }) || sent_v.has_any_seq(&[
        &["spell", "trap"],
        &["spells", "traps"],
        &["spell", "or", "trap"],
        &["spells", "or", "traps"],
        &["spell", "and", "trap"],
        &["spells", "and", "traps"],
    ]);
    let is_spell_cat = |cat: CardCategoryFilter| {
        matches!(
            cat,
            CardCategoryFilter::Spell
                | CardCategoryFilter::NormalSpell
                | CardCategoryFilter::QuickPlaySpell
                | CardCategoryFilter::ContinuousSpell
                | CardCategoryFilter::EquipSpell
                | CardCategoryFilter::FieldSpell
                | CardCategoryFilter::RitualSpell
        )
    };
    let is_trap_cat = |cat: CardCategoryFilter| {
        matches!(
            cat,
            CardCategoryFilter::Trap
                | CardCategoryFilter::NormalTrap
                | CardCategoryFilter::ContinuousTrap
                | CardCategoryFilter::CounterTrap
        )
    };
    let is_dual_cat = |cat: CardCategoryFilter| matches!(cat, CardCategoryFilter::SpellOrTrap);
    let mut saw_spell_query = sent.is_spell_hand_activation;
    let mut saw_trap_query = false;
    let mut saw_dual_query = is_dual_spell_trap_text;
    let mut inspect_query = |q: &CardQuery| {
        if query_has_category(q, &is_dual_cat) {
            saw_dual_query = true;
        }
        if query_has_category(q, &is_spell_cat) {
            saw_spell_query = true;
        }
        if query_has_category(q, &is_trap_cat) {
            saw_trap_query = true;
        }
    };
    for sc in &sent.resolution.sub_clauses {
        for q in &sc.queries {
            inspect_query(q);
        }
        for leaf in &sc.leaves {
            if let EntitySpan::Requirement { query, .. } = &leaf.entity {
                inspect_query(query);
            }
        }
        for st in &sc.visual_steps {
            if let Some(q) = &st.query {
                inspect_query(q);
            }
        }
    }
    if saw_dual_query || (saw_spell_query && saw_trap_query) {
        return (true, true);
    }
    if saw_spell_query {
        return (true, false);
    }
    let self_spell_rule = !saw_trap_query
        && card_type.is_some_and(|ct| ct.is_spell())
        && sent.resolution.sub_clauses.iter().any(|sc| {
            sc.visual_steps
                .iter()
                .any(|st| st.sub_detail == SubActionDetail::ActivateFromHandRule && st.targets_self)
        });
    if self_spell_rule {
        (true, false)
    } else {
        (false, true)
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
    extract_board_aura_state_with_link_markers(
        doc,
        gist,
        visual_steps,
        card_type,
        active_range,
        None,
    )
}

/// Same as `extract_board_aura_state`, with optional `LinkMarkers` so Link Monsters protecting
/// `"monsters this card points to"` resolve `AuraScope::LinkedSlots(mask)` from their Link Arrows.
pub fn extract_board_aura_state_with_link_markers(
    doc: Option<&CardDocument>,
    gist: Option<&CardGist>,
    visual_steps: &[VisualStep],
    card_type: Option<CardType>,
    active_range: (usize, usize),
    link_markers: Option<LinkMarkers>,
) -> BoardAuraState {
    extract_board_aura_state_for_effect(
        doc,
        gist,
        visual_steps,
        card_type,
        active_range,
        link_markers,
        None,
    )
}

/// Extracts board auras scoped strictly to a selected effect block (`active_effect_span` and/or
/// `active_range`) while always computing whole-card `state.aura_scope_zones` unconditionally for
/// Lua 5.4 oracle parity.
///
/// When both `active_effect_span` is `None` and `active_range.1 == 0`, emits card-wide visual auras
/// (used for whole-card inspection and single-block 0-step cards). When a specific effect is
/// selected, visual auras (`shields`, `locks`, `redirects`, `rule_modifiers`, `origin_beacons`)
/// emit ONLY for the active block, preventing passive/lingering effects from leaking onto unrelated
/// effect tabs.
pub fn extract_board_aura_state_for_effect(
    doc: Option<&CardDocument>,
    gist: Option<&CardGist>,
    visual_steps: &[VisualStep],
    card_type: Option<CardType>,
    active_range: (usize, usize),
    link_markers: Option<LinkMarkers>,
    active_effect_span: Option<Span>,
) -> BoardAuraState {
    extract_board_aura_state_for_effect_with_bullet(
        doc,
        gist,
        visual_steps,
        card_type,
        active_range,
        link_markers,
        active_effect_span,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn extract_board_aura_state_for_effect_with_bullet(
    doc: Option<&CardDocument>,
    gist: Option<&CardGist>,
    visual_steps: &[VisualStep],
    card_type: Option<CardType>,
    active_range: (usize, usize),
    link_markers: Option<LinkMarkers>,
    active_effect_span: Option<Span>,
    active_bullet_idx: Option<usize>,
) -> BoardAuraState {
    let mut state = BoardAuraState::default();
    let has_active_selection = active_effect_span.is_some() || active_range.1 > 0;

    let is_link_card = card_type.is_some_and(|ct| ct.contains(CardType::LINK));
    let active_end = if active_range.1 > 0 && active_range.0 < visual_steps.len() {
        (active_range.0 + active_range.1).min(visual_steps.len())
    } else {
        active_range.0.min(visual_steps.len())
    };
    let active_slice = &visual_steps[active_range.0.min(visual_steps.len())..active_end];
    let active_has_prevent_damage_step = active_slice
        .iter()
        .any(|s| s.sub_detail == SubActionDetail::PreventDamage);
    let active_summons_self_to_emz = active_slice.iter().any(|s| {
        s.targets_self
            && s.to_zone == Some(DuelZone::MonsterZone)
            && (s.summon_mechanic.is_extra_deck_summon()
                || (s.from_zones.contains(&DuelZone::ExtraDeck)
                    && s.move_reason == Some(MoveReason::SpecialSummon)))
    });
    let active_summons_any_to_emz = active_slice.iter().any(|s| {
        s.timing == StepTiming::Resolution
            && s.action == ActionKind::Move
            && s.to_zone == Some(DuelZone::MonsterZone)
            && (s.summon_mechanic.is_extra_deck_summon()
                || (s.from_zones.contains(&DuelZone::ExtraDeck)
                    && s.move_reason == Some(MoveReason::SpecialSummon)))
    });
    let self_aura_anchors_to_emz = is_link_card || active_summons_self_to_emz;

    let mut active_effect_origins: Vec<SelfOriginKind> = Vec::new();
    let mut card_wide_origins: Vec<SelfOriginKind> = Vec::new();

    if card_type.is_some_and(|ct| ct.contains(CardType::GEMINI)) {
        push_unique_zone(&mut state.aura_scope_zones, DuelZone::MonsterZone);
        push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
    }

    if let Some(doc) = doc {
        let mut step_cursor = 0usize;
        // Track an immediately preceding non-activated empty-step selection sentence
        // (e.g. Ojama King / Ground Collapse `"Select 2 Main Monster Zones on the field."`)
        // across consecutive `NumberedEffect` blocks for ZoneLock inheritance.
        let mut prior_empty_selection_ctrl: Option<TargetController> = None;
        let mut prior_empty_selection_count: u8 = 0;
        let mut saw_prior_empty_selection = false;
        let mut card_prior_target_ctrl: Option<TargetController> = None;
        let mut card_zone_sel_ctrl: Option<TargetController> = None;
        let mut card_zone_sel_zones: Vec<DuelZone> = Vec::with_capacity(2);
        let mut prev_sent_established_equip_subject = false;
        let mut card_equips_self = card_type.is_some_and(|ct| ct.contains(CardType::EQUIP));
        let mut card_equips_other = false;
        let mut card_equips_opponent = false;
        let mut monster_card_equips_self = false;
        let mut card_has_any_equip = card_equips_self;
        let mut card_summons_self_as_trap_monster = false;
        for (block, in_pendulum_block) in doc
            .pendulum_blocks
            .iter()
            .map(|b| (b, true))
            .chain(doc.monster_blocks.iter().map(|b| (b, false)))
        {
            match block {
                Block::SummonCondition {
                    span,
                    summons_from_gy_or_banished,
                    has_self_lock,
                    self_lock_zones_mask,
                    visual_steps: blk_steps,
                    ..
                } => {
                    let blk_start = step_cursor;
                    let blk_end = blk_start + blk_steps.len();
                    step_cursor = blk_end;

                    let matches_span = active_effect_span.is_some_and(|sp| sp == *span);
                    let matches_range = active_range.1 > 0
                        && !blk_steps.is_empty()
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;
                    let is_active_block = if active_effect_span.is_some() && active_range.1 == 0 {
                        matches_span
                    } else {
                        matches_span || matches_range
                    };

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
                            if st.from_zones.contains(&DuelZone::Deck)
                                && !card_type.is_some_and(|ct| ct.is_extra_deck())
                            {
                                push_unique_origin(&mut card_wide_origins, SelfOriginKind::Deck);
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::Deck,
                                    );
                                }
                            }
                            if st.from_zones.contains(&DuelZone::ExtraDeck)
                                && card_type.is_some_and(|ct| ct.is_extra_deck())
                            {
                                push_unique_origin(
                                    &mut card_wide_origins,
                                    SelfOriginKind::ExtraDeck,
                                );
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::ExtraDeck,
                                    );
                                }
                            }
                        }
                    }
                    let emit_visual_aura = !has_active_selection || is_active_block;
                    if *has_self_lock {
                        if emit_visual_aura {
                            let sc_locks_before = state.locks.len();
                            let sc_temp_expiry =
                                extract_block_self_lock_temp_expiry(span.slice(&doc.raw_text));
                            let mut lock_zones = Vec::with_capacity(2);
                            push_unique_zones_from_mask(
                                *self_lock_zones_mask,
                                true,
                                &mut lock_zones,
                            );
                            if lock_zones.is_empty() {
                                lock_zones.push(DuelZone::MonsterZone);
                            }
                            for z in lock_zones {
                                upsert_lock(
                                    &mut state.locks,
                                    AuraFloodgateKind::SummonLock,
                                    BoardSide::Player,
                                    z,
                                    true,
                                    0,
                                    AuraScope::EntireZone,
                                );
                            }
                            if let Some(exp) = sc_temp_expiry {
                                for lk in &mut state.locks[sc_locks_before..] {
                                    if lk.duration_expiry.is_none() {
                                        lk.duration_expiry = Some(exp);
                                    }
                                }
                            }
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::ExtraDeck)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::Hand)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                        }
                    }
                }
                Block::InherentSummon {
                    span,
                    summons_from_gy_or_banished,
                    has_self_lock,
                    self_lock_zones_mask,
                    visual_steps: blk_steps,
                    ..
                } => {
                    let blk_start = step_cursor;
                    let blk_end = blk_start + blk_steps.len();
                    step_cursor = blk_end;

                    let matches_span = active_effect_span.is_some_and(|sp| sp == *span);
                    let matches_range = active_range.1 > 0
                        && !blk_steps.is_empty()
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;
                    let is_active_block = if active_effect_span.is_some() && active_range.1 == 0 {
                        matches_span
                    } else {
                        matches_span || matches_range
                    };
                    let emit_visual_aura = !has_active_selection || is_active_block;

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
                            if st.from_zones.contains(&DuelZone::Deck)
                                && !card_type.is_some_and(|ct| ct.is_extra_deck())
                            {
                                push_unique_origin(&mut card_wide_origins, SelfOriginKind::Deck);
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::Deck,
                                    );
                                }
                            }
                            if st.from_zones.contains(&DuelZone::ExtraDeck)
                                && card_type.is_some_and(|ct| ct.is_extra_deck())
                            {
                                push_unique_origin(
                                    &mut card_wide_origins,
                                    SelfOriginKind::ExtraDeck,
                                );
                                if is_active_block {
                                    push_unique_origin(
                                        &mut active_effect_origins,
                                        SelfOriginKind::ExtraDeck,
                                    );
                                }
                            }
                        }
                    }
                    if *has_self_lock {
                        if emit_visual_aura {
                            let inh_locks_before = state.locks.len();
                            let inh_temp_expiry =
                                extract_block_self_lock_temp_expiry(span.slice(&doc.raw_text));
                            let mut lock_zones = Vec::with_capacity(2);
                            push_unique_zones_from_mask(
                                *self_lock_zones_mask,
                                true,
                                &mut lock_zones,
                            );
                            if lock_zones.is_empty() {
                                lock_zones.push(DuelZone::MonsterZone);
                            }
                            for z in lock_zones {
                                upsert_lock(
                                    &mut state.locks,
                                    AuraFloodgateKind::SummonLock,
                                    BoardSide::Player,
                                    z,
                                    true,
                                    0,
                                    AuraScope::EntireZone,
                                );
                            }
                            if let Some(exp) = inh_temp_expiry {
                                for lk in &mut state.locks[inh_locks_before..] {
                                    if lk.duration_expiry.is_none() {
                                        lk.duration_expiry = Some(exp);
                                    }
                                }
                            }
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::ExtraDeck)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::Hand)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                        }
                    }
                }
                Block::RestrictionBlock {
                    span,
                    visual_steps: blk_steps,
                    is_self_lock,
                    self_lock_zones_mask,
                    is_single_card_self_lock,
                    is_attack_restriction,
                    is_material_restriction,
                    self_lock_kind,
                    secondary_self_lock_kind,
                    ..
                } => {
                    let blk_start = step_cursor;
                    let blk_end = blk_start + blk_steps.len();
                    step_cursor = blk_end;
                    let matches_span = active_effect_span.is_some_and(|sp| sp == *span);
                    let matches_range = active_range.1 > 0
                        && !blk_steps.is_empty()
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;
                    let is_active_block = if active_effect_span.is_some() && active_range.1 == 0 {
                        matches_span
                    } else {
                        matches_span || matches_range
                    };
                    let emit_visual_aura = !has_active_selection || is_active_block;
                    if *is_self_lock {
                        if emit_visual_aura {
                            let mut lock_zones = Vec::with_capacity(2);
                            push_unique_zones_from_mask(
                                *self_lock_zones_mask,
                                true,
                                &mut lock_zones,
                            );
                            if lock_zones.is_empty() {
                                lock_zones.push(DuelZone::MonsterZone);
                            }
                            let map_lock_kind = |k: crate::types::SelfLockKind| match k {
                                crate::types::SelfLockKind::AttackOrBattlePhaseLock => {
                                    AuraFloodgateKind::AttackLock
                                }
                                crate::types::SelfLockKind::MaterialLock => {
                                    AuraFloodgateKind::MaterialLock
                                }
                                crate::types::SelfLockKind::ActivationLock => {
                                    AuraFloodgateKind::ActivationLock
                                }
                                crate::types::SelfLockKind::SummonLock => {
                                    AuraFloodgateKind::SummonLock
                                }
                                crate::types::SelfLockKind::DrawLock
                                | crate::types::SelfLockKind::SetLock
                                | crate::types::SelfLockKind::GenericLock => {
                                    AuraFloodgateKind::GenericFloodgate
                                }
                                crate::types::SelfLockKind::None => {
                                    if *is_attack_restriction {
                                        AuraFloodgateKind::AttackLock
                                    } else if *is_material_restriction {
                                        AuraFloodgateKind::MaterialLock
                                    } else {
                                        AuraFloodgateKind::SummonLock
                                    }
                                }
                            };
                            let restr_locks_before = state.locks.len();
                            let restr_temp_expiry =
                                extract_block_self_lock_temp_expiry(span.slice(&doc.raw_text));
                            let kind = map_lock_kind(*self_lock_kind);
                            let scope = if *is_single_card_self_lock {
                                AuraScope::SingleCard
                            } else {
                                AuraScope::EntireZone
                            };
                            for &z in &lock_zones {
                                let on_emz = self_aura_anchors_to_emz
                                    && scope == AuraScope::SingleCard
                                    && z == DuelZone::MonsterZone;
                                upsert_lock_anchored(
                                    &mut state.locks,
                                    kind,
                                    BoardSide::Player,
                                    z,
                                    true,
                                    0,
                                    scope,
                                    on_emz,
                                );
                            }
                            if *secondary_self_lock_kind != crate::types::SelfLockKind::None {
                                let sec_kind = map_lock_kind(*secondary_self_lock_kind);
                                if sec_kind != kind {
                                    let sec_zone = match sec_kind {
                                        AuraFloodgateKind::AttackLock
                                        | AuraFloodgateKind::MaterialLock => DuelZone::MonsterZone,
                                        _ => lock_zones[0],
                                    };
                                    let on_emz = self_aura_anchors_to_emz
                                        && scope == AuraScope::SingleCard
                                        && sec_zone == DuelZone::MonsterZone;
                                    if !state.locks.iter().any(|l| {
                                        l.kind == sec_kind
                                            && l.side == BoardSide::Player
                                            && l.zone == sec_zone
                                            && l.is_self_lock
                                            && l.scope == scope
                                            && l.on_emz == on_emz
                                    }) {
                                        state.locks.push(AuraLockSpec {
                                            kind: sec_kind,
                                            side: BoardSide::Player,
                                            zone: sec_zone,
                                            is_self_lock: true,
                                            locked_slot_count: 0,
                                            scope,
                                            on_emz,
                                            duration_expiry: None,
                                        });
                                    }
                                }
                            }
                            if let Some(exp) = restr_temp_expiry {
                                for lk in &mut state.locks[restr_locks_before..] {
                                    if lk.duration_expiry.is_none() {
                                        lk.duration_expiry = Some(exp);
                                    }
                                }
                            }
                        }
                        if *self_lock_zones_mask != 0 {
                            push_unique_zones_from_mask(
                                *self_lock_zones_mask,
                                false,
                                &mut state.aura_scope_zones,
                            );
                        }
                    } else if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::ExtraDeck)) != 0
                    {
                        push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                    }
                }
                Block::NumberedEffect {
                    span,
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

                    let matches_span = active_effect_span.is_some_and(|sp| sp == *span);
                    let matches_range = active_range.1 > 0
                        && blk_steps > 0
                        && active_range.0 >= blk_start
                        && active_range.0 < blk_end;
                    let is_active_block = if active_effect_span.is_some() && active_range.1 == 0 {
                        matches_span
                    } else {
                        matches_span || matches_range
                    };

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
                                        true,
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

                    let preamble_steps: usize = sentences
                        .iter()
                        .map(count_sentence_visual_steps_local)
                        .sum();
                    let bullets_start = blk_start + preamble_steps;
                    let mut bullet_bounds: Vec<(usize, usize)> = if is_umbrella_negator {
                        Vec::new()
                    } else {
                        Vec::with_capacity(bullets.len())
                    };
                    let mut bullet_cursor = bullets_start;
                    if !is_umbrella_negator {
                        for b in bullets {
                            let b_start = bullet_cursor;
                            let b_steps: usize = b
                                .all_sentences()
                                .map(count_sentence_visual_steps_local)
                                .sum();
                            let b_end = b_start + b_steps;
                            bullet_bounds.push((b_start, b_end));
                            bullet_cursor = b_end;
                        }
                    }
                    let bullets_end = bullet_cursor;
                    let active_in_specific_bullet = is_active_block
                        && active_range.1 > 0
                        && active_range.0 >= bullets_start
                        && active_range.0 < bullets_end;

                    let all_block_sentences = sentences
                        .iter()
                        .map(|s| (s, false, None::<(usize, usize, usize)>))
                        .chain(
                            bullets
                                .iter()
                                .enumerate()
                                .filter(|_| !is_umbrella_negator)
                                .flat_map(|(b_idx, b)| {
                                    let bounds = bullet_bounds
                                        .get(b_idx)
                                        .copied()
                                        .map(|(bs, be)| (b_idx, bs, be));
                                    b.all_sentences().map(move |s| (s, true, bounds))
                                }),
                        )
                        .chain(trailing_sentences.iter().map(|s| (s, false, None)));

                    let card_is_equip = card_type.is_some_and(|ct| ct.contains(CardType::EQUIP));
                    let card_is_continuous_st =
                        card_type.is_some_and(|ct| ct.contains(CardType::CONTINUOUS));
                    let card_is_field_spell =
                        card_type.is_some_and(|ct| ct.contains(CardType::FIELD));
                    let card_can_have_continuous_aura = card_type.is_none_or(|ct| {
                        ct.is_monster()
                            || ct.contains(CardType::CONTINUOUS)
                            || ct.contains(CardType::FIELD)
                            || ct.contains(CardType::EQUIP)
                    });
                    let preamble_is_activated = sentences.iter().any(|s| s.is_activated());
                    let block_grants_continuous_bullets =
                        sentences.iter().any(|s| s.grants_continuous_effect_bullets);
                    let block_grants_monster_effect_bullets = !bullets.is_empty()
                        && !block_grants_continuous_bullets
                        && card_type
                            .is_some_and(|ct| (ct.is_spell() || ct.is_trap()) && !ct.is_monster())
                        && sentences.iter().any(|s| {
                            if s.grants_field_monster_effect_bullets {
                                return true;
                            }
                            let cost_targets_monster = s.cost_or_target.as_ref().is_some_and(|c| {
                                c.targets
                                    && c.target_controller != TargetController::SelfCard
                                    && matches!(
                                        c.target_item_class,
                                        AffectedItemClass::Monster
                                            | AffectedItemClass::MainDeckMonster
                                            | AffectedItemClass::ExtraDeckMonster
                                            | AffectedItemClass::Token
                                    )
                            });
                            if cost_targets_monster {
                                return true;
                            }
                            let s_toks = crate::lexer::tokenize_psct(s.span.slice(&doc.raw_text));
                            let s_v = crate::lexer::ClauseTokenView::from_tokens(&s_toks);
                            let applies_effects_to_target = s_v.has_any_seq(&[
                                &["apply", "these", "effects", "to"],
                                &["apply", "this", "effect", "to"],
                                &["apply", "the", "following", "effects", "to"],
                                &["apply", "the", "following", "effect", "to"],
                                &["gains", "the", "following", "effects"],
                                &["gains", "the", "following", "effect"],
                                &["gains", "these", "effects"],
                                &["gains", "this", "effect"],
                            ]);
                            applies_effects_to_target
                                && !s_v.has_any_seq(&[
                                    &["this", "card", "gains"],
                                    &["this", "card", "gets"],
                                ])
                                && (s_toks.iter().any(|t| {
                                    !t.in_paren
                                        && matches!(
                                            t.tok,
                                            crate::lexer::Token::HeadCategory(
                                                crate::lexer::HeadCategory::Monster
                                            )
                                        )
                                }) || s.resolution.sub_clauses.iter().any(|sc| {
                                    if sc.location_semantics.explicit_from_controller
                                        == TargetController::SelfCard
                                    {
                                        return false;
                                    }
                                    let mut z = Vec::with_capacity(2);
                                    for q in &sc.queries {
                                        collect_zones_from_query(q, &mut z);
                                    }
                                    collect_zones_from_leaves(&sc.leaves, &mut z);
                                    let has_monster = z.contains(&DuelZone::MonsterZone)
                                        || sc.visual_steps.iter().any(|st| {
                                            !st.targets_self
                                                && matches!(
                                                    st.item_class,
                                                    AffectedItemClass::Monster
                                                        | AffectedItemClass::MainDeckMonster
                                                        | AffectedItemClass::ExtraDeckMonster
                                                        | AffectedItemClass::Token
                                                )
                                        });
                                    has_monster
                                        && !z.contains(&DuelZone::SpellTrapZone)
                                        && !z.contains(&DuelZone::Field)
                                }))
                        });
                    let preamble_activates_modal_bullets = !block_grants_continuous_bullets
                        && sentences.iter().any(|s| {
                            s.is_activated()
                                && (s.resolution.is_modal_preamble
                                    || s.cost_or_target
                                        .as_ref()
                                        .is_some_and(|c| c.is_modal_preamble))
                        });
                    let (is_exclusive_modal_bullets, is_sequential_bullets) =
                        classify_bullet_preamble_mode(doc, sentences);
                    let preamble_temp_expiry: Option<DurationExpirySpec> =
                        sentences.iter().find_map(|s| {
                            if s.resolution
                                .sub_clauses
                                .iter()
                                .any(|sc| sc.location_semantics.has_rest_of_duel_duration)
                            {
                                return None;
                            }
                            extract_sentence_rule_temp_expiry(doc, s).or_else(|| {
                                s.resolution.sub_clauses.iter().find_map(|sc| {
                                    let toks = crate::lexer::tokenize_psct(
                                        sc.body_span().slice(&doc.raw_text),
                                    );
                                    let v = crate::lexer::ClauseTokenView::from_tokens_with_parens(
                                        &toks,
                                    );
                                    crate::visualizer::parse_duration_expiry_in_view(
                                        &v,
                                        ActionKind::ChangeStat,
                                        SubActionDetail::None,
                                    )
                                    .filter(|d| d.is_temporary())
                                    .or_else(|| {
                                        sc.location_semantics.has_temporary_duration.then_some(
                                            if sc.location_semantics.has_single_battle_duration {
                                                DurationExpirySpec::SingleBattle
                                            } else {
                                                DurationExpirySpec::EndOfCurrentTurn
                                            },
                                        )
                                    })
                                })
                            })
                        });
                    let preamble_targets = sentences
                        .iter()
                        .any(|s| s.cost_or_target.as_ref().is_some_and(|c| c.targets));
                    let block_grants_material_bullets = sentences.iter().any(|s| {
                        s.grants_material_effect_bullets
                            || s.resolution
                                .sub_clauses
                                .iter()
                                .any(|sc| sc.is_material_granted_effect)
                    });
                    let block_grants_xmaterial_bullets =
                        sentences.iter().any(|s| s.grants_xmaterial_effect_bullets);
                    let block_grants_material_check_bullets =
                        sentences.iter().any(|s| s.grants_material_check_bullets);
                    let block_has_symmetric_bullet_activator = !bullets.is_empty()
                        && sentences.iter().any(|s| {
                            if s.span.end > doc.raw_text.len() {
                                return false;
                            }
                            let toks = crate::lexer::tokenize_psct(s.span.slice(&doc.raw_text));
                            crate::visualizer::has_symmetric_bullet_activator(&toks)
                        });
                    let mut block_saw_activated_sentence = false;
                    let mut block_saw_roll_or_coin = false;
                    let mut block_saw_counter_placement = false;
                    let mut block_is_persistent_target_card = false;
                    let mut block_summons_self_as_trap_monster = card_summons_self_as_trap_monster;
                    let mut block_equips_self = card_equips_self;
                    let mut block_equips_other = card_equips_other;
                    let mut block_grants_equip_bullets = false;
                    let bullet_block_equips_self = bullets.iter().any(|b| {
                        b.all_sentences()
                            .any(|s| s.resolution.sub_clauses.iter().any(|sc| sc.equips_self))
                    });

                    let mut prev_sent_target_ctrl: Option<TargetController> = None;
                    let mut prev_bullet_idx: Option<usize> = None;
                    let mut block_zone_sel_zones: Vec<DuelZone> = Vec::with_capacity(2);
                    let mut block_zone_sel_ctrl: Option<TargetController> = None;
                    let mut block_zone_sel_count: u8 = 0;
                    for (sent, is_bullet_sent, bullet_step_bounds) in all_block_sentences {
                        let cur_bullet_idx = bullet_step_bounds.map(|(idx, _, _)| idx);
                        if cur_bullet_idx != prev_bullet_idx {
                            prev_sent_target_ctrl = None;
                            prev_bullet_idx = cur_bullet_idx;
                        }
                        if let Some(cost) = &sent.cost_or_target {
                            if cost.targets && cost.target_controller.is_specified() {
                                card_prior_target_ctrl = Some(cost.target_controller);
                            }
                            if cost.selected_zone_count > 0 {
                                block_zone_sel_count =
                                    block_zone_sel_count.max(cost.selected_zone_count);
                            }
                            let c_toks =
                                crate::lexer::tokenize_psct(cost.span.slice(&doc.raw_text));
                            let mut c_zones: Vec<DuelZone> = Vec::with_capacity(2);
                            for t in &c_toks {
                                if t.in_paren {
                                    continue;
                                }
                                if let crate::lexer::Token::Zone(
                                    z @ (DuelZone::MonsterZone | DuelZone::SpellTrapZone),
                                ) = t.tok
                                {
                                    push_unique_zone(&mut c_zones, z);
                                }
                            }
                            if !c_zones.is_empty() {
                                block_zone_sel_zones = c_zones;
                                let c_v = crate::lexer::ClauseTokenView::from_tokens(&c_toks);
                                if c_v.has_any_word(&["opponent", "opponent's"]) {
                                    block_zone_sel_ctrl = Some(TargetController::OpponentControl);
                                } else if c_v.has_any_seq(&[
                                    &["your", "main", "monster"],
                                    &["your", "monster"],
                                    &["your", "spell"],
                                    &["your", "unused"],
                                    &["your", "pendulum"],
                                ]) {
                                    block_zone_sel_ctrl = Some(TargetController::SelfControl);
                                } else {
                                    // Unqualified zone selection (`choose 1 unused Main Monster Zone
                                    // or Spell & Trap Zone` on `Number 57`, `Zany Zebra`) can pick
                                    // either player's field — never inherit `SelfCard`/`SelfControl`
                                    // from an earlier `detach 1 material from this card` cost.
                                    block_zone_sel_ctrl = Some(TargetController::AllOnField);
                                }
                                card_zone_sel_ctrl = block_zone_sel_ctrl;
                                card_zone_sel_zones = block_zone_sel_zones.clone();
                            }
                        }
                        let aura_scope_len_before = state.aura_scope_zones.len();
                        let suppress_aura_scope_zones = is_bullet_sent
                            && (block_grants_material_bullets
                                || block_grants_material_check_bullets)
                            && sent.resolution.sub_clauses.iter().all(|sc| {
                                sc.visual_steps.iter().all(|st| st.targets_self)
                                    || sc.location_semantics.explicit_from_controller
                                        == TargetController::SelfCard
                                    || (!sc.location_semantics.is_plural_field_group
                                        && sc.location_semantics.explicit_from_controller
                                            == TargetController::Any
                                        && !sc.is_floodgate
                                        && !sc.is_self_lock)
                            });
                        if sent.grants_field_monster_effect_bullets && card_can_have_continuous_aura
                        {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::MonsterZone);
                        }
                        if let Some(cost) = &sent.cost_or_target {
                            let paren_non_field = cost.paren_self_lock_zones_mask
                                & !(duel_zone_mask_bit(DuelZone::Field)
                                    | duel_zone_mask_bit(DuelZone::MonsterZone)
                                    | duel_zone_mask_bit(DuelZone::SpellTrapZone));
                            if paren_non_field != 0 {
                                push_unique_zones_from_mask(
                                    paren_non_field,
                                    false,
                                    &mut state.aura_scope_zones,
                                );
                            }
                            if cost.has_field_lock {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                        }
                        let sent_equips_self = sent.resolution.sub_clauses.iter().any(|s| {
                            s.equips_self
                                || s.visual_steps.iter().any(|st| {
                                    st.move_reason == Some(MoveReason::Equip)
                                        && (st.targets_self
                                            || st.from_controller == TargetController::SelfCard
                                            || s.location_semantics.explicit_from_controller
                                                == TargetController::SelfCard)
                                })
                        });
                        let sent_equips_any = sent.resolution.sub_clauses.iter().any(|s| {
                            s.visual_steps
                                .iter()
                                .any(|st| st.move_reason == Some(MoveReason::Equip))
                        });
                        let sent_has_while_equipped = sent
                            .resolution
                            .sub_clauses
                            .iter()
                            .any(|s| s.location_semantics.is_while_equipped_condition);
                        let effective_equip_ctx = block_equips_self
                            || (is_bullet_sent && block_grants_equip_bullets)
                            || ((card_equips_self
                                || card_equips_other
                                || monster_card_equips_self)
                                && sent_has_while_equipped);
                        let sent_has_active_move = !sent.is_destruction_replacement
                            && sent
                                .resolution
                                .sub_clauses
                                .iter()
                                .filter(|s| {
                                    !s.is_floodgate
                                        && matches!(
                                            s.polarity,
                                            ClausePolarity::ActiveAction
                                                | ClausePolarity::SelfSummonDrawback
                                        )
                                })
                                .flat_map(|s| s.visual_steps.iter())
                                .any(|st| {
                                    st.action == ActionKind::Move
                                        && st.move_reason != Some(MoveReason::Excavate)
                                });
                        let sent_is_persistent_target_activation = (card_is_continuous_st
                            || card_is_equip)
                            && sent.condition.is_none()
                            && sent.cost_or_target.as_ref().is_some_and(|c| {
                                (c.targets || card_is_equip) && !c.starts_with_you_can
                            })
                            && !sent_has_active_move;
                        if sent_is_persistent_target_activation {
                            block_is_persistent_target_card = true;
                        }
                        let sent_is_continuous_counter_stat = !sent.is_activated()
                            && card_can_have_continuous_aura
                            && !sent_has_active_move
                            && sent.resolution.sub_clauses.iter().any(|s| {
                                !s.references_prior_effect
                                    && !s.location_semantics.has_temporary_duration
                                    && s.visual_steps.iter().any(|st| {
                                        st.action == ActionKind::ChangeStat
                                            && !st.is_summon_time_stat_setter
                                            && (st.targets_self
                                                || (block_saw_counter_placement
                                                    && st.sub_detail == SubActionDetail::StatGain))
                                    })
                            });
                        let sent_is_trap_monster_dynamic_scaling =
                            block_summons_self_as_trap_monster
                                && sent.resolution.sub_clauses.iter().any(|s| {
                                    s.is_dynamic_stat_scaling
                                        && !s.location_semantics.has_temporary_duration
                                });
                        let sent_is_activated_continuation = block_saw_activated_sentence
                            && !effective_equip_ctx
                            && !(is_bullet_sent
                                && (block_grants_continuous_bullets
                                    || block_grants_xmaterial_bullets))
                            && !block_is_persistent_target_card
                            && !sent_is_continuous_counter_stat
                            && !sent_is_trap_monster_dynamic_scaling
                            && (block_saw_roll_or_coin
                                || !card_can_have_continuous_aura
                                || sent
                                    .resolution
                                    .sub_clauses
                                    .first()
                                    .is_some_and(|s| s.is_continuation_if_you_do)
                                || sent.resolution.sub_clauses.iter().any(|s| {
                                    s.references_prior_effect
                                        && !s.is_floodgate
                                        && !s.is_self_lock
                                        && !((card_is_continuous_st || card_is_field_spell)
                                            && s.location_semantics.is_plural_field_group)
                                })
                                || sent.resolution.sub_clauses.first().is_some_and(|s| {
                                    s.location_semantics.has_temporary_duration
                                        && s.location_semantics.while_presence_zones_mask == 0
                                })
                                || sent.resolution.sub_clauses.iter().all(|s| {
                                    s.location_semantics.has_temporary_duration
                                        || ((s.location_semantics.is_anaphoric_object
                                            || (!s.visual_steps.is_empty()
                                                && s.visual_steps
                                                    .iter()
                                                    .all(|st| st.is_anaphoric))
                                            || (s.location_semantics.while_presence_zones_mask
                                                & duel_zone_mask_bit(DuelZone::Banished))
                                                != 0)
                                            && !s.location_semantics.has_event_trigger_if_prefix
                                            && !((card_is_continuous_st || card_is_field_spell)
                                                && s.location_semantics.is_plural_field_group)
                                            && !s.visual_steps.iter().any(|st| {
                                                st.sub_detail == SubActionDetail::DoubleBattleDamage
                                            }))
                                }));
                        let sent_in_activated_context = (sent.is_activated()
                            && !sent_is_persistent_target_activation)
                            || (is_bullet_sent
                                && preamble_is_activated
                                && block_saw_roll_or_coin
                                && !block_grants_continuous_bullets)
                            || (is_bullet_sent
                                && !block_grants_continuous_bullets
                                && !block_grants_xmaterial_bullets
                                && ((preamble_activates_modal_bullets
                                    && !block_grants_equip_bullets
                                    && (!block_equips_self || !bullet_block_equips_self))
                                    || (preamble_is_activated && !effective_equip_ctx)))
                            || sent_is_activated_continuation
                            || (!card_can_have_continuous_aura
                                && !effective_equip_ctx
                                && !sent_is_trap_monster_dynamic_scaling
                                && !(is_bullet_sent
                                    && (block_grants_continuous_bullets
                                        || block_grants_xmaterial_bullets)));
                        if sent.is_activated() {
                            block_saw_activated_sentence = true;
                            if sent.resolution.sub_clauses.iter().any(|sc| {
                                sc.visual_steps
                                    .iter()
                                    .any(|st| st.action == ActionKind::RollOrCoin)
                            }) {
                                block_saw_roll_or_coin = true;
                            }
                            if sent.resolution.sub_clauses.iter().any(|sc| {
                                sc.visual_steps
                                    .iter()
                                    .any(|st| st.sub_detail == SubActionDetail::PlaceCounter)
                            }) {
                                block_saw_counter_placement = true;
                            }
                        }
                        if card_type.is_some_and(|ct| ct.is_trap())
                            && sent.resolution.sub_clauses.iter().any(|s| {
                                s.visual_steps.iter().any(|st| {
                                    st.move_reason == Some(MoveReason::SpecialSummon)
                                        && st.targets_self
                                })
                            })
                        {
                            block_summons_self_as_trap_monster = true;
                            card_summons_self_as_trap_monster = true;
                        }
                        let sent_is_equip_only_restriction = card_is_equip
                            && sent.cost_or_target.is_none()
                            && sent.resolution.sub_clauses.iter().any(|sc| {
                                let sc_toks = crate::lexer::tokenize_psct(
                                    sc.body_span().slice(&doc.raw_text),
                                );
                                let sc_v = crate::lexer::ClauseTokenView::from_tokens(&sc_toks);
                                sc_v.has_seq(&["equip", "only", "to"])
                            });
                        if sent_is_equip_only_restriction {
                            let equips_opp = sent.resolution.sub_clauses.iter().any(|sc| {
                                sc.location_semantics.explicit_to_controller
                                    == TargetController::OpponentControl
                                    || sc.location_semantics.explicit_from_controller
                                        == TargetController::OpponentControl
                            });
                            if equips_opp {
                                card_equips_opponent = true;
                            }
                        } else if sent_equips_self {
                            if let Some(equip_idx) = sent
                                .resolution
                                .sub_clauses
                                .iter()
                                .position(|sc| sc.equips_self)
                            {
                                let equip_sc = &sent.resolution.sub_clauses[equip_idx];
                                let cost_targets_opp =
                                    sent.cost_or_target.as_ref().is_some_and(|c| {
                                        c.targets
                                            && c.target_controller
                                                == TargetController::OpponentControl
                                    });
                                let equip_sc_opp =
                                    equip_sc.location_semantics.explicit_to_controller
                                        == TargetController::OpponentControl
                                        || equip_sc.location_semantics.explicit_from_controller
                                            == TargetController::OpponentControl;
                                // Only inspect the immediately preceding sub-clause when `equip_sc`
                                // equips anaphorically (`"equip it with this card"`), never later
                                // `"then ..."` sub-clauses (`Mikanko Fire Dance`).
                                let prev_sc_opp = equip_idx > 0
                                    && equip_sc.location_semantics.is_anaphoric_object
                                    && {
                                        let prev = &sent.resolution.sub_clauses[equip_idx - 1];
                                        prev.location_semantics.explicit_to_controller
                                            == TargetController::OpponentControl
                                            || (prev.location_semantics.explicit_from_controller
                                                == TargetController::OpponentControl
                                                && prev.location_semantics.explicit_to_controller
                                                    != TargetController::SelfControl)
                                    };
                                if cost_targets_opp || equip_sc_opp || prev_sc_opp {
                                    card_equips_opponent = true;
                                }
                            }
                        }
                        if sent_equips_self {
                            block_equips_self = true;
                            card_has_any_equip = true;
                            if card_type.is_some_and(|ct| ct.is_trap() || ct.is_spell()) {
                                card_equips_self = true;
                            } else {
                                monster_card_equips_self = true;
                            }
                        } else if sent_equips_any && !block_summons_self_as_trap_monster {
                            block_equips_other = true;
                            card_has_any_equip = true;
                            if card_type.is_some_and(|ct| ct.is_trap() || ct.is_spell()) {
                                card_equips_other = true;
                            }
                        }
                        if !is_bullet_sent && !bullets.is_empty() && sent_equips_any {
                            block_grants_equip_bullets = true;
                        }
                        collect_sentence_origins(sent, card_type, &mut card_wide_origins);
                        if is_active_block {
                            collect_sentence_origins(sent, card_type, &mut active_effect_origins);
                        }

                        let active_on_shared_preamble = is_active_block
                            && !block_grants_continuous_bullets
                            && !is_sequential_bullets
                            && active_range.1 > 0
                            && active_range.0 < bullets_start
                            && bullets_end > bullets_start;
                        let bullet_visual_allowed = match bullet_step_bounds {
                            Some((b_idx, b_start, b_end)) if is_active_block => {
                                if let Some(sel_b_idx) = active_bullet_idx {
                                    if b_idx != sel_b_idx {
                                        false
                                    } else if active_on_shared_preamble {
                                        // Allow a selected 0-step passive modal bullet (e.g. Dragonroid Option 2)
                                        // to render alongside its shared preamble cost step, while suppressing
                                        // step-bearing bullets while still on the preamble step.
                                        b_start == b_end
                                    } else {
                                        true
                                    }
                                } else if active_on_shared_preamble {
                                    false
                                } else if active_in_specific_bullet && is_exclusive_modal_bullets {
                                    if b_start == b_end {
                                        false
                                    } else {
                                        active_range.0 >= b_start && active_range.0 < b_end
                                    }
                                } else {
                                    true
                                }
                            }
                            _ => true,
                        };
                        let emit_visual_aura =
                            (!has_active_selection || is_active_block) && bullet_visual_allowed;
                        let emit_tab_scoped_rule =
                            (!has_active_selection || is_active_block) && bullet_visual_allowed;

                        if emit_visual_aura {
                            if let Some(cost) = &sent.cost_or_target {
                                if cost.paren_self_lock_zones_mask != 0 || cost.has_field_lock {
                                    let cost_toks =
                                        crate::lexer::tokenize_psct(cost.span.slice(&doc.raw_text));
                                    let cost_v =
                                        crate::lexer::ClauseTokenView::from_tokens_with_parens(
                                            &cost_toks,
                                        );
                                    let cost_lock_kind = if cost_v.has_any_seq(&[
                                        &["special", "summon"],
                                        &["normal", "summon"],
                                    ]) || cost_v.has_word("summon")
                                    {
                                        AuraFloodgateKind::SummonLock
                                    } else if cost_v.has_any_seq(&[
                                        &["declare", "attacks"],
                                        &["declare", "an", "attack"],
                                        &["cannot", "attack"],
                                    ]) {
                                        AuraFloodgateKind::AttackLock
                                    } else if cost_v.has_word("activate") {
                                        AuraFloodgateKind::ActivationLock
                                    } else {
                                        AuraFloodgateKind::GenericFloodgate
                                    };
                                    let cost_temp_expiry = if cost_v.has_any_seq(&[
                                        &["for", "the", "rest", "of", "this", "duel"],
                                        &["for", "the", "rest", "of", "the", "duel"],
                                    ]) {
                                        None
                                    } else {
                                        crate::visualizer::parse_duration_expiry_in_view(
                                            &cost_v,
                                            ActionKind::ChangeStat,
                                            SubActionDetail::None,
                                        )
                                        .filter(|d| d.is_temporary())
                                        .or_else(|| {
                                            cost_v
                                                .has_any_seq(&[
                                                    &["this", "turn"],
                                                    &["for", "the", "rest", "of", "this", "turn"],
                                                    &["for", "the", "rest", "of", "the", "turn"],
                                                    &["the", "turn", "you", "activate"],
                                                ])
                                                .then_some(DurationExpirySpec::EndOfCurrentTurn)
                                        })
                                    };
                                    let mut cost_lock_zones: Vec<DuelZone> = Vec::with_capacity(2);
                                    if cost.paren_self_lock_zones_mask != 0 {
                                        push_unique_zones_from_mask(
                                            cost.paren_self_lock_zones_mask,
                                            true,
                                            &mut cost_lock_zones,
                                        );
                                    }
                                    if cost.has_field_lock || cost_lock_zones.is_empty() {
                                        push_unique_zone(
                                            &mut cost_lock_zones,
                                            DuelZone::MonsterZone,
                                        );
                                    }
                                    let locks_before = state.locks.len();
                                    for z in cost_lock_zones {
                                        upsert_lock_anchored(
                                            &mut state.locks,
                                            cost_lock_kind,
                                            BoardSide::Player,
                                            z,
                                            true,
                                            0,
                                            AuraScope::EntireZone,
                                            false,
                                        );
                                    }
                                    if let Some(exp) = cost_temp_expiry {
                                        for lk in &mut state.locks[locks_before..] {
                                            if lk.duration_expiry.is_none() {
                                                lk.duration_expiry = Some(exp);
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        let sent_rule_temp_expiry = extract_sentence_rule_temp_expiry(doc, sent)
                            .or(if is_bullet_sent {
                                preamble_temp_expiry
                            } else {
                                None
                            });
                        if sent.is_trap_hand_activation {
                            if emit_tab_scoped_rule {
                                let (emit_spell, emit_trap) =
                                    classify_hand_activation_rules(doc, sent, card_type);
                                if emit_spell {
                                    state.push_rule_modifier_with_expiry(
                                        AuraRuleModifierKind::SpellFromHand,
                                        sent_rule_temp_expiry,
                                    );
                                }
                                if emit_trap {
                                    state.push_rule_modifier_with_expiry(
                                        AuraRuleModifierKind::TrapFromHand,
                                        sent_rule_temp_expiry,
                                    );
                                }
                            }
                            if !sent.is_activated()
                                && card_type.is_some_and(|ct| {
                                    ct.is_monster()
                                        || ct.contains(CardType::CONTINUOUS)
                                        || ct.contains(CardType::FIELD)
                                })
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                            }
                        }
                        if sent.is_trap_set_turn_activation || sent.grants_set_turn_trap_activation
                        {
                            if emit_tab_scoped_rule {
                                state.push_rule_modifier_with_expiry(
                                    AuraRuleModifierKind::TrapSetTurn,
                                    sent_rule_temp_expiry,
                                );
                            }
                            if sent.grants_set_turn_trap_activation
                                && !sent.is_anaphoric_set_turn_grant
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::SpellTrapZone,
                                );
                            }
                        }

                        if sent.is_destruction_replacement {
                            let mut rep_zones: Vec<DuelZone> = Vec::with_capacity(2);
                            // Extract protected zones, scope, and controller sides strictly from the
                            // `"If/When ... would be destroyed"` protasis BEFORE `"would be destroyed"`,
                            // so leading `"While ... in your Pendulum Zone,"` conditions and trailing
                            // replacement actions never hijack the protected zone set.
                            let mut found_would_protasis = false;
                            let mut protasis_is_field_group = false;
                            let mut protasis_is_self_or_equip = false;
                            let mut protasis_is_symmetric_field = false;
                            let mut scan_rep_protasis =
                                |toks: &[crate::lexer::SpannedToken<'_>],
                                 leaves: &[AnnotatedSpan],
                                 base_offset: usize| {
                                    let Some((protasis_start, would_idx)) =
                                        crate::parser::slice_destruction_replacement_protasis(toks)
                                    else {
                                        return;
                                    };
                                    found_would_protasis = true;
                                    let protasis = &toks[protasis_start..would_idx];
                                    let protasis_start_abs =
                                        base_offset + toks[protasis_start].span.start;
                                    let protasis_end_abs = base_offset + toks[would_idx].span.start;
                                    if crate::parser::destruction_replacement_protasis_is_self_or_equip(
                                        protasis,
                                    ) {
                                        protasis_is_self_or_equip = true;
                                    } else if crate::parser::destruction_replacement_protasis_is_field_group(
                                        protasis,
                                    ) {
                                        protasis_is_field_group = true;
                                    }
                                    // 1. Explicit on-field zone tokens in the protasis (`in your Spell & Trap Zone`, etc.)
                                    let mut had_explicit_zone = false;
                                    for t in protasis {
                                        if t.in_paren {
                                            continue;
                                        }
                                        if let crate::lexer::Token::Zone(
                                            z @ (DuelZone::MonsterZone
                                            | DuelZone::SpellTrapZone
                                            | DuelZone::Field),
                                        ) = t.tok
                                        {
                                            push_unique_zone(&mut rep_zones, z);
                                            had_explicit_zone = true;
                                        }
                                    }
                                    let pv = crate::lexer::ClauseTokenView::from_tokens(protasis);
                                    let has_player_ctrl = pv.has_seq(&["you", "control"])
                                        || (pv.has_word("your")
                                            && !pv.has_any_word(&["opponent", "opponent's"]));
                                    let has_opp_ctrl = pv.has_any_word(&["opponent", "opponent's"]);
                                    if (pv.has_seq(&["on", "the", "field"]) || had_explicit_zone)
                                        && !has_player_ctrl
                                        && !has_opp_ctrl
                                    {
                                        protasis_is_symmetric_field = true;
                                    }
                                    if !had_explicit_zone {
                                        // 2. Leaves strictly within the sliced protasis span
                                        for leaf in leaves {
                                            if leaf.span.start >= protasis_start_abs
                                                && leaf.span.end <= protasis_end_abs
                                            {
                                                collect_zones_from_leaves(
                                                    std::slice::from_ref(leaf),
                                                    &mut rep_zones,
                                                );
                                            }
                                        }
                                        // Distinguish `Pendulum Monster Card(s)` (Monster Zone +
                                        // Pendulum Zone) from `Pendulum Monster` (Monster Zone only).
                                        let mut saw_pendulum = false;
                                        let mut saw_pendulum_monster = false;
                                        for t in protasis {
                                            if t.in_paren {
                                                continue;
                                            }
                                            if matches!(
                                                t.tok,
                                                crate::lexer::Token::SubType(
                                                    crate::lexer::SubTypeToken::Pendulum
                                                )
                                            ) {
                                                saw_pendulum = true;
                                                saw_pendulum_monster = false;
                                                continue;
                                            }
                                            if saw_pendulum
                                                && matches!(
                                                    t.tok,
                                                    crate::lexer::Token::HeadCategory(
                                                        crate::lexer::HeadCategory::Monster
                                                    )
                                                )
                                            {
                                                let has_card_tail = t
                                                    .slice
                                                    .split_ascii_whitespace()
                                                    .nth(1)
                                                    .is_some_and(|w| {
                                                        crate::lexer::word_matches(w, "card")
                                                            || crate::lexer::word_matches(
                                                                w, "cards",
                                                            )
                                                    });
                                                if has_card_tail {
                                                    push_unique_zone(
                                                        &mut rep_zones,
                                                        DuelZone::MonsterZone,
                                                    );
                                                    push_unique_zone(
                                                        &mut rep_zones,
                                                        DuelZone::SpellTrapZone,
                                                    );
                                                    saw_pendulum = false;
                                                    saw_pendulum_monster = false;
                                                    continue;
                                                }
                                                saw_pendulum_monster = true;
                                                saw_pendulum = false;
                                                continue;
                                            }
                                            if saw_pendulum_monster
                                                && matches!(
                                                    t.tok,
                                                    crate::lexer::Token::HeadCategory(
                                                        crate::lexer::HeadCategory::Card
                                                    )
                                                )
                                            {
                                                push_unique_zone(
                                                    &mut rep_zones,
                                                    DuelZone::MonsterZone,
                                                );
                                                push_unique_zone(
                                                    &mut rep_zones,
                                                    DuelZone::SpellTrapZone,
                                                );
                                            }
                                            saw_pendulum = false;
                                            saw_pendulum_monster = false;
                                        }
                                    }
                                    if rep_zones.is_empty() {
                                        // 3. Explicit card-category head tokens in the protasis
                                        //    (generic `"card(s)"` leaves `rep_zones` empty for 3-zone expansion).
                                        let mut saw_field_subtype = false;
                                        for t in protasis {
                                            if t.in_paren {
                                                continue;
                                            }
                                            if matches!(
                                                t.tok,
                                                crate::lexer::Token::SubType(
                                                    crate::lexer::SubTypeToken::Field
                                                )
                                            ) {
                                                saw_field_subtype = true;
                                                continue;
                                            }
                                            match t.tok {
                                                crate::lexer::Token::HeadCategory(
                                                    crate::lexer::HeadCategory::Monster
                                                    | crate::lexer::HeadCategory::Tuner
                                                    | crate::lexer::HeadCategory::NonTuner,
                                                ) => push_unique_zone(
                                                    &mut rep_zones,
                                                    DuelZone::MonsterZone,
                                                ),
                                                crate::lexer::Token::HeadCategory(
                                                    crate::lexer::HeadCategory::Spell,
                                                ) => {
                                                    push_unique_zone(
                                                        &mut rep_zones,
                                                        if saw_field_subtype {
                                                            DuelZone::Field
                                                        } else {
                                                            DuelZone::SpellTrapZone
                                                        },
                                                    );
                                                }
                                                crate::lexer::Token::HeadCategory(
                                                    crate::lexer::HeadCategory::Trap
                                                    | crate::lexer::HeadCategory::SpellOrTrap,
                                                ) => {
                                                    push_unique_zone(
                                                        &mut rep_zones,
                                                        DuelZone::SpellTrapZone,
                                                    );
                                                }
                                                _ => {}
                                            }
                                            saw_field_subtype = false;
                                        }
                                    }
                                };
                            if let Some(cond) = &sent.condition {
                                let cond_toks =
                                    crate::lexer::tokenize_psct(cond.span.slice(&doc.raw_text));
                                scan_rep_protasis(&cond_toks, &cond.leaves, cond.span.start);
                            }
                            for sub in &sent.resolution.sub_clauses {
                                let span = sub.body_span();
                                let sc_toks =
                                    crate::lexer::tokenize_psct(span.slice(&doc.raw_text));
                                scan_rep_protasis(&sc_toks, &sub.leaves, span.start);
                            }
                            let is_field_group_rep = protasis_is_field_group
                                || (!protasis_is_self_or_equip
                                    && sent.resolution.sub_clauses.iter().any(|sc| {
                                        sc.is_field_group_destruction_replacement
                                            || sc.location_semantics.is_plural_field_group
                                    }));
                            let is_self_or_equip_rep = !is_field_group_rep
                                && (protasis_is_self_or_equip
                                    || effective_equip_ctx
                                    || sent
                                        .condition
                                        .as_ref()
                                        .is_some_and(|c| c.self_on_field || c.self_destroyed)
                                    || sent.resolution.sub_clauses.iter().any(|sc| {
                                        sc.is_self_card_protection
                                            || sc.location_semantics.explicit_from_controller
                                                == TargetController::SelfCard
                                            || sc.visual_steps.iter().any(|st| st.targets_self)
                                    }));
                            let rep_scope = if is_field_group_rep {
                                AuraScope::MultiCardGroup
                            } else {
                                AuraScope::SingleCard
                            };
                            let rep_sides: &[BoardSide] =
                                if !is_self_or_equip_rep && protasis_is_symmetric_field {
                                    &[BoardSide::Player, BoardSide::Opponent]
                                } else {
                                    &[BoardSide::Player]
                                };
                            if !found_would_protasis {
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
                                            is_self_or_equip_rep,
                                            &mut rep_zones,
                                        );
                                    }
                                }
                            }
                            // Multi-card destruction replacements protecting `"card(s) you control"`
                            // (`Dingirsu`, `Hugin`) shield Monsters, Spells/Traps, and Field Spells
                            // when no narrower category query restricts them to a single card type.
                            if is_field_group_rep && rep_zones.is_empty() {
                                push_unique_zone(&mut rep_zones, DuelZone::MonsterZone);
                                push_unique_zone(&mut rep_zones, DuelZone::SpellTrapZone);
                                push_unique_zone(&mut rep_zones, DuelZone::Field);
                            }
                            // Destruction replacement only shields on-field cards (never GY/Hand/Deck/Banished),
                            // normalizing Extra Deck monster filters (Fusion/Synchro/Xyz/Link) to MonsterZone.
                            let rep_zones = normalize_protection_zones(rep_zones, card_type, false);
                            let is_counter_destruction_replacement = !sent_in_activated_context
                                && !card_type.is_some_and(|ct| ct.contains(CardType::UNION))
                                && sent.resolution.sub_clauses.iter().any(|sc| {
                                    sc.visual_steps
                                        .iter()
                                        .any(|st| st.action == ActionKind::CounterAction)
                                })
                                && !sent.resolution.sub_clauses.iter().any(|sc| {
                                    sc.visual_steps
                                        .iter()
                                        .any(|st| st.action == ActionKind::Move)
                                });
                            if (effective_equip_ctx
                                && !sent_in_activated_context
                                && !card_type.is_some_and(|ct| ct.contains(CardType::UNION)))
                                || is_counter_destruction_replacement
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if emit_visual_aura {
                                let rep_shields_before = state.shields.len();
                                let rep_temp_expiry = sent_rule_temp_expiry.or_else(|| {
                                    sent.resolution.sub_clauses.iter().find_map(|sub| {
                                        if sub.location_semantics.has_rest_of_duel_duration {
                                            return None;
                                        }
                                        sub.location_semantics.has_temporary_duration.then_some(
                                            if sub.location_semantics.has_single_battle_duration {
                                                DurationExpirySpec::SingleBattle
                                            } else {
                                                DurationExpirySpec::EndOfCurrentTurn
                                            },
                                        )
                                    })
                                });
                                for &side in rep_sides {
                                    for &z in &rep_zones {
                                        let on_emz = side == BoardSide::Player
                                            && self_aura_anchors_to_emz
                                            && rep_scope == AuraScope::SingleCard
                                            && is_self_or_equip_rep
                                            && !effective_equip_ctx
                                            && z == DuelZone::MonsterZone;
                                        upsert_shield_anchored(
                                            &mut state.shields,
                                            AuraProtectionKind::DestructionReplacement,
                                            side,
                                            AuraShieldTarget::Zone(z),
                                            rep_scope,
                                            on_emz,
                                        );
                                    }
                                }
                                if let Some(exp) = rep_temp_expiry {
                                    for sh in &mut state.shields[rep_shields_before..] {
                                        if sh.duration_expiry.is_none() {
                                            sh.duration_expiry = Some(exp);
                                        }
                                    }
                                }
                            }
                        }

                        let mut sent_was_empty_selection = !sent.is_activated()
                            && sent.condition.is_none()
                            && !sent.resolution.sub_clauses.is_empty();
                        let mut sent_selection_ctrl = TargetController::Any;
                        let mut sent_selection_count: u8 = 0;
                        let mut prior_sub_ctrl: Option<TargetController> = None;
                        let mut prior_sub_prot_scope: Option<AuraScope> = None;
                        let mut prior_sub_prot_zones: Vec<DuelZone> = Vec::new();
                        let mut prior_sub_prot_sides: Option<&'static [BoardSide]> = None;
                        let mut prior_sub_self_card_prot = false;
                        let mut prior_sub_linked_subject = false;
                        let mut prior_sub_plural_group = false;
                        let mut prior_sub_took_control_to_player = false;
                        let sent_has_protection_sub = sent.resolution.sub_clauses.iter().any(|s| {
                            s.is_unaffected
                                || s.is_target_immune
                                || (s.is_destruction_immune && !sent.is_destruction_replacement)
                                || s.is_battle_indestructible
                                || s.is_attack_target_immune
                                || (s.is_banish_immune && !s.is_floodgate)
                                || s.is_unreleasable
                                || (s.is_damage_prevention && !active_has_prevent_damage_step)
                        });

                        let mut active_leading_aura_expiry: Option<DurationExpirySpec> = None;
                        let mut prev_sub_aura_expiry: Option<DurationExpirySpec> = None;
                        for sub in &sent.resolution.sub_clauses {
                            let sub_shields_before = state.shields.len();
                            let sub_locks_before = state.locks.len();
                            let sub_redirects_before = state.redirects.len();
                            let sub_toks =
                                crate::lexer::tokenize_psct(sub.body_span().slice(&doc.raw_text));
                            let sub_v =
                                crate::lexer::ClauseTokenView::from_tokens_with_parens(&sub_toks);
                            if sub.visual_steps.iter().any(|st| {
                                st.action == ActionKind::ChangeControl
                                    && st.to_controller == TargetController::SelfControl
                            }) || crate::parser::sub_view_takes_control_to_player(&sub_v)
                            {
                                prior_sub_took_control_to_player = true;
                            }
                            let is_but_sub = sub_v.starts_with_seq(&[",", "but"])
                                || sub_v.starts_with_seq(&["but"]);
                            let parsed_sub_aura_expiry: Option<DurationExpirySpec> = if sub
                                .location_semantics
                                .has_temporary_duration
                                && !sub.location_semantics.has_rest_of_duel_duration
                            {
                                let parsed = crate::visualizer::parse_duration_expiry_in_view(
                                    &sub_v,
                                    ActionKind::ChangeStat,
                                    SubActionDetail::None,
                                )
                                .filter(|d| d.is_temporary());
                                if sub_v.starts_with_seq(&["until"])
                                    || sub_v.starts_with_seq(&[
                                        "for", "the", "rest", "of", "this", "turn",
                                    ])
                                    || sub_v.starts_with_seq(&[
                                        "for", "the", "rest", "of", "the", "turn",
                                    ])
                                    || sub_v.starts_with_seq(&["for", "that", "battle"])
                                    || sub_v.starts_with_seq(&["during", "that", "battle"])
                                    || sub_v.starts_with_seq(&["during", "this", "main", "phase"])
                                    || sub_v.starts_with_seq(&["during", "that", "main", "phase"])
                                    || sub_v.starts_with_seq(&["during", "this", "battle", "phase"])
                                    || sub_v.starts_with_seq(&["during", "that", "battle", "phase"])
                                    || sub_v.starts_with_seq(&["during", "this", "turn"])
                                    || sub_v.starts_with_seq(&["during", "that", "turn"])
                                    || sub_v.starts_with_seq(&["during", "the", "turn", "you"])
                                    || sub_v
                                        .starts_with_seq(&["during", "the", "turn", "this", "card"])
                                    || sub_v.starts_with_seq(&[
                                        "during", "the", "turn", "this", "effect",
                                    ])
                                    || sub_v.starts_with_seq(&["the", "turn", "you", "activate"])
                                    || sub_v.starts_with_seq(&["the", "turn", "you", "activated"])
                                    || sub_v.starts_with_seq(&["this", "turn"])
                                {
                                    active_leading_aura_expiry = parsed;
                                }
                                parsed
                            } else {
                                let is_coupled_sibling =
                                    sub.leading_conjunction.as_ref().is_some_and(|c| {
                                        matches!(
                                            c.kind,
                                            crate::types::ConjunctionKind::Also
                                                | crate::types::ConjunctionKind::And
                                                | crate::types::ConjunctionKind::AndIfYouDo
                                        )
                                    }) || is_but_sub;
                                if !is_coupled_sibling {
                                    active_leading_aura_expiry = None;
                                } else if is_but_sub
                                    && active_leading_aura_expiry.is_none()
                                    && !sub.location_semantics.has_rest_of_duel_duration
                                {
                                    if let Some(exp) = prev_sub_aura_expiry {
                                        active_leading_aura_expiry = Some(exp);
                                    }
                                }
                                None
                            };
                            let sub_temp_expiry: Option<DurationExpirySpec> =
                                if sub.location_semantics.has_rest_of_duel_duration {
                                    None
                                } else {
                                    sub.visual_steps
                                        .iter()
                                        .find_map(|st| st.phase_timing.duration_expiry)
                                        .filter(|d| d.is_temporary())
                                        .or(parsed_sub_aura_expiry)
                                        .or(active_leading_aura_expiry)
                                        .or_else(|| {
                                            sub.location_semantics.has_temporary_duration.then_some(
                                                if sub.location_semantics.has_single_battle_duration
                                                {
                                                    DurationExpirySpec::SingleBattle
                                                } else {
                                                    DurationExpirySpec::EndOfCurrentTurn
                                                },
                                            )
                                        })
                                        .or(if is_bullet_sent {
                                            preamble_temp_expiry
                                        } else {
                                            None
                                        })
                                };
                            prev_sub_aura_expiry = sub_temp_expiry;
                            let is_xmat_grant_header_sub = sent.grants_xmaterial_effect_bullets
                                && sub.visual_steps.iter().any(|st| {
                                    st.sub_detail == SubActionDetail::MaterialExtension
                                        && st.from_zones.contains(&DuelZone::XyzMaterial)
                                });
                            if is_xmat_grant_header_sub {
                                continue;
                            }
                            if sub.is_material_granted_effect {
                                // Keep `sub.is_material_granted_effect` excluded from `state.aura_scope_zones`
                                // (Lua oracle compliance), while still emitting its visual protection shield
                                // (e.g. `I:P Masquerena` granting destruction immunity to the Link Monster
                                // Summoned into EMZ using it as material).
                                if emit_visual_aura {
                                    let has_mat_banish_prot =
                                        sub.is_banish_immune && !sub.is_floodgate;
                                    let has_mat_prot = sub.is_unaffected
                                        || sub.is_target_immune
                                        || (sub.is_destruction_immune
                                            && !sent.is_destruction_replacement)
                                        || sub.is_battle_indestructible
                                        || sub.is_attack_target_immune
                                        || has_mat_banish_prot
                                        || sub.is_unreleasable
                                        || sub.is_control_switch_immune;
                                    if has_mat_prot {
                                        let recipient_on_emz = is_link_card
                                            || sub.queries.iter().any(|q| {
                                                query_has_category(q, &|cat| {
                                                    matches!(
                                                        cat,
                                                        CardCategoryFilter::LinkMonster
                                                            | CardCategoryFilter::ExtraDeckMonster
                                                            | CardCategoryFilter::FusionMonster
                                                            | CardCategoryFilter::SynchroMonster
                                                            | CardCategoryFilter::XyzMonster
                                                    )
                                                })
                                            })
                                            || sub_toks.iter().any(|t| {
                                                !t.in_paren
                                                    && t.tok
                                                        == crate::lexer::Token::ActionVerb(
                                                            crate::lexer::ActionVerbToken::ExtraSummon,
                                                        )
                                            })
                                            || sub_v.has_any_seq(&[
                                                &["link", "summoned"],
                                                &["fusion", "summoned"],
                                                &["synchro", "summoned"],
                                                &["xyz", "summoned"],
                                            ]);
                                        let target = AuraShieldTarget::Zone(DuelZone::MonsterZone);
                                        let scope = AuraScope::SingleCard;
                                        if sub.is_unaffected {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::Unaffected,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_target_immune {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::TargetImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_destruction_immune
                                            && !sent.is_destruction_replacement
                                        {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::DestructionImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_battle_indestructible {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::BattleIndestructible,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_attack_target_immune {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::AttackTargetImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if has_mat_banish_prot {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::BanishImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_unreleasable {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::TributeImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if sub.is_control_switch_immune {
                                            upsert_shield_anchored(
                                                &mut state.shields,
                                                AuraProtectionKind::ControlSwitchImmune,
                                                BoardSide::Player,
                                                target,
                                                scope,
                                                recipient_on_emz,
                                            );
                                        }
                                        if let Some(exp) = sub_temp_expiry {
                                            for sh in &mut state.shields[sub_shields_before..] {
                                                if sh.duration_expiry.is_none() {
                                                    sh.duration_expiry = Some(exp);
                                                }
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                            let prev_sub_ctrl = prior_sub_ctrl;
                            let prev_sub_linked_subject = prior_sub_linked_subject;
                            let prev_sub_plural_group = prior_sub_plural_group;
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
                            if sub.is_linked_target_subject {
                                prior_sub_linked_subject = true;
                            } else if sub.location_semantics.is_plural_field_group {
                                prior_sub_plural_group = true;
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
                            if sub.selected_zone_count > 0 {
                                sent_selection_count =
                                    sent_selection_count.max(sub.selected_zone_count);
                            }

                            // 1. Rule Modifiers
                            let rule_expiry = sub_temp_expiry.or(sent_rule_temp_expiry);
                            if (sub.is_unrespondable
                                || sub.polarity == ClausePolarity::Unrespondable)
                                && emit_visual_aura
                            {
                                state.push_rule_modifier_with_expiry(
                                    AuraRuleModifierKind::Unrespondable,
                                    rule_expiry,
                                );
                            }
                            if sub.is_cost_exemption_rule && emit_visual_aura {
                                state.push_rule_modifier_with_expiry(
                                    AuraRuleModifierKind::CostExemption,
                                    rule_expiry,
                                );
                            }
                            if sub.is_negation_immune {
                                if emit_visual_aura {
                                    state.push_rule_modifier_with_expiry(
                                        AuraRuleModifierKind::NegationImmune,
                                        rule_expiry,
                                    );
                                }
                                if (!sent_in_activated_context
                                    || sent.cost_or_target.as_ref().is_some_and(|c| c.targets))
                                    && (sub.location_semantics.explicit_source_zones_mask
                                        & duel_zone_mask_bit(DuelZone::MonsterZone))
                                        != 0
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }
                            if sub.is_extra_normal_summon && emit_visual_aura {
                                state.push_rule_modifier_with_expiry(
                                    AuraRuleModifierKind::ExtraNormalSummon,
                                    rule_expiry,
                                );
                            }
                            for st in &sub.visual_steps {
                                if st.sub_detail == SubActionDetail::ActivateFromHandRule {
                                    if emit_tab_scoped_rule {
                                        let (emit_spell, emit_trap) =
                                            classify_hand_activation_rules(doc, sent, card_type);
                                        if emit_spell {
                                            state.push_rule_modifier_with_expiry(
                                                AuraRuleModifierKind::SpellFromHand,
                                                rule_expiry,
                                            );
                                        }
                                        if emit_trap {
                                            state.push_rule_modifier_with_expiry(
                                                AuraRuleModifierKind::TrapFromHand,
                                                rule_expiry,
                                            );
                                        }
                                    }
                                    if !st.targets_self
                                        && (!sent_in_activated_context
                                            || (sub.location_semantics.has_temporary_duration
                                                && !sent_has_active_move))
                                    {
                                        push_unique_zone(
                                            &mut state.aura_scope_zones,
                                            DuelZone::Hand,
                                        );
                                    }
                                }
                            }

                            // 2. GY-Replacement Detour Streams (Macro Cosmos, Dimensional Fissure,
                            //    Dimension Shifter, Amazoness Trainee)
                            if let Some((dest, sides)) = detect_gy_redirect_dest(
                                sub,
                                sent_in_activated_context,
                                sent.is_destruction_replacement,
                                Some(&sub_v),
                            ) {
                                if emit_visual_aura {
                                    for &side in sides {
                                        push_unique_redirect(&mut state.redirects, side, dest);
                                    }
                                    if let Some(exp) = sub_temp_expiry {
                                        for r in &mut state.redirects[sub_redirects_before..] {
                                            if r.duration_expiry.is_none() {
                                                r.duration_expiry = Some(exp);
                                            }
                                        }
                                    }
                                }
                                // Only unrestricted global GY-replacement floodgates (e.g.
                                // Macro Cosmos, Dimensional Fissure, Dimension Shifter — no
                                // concrete source zone like "from the field" or "from the hand
                                // or Main Deck") map to AuraScope [GY, dest].
                                let non_gy_src_mask =
                                    sub.location_semantics.explicit_source_zones_mask
                                        & !duel_zone_mask_bit(DuelZone::GY);
                                let is_material_or_anaphoric_redirect =
                                    sub.location_semantics.is_anaphoric_object
                                        || sub_v.has_any_word(&["material", "materials"])
                                        || sent
                                            .condition
                                            .as_ref()
                                            .is_some_and(|c| !c.visual_steps.is_empty());
                                if sub.is_floodgate
                                    && non_gy_src_mask == 0
                                    && !sub.location_semantics.has_restricted_sent_from_source
                                    && !is_material_or_anaphoric_redirect
                                {
                                    push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
                                    // GY-to-Hand redirects (`EFFECT_TO_HAND_REDIRECT`, e.g.,
                                    // `"any card that returns from the GY to the hand is banished
                                    // instead"`) scope only the GY source range, whereas global
                                    // GY-destination redirects (`EFFECT_TO_GRAVE_REDIRECT`, e.g.,
                                    // `Macro Cosmos`) also scope the replacement destination.
                                    let is_to_hand_redirect =
                                        (sub.location_semantics.explicit_dest_zones_mask
                                            & duel_zone_mask_bit(DuelZone::Hand))
                                            != 0;
                                    if !is_to_hand_redirect {
                                        push_unique_zone(
                                            &mut state.aura_scope_zones,
                                            match dest {
                                                AuraRedirectDest::Banished => DuelZone::Banished,
                                                AuraRedirectDest::Deck => DuelZone::Deck,
                                            },
                                        );
                                    }
                                }
                                continue;
                            }

                            // 2b. Continuous & Lingering Passive Property / Negate / Stat Auras
                            let sub_effective_equip_ctx = effective_equip_ctx
                                || (!sent.is_destruction_replacement
                                    && sub.location_semantics.is_while_equipped_condition);
                            let sub_has_active_move = !sub.is_floodgate
                                && sub.polarity == ClausePolarity::ActiveAction
                                && sub.visual_steps.iter().any(|st| {
                                    st.action == ActionKind::Move
                                        && st.move_reason != Some(MoveReason::Excavate)
                                });
                            let cost_targets =
                                sent.cost_or_target.as_ref().is_some_and(|c| c.targets);
                            let non_field_src_only = {
                                let m = sub.location_semantics.explicit_source_zones_mask;
                                let field_bits = duel_zone_mask_bit(DuelZone::Field)
                                    | duel_zone_mask_bit(DuelZone::MonsterZone)
                                    | duel_zone_mask_bit(DuelZone::SpellTrapZone);
                                m != 0 && (m & field_bits) == 0
                            };
                            let sent_has_when_prefix =
                                sent.resolution.sub_clauses.iter().any(|sc| {
                                    let is_xmat_header = sent.grants_xmaterial_effect_bullets
                                        && sc.visual_steps.iter().any(|st| {
                                            st.sub_detail == SubActionDetail::MaterialExtension
                                                && st.from_zones.contains(&DuelZone::XyzMaterial)
                                        });
                                    !is_xmat_header
                                        && sc.location_semantics.has_when_condition_prefix
                                });
                            let sent_first_has_event_if =
                                sent.resolution.sub_clauses.first().is_some_and(|sc| {
                                    sc.location_semantics.has_event_trigger_if_prefix
                                });
                            let sub_has_event_if_prefix =
                                sub.location_semantics.has_event_trigger_if_prefix
                                    || (sent_first_has_event_if
                                        && sub.location_semantics.is_anaphoric_object);
                            let is_trigger_event_condition = (sent
                                .condition
                                .as_ref()
                                .is_some_and(|c| !c.is_bullet_label_only)
                                || (sent_has_when_prefix
                                    && !sub.location_semantics.is_while_equipped_condition))
                                && sub.location_semantics.while_presence_zones_mask == 0;
                            if sub.is_physical_zone_lock && !sent_in_activated_context {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if sub.has_lingering_zone_negate {
                                let z_mask = sub.location_semantics.explicit_source_zones_mask
                                    | sub.location_semantics.explicit_prohibition_zones_mask;
                                if (z_mask & duel_zone_mask_bit(DuelZone::SpellTrapZone)) != 0
                                    || sub.visual_steps.iter().any(|st| {
                                        st.from_zones.contains(&DuelZone::SpellTrapZone)
                                            || st.item_class == AffectedItemClass::SpellTrap
                                    })
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::SpellTrapZone,
                                    );
                                } else {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }
                            let is_anaphoric_equip_it_rule = prev_sent_established_equip_subject
                                && sub.starts_with_anaphoric_it_subject
                                && card_type.is_some_and(|ct| ct.contains(CardType::EQUIP));
                            let is_activated_modal_bullet =
                                is_bullet_sent && sent_in_activated_context;
                            if (((sub.is_continuous_battle_rule_aura
                                && !is_activated_modal_bullet)
                                || sub.is_continuous_field_modifier_aura
                                || sub.is_extra_link_material_aura)
                                && card_can_have_continuous_aura)
                                || ((sub.is_continuous_equip_subject_rule
                                    || is_anaphoric_equip_it_rule)
                                    && card_equips_self
                                    && !sent_in_activated_context
                                    && !sub_has_active_move
                                    && !is_trigger_event_condition)
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if !sent_in_activated_context
                                && !sub_has_active_move
                                && sub.visual_steps.is_empty()
                                && sub.location_semantics.while_presence_zones_mask != 0
                                && ((sub.location_semantics.explicit_source_zones_mask
                                    | sub.location_semantics.hypothetical_if_would_zones_mask)
                                    & duel_zone_mask_bit(DuelZone::ExtraDeck))
                                    != 0
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                            }
                            if sub.has_inline_equip_stat_grant
                                && sub
                                    .visual_steps
                                    .iter()
                                    .any(|st| st.move_reason == Some(MoveReason::Equip))
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if (!sent_in_activated_context
                                || (card_can_have_continuous_aura
                                    && !sub.visual_steps.iter().any(|st| st.targets_self))
                                || (is_bullet_sent
                                    && sub
                                        .visual_steps
                                        .iter()
                                        .any(|st| st.action == ActionKind::Negate)))
                                && sub.is_battle_damage_calc_stat_aura
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            let sent_has_currently_controlled_snapshot =
                                sub.location_semantics.is_currently_controlled_snapshot
                                    || (!sub.is_field_activation_lock
                                        && !sub.has_lingering_zone_negate
                                        && sub.location_semantics.has_until_end_snapshot_duration
                                        && sent.resolution.sub_clauses.iter().any(|sc| {
                                            sc.location_semantics.is_currently_controlled_snapshot
                                        }));
                            let effective_cost_targets =
                                cost_targets || (is_bullet_sent && preamble_targets);
                            let allow_continuous_temp_presence = (card_is_continuous_st
                                && sub.location_semantics.while_presence_zones_mask != 0)
                                || (!sent_in_activated_context
                                    && sub_effective_equip_ctx
                                    && sub.location_semantics.has_single_battle_duration
                                    && sub.visual_steps.iter().any(|st| {
                                        matches!(
                                            st.action,
                                            ActionKind::ChangeStat | ActionKind::Negate
                                        ) && matches!(
                                            st.phase_timing.duration_expiry,
                                            Some(DurationExpirySpec::DamageStep)
                                        )
                                    }));
                            if !sent_in_activated_context
                                && !is_trigger_event_condition
                                && (!sub.location_semantics.has_temporary_duration
                                    || allow_continuous_temp_presence)
                            {
                                if sub.is_non_tuner_material_aura
                                    || sub.is_max_field_limit_floodgate
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                                if sub.is_fusion_substitute_aura
                                    && !sub.location_semantics.has_summon_method_if_prefix
                                {
                                    let is_extra_deck =
                                        card_type.is_some_and(|ct| ct.is_extra_deck());
                                    let is_trap = card_type.is_some_and(|ct| ct.is_trap());
                                    let field_only_sub =
                                        sub.location_semantics.explicit_source_zones_mask
                                            == duel_zone_mask_bit(DuelZone::Field)
                                            || is_trap;
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                    if !field_only_sub {
                                        if !is_extra_deck {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::Hand,
                                            );
                                        }
                                        push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
                                    }
                                }
                                if sub.is_battle_destroyed_negate && card_is_equip {
                                    push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
                                }
                                if sub.is_hand_summon_rule_aura {
                                    push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                                }
                                if sub.is_gy_summon_cost_aura {
                                    push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
                                }
                                for st in &sub.visual_steps {
                                    let is_self_event_if_trigger = sub_has_event_if_prefix
                                        && (st.targets_self
                                            || sub.location_semantics.is_anaphoric_object
                                            || matches!(
                                                sub.location_semantics.explicit_from_controller,
                                                TargetController::SelfCard | TargetController::Any
                                            ));
                                    let is_optional_tuner_proc =
                                        matches!(
                                            st.sub_detail,
                                            SubActionDetail::TreatAsTuner
                                                | SubActionDetail::TreatAsNonTuner
                                        ) && (sent.resolution.starts_with_you_can
                                            || sub.is_optional_you_can_treat
                                            || sub.location_semantics.actor == ClauseActor::You);
                                    let is_passive_prop_aura = st.action
                                        == ActionKind::CopyOrChangeProperty
                                        && matches!(
                                            st.sub_detail,
                                            SubActionDetail::BecomeName
                                                | SubActionDetail::TreatAsTuner
                                                | SubActionDetail::TreatAsNonTuner
                                                | SubActionDetail::ChangeAttributeOrRace
                                        )
                                        && !is_optional_tuner_proc
                                        && !sub.is_always_on_code_alias
                                        && !(block_summons_self_as_trap_monster
                                            && sub.is_parenthetical_only)
                                        && !sub.location_semantics.has_temporary_duration
                                        && !is_self_event_if_trigger;
                                    let is_passive_negate_aura = st.action == ActionKind::Negate
                                        && !st.is_self_summon_drawback
                                        && sub.polarity != ClausePolarity::SelfSummonDrawback
                                        && !sub_has_active_move
                                        && !sub.references_prior_effect
                                        && !non_field_src_only
                                        && !sent.resolution.starts_with_you_can
                                        && !sub.is_optional_you_can_negate
                                        && !sub.is_battle_destroyed_negate
                                        && !sub.is_activated_effects_only_negate
                                        && !sub.is_resolve_negate_trigger
                                        && !sent_has_currently_controlled_snapshot
                                        && !st.is_any_zone_activation
                                        && !st.negates_activation
                                        && !st.negates_summon
                                        && !matches!(
                                            st.negate_scope,
                                            NegateScope::Attack | NegateScope::ActivationOnly
                                        )
                                        && !sent.resolution.sub_clauses.iter().any(|sc| {
                                            sc.visual_steps
                                                .iter()
                                                .any(|v| v.action == ActionKind::RollOrCoin)
                                        })
                                        && (!sub.location_semantics.is_anaphoric_object
                                            || sub_effective_equip_ctx
                                            || sent_is_persistent_target_activation
                                            || (card_is_continuous_st
                                                && sub
                                                    .location_semantics
                                                    .explicit_source_zones_mask
                                                    != 0)
                                            || sub.location_semantics.while_presence_zones_mask
                                                != 0
                                            || sub.passive_negate_scope
                                                == NegateScope::BoardCardEffects
                                            || (sub.passive_negate_scope != NegateScope::None
                                                && sub.location_semantics.is_plural_field_group))
                                        && (!sub.location_semantics.has_temporary_duration
                                            || (card_is_continuous_st
                                                && sub
                                                    .location_semantics
                                                    .while_presence_zones_mask
                                                    != 0));
                                    let is_trap_monster_self_stat_setter =
                                        block_summons_self_as_trap_monster
                                            && st.action == ActionKind::ChangeStat
                                            && (st.targets_self
                                                || (is_bullet_sent
                                                    && !sub
                                                        .location_semantics
                                                        .is_plural_field_group))
                                            && (is_bullet_sent || !sub.is_dynamic_stat_scaling)
                                            && sub.location_semantics.while_presence_zones_mask
                                                == 0;
                                    let is_self_summon_method_stat_setter = sub
                                        .location_semantics
                                        .has_summon_method_if_prefix
                                        && st.action == ActionKind::ChangeStat
                                        && !(block_summons_self_as_trap_monster
                                            && sub.is_dynamic_stat_scaling)
                                        && (st.targets_self
                                            || sub.location_semantics.is_anaphoric_object
                                            || matches!(
                                                sub.location_semantics.explicit_from_controller,
                                                TargetController::SelfCard | TargetController::Any
                                            ));
                                    let is_trap_monster_dynamic_scaling =
                                        block_summons_self_as_trap_monster
                                            && sub.is_dynamic_stat_scaling
                                            && !sub.location_semantics.has_temporary_duration;
                                    let is_continuous_st_target_summon_stat_followup =
                                        card_is_continuous_st
                                            && !card_has_any_equip
                                            && !sub.location_semantics.is_plural_field_group
                                            && sub.location_semantics.while_presence_zones_mask
                                                == 0
                                            && sub.location_semantics.explicit_source_zones_mask
                                                == 0
                                            && st.count != crate::visualizer::CountSpec::All
                                            && !st.targets_self
                                            && sentences.iter().any(|ps| {
                                                !std::ptr::eq(ps, sent)
                                                    && ps
                                                        .cost_or_target
                                                        .as_ref()
                                                        .is_some_and(|c| c.targets)
                                                    && ps.resolution.sub_clauses.iter().any(|psc| {
                                                        psc.visual_steps.iter().any(|pst| {
                                                            pst.move_reason
                                                                == Some(MoveReason::SpecialSummon)
                                                                && !pst.targets_self
                                                        })
                                                    })
                                            });
                                    let is_continuous_stat_or_level_aura = !sent_has_active_move
                                        && !is_continuous_st_target_summon_stat_followup
                                        && !(sub.references_prior_effect
                                            && !card_has_any_equip
                                            && !is_trap_monster_dynamic_scaling
                                            && !((card_is_continuous_st || card_is_field_spell)
                                                && sub.location_semantics.is_plural_field_group))
                                        && matches!(
                                            st.action,
                                            ActionKind::ChangeStat
                                                | ActionKind::ChangeLevelRankScale
                                        )
                                        && (!sub.location_semantics.has_temporary_duration
                                            || allow_continuous_temp_presence)
                                        && !sent_has_currently_controlled_snapshot
                                        && !st.is_summon_time_stat_setter
                                        && !(st.targets_self
                                            && st.action == ActionKind::ChangeStat
                                            && (st.phase_timing.target_phase
                                                == Some(crate::visualizer::DuelPhase::End)
                                                || (st.sub_detail == SubActionDetail::StatLose
                                                    && (st
                                                        .phase_timing
                                                        .duration_expiry
                                                        .is_some()
                                                        || st
                                                            .phase_timing
                                                            .delayed_execution
                                                            .is_some()))))
                                        && !(st.action == ActionKind::ChangeLevelRankScale
                                            && sub.is_optional_you_can_treat
                                            && !sub.is_xyz_level_treatment
                                            && !(card_type
                                                .is_some_and(|ct| ct.contains(CardType::SYNCHRO))
                                                && !st.targets_self))
                                        && !is_trap_monster_self_stat_setter
                                        && !(is_self_event_if_trigger
                                            && !is_trap_monster_dynamic_scaling)
                                        && !is_self_summon_method_stat_setter;
                                    let is_trap_monster_self_pos_change =
                                        block_summons_self_as_trap_monster
                                            && st.action == ActionKind::ChangePosition
                                            && (st.targets_self
                                                || sub.location_semantics.is_anaphoric_object)
                                            && sub.location_semantics.while_presence_zones_mask
                                                == 0;
                                    let is_continuous_board_action_aura = !sent_has_active_move
                                        && !sent.resolution.starts_with_you_can
                                        && !sub.is_optional_you_can_change
                                        && !sent
                                            .resolution
                                            .sub_clauses
                                            .iter()
                                            .any(|sc| sc.is_optional_you_can_negate)
                                        && (matches!(
                                            st.action,
                                            ActionKind::ChangePosition | ActionKind::ChangeControl
                                        ) || (st.sub_detail
                                            == SubActionDetail::MoveMonsterZone
                                            && sub.polarity != ClausePolarity::Prohibition))
                                        && !sub.location_semantics.has_temporary_duration
                                        && !(st.action == ActionKind::ChangeControl
                                            && (st.phase_timing.target_phase
                                                == Some(crate::visualizer::DuelPhase::End)
                                                || st.phase_timing.duration_expiry.is_some()
                                                || st.phase_timing.delayed_execution.is_some()))
                                        && !is_trap_monster_self_pos_change
                                        && !is_self_event_if_trigger;
                                    let is_trap_equip_continuous_damage = sub_effective_equip_ctx
                                        && !card_is_equip
                                        && !sent_has_active_move
                                        && st.action == ActionKind::DamageLP
                                        && !sub.location_semantics.has_temporary_duration;
                                    if is_passive_prop_aura {
                                        let scope_mask = if sub
                                            .location_semantics
                                            .while_presence_zones_mask
                                            != 0
                                        {
                                            sub.location_semantics.while_presence_zones_mask
                                        } else {
                                            sub.location_semantics.explicit_source_zones_mask
                                        };
                                        if scope_mask != 0 {
                                            push_unique_zones_from_mask(
                                                scope_mask,
                                                false,
                                                &mut state.aura_scope_zones,
                                            );
                                        } else {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::MonsterZone,
                                            );
                                        }
                                    } else if is_continuous_stat_or_level_aura {
                                        if st.targets_self || st.from_zones.is_empty() {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::MonsterZone,
                                            );
                                        } else {
                                            for &fz in &st.from_zones {
                                                push_unique_zone(&mut state.aura_scope_zones, fz);
                                            }
                                        }
                                        if (sub.location_semantics.while_presence_zones_mask
                                            & duel_zone_mask_bit(DuelZone::GY))
                                            != 0
                                        {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::GY,
                                            );
                                        }
                                    } else if is_passive_negate_aura
                                        || is_continuous_board_action_aura
                                        || is_trap_equip_continuous_damage
                                    {
                                        let zone = if is_passive_negate_aura
                                            && (st.item_class == AffectedItemClass::SpellTrap
                                                || st.from_zones.contains(&DuelZone::SpellTrapZone))
                                        {
                                            DuelZone::SpellTrapZone
                                        } else {
                                            DuelZone::MonsterZone
                                        };
                                        push_unique_zone(&mut state.aura_scope_zones, zone);
                                        // Continuous field-wide effect-negation floodgates (`Royal Decree`,
                                        // `Destiny HERO - Plasma`, `Lose 1 Turn`) emit visual `EffectNegate`
                                        // barriers while excluding single-target/equip negates.
                                        if is_passive_negate_aura
                                            && emit_visual_aura
                                            && !st.targets_self
                                            && !sub_effective_equip_ctx
                                            && !sent_is_persistent_target_activation
                                            && !sub.is_self_lock
                                            && (sub.location_semantics.is_plural_field_group
                                                || sub.passive_negate_scope != NegateScope::None
                                                || st.count == crate::visualizer::CountSpec::All
                                                || (card_is_continuous_st
                                                    && sub
                                                        .location_semantics
                                                        .while_presence_zones_mask
                                                        != 0))
                                        {
                                            let sides = if card_is_continuous_st
                                                && (sub
                                                    .location_semantics
                                                    .while_presence_zones_mask
                                                    & duel_zone_mask_bit(DuelZone::Field))
                                                    != 0
                                                && !sub.location_semantics.is_plural_field_group
                                                && sub.location_semantics.actor
                                                    != ClauseActor::Opponent
                                            {
                                                &[BoardSide::Player, BoardSide::Opponent][..]
                                            } else {
                                                resolve_floodgate_sides(sent, sub, None)
                                            };
                                            for &side in sides {
                                                upsert_lock(
                                                    &mut state.locks,
                                                    AuraFloodgateKind::EffectNegate,
                                                    side,
                                                    zone,
                                                    false,
                                                    0,
                                                    AuraScope::EntireZone,
                                                );
                                            }
                                        }
                                    }
                                }
                                let is_bullet_granting_preamble =
                                    !is_bullet_sent && !bullets.is_empty();
                                if sub_effective_equip_ctx
                                    && !card_is_equip
                                    && !sent.is_destruction_replacement
                                    && !card_type.is_some_and(|ct| ct.contains(CardType::UNION))
                                    && !sent_has_active_move
                                    && !is_bullet_granting_preamble
                                    && !sub.is_parenthetical_only
                                    && !sub.location_semantics.has_temporary_duration
                                    && !sub.location_semantics.has_summon_method_if_prefix
                                    && !sub.is_self_lock
                                    && sub.location_semantics.explicit_source_zones_mask == 0
                                    && sub.location_semantics.explicit_dest_zones_mask == 0
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            } else if (sent_in_activated_context
                                || sub.location_semantics.has_temporary_duration)
                                && !sub_has_active_move
                                && !sent_has_currently_controlled_snapshot
                            {
                                // Lingering field-wide stat/level, property, and negate auras
                                // registered by activated effects (e.g., `Tearlaments Scream`,
                                // `White Rose Cloister`, `Infinite Impermanence`, `True King of All Calamities`,
                                // `Called by the Grave`, `White Howling`, `Capacitor Stalker`).
                                let is_persistent_while_on_field_in_activated =
                                    sent_in_activated_context
                                        && sub.location_semantics.while_presence_zones_mask != 0
                                        && !sub_has_active_move
                                        && !sub.location_semantics.has_temporary_duration;
                                for st in &sub.visual_steps {
                                    if st.targets_self {
                                        continue;
                                    }
                                    if (is_persistent_while_on_field_in_activated
                                        && st.action == ActionKind::ChangeStat)
                                        || (sent_in_activated_context
                                            && (sub.location_semantics.while_presence_zones_mask
                                                & duel_zone_mask_bit(DuelZone::MonsterZone))
                                                != 0
                                            && st.sub_detail
                                                == SubActionDetail::RedirectOrForceAttack)
                                    {
                                        push_unique_zone(
                                            &mut state.aura_scope_zones,
                                            DuelZone::MonsterZone,
                                        );
                                        continue;
                                    }
                                    let field_ctrl = matches!(
                                        sub.location_semantics.explicit_from_controller,
                                        TargetController::SelfControl
                                            | TargetController::OpponentControl
                                            | TargetController::AllOnField
                                            | TargetController::Either
                                    );
                                    let is_non_anaphoric =
                                        !sub.location_semantics.is_anaphoric_object
                                            && (!st.is_anaphoric
                                                || sub.location_semantics.is_plural_field_group);
                                    let is_lingering_field_stat_or_prop = (is_non_anaphoric
                                        || (sub.location_semantics.is_plural_field_group
                                            && st.action == ActionKind::ChangeStat))
                                        && !(sub.location_semantics.has_event_trigger_if_prefix
                                            && sub.location_semantics.has_temporary_duration
                                            && !sent.is_activated())
                                        && (!effective_cost_targets
                                            || (is_non_anaphoric
                                                && matches!(
                                                    st.action,
                                                    ActionKind::ChangeStat
                                                        | ActionKind::BattleModifier
                                                )))
                                        && (field_ctrl
                                            || (st.action == ActionKind::BattleModifier
                                                && !non_field_src_only))
                                        && sub.location_semantics.is_plural_field_group
                                        && !st.is_summon_time_stat_setter
                                        && ((matches!(
                                            st.action,
                                            ActionKind::ChangeStat
                                                | ActionKind::ChangeLevelRankScale
                                        ) && sub.location_semantics.has_temporary_duration
                                            && !sub
                                                .location_semantics
                                                .has_until_end_snapshot_duration)
                                            || (is_bullet_sent
                                                && sub.is_xyz_level_treatment
                                                && st.action == ActionKind::ChangeLevelRankScale
                                                && !st.targets_self)
                                            || (st.action == ActionKind::BattleModifier
                                                && !matches!(
                                                    st.sub_detail,
                                                    SubActionDetail::PreventDamage
                                                        | SubActionDetail::EndBattlePhase
                                                )
                                                && sub.location_semantics.has_temporary_duration)
                                            || (st.action == ActionKind::CopyOrChangeProperty
                                                && matches!(
                                                    st.sub_detail,
                                                    SubActionDetail::ChangeAttributeOrRace
                                                        | SubActionDetail::BecomeName
                                                        | SubActionDetail::TreatAsTuner
                                                        | SubActionDetail::TreatAsNonTuner
                                                )
                                                && sub.location_semantics.has_temporary_duration
                                                && !sub
                                                    .location_semantics
                                                    .has_until_end_snapshot_duration));
                                    let is_lingering_gy_negate = st.action == ActionKind::Negate
                                        && !st.is_self_summon_drawback
                                        && non_field_src_only
                                        && (sub.location_semantics.explicit_source_zones_mask
                                            & duel_zone_mask_bit(DuelZone::GY))
                                            != 0
                                        && !sub.is_optional_you_can_negate
                                        && !sub.is_battle_destroyed_negate
                                        && !st.is_any_zone_activation
                                        && !st.negates_activation
                                        && !st.negates_summon
                                        && !effective_cost_targets
                                        && sub.location_semantics.has_temporary_duration;
                                    let is_one_shot_face_up_negate_snapshot =
                                        sub.location_semantics.has_until_end_snapshot_duration
                                            && (sub.location_semantics.targets_face_up_cards
                                                || effective_cost_targets);
                                    let is_lingering_field_negate = st.action == ActionKind::Negate
                                        && !st.is_self_summon_drawback
                                        && !non_field_src_only
                                        && !is_one_shot_face_up_negate_snapshot
                                        && (!sub.is_optional_you_can_negate
                                            || (sub.location_semantics.has_temporary_duration
                                                && !sub
                                                    .location_semantics
                                                    .has_until_end_snapshot_duration))
                                        && !sub.is_battle_destroyed_negate
                                        && !block_saw_roll_or_coin
                                        && !sub.is_activated_effects_only_negate
                                        && !sub.is_resolve_negate_trigger
                                        && (sub.location_semantics.is_plural_field_group
                                            || (sub.location_semantics.has_temporary_duration
                                                && !sub
                                                    .location_semantics
                                                    .has_until_end_snapshot_duration
                                                && st.item_class == AffectedItemClass::SpellTrap))
                                        && !st.is_any_zone_activation
                                        && !st.negates_activation
                                        && !st.negates_summon
                                        && !matches!(
                                            st.negate_scope,
                                            NegateScope::Attack | NegateScope::ActivationOnly
                                        )
                                        && (sub.location_semantics.has_temporary_duration
                                            || sub.location_semantics.while_presence_zones_mask
                                                != 0)
                                        && sub.polarity != ClausePolarity::SelfSummonDrawback;
                                    if is_lingering_field_stat_or_prop {
                                        if non_field_src_only {
                                            if st.action == ActionKind::CopyOrChangeProperty
                                                && st.sub_detail
                                                    == SubActionDetail::ChangeAttributeOrRace
                                            {
                                                push_unique_zones_from_mask(
                                                    sub.location_semantics
                                                        .explicit_source_zones_mask,
                                                    false,
                                                    &mut state.aura_scope_zones,
                                                );
                                            }
                                        } else {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::MonsterZone,
                                            );
                                        }
                                    } else if is_lingering_gy_negate {
                                        push_unique_zone(&mut state.aura_scope_zones, DuelZone::GY);
                                    } else if is_lingering_field_negate {
                                        let zone = if st.item_class == AffectedItemClass::SpellTrap
                                        {
                                            DuelZone::SpellTrapZone
                                        } else {
                                            DuelZone::MonsterZone
                                        };
                                        push_unique_zone(&mut state.aura_scope_zones, zone);
                                    }
                                }
                            }

                            if block_equips_other
                                && !sent.is_activated()
                                && !sent_has_active_move
                                && !sub.location_semantics.has_temporary_duration
                                && sub
                                    .visual_steps
                                    .iter()
                                    .any(|st| st.action == ActionKind::ChangeControl)
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }

                            // Continuous & field-wide activated BattleModifier auras (piercing, direct
                            // attack, multi-attack, double battle damage) affecting controlled/equipped
                            // monsters (EFFECT_TYPE_FIELD / EFFECT_TYPE_EQUIP in Lua; excludes self-only
                            // EFFECT_TYPE_SINGLE such as `"Can attack all your opponent's monsters, once each"`).
                            let has_continuous_non_self_double_dmg = !sent_in_activated_context
                                && !sent_has_active_move
                                && !sent
                                    .resolution
                                    .sub_clauses
                                    .iter()
                                    .any(|sc| sc.references_prior_effect)
                                && !sub.location_semantics.has_temporary_duration
                                && sub.visual_steps.iter().any(|st| {
                                    st.sub_detail == SubActionDetail::DoubleBattleDamage
                                        && !st.targets_self
                                })
                                && (sub.location_semantics.is_plural_field_group
                                    || sub_effective_equip_ctx
                                    || is_bullet_sent
                                    || matches!(
                                        sub.location_semantics.explicit_from_controller,
                                        TargetController::SelfControl
                                            | TargetController::OpponentControl
                                    )
                                    || (!sub.queries.is_empty()
                                        && sub.location_semantics.explicit_from_controller
                                            != TargetController::SelfCard)
                                    || sub.location_semantics.has_event_trigger_if_prefix);
                            if has_continuous_non_self_double_dmg {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if sub.is_piercing
                                || sub.is_direct_attack
                                || sub.is_multi_attack
                                || sub.is_defense_attack
                            {
                                let has_self_battle_step =
                                    sub.visual_steps.iter().any(|st| st.targets_self);
                                let is_continuous_non_self_battle_aura = !sent_in_activated_context
                                    && !sent_has_active_move
                                    && !is_trigger_event_condition
                                    && !sub.location_semantics.has_temporary_duration
                                    && ((sub_effective_equip_ctx
                                        && !(has_self_battle_step && sub.is_piercing))
                                        || sub.is_field_piercing_aura
                                        || (sub.is_extra_attack_on_monsters && !is_bullet_sent)
                                        || card_is_continuous_st
                                        || card_is_field_spell
                                        || (sub.is_defense_attack
                                            && sub.location_semantics.is_plural_field_group
                                            && !has_self_battle_step)
                                        || (!has_self_battle_step
                                            && (matches!(
                                                sub.location_semantics.explicit_from_controller,
                                                TargetController::SelfControl
                                                    | TargetController::Either
                                                    | TargetController::AllOnField
                                            ) || sub
                                                .location_semantics
                                                .while_presence_zones_mask
                                                != 0
                                                || (sub.is_piercing
                                                    && !sub.queries.is_empty()
                                                    && !matches!(
                                                        sub.location_semantics
                                                            .explicit_from_controller,
                                                        TargetController::SelfCard
                                                            | TargetController::OpponentControl
                                                    )))));
                                let is_field_wide_activated_battle_aura = sent_in_activated_context
                                    && !sub_has_active_move
                                    && (!effective_cost_targets || sub.is_field_piercing_aura)
                                    && !sub.location_semantics.is_anaphoric_object
                                    && !sent_has_currently_controlled_snapshot
                                    && !has_self_battle_step
                                    && (sub.is_field_piercing_aura
                                        || (card_is_equip && sub.is_direct_attack)
                                        || (sub.location_semantics.is_plural_field_group
                                            && (matches!(
                                                sub.location_semantics.explicit_from_controller,
                                                TargetController::SelfControl
                                                    | TargetController::AllOnField
                                            ) || sub.is_direct_attack
                                                || sub.is_piercing)));
                                if is_continuous_non_self_battle_aura
                                    || is_field_wide_activated_battle_aura
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }

                            // 3. Protections & Immunities
                            if sub.is_hand_reveal_aura {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                                if emit_visual_aura {
                                    for &side in resolve_hand_reveal_sides(sub) {
                                        state.push_rule_modifier_with_expiry(
                                            AuraRuleModifierKind::HandReveal(side),
                                            sub_temp_expiry,
                                        );
                                    }
                                }
                            }
                            let has_banish_protection = sub.is_banish_immune && !sub.is_floodgate;
                            if sub.is_banish_immune
                                && ((!sent_in_activated_context
                                    && !sub.location_semantics.has_temporary_duration)
                                    || (!sub.location_semantics.has_temporary_duration
                                        && !sub
                                            .location_semantics
                                            .is_currently_controlled_snapshot)
                                    || (sub.location_semantics.is_plural_field_group
                                        && !sent_has_currently_controlled_snapshot
                                        && !sub.location_semantics.has_until_end_snapshot_duration))
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::Banished);
                                if has_banish_protection
                                    && !sent_has_currently_controlled_snapshot
                                    && !sub.location_semantics.is_anaphoric_object
                                    && (sub.location_semantics.explicit_prohibition_zones_mask
                                        & (duel_zone_mask_bit(DuelZone::MonsterZone)
                                            | duel_zone_mask_bit(DuelZone::Field)
                                            | duel_zone_mask_bit(DuelZone::SpellTrapZone)))
                                        != 0
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }
                            let has_oracle_card_protection = sub.is_unaffected
                                || sub.is_target_immune
                                || (sub.is_destruction_immune && !sent.is_destruction_replacement)
                                || sub.is_battle_indestructible
                                || sub.is_attack_target_immune
                                || sub.is_each_monster_count_prot;
                            let has_tribute_protection = sub.is_unreleasable;
                            let has_control_switch_protection = sub.is_control_switch_immune;
                            if has_control_switch_protection && !sent_in_activated_context {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            let has_card_protection = has_oracle_card_protection
                                || has_banish_protection
                                || has_tribute_protection
                                || has_control_switch_protection;
                            let has_damage_prevention =
                                sub.is_damage_prevention && !active_has_prevent_damage_step;
                            let has_protection = has_card_protection || has_damage_prevention;

                            if has_card_protection {
                                // Standalone self battle-indestructibility on a monster
                                // (e.g. "Cannot be destroyed by battle [with a Link Monster]")
                                // uses EFFECT_TYPE_SINGLE without SetRange(LOCATION_MZONE) in
                                // EDOPro Lua, so it does not project an AuraScope zone unless
                                // it applies to other controlled monsters, is mutual/count-limited,
                                // or combines with target/effect/unaffected immunity.
                                if has_oracle_card_protection {
                                    let is_pure_battle_indestructible = sub
                                        .is_battle_indestructible
                                        && !sub.is_mutual_or_count_battle_prot
                                        && !sub.is_each_monster_count_prot
                                        && !sub.is_unaffected
                                        && !sub.is_target_immune
                                        && !(sub.is_destruction_immune
                                            && !sent.is_destruction_replacement)
                                        && !sub.is_attack_target_immune;
                                    let is_continuous_other_monster_battle_prot = sub
                                        .is_battle_indestructible
                                        && !in_pendulum_block
                                        && !sent_in_activated_context
                                        && !sub.visual_steps.iter().any(|st| st.targets_self)
                                        && sub.location_semantics.has_event_trigger_if_prefix
                                        && !sub.queries.is_empty()
                                        && sub.location_semantics.explicit_from_controller
                                            != TargetController::SelfCard;
                                    let is_self_only_battle_prot = is_pure_battle_indestructible
                                        && !is_continuous_other_monster_battle_prot
                                        && !sub.location_semantics.is_plural_field_group
                                        && (card_type.is_some_and(|ct| ct.is_monster())
                                            || block_summons_self_as_trap_monster)
                                        && (matches!(
                                            sub.location_semantics.explicit_from_controller,
                                            TargetController::SelfCard | TargetController::Any
                                        ) || (sub.location_semantics.explicit_from_controller
                                            == TargetController::Either
                                            && sub.location_semantics.while_presence_zones_mask
                                                != 0));
                                    let is_temp_single_cond_prot = sub
                                        .location_semantics
                                        .has_temporary_duration
                                        && !sub.is_attack_target_immune
                                        && !is_continuous_other_monster_battle_prot
                                        && !sub.location_semantics.is_plural_field_group
                                        && sub.location_semantics.while_presence_zones_mask == 0
                                        && !(!sent_in_activated_context
                                            && sub_v.has_seq(&["the", "turn", "it", "is"]));
                                    let is_event_if_self_prot = sub_has_event_if_prefix
                                        && !sub.is_unaffected
                                        && !is_continuous_other_monster_battle_prot
                                        && sub.location_semantics.explicit_from_controller
                                            != TargetController::SelfControl
                                        && !sub.is_mutual_or_count_battle_prot
                                        && !sub.location_semantics.is_plural_field_group
                                        && sub.location_semantics.while_presence_zones_mask == 0;
                                    let is_activated_until_end_target_snapshot = sub
                                        .is_target_immune
                                        && !sub.is_unaffected
                                        && !sub.is_destruction_immune
                                        && !sub.is_battle_indestructible
                                        && !sub.is_attack_target_immune
                                        && sub.location_semantics.has_until_end_snapshot_duration
                                        && !is_bullet_sent
                                        && sub.location_semantics.while_presence_zones_mask == 0;
                                    let is_preamble_targeted_anaphoric_bullet = is_bullet_sent
                                        && preamble_targets
                                        && sub.location_semantics.is_anaphoric_object
                                        && !sub.location_semantics.is_plural_field_group
                                        && !sub_effective_equip_ctx
                                        && sub.location_semantics.while_presence_zones_mask == 0;
                                    let is_activated_battle_only_plural_prot =
                                        sent_in_activated_context
                                            && card_is_continuous_st
                                            && sub.is_battle_indestructible
                                            && !sub.is_destruction_immune
                                            && !sub.is_unaffected
                                            && !sub.is_target_immune
                                            && !sub.is_piercing
                                            && !sub.is_single_target_protection
                                            && !effective_cost_targets
                                            && sub.location_semantics.is_plural_field_group
                                            && sub.location_semantics.has_temporary_duration
                                            && !sub
                                                .location_semantics
                                                .has_until_end_snapshot_duration;
                                    let is_field_wide_activated_prot = sent_in_activated_context
                                        && (!sent_has_currently_controlled_snapshot
                                            || is_activated_battle_only_plural_prot)
                                        && !sub.is_resolve_negate_trigger
                                        && !sub.is_single_target_protection
                                        && !is_activated_until_end_target_snapshot
                                        && !(sub.is_attack_target_immune
                                            && !sub.is_field_wide_attack_lock)
                                        && (sub.is_each_monster_count_prot
                                            || is_activated_battle_only_plural_prot
                                            || (sub.location_semantics.while_presence_zones_mask
                                                != 0
                                                && (is_bullet_sent
                                                    || (card_type
                                                        .is_some_and(|ct| ct.is_monster())
                                                        && sub.is_battle_indestructible
                                                        && !sub
                                                            .location_semantics
                                                            .has_temporary_duration)))
                                            || (sub.location_semantics.is_plural_field_group
                                                && (!sub.location_semantics.is_anaphoric_object
                                                    || sub
                                                        .location_semantics
                                                        .explicit_from_controller
                                                        == TargetController::SelfControl))
                                            || (!effective_cost_targets
                                                && ((sub.is_attack_target_immune
                                                    && sub.is_field_wide_attack_lock)
                                                    || (sub.is_battle_indestructible
                                                        && sub
                                                            .location_semantics
                                                            .has_temporary_duration
                                                        && !sub
                                                            .location_semantics
                                                            .has_single_battle_duration
                                                        && sub
                                                            .location_semantics
                                                            .explicit_from_controller
                                                            == TargetController::OpponentControl
                                                        && !sub
                                                            .visual_steps
                                                            .iter()
                                                            .any(|st| st.targets_self))
                                                    || (!sub
                                                        .location_semantics
                                                        .is_anaphoric_object
                                                        && !sub
                                                            .location_semantics
                                                            .has_single_battle_duration
                                                        && sub
                                                            .location_semantics
                                                            .explicit_from_controller
                                                            == TargetController::SelfControl
                                                        && !sub
                                                            .visual_steps
                                                            .iter()
                                                            .any(|st| st.targets_self)))))
                                        && !is_self_only_battle_prot;
                                    let is_single_summoned_anaphoric_prot =
                                        !sent_in_activated_context
                                            && sent_has_active_move
                                            && sub.location_semantics.is_anaphoric_object
                                            && !sub.location_semantics.is_plural_field_group;
                                    let is_off_field_only_unaffected = sub.is_unaffected
                                        && !sub.is_target_immune
                                        && !sub.is_destruction_immune
                                        && !sub.is_battle_indestructible
                                        && !sub.is_attack_target_immune
                                        && non_field_src_only;
                                    if ((!sent_in_activated_context
                                        && !is_self_only_battle_prot
                                        && !is_temp_single_cond_prot
                                        && !is_event_if_self_prot
                                        && !is_preamble_targeted_anaphoric_bullet
                                        && !is_single_summoned_anaphoric_prot)
                                        || is_field_wide_activated_prot)
                                        && !is_off_field_only_unaffected
                                    {
                                        let off_field_target_shield = if sub.is_target_immune
                                            && !sub.is_unaffected
                                            && !sub.is_destruction_immune
                                            && !sub.is_battle_indestructible
                                        {
                                            sub.location_semantics.explicit_prohibition_zones_mask
                                                & (duel_zone_mask_bit(DuelZone::GY)
                                                    | duel_zone_mask_bit(DuelZone::Banished))
                                        } else {
                                            0
                                        };
                                        if off_field_target_shield != 0 {
                                            push_unique_zones_from_mask(
                                                off_field_target_shield,
                                                false,
                                                &mut state.aura_scope_zones,
                                            );
                                            let field_bits = duel_zone_mask_bit(DuelZone::Field)
                                                | duel_zone_mask_bit(DuelZone::MonsterZone)
                                                | duel_zone_mask_bit(DuelZone::SpellTrapZone);
                                            if (sub
                                                .location_semantics
                                                .explicit_prohibition_zones_mask
                                                & field_bits)
                                                != 0
                                            {
                                                push_unique_zone(
                                                    &mut state.aura_scope_zones,
                                                    DuelZone::MonsterZone,
                                                );
                                            }
                                        } else {
                                            push_unique_zone(
                                                &mut state.aura_scope_zones,
                                                DuelZone::MonsterZone,
                                            );
                                            if !sent_in_activated_context
                                                && matches!(
                                                    sub.polarity,
                                                    ClausePolarity::Prohibition
                                                        | ClausePolarity::Protection
                                                )
                                                && (sub
                                                    .location_semantics
                                                    .explicit_prohibition_zones_mask
                                                    & duel_zone_mask_bit(DuelZone::Deck))
                                                    != 0
                                            {
                                                push_unique_zone(
                                                    &mut state.aura_scope_zones,
                                                    DuelZone::Deck,
                                                );
                                            }
                                        }
                                    }
                                }
                                let is_single_equip_prot_sub = (sub_effective_equip_ctx
                                    || sub.is_continuous_equip_subject_rule)
                                    && (sub.is_continuous_equip_subject_rule
                                        || sub.location_semantics.is_anaphoric_object
                                        || !sub.location_semantics.is_plural_field_group);
                                let raw_scope = resolve_protection_scope(
                                    sent,
                                    sub,
                                    card_type,
                                    sub_effective_equip_ctx,
                                    link_markers,
                                );
                                let is_anaphoric_prot_inherit =
                                    sub.location_semantics.is_anaphoric_object
                                        && !sub.location_semantics.is_plural_field_group
                                        && !sub.is_linked_target_protection;
                                let scope = if is_anaphoric_prot_inherit {
                                    if let Some(prev_scope) = prior_sub_prot_scope {
                                        prev_scope
                                    } else if prev_sub_linked_subject {
                                        if let Some(markers) = link_markers {
                                            let mask = linked_mmz_slots_mask(markers);
                                            if mask != 0 {
                                                AuraScope::LinkedSlots(mask)
                                            } else {
                                                AuraScope::MultiCardGroup
                                            }
                                        } else {
                                            AuraScope::MultiCardGroup
                                        }
                                    } else if prev_sub_plural_group {
                                        AuraScope::MultiCardGroup
                                    } else {
                                        raw_scope
                                    }
                                } else {
                                    raw_scope
                                };
                                let inherited_self_card_prot = is_anaphoric_prot_inherit
                                    && scope == AuraScope::SingleCard
                                    && prior_sub_self_card_prot;
                                prior_sub_prot_scope = Some(scope);
                                prior_sub_self_card_prot =
                                    sub.is_self_card_protection || inherited_self_card_prot;
                                let is_self_or_equip_prot = scope == AuraScope::SingleCard
                                    && (sub.is_self_card_protection
                                        || inherited_self_card_prot
                                        || sub.is_self_attack_target_immune
                                        || sub.location_semantics.explicit_from_controller
                                            == TargetController::SelfCard
                                        || sub_effective_equip_ctx
                                        || sub.is_continuous_equip_subject_rule
                                        || sub.visual_steps.iter().any(|st| st.targets_self)
                                        || !sent
                                            .cost_or_target
                                            .as_ref()
                                            .is_some_and(|c| c.targets));
                                let fallback_zones: &[DuelZone] = if is_anaphoric_prot_inherit
                                    && !prior_sub_prot_zones.is_empty()
                                {
                                    &prior_sub_prot_zones
                                } else if is_bullet_sent
                                    && sent.cost_or_target.is_none()
                                    && !preamble_target_zones.is_empty()
                                {
                                    &preamble_target_zones
                                } else {
                                    &block_protection_zones
                                };
                                let has_explicit_field_zone_token = sub_toks.iter().any(|t| {
                                    !t.in_paren
                                        && t.tok == crate::lexer::Token::Zone(DuelZone::Field)
                                });
                                let raw_zones = infer_protection_zones(
                                    sent,
                                    sub,
                                    &sub_toks,
                                    fallback_zones,
                                    card_type,
                                    in_pendulum_block,
                                    is_self_or_equip_prot,
                                    sub_effective_equip_ctx,
                                    inherited_self_card_prot,
                                    is_bullet_sent && block_grants_monster_effect_bullets,
                                    has_explicit_field_zone_token,
                                );
                                let monster_only_protection =
                                    matches!(scope, AuraScope::LinkedSlots(_))
                                        || ((sub.is_battle_indestructible
                                            || sub.is_attack_target_immune
                                            || has_tribute_protection
                                            || has_control_switch_protection)
                                            && !sub.is_unaffected
                                            && !sub.is_target_immune
                                            && !(sub.is_destruction_immune
                                                && !sent.is_destruction_replacement)
                                            && !has_banish_protection);
                                let zones = normalize_protection_zones(
                                    raw_zones,
                                    card_type,
                                    monster_only_protection,
                                );
                                let is_field_zone_prot = zones.len() == 1
                                    && zones[0] == DuelZone::Field
                                    && (has_explicit_field_zone_token
                                        || has_subject_field_spell_tokens(&sub_toks)
                                        || sub.queries.iter().any(query_contains_field_spell));
                                let sides: &'static [BoardSide] =
                                    if is_single_equip_prot_sub && card_equips_opponent {
                                        &[BoardSide::Opponent]
                                    } else {
                                        resolve_protection_sides(
                                            sent,
                                            sub,
                                            &sub_toks,
                                            prev_sub_ctrl,
                                            is_field_zone_prot,
                                            prior_sub_prot_sides,
                                            prior_sub_took_control_to_player,
                                        )
                                    };
                                prior_sub_prot_zones = zones.clone();
                                prior_sub_prot_sides = Some(sides);
                                if emit_visual_aura {
                                    let emit_prot_flags =
                                        |shields: &mut Vec<AuraShieldSpec>,
                                         side: BoardSide,
                                         target: AuraShieldTarget,
                                         shield_scope: AuraScope,
                                         on_emz: bool| {
                                            if sub.is_unaffected {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::Unaffected,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if sub.is_target_immune {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::TargetImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if sub.is_destruction_immune
                                                && !sent.is_destruction_replacement
                                            {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::DestructionImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if sub.is_battle_indestructible {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::BattleIndestructible,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if sub.is_attack_target_immune {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::AttackTargetImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if has_banish_protection {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::BanishImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if has_tribute_protection {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::TributeImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                            if has_control_switch_protection {
                                                upsert_shield_anchored(
                                                    shields,
                                                    AuraProtectionKind::ControlSwitchImmune,
                                                    side,
                                                    target,
                                                    shield_scope,
                                                    on_emz,
                                                );
                                            }
                                        };
                                    for &side in sides {
                                        for &z in &zones {
                                            let target = AuraShieldTarget::Zone(z);
                                            let zone_scope = if scope == AuraScope::SingleCard
                                                && is_self_or_equip_prot
                                                && !in_pendulum_block
                                                && !sub_effective_equip_ctx
                                                && !sub.is_continuous_equip_subject_rule
                                                && card_type.is_some_and(|ct| ct.is_monster())
                                                && z != DuelZone::MonsterZone
                                            {
                                                AuraScope::EntireZone
                                            } else {
                                                scope
                                            };
                                            let on_emz = self_aura_anchors_to_emz
                                                && zone_scope == AuraScope::SingleCard
                                                && is_self_or_equip_prot
                                                && !sub_effective_equip_ctx
                                                && !sub.is_continuous_equip_subject_rule
                                                && side == BoardSide::Player
                                                && z == DuelZone::MonsterZone;
                                            emit_prot_flags(
                                                &mut state.shields,
                                                side,
                                                target,
                                                zone_scope,
                                                on_emz,
                                            );
                                        }
                                    }
                                    // Coexisting self + linked protection (e.g. `Geonator Transverser`:
                                    // `"This linked card and monsters it points to cannot be destroyed..."`)
                                    // emits BOTH the LinkedSlots MMZ shield AND this card's own EMZ SingleCard shield.
                                    if matches!(scope, AuraScope::LinkedSlots(_))
                                        && sub.is_self_card_protection
                                        && !sub_effective_equip_ctx
                                        && !sub.is_continuous_equip_subject_rule
                                    {
                                        emit_prot_flags(
                                            &mut state.shields,
                                            BoardSide::Player,
                                            AuraShieldTarget::Zone(DuelZone::MonsterZone),
                                            AuraScope::SingleCard,
                                            self_aura_anchors_to_emz,
                                        );
                                    }
                                }
                            }

                            if has_damage_prevention {
                                // Only project MonsterZone for Equip or field-monster battle-damage
                                // prevention auras — exclude self-only battle damage avoidance
                                // ("battles/attacks involving this card" -> EFFECT_TYPE_SINGLE) and
                                // player-level effect damage prevention (EFFECT_FLAG_PLAYER_TARGET).
                                if ((!sent_in_activated_context
                                    && !sent.resolution.starts_with_you_can
                                    && !sub.location_semantics.has_temporary_duration
                                    && (effective_equip_ctx
                                        || matches!(
                                            sub.location_semantics.explicit_from_controller,
                                            TargetController::SelfControl
                                                | TargetController::AllOnField
                                        )))
                                    || (sent_in_activated_context
                                        && sub.location_semantics.is_plural_field_group
                                        && sub.location_semantics.explicit_from_controller
                                            == TargetController::SelfControl))
                                    && !sub.is_damage_prevention_self_battle
                                    && !sub.is_damage_prevention_player_effect
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                                if emit_visual_aura {
                                    let dmg_sides = resolve_damage_prevention_sides(sub);
                                    for &side in dmg_sides {
                                        upsert_shield(
                                            &mut state.shields,
                                            AuraProtectionKind::DamagePrevention,
                                            side,
                                            AuraShieldTarget::PlayerLp,
                                            AuraScope::EntireZone,
                                        );
                                    }
                                }
                            }

                            // 4. Physical Zone Locks (Kashtira Shangri-Ira, Ojama King, Ground Collapse,
                            //    Ninjitsu Art of Shadow Sealing, Vorticular Drumgon, Number 57, Ghostrick
                            //    Socuteboss, Spring, Seismic Shockwave, Crooked Crown, Phantom Dragon)
                            if !sub.is_visual_zone_lock {
                                let mut sub_sel_zones: Vec<DuelZone> = Vec::with_capacity(2);
                                for t in &sub_toks {
                                    if t.in_paren {
                                        continue;
                                    }
                                    if let crate::lexer::Token::Zone(
                                        z @ (DuelZone::MonsterZone | DuelZone::SpellTrapZone),
                                    ) = t.tok
                                    {
                                        push_unique_zone(&mut sub_sel_zones, z);
                                    }
                                }
                                if !sub_sel_zones.is_empty()
                                    && (sub.selected_zone_count > 0
                                        || sub_v.has_any_word(&["unused", "choose", "select"]))
                                {
                                    block_zone_sel_zones = sub_sel_zones;
                                    if sub.selected_zone_count > 0 {
                                        block_zone_sel_count =
                                            block_zone_sel_count.max(sub.selected_zone_count);
                                    }
                                    if sub_v.has_any_word(&["opponent", "opponent's"]) {
                                        block_zone_sel_ctrl =
                                            Some(TargetController::OpponentControl);
                                    } else if sub_v.has_any_seq(&[
                                        &["your", "main", "monster"],
                                        &["your", "monster"],
                                        &["your", "spell"],
                                        &["your", "unused"],
                                        &["your", "pendulum"],
                                    ]) {
                                        block_zone_sel_ctrl = Some(TargetController::SelfControl);
                                    } else {
                                        block_zone_sel_ctrl = Some(TargetController::AllOnField);
                                    }
                                    card_zone_sel_ctrl = block_zone_sel_ctrl;
                                    card_zone_sel_zones = block_zone_sel_zones.clone();
                                }
                            }
                            let cost_zone_lock = sent.cost_or_target.as_ref().is_some_and(|c| {
                                !c.targets
                                    && c.visual_steps.is_empty()
                                    && c.target_item_class != AffectedItemClass::Unspecified
                            }) && sub.polarity == ClausePolarity::Prohibition
                                && !sub.is_self_lock
                                && !sub.is_attack_lock
                                && !sub.is_activation_prohibition
                                && !sub.is_direct_summon_prohibition
                                && !sub.is_summon_lock
                                && !sub.is_banish_prohibition
                                && !sub.is_material_lock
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

                            let visual_zone_lock =
                                sub.is_visual_zone_lock && !has_protection && !sub.is_unrespondable;

                            let mut emitted_visual_zone_lock = false;
                            if cost_zone_lock || prior_selection_zone_lock || visual_zone_lock {
                                let mut zones: Vec<DuelZone> = Vec::with_capacity(2);
                                if visual_zone_lock {
                                    let effective_sel_zones = if !block_zone_sel_zones.is_empty() {
                                        &block_zone_sel_zones
                                    } else {
                                        &card_zone_sel_zones
                                    };
                                    let references_chosen_zone = !effective_sel_zones.is_empty()
                                        && (sub_v.has_any_seq(&[
                                            &["that", "zone"],
                                            &["that", "chosen", "zone"],
                                            &["that", "unused", "zone"],
                                            &["those", "zones"],
                                            &["those", "unused", "zones"],
                                        ]) || (sub
                                            .location_semantics
                                            .while_presence_zones_mask
                                            != 0
                                            && sub.location_semantics.is_anaphoric_object));
                                    if references_chosen_zone {
                                        zones.extend_from_slice(effective_sel_zones);
                                    } else {
                                        for t in &sub_toks {
                                            if t.in_paren {
                                                continue;
                                            }
                                            if let crate::lexer::Token::Zone(
                                                z @ (DuelZone::MonsterZone
                                                | DuelZone::SpellTrapZone),
                                            ) = t.tok
                                            {
                                                if (sub
                                                    .location_semantics
                                                    .while_presence_zones_mask
                                                    & duel_zone_mask_bit(z))
                                                    == 0
                                                {
                                                    push_unique_zone(&mut zones, z);
                                                }
                                            }
                                        }
                                        if zones.is_empty() && !effective_sel_zones.is_empty() {
                                            zones.extend_from_slice(effective_sel_zones);
                                        }
                                    }
                                }
                                if zones.is_empty() {
                                    zones = infer_sub_clause_zones(
                                        sent,
                                        sub,
                                        &block_inferred_zones,
                                        card_type,
                                        false,
                                    );
                                }
                                zones.retain(|z| {
                                    matches!(z, DuelZone::MonsterZone | DuelZone::SpellTrapZone)
                                });
                                if zones.is_empty() {
                                    zones.push(DuelZone::MonsterZone);
                                }

                                let is_linked_zone_lock = sub_v.has_any_seq(&[
                                    &["this", "card", "points", "to"],
                                    &["zones", "this", "card", "points", "to"],
                                ]);
                                let sub_mentions_opp =
                                    sub_v.has_any_word(&["opponent", "opponent's"]);
                                let sub_mentions_your_zone = !sub_mentions_opp
                                    && sub_v.has_any_seq(&[
                                        &["your", "monster"],
                                        &["your", "main", "monster"],
                                        &["your", "unused"],
                                        &["your", "spell"],
                                    ]);
                                let sides: &'static [BoardSide] = if sub_mentions_opp {
                                    &[BoardSide::Opponent]
                                } else if sub_mentions_your_zone {
                                    &[BoardSide::Player]
                                } else if is_linked_zone_lock {
                                    if let Some(m) = link_markers {
                                        let points_opp = m.intersects(
                                            LinkMarkers::TOP_LEFT
                                                | LinkMarkers::TOP
                                                | LinkMarkers::TOP_RIGHT,
                                        );
                                        let points_player = m.intersects(
                                            LinkMarkers::BOTTOM_LEFT
                                                | LinkMarkers::BOTTOM
                                                | LinkMarkers::BOTTOM_RIGHT
                                                | LinkMarkers::LEFT
                                                | LinkMarkers::RIGHT,
                                        );
                                        match (points_player, points_opp) {
                                            (true, true) => {
                                                &[BoardSide::Player, BoardSide::Opponent]
                                            }
                                            (false, true) => &[BoardSide::Opponent],
                                            _ => &[BoardSide::Player],
                                        }
                                    } else {
                                        &[BoardSide::Player]
                                    }
                                } else {
                                    let cond_opp_zone_ctrl =
                                        sent.condition.as_ref().and_then(|c| {
                                            let cond_toks = crate::lexer::tokenize_psct(
                                                c.span.slice(&doc.raw_text),
                                            );
                                            let cond_v = crate::lexer::ClauseTokenView::from_tokens(
                                                &cond_toks,
                                            );
                                            if cond_v.has_any_seq(&[
                                                &["opponent's", "main", "monster"],
                                                &["opponent's", "monster"],
                                                &["opponent's", "spell"],
                                                &["opponent", "controls"],
                                            ]) {
                                                Some(TargetController::OpponentControl)
                                            } else {
                                                None
                                            }
                                        });
                                    let inherited_ctrl = if prior_selection_zone_lock {
                                        prior_empty_selection_ctrl
                                    } else if block_zone_sel_ctrl.is_some() {
                                        block_zone_sel_ctrl
                                    } else if cond_opp_zone_ctrl.is_some() {
                                        cond_opp_zone_ctrl
                                    } else if prev_sent_target_ctrl.is_some() {
                                        prev_sent_target_ctrl
                                    } else if visual_zone_lock {
                                        card_zone_sel_ctrl.or(card_prior_target_ctrl)
                                    } else {
                                        None
                                    };
                                    match inherited_ctrl {
                                        Some(TargetController::OpponentControl) => {
                                            &[BoardSide::Opponent]
                                        }
                                        Some(
                                            TargetController::SelfControl
                                            | TargetController::SelfCard,
                                        ) => &[BoardSide::Player],
                                        Some(
                                            TargetController::AllOnField | TargetController::Either,
                                        ) => &[BoardSide::Player, BoardSide::Opponent],
                                        _ => resolve_floodgate_sides(sent, sub, inherited_ctrl),
                                    }
                                };
                                let total_slot_count: u8 = if sub.selected_zone_count > 0 {
                                    sub.selected_zone_count
                                } else if cost_zone_lock {
                                    sent.cost_or_target
                                        .as_ref()
                                        .map(|c| c.selected_zone_count)
                                        .unwrap_or(0)
                                        .max(1)
                                } else if block_zone_sel_count > 0 {
                                    block_zone_sel_count
                                } else if prior_empty_selection_count > 0 {
                                    prior_empty_selection_count
                                } else if is_linked_zone_lock {
                                    link_markers
                                        .map(|m| (m.bits().count_ones() as u8).clamp(1, 5))
                                        .unwrap_or(1)
                                } else {
                                    1
                                };
                                // When a total-count ZoneLock targets either field (`AllOnField`,
                                // e.g. Ground Collapse `"Select 2 Main Monster Zones on the field"`),
                                // split across both sides so total sealed slots equal `total_slot_count`
                                // instead of duplicating 2N sealed slots.
                                let per_side_slots: u8 =
                                    if sides.len() == 2 && total_slot_count >= 2 {
                                        (total_slot_count / 2).max(1)
                                    } else {
                                        total_slot_count
                                    };
                                for &side in sides {
                                    for &z in &zones {
                                        if matches!(
                                            z,
                                            DuelZone::MonsterZone | DuelZone::SpellTrapZone
                                        ) {
                                            if emit_visual_aura {
                                                upsert_lock(
                                                    &mut state.locks,
                                                    AuraFloodgateKind::ZoneLock,
                                                    side,
                                                    z,
                                                    false,
                                                    per_side_slots,
                                                    AuraScope::EntireZone,
                                                );
                                                emitted_visual_zone_lock = true;
                                            }
                                            if (cost_zone_lock || prior_selection_zone_lock)
                                                && !sent_in_activated_context
                                            {
                                                push_unique_zone(&mut state.aura_scope_zones, z);
                                            }
                                        }
                                    }
                                }
                                if emit_visual_aura {
                                    if let Some(exp) = sub_temp_expiry {
                                        for lk in &mut state.locks[sub_locks_before..] {
                                            if lk.duration_expiry.is_none() {
                                                lk.duration_expiry = Some(exp);
                                            }
                                        }
                                    }
                                }
                                if cost_zone_lock || prior_selection_zone_lock {
                                    continue;
                                }
                            }

                            // 5. Floodgates & Self-Locks
                            if sub.is_unreleasable
                                && ((!sent_in_activated_context
                                    && !sub.location_semantics.has_temporary_duration)
                                    || (sub.location_semantics.while_presence_zones_mask != 0
                                        && !sub.location_semantics.has_temporary_duration)
                                    || (sub.location_semantics.is_plural_field_group
                                        && !sent_has_currently_controlled_snapshot
                                        && !sub.location_semantics.has_until_end_snapshot_duration))
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            let explicit_proh_zone_mask =
                                sub.location_semantics.explicit_prohibition_zones_mask;
                            if sub.is_field_activation_lock
                                && !sent_has_currently_controlled_snapshot
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if sub.is_self_lock
                                && !sent_in_activated_context
                                && !sent_has_currently_controlled_snapshot
                                && !sub.location_semantics.has_temporary_duration
                                && sub.polarity == ClausePolarity::Prohibition
                                && (explicit_proh_zone_mask
                                    & (duel_zone_mask_bit(DuelZone::MonsterZone)
                                        | duel_zone_mask_bit(DuelZone::Field)))
                                    != 0
                                && sub.visual_steps.is_empty()
                                && !sub_has_active_move
                                && sub.location_semantics.explicit_from_controller
                                    != TargetController::SelfCard
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            if !sent_in_activated_context
                                && !sub.is_self_lock
                                && !sub.is_floodgate
                                && (explicit_proh_zone_mask
                                    & duel_zone_mask_bit(DuelZone::ExtraDeck))
                                    != 0
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                            }
                            if !sent_in_activated_context
                                && !sub.is_self_lock
                                && !sub.is_floodgate
                                && sub.is_summon_lock
                                && (explicit_proh_zone_mask & duel_zone_mask_bit(DuelZone::Hand))
                                    != 0
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                            }
                            if sub.is_self_lock
                                && !sent_has_currently_controlled_snapshot
                                && (explicit_proh_zone_mask
                                    & duel_zone_mask_bit(DuelZone::ExtraDeck))
                                    != 0
                            {
                                push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                            }
                            let mut emitted_lock_for_sub = emitted_visual_zone_lock;
                            let is_anaphoric_opp_attack_lock = sub.is_attack_lock
                                && !sub.is_field_wide_attack_lock
                                && !prior_sub_took_control_to_player
                                && !matches!(
                                    sub.location_semantics.explicit_from_controller,
                                    TargetController::SelfCard | TargetController::SelfControl
                                )
                                && (sub.location_semantics.is_anaphoric_object
                                    || sub_v.has_seq(&["it", "cannot", "attack"])
                                    || sub_v.starts_with_seq(&["they", "cannot", "attack"])
                                    || sub_v.has_seq(&["it", "cannot", "declare", "an", "attack"])
                                    || sub_v.starts_with_seq(&[
                                        "they", "cannot", "declare", "an", "attack",
                                    ]))
                                && (sent.cost_or_target.as_ref().is_some_and(|c| {
                                    c.target_controller == TargetController::OpponentControl
                                }) || block_zone_sel_ctrl
                                    == Some(TargetController::OpponentControl)
                                    || prev_sent_target_ctrl
                                        == Some(TargetController::OpponentControl));
                            if is_anaphoric_opp_attack_lock {
                                if emit_visual_aura && !sub.is_zone_select_eligibility_rule {
                                    let opp_scope = if sub.location_semantics.is_plural_field_group
                                        || sub_v.starts_with_seq(&["they", "cannot"])
                                    {
                                        AuraScope::MultiCardGroup
                                    } else {
                                        AuraScope::SingleCard
                                    };
                                    upsert_lock_anchored(
                                        &mut state.locks,
                                        AuraFloodgateKind::AttackLock,
                                        BoardSide::Opponent,
                                        DuelZone::MonsterZone,
                                        false,
                                        0,
                                        opp_scope,
                                        false,
                                    );
                                    emitted_lock_for_sub = true;
                                }
                            } else if sub.is_self_lock
                                && sub.location_semantics.explicit_from_controller
                                    != TargetController::OpponentControl
                            {
                                let zones = infer_self_lock_zones(sub);
                                let kind = classify_floodgate_kind(sub, &zones);
                                let scope = resolve_self_lock_scope(sub);
                                let has_ed_summon_lock =
                                    sub.is_direct_summon_prohibition || sub.is_summon_lock;
                                let has_stolen_activation_lock = prior_sub_took_control_to_player
                                    && sub.is_activation_prohibition
                                    && (sub.location_semantics.is_anaphoric_object
                                        || sub_v.has_any_seq(&[
                                            &["it", "cannot"],
                                            &["it", "can't"],
                                            &["they", "cannot"],
                                            &["they", "can't"],
                                        ]));
                                if emit_visual_aura && !sub.is_zone_select_eligibility_rule {
                                    for &z in &zones {
                                        let (zone_kind, zone_scope) = if z == DuelZone::ExtraDeck
                                            && has_ed_summon_lock
                                        {
                                            (AuraFloodgateKind::SummonLock, AuraScope::EntireZone)
                                        } else if z == DuelZone::MonsterZone
                                            && has_stolen_activation_lock
                                        {
                                            (
                                                AuraFloodgateKind::ActivationLock,
                                                AuraScope::SingleCard,
                                            )
                                        } else {
                                            (kind, scope)
                                        };
                                        let is_anaphoric_lock_sub = (sub
                                            .location_semantics
                                            .is_anaphoric_object
                                            || sub.polarity == ClausePolarity::SelfSummonDrawback
                                            || sub_v.has_any_seq(&[
                                                &["it", "cannot"],
                                                &["it", "can't"],
                                                &["they", "cannot"],
                                                &["they", "can't"],
                                                &["that", "monster", "cannot"],
                                                &["those", "monsters", "cannot"],
                                            ]))
                                            && sub.location_semantics.explicit_from_controller
                                                != TargetController::SelfCard;
                                        let anchor_to_emz = if is_anaphoric_lock_sub {
                                            active_summons_any_to_emz
                                        } else {
                                            self_aura_anchors_to_emz
                                        };
                                        let on_emz = !prior_sub_took_control_to_player
                                            && anchor_to_emz
                                            && zone_scope == AuraScope::SingleCard
                                            && z == DuelZone::MonsterZone;
                                        upsert_lock_anchored(
                                            &mut state.locks,
                                            zone_kind,
                                            BoardSide::Player,
                                            z,
                                            true,
                                            0,
                                            zone_scope,
                                            on_emz,
                                        );
                                        if z == DuelZone::MonsterZone
                                            && sub.is_attack_lock
                                            && sub.is_activation_prohibition
                                        {
                                            let peer_kind = match zone_kind {
                                                AuraFloodgateKind::ActivationLock => {
                                                    Some(AuraFloodgateKind::AttackLock)
                                                }
                                                AuraFloodgateKind::AttackLock => {
                                                    Some(AuraFloodgateKind::ActivationLock)
                                                }
                                                _ => None,
                                            };
                                            if let Some(pk) = peer_kind {
                                                upsert_lock_anchored(
                                                    &mut state.locks,
                                                    pk,
                                                    BoardSide::Player,
                                                    DuelZone::MonsterZone,
                                                    true,
                                                    0,
                                                    zone_scope,
                                                    on_emz,
                                                );
                                            }
                                        }
                                    }
                                    if !zones.contains(&DuelZone::MonsterZone) {
                                        if has_stolen_activation_lock {
                                            upsert_lock_anchored(
                                                &mut state.locks,
                                                AuraFloodgateKind::ActivationLock,
                                                BoardSide::Player,
                                                DuelZone::MonsterZone,
                                                true,
                                                0,
                                                AuraScope::SingleCard,
                                                false,
                                            );
                                            if sub.is_attack_lock {
                                                upsert_lock_anchored(
                                                    &mut state.locks,
                                                    AuraFloodgateKind::AttackLock,
                                                    BoardSide::Player,
                                                    DuelZone::MonsterZone,
                                                    true,
                                                    0,
                                                    AuraScope::SingleCard,
                                                    false,
                                                );
                                            }
                                        } else if has_ed_summon_lock && sub.is_attack_lock {
                                            upsert_lock_anchored(
                                                &mut state.locks,
                                                AuraFloodgateKind::AttackLock,
                                                BoardSide::Player,
                                                DuelZone::MonsterZone,
                                                true,
                                                0,
                                                scope,
                                                false,
                                            );
                                        }
                                    }
                                    emitted_lock_for_sub = true;
                                }
                                // Project grammatically explicit prohibition zones from
                                // ProhibitionCannot frames (ExtraDeck always; Deck/Hand/GY/Banished
                                // on prohibition clauses; Field/MonsterZone only when paired with
                                // an activation lock like `Rite of Aramesir`).
                                let self_lock_zone_filter = if sub.is_field_activation_lock {
                                    explicit_proh_zone_mask
                                        & (duel_zone_mask_bit(DuelZone::Field)
                                            | duel_zone_mask_bit(DuelZone::MonsterZone)
                                            | duel_zone_mask_bit(DuelZone::SpellTrapZone))
                                } else if sub.passive_negate_scope != NegateScope::None {
                                    explicit_proh_zone_mask
                                } else {
                                    explicit_proh_zone_mask
                                        & !(duel_zone_mask_bit(DuelZone::Field)
                                            | duel_zone_mask_bit(DuelZone::MonsterZone)
                                            | duel_zone_mask_bit(DuelZone::SpellTrapZone))
                                };
                                if !sent_has_currently_controlled_snapshot
                                    && self_lock_zone_filter != 0
                                {
                                    let final_mask = if sub.polarity == ClausePolarity::Prohibition
                                        && !sub_has_active_move
                                        && sub.visual_steps.is_empty()
                                    {
                                        self_lock_zone_filter
                                    } else if sub.is_summon_lock {
                                        self_lock_zone_filter
                                            & (duel_zone_mask_bit(DuelZone::ExtraDeck)
                                                | duel_zone_mask_bit(DuelZone::Hand))
                                    } else {
                                        self_lock_zone_filter
                                            & duel_zone_mask_bit(DuelZone::ExtraDeck)
                                    };
                                    if final_mask != 0 {
                                        push_unique_zones_from_mask(
                                            final_mask,
                                            false,
                                            &mut state.aura_scope_zones,
                                        );
                                    }
                                }
                                if !sent_has_currently_controlled_snapshot
                                    && sub.is_field_activation_lock
                                    && self_lock_zone_filter == 0
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                                if !sent_in_activated_context
                                    && !sub.location_semantics.has_temporary_duration
                                    && !sent_has_currently_controlled_snapshot
                                    && kind != AuraFloodgateKind::SummonLock
                                    && sent_is_persistent_target_activation
                                    && explicit_proh_zone_mask == 0
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                                if ((!sent_in_activated_context
                                    && !sub.location_semantics.has_temporary_duration
                                    && (card_is_continuous_st
                                        || card_is_field_spell
                                        || sub_effective_equip_ctx))
                                    || (sub.location_semantics.has_temporary_duration
                                        && sub.location_semantics.is_plural_field_group))
                                    && !sent_has_currently_controlled_snapshot
                                    && sub.passive_negate_scope == NegateScope::BoardCardEffects
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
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
                                let is_anaphoric_floodgate_target =
                                    sub.location_semantics.is_anaphoric_object
                                        || (prev_sub_plural_group
                                            && sub_v.has_any_seq(&[
                                                &["activate", "their", "effects"],
                                                &["activate", "its", "effects"],
                                                &["activate", "its", "effect"],
                                            ]));
                                let sides = resolve_floodgate_sides(
                                    sent,
                                    sub,
                                    if is_anaphoric_floodgate_target {
                                        prev_sub_ctrl
                                    } else {
                                        None
                                    },
                                );
                                let emit_coordinated_summon_lock = kind
                                    == AuraFloodgateKind::AttackLock
                                    && (sub.is_direct_summon_prohibition || sub.is_summon_lock)
                                    && !sub.is_attack_target_immune;
                                let emit_coordinated_attack_lock = kind
                                    == AuraFloodgateKind::ActivationLock
                                    && sub.is_attack_lock
                                    && !sub.is_attack_target_immune;
                                if emit_visual_aura && !emitted_visual_zone_lock {
                                    for &side in sides {
                                        for &z in &zones {
                                            upsert_lock(
                                                &mut state.locks,
                                                kind,
                                                side,
                                                z,
                                                false,
                                                0,
                                                AuraScope::EntireZone,
                                            );
                                            if emit_coordinated_summon_lock
                                                && !state.locks.iter().any(|l| {
                                                    l.kind == AuraFloodgateKind::SummonLock
                                                        && l.side == side
                                                        && l.zone == z
                                                        && !l.is_self_lock
                                                })
                                            {
                                                state.locks.push(AuraLockSpec {
                                                    kind: AuraFloodgateKind::SummonLock,
                                                    side,
                                                    zone: z,
                                                    is_self_lock: false,
                                                    locked_slot_count: 0,
                                                    scope: AuraScope::EntireZone,
                                                    on_emz: false,
                                                    duration_expiry: None,
                                                });
                                            }
                                        }
                                        if emit_coordinated_attack_lock {
                                            upsert_lock(
                                                &mut state.locks,
                                                AuraFloodgateKind::AttackLock,
                                                side,
                                                DuelZone::MonsterZone,
                                                false,
                                                0,
                                                AuraScope::EntireZone,
                                            );
                                        }
                                    }
                                    emitted_lock_for_sub = true;
                                }
                                // Project strictly grammatically explicit zones from ProhibitionCannot
                                // frames (no fallback leaks from cost/cond/affirmative clauses).
                                let is_anaphoric_activated_proh = sent_in_activated_context
                                    && sub.location_semantics.is_anaphoric_object
                                    && !sub.is_field_activation_lock
                                    && (explicit_proh_zone_mask
                                        & duel_zone_mask_bit(DuelZone::ExtraDeck))
                                        == 0;
                                if !sent_has_currently_controlled_snapshot
                                    && !is_anaphoric_activated_proh
                                {
                                    let mut floodgate_proh_mask =
                                        if sub.polarity == ClausePolarity::Prohibition {
                                            explicit_proh_zone_mask
                                        } else {
                                            explicit_proh_zone_mask
                                                & duel_zone_mask_bit(DuelZone::ExtraDeck)
                                        };
                                    if sent_in_activated_context
                                        && (sub.location_semantics.has_until_end_snapshot_duration
                                            || (!card_can_have_continuous_aura
                                                && sub.is_summon_lock
                                                && sub.location_semantics.has_temporary_duration))
                                        && !sub.is_field_activation_lock
                                    {
                                        floodgate_proh_mask &=
                                            !(duel_zone_mask_bit(DuelZone::MonsterZone)
                                                | duel_zone_mask_bit(DuelZone::Field)
                                                | duel_zone_mask_bit(DuelZone::SpellTrapZone));
                                    }
                                    if sub.visual_steps.iter().any(|st| {
                                        st.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                                            && st.is_self_summon_drawback
                                    }) {
                                        floodgate_proh_mask &= !duel_zone_mask_bit(DuelZone::Deck);
                                    }
                                    push_unique_zones_from_mask(
                                        floodgate_proh_mask,
                                        false,
                                        &mut state.aura_scope_zones,
                                    );
                                }
                                if sub
                                    .visual_steps
                                    .iter()
                                    .any(|st| st.move_reason == Some(MoveReason::Banish))
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::Banished,
                                    );
                                }
                                if !sent_has_currently_controlled_snapshot
                                    && (sub.passive_negate_scope == NegateScope::BoardCardEffects
                                        || sub.is_field_activation_lock)
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                                if !sent_in_activated_context
                                    && !sub.location_semantics.has_temporary_duration
                                    && !sub.is_self_lock
                                    && !sent_has_currently_controlled_snapshot
                                    && kind != AuraFloodgateKind::SummonLock
                                    && ((sub_effective_equip_ctx
                                        || sent_is_persistent_target_activation
                                        || (sub.is_attack_lock
                                            && (card_is_field_spell || card_is_continuous_st)))
                                        && explicit_proh_zone_mask == 0)
                                    && (sub_effective_equip_ctx
                                        || card_is_continuous_st
                                        || card_is_field_spell
                                        || sub.location_semantics.explicit_from_controller
                                            != TargetController::SelfCard)
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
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
                                let kind = if sub.is_activation_prohibition {
                                    AuraFloodgateKind::ActivationLock
                                } else {
                                    AuraFloodgateKind::EffectNegate
                                };
                                if emit_visual_aura {
                                    for &side in sides {
                                        for &z in &zones {
                                            upsert_lock(
                                                &mut state.locks,
                                                kind,
                                                side,
                                                z,
                                                false,
                                                0,
                                                AuraScope::EntireZone,
                                            );
                                        }
                                    }
                                    emitted_lock_for_sub = true;
                                }
                                if explicit_proh_zone_mask != 0 {
                                    push_unique_zones_from_mask(
                                        explicit_proh_zone_mask,
                                        false,
                                        &mut state.aura_scope_zones,
                                    );
                                } else if sub.passive_negate_scope == NegateScope::BoardCardEffects
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            } else if !sent_in_activated_context
                                && sub.polarity == ClausePolarity::Prohibition
                                && !has_protection
                                && !sub.is_unrespondable
                                && !sub.is_self_lock
                                && !(sub.location_semantics.is_anaphoric_object
                                    && (sub.location_semantics.while_presence_zones_mask
                                        & duel_zone_mask_bit(DuelZone::Banished))
                                        != 0)
                            {
                                // Continuous non-activated card prohibition with explicit presence
                                // or board zone (e.g. Summoner Monk "While this card is face-up on
                                // the field, it cannot be Tributed", Vorticular Drumgon "the unused
                                // Monster Zones this card points to cannot be used").
                                let prob_mask = explicit_proh_zone_mask
                                    | sub.location_semantics.while_presence_zones_mask;
                                if prob_mask != 0 {
                                    push_unique_zones_from_mask(
                                        prob_mask,
                                        false,
                                        &mut state.aura_scope_zones,
                                    );
                                } else if (effective_equip_ctx
                                    || sent_is_persistent_target_activation)
                                    && !sub.location_semantics.has_temporary_duration
                                {
                                    push_unique_zone(
                                        &mut state.aura_scope_zones,
                                        DuelZone::MonsterZone,
                                    );
                                }
                            }
                            if sub.is_field_wide_attack_lock
                                || (!sub.location_semantics.is_currently_controlled_snapshot
                                    && sub.is_attack_lock
                                    && (sub_effective_equip_ctx
                                        || sent_is_persistent_target_activation)
                                    && !sub.location_semantics.has_temporary_duration)
                            {
                                push_unique_zone(
                                    &mut state.aura_scope_zones,
                                    DuelZone::MonsterZone,
                                );
                            }
                            // Field-wide / continuous AttackLock barriers (`Swords of Revealing Light`,
                            // `Messenger of Peace`) that did not enter the `sub.is_floodgate` branch.
                            // Positive forced-attack rules (`must attack` without a prohibition verb)
                            // are modeled as `BattleModifier::RedirectOrForceAttack`, not `NO ATTACK`.
                            let is_positive_must_attack_only = sub_v.has_seq(&["must", "attack"])
                                && !sub_v.has_any_word(&["cannot", "can't"])
                                && !sub_v.has_seq(&["only", "target"])
                                && !sub_v.has_seq(&["only", "attack"]);
                            let is_equip_single_attack_lock = (sub_effective_equip_ctx
                                || sub.is_continuous_equip_subject_rule)
                                && !sub.is_field_wide_attack_lock
                                && !sub.location_semantics.is_plural_field_group
                                && !is_positive_must_attack_only
                                && sub_v.has_any_seq(&[
                                    &["cannot", "attack"],
                                    &["can't", "attack"],
                                    &["cannot", "declare", "an", "attack"],
                                    &["cannot", "declare", "attacks"],
                                ]);
                            if !emitted_lock_for_sub && sub.is_material_lock && emit_visual_aura {
                                let prior_target_ctrl = sent
                                    .cost_or_target
                                    .as_ref()
                                    .filter(|c| c.targets && c.target_controller.is_specified())
                                    .map(|c| c.target_controller)
                                    .or(prev_sub_ctrl)
                                    .or(prev_sent_target_ctrl)
                                    .or(card_prior_target_ctrl);
                                let mat_ctrl = if sub.location_semantics.is_anaphoric_object
                                    && prior_sub_took_control_to_player
                                {
                                    TargetController::SelfControl
                                } else if sub.location_semantics.is_anaphoric_object
                                    && prior_target_ctrl == Some(TargetController::OpponentControl)
                                {
                                    TargetController::OpponentControl
                                } else if sub
                                    .location_semantics
                                    .explicit_from_controller
                                    .is_specified()
                                {
                                    sub.location_semantics.explicit_from_controller
                                } else if sub.location_semantics.is_plural_field_group
                                    && !sub.location_semantics.is_anaphoric_object
                                    && !has_player_possessive_protection_subject(&sub_toks)
                                {
                                    TargetController::AllOnField
                                } else if let Some(cost) = &sent.cost_or_target {
                                    if cost.target_controller.is_specified() {
                                        cost.target_controller
                                    } else {
                                        prior_target_ctrl.unwrap_or(TargetController::SelfControl)
                                    }
                                } else {
                                    prior_target_ctrl.unwrap_or(TargetController::SelfControl)
                                };
                                let is_self_mat = matches!(
                                    mat_ctrl,
                                    TargetController::SelfCard | TargetController::SelfControl
                                );
                                let mat_sides: &[BoardSide] = match mat_ctrl {
                                    TargetController::OpponentControl => &[BoardSide::Opponent],
                                    TargetController::AllOnField | TargetController::Either => {
                                        &[BoardSide::Player, BoardSide::Opponent]
                                    }
                                    _ => &[BoardSide::Player],
                                };
                                let mat_scope = if sub.location_semantics.is_plural_field_group {
                                    AuraScope::MultiCardGroup
                                } else {
                                    AuraScope::SingleCard
                                };
                                for &side in mat_sides {
                                    let is_anaphoric_lock_sub =
                                        (sub.location_semantics.is_anaphoric_object
                                            || sub.polarity == ClausePolarity::SelfSummonDrawback
                                            || sub_v.has_any_seq(&[
                                                &["it", "cannot"],
                                                &["it", "can't"],
                                                &["they", "cannot"],
                                                &["they", "can't"],
                                                &["that", "monster", "cannot"],
                                                &["those", "monsters", "cannot"],
                                            ]))
                                            && sub.location_semantics.explicit_from_controller
                                                != TargetController::SelfCard;
                                    let anchor_to_emz = if is_anaphoric_lock_sub {
                                        active_summons_any_to_emz
                                    } else {
                                        self_aura_anchors_to_emz
                                    };
                                    let on_emz = !prior_sub_took_control_to_player
                                        && anchor_to_emz
                                        && is_self_mat
                                        && side == BoardSide::Player
                                        && mat_scope == AuraScope::SingleCard;
                                    upsert_lock_anchored(
                                        &mut state.locks,
                                        AuraFloodgateKind::MaterialLock,
                                        side,
                                        DuelZone::MonsterZone,
                                        is_self_mat,
                                        0,
                                        mat_scope,
                                        on_emz,
                                    );
                                }
                                emitted_lock_for_sub = true;
                            }
                            if !emitted_lock_for_sub
                                && emit_visual_aura
                                && !sub.is_self_lock
                                && is_equip_single_attack_lock
                            {
                                let equip_side = if card_equips_opponent
                                    || sub.location_semantics.explicit_from_controller
                                        == TargetController::OpponentControl
                                {
                                    BoardSide::Opponent
                                } else {
                                    BoardSide::Player
                                };
                                upsert_lock(
                                    &mut state.locks,
                                    AuraFloodgateKind::AttackLock,
                                    equip_side,
                                    DuelZone::MonsterZone,
                                    false,
                                    0,
                                    AuraScope::SingleCard,
                                );
                            } else if !emitted_lock_for_sub
                                && emit_visual_aura
                                && !has_card_protection
                                && !sub.is_attack_target_immune
                                && !sub.is_self_lock
                                && !is_positive_must_attack_only
                                && (sub.is_field_wide_attack_lock
                                    || (!sent_in_activated_context && sub.is_attack_lock))
                            {
                                let is_symmetric_epicene_bullet = is_bullet_sent
                                    && block_has_symmetric_bullet_activator
                                    && !sub_v.has_any_word(&[
                                        "opponent",
                                        "opponent's",
                                        "you",
                                        "your",
                                    ])
                                    && sub_v.has_any_word(&["they", "their", "them"]);
                                let sides = if is_symmetric_epicene_bullet {
                                    &[BoardSide::Player, BoardSide::Opponent][..]
                                } else {
                                    resolve_floodgate_sides(sent, sub, None)
                                };
                                for &side in sides {
                                    upsert_lock(
                                        &mut state.locks,
                                        AuraFloodgateKind::AttackLock,
                                        side,
                                        DuelZone::MonsterZone,
                                        false,
                                        0,
                                        AuraScope::EntireZone,
                                    );
                                    if sub.is_activation_prohibition {
                                        upsert_lock(
                                            &mut state.locks,
                                            AuraFloodgateKind::ActivationLock,
                                            side,
                                            DuelZone::MonsterZone,
                                            false,
                                            0,
                                            AuraScope::EntireZone,
                                        );
                                    }
                                }
                            }
                            if let Some(exp) = sub_temp_expiry {
                                for sh in &mut state.shields[sub_shields_before..] {
                                    if sh.duration_expiry.is_none() {
                                        sh.duration_expiry = Some(exp);
                                    }
                                }
                                for lk in &mut state.locks[sub_locks_before..] {
                                    if lk.duration_expiry.is_none() {
                                        lk.duration_expiry = Some(exp);
                                    }
                                }
                            }
                        }
                        if let Some(cost) = &sent.cost_or_target {
                            if cost.targets && cost.target_controller.is_specified() {
                                prev_sent_target_ctrl = Some(cost.target_controller);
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
                            prior_empty_selection_count = sent_selection_count;
                        } else {
                            saw_prior_empty_selection = false;
                            prior_empty_selection_ctrl = None;
                            prior_empty_selection_count = 0;
                        }
                        if suppress_aura_scope_zones {
                            state.aura_scope_zones.truncate(aura_scope_len_before);
                        }
                        prev_sent_established_equip_subject = sent.establishes_equip_subject;
                    }
                }
                Block::HeaderMarker { .. } => {
                    prev_sent_established_equip_subject = false;
                }
                Block::MaterialLine { .. }
                | Block::FlavorOrReminder { .. }
                | Block::TriviaGap { .. } => {}
            }
        }
    }

    // Supplement from `CardGist` structured role tags and `RecipeLocation` when available.
    if let Some(gist) = gist {
        for recipe in &gist.recipes {
            let matches_span = active_effect_span.is_some_and(|sp| sp == recipe.block_span);
            let matches_range = recipe.step_count > 0
                && active_range.1 > 0
                && active_range.0 >= recipe.step_start
                && active_range.0 < recipe.step_start + recipe.step_count;
            let is_active_recipe = if active_effect_span.is_some() && active_range.1 == 0 {
                matches_span
            } else {
                matches_span || matches_range
            };
            collect_recipe_location_origins(recipe.location, card_type, &mut card_wide_origins);
            if is_active_recipe {
                collect_recipe_location_origins(
                    recipe.location,
                    card_type,
                    &mut active_effect_origins,
                );
            }
        }

        // Only fall back to card-wide `gist.role_mask` when no structured `CardDocument` was
        // provided or when inspecting the whole card (`!has_active_selection`) so neither
        // activated-effect nor passive-effect modifiers leak onto unrelated effect tabs.
        let allow_card_wide_gist_fallback = doc.is_none() || !has_active_selection;
        if allow_card_wide_gist_fallback {
            if gist.role_mask.contains(TacticalRoleTag::Unrespondable)
                && !state
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune)
            {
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
                let fallback_scope = if card_type.is_some_and(|ct| ct.is_monster()) {
                    AuraScope::SingleCard
                } else {
                    AuraScope::EntireZone
                };
                if gist.role_mask.contains(TacticalRoleTag::Unaffected) {
                    upsert_shield(
                        &mut state.shields,
                        AuraProtectionKind::Unaffected,
                        BoardSide::Player,
                        AuraShieldTarget::Zone(DuelZone::MonsterZone),
                        fallback_scope,
                    );
                }
                if gist.role_mask.contains(TacticalRoleTag::TargetImmune) {
                    upsert_shield(
                        &mut state.shields,
                        AuraProtectionKind::TargetImmune,
                        BoardSide::Player,
                        AuraShieldTarget::Zone(DuelZone::MonsterZone),
                        fallback_scope,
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
                        AuraShieldTarget::Zone(DuelZone::MonsterZone),
                        fallback_scope,
                    );
                }
                if gist.role_mask.contains(TacticalRoleTag::BattleProtection) {
                    upsert_shield(
                        &mut state.shields,
                        AuraProtectionKind::BattleIndestructible,
                        BoardSide::Player,
                        AuraShieldTarget::Zone(DuelZone::MonsterZone),
                        fallback_scope,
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
                        AuraShieldTarget::Zone(DuelZone::MonsterZone),
                        fallback_scope,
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
                            AuraScope::EntireZone,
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
                        AuraScope::EntireZone,
                    );
                }
            }
        }
    }

    // Scope origin beacons strictly to the active effect when viewing a specific effect/step;
    // only fall back to card-wide origins for whole-card inspection.
    state.origin_beacons = if has_active_selection {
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

    state
}

/// Classifies a bulleted `NumberedEffect`'s preamble sentences into
/// `(is_exclusive_modal, is_apply_all_or_sequential)` using structured AST flags and token sequences.
fn classify_bullet_preamble_mode(doc: &CardDocument, sentences: &[ParsedSentence]) -> (bool, bool) {
    let raw_len = doc.raw_text.len();
    let has_explicit_exclusive_choice = sentences.iter().any(|s| {
        if s.span.end > raw_len {
            return false;
        }
        let toks = crate::lexer::tokenize_psct(s.span.slice(&doc.raw_text));
        let v = crate::lexer::ClauseTokenView::from_tokens(&toks);
        v.has_any_seq(&[
            &["1", "of", "these", "effects"],
            &["1", "of", "the", "following", "effects"],
            &["1", "of", "these"],
            &["activate", "1", "of"],
            &["apply", "1", "of"],
            &["choose", "1", "of"],
            &["appropriate", "effect"],
            &["from", "this", "list"],
        ])
    });
    let has_apply_all_or_sequential = sentences.iter().any(|s| {
        s.resolution.is_sequential_bullet_preamble
            || s.cost_or_target
                .as_ref()
                .is_some_and(|c| c.is_sequential_bullet_preamble)
            || s.grants_continuous_effect_bullets
            || s.grants_material_effect_bullets
            || s.grants_xmaterial_effect_bullets
            || s.grants_material_check_bullets
            || s.grants_field_monster_effect_bullets
    }) || sentences.iter().any(|s| {
        if s.span.end > raw_len {
            return false;
        }
        let toks = crate::lexer::tokenize_psct(s.span.slice(&doc.raw_text));
        let v = crate::lexer::ClauseTokenView::from_tokens(&toks);
        let vp = crate::lexer::ClauseTokenView::from_tokens_with_parens(&toks);
        v.has_any_seq(&[
            &["apply", "the", "following", "effects"],
            &["apply", "these", "effects"],
            &["gains", "the", "following", "effects"],
            &["gain", "the", "following", "effects"],
            &["gains", "these", "effects"],
            &["gain", "these", "effects"],
            &["gains", "effects", "based", "on"],
            &["gain", "effects", "based", "on"],
            &["gets", "the", "following", "effects"],
            &["gets", "these", "effects"],
            &["each", "player", "receives", "effects"],
        ]) || vp.has_any_seq(&[
            &["apply", "the", "following", "effect", "s"],
            &["apply", "these", "effect", "s"],
            &["gains", "the", "following", "effect", "s"],
            &["gain", "the", "following", "effect", "s"],
            &["gains", "these", "effect", "s"],
            &["gain", "these", "effect", "s"],
            &["gets", "the", "following", "effect", "s"],
            &["get", "the", "following", "effect", "s"],
            &["gets", "these", "effect", "s"],
            &["activate", "these", "effect", "s"],
            &["activate", "the", "following", "effect", "s"],
        ])
    });
    let is_sequential = !has_explicit_exclusive_choice && has_apply_all_or_sequential;
    let is_exclusive_modal = has_explicit_exclusive_choice
        || (!is_sequential
            && sentences.iter().any(|s| {
                s.resolution.is_modal_preamble
                    || s.cost_or_target
                        .as_ref()
                        .is_some_and(|c| c.is_modal_preamble)
            }));
    (is_exclusive_modal, is_sequential)
}

/// Classifies a 0-step passive/aura/rule modal bullet purely from structured AST flags.
fn classify_passive_bullet_label(bullet: &crate::types::ModalBullet) -> Option<&'static str> {
    let mut has_chain_rule = false;
    let mut has_protection = false;
    let mut has_lock = false;
    let mut has_rule = false;
    let mut has_redirect = false;
    for sent in bullet.all_sentences() {
        if sent.is_destruction_replacement {
            has_protection = true;
        }
        if sent.is_trap_hand_activation
            || sent.is_trap_set_turn_activation
            || sent.grants_set_turn_trap_activation
        {
            has_rule = true;
        }
        for sub in &sent.resolution.sub_clauses {
            if sub.is_unrespondable
                || sub.polarity == ClausePolarity::Unrespondable
                || sub.is_negation_immune
            {
                has_chain_rule = true;
            }
            if sub.is_unaffected
                || sub.is_target_immune
                || sub.is_destruction_immune
                || sub.is_battle_indestructible
                || sub.is_attack_target_immune
                || sub.is_banish_immune
                || sub.is_unreleasable
                || sub.is_control_switch_immune
                || sub.is_damage_prevention
            {
                has_protection = true;
            }
            if sub.is_floodgate
                || sub.is_self_lock
                || sub.is_field_activation_lock
                || sub.is_attack_lock
                || sub.is_summon_lock
                || sub.is_visual_zone_lock
            {
                has_lock = true;
            }
            if sub.is_extra_normal_summon || sub.is_hand_reveal_aura || sub.is_cost_exemption_rule {
                has_rule = true;
            }
            if detect_gy_redirect_dest(sub, false, sent.is_destruction_replacement, None).is_some()
            {
                has_redirect = true;
            }
        }
    }
    if has_chain_rule {
        Some("Chain Protection")
    } else if has_protection {
        Some("Protection")
    } else if has_lock {
        Some("Floodgate")
    } else if has_redirect {
        Some("GY Redirect")
    } else if has_rule {
        Some("Rule")
    } else {
        None
    }
}

/// Extracts interactive modal bullet branches (`●`) or Coin/Die RNG outcome branches strictly
/// from the structured `CardDocument` AST (`Block::NumberedEffect.bullets` / `RollOrCoin` sentences).
pub fn extract_modal_branch_group(
    doc: Option<&CardDocument>,
    visual_steps: &[VisualStep],
) -> Option<ModalBranchGroup> {
    let doc = doc?;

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
                span: eff_span,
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

                // Case A: Structured Modal Bullets (`●`) with >= 2 playable branches (step-bearing
                // or 0-step passive aura/lock/rule bullets; excluding umbrella negators like Ash Blossom).
                if !is_umbrella_negator && bullets.len() >= 2 {
                    let (_, is_sequential) = classify_bullet_preamble_mode(doc, sentences);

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
                            // Prefer the first non-skip `Resolution` payoff step inside a modal
                            // bullet (skipping leading `Target`/`Cost` setup steps as well as
                            // leading phase-skip drawbacks such as Number 60: Dugares the
                            // Timeless), falling back to any `Resolution` step, then any
                            // non-`Target` step, and finally `b_indices[0]`.
                            let primary_idx = b_indices
                                .iter()
                                .copied()
                                .find(|&i| {
                                    visual_steps[i].timing == StepTiming::Resolution
                                        && !matches!(
                                            visual_steps[i].sub_detail,
                                            SubActionDetail::SkipPhaseOrTurn
                                                | SubActionDetail::CannotConductPhase
                                        )
                                })
                                .or_else(|| {
                                    b_indices
                                        .iter()
                                        .copied()
                                        .find(|&i| visual_steps[i].timing == StepTiming::Resolution)
                                })
                                .or_else(|| {
                                    b_indices.iter().copied().find(|&i| {
                                        visual_steps[i].action != ActionKind::Target
                                            && visual_steps[i].timing != StepTiming::Target
                                    })
                                })
                                .unwrap_or(b_indices[0]);
                            let primary_step = &visual_steps[primary_idx];
                            let label = match primary_step.move_reason {
                                Some(MoveReason::Draw) => match primary_step.count {
                                    crate::visualizer::CountSpec::Exact(n) if n >= 2 => {
                                        format!("Draw {n}")
                                    }
                                    _ => "Draw".to_string(),
                                },
                                _ => match primary_step.sub_detail {
                                    SubActionDetail::SkipPhaseOrTurn => {
                                        if primary_step.phase_timing.skips_whole_turn {
                                            "Skip Turn".to_string()
                                        } else if primary_step.phase_timing.target_phase_is_any_main
                                        {
                                            "Skip MP".to_string()
                                        } else if let Some(p) =
                                            primary_step.phase_timing.target_phase
                                        {
                                            format!("Skip {}", p.short_label())
                                        } else {
                                            "Skip Phase".to_string()
                                        }
                                    }
                                    SubActionDetail::CannotConductPhase => {
                                        if let Some(p) = primary_step.phase_timing.target_phase {
                                            format!("No {}", p.short_label())
                                        } else {
                                            "No Phase".to_string()
                                        }
                                    }
                                    _ => visual_step_action_verb(primary_step).to_string(),
                                },
                            };
                            branches.push(ModalBranchOption {
                                label,
                                step_indices: b_indices,
                                bullet_index: Some(b_idx),
                            });
                        } else if let Some(passive_label) = classify_passive_bullet_label(bullet) {
                            branches.push(ModalBranchOption {
                                label: passive_label.to_string(),
                                step_indices: Vec::new(),
                                bullet_index: Some(b_idx),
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
                                "In Order:"
                            } else {
                                "Choose 1:"
                            },
                            block_span: Some(*eff_span),
                            shared_prefix_indices: preamble_indices,
                            leading_outer_indices,
                            trailing_outer_indices,
                            branches,
                        });
                    }
                } else {
                    // Advance cursor past any non-branching bullets (e.g. 1-bullet blocks)
                    // and trailing sentences exactly once.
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
            }
            Block::RestrictionBlock { visual_steps, .. } => {
                step_cursor += visual_steps.len();
            }
            Block::HeaderMarker { .. }
            | Block::MaterialLine { .. }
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
            }
            | Block::RestrictionBlock {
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
                let short_action = visual_step_action_verb(&visual_steps[s]);
                let label = if is_coin && o_idx == 0 {
                    format!("Heads: {short_action}")
                } else if is_coin && o_idx == 1 {
                    format!("Tails: {short_action}")
                } else {
                    format!("Result {}: {short_action}", o_idx + 1)
                };
                branches.push(ModalBranchOption {
                    label,
                    step_indices: (s..e).collect(),
                    bullet_index: None,
                });
            }
            return Some(ModalBranchGroup {
                mode: ModalBranchMode::RngOutcome,
                header_label: if is_coin { "Coin:" } else { "Dice:" },
                block_span: None,
                shared_prefix_indices: (rng_start..rng_end).collect(),
                leading_outer_indices: (0..rng_start).collect(),
                trailing_outer_indices: (group_end..total).collect(),
                branches,
            });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gist::extract_card_gist;
    use crate::types::{Attribute, CardData, ModalBullet, Race, Span};

    fn compile_with_gist(
        name: &str,
        desc: &str,
        card_type: CardType,
    ) -> (CardDocument, CardGist, Vec<VisualStep>) {
        let doc = crate::compile_card_text(desc, Some(card_type), None);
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

    #[test]
    fn zero_step_continuous_auras_floodgates_protections_and_rules() {
        // 1. Anti-Spell Fragrance (0 steps -> live Floodgate Aura on Spell/Trap Zones)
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
        }

        // 2. Mystic Mine (Floodgate + Self-Lock)
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mystic Mine",
                "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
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

        // 3. Amazoness Queen (0 steps -> BattleIndestructible shield on Player MZ)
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
            assert_eq!(aura.shields[0].zone(), Some(DuelZone::MonsterZone));
        }

        // 4. Aria the Melodious Diva & Red-Eyes Dark Dragoon (combined Target+Destroy)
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
            assert_eq!(aura.shields[0].zone(), Some(DuelZone::MonsterZone));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let expected_mask = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::DestructionImmune);
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & expected_mask) == expected_mask
                }),
                "Dragoon must combine TargetImmune + DestructionImmune as SingleCard on Player MZ, got {:?}",
                aura.shields
            );
        }

        // 5. Double Summon (0 steps -> ExtraNormalSummon)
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
        }

        // 6. Ground Collapse & Ojama King (Physical Zone Locks)
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Ground Collapse",
                "Select 2 Main Monster Zones on the field. Neither player can use the selected zones. You cannot select a zone that is occupied by a Monster Card.",
                ct,
            );
            assert!(steps.is_empty());
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let total_locked: u8 = aura
                .locks
                .iter()
                .filter(|l| l.kind == AuraFloodgateKind::ZoneLock)
                .map(|l| l.locked_slot_count)
                .sum();
            assert_eq!(
                total_locked, 2,
                "Ground Collapse must seal 2 total slots across the field (1 per side), got {:?}",
                aura.locks
            );
            assert!(
                aura.locks.iter().all(|l| !l.is_self_lock),
                "Ground Collapse must NOT emit a spurious SELF LOCK, got {:?}",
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
    fn compiled_modern_psct_zone_locks_redirects_shields_rules_and_origins() {
        // 1. Kashtira Shangri-Ira: ZoneLock on MZ & S&T + DestructionReplacement shield
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Kashtira Shangri-Ira",
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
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
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                }),
                "Kashtira Shangri-Ira must emit SingleCard DestructionReplacement shield on MonsterZone, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().all(|s| s.zone() != Some(DuelZone::GY)),
                "DestructionReplacement shield must never leak onto GY, got {:?}",
                aura.shields
            );
        }

        // 2. Macro Cosmos, Dimensional Fissure, Dimension Shifter: Symmetric GY -> Banished Redirects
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.redirects
                    .iter()
                    .any(|r| r.side == BoardSide::Player && r.dest == AuraRedirectDest::Banished)
                    && aura.redirects.iter().any(|r| {
                        r.side == BoardSide::Opponent && r.dest == AuraRedirectDest::Banished
                    }),
                "{name} must emit symmetric Player+Opponent GY->Banished redirects, got {:?}",
                aura.redirects
            );
            if expect_hand_origin {
                assert!(
                    aura.redirects.iter().all(|r| r.is_temporary()),
                    "{name} lingering GY redirect must flag is_temporary() = true, got {:?}",
                    aura.redirects
                );
            } else {
                assert!(
                    aura.redirects.iter().all(|r| !r.is_temporary()),
                    "{name} continuous GY redirect must flag is_temporary() = false, got {:?}",
                    aura.redirects
                );
            }
            if expect_hand_origin {
                assert!(
                    aura.origin_beacons.contains(&SelfOriginKind::Hand),
                    "{name} must emit Hand origin beacon, got {:?}",
                    aura.origin_beacons
                );
            }
        }

        // 3. Mound of the Bound Creator: Symmetric protection shields on BOTH Player & Opponent MZ
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mound of the Bound Creator",
                "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage. When this card on the field is destroyed by card effect and sent to the GY: You can add 1 DIVINE monster from your Deck to your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for side in BoardSide::ALL {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && s.primary_kind == AuraProtectionKind::TargetImmune
                    }),
                    "Mound must emit {side:?} MZ protection shield, got {:?}",
                    aura.shields
                );
            }
        }

        // 4. The Arrival Cyberse @Ignister: Unaffected shield
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "The Arrival Cyberse @Ignister",
                "3+ monsters with different Attributes\nYou can only control 1 \"The Arrival Cyberse @Ignister\". The original ATK of this card becomes 1000 x the number of Link Materials used for its Link Summon. Unaffected by other cards' effects. Once per turn: You can target 1 other monster on the field; destroy it, and if you do, Special Summon 1 \"@Ignister Token\" (Cyberse/DARK/Level 1/ATK 0/DEF 0) to your zone this card points to.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.primary_kind == AuraProtectionKind::Unaffected),
                "The Arrival must emit Unaffected shield, got {:?}",
                aura.shields
            );
        }

        // 5. Super Polymerization & Accesscode Talker: Unrespondable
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "{name} must emit Unrespondable modifier, got {:?}",
                aura.rule_modifiers
            );
        }

        // 6. Infinite Impermanence, Traptrix Holeutea, Labrynth Cooclock
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Infinite Impermanence",
                "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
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
                "Traptrix Holeutea must emit TrapSetTurn, got {:?}",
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
    fn modal_branching_selection_switching_and_rng_outcomes() {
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
    fn protection_shields_normalize_extra_deck_to_on_field_only() {
        let on_field_only = |shields: &[AuraShieldSpec]| {
            shields.iter().all(|s| {
                matches!(
                    s.target,
                    AuraShieldTarget::Zone(
                        DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field
                    )
                )
            })
        };

        for (name, desc, ct) in [
            (
                "Dragonmaid Cehrmba",
                "Dragon Fusion Monsters you control cannot be destroyed by your opponent's card effects. You can only use each of the following effects of \"Dragonmaid Cehrmba\" once per turn. You can discard this card; Special Summon 1 \"Dragonmaid\" monster from your GY or banishment, except \"Dragonmaid Cehrmba\". At the end of the Battle Phase: You can return this card to the hand, and if you do, Special Summon 1 Level 4 or lower \"Dragonmaid\" monster from your hand.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Shiranui Skillsaga Supremacy",
                "2+ Zombie monsters\nSynchro Monsters you control cannot be destroyed by card effects. FIRE monsters you control cannot be destroyed by battle. During your opponent's turn (Quick Effect): You can target 1 of your banished Zombie Synchro Monsters; Special Summon it to your zone this card points to. You can only use this effect of \"Shiranui Skillsaga Supremacy\" once per turn.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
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
                    .any(|s| s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)),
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
    fn origin_beacons_strictly_scoped_per_active_effect() {
        // 1. Big Welcome Labrynth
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

        // 2. Tri-Brigade Fraktall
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
    fn self_locks_do_not_leak_sibling_or_cost_zones() {
        let forbidden_leak_zones = [DuelZone::GY, DuelZone::Hand, DuelZone::SpellTrapZone];

        // 1. Branded Opening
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
                aura.shields
                    .iter()
                    .all(|s| s.zone() == Some(DuelZone::MonsterZone)),
                "Branded Opening DestructionReplacement shield for Fusion Monsters must stay on MonsterZone, got {:?}",
                aura.shields
            );
        }

        // 2. Splash Mage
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
    fn modal_branch_group_preserves_trailing_sentence_steps() {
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

        let modal_block = Block::NumberedEffect {
            index: 1,
            span: Span::new(0, 10),
            sentences: vec![first_sent(&doc_discard)],
            bullets: vec![
                ModalBullet {
                    leading_trivia_and_marker: Span::new(10, 12),
                    span: Span::new(10, 20),
                    sentence: first_sent(&doc_draw),
                    trailing_sentences: vec![],
                },
                ModalBullet {
                    leading_trivia_and_marker: Span::new(20, 22),
                    span: Span::new(20, 30),
                    sentence: first_sent(&doc_pop),
                    trailing_sentences: vec![],
                },
            ],
            trailing_sentences: vec![first_sent(&doc_banish)],
        };
        let outer_block = Block::NumberedEffect {
            index: 2,
            span: Span::new(30, 40),
            sentences: vec![first_sent(&doc_draw)],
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
        assert_eq!(steps.len(), 5);

        let group = extract_modal_branch_group(Some(&synthetic_doc), &steps)
            .expect("Synthetic modal block with trailing sentence must emit ModalBranchGroup");
        assert_eq!(group.shared_prefix_indices, vec![0]);
        assert_eq!(group.branches.len(), 2);
        assert_eq!(group.branches[0].step_indices, vec![1]);
        assert_eq!(group.branches[1].step_indices, vec![2]);
        assert_eq!(group.trailing_outer_indices, vec![3, 4]);
        assert_eq!(group.visible_step_indices(Some(0)), vec![0, 1, 3, 4]);
        assert_eq!(group.visible_step_indices(Some(1)), vec![0, 2, 3, 4]);
    }

    #[test]
    fn no_false_hand_origin_beacons_regression() {
        // 1. Labrynth Cooclock
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Labrynth Cooclock",
                "(Quick Effect): You can discard this card; this turn, you can activate 1 Normal Trap Card that was Set this turn, if you control a \"Labrynth\" monster. If a card(s) is sent from your hand to the GY to activate your Normal Trap Card or your \"Labrynth\" card or effect, except \"Labrynth Cooclock\", while this card is in your GY (except during the Damage Step): You can add this card to your hand, or Special Summon it. You can only use each effect of \"Labrynth Cooclock\" once per turn.",
                ct,
            );
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert_eq!(aura_eff1.origin_beacons, vec![SelfOriginKind::Hand]);
            let last_idx = steps.len().saturating_sub(1);
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert_eq!(aura_eff2.origin_beacons, vec![SelfOriginKind::Gy]);
        }

        // 2. Infernity Barrier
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
                assert!(!aura.origin_beacons.contains(&SelfOriginKind::Hand));
            }
        }

        // 3. Traptrix Holeutea & Shade Brigandine
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Traptrix Holeutea",
                "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.) You can banish this card from your GY, then target 1 \"Traptrix\" monster in your GY; Special Summon it. You can only use 1 \"Traptrix Holeutea\" effect per turn, and only once that turn.",
                ct,
            );
            let aura_eff1 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(!aura_eff1.origin_beacons.contains(&SelfOriginKind::Hand));
            assert!(aura_eff1
                .rule_modifiers
                .contains(&AuraRuleModifierKind::TrapSetTurn));
            let last_idx = steps.len().saturating_sub(1);
            let aura_eff2 =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert_eq!(aura_eff2.origin_beacons, vec![SelfOriginKind::Gy]);
        }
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
                assert!(!aura.origin_beacons.contains(&SelfOriginKind::Hand));
                assert!(aura
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::TrapSetTurn));
            }
        }
    }

    #[test]
    fn opponent_prohibited_protections_stay_on_player_monster_zone() {
        let target_destroy = protection_bit(AuraProtectionKind::TargetImmune)
            | protection_bit(AuraProtectionKind::DestructionImmune);
        let target_atk_target = protection_bit(AuraProtectionKind::TargetImmune)
            | protection_bit(AuraProtectionKind::AttackTargetImmune);

        let cases: [(&str, &str, CardType, u16); 4] = [
            (
                "Time Thief Hack",
                "During the turn they are Special Summoned, Xyz Monsters you control cannot be destroyed by your opponent's card effects, also your opponent cannot target them with card effects. You can target 1 face-up Xyz Monster you control; it gains 300 ATK for each material currently attached to it, until the end of this turn, and if it does, and also has a material that is owned by your opponent, it can attack directly this turn (even if this card leaves the field). You can only use this effect of \"Time Thief Hack\" once per turn.",
                CardType::SPELL | CardType::CONTINUOUS,
                target_destroy,
            ),
            (
                "Black Luster Soldier - Soldier of Chaos",
                "3 monsters with different names\nIf this card was Link Summoned using a Level 7 or higher monster(s) as material, your opponent cannot target it with card effects, also it cannot be destroyed by your opponent's card effects. When this card destroys an opponent's monster by battle: You can activate 1 of these effects;\n● This card gains 1500 ATK.\n● This card can make a second attack during the Battle Phase of your next turn.\n● Banish 1 card on the field.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                target_destroy,
            ),
            (
                "Mekk-Knight Crusadia Avramax",
                "2+ monsters Special Summoned from the Extra Deck\nWhile this Link Summoned card is on the field, your opponent cannot target this card with card effects, also their monsters cannot target monsters for attacks, except this one. Once per battle, during damage calculation, if this card battles a Special Summoned monster (Quick Effect): You can make this card gain ATK equal to that opponent's monster's ATK during that damage calculation only. If this Link Summoned card you control is sent to your GY by your opponent: You can shuffle 1 card on the field into the Deck.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                target_atk_target,
            ),
            (
                "Number 41: Bagooska the Terribly Tired Tapir",
                "2 Level 4 monsters\nOnce per turn, during your Standby Phase, detach 1 material from this card. If you cannot, destroy it. This Attack Position card cannot be destroyed by your opponent's card effects. Your opponent cannot target this Attack Position card with card effects. While this card is in face-up Defense Position, change all face-up monsters on the field to Defense Position, also negate the activated effects of monsters that were in Defense Position when that effect was activated.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                target_destroy,
            ),
        ];

        for (name, desc, ct, expected_mask) in cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            let combined_player_mz_mask = aura
                .shields
                .iter()
                .filter(|s| s.side == BoardSide::Player && s.zone() == Some(DuelZone::MonsterZone))
                .fold(0u16, |acc, s| acc | s.flags_mask);
            assert_eq!(
                combined_player_mz_mask & expected_mask,
                expected_mask,
                "{name} must cover Player MonsterZone protection mask {expected_mask:#x}, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn attack_target_immunity_either_controller_stays_on_player_side() {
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune))
                            != 0
                }),
                "{name} must emit a Player MonsterZone AttackTargetImmune shield, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn pure_damage_prevention_resolves_from_clause_actor() {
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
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
                    "{name} must emit DamagePrevention on {side:?}, got {:?}",
                    aura.shields
                );
            }
            for &side in &dmg_sides {
                assert!(
                    expected_sides.contains(&side),
                    "{name} must NOT emit DamagePrevention on {side:?}, got {:?}",
                    aura.shields
                );
            }
            assert!(
                aura.shields
                    .iter()
                    .filter(|s| {
                        (s.flags_mask & protection_bit(AuraProtectionKind::DamagePrevention)) != 0
                    })
                    .all(|s| s.target == AuraShieldTarget::PlayerLp),
                "{name} DamagePrevention must target PlayerLp (not MonsterZone), got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn battle_and_damage_shields_anchor_strictly_to_monster_zone() {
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| {
                    s.zone() != Some(DuelZone::SpellTrapZone) && s.zone() != Some(DuelZone::Field)
                }),
                "{name} must emit ZERO SpellTrapZone/Field protection shields, got {:?}",
                aura.shields
            );
            for &side in expected_sides {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && matches!(
                                s.target,
                                AuraShieldTarget::Zone(DuelZone::MonsterZone)
                                    | AuraShieldTarget::PlayerLp
                            )
                    }),
                    "{name} must emit a MonsterZone or PlayerLp shield on {side:?}, got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn unaffected_by_opponent_effects_stays_on_player_side() {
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent UNAFFECTED shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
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
            for side in BoardSide::ALL {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0
                    }),
                    "{name} must preserve Both-side MonsterZone UNAFFECTED shields (missing {side:?}), got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn protection_zones_do_not_leak_spell_trap_on_monsters_and_equips() {
        // 1. Forbidden Lance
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
                assert!(aura
                    .shields
                    .iter()
                    .all(|s| s.zone() == Some(DuelZone::MonsterZone)));
                for side in BoardSide::ALL {
                    assert!(aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0
                    }));
                }
            }
        }

        // 2. Non-Pendulum Monster & Equip Spell protections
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
            let range = (0usize, 0usize);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields
                    .iter()
                    .all(|s| s.zone() != Some(DuelZone::SpellTrapZone)),
                "{name} (range={range:?}) must emit ZERO SpellTrapZone shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(expected_kind)) != 0
                }),
                "{name} (range={range:?}) must emit Player MonsterZone {expected_kind:?} shield, got {:?}",
                aura.shields
            );
        }

        // 3. Explicit Spell/Trap targeting protection preserves SpellTrapZone
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Spell/Trap Target Guard",
                "Once per turn: You can target 1 Spell/Trap you control; it cannot be destroyed by card effects this turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.shields.iter().any(|s| {
                s.side == BoardSide::Player
                    && s.zone() == Some(DuelZone::SpellTrapZone)
                    && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune)) != 0
            }));
        }
    }

    #[test]
    fn protection_sides_prohibited_opponent_actor_and_both_actor_invariants() {
        let player_only_cases: [(&str, CardType, &str, u16); 9] = [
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            if name != "Noctovision Dragon" {
                assert!(
                    aura.shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::MonsterZone)),
                    "{name} must shield MonsterZone only, got {:?}",
                    aura.shields
                );
            }
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & expected_mask) == expected_mask
                }),
                "{name} must emit Player MonsterZone shield with mask {expected_mask:#x}, got {:?}",
                aura.shields
            );
        }

        // Magical Mid-Breaker Field: Both sides
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Mid-Breaker Field",
                "Activate this card at the start of your Main Phase 1 or 2. During each player's Main Phase 1, monsters on the field cannot be destroyed by their opponent's card effects, also neither player can target monsters their opponent controls. You cannot activate or Set Field Spell Cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura
                .shields
                .iter()
                .all(|s| s.zone() == Some(DuelZone::MonsterZone)));
            for side in BoardSide::ALL {
                assert!(aura.shields.iter().any(|s| {
                    s.side == side
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0
                }));
            }
        }
    }

    #[test]
    fn combined_card_protection_and_damage_prevention_resolve_sides_independently() {
        let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let (doc, gist, steps) = compile_with_gist(
            "Number F0: Utopic Future",
            "2 Xyz Monsters with the same Rank, except \"Number\" monsters\n(This card's original Rank is always treated as 1.)\nCannot be destroyed by battle, and neither player takes any battle damage from attacks involving this card. At the end of the Damage Step, if this card battled an opponent's monster: You can take control of that opponent's monster until the end of the Battle Phase. If this face-up card on the field would be destroyed by a card effect, you can detach 1 material from this card instead.",
            ct,
        );
        assert!(steps.len() >= 3);

        let btl_bit = protection_bit(AuraProtectionKind::BattleIndestructible);
        let dmg_bit = protection_bit(AuraProtectionKind::DamagePrevention);

        // Whole-card inspection `(0, 0)` and the passive protection effect span both emit the
        // battle/damage shields, while unrelated activated Effect 2 `(1, 1)` does NOT leak them.
        let passive_span = gist.recipes[0].block_span;
        for span_opt in [None, Some(passive_span)] {
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                span_opt,
            );
            assert!(aura.shields.iter().any(|s| {
                s.side == BoardSide::Player
                    && s.zone() == Some(DuelZone::MonsterZone)
                    && s.scope == AuraScope::SingleCard
                    && (s.flags_mask & btl_bit) != 0
            }));
            for side in BoardSide::ALL {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.target == AuraShieldTarget::PlayerLp
                            && (s.flags_mask & dmg_bit) != 0
                    }),
                    "Number F0 must emit PlayerLp DamagePrevention on {side:?}, got {:?}",
                    aura.shields
                );
            }
            assert!(
                aura.shields.iter().all(|s| {
                    !(s.side == BoardSide::Opponent && s.zone() == Some(DuelZone::MonsterZone))
                }),
                "Number F0 must NOT shield Opponent MonsterZone, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn zone_lock_gating_excludes_activation_clauses_and_preserves_true_zone_locks() {
        for (name, ct, desc) in [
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
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.locks
                    .iter()
                    .all(|l| l.kind != AuraFloodgateKind::ZoneLock),
                "{name} must emit ZERO ZoneLock locks, got {:?}",
                aura.locks
            );
        }

        // Ojama King, Ojama Knight, Ground Collapse, Kashtira Shangri-Ira
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::FUSION;
            let (doc, gist, steps) = compile_with_gist(
                "Ojama King",
                "\"Ojama Green\" + \"Ojama Yellow\" + \"Ojama Black\"\nChoose up to 3 of your opponent's unused Monster Zones. Those zones cannot be used.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.locks.iter().any(|l| {
                l.kind == AuraFloodgateKind::ZoneLock
                    && l.side == BoardSide::Opponent
                    && l.zone == DuelZone::MonsterZone
                    && l.locked_slot_count == 3
            }));
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::FUSION;
            let (doc, gist, steps) = compile_with_gist(
                "Ojama Knight",
                "2 \"Ojama\" monsters\nChoose up to 2 of your opponent's unused Monster Zones. Those zones cannot be used.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.locks.iter().any(|l| {
                l.kind == AuraFloodgateKind::ZoneLock
                    && l.side == BoardSide::Opponent
                    && l.zone == DuelZone::MonsterZone
                    && l.locked_slot_count == 2
            }));
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Ground Collapse",
                "Select 2 Main Monster Zones on the field. Neither player can use the selected zones. You cannot select a zone that is occupied by a Monster Card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for side in BoardSide::ALL {
                assert!(aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == side
                        && l.zone == DuelZone::MonsterZone
                        && l.locked_slot_count == 1
                }));
            }
            assert!(aura.locks.iter().all(|l| !l.is_self_lock));
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Kashtira Shangri-Ira",
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura
                .locks
                .iter()
                .any(|l| l.kind == AuraFloodgateKind::ZoneLock && l.locked_slot_count == 1));
        }
    }

    #[test]
    fn anaphoric_both_actor_sibling_protections_stay_on_player_side() {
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
                Some(DuelZone::SpellTrapZone),
            ),
        ];

        for (name, ct, desc, expected_zone) in player_only_cases {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && expected_zone.is_none_or(|ez| s.zone() == Some(ez))
                        && (s.flags_mask & dest_and_target_mask) == dest_and_target_mask
                }),
                "{name} must shield Player ({expected_zone:?}) with DestructionImmune + TargetImmune, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn explicit_any_card_targeting_monsters_preserve_spell_trap_zone_protection() {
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
            assert!(aura.shields.iter().all(|s| s.side == BoardSide::Player));
            for expected_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert!(aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(expected_zone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }));
            }
        }
    }

    #[test]
    fn aura_scope_extra_deck_self_locks_and_restriction_blocks() {
        // Positive cases: explicit Extra Deck self-locks in ResolutionSubClause & RestrictionBlock.
        for (name, ct, desc) in [
            (
                "Branded Opening",
                CardType::SPELL | CardType::QUICKPLAY,
                "Discard 1 card, then take 1 \"Despia\" monster from your Deck, and either add it to your hand or Special Summon it in Defense Position, also for the rest of this turn after this card resolves, you cannot Special Summon monsters from the Extra Deck, except Fusion Monsters. If a Fusion Monster(s) you control would be destroyed by card effect, you can banish this card from your GY instead. You can only use each effect of \"Branded Opening\" once per turn.",
            ),
            (
                "Assault Sentinel",
                CardType::MONSTER | CardType::EFFECT,
                "You can Tribute this card; Special Summon 1 monster from your Deck that has \"Assault Mode Activate\" in its text, except \"Assault Sentinel\". You can reveal 1 \"Assault Mode Activate\" in your hand, then target 1 face-up monster you control; change that target's Type and Attribute to any 1 Type and Attribute of your choice until the end of this turn. You can only use each effect of \"Assault Sentinel\" once per turn, also you cannot Special Summon monsters from the Extra Deck the turn you activate either of this card's effects, except Synchro Monsters.",
            ),
            (
                "March of the Monarchs",
                CardType::SPELL | CardType::CONTINUOUS,
                "Tribute Summoned monsters you control cannot be destroyed by card effects, also neither player can target them with card effects. You cannot Special Summon monsters from the Extra Deck.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "{name} must project ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Negative control: affirmative Extra Deck summon paired with non-ExtraDeck prohibition
        // must NOT leak ExtraDeck into aura_scope_zones.
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Instant Fusion",
                "Pay 1000 LP; Special Summon 1 Level 5 or lower Fusion Monster from your Extra Deck, but it cannot attack, also it is destroyed during the End Phase. (This is treated as a Fusion Summon.) You can only activate 1 \"Instant Fusion\" per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "Instant Fusion must NOT project ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn aura_scope_passive_property_gemini_and_while_presence_zones() {
        // 1. BecomeName "while on the field or in the GY" projects both MonsterZone/Field and GY.
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Cyber Dragon Core",
                "When this card is Normal Summoned: Add 1 \"Cyber\" Spell/Trap from your Deck to your hand. If only your opponent controls a monster: You can banish this card from your GY; Special Summon 1 \"Cyber Dragon\" monster from your Deck. You can only use 1 \"Cyber Dragon Core\" effect per turn, and only once that turn. This card's name becomes \"Cyber Dragon\" while on the field or in the GY.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::GY)
                    && aura
                        .aura_scope_zones
                        .iter()
                        .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
                "Cyber Dragon Core must project on-field + GY into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 2. Gemini monster projects MonsterZone + GY.
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::GEMINI;
            let (doc, gist, steps) = compile_with_gist(
                "Elemental HERO Neos Alius",
                "This card is treated as a Normal Monster while face-up on the field or in the GY. While this card is a Normal Monster on the field, you can Normal Summon it to have it become an Effect Monster with this effect.\n● This card's name becomes \"Elemental HERO Neos\" while on the field.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.aura_scope_zones.contains(&DuelZone::MonsterZone));
            assert!(aura.aura_scope_zones.contains(&DuelZone::GY));
        }

        // 3. Negative control: trigger-event "When a monster is attached by this effect..." must
        //    NOT project OnField into aura_scope_zones.
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Outer Entity Nyarla",
                "2 Level 4 monsters\nWhen this card is Xyz Summoned: You can discard any number of cards; increase this card's Rank by the number of discarded cards. Once per turn, while this card has Xyz Material: You can target 1 monster in your GY; detach all materials from this card, and if you do, attach that target to this card as material. When a monster is attached by this effect, this card's Type and Attribute become the same as that monster's original Type and Attribute.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::MonsterZone)
                    && !aura.aura_scope_zones.contains(&DuelZone::Field),
                "Outer Entity Nyarla trigger-event property copy must NOT project OnField into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn aura_scope_protections_redirects_and_false_positive_boundary_controls() {
        // 1. Unrestricted GY-replacement floodgate (Macro Cosmos) projects [GY, Banished].
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Macro Cosmos",
                "When this card resolves: You can Special Summon 1 \"Helios - The Primordial Sun\" from your hand or Deck. While this card is face-up on the field, any card sent to the GY is banished instead.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.aura_scope_zones.contains(&DuelZone::GY));
            assert!(aura.aura_scope_zones.contains(&DuelZone::Banished));
        }

        // 2. Source-restricted GY redirects (Virtual World Kyubi - Shenshen, Herald of the Arc Light)
        //    keep visual redirects while NOT projecting unrestricted GY/Banished into aura_scope_zones.
        for (name, ct, desc) in [
            (
                "Virtual World Kyubi - Shenshen",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner monsters\nAny card sent from the field to the GY is banished instead. You can only use each of the following effects of \"Virtual World Kyubi - Shenshen\" once per turn. When your monster declares an attack: You can return 1 banished monster to its owner's GY. During your Main Phase, except the turn this card was sent to the GY: You can banish 2 other monsters from your GY with different original Types and Attributes from each other; Special Summon this card from your GY.",
            ),
            (
                "Herald of the Arc Light",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner monsters\nAny monster sent from the hand or Main Deck to the GY is banished instead. When a Spell/Trap Card, or monster effect, is activated (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy that card. If this card is sent to the GY: You can add 1 Ritual Monster or 1 Ritual Spell from your Deck to your hand.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.redirects.is_empty(),
                "{name} must still emit visual Banished redirect"
            );
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::GY)
                    && !aura.aura_scope_zones.contains(&DuelZone::Banished),
                "{name} restricted-source redirect must NOT project GY/Banished into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 3. Negative FP controls: standalone self battle-indestructibility, player-target activation
        //    lock with trailing "while ... Monster Zone", Quick-Play Spell GY-to-Deck placement,
        //    temporary turn-scoped protection, and reactive trigger negation must NOT emit false aura zones.
        for (name, ct, desc) in [
            (
                "Orcust Knightmare",
                CardType::MONSTER | CardType::EFFECT,
                "Cannot be destroyed by battle with a Link Monster. You can banish this card from your GY, then target 1 face-up monster on the field; you cannot Special Summon monsters, except DARK monsters, for the rest of this turn, also send 1 DARK Machine monster from your Deck to the GY, except \"Orcust Knightmare\", and if you do, the targeted monster gains ATK equal to the Level the sent monster had in the GY x 100, until the end of this turn. You can only use this effect of \"Orcust Knightmare\" once per turn.",
            ),
            (
                "Galloping Gaia",
                CardType::SPELL | CardType::FIELD,
                "Your opponent cannot activate cards or effects during the Battle Phase while \"Gaia the Dragon Champion\" is in your Monster Zone. You can activate 1 of the following effects.\n● You can reveal 1 \"Gaia The Fierce Knight\" monster in your hand; add 1 Level 5 Dragon monster from your Deck to your hand.\n● You can reveal 1 Level 5 Dragon monster in your hand; add 1 \"Gaia The Fierce Knight\" monster from your Deck to your hand.\nYou can only use this effect of \"Galloping Gaia\" once per turn.",
            ),
            (
                "Soul Servant",
                CardType::SPELL | CardType::QUICKPLAY,
                "Place 1 card on top of the Deck from your hand, Deck, or GY, that is \"Dark Magician\" or mentions \"Dark Magician\" or \"Dark Magician Girl\", except \"Soul Servant\". During your Main Phase: You can banish this card from your GY; draw cards equal to the number of \"Palladium\" monsters, \"Dark Magician\", and/or \"Dark Magician Girl\", with different names, on the field and in the GYs. You can only use this effect of \"Soul Servant\" once per turn.",
            ),
            (
                "Rune-Eyes Pendulum Dragon",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
                "\"Odd-Eyes Pendulum Dragon\" + 1 Spellcaster-Type monster\nIf this card was Fusion Summoned using a Pendulum Summoned monster(s) on the field as Fusion Material, it is unaffected by your opponent's card effects this turn. Apply the appropriate effect, depending on the original Level of the monster used as Fusion Material that was not \"Odd-Eyes Pendulum Dragon\".\n● Level 4 or lower: This card can make up to 2 attacks on monsters during each Battle Phase.\n● Level 5 or higher: This card can make up to 3 attacks on monsters during each Battle Phase.",
            ),
            (
                "Ms. Judge",
                CardType::MONSTER | CardType::EFFECT,
                "If an opponent's card effect activates, before resolving that effect, toss a coin twice, and if the result is 2 Heads, negate that effect. You can only use this effect of \"Ms. Judge\" once per turn.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.is_empty(),
                "{name} must emit empty aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn self_lock_zones_exclude_while_conditions_except_clauses_and_affirmative_siblings() {
        // 1. Trailing conditional "while you have any cards in your hand" must NOT leak Hand into
        //    SELF LOCK; falls back to Player MonsterZone.
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Celtic Guard of Noble Arms",
                "Cannot attack while you have any cards in your hand. Once per turn: You can Special Summon 1 \"Celtic Guard\" monster from your hand. When this attacking card inflicts battle damage to your opponent: You can draw cards equal to the number of \"Celtic Guard\" monsters you control.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                self_locks.iter().any(|l| l.zone == DuelZone::MonsterZone),
                "Celtic Guard of Noble Arms must self-lock Player MonsterZone, got {:?}",
                self_locks
            );
            assert!(
                self_locks.iter().all(|l| l.zone != DuelZone::Hand),
                "Celtic Guard of Noble Arms must NOT leak Hand into SELF LOCK, got {:?}",
                self_locks
            );
        }

        // 2. "except from <Zone>" exclusion clauses must NOT place SELF LOCK on the only allowed zone.
        for (name, ct, desc, forbidden_zone) in [
            (
                "Tellus the Little Angel",
                CardType::MONSTER | CardType::EFFECT,
                "If this card is sent from the Monster Zone to the GY: You can Special Summon 1 \"Tellus Wing Token\" (Fairy/LIGHT/Level 1/ATK 0/DEF 0). While you control a \"Tellus Wing Token\": You can banish this card from your GY and 1 Spell from your hand; Special Summon 2 \"Tellus Wing Tokens\", also you cannot Special Summon for the rest of this turn, except from your hand. You can only use each effect of \"Tellus the Little Angel\" once per turn.",
                DuelZone::Hand,
            ),
            (
                "Performapal Five-Rainbow Magician",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
                "[ Pendulum Effect ]\nYou cannot Pendulum Summon, except from the Extra Deck. This effect cannot be negated. Each player applies 1 of these effects based on the number of Set cards in their Spell & Trap Zones.\n● 0: All monsters they control cannot attack or activate their effects.\n● 4 or more: The ATK of all monsters they control become double their original ATK.\n----------------------------------------\n[ Monster Effect ]\nIf either player Sets a Spell/Trap on your field while this card is in your GY (except during the Damage Step): You can place this card in your Pendulum Zone.",
                DuelZone::ExtraDeck,
            ),
            (
                "Call of the Forgotten",
                CardType::SPELL | CardType::FIELD,
                "When this card is activated: You can Set up to 3 \"Call of the Haunted\" from your Deck and/or GY, and if you do, until the end of your opponent's turn, you cannot Special Summon, except Zombie monsters, or monsters from the GY. Once per turn, if you activate \"Call of the Haunted\": You can target 1 monster your opponent controls; send it to the GY. You can only activate 1 \"Call of the Forgotten\" per turn.",
                DuelZone::GY,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                self_locks.iter().any(|l| l.zone == DuelZone::MonsterZone),
                "{name} must self-lock Player MonsterZone, got {:?}",
                self_locks
            );
            assert!(
                self_locks.iter().all(|l| l.zone != forbidden_zone),
                "{name} must NOT leak allowed exclusion zone {forbidden_zone:?} into SELF LOCK, got {:?}",
                self_locks
            );
        }

        // 3. Affirmative Summon/Search/Fusion-material clauses paired with "but it cannot attack"
        //    must target ONLY MonsterZone for SELF LOCK with zero leaks to ExtraDeck,
        //    SpellTrapZone, Hand, Deck, GY, or Banished.
        for (name, ct, desc) in [
            (
                "Gem-Knight Phantom Quartz",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2 \"Gem-\" monsters\nIf this card is Link Summoned: You can add 1 \"Gem-Knight\" card from your Deck to your hand. You can pay 1000 LP; Fusion Summon 1 \"Gem-Knight\" Fusion Monster from your Extra Deck, by shuffling Fusion Materials in your possession listed on it into your Deck, that are banished or in the GY, but it cannot attack directly this turn. You can only use each effect of \"Gem-Knight Phantom Quartz\" once per turn.",
            ),
            (
                "Branded in Red",
                CardType::SPELL | CardType::QUICKPLAY,
                "Target 1 \"Despia\" monster or \"Fallen of Albaz\" in your GY; add it to your hand, then you can apply the following effect.\n● Fusion Summon 1 Level 8 or higher Fusion Monster from your Extra Deck, by banishing Fusion Materials mentioned on it from your hand or field, but it cannot attack directly this turn.\nYou can only activate 1 \"Branded in Red\" per turn.",
            ),
            (
                "Archfiend Cavalry",
                CardType::MONSTER | CardType::EFFECT,
                "If this card on the field is destroyed by card effect and sent to the GY: You can target 1 \"Archfiend\" monster in your GY, except \"Archfiend Cavalry\"; Special Summon it, but it cannot attack this turn.",
            ),
            (
                "Armed Dragon Blitz",
                CardType::SPELL,
                "Target 1 \"Armed Dragon\" monster you control; take 1 monster with the same name from your Deck or GY, and either add it to your hand or Special Summon it, ignoring its Summoning conditions, but it cannot attack directly. You can only activate 1 \"Armed Dragon Blitz\" per turn. You cannot Special Summon monsters the turn you activate this card, except Dragon monsters.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                !self_locks.is_empty() && self_locks.iter().all(|l| l.zone == DuelZone::MonsterZone),
                "{name} self_locks must target ONLY MonsterZone with zero leaks, got {:?}",
                self_locks
            );
        }
    }

    #[test]
    fn neither_player_can_floodgates_propagate_prohibition_zones_to_aura_scope() {
        // 1. Amorphage Goliath: "Neither player can Special Summon monsters from the Extra Deck, except ..."
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM;
            let (doc, gist, steps) = compile_with_gist(
                "Amorphage Goliath",
                "[ Pendulum Effect ]\nWhile you control an \"Amorphage\" monster, any card sent to the GY is banished instead, except \"Amorphage\" cards. Once per turn, during your Standby Phase, Tribute 1 monster or destroy this card.\n----------------------------------------\n[ Monster Effect ]\nNeither player can Special Summon monsters from the Extra Deck, except \"Amorphage\" monsters.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "Amorphage Goliath must project ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 2. Arrive in Light: "Neither player can return ... from the field to the Extra Deck."
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Arrive in Light",
                "When this card is activated: Place 1 Level 1 Dragon monster from your hand or Deck on top of the Deck. Neither player can return \"Stardust Dragon\", or a Synchro Monster that lists \"Stardust Dragon\" in its text, from the field to the Extra Deck. If a Synchro Monster(s) is Special Summoned (except during the Damage Step): You can apply 1 of these effects, but you cannot apply that same effect of \"Arrive in Light\" again this turn.\n● Draw 1 card.\n● Special Summon 1 Tuner from your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::Field)
                    && aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "Arrive in Light must project Field + ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 3. Gravekeeper's Inscription: 3 "Neither player can ... in/from the GY(s)." modal floodgates
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Gravekeeper's Inscription",
                "At the start of your Main Phase 1: Apply 1 of the following effects until the end of your opponent's turn.\n● Neither player can activate card effects in the GY.\n● Neither player can banish cards from the GY.\n● Neither player can Special Summon monsters from the GYs.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::GY),
                "Gravekeeper's Inscription must project GY into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn restriction_block_extra_deck_self_locks_emit_extra_deck_lock() {
        for (name, ct, desc) in [
            (
                "Branded Fusion",
                CardType::SPELL,
                "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material. You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters, the turn you activate this card. You can only activate 1 \"Branded Fusion\" per turn.",
            ),
            (
                "Assault Sentinel",
                CardType::MONSTER | CardType::EFFECT,
                "You can Tribute this card; Special Summon 1 monster from your Deck that has \"Assault Mode Activate\" in its text, except \"Assault Sentinel\". You can reveal 1 \"Assault Mode Activate\" in your hand, then target 1 face-up monster you control; change that target's Type and Attribute to any 1 Type and Attribute of your choice until the end of this turn. You can only use each effect of \"Assault Sentinel\" once per turn, also you cannot Special Summon monsters from the Extra Deck the turn you activate either of this card's effects, except Synchro Monsters.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let self_locks: Vec<&AuraLockSpec> =
                aura.locks.iter().filter(|l| l.is_self_lock).collect();
            assert!(
                self_locks
                    .iter()
                    .any(|l| l.side == BoardSide::Player && l.zone == DuelZone::ExtraDeck),
                "{name} must emit Player is_self_lock on ExtraDeck, got {:?}",
                self_locks
            );
            assert!(
                self_locks.iter().all(|l| l.zone == DuelZone::ExtraDeck),
                "{name} Extra-Deck-only RestrictionBlock must not emit MonsterZone lock, got {:?}",
                self_locks
            );
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "{name} must project ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn test_board_aura_lingering_groups_column_floodgates_and_exclusions() {
        // 1. Lingering field-group battle modifier & plural stat buff (`Mementotlan Akihiron`, `Ancient Gear Tanker`)
        for (name, ct, desc) in [
            (
                "Mementotlan Akihiron",
                CardType::MONSTER | CardType::EFFECT,
                "If this card is Normal or Special Summoned: You can activate this effect; this turn, Level 9 or higher \"Memento\" monsters can attack directly.",
            ),
            (
                "Ancient Gear Tanker",
                CardType::MONSTER | CardType::EFFECT,
                "You can target 1 face-up card you control; destroy it, also all \"Ancient Gear Golem\" and monsters that mention it gain 600 ATK for the rest of this turn.",
            ),
            (
                "S-Force Edge Razor",
                CardType::MONSTER | CardType::EFFECT,
                "Each of your opponent's monsters in the same column as one of your \"S-Force\" monsters cannot be used as Link Material for the Link Summon of a Link-3 or higher monster.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.aura_scope_zones
                    .iter()
                    .any(|z| matches!(z, DuelZone::MonsterZone | DuelZone::Field)),
                "{name} must project field aura into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 2. Adverb-prefixed Extra Deck locks, passive-participle Extra Deck floodgates,
        //    and maximum-summon-cap floodgates (`Contact Gate`, `Favorite Contact`, `Summon Gate`).
        for (name, ct, desc) in [
            (
                "Contact Gate",
                CardType::SPELL,
                "Banish 2 \"Neo-Spacian\" monsters with different names from your GY; Special Summon 2 \"Neo-Spacian\" monsters with different names from your hand, Deck, and/or GY, also, for the rest of this turn, you cannot Special Summon monsters from the Extra Deck, except Fusion Monsters.",
            ),
            (
                "Favorite Contact",
                CardType::TRAP,
                "Special Summon 1 Fusion Monster from your Extra Deck that mentions a \"HERO\" monster as material, ignoring its Summoning conditions, by placing the Fusion Materials mentioned on it on the bottom of the Deck in any order, from among the monsters in your hand, field, GY, and/or your banished monsters. If you placed \"Elemental HERO Neos\" into the Deck, neither player can return the monster Special Summoned by this effect to the Extra Deck.",
            ),
            (
                "Mad Hacker",
                CardType::MONSTER | CardType::EFFECT,
                "During the End Phase: You can banish this card you control; take control of 1 monster your opponent controls with the lowest ATK (your choice, if tied), but while it is face-up on your field, it cannot activate its effects also you cannot Special Summon monsters from the Extra Deck, except Link Monsters.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
                "{name} must project ExtraDeck into aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 3. Trap-Monster self-rule parenthetical exclusion (`Traptrix Holeutea`)
        let (doc, gist, steps) = compile_with_gist(
            "Traptrix Holeutea",
            "You can activate this card the turn it was Set, by discarding 1 Normal Trap. Special Summon this card in Defense Position as a Normal Monster (Plant/EARTH/Level 4/ATK 400/DEF 2400). (This card is NOT treated as a Trap.)",
            CardType::TRAP,
        );
        let aura = extract_board_aura_state(
            Some(&doc),
            Some(&gist),
            &steps,
            Some(CardType::TRAP),
            (0, 1),
        );
        assert!(
            !aura
                .aura_scope_zones
                .iter()
                .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone)),
            "Traptrix Holeutea self-rule parenthetical must not leak OnField into aura_scope_zones: {:?}",
            aura.aura_scope_zones
        );
    }

    #[test]
    fn ticket1_critic1_board_aura_semantics_and_scope_invariants() {
        // D1.1: Single-card vs Multi-card protections
        for (name, ct, desc, expect_single) in [
            (
                "Red-Eyes Dark Dragoon",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK.",
                true,
            ),
            (
                "Blue-Eyes Chaos MAX Dragon",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                "You can Ritual Summon this card with \"Chaos Form\". Must be Ritual Summoned. Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects.",
                true,
            ),
            (
                "Psychic End Punisher",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                "1 Tuner + 1+ non-Tuner monsters\nWhile your LP are less than or equal to your opponent's, this Synchro Summoned card is unaffected by your opponent's activated effects.",
                true,
            ),
            (
                "Wind-Up Zenmaines",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "2 Level 3 monsters\nIf this face-up card on the field would be destroyed, you can detach 1 Xyz Material from this card instead.",
                true,
            ),
            (
                "Sangen Summoning",
                CardType::SPELL | CardType::FIELD,
                "During your Main Phase 1, FIRE Dragon monsters you control are unaffected by your opponent's activated effects.",
                false,
            ),
            (
                "Waboku",
                CardType::TRAP,
                "You take no battle damage this turn. Your monsters cannot be destroyed by battle this turn.",
                false,
            ),
            (
                "Return of the Dragon Lords",
                CardType::SPELL,
                "Target 1 Level 7 or 8 Dragon monster in your GY; Special Summon it. If a Dragon monster(s) you control would be destroyed by battle or card effect, you can banish this card from your GY instead.",
                false,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let mz_shield = aura
                .shields
                .iter()
                .find(|s| s.zone() == Some(DuelZone::MonsterZone))
                .unwrap_or_else(|| panic!("{name} must emit MonsterZone shield, got {:?}", aura.shields));
            assert_eq!(
                mz_shield.scope == AuraScope::SingleCard,
                expect_single,
                "{name} expected single_card={expect_single}, got {:?}",
                aura.shields
            );
        }

        // D1.2: Single-card vs Player-wide self-locks preserve kind
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 85: Crazy Box",
                "2 Level 4 monsters\nThis card cannot attack. Once per turn: You can detach 1 Xyz Material from this card; roll a six-sided die and apply the result.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.locks.iter().any(|l| {
                l.is_self_lock
                    && l.kind == AuraFloodgateKind::AttackLock
                    && l.scope == AuraScope::SingleCard
            }));
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Giant Rex",
                "Cannot attack directly. If this card is banished: You can Special Summon this card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.locks.iter().any(|l| {
                l.is_self_lock
                    && l.kind == AuraFloodgateKind::AttackLock
                    && l.scope == AuraScope::SingleCard
            }));
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Spright Elf",
                "2 monsters, including a Level/Rank/Link 2 monster\nCannot be used as Link Material the turn it is Link Summoned. Your opponent cannot target monsters this card points to with card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.locks.iter().any(|l| {
                l.is_self_lock
                    && l.kind == AuraFloodgateKind::MaterialLock
                    && l.scope == AuraScope::SingleCard
            }));
            assert!(aura.shields.iter().any(|s| {
                s.primary_kind == AuraProtectionKind::TargetImmune
                    && s.scope != AuraScope::SingleCard
            }));
        }

        // D1.3: BanishLock & GY lock floodgates target Banished/GY, NEVER Monster/S&T
        for (name, ct, desc, expected_sides) in [
            (
                "Artifact Lancea",
                CardType::MONSTER | CardType::EFFECT,
                "During your opponent's turn (Quick Effect): You can Tribute this card from your hand or face-up field; neither player can banish cards for the rest of this turn.",
                &[BoardSide::Player, BoardSide::Opponent][..],
            ),
            (
                "Imperial Iron Wall",
                CardType::TRAP | CardType::CONTINUOUS,
                "Neither player can banish cards.",
                &[BoardSide::Player, BoardSide::Opponent][..],
            ),
            (
                "Chaos Hunter",
                CardType::MONSTER | CardType::EFFECT,
                "When your opponent Special Summons a monster (except during the Damage Step): You can discard 1 card; Special Summon this card from your hand. Your opponent cannot banish cards.",
                &[BoardSide::Opponent][..],
            ),
            (
                "Necrovalley",
                CardType::SPELL | CardType::FIELD,
                "All \"Gravekeeper's\" monsters gain 500 ATK/DEF. Cards in the GY cannot be banished. Negate any card effect that would move a card in the GY to a different place. Negate any card effect that changes Types or Attributes in the GY.",
                &[BoardSide::Player, BoardSide::Opponent][..],
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks
                    .iter()
                    .all(|l| matches!(l.zone, DuelZone::Banished | DuelZone::GY)),
                "{name} must ONLY lock Banished/GY (never Monster/S&T), got {:?}",
                aura.locks
            );
            for &side in expected_sides {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.side == side
                            && l.zone == DuelZone::Banished
                            && l.kind == AuraFloodgateKind::BanishLock
                    }),
                    "{name} must emit BanishLock on {side:?} Banished, got {:?}",
                    aura.locks
                );
            }
        }

        // D1.4: Monster-only vs Spell/Trap-only floodgates stay on their exact zones
        for (name, ct, desc, expected_zone, forbidden_zone) in [
            (
                "There Can Be Only One",
                CardType::TRAP | CardType::CONTINUOUS,
                "Each player can only control 1 monster of each Type. If a player controls 2 or more monsters of the same Type, they must send some to the GY so they control no more than 1 monster of that Type.",
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
            ),
            (
                "Gozen Match",
                CardType::TRAP | CardType::CONTINUOUS,
                "Each player can only control 1 Attribute of monster. Send all other face-up monsters they control to the GY.",
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
            ),
            (
                "Rivalry of Warlords",
                CardType::TRAP | CardType::CONTINUOUS,
                "Each player can only control 1 Type of monster. Send all other face-up monsters they control to the GY.",
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
            ),
            (
                "Zombie World",
                CardType::SPELL | CardType::FIELD,
                "All monsters on the field and in the GYs become Zombie monsters. Neither player can Tribute Summon monsters, except Zombie monsters.",
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
            ),
            (
                "Mystic Mine",
                CardType::SPELL | CardType::FIELD,
                "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack.",
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
            ),
            (
                "Anti-Spell Fragrance",
                CardType::TRAP | CardType::CONTINUOUS,
                "Both players must Set Spell Cards before activating them. If either player Sets a Spell Card, that Spell Card cannot be activated until their next turn.",
                DuelZone::SpellTrapZone,
                DuelZone::MonsterZone,
            ),
            (
                "Secret Village of the Spellcasters",
                CardType::SPELL | CardType::FIELD,
                "If only you control a Spellcaster monster, your opponent cannot activate Spell Cards. If you control no Spellcaster monsters, you cannot activate Spell Cards.",
                DuelZone::SpellTrapZone,
                DuelZone::MonsterZone,
            ),
            (
                "Red Reboot",
                CardType::TRAP | CardType::COUNTER,
                "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card face-down, then they can Set 1 other Trap directly from their Deck. For the rest of this turn after this card resolves, your opponent cannot activate Trap Cards. You can activate this card from your hand by paying half your LP.",
                DuelZone::SpellTrapZone,
                DuelZone::MonsterZone,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| l.zone == expected_zone),
                "{name} must lock {expected_zone:?}, got {:?}",
                aura.locks
            );
            assert!(
                aura.locks.iter().all(|l| l.zone != forbidden_zone),
                "{name} must NOT leak onto {forbidden_zone:?}, got {:?}",
                aura.locks
            );
        }

        // D1.5: Raidraptor - Ultimate Falcon (Opponent-only ActivationLock) & Branded Lost (no SummonLock)
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Raidraptor - Ultimate Falcon",
                "3 Level 10 Winged Beast monsters\nUnaffected by other cards' effects. You can detach 1 material from this card; for the rest of this turn, all monsters your opponent controls lose 1000 ATK, also your opponent cannot activate cards or effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().all(|l| l.side == BoardSide::Opponent && l.kind == AuraFloodgateKind::ActivationLock),
                "Raidraptor - Ultimate Falcon must lock ONLY Opponent with ActivationLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Branded Lost",
                "The activation of your cards and effects that include an effect that Fusion Summons a Fusion Monster cannot be negated, also your opponent cannot activate cards or effects when a monster is Fusion Summoned this way. If you Fusion Summon a Fusion Monster: You can add 1 \"Fallen of Albaz\", or 1 monster that mentions it, from your Deck to your hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura
                .rule_modifiers
                .contains(&AuraRuleModifierKind::Unrespondable));
            assert!(
                aura.locks.iter().all(|l| {
                    l.kind != AuraFloodgateKind::SummonLock && l.zone != DuelZone::ExtraDeck
                }),
                "Branded Lost must NOT emit SummonLock or ExtraDeck lock, got {:?}",
                aura.locks
            );
        }

        // D1.6: Continuous AttackLock barriers (Swords of Revealing Light, Messenger of Peace)
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Swords of Revealing Light",
                "After this card's activation, it remains on the field, but you must destroy it during the End Phase of your opponent's 3rd turn. When this card is activated: If your opponent controls a face-down monster, flip all monsters they control face-up. While this card is face-up on the field, your opponent's monsters cannot declare an attack.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Swords of Revealing Light must emit Opponent MonsterZone AttackLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Messenger of Peace",
                "Monsters with 1500 or more ATK cannot declare an attack. Once per turn, during your Standby Phase, pay 100 LP or destroy this card.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for side in BoardSide::ALL {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::AttackLock
                            && l.side == side
                            && l.zone == DuelZone::MonsterZone
                    }),
                    "Messenger of Peace must emit {side:?} MonsterZone AttackLock, got {:?}",
                    aura.locks
                );
            }
        }

        // D1.7: Multi-card AnyCard protections on Monsters shield BOTH MonsterZone and SpellTrapZone
        for (name, ct, desc) in [
            (
                "Lord of the Heavenly Prison",
                CardType::MONSTER | CardType::EFFECT,
                "During your Main Phase: You can activate this effect; this card in your hand becomes revealed until the end of your opponent's turn. While this card is revealed by this effect, Set cards on the field cannot be destroyed by card effects.",
            ),
            (
                "Dingirsu, the Orcust of the Evening Star",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "2 Level 8 monsters\nIf a card(s) you control would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
            ),
            (
                "Hugin the Runick Wings",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "2 \"Runick\" monsters\nIf another card(s) you control would be destroyed by card effect, you can banish this card you control instead.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for expected_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert!(
                    aura.shields
                        .iter()
                        .any(|s| s.zone() == Some(expected_zone) && s.scope != AuraScope::SingleCard),
                    "{name} must shield {expected_zone:?} as multi-card, got {:?}",
                    aura.shields
                );
            }
        }

        // D1.8: Kuriboh LP DamagePrevention targets PlayerLp (NOT MonsterZone)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Kuriboh",
                "During damage calculation, if your opponent's monster attacks (Quick Effect): You can discard this card; you take no battle damage from that battle.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.shields.iter().any(|s| {
                s.primary_kind == AuraProtectionKind::DamagePrevention
                    && s.side == BoardSide::Player
                    && s.target == AuraShieldTarget::PlayerLp
            }));
            assert!(aura
                .shields
                .iter()
                .all(|s| s.zone() != Some(DuelZone::MonsterZone)));
        }

        // D1.11: GY -> Deck redirects fire on Amazoness Trainee & Grave Protector
        for (name, desc) in [
            (
                "Amazoness Trainee",
                "Monsters destroyed by battle with this card are placed on the bottom of the Deck instead of going to the GY. If this card destroys an opponent's monster by battle: It gains 200 ATK.",
            ),
            (
                "Grave Protector",
                "Any monster destroyed by battle is shuffled into the Deck instead of going to the GY.",
            ),
        ] {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.redirects.iter().any(|r| r.dest == AuraRedirectDest::Deck),
                "{name} must emit AuraRedirectDest::Deck redirect, got {:?}",
                aura.redirects
            );
        }

        // D1.12: Deck & ExtraDeck self-origins on SummonCondition & InherentSummon
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Awakening of the Possessed - Rasenryu",
                "You can Special Summon this card (from your hand or Deck) by sending 1 face-up Spellcaster monster and 1 face-up Level 4 or lower WIND monster you control to the GY.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Hand));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Deck));
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Red-Eyes Black Metal Dragon",
                "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your Deck) by Tributing \"Red-Eyes Black Dragon\" equipped with \"Metalmorph\".",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.origin_beacons.contains(&SelfOriginKind::Deck));
        }
        for (name, ct, desc) in [
            (
                "ABC-Dragon Buster",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "\"A-Assault Core\" + \"B-Buster Drake\" + \"C-Crush Wyvern\"\nMust first be Special Summoned (from your Extra Deck) by banishing the above cards you control and/or from your GY.",
            ),
            (
                "Ultimaya Tzolkin",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                "Cannot be Synchro Summoned. Must be Special Summoned (from your Extra Deck) by sending 2 Level 5 or higher monsters you control with the same Level to the GY (1 Tuner and 1 non-Tuner).",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.origin_beacons.contains(&SelfOriginKind::ExtraDeck),
                "{name} must emit SelfOriginKind::ExtraDeck, got {:?}",
                aura.origin_beacons
            );
        }

        // D1.13: Continuous effect negation is EffectNegate (not ActivationLock)
        for (name, ct, desc, expected_zone) in [
            (
                "Skill Drain",
                CardType::TRAP | CardType::CONTINUOUS,
                "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field (but their effects can still be activated).",
                DuelZone::MonsterZone,
            ),
            (
                "Imperial Order",
                CardType::TRAP | CardType::CONTINUOUS,
                "Negate all Spell effects on the field. Once per turn, during the Standby Phase, you must pay 700 LP (this is not optional), or this card is destroyed.",
                DuelZone::SpellTrapZone,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.zone == expected_zone && l.kind == AuraFloodgateKind::EffectNegate
                }),
                "{name} must emit EffectNegate on {expected_zone:?}, got {:?}",
                aura.locks
            );
        }

        // D1.14: AttackTargetImmune separated from BattleIndestructible (Avramax, Ultimaya Tzolkin)
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Mekk-Knight Crusadia Avramax",
                "2+ monsters Special Summoned from the Extra Deck\nWhile this Link Summoned card is on the field, your opponent cannot target this card with card effects, also their monsters cannot target monsters for attacks, except this one.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(aura.shields.iter().any(|s| {
                s.scope == AuraScope::SingleCard
                    && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0
            }));
            assert!(aura.shields.iter().any(|s| {
                s.scope != AuraScope::SingleCard
                    && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune)) != 0
            }));
            assert!(aura.shields.iter().all(|s| {
                (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible)) == 0
            }));
        }

        // D1.15: Per-effect scoping (Borrelend Dragon Eff 2 vs Eff 3; Eldlich Eff 1 vs Eff 2)
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Borrelend Dragon",
                "3+ Effect Monsters\nCannot be destroyed by battle or card effects, also neither player can target this card with monster effects. This card can attack all monsters your opponent controls, once each. (Quick Effect): You can target 1 Effect Monster on the field and 1 \"Rokket\" monster in your GY; negate the effects of that monster on the field, and if you do, Special Summon that other monster from your GY. Your opponent cannot activate cards or effects in response to this effect's activation.",
                ct,
            );
            assert!(steps.len() >= 3);
            let eff2_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                !eff2_aura
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "Borrelend Eff 2 (Multi-Attack) must NOT inherit Eff 3 Unrespondable"
            );
            let last_idx = steps.len() - 1;
            let eff3_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(
                eff3_aura
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "Borrelend Eff 3 (Quick Effect) MUST show Unrespondable"
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Eldlich the Golden Lord",
                "You can send this card and 1 Spell/Trap from your hand to the GY, then target 1 card on the field; send it to the GY. If this card is in your GY: You can send 1 Spell/Trap you control to the GY; add this card to your hand, then you can Special Summon 1 Zombie monster from your hand, and if you do, until the end of your opponent's turn, it gains 1000 ATK/DEF and cannot be destroyed by card effects.",
                ct,
            );
            assert!(steps.len() >= 4);
            let eff1_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                eff1_aura.shields.is_empty(),
                "Eldlich Eff 1 must NOT leak Eff 2 temporary protection shield, got {:?}",
                eff1_aura.shields
            );
            let last_idx = steps.len() - 1;
            let eff2_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (last_idx, 1));
            assert!(
                eff2_aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "Eldlich Eff 2 MUST emit SingleCard DestructionImmune shield, got {:?}",
                eff2_aura.shields
            );
        }
    }

    #[test]
    fn pass2_ticket5_emz_auras_spright_elf_field_shields_attack_target_negate_and_rules() {
        // 1. Link Monsters & EMZ-summoned Expurrely Noir place SingleCard self-auras on EMZ (`on_emz == true`)
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Underworld Goddess of the Closed World",
                "4+ Effect Monsters\nYou can also use 1 monster your opponent controls as material to Link Summon this card. If this card is Link Summoned: You can negate the effects of all face-up monsters your opponent currently controls. This Link Summoned card is unaffected by your opponent's activated effects, unless they target this card. Once per turn, when your opponent activates a card or effect that includes Special Summoning a monster(s) from the GY (Quick Effect): You can negate the activation.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.primary_kind == AuraProtectionKind::Unaffected
                }),
                "Underworld Goddess must anchor SingleCard Unaffected shield to EMZ, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Expurrely Noir",
                "2 Level 7 monsters\nYou can also Xyz Summon this card by using a Rank 2 monster you control with 5 or more materials. (Transfer its materials to this card.) This card is unaffected by your opponent's activated effects while it has 5 or more materials. You can detach 2 materials from this card, then target 1 card your opponent controls or in their GY; place it on the bottom of the Deck. This is a Quick Effect if this card has a Level 1 \"Purrely\" monster as material.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.primary_kind == AuraProtectionKind::Unaffected
                }),
                "Expurrely Noir must emit SingleCard Unaffected shield on Player MonsterZone, got {:?}",
                aura.shields
            );
            // Active Xyz Summon step `(0, 1)` must NOT leak the separate passive Unaffected shield
            let summon_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                summon_aura.shields.is_empty(),
                "Expurrely Noir InherentSummon step must NOT leak passive Unaffected shield, got {:?}",
                summon_aura.shields
            );
        }

        // 2. Spright Elf & Protocol Gardna: NO SpellTrapZone regression, LinkedSlots bitmask, EMZ self-lock
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = LinkMarkers::BOTTOM_LEFT | LinkMarkers::BOTTOM_RIGHT;
            let (doc, gist, steps) = compile_with_gist(
                "Spright Elf",
                "2 monsters, including a Level/Rank/Link 2 monster\nCannot be used as Link Material the turn it is Link Summoned. Your opponent cannot target monsters this card points to with card effects. During the Main Phase (Quick Effect): You can target 1 Level 2 monster in your GY, or, if your opponent controls a monster, you can target 1 Rank/Link 2 monster instead; Special Summon it. You can only use this effect of \"Spright Elf\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.zone() == Some(DuelZone::SpellTrapZone)),
                "Spright Elf MUST NOT shield SpellTrapZone, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots((1 << 0) | (1 << 2))
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0
                }),
                "Spright Elf must emit LinkedSlots(0b00101) TargetImmune shield, got {:?}",
                aura.shields
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.kind == AuraFloodgateKind::MaterialLock
                        && l.scope == AuraScope::SingleCard
                        && l.on_emz
                }),
                "Spright Elf self MaterialLock must anchor on EMZ, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let markers = LinkMarkers::LEFT | LinkMarkers::RIGHT;
            let (doc, gist, steps) = compile_with_gist(
                "Protocol Gardna",
                "2 Cyberse monsters\nYour opponent's monsters cannot target monsters this card points to for attacks. The first time this card would be destroyed by battle each turn, it is not destroyed, and you take no battle damage from that battle.",
                ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(markers),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots((1 << 1) | (1 << 3))
                        && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune))
                            != 0
                }),
                "Protocol Gardna must emit LinkedSlots AttackTargetImmune shield, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                }),
                "Protocol Gardna self BattleIndestructible shield must anchor on EMZ, got {:?}",
                aura.shields
            );
        }

        // 3. Field Spells & Continuous Spells self-protection stay in Field / SpellTrapZone (never MonsterZone)
        for (name, ct, desc, expected_zone) in [
            (
                "The Most Distant, Deepest Depths",
                CardType::SPELL | CardType::FIELD,
                "While you control a Fish Synchro Monster, this card cannot be destroyed, or banished, by card effects. You can only use each of the following effects of \"The Most Distant, Deepest Depths\" once per turn. You can banish 1 Fish monster from your hand or GY; add 1 \"Ghoti\" monster from your Deck to your hand.",
                DuelZone::Field,
            ),
            (
                "The Seal of Orichalcos",
                CardType::SPELL | CardType::FIELD,
                "All monsters you control gain 500 ATK. Once per turn, this card cannot be destroyed by card effects. While you control 2 or more face-up Attack Position monsters, your opponent cannot target your monster(s) with the lowest ATK for an attack.",
                DuelZone::Field,
            ),
            (
                "F.A. Winners",
                CardType::SPELL | CardType::CONTINUOUS,
                "If you control a \"F.A.\" monster, this card cannot be destroyed by your opponent's card effects. When your \"F.A.\" monster whose Level is at least 5 higher than its original Level battles an opponent's monster and inflicts battle damage to them: You can banish 1 card from your hand, field, or GY.",
                DuelZone::SpellTrapZone,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.zone() == Some(expected_zone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "{name} self-protection must shield {expected_zone:?} with SingleCard, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "{name} self-protection must NOT leak onto MonsterZone, got {:?}",
                aura.shields
            );
        }

        // 4. Single-card self attack-target immunity (`Ultimaya Tzolkin`, `Sphere Mode`, `Command Knight`, `Otoshidamashi`)
        for (name, ct, desc, expect_target_immune) in [
            (
                "Ultimaya Tzolkin",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                "(This card's original Level is always treated as 12.)\nCannot be Synchro Summoned. Must be Special Summoned (from your Extra Deck) by sending 2 Level 5 or higher monsters you control with the same Level to the GY (1 Tuner and 1 non-Tuner). Once per turn, when a Spell/Trap(s) is Set on your field (except during the Damage Step): You can Special Summon 1 \"Power Tool\" Synchro Monster or 1 Level 7 or 8 Dragon Synchro Monster from your Extra Deck. While you control another Synchro Monster, monsters cannot target this card for attacks, also neither player can target it with card effects.",
                true,
            ),
            (
                "The Winged Dragon of Ra - Sphere Mode",
                CardType::MONSTER | CardType::EFFECT,
                "Cannot be Special Summoned. Requires 3 Tributes from either side of the field to Normal Summon to that side of the field (cannot be Normal Set), then shift control to this card's owner during the End Phase of the next turn. Cannot attack. Your opponent cannot target this card with card effects, also monsters your opponent controls cannot target this card for attacks.",
                true,
            ),
            (
                "Command Knight",
                CardType::MONSTER | CardType::EFFECT,
                "All Warrior monsters you control gain 400 ATK. If you control another monster, monsters your opponent controls cannot target this card for attacks.",
                false,
            ),
            (
                "Otoshidamashi",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
                "While you control a monster that is not a Tuner, your opponent's monsters cannot target this card for attacks.",
                false,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.scope == AuraScope::SingleCard),
                "{name} self attack-target immunity must ONLY emit SingleCard shields (no 5-slot umbrella), got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune))
                            != 0
                        && (!expect_target_immune
                            || (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune))
                                != 0)
                }),
                "{name} must emit merged SingleCard AttackTargetImmune shield, got {:?}",
                aura.shields
            );
        }

        // 5. Continuous EffectNegate floodgates (`Royal Decree`, `Destiny HERO - Plasma`, `Lose 1 Turn`)
        for (name, ct, desc, expected_zone, expected_sides) in [
            (
                "Royal Decree",
                CardType::TRAP | CardType::CONTINUOUS,
                "Negate all other Trap effects on the field.",
                DuelZone::SpellTrapZone,
                &[BoardSide::Player, BoardSide::Opponent][..],
            ),
            (
                "Destiny HERO - Plasma",
                CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON,
                "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by Tributing 3 monsters. Negate the effects of face-up monsters while your opponent controls them. Once per turn: You can target 1 monster your opponent controls; equip that target to this card (max. 1).",
                DuelZone::MonsterZone,
                &[BoardSide::Opponent][..],
            ),
            (
                "Lose 1 Turn",
                CardType::TRAP | CardType::CONTINUOUS,
                "Activate only if you currently control no Special Summoned monsters. While a monster is face-up on the field, negate its effects during the turn that monster was Special Summoned. If an Effect Monster(s) is Special Summoned in Attack Position: Change it to Defense Position.",
                DuelZone::MonsterZone,
                &[BoardSide::Player, BoardSide::Opponent][..],
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for &side in expected_sides {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::EffectNegate
                            && l.side == side
                            && l.zone == expected_zone
                            && !l.is_self_lock
                    }),
                    "{name} must emit EffectNegate on ({side:?}, {expected_zone:?}), got {:?}",
                    aura.locks
                );
            }
        }

        // 6. Dimensional Barrier locks BOTH Monster Zones (`ClauseActor::Both`)
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Dimensional Barrier",
                "Declare 1 monster card type (Ritual, Fusion, Synchro, Xyz, or Pendulum); for the rest of this turn, neither player can Special Summon monsters of the declared type, also negate the effects of all monsters of that type while they are on the field. You can only activate 1 \"Dimensional Barrier\" per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            for side in BoardSide::ALL {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::SummonLock
                            && l.side == side
                            && l.zone == DuelZone::MonsterZone
                            && !l.is_self_lock
                    }),
                    "Dimensional Barrier must lock {side:?} MonsterZone, got {:?}",
                    aura.locks
                );
            }
        }

        // 7. Runick Fountain emits SpellFromHand (NOT TrapFromHand)
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Runick Fountain",
                "You can activate \"Runick\" Quick-Play Spell Cards from your hand during your opponent's turn. Once per turn, if you activate a \"Runick\" Quick-Play Spell Card: You can target up to 3 \"Runick\" Quick-Play Spells in your GY; place them on the bottom of your Deck in any order, then draw the same number of cards.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::SpellFromHand),
                "Runick Fountain must emit SpellFromHand, got {:?}",
                aura.rule_modifiers
            );
            assert!(
                !aura
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::TrapFromHand),
                "Runick Fountain must NOT emit TrapFromHand, got {:?}",
                aura.rule_modifiers
            );
        }

        // 8. I:P Masquerena material-granted shield emits EMZ SingleCard DestructionImmune without touching aura_scope_zones
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "I:P Masquerena",
                "2 non-Link Monsters\nDuring your opponent's Main Phase, you can (Quick Effect): Immediately after this effect resolves, Link Summon 1 Link Monster using materials you control, including this card. You can only use this effect of \"I:P Masquerena\" once per turn. A Link Monster that used this card as material cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.primary_kind == AuraProtectionKind::DestructionImmune
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && s.zone() == Some(DuelZone::MonsterZone)
                }),
                "I:P Masquerena must emit EMZ SingleCard DestructionImmune visual shield, got {:?}",
                aura.shields
            );
        }

        // 9. Hugin / Dingirsu / Lord of the Heavenly Prison include DuelZone::Field in visual shields
        for (name, ct, desc) in [
            (
                "Hugin the Runick Wings",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "2 \"Runick\" monsters\nIf this card is Special Summoned from the Extra Deck: You can discard 1 card; add 1 \"Runick\" Field Spell from your Deck to your hand. If another card(s) you control would be destroyed by card effect, you can banish this card you control instead.",
            ),
            (
                "Dingirsu, the Orcust of the Evening Star",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "2 Level 8 monsters\nYou can only Special Summon \"Dingirsu, the Orcust of the Evening Star(s)\" once per turn. You can also Xyz Summon this card by using an \"Orcust\" Link Monster you control as material. If a card(s) you control would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
            ),
            (
                "Lord of the Heavenly Prison",
                CardType::MONSTER | CardType::EFFECT,
                "During your Main Phase: You can activate this effect; this card in your hand becomes revealed until the end of your opponent's turn. While this card is revealed by this effect, Set cards on the field cannot be destroyed by card effects.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            for expected_zone in [
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
                DuelZone::Field,
            ] {
                assert!(
                    aura.shields.iter().any(|s| s.zone() == Some(expected_zone)),
                    "{name} must shield {expected_zone:?}, got {:?}",
                    aura.shields
                );
            }
        }
    }

    #[test]
    fn pass4_ticket13_trailing_while_points_to_and_anaphoric_field_self_protection() {
        let link_ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;

        // 1. Code Talker: trailing ", while this card points to a monster." MUST NOT trigger
        // is_linked_target_subject; emits EMZ SingleCard Battle+Destruction shield only.
        {
            let (doc, gist, steps) = compile_with_gist(
                "Code Talker",
                "2 Effect Monsters\nGains 500 ATK for each monster this card points to. Cannot be destroyed by battle or your opponent's card effects, while this card points to a monster.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(130)), // Top + Bottom
            );
            let expected_flags = protection_bit(AuraProtectionKind::BattleIndestructible)
                | protection_bit(AuraProtectionKind::DestructionImmune);
            assert_eq!(
                aura.shields.len(),
                1,
                "Code Talker must emit exactly 1 merged EMZ self-protection shield, got {:?}",
                aura.shields
            );
            let s = &aura.shields[0];
            assert_eq!(s.zone(), Some(DuelZone::MonsterZone));
            assert_eq!(s.scope, AuraScope::SingleCard);
            assert!(
                s.on_emz,
                "Code Talker shield must anchor on EMZ, got {:?}",
                s
            );
            assert_eq!(
                s.flags_mask & expected_flags,
                expected_flags,
                "Code Talker must merge Battle + Destruction flags, got {:?}",
                s
            );
        }

        // 2. Gorgon of Zilofthonia: trailing ", while this card points to no monsters."
        // MUST emit EMZ SingleCard Battle+Destruction shield and NEVER a 5-slot MultiCardGroup umbrella.
        {
            let (doc, gist, steps) = compile_with_gist(
                "Gorgon of Zilofthonia",
                "2+ Effect Monsters\nYou cannot Summon/Set monsters to a zone(s) this card points to. Monsters this card points to cannot attack, also their activated effects are negated. Gains ATK equal to the total original ATK of monsters this card points to. Cannot be destroyed by battle or monster effects, while this card points to no monsters.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(448)), // TL + T + TR (linked_mmz_slots_mask == 0)
            );
            let expected_flags = protection_bit(AuraProtectionKind::BattleIndestructible)
                | protection_bit(AuraProtectionKind::DestructionImmune);
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && (s.flags_mask & expected_flags) == expected_flags
                }),
                "Gorgon of Zilofthonia must emit EMZ SingleCard Battle+Destruction shield, got {:?}",
                aura.shields
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.scope == AuraScope::MultiCardGroup || !s.on_emz),
                "Gorgon of Zilofthonia must NOT emit a non-EMZ or MultiCardGroup shield, got {:?}",
                aura.shields
            );
        }

        // 3. Earthbound Geoglyph: anaphoric Field Spell self-protection merges onto DuelZone::Field
        // with ZERO phantom MonsterZone shield.
        {
            let field_ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Earthbound Geoglyph",
                "While any Level 10 monsters are on the field, neither player can target this card with card effects, also it cannot be destroyed by card effects. You can treat 1 Synchro Monster as 2 Tributes for the Tribute Summon of an \"Earthbound Immortal\" monster. If a Synchro Monster(s) is Special Summoned (except during the Damage Step): You can add 1 \"Earthbound Immortal\" Spell/Trap from your Deck to your hand. You can only use this effect of \"Earthbound Geoglyph\" once per turn.",
                field_ct,
            );
            let aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(field_ct), (0, 0));
            let expected_flags = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::DestructionImmune);
            assert_eq!(
                aura.shields.len(),
                1,
                "Earthbound Geoglyph must emit exactly 1 merged Field shield, got {:?}",
                aura.shields
            );
            let s = &aura.shields[0];
            assert_eq!(s.zone(), Some(DuelZone::Field));
            assert_eq!(s.scope, AuraScope::SingleCard);
            assert_eq!(
                s.flags_mask & expected_flags,
                expected_flags,
                "Earthbound Geoglyph must merge Target + Destruction flags on Field, got {:?}",
                s
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.zone() == Some(DuelZone::MonsterZone)),
                "Earthbound Geoglyph must NOT leak a phantom MonsterZone shield, got {:?}",
                aura.shields
            );
        }

        // 4. Regression controls: Excode Talker, Geonator Transverser, Spright Elf, Aromaseraphy Jasmine
        {
            // Excode Talker (T + L + R, markers = 168): "Monsters this card points to gain 500 ATK, also they cannot be destroyed by card effects."
            let (doc, gist, steps) = compile_with_gist(
                "Excode Talker",
                "2+ Cyberse monsters\nWhen this card is Link Summoned: You can choose unused Main Monster Zones equal to the number of monsters currently in the Extra Monster Zones; those zones cannot be used while this monster is face-up on the field. You can only use this effect of \"Excode Talker\" once per turn. Monsters this card points to gain 500 ATK, also they cannot be destroyed by card effects.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(168)),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && !s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "Excode Talker must keep linked-monster DestructionImmune on MMZ, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| s.on_emz),
                "Excode Talker must NOT shield itself on EMZ, got {:?}",
                aura.shields
            );
        }

        {
            // Geonator Transverser (TR + BL, markers = 257): coexisting LinkedSlots(1 << 0) + EMZ SingleCard
            let (doc, gist, steps) = compile_with_gist(
                "Geonator Transverser",
                "2 Effect Monsters\nThis linked card and monsters it points to cannot be destroyed by your opponent's card effects. If this card points to 2 monsters: You can switch control of those monsters. You can only use this effect of \"Geonator Transverser\" once per turn.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(257)),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots(1 << 0)
                        && !s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "Geonator Transverser must emit LinkedSlots(1 << 0) MMZ shield, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "Geonator Transverser must emit EMZ SingleCard self shield, got {:?}",
                aura.shields
            );
        }

        {
            // Spright Elf (BL + BR, markers = 5): LinkedSlots(0b00101) TargetImmune on MMZ only
            let (doc, gist, steps) = compile_with_gist(
                "Spright Elf",
                "2 monsters, including a Level/Rank/Link 2 monster\nCannot be used as Link Material the turn it is Link Summoned. Your opponent cannot target monsters this card points to with card effects. During the Main Phase (Quick Effect): You can target 1 Level 2 monster in your GY, or, if your opponent controls a monster, you can target 1 Rank/Link 2 monster instead; Special Summon it. You can only use this effect of \"Spright Elf\" once per turn.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(5)),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots((1 << 0) | (1 << 2))
                        && !s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0
                }),
                "Spright Elf must emit LinkedSlots((1<<0)|(1<<2)) TargetImmune on MMZ, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| s.on_emz),
                "Spright Elf must NOT shield itself on EMZ, got {:?}",
                aura.shields
            );
        }

        {
            // Aromaseraphy Jasmine (BL + BR, markers = 5): coexisting LinkedSlots(0b00101) + EMZ SingleCard
            let (doc, gist, steps) = compile_with_gist(
                "Aromaseraphy Jasmine",
                "2 Plant monsters\nIf your LP are higher than your opponent's, this card and any Plant monsters it points to cannot be destroyed by battle. You can Tribute 1 monster this card points to; Special Summon 1 Plant monster from your Deck in Defense Position. You can only use this effect of \"Aromaseraphy Jasmine\" once per turn. Once per turn, if you gain LP: Add 1 Plant monster from your Deck to your hand.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(5)),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::LinkedSlots((1 << 0) | (1 << 2))
                        && !s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "Aromaseraphy Jasmine must emit LinkedSlots((1<<0)|(1<<2)) BattleIndestructible on MMZ, got {:?}",
                aura.shields
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "Aromaseraphy Jasmine must emit EMZ SingleCard BattleIndestructible shield, got {:?}",
                aura.shields
            );
        }

        {
            // Protocol Gardna (L + R, markers = 40): linked-monster attack-target immunity on MMZ only
            let (doc, gist, steps) = compile_with_gist(
                "Protocol Gardna",
                "2 Cyberse monsters\nYour opponent's monsters cannot target monsters this card points to for attacks. The first time this card would be destroyed by battle each turn, it is not destroyed, and you take no battle damage from that battle.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(40)),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && !s.on_emz
                        && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune))
                            != 0
                }),
                "Protocol Gardna must keep linked-monster AttackTargetImmune on MMZ, got {:?}",
                aura.shields
            );
        }

        {
            // Honeybot (L + R, markers = 40): linked-monster Target + Battle protection on MMZ only
            let (doc, gist, steps) = compile_with_gist(
                "Honeybot",
                "2 Cyberse monsters\nNeither player can target monsters this card points to with card effects, and those monsters cannot be destroyed by battle.",
                link_ct,
            );
            let aura = extract_board_aura_state_with_link_markers(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(link_ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(40)),
            );
            let expected_flags = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::BattleIndestructible);
            assert!(
                aura.shields.iter().any(|s| {
                    s.zone() == Some(DuelZone::MonsterZone)
                        && !s.on_emz
                        && (s.flags_mask & expected_flags) == expected_flags
                }),
                "Honeybot must keep linked-monster Target+Battle protection on MMZ, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| s.on_emz),
                "Honeybot must NOT shield itself on EMZ, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn pass5_ticket15_steelswarm_origin_side_guard() {
        let link_ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
        // Steelswarm Origin (T + B, markers = 130):
        // "While this card points to a monster, neither player can target it with card effects, also it cannot be destroyed by battle or card effects."
        // MUST emit ONLY 1 EMZ Left Player SingleCard shield (Target + Battle + Destruction) and ZERO Opponent-side shields.
        let (doc, gist, steps) = compile_with_gist(
            "Steelswarm Origin",
            "2 \"lswarm\" monsters\nWhile this card is in the Extra Monster Zone, if a monster would be Special Summoned from the Extra Deck to the Main Monster Zone, it must be Summoned in the zone this card points to. While this card points to a monster, neither player can target it with card effects, also it cannot be destroyed by battle or card effects. Once per turn, when a monster(s) on the field is destroyed by battle or by card effect: You can Special Summon Level 4 or lower \"lswarm\" monsters from your Deck in Defense Position, up to the number destroyed.",
            link_ct,
        );
        let aura = extract_board_aura_state_with_link_markers(
            Some(&doc),
            Some(&gist),
            &steps,
            Some(link_ct),
            (0, 0),
            Some(LinkMarkers::from_bits_truncate(130)),
        );
        let expected_flags = protection_bit(AuraProtectionKind::TargetImmune)
            | protection_bit(AuraProtectionKind::BattleIndestructible)
            | protection_bit(AuraProtectionKind::DestructionImmune);
        assert_eq!(
            aura.shields.len(),
            1,
            "Steelswarm Origin must emit exactly 1 Player EMZ shield with zero Opponent-side leak, got {:?}",
            aura.shields
        );
        let sh = &aura.shields[0];
        assert_eq!(sh.side, BoardSide::Player);
        assert_eq!(sh.zone(), Some(DuelZone::MonsterZone));
        assert_eq!(sh.scope, AuraScope::SingleCard);
        assert!(sh.on_emz, "Steelswarm Origin shield must anchor on EMZ");
        assert_eq!(
            sh.flags_mask & expected_flags,
            expected_flags,
            "Steelswarm Origin must merge Target + Battle + Destruction into Full Aegis, got {:?}",
            sh
        );

        // Regression control: Necroworld Banshee ("\"Zombie World\" in the Field Zone cannot be destroyed by card effects, also neither player can target it with card effects.")
        // MUST still emit symmetric shields on BOTH Player and Opponent sides.
        let eff_ct = CardType::MONSTER | CardType::EFFECT;
        let (doc, gist, steps) = compile_with_gist(
            "Necroworld Banshee",
            "\"Zombie World\" in the Field Zone cannot be destroyed by card effects, also neither player can target it with card effects.",
            eff_ct,
        );
        let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(eff_ct), (0, 0));
        let sides: Vec<BoardSide> = aura.shields.iter().map(|s| s.side).collect();
        assert!(
            sides.contains(&BoardSide::Player) && sides.contains(&BoardSide::Opponent),
            "Necroworld Banshee must keep symmetric shields on both sides, got {:?}",
            aura.shields
        );
    }

    #[test]
    fn epic_5ao_passive_effect_scoping_and_new_variants_invariants() {
        use crate::gist::RecipeWindow;
        use crate::visualizer::{DurationExpirySpec, SubActionDetail};

        // ---- Ticket 1 (5ao.1): Effect-scoped protections, BanishImmune, TributeImmune, NegationImmune ----

        // 1A. Red-Eyes Dark Dragoon: passive protections stay strictly in their own tabs, zero leak to Effects 3 & 4
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Red-Eyes Dark Dragoon",
                "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.",
                ct,
            );
            assert_eq!(gist.recipes.len(), 4);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert_eq!(eff1.shields.len(), 1);
            assert_eq!(
                eff1.shields[0].flags_mask,
                protection_bit(AuraProtectionKind::DestructionImmune)
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert_eq!(eff2.shields.len(), 1);
            assert_eq!(
                eff2.shields[0].flags_mask,
                protection_bit(AuraProtectionKind::TargetImmune)
            );
            for active_recipe in &gist.recipes[2..] {
                let active_aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (active_recipe.step_start, 1),
                    None,
                    Some(active_recipe.block_span),
                );
                assert!(
                    active_aura.shields.is_empty(),
                    "Dragoon active effect {:?} must NOT leak passive shields, got {:?}",
                    active_recipe.summary,
                    active_aura.shields
                );
            }
        }

        // 1B. Minerva, the Athenian Lightsworn: BanishImmune + whole-card aura_scope_zones parity
        {
            let ct = CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Minerva, the Athenian Lightsworn",
                "1 Tuner + 1+ non-Tuner monsters\n\"Lightsworn\" monsters you control cannot be banished by card effects. You can only use each of the following effects of \"Minerva, the Athenian Lightsworn\" once per turn. If this card is Synchro Summoned: You can send \"Lightsworn\" monsters with different Types from your Deck to the GY, up to the number of \"Lightsworn\" monsters used as material for this card. You can banish up to 4 \"Lightsworn\" monsters from your GY; send that many cards from the top of your Deck to the GY.",
                ct,
            );
            let whole = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                whole.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BanishImmune)) != 0
                }),
                "Minerva must emit Player MonsterZone BanishImmune shield, got {:?}",
                whole.shields
            );
            assert!(
                whole.aura_scope_zones.contains(&DuelZone::Banished)
                    && whole.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Minerva whole-card aura_scope_zones must retain Banished + MonsterZone, got {:?}",
                whole.aura_scope_zones
            );
            let eff2_aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2_aura.shields.is_empty(),
                "Minerva Synchro Summon effect must NOT leak BanishImmune shield, got {:?}",
                eff2_aura.shields
            );
        }

        // 1C. Darkest Diabolos, Lord of the Lair: TributeImmune + TargetImmune on Player MZ only, zero leak
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Darkest Diabolos, Lord of the Lair",
                "Your opponent cannot Tribute this face-up card on the field, and cannot target it with card effects. You can only use each of the following effects of \"Darkest Diabolos, Lord of the Lair\" once per turn.\n● If a DARK monster you control is Tributed (except during the Damage Step): You can Special Summon this card from your GY (if it was there when the monster was Tributed) or hand (even if not).\n● You can Tribute 1 DARK monster; your opponent places 1 card from their hand on either the top or bottom of the Deck.",
                ct,
            );
            let expected = protection_bit(AuraProtectionKind::TributeImmune)
                | protection_bit(AuraProtectionKind::TargetImmune);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.iter().all(|s| s.side == BoardSide::Player),
                "Darkest Diabolos must emit ZERO Opponent shields, got {:?}",
                eff1.shields
            );
            assert!(
                eff1.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & expected) == expected
                }),
                "Darkest Diabolos Effect 1 must emit SingleCard TributeImmune+TargetImmune, got {:?}",
                eff1.shields
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.is_empty(),
                "Darkest Diabolos active effect must NOT leak TributeImmune/TargetImmune, got {:?}",
                eff2.shields
            );
        }

        // 1D. Avida, Rebuilder of Worlds: NegationImmune distinct from Unrespondable
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Avida, Rebuilder of Worlds",
                "This card's Special Summon cannot be negated. If this card is Special Summoned: Shuffle all other monsters that are banished, on the field, and in the GYs into the Decks.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune),
                "Avida Effect 1 must emit NegationImmune, got {:?}",
                eff1.rule_modifiers
            );
            assert!(
                !eff1
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "Avida pure negation immunity must NOT conflate with Unrespondable, got {:?}",
                eff1.rule_modifiers
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers.is_empty(),
                "Avida Effect 2 must NOT leak Effect 1's NegationImmune, got {:?}",
                eff2.rule_modifiers
            );
        }

        // ---- Ticket 2 (5ao.2): Floodgates, Zone Locks, Restrictions & Modal Bullet Self-Lock Scoping ----

        // 2A. Kashtira Shangri-Ira: Standby SS (clean) vs ZoneLock (lock only) vs DestructionReplacement (shield only)
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
            let (doc, gist, steps) = compile_with_gist(
                "Kashtira Shangri-Ira",
                "2+ Level 7 monsters\nDuring each Standby Phase: You can Special Summon 1 \"Kashtira\" monster from your Deck. You can only use the previous effect of \"Kashtira Shangri-Ira\" once per turn. Each time a card(s) your opponent owns and possesses is banished face-down (except during the Damage Step): You can choose 1 unused Main Monster Zone or Spell & Trap Zone; it cannot be used while this monster is face-up on the field. If this card on the field would be destroyed by battle or card effect, you can detach 1 material from this card instead.",
                ct,
            );
            assert_eq!(gist.recipes.len(), 3);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks.is_empty() && eff1.shields.is_empty(),
                "Shangri-Ira Eff 1 must NOT leak ZoneLock or DestructionReplacement: locks={:?} shields={:?}",
                eff1.locks,
                eff1.shields
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock)
                    && eff2.shields.is_empty(),
                "Shangri-Ira Eff 2 must emit ZoneLock ONLY: locks={:?} shields={:?}",
                eff2.locks,
                eff2.shields
            );
            let eff3 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[2].step_start, 1),
                None,
                Some(gist.recipes[2].block_span),
            );
            assert!(
                eff3.locks.is_empty()
                    && eff3
                        .shields
                        .iter()
                        .any(|s| s.primary_kind == AuraProtectionKind::DestructionReplacement),
                "Shangri-Ira Eff 3 must emit DestructionReplacement ONLY: locks={:?} shields={:?}",
                eff3.locks,
                eff3.shields
            );
        }

        // 2B. Branded Fusion: Restriction recipe owns the Extra Deck self-lock; Activate effect does NOT leak it
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Branded Fusion",
                "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material. You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters, the turn you activate this card. You can only activate 1 \"Branded Fusion\" per turn.",
                ct,
            );
            assert_eq!(gist.recipes.len(), 2);
            assert_eq!(gist.recipes[1].window, RecipeWindow::Restriction);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks.is_empty(),
                "Branded Fusion Activate effect must NOT leak separate RestrictionBlock self-lock, got {:?}",
                eff1.locks
            );
            let restr = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                restr.locks.iter().any(|l| {
                    l.is_self_lock && l.side == BoardSide::Player && l.zone == DuelZone::ExtraDeck
                }),
                "Branded Fusion Restriction tab must emit Player ExtraDeck self-lock, got {:?}",
                restr.locks
            );
        }

        // 2C. Black Luster Soldier - Envoy of the Beginning: Bullet 1 AttackLock does NOT leak to Bullet 2
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON;
            let (doc, gist, steps) = compile_with_gist(
                "Black Luster Soldier - Envoy of the Beginning",
                "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by banishing 1 LIGHT and 1 DARK monster from your GY. Once per turn, you can activate 1 of these effects.\n● Target 1 monster on the field; banish it. This card cannot attack the turn this effect is activated.\n● If this attacking card destroys an opponent's monster by battle: It can make a second attack in a row.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("BLS must emit ModalBranchGroup");
            assert_eq!(modal.branches.len(), 2);
            let b1_step = modal.branches[0].step_indices[0];
            let b2_step = modal.branches[1].step_indices[0];
            let modal_span = gist
                .recipes
                .iter()
                .find(|r| r.step_start <= b1_step && b1_step < r.step_start + r.step_count)
                .map(|r| r.block_span);
            let b1_aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (b1_step, 1),
                None,
                modal_span,
            );
            assert!(
                b1_aura
                    .locks
                    .iter()
                    .any(|l| l.is_self_lock && l.kind == AuraFloodgateKind::AttackLock),
                "BLS Bullet 1 must emit AttackLock self-lock, got {:?}",
                b1_aura.locks
            );
            let b2_aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (b2_step, 1),
                None,
                modal_span,
            );
            assert!(
                b2_aura.locks.is_empty(),
                "BLS Bullet 2 must NOT leak Bullet 1's AttackLock, got {:?}",
                b2_aura.locks
            );
        }

        // ---- Ticket 3 (5ao.4): GY Redirects, Rule Modifiers, HandReveal & Temporary Durations ----

        // 3A. Macro Cosmos: Effect 1 (SS Helios) has ZERO redirects; Effect 2 has symmetric continuous redirects
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Macro Cosmos",
                "When this card is activated: You can Special Summon 1 \"Helios - The Primordial Sun\" from your hand or Deck. While this card is face-up on the field, any card sent to the GY is banished instead.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.redirects.is_empty(),
                "Macro Cosmos Effect 1 must NOT leak GY->Banished redirect, got {:?}",
                eff1.redirects
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert_eq!(eff2.redirects.len(), 2);
            assert!(eff2.redirects.iter().all(|r| !r.is_temporary()));
        }

        // 3B. The Eye of Truth: HandReveal(Opponent) scoped to Effect 1 only
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "The Eye of Truth",
                "Your opponent must keep their hand revealed. Once per turn, during your opponent's Standby Phase, if they have a Spell in their hand: They gain 1000 LP.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.rule_modifiers
                    .contains(&AuraRuleModifierKind::HandReveal(BoardSide::Opponent)),
                "The Eye of Truth Effect 1 must emit HandReveal(Opponent), got {:?}",
                eff1.rule_modifiers
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers.is_empty(),
                "The Eye of Truth Effect 2 must NOT leak HandReveal, got {:?}",
                eff2.rule_modifiers
            );
        }

        // 3C. Temporary rule modifier expiry (`Double Summon` -> EndOfCurrentTurn vs `Runick Fountain` -> None)
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Double Summon",
                "You can conduct 2 Normal Summons/Sets this turn, not just 1.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert_eq!(
                aura.rule_modifier_expiry(AuraRuleModifierKind::ExtraNormalSummon),
                Some(DurationExpirySpec::EndOfCurrentTurn),
                "Double Summon ExtraNormalSummon must carry EndOfCurrentTurn expiry"
            );
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Runick Fountain",
                "You can activate \"Runick\" Quick-Play Spell Cards from your hand during your opponent's turn. Once per turn, if you activate a \"Runick\" Quick-Play Spell Card: You can target up to 3 \"Runick\" Quick-Play Spells in your GY; place them on the bottom of your Deck in any order, then draw the same number of cards.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(eff1
                .rule_modifiers
                .contains(&AuraRuleModifierKind::SpellFromHand));
            assert_eq!(
                eff1.rule_modifier_expiry(AuraRuleModifierKind::SpellFromHand),
                None
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers.is_empty(),
                "Runick Fountain Effect 2 must NOT leak SpellFromHand, got {:?}",
                eff2.rule_modifiers
            );
        }

        // ---- Ticket 4 (5ao.3): Non-Tuner vs Tuner, S/T Protection, Material-Granted Bullets ----

        // 4A. Visas Samsara: "treated as a non-Tuner" -> TreatAsNonTuner (NEVER TreatAsTuner)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (_doc, _gist, steps) = compile_with_gist(
                "Visas Samsara",
                "This card's name becomes \"Visas Starfrost\" while on the field or in the GY. You can target any number of your \"Visas\" monsters that are banished, in your GY, and/or on your field; shuffle those \"Visas\" monsters into the Deck, and if you do, Special Summon this card from your hand, and if you do that, this card gains 400 ATK for each monster with a different original Type shuffled into the Deck this way. You can only use this effect of \"Visas Samsara\" once per turn. If this card you control would be used as Synchro Material, you can treat it as a Tuner.",
                ct,
            );
            assert!(
                steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::TreatAsTuner),
                "Visas Samsara (positive Tuner) must still emit TreatAsTuner"
            );

            let (_doc_nt, _gist_nt, steps_nt) = compile_with_gist(
                "Virtual World Gate - Xuanwu Synthetic",
                "If this card you control is used as Synchro Material, you can treat it as a non-Tuner.",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
            );
            assert!(
                steps_nt
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::TreatAsNonTuner),
                "non-Tuner rule must emit SubActionDetail::TreatAsNonTuner, got {:?}",
                steps_nt
                    .iter()
                    .map(|s| (s.action, s.sub_detail))
                    .collect::<Vec<_>>()
            );
            assert!(
                !steps_nt
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::TreatAsTuner),
                "non-Tuner rule must NEVER misclassify as TreatAsTuner"
            );
        }

        // 4B. Dark Magician the Dragon Knight: Spells/Traps you control -> Player SpellTrapZone (NOT MonsterZone)
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dark Magician the Dragon Knight",
                "\"Dark Magician\" + 1 Dragon monster\nThis card's name becomes \"Dark Magician\" while on the field or in the GY. Your opponent cannot target Spells/Traps you control with card effects, also they cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let expected = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::DestructionImmune);
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.iter().all(|s| {
                    s.side == BoardSide::Player && s.zone() == Some(DuelZone::SpellTrapZone)
                }),
                "Dark Magician the Dragon Knight must shield Player SpellTrapZone ONLY, got {:?}",
                eff2.shields
            );
            assert!(
                eff2.shields
                    .iter()
                    .any(|s| (s.flags_mask & expected) == expected),
                "Dark Magician the Dragon Knight must merge TargetImmune + DestructionImmune on S/T, got {:?}",
                eff2.shields
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.is_empty(),
                "Dark Magician the Dragon Knight Effect 1 (name change) must NOT leak S/T shields, got {:?}",
                eff1.shields
            );
        }

        // 4C. Lyrilusc - Cobalt Sparrow: material-granted bullet emits TargetImmune without CopyEffect or aura_scope_zones FP
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Lyrilusc - Cobalt Sparrow",
                "If this card is Special Summoned: You can add 1 Level 1 Winged Beast monster from your Deck to your hand. You can only use this effect of \"Lyrilusc - Cobalt Sparrow\" once per turn. A WIND Xyz Monster that was Summoned using this card on the field as material gains this effect.\n● Your opponent cannot target this card with card effects.",
                ct,
            );
            assert!(
                !steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::CopyEffect),
                "Material-granted bullet preamble must NOT emit a bogus CopyEffect step"
            );
            let whole = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                whole.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) != 0
                }),
                "Cobalt Sparrow material-granted bullet must emit visual TargetImmune shield, got {:?}",
                whole.shields
            );
            assert!(
                !whole.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Cobalt Sparrow material-granted bullet must NOT pollute whole-card aura_scope_zones (Lua oracle parity), got {:?}",
                whole.aura_scope_zones
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.is_empty(),
                "Cobalt Sparrow Search effect must NOT leak material-granted TargetImmune shield, got {:?}",
                eff1.shields
            );
        }
    }

    #[test]
    fn epic_5ao_iter2_all_four_tickets_compiler_invariants() {
        use crate::gist::{RecipeWindow, TacticalRoleTag};

        // ---- Ticket 1 (5ao.8) ----

        // 1A. Magical Meltdown & Obelisk: passive/intransitive Unrespondable without floodgate fallback
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Meltdown",
                "When this card is activated: You can add 1 \"Aleister the Invoker\" from your Deck to your hand. The activation of your cards and effects that include an effect that Fusion Summons a Fusion Monster cannot be negated, also your opponent's cards and effects cannot activate when a monster is Fusion Summoned this way. You can only activate 1 \"Magical Meltdown\" per turn.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune)
                    && eff2
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::Unrespondable),
                "Magical Meltdown Effect 2 must emit BOTH NegationImmune and Unrespondable, got {:?}",
                eff2.rule_modifiers
            );
            assert!(
                eff2.locks.is_empty(),
                "Magical Meltdown Effect 2 must NOT fall through to floodgate locks, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Obelisk the Tormentor",
                "Requires 3 Tributes to Normal Summon (cannot be Normal Set). This card's Normal Summon cannot be negated. When Normal Summoned, cards and effects cannot be activated. Neither player can target this card with card effects. Once per turn, during the End Phase, if this card was Special Summoned: Send it to the GY. You can Tribute 2 monsters; destroy all monsters your opponent controls. This card cannot declare an attack the turn this effect is activated.",
                ct,
            );
            let obelisk_unresp_recipe = gist
                .recipes
                .iter()
                .find(|r| {
                    let s = r.block_span.slice(&doc.raw_text);
                    s.contains("When Normal Summoned")
                })
                .expect("Obelisk must have a recipe for 'When Normal Summoned, cards and effects cannot be activated.'");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(obelisk_unresp_recipe.block_span),
            );
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "Obelisk Normal Summon timing lock must emit Unrespondable, got {:?}",
                aura.rule_modifiers
            );
            assert!(
                aura.locks.is_empty(),
                "Obelisk Normal Summon timing lock must NOT fall through to permanent NO ACTIVATE floodgates, got {:?}",
                aura.locks
            );
        }

        // 1B. Mantman the Ultrahuman (coordinated Battle + Tribute) & Appliancer Breakerbuncle (for that battle -> BattleIndestructible only)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Mantman the Ultrahuman",
                "Cannot be Tributed, or be destroyed by battle, while face-up on the field. You can only use each of the following effects of \"Mantman the Ultrahuman\" once per turn. If your opponent controls a face-up card you own: You can Special Summon this card from your hand.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let expected = protection_bit(AuraProtectionKind::TributeImmune)
                | protection_bit(AuraProtectionKind::BattleIndestructible);
            assert!(
                eff1.shields
                    .iter()
                    .any(|s| (s.flags_mask & expected) == expected),
                "Mantman must emit TributeImmune + BattleIndestructible, got {:?}",
                eff1.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Appliancer Breakerbuncle",
                "During damage calculation, if an \"Appliancer\" monster you control battles an opponent's monster (Quick Effect): You can discard this card; for that battle, that monster you control cannot be destroyed, also you take no battle damage.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible)) != 0
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            == 0
                }),
                "Appliancer Breakerbuncle 'for that battle ... cannot be destroyed' must emit BattleIndestructible ONLY, got {:?}",
                eff1.shields
            );
        }

        // 1C. Supreme King Gate Magician P① named-card protection -> MultiCardGroup (with NamedCard query)
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (mut doc, gist, steps) = compile_with_gist(
                "Supreme King Gate Magician",
                "[ Pendulum Effect ]\n\"Supreme King Z-ARC\" you control cannot be banished by your opponent's card effects. During your Main Phase: You can destroy this card, and if you do, place 1 \"Supreme King Gate\" Pendulum Monster from your hand or Deck in your Pendulum Zone, except \"Supreme King Gate Magician\".\n----------------------------------------\n[ Monster Effect ]\nIf this card is Special Summoned: You can add 1 card that mentions \"Supreme King Z-ARC\" from your Deck to your hand, except a Spellcaster monster.",
                ct,
            );
            // Simulate NER resolution placing NamedCard inside CardQuery::And on Pendulum Effect 1
            if let Some(Block::NumberedEffect { sentences, .. }) = doc.pendulum_blocks.first_mut() {
                if let Some(sub) = sentences
                    .first_mut()
                    .and_then(|s| s.resolution.sub_clauses.first_mut())
                {
                    sub.queries.push(CardQuery::And(vec![
                        CardQuery::NamedCard(13331639),
                        CardQuery::Category(CardCategoryFilter::Monster),
                    ]));
                }
            }
            let p1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                p1.shields.iter().any(|s| {
                    s.scope == AuraScope::MultiCardGroup
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BanishImmune)) != 0
                }),
                "Supreme King Gate Magician P① must emit MultiCardGroup BanishImmune, got {:?}",
                p1.shields
            );
        }

        // 1D. Miscellaneousaurus: 'during this Main Phase' temporary duration expiry
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Miscellaneousaurus",
                "During the Main Phase (Quick Effect): You can send this card from your hand to the GY; during this Main Phase, Dinosaur monsters you control are unaffected by your opponent's activated effects.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields
                    .iter()
                    .any(|s| s.duration_expiry.is_some_and(|d| d.is_temporary())),
                "Miscellaneousaurus 'during this Main Phase' shield must carry temporary duration_expiry, got {:?}",
                eff1.shields
            );
        }

        // 1E. Blaze Cannon: 0-step Unaffected bullet visible alongside step-bearing bullets + temporary
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Blaze Cannon",
                "(This card is also always treated as a \"Blaze Accelerator\" card.)\nOne \"The Winged Dragon of Ra\" you control gains the following effects until the end of this turn. This card's activation and effect cannot be negated.\n● This card is unaffected by your opponent's card effects.\n● When an attack is declared involving this card: You can Tribute any number of other monsters that did not declare an attack this turn; this card gains ATK equal to the Tributed monsters' combined original ATK, until the end of this turn.\n● After damage calculation, if this card attacked: You can send all monsters your opponent controls to the GY.",
                ct,
            );
            let main_recipe = gist
                .recipes
                .iter()
                .find(|r| r.step_count > 0)
                .expect("Blaze Cannon main recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (main_recipe.step_start, 1),
                None,
                Some(main_recipe.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0
                        && s.duration_expiry.is_some_and(|d| d.is_temporary())
                }),
                "Blaze Cannon must keep 0-step Unaffected shield visible with temporary expiry, got {:?}",
                aura.shields
            );
        }

        // ---- Ticket 2 (5ao.6) ----

        // 2A. Floowandereeze & Robina: combined HOPT + coordinated subject-elided self-lock
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Floowandereeze & Robina",
                "If this face-up card would leave the field, banish it instead. You can only use each of the following effects of \"Floowandereeze & Robina\" once per turn, and cannot Special Summon during the turn you activate either effect. If this card is Normal Summoned: You can add 1 Level 4 or lower Winged Beast monster from your Deck to your hand, then immediately after this effect resolves, you can Normal Summon 1 Winged Beast monster.",
                ct,
            );
            assert!(
                gist.role_mask.contains(TacticalRoleTag::SelfLock),
                "Floowandereeze & Robina must emit TacticalRoleTag::SelfLock"
            );
            let restr_recipe = gist
                .recipes
                .iter()
                .find(|r| r.window == RecipeWindow::Restriction)
                .expect("Floowandereeze & Robina must emit a Restriction recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(restr_recipe.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.side == BoardSide::Player
                        && l.kind == AuraFloodgateKind::SummonLock
                        && l.scope == AuraScope::EntireZone
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Floowandereeze & Robina Restriction tab must emit Player EntireZone temporary SummonLock, got {:?}",
                aura.locks
            );
        }

        // 2B. Swordsoul of Mo Ye: 'player who Summoned it cannot' -> Player Extra Deck self-lock
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Swordsoul of Mo Ye",
                "If this card is Normal or Special Summoned: You can reveal 1 \"Swordsoul\" card or 1 Wyrm monster in your hand; Special Summon 1 \"Swordsoul Token\" (Wyrm/Tuner/WATER/Level 4/ATK 0/DEF 0). While that Token is in the Monster Zone, the player who Summoned it cannot Special Summon monsters from the Extra Deck, except Synchro Monsters.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::ExtraDeck
                        && l.kind == AuraFloodgateKind::SummonLock
                        && l.scope == AuraScope::EntireZone
                }),
                "Swordsoul of Mo Ye must emit Player ExtraDeck self SummonLock (NOT Opponent floodgate), got {:?}",
                eff1.locks
            );
            assert!(
                eff1.locks.iter().all(|l| l.side == BoardSide::Player),
                "Swordsoul of Mo Ye must NOT emit Opponent locks, got {:?}",
                eff1.locks
            );
        }

        // 2C. Bagooska: 'If you cannot, destroy it.' must NOT trigger false self-lock
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 41: Bagooska the Terribly Tired Tapir",
                "2 Level 4 monsters\nOnce per turn, during your Standby Phase, detach 1 material from this card. If you cannot, destroy it. This Attack Position card cannot be destroyed by your opponent's card effects.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks.is_empty(),
                "Bagooska maintenance 'If you cannot, destroy it.' must emit ZERO locks, got {:?}",
                eff1.locks
            );
            assert!(
                !gist.role_mask.contains(TacticalRoleTag::SelfLock),
                "Bagooska must NOT emit false TacticalRoleTag::SelfLock"
            );
        }

        // 2D. Junk Signal: parenthesized Extra Deck self-lock emitted visually with temporary expiry
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Junk Signal",
                "Activate 1 of these effects (also you cannot Special Summon from the Extra Deck for the rest of this turn, except Synchro Monsters);\n● Tribute 1 monster; Special Summon 1 monster, except the Tributed monster, from your hand, Deck, or GY, that is \"Junk Warrior\" or \"Stardust Dragon\", or that mentions either of them.\n● When your opponent activates a card or effect in response to your Synchro Monster's effect activation: Negate that effect.\nYou can only activate 1 \"Junk Signal\" per turn.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::ExtraDeck
                        && l.kind == AuraFloodgateKind::SummonLock
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Junk Signal parenthesized Extra Deck lock must emit temporary Player SummonLock, got {:?}",
                aura.locks
            );
        }

        // 2E. Dragonroid & Crusadia Testament: 0-step passive modal bullets exposed + zero preamble leak
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dragonroid",
                "Once per turn, if this card is in your GY: You can make this card become a Dragon monster while in the GY, until the end of this turn. You can discard this card, then activate 1 of these effects;\n● Add 1 non-WIND \"roid\" monster from your Deck to your hand.\n● This turn, the activation of your cards and effects that include an effect that Fusion Summons a Fusion Monster cannot be negated, also your opponent cannot activate cards or effects when a monster is Fusion Summoned this way.\nYou can only use this effect of \"Dragonroid\" once per turn.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Dragonroid must emit a 2-branch ExclusiveChoice ModalBranchGroup");
            assert_eq!(modal.mode, ModalBranchMode::ExclusiveChoice);
            assert_eq!(modal.branches.len(), 2);
            assert!(modal.branches[1].step_indices.is_empty());
            let eff2 = &gist.recipes[1];
            // On Option 1 preamble step (Discard), Option 2 medallions must NOT leak
            let opt1_preamble = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, 1),
                None,
                Some(eff2.block_span),
                Some(0),
            );
            assert!(
                opt1_preamble.rule_modifiers.is_empty(),
                "Dragonroid Option 1 preamble must NOT leak Option 2 medallions, got {:?}",
                opt1_preamble.rule_modifiers
            );
            // On Option 2 (passive bullet 1), BOTH NegationImmune & Unrespondable render
            let opt2 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, 1),
                None,
                Some(eff2.block_span),
                Some(1),
            );
            assert!(
                opt2.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune)
                    && opt2
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::Unrespondable),
                "Dragonroid Option 2 must emit NegationImmune + Unrespondable, got {:?}",
                opt2.rule_modifiers
            );
        }
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Crusadia Testament",
                "Activate 1 of these effects.\n● Your opponent cannot activate cards or effects in response to the activation of your \"Crusadia\" monster effects this turn.\n● After damage calculation, if your \"Crusadia\" Link Monster destroys an opponent's monster by battle: Draw cards equal to your monster's Link Rating.\nYou can only activate 1 \"Crusadia Testament\" per turn.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Crusadia Testament must emit a 2-branch ExclusiveChoice ModalBranchGroup");
            assert_eq!(modal.mode, ModalBranchMode::ExclusiveChoice);
            assert_eq!(modal.branches.len(), 2);
            assert!(modal.branches[0].step_indices.is_empty());
            assert!(modal.scoped_visible_step_indices(Some(0), 0, 1).is_empty());
            let opt1 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
                Some(0),
            );
            assert!(
                opt1.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "Crusadia Testament Option 1 must emit Unrespondable, got {:?}",
                opt1.rule_modifiers
            );
            let opt2 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
                Some(1),
            );
            assert!(
                opt2.rule_modifiers.is_empty(),
                "Crusadia Testament Option 2 must NOT leak Option 1 Unrespondable, got {:?}",
                opt2.rule_modifiers
            );
        }

        // 2F. Rainbow Kuriboh: anaphoric equip attack lock on opponent monster -> BoardSide::Opponent
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Rainbow Kuriboh",
                "You can only use each effect of \"Rainbow Kuriboh\" once per turn.\n● When an opponent's monster declares an attack: You can target that attacking monster; equip this card from your hand to that monster. It cannot attack.\n● When an opponent's monster declares a direct attack while this card is in your GY: You can Special Summon this card, but banish it when it leaves the field.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
                Some(0),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.side == BoardSide::Opponent
                        && !l.is_self_lock
                        && l.kind == AuraFloodgateKind::AttackLock
                        && l.scope == AuraScope::SingleCard
                }),
                "Rainbow Kuriboh Bullet 1 must emit Opponent SingleCard AttackLock, got {:?}",
                aura.locks
            );
        }

        // 2G. Inspector Boarder: 'previously activated that turn' must stay permanent (NOT temporary)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Inspector Boarder",
                "Cannot be Normal or Special Summoned if you control a monster. Neither player can activate monster effects unless the number of monster effects that player has previously activated that turn is less than the number of monster card types currently on the field (Ritual, Fusion, Synchro, Xyz, Pendulum, and Link).",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.locks.is_empty() && aura.locks.iter().all(|l| l.duration_expiry.is_none()),
                "Inspector Boarder permanent floodgate must NOT have temporary duration_expiry, got {:?}",
                aura.locks
            );
        }

        // ---- Ticket 3 (5ao.7) & Ticket 4 (5ao.5) ----

        // 3A. Non-modal / cumulative bullets: Time-Tearing Morganite, Great Magnus, Rhongomyniad
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Time-Tearing Morganite",
                "For the rest of this Duel, apply the following effects.\n● You cannot activate monster effects in the hand.\n● Draw 2 cards instead of 1 for your normal draw during your Draw Phase.\n● You can conduct 2 Normal Summons/Sets per turn, not just 1.\nYou can banish this card from your GY, then discard 1 \"Time-Tearing Morganite\"; your opponent cannot activate monster effects when you Normal Summon this turn.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks
                    .iter()
                    .any(|l| l.is_self_lock && l.zone == DuelZone::Hand),
                "Time-Tearing Morganite Effect 1 must preserve Bullet 1 Hand self-lock, got {:?}",
                eff1.locks
            );
            assert!(
                eff1.rule_modifiers
                    .contains(&AuraRuleModifierKind::ExtraNormalSummon),
                "Time-Tearing Morganite Effect 1 must preserve Bullet 3 ExtraNormalSummon, got {:?}",
                eff1.rule_modifiers
            );
        }
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Super Quantal Mech King Great Magnus",
                "3 Level 12 monsters\nIf this card is sent to the GY: You can Special Summon 3 \"Super Quantal Mech Beast\" Xyz Monsters with different names from your GY. This card gains these effects, based on the number of materials with different names attached to it.\n● 2+: Once per turn, during the Main Phase (Quick Effect): You can detach 1 material from this card; shuffle 1 card on the field into the Deck.\n● 4+: It is unaffected by card effects, except \"Super Quant\" cards.\n● 6+: Your opponent cannot add cards from the Deck to the hand by card effects.",
                ct,
            );
            let eff2 = &gist.recipes[1];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, 1),
                None,
                Some(eff2.block_span),
            );
            assert!(
                aura.shields
                    .iter()
                    .any(|s| (s.flags_mask & protection_bit(AuraProtectionKind::Unaffected)) != 0),
                "Great Magnus Tab 2 must preserve 4+ Unaffected shield, got {:?}",
                aura.shields
            );
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.side == BoardSide::Opponent && l.zone == DuelZone::Deck),
                "Great Magnus Tab 2 must preserve 6+ Opp Deck search lock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 86: Heroic Champion - Rhongomyniad",
                "2 or more (max. 5) Level 4 Warrior monsters\nOnce per turn, during your opponent's End Phase: Detach 1 material from this card. This card gains effects based on the number of materials attached to it.\n● 1+: Cannot be destroyed by battle.\n● 2+: Gains 1500 ATK/DEF.\n● 3+: Unaffected by other cards' effects.\n● 4+: Your opponent cannot Normal or Special Summon monsters.\n● 5+: Once per turn: You can destroy all cards your opponent controls.",
                ct,
            );
            if let Some(modal) = extract_modal_branch_group(Some(&doc), &steps) {
                assert_eq!(
                    modal.mode,
                    ModalBranchMode::SequentialBullets,
                    "Rhongomyniad must NOT be ExclusiveChoice"
                );
            }
            let eff2 = &gist.recipes[1];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, 1),
                None,
                Some(eff2.block_span),
            );
            let mask = protection_bit(AuraProtectionKind::BattleIndestructible)
                | protection_bit(AuraProtectionKind::Unaffected);
            assert!(
                aura.shields.iter().any(|s| (s.flags_mask & mask) == mask),
                "Rhongomyniad Tab 2 must preserve 1+ Battle + 3+ Unaffected shields, got {:?}",
                aura.shields
            );
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.side == BoardSide::Opponent
                        && l.kind == AuraFloodgateKind::SummonLock),
                "Rhongomyniad Tab 2 must preserve 4+ Opp SummonLock, got {:?}",
                aura.locks
            );
        }

        // 3B. Contract with Don Thousand: impersonal hand reveal -> BOTH Player & Opponent
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Contract with Don Thousand",
                "When this card is activated: Both players lose 1000 LP, and if they do, each draws 1 card. All cards that are drawn while this card's effect is applied must remain revealed. While a player's Spell Card in their hand is revealed by this effect, that player cannot Normal Summon/Set monsters. You can only activate 1 \"Contract with Don Thousand\" per turn.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers
                    .contains(&AuraRuleModifierKind::HandReveal(BoardSide::Player))
                    && eff2
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::HandReveal(BoardSide::Opponent)),
                "Contract with Don Thousand Effect 2 must reveal BOTH hands, got {:?}",
                eff2.rule_modifiers
            );
        }

        // 3C. Gravekeeper's Inscription: preamble EndOfNextTurn propagates to all child bullets
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Gravekeeper's Inscription",
                "At the start of your Main Phase 1: Apply 1 of the following effects until the end of your opponent's turn.\n● Neither player can activate card effects in the GY.\n● Neither player can banish cards from the GY.\n● Neither player can Special Summon monsters from the GYs.",
                ct,
            );
            for b_idx in 0..3 {
                let aura = extract_board_aura_state_for_effect_with_bullet(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (0, 0),
                    None,
                    Some(gist.recipes[0].block_span),
                    Some(b_idx),
                );
                assert!(
                    !aura.locks.is_empty()
                        && aura
                            .locks
                            .iter()
                            .all(|l| l.duration_expiry == Some(DurationExpirySpec::EndOfNextTurn)),
                    "Gravekeeper's Inscription bullet {b_idx} locks must inherit EndOfNextTurn, got {:?}",
                    aura.locks
                );
            }
        }

        // 3D. Branded Fusion RestrictionBlock: temporary EndOfCurrentTurn expiry
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Branded Fusion",
                "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material. You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters, the turn you activate this card. You can only activate 1 \"Branded Fusion\" per turn.",
                ct,
            );
            let restr = gist
                .recipes
                .iter()
                .find(|r| r.window == RecipeWindow::Restriction)
                .expect("Branded Fusion Restriction recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(restr.block_span),
            );
            assert!(
                aura.locks
                    .iter()
                    .any(|l| l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)),
                "Branded Fusion RestrictionBlock must carry EndOfCurrentTurn, got {:?}",
                aura.locks
            );
        }

        // 3E. Magical Musketeer Caspar: dual SpellFromHand + TrapFromHand
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Musketeer Caspar",
                "During either player's turn, you can activate \"Magical Musket\" Spell/Trap Cards from your hand. If a Spell/Trap Card is activated in this card's column (except during the Damage Step): You can add 1 \"Magical Musket\" card from your Deck to your hand, but not a card with the same name as that activated card.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.rule_modifiers
                    .contains(&AuraRuleModifierKind::SpellFromHand)
                    && eff1
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::TrapFromHand),
                "Magical Musketeer Caspar Effect 1 must emit BOTH SpellFromHand and TrapFromHand, got {:?}",
                eff1.rule_modifiers
            );
        }

        // 3F. Kozmourning: battle-partner GY redirect -> BOTH Player & Opponent Deck
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Kozmourning",
                "Monsters destroyed by battle with \"Kozmo\" monsters you control are shuffled into the Deck instead of going to the Graveyard.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.redirects
                    .iter()
                    .any(|r| r.side == BoardSide::Player && r.dest == AuraRedirectDest::Deck)
                    && aura
                        .redirects
                        .iter()
                        .any(|r| r.side == BoardSide::Opponent && r.dest == AuraRedirectDest::Deck),
                "Kozmourning must redirect BOTH Player and Opponent GY to Deck, got {:?}",
                aura.redirects
            );
        }

        // 4A. A.I. Shadow: positive 'must attack' must NOT emit NO ATTACK lock
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "A.I. Shadow",
                "Activate this card by targeting 1 \"@Ignister\" monster you control. That monster gains 800 ATK, also all monsters your opponent controls must attack that monster you control, if able.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                !aura
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::AttackLock),
                "A.I. Shadow positive 'must attack' must NOT emit AttackLock, got {:?}",
                aura.locks
            );
        }

        // 4B. Noble Knight Eachtar: split Effect ② material-granted rule cleanly across HOPT
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Noble Knight Eachtar",
                "You can banish 2 \"Noble Knight\" monsters from your GY; Special Summon this card from your hand or GY. You can only use this effect of \"Noble Knight Eachtar\" once per turn. A Synchro or Xyz Summon of a \"Noble Knight\" monster using this card as material cannot be negated, also your opponent cannot activate cards or effects when that monster is Special Summoned.",
                ct,
            );
            assert_eq!(
                gist.recipes.len(),
                2,
                "Noble Knight Eachtar must split into 2 distinct recipes, got {:?}",
                gist.recipes
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.rule_modifiers.is_empty(),
                "Noble Knight Eachtar Effect 1 must NOT leak Effect 2 medallions, got {:?}",
                eff1.rule_modifiers
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune)
                    && eff2
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::Unrespondable),
                "Noble Knight Eachtar Effect 2 must emit NegationImmune + Unrespondable, got {:?}",
                eff2.rule_modifiers
            );
        }

        // 4C. The Tyrant Neptune & Elemental HERO Divine Neos: genuine CopyEffect
        for (name, ct, desc) in [
            (
                "The Tyrant Neptune",
                CardType::MONSTER | CardType::EFFECT,
                "When this card is Tribute Summoned: Target 1 Effect Monster in the Graveyard that was Tributed for the Tribute Summon; this card's name becomes that target's name, and this card gains that target's effects.",
            ),
            (
                "Elemental HERO Divine Neos",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "Once per turn: You can banish 1 \"Neos\", \"Neo Space\", \"Neo-Spacian\", or \"HERO\" monster from your Graveyard; this card gains 500 ATK, and until the End Phase it also gains the banished monster's effects.",
            ),
        ] {
            let (_doc, _gist, steps) = compile_with_gist(name, desc, ct);
            assert!(
                steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::CopyEffect),
                "{name} must emit SubActionDetail::CopyEffect, got {:?}",
                steps
                    .iter()
                    .map(|s| (s.action, s.sub_detail))
                    .collect::<Vec<_>>()
            );
        }

        // 4D. Purrely Delicious Memory: Xyz-material passive effect -> RecipeWindow::Continuous
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (_doc, gist, _steps) = compile_with_gist(
                "Purrely Delicious Memory",
                "Choose 1 monster on the field, and until the end of the next turn, it cannot be destroyed by battle. After choosing a card, then you can apply the following effect.\n● Discard 1 card, and if you do, Special Summon 1 Level 1 \"Purrely\" monster from your Deck.\nA \"Purrely\" Xyz Monster that has this card as material gains the following effect.\n● Gains 300 ATK/DEF for each material attached to it.",
                ct,
            );
            assert_eq!(gist.recipes.len(), 3);
            assert_eq!(gist.recipes[0].window, RecipeWindow::QuickEffect);
            assert_eq!(gist.recipes[2].window, RecipeWindow::Continuous);
        }
    }

    #[test]
    fn epic_5ao_iter3_ticket12_invariants() {
        use crate::visualizer::DurationExpirySpec;

        // 12.1 Attack-target-only immunities must NOT set TargetImmune
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Sunavalon Melias",
                "2+ Plant monsters, including a Link Monster\nIf this card is Link Summoned: You can Special Summon 1 \"Sunseed Genius Loci\" from your GY. This card cannot be targeted for attacks, but does not prevent your opponent from attacking you directly. Once per turn: You can target 1 \"Sunvine\" Link Monster you control that this card points to; this turn, it can attack a number of times each Battle Phase, up to the number of \"Sunavalon\" Link Monsters you currently control.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune)) != 0
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) == 0
                }),
                "Sunavalon Melias must emit AttackTargetImmune WITHOUT TargetImmune, got {:?}",
                eff2.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Sunavalon Dryatrentiay",
                "2+ Link Monsters\nIf this card is Link Summoned: You can add 1 \"Sunavalon\" Spell/Trap from your Deck to your hand. This card cannot be destroyed by your opponent's card effects, and cannot be targeted for attacks, but does not prevent your opponent from attacking you directly. Once per turn: You can Tribute 1 Link Monster this card points to; destroy cards your opponent controls, up to that monster's Link Rating.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            let expected = protection_bit(AuraProtectionKind::DestructionImmune)
                | protection_bit(AuraProtectionKind::AttackTargetImmune);
            assert!(
                eff2.shields.iter().any(|s| {
                    (s.flags_mask & expected) == expected
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) == 0
                }),
                "Sunavalon Dryatrentiay must emit Destruction + AttackTargetImmune WITHOUT TargetImmune, got {:?}",
                eff2.shields
            );
        }
        {
            let ct = CardType::TRAP | CardType::COUNTER;
            let (doc, gist, steps) = compile_with_gist(
                "Dinomorphia Shell",
                "At the start of your opponent's Battle Phase: Pay half your LP; Special Summon 1 \"Dinomorphia Token\" (Dinosaur/DARK/Level 10/ATK 0/DEF 3000), and if you do, for the rest of this turn, while you control that Token in your Monster Zone, your opponent cannot target other monsters for attacks, except that Token.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[0].step_start, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune)) != 0
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TargetImmune)) == 0
                }),
                "Dinomorphia Shell must emit AttackTargetImmune WITHOUT TargetImmune, got {:?}",
                eff1.shields
            );
        }
        // Control: dual attack + effect targeting still emits BOTH
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dual Target Control",
                "This card cannot be targeted for attacks or by card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let both = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::AttackTargetImmune);
            assert!(
                aura.shields.iter().any(|s| (s.flags_mask & both) == both),
                "Dual attack+effect targeting clause must preserve BOTH flags, got {:?}",
                aura.shields
            );
        }

        // 12.2 Monster-granted Spell/Trap bullet protections anchor on MonsterZone (not S/T Zone),
        // while self-preamble Field Spells (`Ancient City - Rainbow Ruins`) stay on Field.
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Blaze Cannon",
                "(This card is also always treated as a \"Blaze Accelerator\" card.)\nOne \"The Winged Dragon of Ra\" you control gains the following effects until the end of this turn. This card's activation and effect cannot be negated.\n● This card is unaffected by your opponent's card effects.\n● When an attack is declared involving this card: You can send any number of other monsters you control to the GY; this card gains ATK equal to the combined original ATK of the sent monsters, until the end of this turn.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                !aura.shields.is_empty()
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::MonsterZone)),
                "Blaze Cannon must anchor monster-granted Unaffected shield on MonsterZone, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Forbidden Crown",
                "Apply these effects to 1 face-up monster on the field, until the end of this turn.\n● Negate its effects.\n● Cannot attack.\n● Cannot be destroyed by battle or card effects.\n● Unaffected by activated card effects, except its own.\n● Cannot be Tributed.\n● Cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let expected = protection_bit(AuraProtectionKind::Unaffected)
                | protection_bit(AuraProtectionKind::TributeImmune)
                | protection_bit(AuraProtectionKind::DestructionImmune)
                | protection_bit(AuraProtectionKind::BattleIndestructible);
            assert!(
                !aura.shields.is_empty()
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::MonsterZone))
                    && aura
                        .shields
                        .iter()
                        .any(|s| (s.flags_mask & expected) == expected),
                "Forbidden Crown must merge all monster protections onto MonsterZone, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Ancient City - Rainbow Ruins",
                "You must have this many \"Crystal Beast\" cards in your Spell & Trap Zone to activate and to resolve these effects.\n● 1+: This card cannot be destroyed by card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.zone() == Some(DuelZone::Field))
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::Field)),
                "Ancient City - Rainbow Ruins must keep its self-protection on Field, got {:?}",
                aura.shields
            );
        }

        // 12.3 Explicit S/T, Pendulum, and Field Zone protections and destruction replacements
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Traptrix Arachnocampa",
                "Unaffected by the effects of \"Hole\" Normal Traps. The first time each Set card in your Spell & Trap Zone would be destroyed by card effect each turn, it is not destroyed.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                !eff2.shields.is_empty()
                    && eff2
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::SpellTrapZone)),
                "Traptrix Arachnocampa Tab 2 must shield SpellTrapZone ONLY, got {:?}",
                eff2.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Necroworld Banshee",
                "\"Zombie World\" in the Field Zone cannot be destroyed by card effects, also neither player can target it with card effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.shields.is_empty()
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::Field)),
                "Necroworld Banshee must anchor Zombie World protections strictly in Field Zone, got {:?}",
                aura.shields
            );
        }
        for (name, ct, desc) in [
            (
                "Centur-Ion Auxila",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                "1 Tuner + 1+ non-Tuner monsters\nFace-up cards in your Spell & Trap Zone cannot be destroyed by card effects.",
            ),
            (
                "Dominusteer Rosepamela",
                CardType::MONSTER | CardType::EFFECT,
                "Face-down cards in your Spell & Trap Zone cannot be destroyed by card effects.",
            ),
            (
                "Magistus Vritra",
                CardType::SPELL,
                "Target 1 Level 4 or lower \"Magistus\" monster in your GY; Special Summon it. If a \"Magistus\" card(s) in your Spell & Trap Zone would be destroyed by your opponent's card effect, you can banish this card from your GY instead.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let target_recipe = gist.recipes.last().unwrap();
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(target_recipe.block_span),
            );
            assert!(
                !aura.shields.is_empty()
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::SpellTrapZone)),
                "{name} must shield SpellTrapZone ONLY without leaking to MonsterZone/Field, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::TRAP | CardType::COUNTER;
            let (doc, gist, steps) = compile_with_gist(
                "Solfachord Formal",
                "While you have a \"Solfachord\" card(s) in your Pendulum Zone, when your opponent activates a Spell/Trap Card, or monster effect: Shuffle 1 face-up Pendulum Monster from your Extra Deck into the Deck, then apply these effects.\n● Pendulum Monsters you control are unaffected by that effect.\n● Cards in your Pendulum Zones cannot be destroyed by your opponent's card effects.\n● Cards in your Pendulum Zones cannot be banished by your opponent's card effects.",
                ct,
            );
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let st_shields: Vec<_> = aura
                .shields
                .iter()
                .filter(|s| s.zone() == Some(DuelZone::SpellTrapZone))
                .collect();
            let field_shields: Vec<_> = aura
                .shields
                .iter()
                .filter(|s| s.zone() == Some(DuelZone::Field))
                .collect();
            assert!(
                !st_shields.is_empty() && field_shields.is_empty(),
                "Solfachord Formal Pendulum Zone shields must stay in SpellTrapZone and never leak to Field, got {:?}",
                aura.shields
            );
        }

        // 12.4 Active-voice & modified-noun summon/attack-declaration Unrespondable
        for (name, ct, desc, expect_temp) in [
            (
                "Tri-Brigade Arms Bucephalus II",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "3+ Beast, Beast-Warrior, and/or Winged Beast monsters\nYour opponent cannot activate cards or effects when you Special Summon a monster(s).",
                false,
            ),
            (
                "Flame Swordsrealm",
                CardType::SPELL | CardType::CONTINUOUS,
                "Your opponent cannot activate cards or effects when you Normal Summon a FIRE Warrior monster.",
                false,
            ),
            (
                "Arcana Force V - The Hierophant",
                CardType::MONSTER | CardType::EFFECT,
                "You can discard this card; this turn, your opponent cannot activate cards or effects when an \"Arcana Force\" monster(s) is Summoned to your field.",
                true,
            ),
            (
                "Dust Storm of Gusto",
                CardType::SPELL,
                "Your opponent cannot activate cards or effects when \"Gusto\" monsters you control declare their attacks this turn.",
                true,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "{name} must emit Unrespondable, got modifiers={:?}, locks={:?}",
                aura.rule_modifiers,
                aura.locks
            );
            assert!(
                aura.locks.is_empty(),
                "{name} must NOT emit NO ACTIVATE floodgate barriers, got locks={:?}",
                aura.locks
            );
            if expect_temp {
                assert!(
                    aura.rule_modifier_expiries.iter().any(|(k, e)| {
                        *k == AuraRuleModifierKind::Unrespondable && e.is_temporary()
                    }),
                    "{name} must carry temporary expiry on Unrespondable, got {:?}",
                    aura.rule_modifier_expiries
                );
            }
        }

        // 12.5 Salamangreat Wolvie: material-granted temporary protection + EMZ anchoring
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Salamangreat Wolvie",
                "A monster that was Link Summoned using this card as material cannot be destroyed by battle or card effect for the rest of that turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().any(|s| {
                    s.on_emz
                        && s.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                        && (s.flags_mask & protection_bit(AuraProtectionKind::DestructionImmune))
                            != 0
                }),
                "Salamangreat Wolvie must emit on_emz=true + EndOfCurrentTurn shield, got {:?}",
                aura.shields
            );
        }

        // 12.6 Cherubini: colon-less Link Monster self destruction-replacement -> on_emz=true
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Cherubini, Ebon Angel of the Burning Abyss",
                "2 Level 3 monsters\nMonsters this card points to cannot be destroyed by card effects. If this card would be destroyed by battle or an opponent's card effect, you can send 1 other card you control to the GY instead.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.iter().any(|s| {
                    s.on_emz
                        && (s.flags_mask
                            & protection_bit(AuraProtectionKind::DestructionReplacement))
                            != 0
                }),
                "Cherubini Tab 2 must anchor DestructionReplacement on EMZ (on_emz=true), got {:?}",
                eff2.shields
            );
        }

        // 12.7 Full-Force Strike: bare plural "players take no battle damage" -> BOTH Player & Opponent LP
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Full-Force Strike",
                "Target 1 face-up monster you control; this turn, it cannot be destroyed by battle, players take no battle damage from its attacks, and if it attacks an opponent's monster, destroy that opponent's monster at the end of the Battle Phase.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let has_player_lp = aura
                .shields
                .iter()
                .any(|s| s.side == BoardSide::Player && s.target == AuraShieldTarget::PlayerLp);
            let has_opp_lp = aura
                .shields
                .iter()
                .any(|s| s.side == BoardSide::Opponent && s.target == AuraShieldTarget::PlayerLp);
            assert!(
                has_player_lp && has_opp_lp,
                "Full-Force Strike must emit LP shields on BOTH Player and Opponent, got {:?}",
                aura.shields
            );
        }

        // 12.8 Parenthesized Modern PSCT negation immunity: Couplet + Maliss <Q> Hearts Crypter
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Couplet the Melodious Songstress",
                "[ Pendulum Effect ]\nYou cannot Pendulum Summon, except LIGHT monsters (this effect cannot be negated).",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune),
                "Couplet the Melodious Songstress must emit NegationImmune for parenthesized clause, got {:?}",
                aura.rule_modifiers
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Maliss <Q> Hearts Crypter",
                "3 monsters, including a \"Maliss\" monster\n(Quick Effect): You can target 1 of your banished \"Maliss\" cards; shuffle it into the Deck, and if you do, banish 1 card on the field (while this card points to a monster, this effect and its activation cannot be negated).",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::NegationImmune),
                "Maliss <Q> Hearts Crypter must emit NegationImmune for parenthesized clause, got {:?}",
                aura.rule_modifiers
            );
        }
    }

    #[test]
    fn epic_5ao_iter3_ticket11_invariants() {
        use crate::gist::RecipeWindow;
        use crate::visualizer::DurationExpirySpec;

        // 11.1 Per-effect OPT repetition clauses must NOT fabricate Self-Locks or Restriction tabs
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Pendulum Dimension",
                "If you Special Summon any of these monsters using a Pendulum Monster(s) as material, while this card is already face-up in your Spell & Trap Zone: You can activate the appropriate effect. You cannot apply that same effect of \"Pendulum Dimension\" for the rest of this turn (even if this card leaves the field).\n● Fusion: Special Summon 1 monster from your Deck with the same original Level as that Fusion Monster, in Defense Position, but negate its effects.\n● Synchro: Add 1 \"Polymerization\" from your Deck to your hand.\n● Xyz: Take 1 Tuner from your Deck with an equal or lower Level than that Xyz Monster's Rank, and either add it to your hand or Special Summon it.",
                ct,
            );
            assert!(
                !gist
                    .recipes
                    .iter()
                    .any(|r| r.window == RecipeWindow::Restriction),
                "Pendulum Dimension must NOT create a junk Restriction tab, got {:?}",
                gist.recipes
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.locks.iter().any(|l| l.is_self_lock),
                "Pendulum Dimension must NOT emit bogus Self-Lock barriers, got {:?}",
                aura.locks
            );
        }
        for (name, ct, desc) in [
            (
                "Mayakashi Mayhem",
                CardType::TRAP | CardType::CONTINUOUS,
                "If a Zombie Synchro Monster(s) is Special Summoned, except from the Extra Deck, even during the Damage Step: You can apply 1 of the following effects. You cannot apply that same effect of \"Mayakashi Mayhem\" for the rest of this turn.\n● Draw 1 card.\n● Set 1 \"Mayakashi\" Spell/Trap directly from your Deck.\n● Send the monster with the lowest ATK your opponent controls to the GY (your choice, if tied).\n● Inflict 800 damage to your opponent.",
            ),
            (
                "Majestic Mirage",
                CardType::TRAP | CardType::CONTINUOUS,
                "If a face-up card you control leaves the field by your card effect, or to activate the effect of your card, and the card that left the field was \"Stardust Dragon\" or a Synchro Monster that mentioned it: You can apply 1 of the following effects, but you cannot apply that same effect of \"Majestic Mirage\" for the rest of this turn.\n● Special Summon 1 of those monsters.\n● Banish 1 monster from your opponent's field or GY.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.locks.iter().any(|l| l.is_self_lock),
                "{name} must NOT inject bogus Self-Lock onto modal bullets, got {:?}",
                aura.locks
            );
        }

        // 11.2 Physical Zone Locks across Modern PSCT patterns
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Ninjitsu Art of Shadow Sealing",
                "Tribute 1 \"Ninja\" monster to target 1 monster your opponent controls; banish that target. While that card is banished, its Monster Card Zone cannot be used. When this face-up card leaves the field: Return the card banished by this effect to the same Monster Card Zone, in the same battle position.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.zone == DuelZone::MonsterZone
                        && l.side == BoardSide::Opponent
                }),
                "Ninjitsu Art of Shadow Sealing Effect 2 must emit Opponent MonsterZone ZoneLock, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Vorticular Drumgon",
                "3 DARK Dragon monsters\nIf this card is Special Summoned: You can draw 1 card. You can only use this effect of \"Vorticular Drumgon\" once per turn. If this effect resolves, the unused Monster Zones this card points to cannot be used for the rest of this turn.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                Some(LinkMarkers::from_bits_truncate(42)),
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.zone == DuelZone::MonsterZone
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Vorticular Drumgon Effect 2 must emit temporary EndOfCurrentTurn MonsterZone ZoneLock, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 57: Tri-Head Dust Dragon",
                "3 Level 4 monsters\nWhen this card is Special Summoned: You can target 1 monster your opponent controls; this card gains ATK equal to that monster's current ATK. If your opponent controls more cards than you do: You can detach 1 material from this card, then choose 1 unused Main Monster Zone or Spell & Trap Zone; this card gains this effect.\n● That unused zone cannot be used.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock),
                "Number 57: Tri-Head Dust Dragon Effect 2 must emit ZoneLock, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Ghostrick Socuteboss",
                "2 Level 2 monsters\nWhile you control another \"Ghostrick\" monster, your opponent's monsters cannot target this card for attacks. Once per turn: You can detach 1 material from this card, then target 1 monster on the field, with ATK less than or equal to the combined ATK of all \"Ghostrick\" monsters on the field; destroy it, and if you do, that Monster Card Zone cannot be used as long as you control a \"Ghostrick\" monster.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock && l.zone == DuelZone::MonsterZone
                }),
                "Ghostrick Socuteboss Effect 2 must emit MonsterZone ZoneLock, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Spring",
                "Once per turn: You can choose any number of your unused Main Monster Zones, and if you do, place that number of Season Counters on this card, also those zones cannot be used while this card is on the field.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                }),
                "Spring must emit Player MonsterZone ZoneLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Seismic Shockwave",
                "Destroy this card during your 3rd Standby Phase after activation. Activate this card when a face-up Dinosaur-Type monster you control is destroyed and sent to the Graveyard (except during the Damage Step): Choose 3 of your opponent's unused Spell & Trap Zones. Those Zones cannot be used. If this card destroys itself: You can target 1 Dinosaur-Type monster in your Graveyard; add that target to your hand.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::SpellTrapZone
                        && l.locked_slot_count == 3
                }),
                "Seismic Shockwave Effect 2 must emit Opponent SpellTrapZone ZoneLock (3 slots), got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Magical Musket - Crooked Crown",
                "You can only control 1 \"Magical Musket - Crooked Crown\". During the Main Phase: You can Special Summon 1 \"Magical Musket\" monster from your hand, and if you do, if your opponent's Main Monster Zone in that monster's current column is unused, that zone cannot be used until the end of this turn (even if this card leaves the field).",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Magical Musket - Crooked Crown must emit temporary Opponent MonsterZone ZoneLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Phantom Dragon",
                "When your opponent Special Summons a monster (except during the Damage Step): You can Special Summon this card from your hand. 2 of your Monster Card Zones cannot be used.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ZoneLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.locked_slot_count == 2
                }),
                "Phantom Dragon Effect 2 must emit Player MonsterZone ZoneLock (2 slots), got {:?}",
                eff2.locks
            );
        }

        // 11.3 extract_modal_branch_group step_cursor advances cleanly across preceding 1-bullet blocks
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, _gist, steps) = compile_with_gist(
                "One-Bullet Preceding Modal Test",
                "If this card is Summoned: Apply this effect.\n● Draw 1 card.\nOnce per turn: You can activate 1 of these effects.\n● Destroy 1 monster your opponent controls.\n● Gain 1000 LP.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Modal group after 1-bullet block must be found");
            assert_eq!(modal.branches.len(), 2);
            // Step 0 is "Draw 1 card" from the preceding 1-bullet block; modal branch 0 MUST NOT point to step 0!
            assert!(
                !modal.branches[0].step_indices.contains(&0),
                "Modal branch 0 step_indices must skip preceding 1-bullet block step 0, got {:?}",
                modal.branches
            );
        }

        // 11.4 Floodgate zone & kind inference: True King of All Calamities, Go! D/D/D Rage, Arrive in Light
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "True King of All Calamities",
                "2+ Level 9 monsters\nOnce per turn (Quick Effect): You can detach 1 material from this card and declare 1 Attribute; this turn, all face-up monsters on the field become that Attribute, also all monsters in your opponent's possession with that Attribute cannot activate their effects or attack.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "True King of All Calamities must lock Opp MonsterZone, got {:?}",
                aura.locks
            );
            assert!(
                !aura.locks.iter().any(|l| l.zone == DuelZone::SpellTrapZone),
                "True King of All Calamities must NOT leak NO ACTIVATE onto SpellTrapZone, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Go! - D/D/D Divine Zero King Rage",
                "You can Tribute 1 other monster; apply 1 of these effects until the end of this turn.\n● This card can attack directly.\n● Your opponent cannot activate the effects of cards that are in a Spell & Trap Zone.\n● Your opponent cannot activate card effects in their hand or GY.",
                ct,
            );
            let b1 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
                Some(1),
            );
            assert!(
                b1.locks
                    .iter()
                    .all(|l| l.zone == DuelZone::SpellTrapZone && l.side == BoardSide::Opponent)
                    && !b1.locks.is_empty(),
                "Go! D/D/D Rage Option 2 must lock Opp SpellTrapZone ONLY, got {:?}",
                b1.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Arrive in Light",
                "When this card is activated: Place 1 Level 1 Dragon monster from your hand or Deck on top of the Deck. Neither player can return \"Stardust Dragon\", or a Synchro Monster that lists \"Stardust Dragon\" in its text, from the field to the Extra Deck.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks
                    .iter()
                    .all(|l| l.kind != AuraFloodgateKind::SummonLock)
                    && !eff2.locks.is_empty(),
                "Arrive in Light return-to-ED lock must NOT classify as SummonLock, got {:?}",
                eff2.locks
            );
        }

        // 11.5 Continuous floodgates: Cosmic Slicer Zer'oll + Mimighoul Dungeon
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Cosmic Slicer Zer'oll",
                "2+ Reptile monsters\nMonsters your opponent controls with A-Counters are changed to Defense Position, also neither player can activate their effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Cosmic Slicer Zer'oll must emit Opponent MonsterZone ActivationLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mimighoul Dungeon",
                "\"Mimighoul\" monsters you control that were not Normal or Special Summoned this turn gain ATK equal to their original DEF. Any player who controls a face-down monster cannot Normal Summon monsters, nor declare an attack with monsters that were Special Summoned this turn.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::SummonLock)
                    && eff2
                        .locks
                        .iter()
                        .any(|l| l.kind == AuraFloodgateKind::AttackLock),
                "Mimighoul Dungeon Effect 2 must emit BOTH SummonLock and AttackLock, got {:?}",
                eff2.locks
            );
        }

        // 11.6 Temporary 1-turn self-locks: Appliancer Dryer Drake, Gravity Controller, BLS Envoy
        for (name, ct, desc) in [
            (
                "Appliancer Dryer Drake",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "1 \"Appliancer\" monster\nCannot be used as Link Material the turn it is Link Summoned.",
            ),
            (
                "Gravity Controller",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "1 non-Link Monster in an Extra Monster Zone\nCannot be used as Link Material the turn it is Link Summoned.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "{name} 1-turn Link Material lock must carry EndOfCurrentTurn, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Black Luster Soldier - Envoy of the Beginning",
                "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by banishing 1 LIGHT and 1 DARK monster from your GY. Once per turn, you can activate 1 of these effects.\n● Target 1 monster on the field; banish it. This card cannot attack the turn this effect is activated.\n● If this attacking card destroys an opponent's monster by battle: It can make a second attack in a row.",
                ct,
            );
            let eff_modal = gist.recipes.last().expect("BLS modal recipe");
            let b0 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(eff_modal.block_span),
                Some(0),
            );
            assert!(
                b0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "BLS Envoy Option 1 attack lock must carry EndOfCurrentTurn, got {:?}",
                b0.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter3_ticket10_invariants() {
        use crate::visualizer::DurationExpirySpec;

        // 10.1 Contract with Don Thousand Effect 3: symmetric Normal Summon/Set floodgate
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Contract with Don Thousand",
                "When this card is activated: Both players lose 1000 LP, and if they do, each draws 1 card. All cards that are drawn while this card's effect is applied must remain revealed. While a player's Spell Card in their hand is revealed by this effect, that player cannot Normal Summon/Set monsters. You can only activate 1 \"Contract with Don Thousand\" per turn.",
                ct,
            );
            assert_eq!(gist.recipes.len(), 3);
            let eff3 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[2].block_span),
            );
            assert!(
                eff3.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                }) && eff3.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Contract with Don Thousand Effect 3 must emit symmetric SummonLock on both MonsterZones, got {:?}",
                eff3.locks
            );
        }

        // 10.2 Respect Play: symmetric HandReveal on BOTH Player and Opponent
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Respect Play",
                "During their respective turns, each player must show their opponent their hand.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::HandReveal(BoardSide::Player))
                    && aura
                        .rule_modifiers
                        .contains(&AuraRuleModifierKind::HandReveal(BoardSide::Opponent)),
                "Respect Play must emit symmetric HandReveal(Player + Opponent), got {:?}",
                aura.rule_modifiers
            );
        }

        // 10.3 Summon-window Unrespondable across active-voice & filtered-noun Modern PSCT cards
        for (name, ct, desc, expect_temp) in [
            (
                "Time-Tearing Morganite Eff 2",
                CardType::SPELL,
                "You can banish this card from your GY, then discard 1 \"Time-Tearing Morganite\"; your opponent cannot activate monster effects when you Normal Summon this turn.",
                true,
            ),
            (
                "Yosenju Izna",
                CardType::MONSTER | CardType::EFFECT,
                "You can discard this card; this turn, your opponent cannot activate cards or effects when a \"Yosenju\" monster(s) is Normal or Special Summoned.",
                true,
            ),
            (
                "Fabled Realm's Revival",
                CardType::SPELL | CardType::CONTINUOUS,
                "Your opponent cannot activate cards or effects when you Synchro Summon a \"Fabled\" Synchro Monster.",
                false,
            ),
            (
                "Echelon of the Fire Kings",
                CardType::TRAP,
                "You can banish this card from your GY; this turn, your opponent cannot activate cards or effects when you Normal or Special Summon a FIRE monster(s).",
                true,
            ),
            (
                "GMX Lab #5",
                CardType::SPELL | CardType::FIELD,
                "Your opponent cannot activate cards or effects when you Normal or Special Summon a \"GMX\" monster(s).",
                false,
            ),
            (
                "Clown Crew Meteor",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                "1 Tuner + 1+ non-Tuners\nYour opponent cannot activate cards or effects when you Tribute Summon a monster.",
                false,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "{name} must emit Unrespondable, got modifiers={:?}, locks={:?}",
                aura.rule_modifiers,
                aura.locks
            );
            assert!(
                aura.locks.is_empty(),
                "{name} must NOT emit NO ACTIVATE floodgate barriers, got {:?}",
                aura.locks
            );
            if expect_temp {
                assert!(
                    aura.rule_modifier_expiries.iter().any(|(k, e)| {
                        *k == AuraRuleModifierKind::Unrespondable && e.is_temporary()
                    }),
                    "{name} must carry temporary expiry on Unrespondable, got {:?}",
                    aura.rule_modifier_expiries
                );
            }
        }

        // 10.4 Fronted 'During the turn you activate...' / 'During the turn this card was...' temporary expiry
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "The Monarchs Stormforth",
                "Once during this turn, if you would Tribute a monster for a Tribute Summon, you can Tribute 1 monster your opponent controls even though you do not control it. You can only activate 1 \"The Monarchs Stormforth\" per turn. During the turn you activate this card, you cannot Special Summon monsters from the Extra Deck.",
                ct,
            );
            let eff_restr = gist.recipes.last().expect("Stormforth restriction recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(eff_restr.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.zone == DuelZone::ExtraDeck
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "The Monarchs Stormforth Extra Deck self-lock must carry EndOfCurrentTurn, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Photon Cerberus",
                "During the turn this card was Normal Summoned, neither player can activate Trap Cards while this card is face-up on the field.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                !aura.locks.is_empty()
                    && aura
                        .locks
                        .iter()
                        .all(|l| l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)),
                "Photon Cerberus Normal-Summoned-turn Trap lock must carry EndOfCurrentTurn, got {:?}",
                aura.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter3_ticket9_invariants() {
        // 9.1 Equip-target continuous attack restrictions -> AuraScope::SingleCard (NOT EntireZone)
        for (name, desc) in [
            (
                "Sky Striker Mecharmory - Hercules Base",
                "Activate this card only if you control no monsters in your Main Monster Zone. The equipped monster cannot attack directly. It can make a second attack on monsters during each Battle Phase.",
            ),
            (
                "Darkworld Shackles",
                "The equipped monster cannot attack, also its ATK and DEF become 100. During each of your Standby Phases: Inflict 500 damage to the controller of the equipped monster.",
            ),
            (
                "Mask of the Accursed",
                "The equipped monster cannot attack. Once per turn, during your Standby Phase: Inflict 500 damage to the controller of the equipped monster.",
            ),
            (
                "Grief Tablet",
                "(This card is always treated as a \"Wedju\" card.)\nThe equipped monster cannot attack or be Tributed, also its effects are negated.",
            ),
        ] {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let atk_locks: Vec<_> = aura
                .locks
                .iter()
                .filter(|l| l.kind == AuraFloodgateKind::AttackLock)
                .collect();
            assert!(
                !atk_locks.is_empty()
                    && atk_locks.iter().all(|l| l.scope == AuraScope::SingleCard),
                "{name} equipped monster attack restriction must be SingleCard (not EntireZone), got {:?}",
                aura.locks
            );
        }
        // Two Toads with One Sting: equips to opponent's monster -> BOTH SingleCard AttackLock & SingleCard AttackTargetImmune on Opponent
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Two Toads with One Sting",
                "Activate this card by targeting 1 monster in your opponent's GY; Special Summon it to your opponent's field, but negate its effects, also equip it with this card. When this card leaves the field, destroy that monster. The equipped monster cannot attack or be targeted for an attack.",
                ct,
            );
            let eff_equip_rule = gist.recipes.last().expect("Two Toads equip rule recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(eff_equip_rule.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Opponent
                        && l.scope == AuraScope::SingleCard
                }),
                "Two Toads with One Sting must emit Opponent SingleCard AttackLock, got {:?}",
                aura.locks
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::AttackTargetImmune))
                            != 0
                }),
                "Two Toads with One Sting must emit Opponent SingleCard AttackTargetImmune, got {:?}",
                aura.shields
            );
        }

        // 9.2 Max Metalmorph: equip bullet protections stay SingleCard on MonsterZone ONLY (no S/T leak, no EntireZone)
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Max Metalmorph",
                "Tribute 1 face-up monster; Special Summon 1 monster that cannot be Normal Summoned/Set and mentions \"Max Metalmorph\" from your hand, Deck, or GY, then you can equip this card to it with the following effect.\n● The equipped monster gains 400 ATK/DEF, it cannot be destroyed by Spell or monster effects, also your opponent cannot target it with monster effects or Spell Cards or effects.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            let expected = protection_bit(AuraProtectionKind::DestructionImmune)
                | protection_bit(AuraProtectionKind::TargetImmune);
            assert!(
                !aura.shields.is_empty()
                    && aura.shields.iter().all(|s| {
                        s.zone() == Some(DuelZone::MonsterZone) && s.scope == AuraScope::SingleCard
                    })
                    && aura
                        .shields
                        .iter()
                        .any(|s| (s.flags_mask & expected) == expected),
                "Max Metalmorph must merge SingleCard Destruction + TargetImmune on MonsterZone ONLY, got {:?}",
                aura.shields
            );
        }

        // 9.3 Time Thief Redoer: parenthesized plural "effect(s)" -> ModalBranchMode::SequentialBullets
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, _gist, steps) = compile_with_gist(
                "Time Thief Redoer",
                "2 Level 4 monsters\nOnce per turn, during the Standby Phase: You can attach the top card of your opponent's Deck to this card as material. (Quick Effect): You can detach up to 3 different types of materials from this card, then apply the following effect(s) depending on what was detached.\n● Monster: Banish this card until the End Phase.\n● Spell: Draw 1 card.\n● Trap: Place 1 face-up card your opponent controls on the top of the Deck.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Time Thief Redoer modal group");
            assert_eq!(
                modal.mode,
                ModalBranchMode::SequentialBullets,
                "Time Thief Redoer 'effect(s)' preamble must classify as SequentialBullets, got {:?}",
                modal
            );
        }

        // 9.4 Armed Dragon Thunder LV10: no bogus preamble Gain ATK step + All (In Sequence) renders Bullet 2 & 3 auras
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Armed Dragon Thunder LV10",
                "If this card was Special Summoned by the effect of an \"Armed Dragon\" monster, it gains the following effects based on its ATK.\n● 1+: Its name becomes \"Armed Dragon LV10\".\n● 10+: Control of it cannot switch.\n● 100+: Cannot be destroyed by battle.\n● 1000+: Once per opponent's turn (Quick Effect): You can send 1 card from your hand to the GY, then target 1 other card on the field; destroy it, and if you do, this card gains 1000 ATK.",
                ct,
            );
            assert!(
                !steps
                    .first()
                    .is_some_and(|s| s.action == ActionKind::ChangeStat),
                "Armed Dragon Thunder LV10 preamble must NOT emit a bogus Gain ATK/DEF step, got {:?}",
                steps.first()
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Armed Dragon Thunder LV10 modal group");
            assert_eq!(
                modal.branches.len(),
                4,
                "Armed Dragon Thunder LV10 must keep all 4 bullets including 10+ ControlSwitchImmune, got {:?}",
                modal.branches
            );
            let eff_all = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
                None,
            );
            let expected = protection_bit(AuraProtectionKind::ControlSwitchImmune)
                | protection_bit(AuraProtectionKind::BattleIndestructible);
            assert!(
                eff_all
                    .shields
                    .iter()
                    .any(|s| (s.flags_mask & expected) == expected),
                "Armed Dragon Thunder LV10 All (In Sequence) must preserve ControlSwitchImmune + BattleIndestructible, got {:?}",
                eff_all.shields
            );
        }

        // 9.5 Control-switch immunity & Cost exemption rules: Heart of the Blue-Eyes, Element Valkyrie, Guiding Ariadne
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Heart of the Blue-Eyes",
                "(This card is always treated as a \"Millennium\" card.)\nControl of this card cannot switch. You can discard this card; add 1 \"Millennium Ankh\" from your Deck to your hand.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::ControlSwitchImmune))
                            != 0
                }),
                "Heart of the Blue-Eyes Effect 1 must emit SingleCard ControlSwitchImmune, got {:?}",
                eff1.shields
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.is_empty(),
                "Heart of the Blue-Eyes Effect 2 must NOT leak ControlSwitchImmune, got {:?}",
                eff2.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, _gist, steps) = compile_with_gist(
                "Element Valkyrie",
                "(This card is not treated as a \"Valkyrie\" card.)\nThis monster gets the following effect(s) while there is a monster(s) with the following Attribute(s) on the field:\n● FIRE: This card gains 500 ATK.\n● WATER: Control of this card cannot switch.",
                ct,
            );
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Element Valkyrie must retain 2-branch modal group including WATER bullet");
            assert_eq!(modal.branches.len(), 2);
            assert_eq!(modal.mode, ModalBranchMode::SequentialBullets);
        }
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Guiding Ariadne",
                "[ Pendulum Effect ]\nApply these effects.\n● You do not pay LP to activate Counter Trap Cards.\n● You do not discard to activate Counter Trap Cards.\n----------------------------------------\n[ Monster Effect ]\nIf this card is destroyed by battle or card effect: You can reveal 3 Counter Traps from your Deck, your opponent chooses 1 for you to add to your hand, and you shuffle the rest back into your Deck.",
                ct,
            );
            let p1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                p1.rule_modifiers
                    .contains(&AuraRuleModifierKind::CostExemption),
                "Guiding Ariadne Pendulum Effect must emit AuraRuleModifierKind::CostExemption, got {:?}",
                p1.rule_modifiers
            );
            let m1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                m1.rule_modifiers.is_empty(),
                "Guiding Ariadne Monster Effect must NOT leak CostExemption, got {:?}",
                m1.rule_modifiers
            );
        }
    }

    #[test]
    fn epic_5ao_iter4_all_four_tickets_compiler_invariants() {
        // === Ticket 5ao.16 (Critic A) ===
        // 16.1 Monster self-card protection stays strictly on Player MonsterZone (Traptrix & Meowseclick)
        for (name, desc) in [
            (
                "Traptrix Arachnocampa",
                "Unaffected by the effects of \"Hole\" Normal Traps. The first time each Set card in your Spell & Trap Zone would be destroyed by card effect each turn, it is not destroyed. During the Main Phase, if you control a \"Traptrix\" monster (Quick Effect): You can Special Summon this card from your hand, also you cannot Special Summon monsters from the Extra Deck for the rest of this turn, except Insect or Plant monsters. You can only use this effect of \"Traptrix Arachnocampa\" once per turn.",
            ),
            (
                "Traptrix Nepenthes",
                "Unaffected by the effects of \"Hole\" Normal Traps. If you activate a \"Hole\" Normal Trap Card (except during the Damage Step): You can add to your hand, or Special Summon, 1 \"Traptrix\" monster from your Deck, except \"Traptrix Nepenthes\". You can only use this effect of \"Traptrix Nepenthes\" once per turn.",
            ),
            (
                "Traptrix Vesiculo",
                "Unaffected by the effects of \"Hole\" Normal Traps. You can only use 1 of the following effects of \"Traptrix Vesiculo\" once per turn, and only once that turn. You can send 1 Set Trap you control to the GY; Special Summon this card from your hand. If you control no cards in your Spell & Trap Zone: You can banish this card from your GY, then target 1 \"Hole\" Normal Trap in your GY; Set it to your field.",
            ),
        ] {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.len() == 1
                    && eff1.shields[0].side == BoardSide::Player
                    && eff1.shields[0].zone() == Some(DuelZone::MonsterZone)
                    && eff1.shields[0].scope == AuraScope::SingleCard
                    && (eff1.shields[0].flags_mask
                        & protection_bit(AuraProtectionKind::Unaffected))
                        != 0,
                "{name} Effect 1 must emit SingleCard Unaffected on Player MonsterZone ONLY, got {:?}",
                eff1.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Meowseclick",
                "If a Field Spell Card is activated: You can Special Summon this card from your hand, then, if face-up cards are in both Field Zones, this card cannot be destroyed by battle or card effects this turn. You can only use this effect of \"Meowseclick\" once per turn. During your turn, the effects of the face-up card in your opponent's Field Zone are negated. During your opponent's turn, the effects of the face-up card in your Field Zone are negated.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.len() == 1
                    && eff1.shields[0].side == BoardSide::Player
                    && eff1.shields[0].zone() == Some(DuelZone::MonsterZone)
                    && eff1.shields[0].scope == AuraScope::SingleCard,
                "Meowseclick Effect 1 must shield Player MonsterZone ONLY (no Field/S&T leak), got {:?}",
                eff1.shields
            );
        }

        // 16.2 Explicit on-field target zones: Pendulum Call, Dinoster Power, Gravekeeper's Supernaturalist
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Pendulum Call",
                "Discard 1 card; add 2 \"Magician\" Pendulum Monsters with different names from your Deck to your hand, also, until the end of your opponent's next turn after this card resolves, \"Magician\" cards in your Pendulum Zones cannot be destroyed by card effects. You can only activate 1 \"Pendulum Call\" per turn. You cannot activate this card if you activated a \"Magician\" monster's Pendulum Effect this turn.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.shields.len() == 1
                    && eff1.shields[0].side == BoardSide::Player
                    && eff1.shields[0].zone() == Some(DuelZone::SpellTrapZone),
                "Pendulum Call must shield Player SpellTrapZone ONLY, got {:?}",
                eff1.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dinoster Power, the Mighty Dracoslayer",
                "1 \"Dracoslayer\" Pendulum Monster + 1 Pendulum Monster\nMust first be Special Summoned (from your Extra Deck) by Tributing the above cards you control. Pendulum Monster Cards in your Monster Zones and Pendulum Zones cannot be destroyed by battle or your opponent's card effects. Once per turn: You can Special Summon 1 \"Dracoslayer\" Pendulum Monster from your hand or GY, but it cannot be used as a Fusion Material.",
                ct,
            );
            let prot_recipe = gist
                .recipes
                .iter()
                .find(|r| r.summary.contains("Can't be destroyed"))
                .expect("Dinoster Power protection recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(prot_recipe.block_span),
            );
            assert!(
                aura.shields
                    .iter()
                    .any(|s| s.side == BoardSide::Player && s.zone() == Some(DuelZone::MonsterZone))
                    && aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player && s.zone() == Some(DuelZone::SpellTrapZone)
                    }),
                "Dinoster Power must shield BOTH Player MonsterZone and SpellTrapZone, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Gravekeeper's Supernaturalist",
                "2 \"Gravekeeper's\" monsters\nGains ATK/DEF equal to the combined original Levels of the materials used for its Fusion Summon x 100. While \"Necrovalley\" is on the field, this card, and any card in your Field Zone, cannot be destroyed by card effects. During your Main Phase: You can activate this effect; during the End Phase of this turn, add 1 \"Gravekeeper's\" monster or 1 \"Necrovalley\" card from your Deck to your hand. You can only use this effect of \"Gravekeeper's Supernaturalist\" once per turn.",
                ct,
            );
            let prot_recipe = gist
                .recipes
                .iter()
                .find(|r| r.summary.contains("Can't be destroyed"))
                .expect("Gravekeeper's Supernaturalist protection recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(prot_recipe.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                }) && aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::Field)
                        && s.scope == AuraScope::EntireZone
                }),
                "Gravekeeper's Supernaturalist must shield BOTH Player MonsterZone (SingleCard) and Field (EntireZone), got {:?}",
                aura.shields
            );
        }

        // 16.3 Symmetric Field Zone / Field Spell protections: Necroworld Banshee & Malefic Stardust Dragon
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Necroworld Banshee",
                "\"Zombie World\" in the Field Zone cannot be destroyed by card effects, also neither player can target it with card effects. (Quick Effect): You can banish this card from your field or GY; activate 1 \"Zombie World\" directly from your hand or Deck. You can only use this effect of \"Necroworld Banshee\" once per turn.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let expected = protection_bit(AuraProtectionKind::DestructionImmune)
                | protection_bit(AuraProtectionKind::TargetImmune);
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    eff1.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::Field)
                            && (s.flags_mask & expected) == expected
                    }),
                    "Necroworld Banshee must emit DestructionImmune | TargetImmune on {side:?} Field, got {:?}",
                    eff1.shields
                );
            }
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Malefic Stardust Dragon",
                "Cannot be Normal Summoned or Set. Must be Special Summoned (from your hand) by banishing 1 \"Stardust Dragon\" from your Extra Deck. There can only be 1 \"Malefic\" monster on the field. Face-up Field Spells cannot be destroyed by card effects. Other monsters you control cannot declare an attack. If there is no face-up Field Spell on the field, destroy this card.",
                ct,
            );
            let prot_recipe = gist
                .recipes
                .iter()
                .find(|r| r.summary.contains("Can't be destroyed"))
                .expect("Malefic Stardust Dragon protection recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(prot_recipe.block_span),
            );
            assert!(
                aura.shields.len() == 2
                    && aura
                        .shields
                        .iter()
                        .all(|s| s.zone() == Some(DuelZone::Field))
                    && aura.shields.iter().any(|s| s.side == BoardSide::Player)
                    && aura.shields.iter().any(|s| s.side == BoardSide::Opponent),
                "Malefic Stardust Dragon must shield BOTH Field Zones ONLY (no S/T leak), got {:?}",
                aura.shields
            );
        }

        // 16.4 Zebufera protasis-only destruction replacement expands to 3 on-field zones
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Zebufera, Vaalmonican Hallow Heathen",
                "1 Effect Monster\nCannot be Link Summoned unless you have 3 or more Resonance Counters on Fiend Monster Card(s) in your Pendulum Zone. You can only Special Summon \"Zebufera, Vaalmonican Hallow Heathen\" once per turn. If a card(s) you control would be destroyed by battle or card effect, you can remove 3 Resonance Counters from your Pendulum Zone instead. Once per opponent's turn (Quick Effect): You can target 1 of your \"Vaalmonica\" Normal Spells/Traps that is banished or in your GY; apply that card's activation effect.",
                ct,
            );
            let rep_recipe = gist
                .recipes
                .iter()
                .find(|r| {
                    r.summary.contains("Instead of destruction") || r.summary.contains("Remove")
                })
                .expect("Zebufera replacement recipe");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(rep_recipe.block_span),
            );
            for expected_zone in [
                DuelZone::MonsterZone,
                DuelZone::SpellTrapZone,
                DuelZone::Field,
            ] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone() == Some(expected_zone)
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionReplacement))
                                != 0
                    }),
                    "Zebufera must emit DestructionReplacement on Player {expected_zone:?}, got {:?}",
                    aura.shields
                );
            }
        }

        // 16.5 Tenyi Spirit - Sahasrara merges EntireZone + MultiCardGroup into ONE shield
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Tenyi Spirit - Sahasrara",
                "2+ Wyrm monsters\nWhile you control a face-up non-Effect Monster, monsters your opponent controls cannot target Effect Monsters for attacks, also your opponent cannot target Effect Monsters on the field with card effects. (Quick Effect): You can target 1 Effect Monster your opponent controls; Special Summon 1 \"Tenyi Spirit Token\" (Wyrm/LIGHT/Level 4/ATK ?/DEF 0). This Token's ATK becomes that targeted monster's original ATK. You can only use this effect of \"Tenyi Spirit - Sahasrara\" once per turn.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            let expected = protection_bit(AuraProtectionKind::AttackTargetImmune)
                | protection_bit(AuraProtectionKind::TargetImmune);
            let player_shields: Vec<_> = eff1
                .shields
                .iter()
                .filter(|s| s.side == BoardSide::Player && s.zone() == Some(DuelZone::MonsterZone))
                .collect();
            assert!(
                player_shields.len() == 1 && (player_shields[0].flags_mask & expected) == expected,
                "Tenyi Spirit - Sahasrara must merge Player MonsterZone into 1 unified shield (NO TARGET • ATK), got {:?}",
                eff1.shields
            );
        }

        // 16.6 Armed Dragon Thunder LV10 Bullet 2 has ClausePolarity::Protection
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, _gist, _steps) = compile_with_gist(
                "Armed Dragon Thunder LV10",
                "If this card was Special Summoned by the effect of an \"Armed Dragon\" monster, it gains the following effects based on its ATK.\n● 1+: Its name becomes \"Armed Dragon LV10\".\n● 10+: Control of it cannot switch.\n● 100+: Cannot be destroyed by battle.",
                ct,
            );
            let ctrl_sub = doc
                .monster_blocks
                .iter()
                .flat_map(|b| match b {
                    Block::NumberedEffect { bullets, .. } => bullets.as_slice(),
                    _ => &[],
                })
                .flat_map(|bul| bul.all_sentences())
                .flat_map(|s| s.resolution.sub_clauses.iter())
                .find(|sc| sc.is_control_switch_immune)
                .expect("Armed Dragon Thunder LV10 ControlSwitchImmune sub-clause");
            assert_eq!(ctrl_sub.polarity, ClausePolarity::Protection);
        }

        // 16.7 & 15.1 Spell/Trap summon/attack-window Unrespondable (no false ActivationLock)
        for (name, ct, desc, expect_temp) in [
            (
                "LaSolfachord Angelia",
                CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                "[ Pendulum Effect ]\nYour opponent cannot activate a Spell/Trap Card, or monster effect, when your \"Solfachord\" Pendulum Monster(s) is Pendulum Summoned.\n----------------------------------------\n[ Monster Effect ]\nWhile you have an odd Pendulum Scale in your Pendulum Zone, if your \"Solfachord\" Pendulum Monster attacks, your opponent cannot activate Spell/Trap Cards or effects until the end of the Damage Step.",
                false,
            ),
            (
                "Inzektor Axe - Zektahawk",
                CardType::SPELL | CardType::EQUIP,
                "Equip only to an \"Inzektor\" monster. It gains 1000 ATK. When the equipped monster declares an attack, your opponent cannot activate Spell/Trap Cards.",
                false,
            ),
            (
                "Gishki Vanity",
                CardType::MONSTER | CardType::EFFECT,
                "During your Main Phase: You can discard this card; this turn, your opponent cannot activate Spells, Traps, Spell/Trap effects, or Monster Card effects when a \"Gishki\" monster is Ritual Summoned, or when a \"Gishki\" Ritual Spell Card is activated.",
                true,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let target_span = if name == "Inzektor Axe - Zektahawk" {
                gist.recipes.last().unwrap().block_span
            } else {
                gist.recipes[0].block_span
            };
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(target_span),
            );
            assert!(
                aura.rule_modifiers
                    .contains(&AuraRuleModifierKind::Unrespondable),
                "{name} must emit AuraRuleModifierKind::Unrespondable, got {:?}",
                aura.rule_modifiers
            );
            assert!(
                !aura
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ActivationLock),
                "{name} must emit ZERO ActivationLock floodgates, got {:?}",
                aura.locks
            );
            if expect_temp {
                assert_eq!(
                    aura.rule_modifier_expiry(AuraRuleModifierKind::Unrespondable),
                    Some(DurationExpirySpec::EndOfCurrentTurn),
                    "{name} Unrespondable must carry EndOfCurrentTurn expiry"
                );
            }
        }

        // === Ticket 5ao.13 (Critic B) ===
        // 13.2 Cosmic Slicer Zer'oll Effect 1 locks Opponent MonsterZone ONLY
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Cosmic Slicer Zer'oll",
                "2+ Reptile monsters\nMonsters your opponent controls with A-Counters are changed to Defense Position, also neither player can activate their effects. You can only use each of the following effects of \"Cosmic Slicer Zer'oll\" once per turn. If this card is Link Summoned: You can add 1 card from your Deck to your hand that has an effect that places A-Counter(s).",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                eff1.locks.len() == 1
                    && eff1.locks[0].kind == AuraFloodgateKind::ActivationLock
                    && eff1.locks[0].side == BoardSide::Opponent
                    && eff1.locks[0].zone == DuelZone::MonsterZone,
                "Cosmic Slicer Zer'oll Effect 1 must lock Opp MonsterZone ONLY, got {:?}",
                eff1.locks
            );
        }

        // 13.3 Physical Zone Locks: Number 57, Springans Blast!, Zany Zebra, Prometeor
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Number 57: Tri-Head Dust Dragon",
                "3 Level 4 monsters\nWhen this card is Special Summoned: You can target 1 monster your opponent controls; this card gains ATK equal to that monster's current ATK. If your opponent controls more cards than you do: You can detach 1 material from this card, then choose 1 unused Main Monster Zone or Spell & Trap Zone; this card gains this effect.\n● That unused zone cannot be used.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (gist.recipes[1].step_start, 1),
                None,
                Some(gist.recipes[1].block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                for zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                    assert!(
                        eff2.locks.iter().any(|l| {
                            l.kind == AuraFloodgateKind::ZoneLock
                                && l.side == side
                                && l.zone == zone
                        }),
                        "Number 57 Effect 2 must emit ZoneLock on {side:?} {zone:?}, got {:?}",
                        eff2.locks
                    );
                }
            }
        }
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Springans Blast!",
                "If you control a \"Springans\" monster: Choose 1 opponent's Main Monster Zone; if a monster is face-up in that zone, during this turn, it cannot attack directly, also its effects are negated. If no monster is in that zone, it cannot be used this turn. If you control a Fusion Monster that lists \"Fallen of Albaz\" as material, you can choose 2 zones instead. You can only activate 1 \"Springans Blast!\" per turn.",
                ct,
            );
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                !eff1
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::ZoneLock),
                "Springans Blast! Effect 1 must NOT emit ZoneLock, got {:?}",
                eff1.locks
            );
            assert!(
                eff1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock && l.side == BoardSide::Opponent
                }),
                "Springans Blast! Effect 1 must emit Opponent AttackLock, got {:?}",
                eff1.locks
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.locks.len() == 1
                    && eff2.locks[0].kind == AuraFloodgateKind::ZoneLock
                    && eff2.locks[0].side == BoardSide::Opponent
                    && eff2.locks[0].zone == DuelZone::MonsterZone,
                "Springans Blast! Effect 2 must lock Opp MonsterZone ONLY, got {:?}",
                eff2.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Zany Zebra",
                "[ Pendulum Effect ]\nOnce per turn, during your Main Phase, if this card was activated this turn: You can choose 1 unused Main Monster Zone or Spell & Trap Zone; while this card is in the Pendulum Zone, that chosen Zone cannot be used.\n----------------------------------------\n[ Monster Effect ]\nIf this card is Normal or Special Summoned: You can choose 1 unused Main Monster Zone or Spell & Trap Zone; while this card is face-up in the Monster Zone, that Zone cannot be used.",
                ct,
            );
            for (label, recipe) in [("P1", &gist.recipes[0]), ("M1", &gist.recipes[1])] {
                let aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (0, 0),
                    None,
                    Some(recipe.block_span),
                );
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::ZoneLock && l.zone == DuelZone::MonsterZone
                    }) && aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::ZoneLock && l.zone == DuelZone::SpellTrapZone
                    }),
                    "Zany Zebra {label} must lock BOTH MonsterZone and SpellTrapZone, got {:?}",
                    aura.locks
                );
            }
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Prometeor, the Burning Star",
                "When this attacking card destroys a monster in your opponent's Main Monster Zone: You can discard 1 card; this card can attack again in a row, also the zone that monster was in cannot be used until the end of the next turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks.len() == 1
                    && aura.locks[0].kind == AuraFloodgateKind::ZoneLock
                    && aura.locks[0].side == BoardSide::Opponent
                    && aura.locks[0].zone == DuelZone::MonsterZone
                    && aura.locks[0].locked_slot_count == 1,
                "Prometeor must lock Opp MonsterZone (x1) ONLY, got {:?}",
                aura.locks
            );
        }

        // 13.4 MaterialLock classification: Aiza, Gnomaterial, CONTAIN!
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Aiza the Dragoness of Deranged Devotion",
                "If this card is Special Summoned: You can place 1 Deranged Counter on 1 face-up monster your opponent controls, and it cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon while it has that counter.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }) && !aura
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::SummonLock),
                "Aiza must emit Opponent MaterialLock and ZERO SummonLock, got {:?}",
                aura.locks
            );
        }
        for (name, ct, desc, use_last_recipe) in [
            (
                "Gnomaterial",
                CardType::MONSTER | CardType::EFFECT,
                "If your opponent Special Summons a monster(s) while you control no cards: You can discard this card, then target 1 face-up monster your opponent controls; this turn, that monster cannot be Tributed, or used as material for a Fusion, Synchro, Xyz, or Link Summon. You can only use this effect of \"Gnomaterial\" once per turn.",
                false,
            ),
            (
                "CONTAIN!",
                CardType::TRAP,
                "(This card is always treated as a \"Rescue-ACE\" card.)\nIf you control a \"Rescue-ACE\" monster: Target 1 Effect Monster your opponent controls; this turn, that Effect Monster cannot attack, also its effects are negated. If you control \"Rescue-ACE Hydrant\" at resolution of this effect, that monster also cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon this turn.",
                true,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let target_span = if use_last_recipe {
                gist.recipes.last().map(|r| r.block_span)
            } else {
                gist.recipes.first().map(|r| r.block_span)
            };
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                if use_last_recipe { (0, 0) } else { (0, 1) },
                None,
                target_span,
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "{name} must emit Opponent MaterialLock, got {:?}",
                aura.locks
            );
        }

        // === Ticket 5ao.15 (Critic C) ===
        // 15.2 GY -> Banished replacement redirects: Bazoo, Winged Kuriboh LV9, Tatsunecro
        for (name, ct, desc) in [
            (
                "Bazoo the Soul-Devourer",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "3 Level 4 monsters\nAny Xyz Material detached from a monster is banished instead of going to the GY. Once per Chain, if a Monster Card(s) is sent to the GY (except during the Damage Step): You can detach 1 material from this card.",
            ),
            (
                "Winged Kuriboh LV9",
                CardType::MONSTER | CardType::EFFECT,
                "Activate only as Chain Link 3 or higher (Quick Effect): You can Special Summon this card from your hand. Spell Cards that have been activated are banished instead of being sent to the GY.",
            ),
            (
                "Tatsunecro",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
                "If this Normal Summoned/Set monster would be used as Synchro Material, 1 monster in your hand can be used as 1 of the other materials. If you do this, all materials for that Summon are banished instead of being sent to the GY. You cannot Special Summon monsters, except Zombie monsters.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.redirects
                    .iter()
                    .any(|r| r.dest == AuraRedirectDest::Banished),
                "{name} must emit AuraRedirectDest::Banished redirect, got {:?}",
                aura.redirects
            );
            assert!(
                !aura
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::BanishLock),
                "{name} must emit ZERO BanishLock floodgates, got {:?}",
                aura.locks
            );
        }

        // 15.4 Third-person ExtraNormalSummon: Brain Research Lab & Gouki Thunder Ogre
        for (name, ct, desc) in [
            (
                "Brain Research Lab",
                CardType::SPELL | CardType::FIELD,
                "If you would pay an amount of LP not greater than your current LP to activate a Psychic monster's effect on your field, you can place 1 Psychic Counter on this card instead of paying LP. During their Main Phase, the turn player can Normal Summon 1 Psychic monster in addition to their Normal Summon/Set. (They can only gain this effect once per turn.)",
            ),
            (
                "Gouki Thunder Ogre",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "2+ \"Gouki\" monsters\nIf a monster(s) this card points to is destroyed by battle or card effect: You can make this card gain 400 ATK. The turn player applies the following effect while this monster is on the field.\n● During their Main Phase, they can Normal Summon 1 monster from their hand to their zone this card points to, in addition to their Normal Summon/Set. (They can only gain this effect once per turn.)",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let eff1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[0].block_span),
            );
            assert!(
                !eff1
                    .rule_modifiers
                    .contains(&AuraRuleModifierKind::ExtraNormalSummon),
                "{name} Effect 1 must NOT leak ExtraNormalSummon, got {:?}",
                eff1.rule_modifiers
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.rule_modifiers
                    .contains(&AuraRuleModifierKind::ExtraNormalSummon),
                "{name} Effect 2 must emit ExtraNormalSummon, got {:?}",
                eff2.rule_modifiers
            );
        }

        // === Ticket 5ao.14 (Critic D) ===
        // 14.1 Mikanko Fire Dance Effect 2 shields Player MonsterZone (not Opponent)
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Mikanko Fire Dance",
                "Special Summon 1 \"Mikanko\" monster from your hand or GY, and if you do, equip it with this card, then you can Special Summon 1 monster from your opponent's GY to their field, but negate its effects. The equipped monster cannot be destroyed by card effects. You can only activate 1 \"Mikanko Fire Dance\" per turn.",
                ct,
            );
            let eff2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[1].block_span),
            );
            assert!(
                eff2.shields.len() == 1
                    && eff2.shields[0].side == BoardSide::Player
                    && eff2.shields[0].zone() == Some(DuelZone::MonsterZone)
                    && (eff2.shields[0].flags_mask
                        & protection_bit(AuraProtectionKind::DestructionImmune))
                        != 0,
                "Mikanko Fire Dance Effect 2 must shield Player MonsterZone ONLY, got {:?}",
                eff2.shields
            );
        }

        // 14.4 Coordinated TributeImmune: Grief Tablet, Mind Control, Xyz Dimension Splash
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Grief Tablet",
                "(This card is always treated as a \"Wedju\" card.)\nThe equipped monster cannot attack or be Tributed, also its effects are negated.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock && l.scope == AuraScope::SingleCard
                }),
                "Grief Tablet must emit SingleCard AttackLock, got {:?}",
                aura.locks
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Grief Tablet must emit SingleCard TributeImmune, got {:?}",
                aura.shields
            );
        }
        for (name, ct, desc) in [
            (
                "Mind Control",
                CardType::SPELL,
                "Target 1 monster your opponent controls; until the End Phase, take control of that target, but it cannot declare an attack or be Tributed.",
            ),
            (
                "Xyz Dimension Splash",
                CardType::TRAP,
                "If this Set card is banished: You can Special Summon 2 Level 8 WATER monsters from your Deck. Their effects are negated, also they cannot declare an attack or be Tributed.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "{name} must emit Player MonsterZone TributeImmune shield, got {:?}",
                aura.shields
            );
            assert!(
                !aura.shields.iter().any(|s| s.side == BoardSide::Opponent),
                "{name} must NOT emit Opponent-side TributeImmune shield, got {:?}",
                aura.shields
            );
            if name == "Mind Control" {
                assert!(
                    aura.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::AttackLock
                            && l.side == BoardSide::Player
                            && l.zone == DuelZone::MonsterZone
                            && l.scope == AuraScope::SingleCard
                            && l.is_self_lock
                    }),
                    "Mind Control must emit Player SingleCard self AttackLock, got {:?}",
                    aura.locks
                );
                assert!(
                    !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                    "Mind Control must NOT emit Opponent-side AttackLock, got {:?}",
                    aura.locks
                );
            }
        }

        // 14.5 "Your other monsters cannot attack" -> Player Self-Lock (Topologic Bomber Dragon & Air Cracking Storm)
        for (name, ct, desc, recipe_idx) in [
            (
                "Topologic Bomber Dragon",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                "2+ Effect Monsters\nIf another monster is Special Summoned to a zone a Link Monster points to, while this monster is on the field: Destroy all monsters in the Main Monster Zones, also your other monsters cannot attack for the rest of this turn. After damage calculation, if this card attacked an opponent's monster: Inflict damage to your opponent equal to that monster's original ATK.",
                0usize,
            ),
            (
                "Air Cracking Storm",
                CardType::SPELL | CardType::EQUIP,
                "Equip only to a Machine monster. When that attacking monster destroys your opponent's monster by battle: You can activate this effect; it can make a second attack during this Battle Phase. Your other monsters cannot attack the turn you activate this effect.",
                0usize,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 1),
                None,
                Some(gist.recipes[recipe_idx].block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.is_self_lock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.kind == AuraFloodgateKind::AttackLock
                }) && !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "{name} must emit Player-only self AttackLock (ZERO Opponent lock), got {:?}",
                aura.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter5_ticket17_critic_a_invariants() {
        fn find_rep_recipe<'a>(
            doc: &CardDocument,
            gist: &'a CardGist,
        ) -> &'a crate::gist::EffectRecipe {
            let rep_span = doc
                .pendulum_blocks
                .iter()
                .chain(doc.monster_blocks.iter())
                .find_map(|b| match b {
                    Block::NumberedEffect {
                        span,
                        sentences,
                        bullets,
                        ..
                    } if sentences
                        .iter()
                        .chain(bullets.iter().flat_map(|bl| bl.all_sentences()))
                        .any(|s| s.is_destruction_replacement) =>
                    {
                        Some(*span)
                    }
                    _ => None,
                })
                .expect("expected a block with is_destruction_replacement");
            gist.recipes
                .iter()
                .find(|r| r.block_span == rep_span)
                .expect("expected an EffectRecipe matching the destruction-replacement block")
        }

        // 17.1 FaSolfachord Fancia: leading "While ... in your Pendulum Zone" must NOT hijack
        // protected zone set; "Pendulum Monster" -> Player MonsterZone ONLY, MultiCardGroup.
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "FaSolfachord Fancia",
                "[ Pendulum Effect ]\nPendulum Summons of your \"Solfachord\" Pendulum Monsters cannot be negated.\n----------------------------------------\n[ Monster Effect ]\nWhile you have an odd Pendulum Scale in your Pendulum Zone, if your \"Solfachord\" Pendulum Monster would be destroyed by battle, you can destroy this card instead. During your Main Phase: You can add 1 \"Solfachord\" Pendulum Monster from your Deck to your Extra Deck face-up, except \"FaSolfachord Fancia\". You can only use this effect of \"FaSolfachord Fancia\" once per turn.",
                ct,
            );
            let mon_rep = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(mon_rep.block_span),
            );
            assert!(
                aura.shields.len() == 1
                    && aura.shields[0].side == BoardSide::Player
                    && aura.shields[0].zone() == Some(DuelZone::MonsterZone)
                    && aura.shields[0].scope == AuraScope::MultiCardGroup
                    && (aura.shields[0].flags_mask
                        & protection_bit(AuraProtectionKind::DestructionReplacement))
                        != 0,
                "FaSolfachord Fancia must shield ONLY Player MonsterZone as MultiCardGroup, got {:?}",
                aura.shields
            );
        }

        // 17.1b ReSolfachord Dreamia: leading "While ... in your Pendulum Zone" stripped;
        // "Pendulum Monster Card(s)" -> Player MonsterZone AND SpellTrapZone, MultiCardGroup.
        {
            let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "ReSolfachord Dreamia",
                "[ Pendulum Effect ]\nPendulum Summons of your \"Solfachord\" Pendulum Monsters cannot be negated.\n----------------------------------------\n[ Monster Effect ]\nWhile you have an odd Pendulum Scale in your Pendulum Zone, if a \"Solfachord\" Pendulum Monster Card(s) you control would be destroyed by your opponent's card effect, you can destroy this card instead of 1 of those cards. If you control a \"Solfachord\" card in your Pendulum Zone: You can Special Summon this card from your hand. You can only use this effect of \"ReSolfachord Dreamia\" once per turn.",
                ct,
            );
            let mon_rep = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(mon_rep.block_span),
            );
            for expected_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone() == Some(expected_zone)
                            && s.scope == AuraScope::MultiCardGroup
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionReplacement))
                                != 0
                    }),
                    "ReSolfachord Dreamia must emit MultiCardGroup DestructionReplacement on Player {expected_zone:?}, got {:?}",
                    aura.shields
                );
            }
            assert_eq!(
                aura.shields.len(),
                2,
                "ReSolfachord Dreamia must emit exactly 2 shields (MMZ + S/T), got {:?}",
                aura.shields
            );
        }

        // 17.2 Timestar Magician & Fire King Sanctuary: non-self zone-qualified replacements
        // must classify as MultiCardGroup (never SingleCard / THIS CARD).
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Timestar Magician",
                "2 Level 4 \"Magician\" Pendulum Monsters\nMust first be Xyz Summoned with the above Xyz Materials. Once per turn: You can detach 1 Xyz Material from this card; add to your hand, 1 DARK Spellcaster-Type monster from your Deck, Graveyard, or face-up from your Extra Deck. Once per turn, if a Pendulum Monster Card(s) in your Monster Zone or Pendulum Zone would be destroyed by battle or card effect, you can send 1 Spellcaster-Type monster from your Deck to the Graveyard instead.",
                ct,
            );
            let rep_recipe = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(rep_recipe.block_span),
            );
            for expected_zone in [DuelZone::MonsterZone, DuelZone::SpellTrapZone] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone() == Some(expected_zone)
                            && s.scope == AuraScope::MultiCardGroup
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionReplacement))
                                != 0
                    }),
                    "Timestar Magician must emit MultiCardGroup DestructionReplacement on Player {expected_zone:?}, got {:?}",
                    aura.shields
                );
            }
            assert!(
                aura.shields
                    .iter()
                    .all(|s| s.scope != AuraScope::SingleCard),
                "Timestar Magician must NOT emit SingleCard shields, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Fire King Sanctuary",
                "When this card is activated: You can place 1 \"Fire King Island\" from your Deck face-up in your Field Zone. Once per turn, if a card in your Field Zone would be destroyed by card effect, you can destroy 1 FIRE monster in your hand or face-up field instead. Once per turn, if your opponent Special Summons a monster(s), you can: Immediately after this effect resolves, Xyz Summon 1 FIRE Xyz Monster using only \"Fire King\" monsters you control. You can only activate 1 \"Fire King Sanctuary\" per turn.",
                ct,
            );
            let rep_recipe = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(rep_recipe.block_span),
            );
            assert!(
                aura.shields.len() == 1
                    && aura.shields[0].side == BoardSide::Player
                    && aura.shields[0].zone() == Some(DuelZone::Field)
                    && aura.shields[0].scope == AuraScope::MultiCardGroup
                    && (aura.shields[0].flags_mask
                        & protection_bit(AuraProtectionKind::DestructionReplacement))
                        != 0,
                "Fire King Sanctuary must shield Player Field Zone as MultiCardGroup, got {:?}",
                aura.shields
            );
        }

        // 17.3 Symmetric "on the field would be destroyed" -> BOTH Player & Opponent MonsterZone
        // (Lost World & Defender, the Magical Knight)
        for (name, ct, desc) in [
            (
                "Lost World",
                CardType::SPELL | CardType::FIELD,
                "All monsters on the field lose 500 ATK/DEF, except Dinosaur monsters. Once per turn, if a Dinosaur monster is Normal or Special Summoned (except during the Damage Step): You can Special Summon 1 \"Jurraegg Token\" (Dinosaur/EARTH/Level 1/ATK 0/DEF 0) to your opponent's field in Defense Position. While your opponent controls a Token, they cannot target monsters on the field with card effects, except Tokens. Once per turn, if a Normal Monster(s) on the field would be destroyed by battle or card effect, you can destroy that many Dinosaur monsters in your hand and/or Deck instead.",
            ),
            (
                "Defender, the Magical Knight",
                CardType::MONSTER | CardType::EFFECT,
                "If this card is Normal Summoned: Place 1 Spell Counter on it (max. 1). Once per turn, if a Spellcaster monster(s) on the field would be destroyed, you can remove 1 Spell Counter from your field for each of those monsters instead.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let rep_recipe = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(rep_recipe.block_span),
            );
            for expected_side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == expected_side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && s.scope == AuraScope::MultiCardGroup
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionReplacement))
                                != 0
                    }),
                    "{name} must emit symmetric MultiCardGroup DestructionReplacement on {expected_side:?} MonsterZone, got {:?}",
                    aura.shields
                );
            }
        }

        // 17.4 Taotie, Shadow of the Yang Zing: "Possession of ... cannot switch" -> isolated
        // Passive tab emitting ControlSwitchImmune without leaking into Effects 1 or 2.
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Taotie, Shadow of the Yang Zing",
                "When this card you control is destroyed by battle or card effect and sent to your Graveyard: You can Special Summon 1 \"Yang Zing\" monster from your Deck in Defense Position, except \"Taotie, Shadow of the Yang Zing\". You can only use this effect of \"Taotie, Shadow of the Yang Zing\" once per turn. Once per turn, during your opponent's Main Phase or Battle Phase, you can: Immediately after this effect resolves, Synchro Summon 1 Synchro Monster, using only \"Yang Zing\" monsters you control (this is a Quick Effect). Possession of a Synchro Monster on the field that used this card as a Synchro Material cannot switch.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 3,
                "Taotie must expose 3 effect recipes (GY trigger, Quick Synchro, Passive ControlSwitchImmune), got {:?}",
                gist.recipes
            );
            for (idx, rec) in gist.recipes.iter().take(2).enumerate() {
                let aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (0, 1),
                    None,
                    Some(rec.block_span),
                );
                assert!(
                    !aura.shields.iter().any(|s| {
                        (s.flags_mask & protection_bit(AuraProtectionKind::ControlSwitchImmune))
                            != 0
                    }),
                    "Taotie Effect {} must NOT leak ControlSwitchImmune, got {:?}",
                    idx + 1,
                    aura.shields
                );
            }
            let passive_aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(gist.recipes[2].block_span),
            );
            assert!(
                passive_aura.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::ControlSwitchImmune)) != 0
                        && s.zone() == Some(DuelZone::MonsterZone)
                }),
                "Taotie Effect 3 (Passive) must emit ControlSwitchImmune on MonsterZone, got {:?}",
                passive_aura.shields
            );
        }

        // Negative controls: Zebufera (3-zone Player MultiCardGroup) & Magistus Vritra (Player S/T MultiCardGroup)
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Magistus Vritra",
                "Target 1 Level 4 or lower \"Magistus\" monster in your GY; Special Summon it. If a \"Magistus\" card(s) in your Spell & Trap Zone would be destroyed by your opponent's card effect, you can banish this card from your GY instead. You can only use each effect of \"Magistus Vritra\" once per turn.",
                ct,
            );
            let rep_recipe = find_rep_recipe(&doc, &gist);
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (0, 0),
                None,
                Some(rep_recipe.block_span),
            );
            assert!(
                aura.shields.len() == 1
                    && aura.shields[0].side == BoardSide::Player
                    && aura.shields[0].zone() == Some(DuelZone::SpellTrapZone)
                    && aura.shields[0].scope == AuraScope::MultiCardGroup,
                "Magistus Vritra must shield ONLY Player SpellTrapZone as MultiCardGroup, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn epic_5ao_iter5_ticket18_critic_c_invariants() {
        // 18.1 Stellarknight Constellar Diamond: Tab 1 (Continuous) emits GY -> BANISH redirect
        // on both sides while preserving aura_scope_zones == [Deck, GY] and zero leak onto Tabs 0/2.
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Stellarknight Constellar Diamond",
                "3+ Level 5 LIGHT monsters\nDuring your Main Phase 2, you can also Xyz Summon this card by using a \"tellarknight\" Xyz Monster you control as material, except \"Stellarknight Constellar Diamond\". (Transfer its materials to this card.) While this card has material, neither player can send cards from the Deck to the GY, and any card that returns from the GY to the hand is banished instead. When an opponent's DARK monster's effect is activated (Quick Effect): You can detach 1 material from this card; negate that activation, and if you do, destroy it.",
                ct,
            );
            let full_aura =
                extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                full_aura.aura_scope_zones.contains(&DuelZone::Deck)
                    && full_aura.aura_scope_zones.contains(&DuelZone::GY)
                    && !full_aura.aura_scope_zones.contains(&DuelZone::Banished),
                "Constellar Diamond must preserve aura_scope_zones == [Deck, GY] (no Banished), got {:?}",
                full_aura.aura_scope_zones
            );
            assert!(
                gist.recipes.len() >= 3,
                "Constellar Diamond must expose 3 recipes, got {:?}",
                gist.recipes
            );
            let r1 = &gist.recipes[1];
            let cont_aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    cont_aura
                        .redirects
                        .iter()
                        .any(|r| r.side == side && r.dest == AuraRedirectDest::Banished),
                    "Constellar Diamond Tab 1 must emit Banished redirect on {side:?}, got {:?}",
                    cont_aura.redirects
                );
            }
            for leak_idx in [0usize, 2usize] {
                let r = &gist.recipes[leak_idx];
                let other = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (r.step_start, r.step_count),
                    None,
                    Some(r.block_span),
                );
                assert!(
                    other.redirects.is_empty(),
                    "Constellar Diamond Tab {leak_idx} must NOT leak redirects, got {:?}",
                    other.redirects
                );
            }
        }

        // 18.2a Dream Mirror Recap: Player-side GY -> DECK on Tab 0, zero leak on Tab 1
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Dream Mirror Recap",
                "If a \"Dream Mirror\" monster you control would be Tributed to activate its own effect, shuffle it into the Deck instead of sending it to the GY. During the Main Phase: You can send this face-up card to the GY; place 1 of your \"Dream Mirror of Joy\" or \"Dream Mirror of Terror\" that is banished or in your GY, face-up in your Field Zone, then you can Special Summon 1 monster from your hand that specifically lists that card you placed in its text.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let tab0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                tab0.redirects.len() == 1
                    && tab0.redirects[0].side == BoardSide::Player
                    && tab0.redirects[0].dest == AuraRedirectDest::Deck,
                "Dream Mirror Recap Tab 0 must emit Player-only Deck redirect, got {:?}",
                tab0.redirects
            );
            let r1 = &gist.recipes[1];
            let tab1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                tab1.redirects.is_empty(),
                "Dream Mirror Recap Tab 1 must NOT leak redirects, got {:?}",
                tab1.redirects
            );
        }

        // 18.2b Mathmech Superfactorial: GY -> DECK on Synchro bullet (0), zero leak on Xyz bullet (1)
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Mathmech Superfactorial",
                "Target up to 3 \"Mathmech\" monsters in your GY with different names, then activate 1 of these effects;\n● Special Summon them, but their effects are negated, then, immediately after this effect resolves, Synchro Summon 1 \"Mathmech\" Synchro Monster using only those monsters, and shuffle the materials into the Deck instead of sending them to the GY.\n● Special Summon them, but their effects are negated, then, immediately after this effect resolves, Xyz Summon 1 \"Mathmech\" Xyz Monster using only those monsters.\nYou can only activate 1 \"Mathmech Superfactorial\" per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let modal = extract_modal_branch_group(Some(&doc), &steps)
                .expect("Mathmech Superfactorial must have modal branches");
            let b0_step = modal.branches[0].step_indices[0];
            let b1_step = modal.branches[1].step_indices[0];
            let bul0 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (b0_step, 1),
                None,
                Some(r0.block_span),
                Some(0),
            );
            assert!(
                bul0.redirects
                    .iter()
                    .any(|r| r.dest == AuraRedirectDest::Deck),
                "Mathmech Superfactorial Bullet 0 must emit Deck redirect, got {:?}",
                bul0.redirects
            );
            let bul1 = extract_board_aura_state_for_effect_with_bullet(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (b1_step, 1),
                None,
                Some(r0.block_span),
                Some(1),
            );
            assert!(
                bul1.redirects.is_empty(),
                "Mathmech Superfactorial Bullet 1 must NOT leak Deck redirect, got {:?}",
                bul1.redirects
            );
        }

        // 18.2c Scareclaw Twinsaw: GY -> BANISH on Tab 0, zero leak on Tab 1
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "Scareclaw Twinsaw",
                "Tribute 1 \"Scareclaw\" monster, then target 2 cards your opponent controls; destroy them, and if you do, if you control \"Visas Starfrost\", banish those destroyed cards instead of sending them to the GY. If a Link-3 or higher monster is on the field: You can banish this card from your GY; for the rest of this turn, neither player can activate the effects of Link Monsters on the field. You can only activate 1 \"Scareclaw Twinsaw\" per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let tab0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                tab0.redirects
                    .iter()
                    .any(|r| r.dest == AuraRedirectDest::Banished),
                "Scareclaw Twinsaw Tab 0 must emit Banished redirect, got {:?}",
                tab0.redirects
            );
            let r1 = &gist.recipes[1];
            let tab1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                tab1.redirects.is_empty(),
                "Scareclaw Twinsaw Tab 1 must NOT leak Banished redirect, got {:?}",
                tab1.redirects
            );
        }

        // 18.2d Evigishki Merrowgeist (GY -> DECK) & Destiny HERO - Departed (GY -> BANISH)
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Evigishki Merrowgeist",
                "2 Level 4 monsters\nAfter damage calculation, if this card destroys an opponent's monster by battle: You can detach 1 Xyz Material from this card; shuffle the destroyed monster into the Deck instead of sending it to the Graveyard.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.redirects
                    .iter()
                    .any(|r| r.dest == AuraRedirectDest::Deck),
                "Evigishki Merrowgeist must emit Deck redirect, got {:?}",
                aura.redirects
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Destiny HERO - Departed",
                "During your Standby Phase, if this card is in your Graveyard: Special Summon it in face-up Attack Position to your opponent's side of the field. If this card is destroyed by battle, banish it instead of sending it to the Graveyard. If a card effect would send this card to the Graveyard from the hand or Deck, banish it instead.",
                ct,
            );
            let r1 = &gist.recipes[1];
            let tab1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                tab1.redirects
                    .iter()
                    .any(|r| r.dest == AuraRedirectDest::Banished),
                "Destiny HERO - Departed Tab 1 must emit Banished redirect, got {:?}",
                tab1.redirects
            );
        }

        // Negative control: Millennium Ankh ("After activation, shuffle this card into the Deck
        // instead of sending it to the GY.") must NOT emit a GY-replacement redirect.
        {
            let ct = CardType::SPELL;
            let (doc, gist, steps) = compile_with_gist(
                "Millennium Ankh",
                "Show 5 \"Forbidden One\" Monster Cards from your hand, Deck, and/or face-up field, then Special Summon 1 \"The Unstoppable Exodia Incarnate\" from your Extra Deck, then shuffle the face-up Monster Cards you control into the Deck, except \"Exodia\" Monster Cards whose original Levels are 10 or higher, and \"Millennium\" Monster Cards, also you cannot Summon for the rest of this turn. After activation, shuffle this card into the Deck instead of sending it to the GY.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.redirects.is_empty(),
                "Millennium Ankh must emit ZERO GY-replacement redirects, got {:?}",
                aura.redirects
            );
        }
    }

    #[test]
    fn epic_5ao_iter5_ticket19_critic_d_invariants() {
        // 19.1 Take-control stolen monster restrictions route to BoardSide::Player (SingleCard,
        // is_self_lock = true) across Mind Control, Eldlich the Mad Golden Lord Effect 3,
        // Penguin Torpedo Effect 2, Vaalmonica, the Agathokakological Voice Effect 2, and D/D/D Headhunt.
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Eldlich the Mad Golden Lord",
                "1 \"Eldlich\" monster + 1 Level 5 or higher Zombie monster\nThis card's name becomes \"Eldlich the Golden Lord\" while on the field. Cannot be destroyed by battle or card effects. You can Tribute 1 Zombie monster, then target 1 face-up monster your opponent controls; take control of it, but it cannot attack or activate its effects this turn. You can only use this effect of \"Eldlich the Mad Golden Lord\" once per turn.",
                ct,
            );
            let eff3 = gist.recipes.last().expect("Eldlich Effect 3");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff3.step_start, eff3.step_count),
                None,
                Some(eff3.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Eldlich Effect 3 must emit Player SingleCard self AttackLock (ZERO Opponent lock), got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Penguin Torpedo",
                "This card can attack directly. When this card inflicts battle damage to your opponent: You can target 1 Level 6 or lower monster your opponent controls; take control of it until the End Phase, but its effects are negated, also it cannot declare an attack, while you control it. You can only use this effect of \"Penguin Torpedo\" once per turn. At the end of the Damage Step, if this card attacked: Destroy this card.",
                ct,
            );
            let eff2 = &gist.recipes[1];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, eff2.step_count),
                None,
                Some(eff2.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Penguin Torpedo Effect 2 must emit Player SingleCard self AttackLock (ZERO Opponent lock), got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Vaalmonica, the Agathokakological Voice",
                "When this card is activated: You can add 1 \"Vaalmonica\" monster from your Deck to your hand. If a card in your Pendulum Zone has a 3rd Resonance Counter placed on it: You can target 1 monster your opponent controls; take control of it until the End Phase, but it cannot declare an attack. You can only use this effect of \"Vaalmonica, the Agathokakological Voice\" once per turn. You can only activate 1 \"Vaalmonica, the Agathokakological Voice\" per turn.",
                ct,
            );
            let eff2 = &gist.recipes[1];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff2.step_start, eff2.step_count),
                None,
                Some(eff2.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Vaalmonica Field Effect 2 must emit Player SingleCard self AttackLock (ZERO Opponent lock), got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::TRAP;
            let (doc, gist, steps) = compile_with_gist(
                "D/D/D Headhunt",
                "If you control a \"D/D/D\" monster: Target 1 face-up monster your opponent controls; take control of it until the End Phase of the next turn, but its effects are negated, it cannot declare an attack, also if it is a monster Special Summoned from the Extra Deck, it is also treated as a \"D/D/D\" monster. You can only activate 1 \"D/D/D Headhunt\" per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "D/D/D Headhunt must emit Player SingleCard self AttackLock (ZERO Opponent lock), got {:?}",
                aura.locks
            );
        }

        // Negative controls: non-take-control opponent-targeting restrictions MUST stay BoardSide::Opponent
        for (name, ct, desc) in [
            (
                "Springans Blast!",
                CardType::TRAP,
                "If you control a \"Springans\" monster: Choose 1 opponent's Main Monster Zone; if a monster is face-up in that zone, during this turn, it cannot attack directly, also its effects are negated. If no monster is in that zone, it cannot be used this turn. If you control a Fusion Monster that lists \"Fallen of Albaz\" as material, you can choose 2 zones instead. You can only activate 1 \"Springans Blast!\" per turn.",
            ),
            (
                "CONTAIN!",
                CardType::TRAP,
                "(This card is always treated as a \"Rescue-ACE\" card.)\nIf you control a \"Rescue-ACE\" monster: Target 1 Effect Monster your opponent controls; this turn, that Effect Monster cannot attack, also its effects are negated. If you control \"Rescue-ACE Hydrant\" at resolution of this effect, that monster also cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon this turn.",
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "{name} must keep Opponent-side AttackLock, got {:?}",
                aura.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Gnomaterial",
                "If your opponent Special Summons a monster(s) while you control no cards: You can discard this card, then target 1 face-up monster your opponent controls; this turn, that monster cannot be Tributed, or used as material for a Fusion, Synchro, Xyz, or Link Summon. You can only use this effect of \"Gnomaterial\" once per turn.",
                ct,
            );
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Gnomaterial must keep Opponent-side TributeImmune, got {:?}",
                aura.shields
            );
        }
    }

    #[test]
    fn epic_5ao_iter6_ticket_22_invariants() {
        let dest_and_target_mask = protection_bit(AuraProtectionKind::DestructionImmune)
            | protection_bit(AuraProtectionKind::TargetImmune);

        // 22.1 Multi-Universe Effect 2 emits DestructionReplacement on BOTH Player & Opponent Field Zones
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Multi-Universe",
                "Activate only if you do not control a face-up card in your Field Zone. You can target 1 Field Spell that is banished or in either GY; destroy this card, and if you do, place that targeted card face-up in your Field Zone. You can only use this effect of \"Multi-Universe\" once per turn. If a card(s) in the Field Zone would be destroyed by card effect, you can banish this card from your GY instead.",
                ct,
            );
            let r2 = gist.recipes.last().expect("Multi-Universe Effect 2");
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r2.step_start, r2.step_count),
                None,
                Some(r2.block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::Field)
                            && (s.flags_mask
                                & protection_bit(AuraProtectionKind::DestructionReplacement))
                                != 0
                    }),
                    "Multi-Universe Effect 2 must emit DestructionReplacement on {side:?} Field Zone, got {:?}",
                    aura.shields
                );
            }
        }
        // Negative controls for 22.1: Pennant of Revolution & Fire King Sanctuary remain Player-only
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Pennant of Revolution",
                "If another card(s) you control is destroyed by battle or card effect: You can add 1 \"Liberty at Last!\" from your Deck or GY to your hand. At the start of the Damage Step, if a Synchro Monster battles a monster: You can destroy your opponent's battling monster. If this card in the Spell & Trap Zone would be destroyed by a card effect, you can destroy 1 monster you control instead. You can only use each effect of \"Pennant of Revolution\" once per turn.",
                ct,
            );
            let rep_recipe = gist
                .recipes
                .iter()
                .find(|r| {
                    r.step_count > 0
                        && r.block_span != gist.recipes[0].block_span
                        && r.block_span != gist.recipes[1].block_span
                })
                .unwrap_or_else(|| gist.recipes.last().unwrap());
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (rep_recipe.step_start, rep_recipe.step_count),
                None,
                Some(rep_recipe.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::SpellTrapZone)
                        && (s.flags_mask
                            & protection_bit(AuraProtectionKind::DestructionReplacement))
                            != 0
                }) && aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "Pennant of Revolution must keep Player-only DestructionReplacement, got {:?}",
                aura.shields
            );
        }
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Fire King Sanctuary",
                "When this card is activated: You can place 1 \"Fire King Island\" from your Deck face-up in your Field Zone. Once per turn, if a card in your Field Zone would be destroyed by card effect, you can destroy 1 FIRE monster in your hand or face-up field instead. Once per turn, if your opponent Special Summons a monster(s), you can: Immediately after this effect resolves, Xyz Summon 1 FIRE Xyz Monster using only \"Fire King\" monsters you control. You can only activate 1 \"Fire King Sanctuary\" per turn.",
                ct,
            );
            let r2 = &gist.recipes[1];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r2.step_start, r2.step_count),
                None,
                Some(r2.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::Field)
                        && (s.flags_mask
                            & protection_bit(AuraProtectionKind::DestructionReplacement))
                            != 0
                }) && aura.shields.iter().all(|s| s.side == BoardSide::Player),
                "Fire King Sanctuary must keep Player-only Field Zone DestructionReplacement, got {:?}",
                aura.shields
            );
        }

        // 22.2 Madolche Fresh Sistart Effect 1 shields SpellTrapZone ONLY (no MonsterZone leak even when sub.queries has Monster from the leading While clause)
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::LINK;
            let (mut doc, gist, steps) = compile_with_gist(
                "Madolche Fresh Sistart",
                "2 \"Madolche\" monsters\nWhile this card points to a \"Madolche\" monster, \"Madolche\" Spells/Traps you control cannot be destroyed by card effects, also neither player can target them with card effects. If this card on the field would be destroyed by battle or card effect, you can shuffle 1 \"Madolche\" monster from your GY into the Deck instead.",
                ct,
            );
            // Simulate CardIndex NER populating queries for both the leading `While` condition
            // (`"Madolche" monster`) and the main clause (`"Madolche" Spells/Traps`).
            if let Some(Block::NumberedEffect { sentences, .. }) = doc
                .monster_blocks
                .iter_mut()
                .find(|b| matches!(b, Block::NumberedEffect { .. }))
            {
                if let Some(sub) = sentences
                    .first_mut()
                    .and_then(|s| s.resolution.sub_clauses.first_mut())
                {
                    sub.queries
                        .push(CardQuery::Category(CardCategoryFilter::Monster));
                    sub.queries
                        .push(CardQuery::Category(CardCategoryFilter::SpellOrTrap));
                }
            }
            let r1 = &gist.recipes[0];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::SpellTrapZone)
                        && (s.flags_mask & dest_and_target_mask) == dest_and_target_mask
                }),
                "Madolche Fresh Sistart Effect 1 must shield Player SpellTrapZone with DestructionImmune | TargetImmune, got {:?}",
                aura.shields
            );
            assert!(
                !aura
                    .shields
                    .iter()
                    .any(|s| s.zone() == Some(DuelZone::MonsterZone)),
                "Madolche Fresh Sistart Effect 1 must NOT shield MonsterZone, got {:?}",
                aura.shields
            );
        }

        // 22.3 Spellbound emits both TributeImmune and MaterialLock exclusively on Opponent MonsterZone
        {
            let ct = CardType::SPELL | CardType::QUICKPLAY;
            let (doc, gist, steps) = compile_with_gist(
                "Spellbound",
                "All face-up monsters your opponent currently controls cannot be Tributed, or used as material for a Fusion, Synchro, Xyz, or Link Summon, until the end of this turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }) && aura.shields.iter().all(|s| s.side == BoardSide::Opponent),
                "Spellbound must emit TributeImmune exclusively on Opponent MonsterZone (zero Player shields), got {:?}",
                aura.shields
            );
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }) && aura.locks.iter().all(|l| l.side == BoardSide::Opponent),
                "Spellbound must emit MaterialLock exclusively on Opponent MonsterZone, got {:?}",
                aura.locks
            );
        }

        // 22.4 The Sanctum of Parshath Effect 3 emits DestructionImmune | TargetImmune on BOTH Player and Opponent SpellTrapZone
        {
            let ct = CardType::SPELL | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "The Sanctum of Parshath",
                "This card's name becomes \"The Sanctuary in the Sky\" while on the field or in the GY. Fairy monsters on the field gain 300 ATK/DEF. Set Spells/Traps cannot be destroyed by card effects, also neither player can target them with card effects. Once per turn: You can target a total of 3 Fairy monsters and/or Counter Traps with different names in your GY; place them on top of your Deck in any order.",
                ct,
            );
            let r3 = &gist.recipes[2];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r3.step_start, r3.step_count),
                None,
                Some(r3.block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::SpellTrapZone)
                            && (s.flags_mask & dest_and_target_mask) == dest_and_target_mask
                    }),
                    "The Sanctum of Parshath Effect 3 must emit DestructionImmune | TargetImmune on {side:?} SpellTrapZone, got {:?}",
                    aura.shields
                );
            }
        }
        // Negative controls for 22.4: March of the Monarchs & Dark Magician the Dragon Knight remain Player-only
        for (name, ct, desc, expected_zone) in [
            (
                "March of the Monarchs",
                CardType::SPELL | CardType::CONTINUOUS,
                "Tribute Summoned monsters you control cannot be destroyed by card effects, also neither player can target them with card effects. You cannot Special Summon monsters from the Extra Deck.",
                DuelZone::MonsterZone,
            ),
            (
                "Dark Magician the Dragon Knight",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                "\"Dark Magician\" + 1 Dragon monster\nThis card's name becomes \"Dark Magician\" while on the field or in the GY. Your opponent cannot target Spells/Traps you control with card effects, also they cannot be destroyed by your opponent's card effects.",
                DuelZone::SpellTrapZone,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.shields.iter().all(|s| s.side == BoardSide::Player)
                    && aura.shields.iter().any(|s| {
                        s.side == BoardSide::Player
                            && s.zone() == Some(expected_zone)
                            && (s.flags_mask & dest_and_target_mask) == dest_and_target_mask
                    }),
                "{name} must keep Player-only {expected_zone:?} DestructionImmune | TargetImmune, got {:?}",
                aura.shields
            );
        }

        // 22.5 Dark Contract with the Eternal Darkness Effect 1 emits BOTH TargetImmune and TributeImmune on BOTH Monster Zones, zero leak into Effect 2
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Dark Contract with the Eternal Darkness",
                "While you have 2 \"D/D\" cards in your Pendulum Zones, your opponent cannot target monsters on the field with Spell/Trap effects, Tribute them for a Tribute Summon, nor use them as Materials for a Fusion, Synchro, or Xyz Summon. Once per turn, during your Standby Phase: Take 1000 damage.",
                ct,
            );
            let r1 = &gist.recipes[0];
            let r2 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            let target_and_tribute = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::TributeImmune);
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura1.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && (s.flags_mask & target_and_tribute) == target_and_tribute
                    }),
                    "Dark Contract with the Eternal Darkness Effect 1 must emit TargetImmune | TributeImmune on {side:?} MonsterZone, got {:?}",
                    aura1.shields
                );
            }
            let aura2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r2.step_start, r2.step_count),
                None,
                Some(r2.block_span),
            );
            assert!(
                aura2.shields.is_empty(),
                "Dark Contract with the Eternal Darkness Effect 2 must NOT leak Effect 1 shields, got {:?}",
                aura2.shields
            );
        }
        // Negative control for 22.5: Revealer of the Ice Barrier ("cannot Tribute Summon") must NOT emit TributeImmune
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Revealer of the Ice Barrier",
                "While you control another \"Ice Barrier\" monster, your opponent cannot Tribute Summon. You can only use each of the following effects of \"Revealer of the Ice Barrier\" once per turn. You can discard 1 card; Special Summon 1 \"Ice Barrier\" Tuner from your Deck, also you cannot Special Summon monsters for the rest of this turn, except WATER monsters. If you would discard, or send a card(s) from your hand to the GY, to activate an \"Ice Barrier\" monster's effect, you can banish this card from your GY instead of 1 of those cards.",
                ct,
            );
            let r1 = &gist.recipes[0];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                !aura1.shields.iter().any(|s| {
                    (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Revealer of the Ice Barrier Effect 1 must NOT emit TributeImmune for 'cannot Tribute Summon', got {:?}",
                aura1.shields
            );
        }
    }

    #[test]
    fn epic_5ao_iter6_ticket_21_invariants() {
        // 21.1 While-this-card floodgates are NOT suppressed by leading "While this card ..." self-refs
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Evilswarm Ophion",
                "2 Level 4 \"lswarm\" monsters\nWhile this card has Xyz Material, Level 5 or higher monsters cannot be Special Summoned. Once per turn: You can detach 1 Xyz Material from this card; add 1 \"Infestation\" Spell/Trap Card from your Deck to your hand.",
                ct,
            );
            assert!(
                gist.role_mask.contains(TacticalRoleTag::Floodgate),
                "Evilswarm Ophion must include Floodgate role, got {:?}",
                gist.role_mask
            );
            assert!(
                gist.recipes.len() >= 2,
                "Evilswarm Ophion must have both Continuous passive tab and Ignition tab, got {:?}",
                gist.recipes
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0
                    .locks
                    .iter()
                    .any(|l| l.kind == AuraFloodgateKind::SummonLock),
                "Evilswarm Ophion Tab 0 must emit SummonLock, got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Wizard Buster Destruction Sword",
                "You can target 1 \"Buster Blader\" you control; equip this monster from your hand or field to that monster. While this card is equipped to a monster, monsters in your opponent's GY cannot activate their effects. You can send this Equip Card to the GY, then target 1 \"Destruction Sword\" monster in your GY, except \"Wizard Buster Destruction Sword\"; add it to your hand.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 3,
                "Wizard Buster Destruction Sword must include Effect 2 passive tab, got {} recipes",
                gist.recipes.len()
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::GY
                }),
                "Wizard Buster Destruction Sword Effect 2 must emit Opponent GY ActivationLock, got {:?}",
                aura1.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Robot Buster Destruction Sword",
                "You can target 1 \"Buster Blader\" you control; equip this monster from your hand or field to that monster. While this card is equipped to a monster, Spell/Trap Cards that are already face-up on your opponent's side of the field cannot activate their effects. You can send this Equip Card to the GY; the monster that was equipped with this card gains 1000 ATK until the end of this turn.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 3,
                "Robot Buster Destruction Sword must include Effect 2 passive tab, got {} recipes",
                gist.recipes.len()
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::SpellTrapZone
                }),
                "Robot Buster Destruction Sword Effect 2 must emit Opponent SpellTrapZone ActivationLock, got {:?}",
                aura1.locks
            );
        }
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Armor Ninjitsu Art of Freezing",
                "When an opponent's monster declares an attack, if you control a \"Ninja\" monster: You can flip this card face-up; negate that attack and end the Battle Phase. While this card is face-up on the field and you control a \"Ninja\" monster, monsters your opponent controls cannot change their battle positions.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 2,
                "Armor Ninjitsu Art of Freezing must include Effect 2 passive tab, got {} recipes",
                gist.recipes.len()
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.side == BoardSide::Opponent && l.zone == DuelZone::MonsterZone
                }),
                "Armor Ninjitsu Art of Freezing Effect 2 must emit Opponent MonsterZone floodgate, got {:?}",
                aura1.locks
            );
        }

        // 21.2 Stolen-monster activation/attack locks & Extra Deck SummonLock vs ActivationLock
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Jinzo - Layered",
                "2 Level 6 monsters\nYou can detach 1 material from this card, then target 1 face-up monster your opponent controls; take control of it until the End Phase, but it cannot activate its effects or declare an attack. If a Trap is on the field: You can Tribute 1 monster, and if you do, destroy 1 face-up card on the field. You can only use each effect of \"Jinzo - Layered\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura0.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Jinzo - Layered Tab 0 must emit Player SingleCard self ActivationLock + AttackLock (zero Opponent locks), got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Aiwass, the Magistus Spell Spirit",
                "1 \"Magistus\" monster + 1 Spellcaster monster\nWhile this card is an Equip Card, the equipped monster gains 1000 ATK/DEF. During the Main Phase (Quick Effect): You can target 1 other face-up monster on the field; equip this card you control to it. If this card was equipped to an opponent's monster by this effect, take control of the equipped monster, also it cannot activate its effects. You can only use this effect of \"Aiwass, the Magistus Spell Spirit\" once per turn.",
                ct,
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura1.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Aiwass Tab 1 must emit Player SingleCard self ActivationLock (zero Opponent locks), got {:?}",
                aura1.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Mad Hacker",
                "If a monster(s) is Special Summoned to your opponent's field (except during the Damage Step): You can Special Summon this card from your hand. During the End Phase: You can banish this card you control; take control of 1 monster your opponent controls with the lowest ATK (your choice, if tied), but while it is face-up on your field, it cannot activate its effects also you cannot Special Summon monsters from the Extra Deck, except Link Monsters. You can only use each effect of \"Mad Hacker\" once per turn.",
                ct,
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::ExtraDeck
                        && l.scope == AuraScope::EntireZone
                        && l.is_self_lock
                }) && !aura1.locks.iter().any(|l| {
                    l.zone == DuelZone::ExtraDeck && l.kind == AuraFloodgateKind::ActivationLock
                }),
                "Mad Hacker Tab 1 must emit ExtraDeck EntireZone SummonLock (NOT ActivationLock), got {:?}",
                aura1.locks
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }),
                "Mad Hacker Tab 1 must also emit Player MonsterZone SingleCard ActivationLock, got {:?}",
                aura1.locks
            );
        }

        // 21.3 Block::SummonCondition & Block::InherentSummon duration_expiry
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Ice Ryzeal",
                "You can Special Summon this card (from your hand) by sending 1 card from your hand or field to the GY. If Summoned this way, you cannot Special Summon from the Extra Deck for the rest of this turn, except Rank 4 Xyz Monsters. You can only Special Summon \"Ice Ryzeal\" once per turn this way. If this card is Normal Summoned: You can Special Summon 1 \"Ryzeal\" monster from your Deck, except \"Ice Ryzeal\". You can only use this effect of \"Ice Ryzeal\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::ExtraDeck
                        && l.is_self_lock
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Ice Ryzeal Tab 0 must stamp EndOfCurrentTurn on ExtraDeck SummonLock, got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Evil HERO Toxic Bubble",
                "You can Special Summon this card (from your hand), but you cannot Special Summon for the rest of this turn, except \"HERO\" monsters. You can only Special Summon \"Evil HERO Toxic Bubble\" once per turn this way. If this card is Special Summoned, and you control a Fusion Monster that must be Special Summoned with \"Dark Fusion\": You can draw 2 cards. You can only use this effect of \"Evil HERO Toxic Bubble\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.is_self_lock
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Evil HERO Toxic Bubble Tab 0 must stamp EndOfCurrentTurn on MonsterZone SummonLock, got {:?}",
                aura0.locks
            );
        }

        // 21.4 Viper's Grudge Effect 1 keeps BOTH AttackLock and ActivationLock on Player MonsterZone
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Viper's Grudge",
                "Non-Reptile monsters you control cannot attack, also you cannot activate their effects. You can only use each of the following effects of \"Viper's Grudge\" once per turn. If a face-up Reptile monster(s) you control is destroyed by battle or sent to the GY: You can Special Summon 1 Level 4 or lower Reptile monster from your Deck. If this card is destroyed in the Spell & Trap Zone: You can return all your banished Reptile monsters to your GY.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.is_self_lock
                }) && aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.is_self_lock
                }),
                "Viper's Grudge Tab 0 must emit BOTH AttackLock and ActivationLock on Player MonsterZone, got {:?}",
                aura0.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter6_ticket_20_invariants() {
        // 20.1 Archlord Kristya Tab 3 emits GY -> Deck redirect with zero leak on Tabs 0, 1, 2
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Archlord Kristya",
                "If you have exactly 4 Fairy monsters in your GY, you can Special Summon this card (from your hand). If Summoned this way: Target 1 Fairy monster in your GY; add that target to your hand. Neither player can Special Summon monsters. If this face-up card would be sent from the field to the GY, place it on top of the Deck, instead.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 4,
                "Archlord Kristya must have 4 recipe tabs, got {}",
                gist.recipes.len()
            );
            for tab_idx in 0..3 {
                let r = &gist.recipes[tab_idx];
                let aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (r.step_start, r.step_count),
                    None,
                    Some(r.block_span),
                );
                assert!(
                    aura.redirects.is_empty(),
                    "Archlord Kristya Tab {tab_idx} must NOT leak Deck redirect, got {:?}",
                    aura.redirects
                );
            }
            let r3 = &gist.recipes[3];
            let aura3 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r3.step_start, r3.step_count),
                None,
                Some(r3.block_span),
            );
            assert!(
                aura3.redirects.len() == 1
                    && aura3.redirects[0].side == BoardSide::Player
                    && aura3.redirects[0].dest == AuraRedirectDest::Deck,
                "Archlord Kristya Tab 3 must emit Player-only GY -> Deck redirect, got {:?}",
                aura3.redirects
            );
        }

        // 20.2 Destiny HERO - Departed Tab 2 & Tab 3 both emit Player-only GY -> Banished redirect with zero leak on Tab 0
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Destiny HERO - Departed",
                "During your Standby Phase, if this card is in your Graveyard: Special Summon it in face-up Attack Position to your opponent's side of the field. If this card is destroyed by battle, banish it instead of sending it to the Graveyard. If a card effect would send this card to the Graveyard from the hand or Deck, banish it instead.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 3,
                "Destiny HERO - Departed must have 3 recipe tabs, got {}",
                gist.recipes.len()
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.redirects.is_empty(),
                "Destiny HERO - Departed Tab 0 must NOT leak Banished redirect, got {:?}",
                aura0.redirects
            );
            for tab_idx in [1usize, 2usize] {
                let r = &gist.recipes[tab_idx];
                let aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (r.step_start, r.step_count),
                    None,
                    Some(r.block_span),
                );
                assert!(
                    aura.redirects.len() == 1
                        && aura.redirects[0].side == BoardSide::Player
                        && aura.redirects[0].dest == AuraRedirectDest::Banished,
                    "Destiny HERO - Departed Tab {tab_idx} must emit Player-only GY -> Banished redirect, got {:?}",
                    aura.redirects
                );
            }
        }

        // Bilateral floodgate negative controls for Iter 7 Ticket 5ao.26: Macro Cosmos, Dimension Shifter,
        // Kashtira Arise-Heart, and Stellarknight Constellar Diamond MUST remain bilateral [Player, Opponent].
        for (name, ct, desc, recipe_idx) in [
            (
                "Macro Cosmos",
                CardType::TRAP | CardType::CONTINUOUS,
                "When this card is activated: You can Special Summon 1 \"Helios - The Primordial Sun\" from your hand or Deck. While this card is face-up on the field, any card sent to the GY is banished instead.",
                1usize,
            ),
            (
                "Dimension Shifter",
                CardType::MONSTER | CardType::EFFECT,
                "If you have no cards in your GY (Quick Effect): You can send this card from your hand to the GY; until the end of the next turn, any card sent to the GY is banished instead.",
                0usize,
            ),
            (
                "Kashtira Arise-Heart",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "3 Level 7 monsters\nOnce per turn, you can also Xyz Summon \"Kashtira Arise-Heart\" by using 1 \"Kashtira\" monster you control, if an effect of \"Kashtira Shangri-Ira\" was successfully activated this turn. (Transfer its materials to this card.) Any card sent to the GY is banished instead. Once per Chain, each time a card(s) is banished: Attach 1 banished card to this card as material. Once per turn (Quick Effect): You can detach 3 materials from this card, then target 1 card on the field; banish it face-down.",
                1usize,
            ),
            (
                "Stellarknight Constellar Diamond",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                "3+ Level 5 LIGHT monsters\nDuring your Main Phase 2, you can also Xyz Summon this card by using a \"tellarknight\" Xyz Monster you control as material, except \"Stellarknight Constellar Diamond\". (Transfer its materials to this card.) While this card has material, neither player can send cards from the Deck to the GY, and any card that returns from the GY to the hand is banished instead. When an opponent's DARK monster's effect is activated (Quick Effect): You can detach 1 material from this card; negate that activation, and if you do, destroy it.",
                1usize,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let r = &gist.recipes[recipe_idx];
            let aura = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r.step_start, r.step_count),
                None,
                Some(r.block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura.redirects
                        .iter()
                        .any(|rd| rd.side == side && rd.dest == AuraRedirectDest::Banished),
                    "Bilateral floodgate {name} must preserve {side:?} Banished redirect, got {:?}",
                    aura.redirects
                );
            }
        }

        // Negative controls for 20.2: cost substitutions, destruction replacements, activated triggers, and GY-to-hand redirects must emit ZERO GY-redirect auras
        let negative_controls: [(&str, CardType, &str); 8] = [
            (
                "Daruma Dropper",
                CardType::MONSTER | CardType::EFFECT,
                "(Quick Effect): You can detach 1 material from a monster you control, then target 1 face-up monster your opponent controls; change its ATK to 0 until the end of this turn. If an Xyz Monster you control would activate an effect by detaching material(s), except the turn this card was sent to the GY, you can banish this card from your GY instead of 1 of those materials. You can only use each effect of \"Daruma Dropper\" once per turn.",
            ),
            (
                "Revealer of the Ice Barrier",
                CardType::MONSTER | CardType::EFFECT,
                "While you control another \"Ice Barrier\" monster, your opponent cannot Tribute Summon. You can only use each of the following effects of \"Revealer of the Ice Barrier\" once per turn. You can discard 1 card; Special Summon 1 \"Ice Barrier\" Tuner from your Deck, also you cannot Special Summon monsters for the rest of this turn, except WATER monsters. If you would discard, or send a card(s) from your hand to the GY, to activate an \"Ice Barrier\" monster's effect, you can banish this card from your GY instead of 1 of those cards.",
            ),
            (
                "Ursarctic Departure",
                CardType::SPELL,
                "Discard 1 card; add 2 \"Ursarctic\" monsters from your Deck to your hand. If you would Tribute a monster(s) to activate an \"Ursarctic\" monster's effect, except the turn this card was sent to the GY, you can banish this card from your GY instead. You can only use each effect of \"Ursarctic Departure\" once per turn.",
            ),
            (
                "Palace of the Elemental Lords",
                CardType::SPELL | CardType::FIELD,
                "All monsters you control gain ATK/DEF equal to the number of different Attributes in your GY x 200. Once per turn: You can add 1 \"Elementsaber\" monster from your Deck to your hand, but skip the Battle Phase of your next turn (even if this card leaves the field). Once per turn, if an \"Elementsaber\" monster in your hand or field would send a card(s) from the hand to the GY to activate an effect, you can send that many \"Elementsaber\" monster(s) from your Deck to the GY, instead.",
            ),
            (
                "Decisive Battle of Golgonda",
                CardType::SPELL | CardType::CONTINUOUS,
                "This card's name becomes \"Great Sand Sea - Gold Golgonda\" while on the field or in the GY. Once per turn, if a card(s) you control would be destroyed by battle or card effect, you can send 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck to the GY, instead. During the End Phase, if you have \"Fallen of Albaz\" on your field or in your GY: You can Special Summon 1 \"Springans\" monster from your hand or Deck. You can only use this effect of \"Decisive Battle of Golgonda\" once per turn.",
            ),
            (
                "Code Generator",
                CardType::MONSTER | CardType::EFFECT,
                "If a Cyberse monster you control would be used as Link Material for a \"Code Talker\" monster, this card in your hand can also be used as material. If this card is sent from the hand or field to the GY as material for the Link Summon of a \"Code Talker\" monster: You can send 1 Cyberse monster with 1200 or less ATK from your Deck to the GY, or, if this card on the field was used as material, you can add that card to your hand instead. You can only use each effect of \"Code Generator\" once per turn.",
            ),
            (
                "Cyberse Code Magician",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                "You can Ritual Summon this card with \"Cynet Ritual\". If a Link Monster you control would be used as Link Material for a Cyberse monster, this card in your hand can also be used as material. If this card is sent from the hand or field to the GY: You can send 1 Cyberse monster from your Deck to the GY, or if this Ritual Summoned card was sent to the GY, you can Special Summon that monster instead, also in either case, you cannot Special Summon for the rest of this turn, except Cyberse monsters. You can only use each effect of \"Cyberse Code Magician\" once per turn.",
            ),
            (
                "Blizzard",
                CardType::SPELL | CardType::QUICKPLAY,
                "Target 1 face-up Spell your opponent controls; this turn, negate the activated effects of that Spell and all Spells on the field with that same original name. If the targeted card would be sent to the opponent's GY this turn, it is added to their hand instead. You can only activate 1 \"Blizzard\" per turn.",
            ),
        ];
        for (name, ct, desc) in negative_controls {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.redirects.is_empty(),
                "Negative control {name} must emit ZERO GY-redirect auras, got {:?}",
                aura.redirects
            );
        }
    }

    #[test]
    fn epic_5ao_iter6_ticket_23_invariants() {
        // 23.1 Tour Guide From the Underworld & Raidraptor - Wise Strix emit Player SingleCard self MaterialLock (zero Opponent locks)
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Tour Guide From the Underworld",
                "When this card is Normal Summoned: You can Special Summon 1 Level 3 Fiend monster from your hand or Deck, but negate its effects, also it cannot be used as Synchro Material.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura0.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Tour Guide From the Underworld must emit Player SingleCard self MaterialLock with zero Opponent locks, got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Raidraptor - Wise Strix",
                "2 DARK Winged Beast monsters\nIf this card is Link Summoned: You can Special Summon 1 Level 4 DARK Winged Beast monster from your Deck in Defense Position, but negate its effects, also it cannot be used as Link Material. If your \"Raidraptor\" Xyz Monster's effect is activated: Set 1 \"Rank-Up-Magic\" Spell directly from your Deck, and if it is a Quick-Play Spell, it can be activated this turn. You can only use each effect of \"Raidraptor - Wise Strix\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                }) && !aura0.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Raidraptor - Wise Strix Effect 1 must emit Player SingleCard self MaterialLock with zero Opponent locks, got {:?}",
                aura0.locks
            );
        }

        // Negative controls for 23.1 & 23.3: Gnomaterial, CONTAIN!, Stare of the Snake Hair, Springans Blast! keep Opponent side
        for (name, ct, desc, expected_kind) in [
            (
                "Gnomaterial",
                CardType::MONSTER | CardType::EFFECT,
                "If your opponent Special Summons a monster(s) while you control no cards: You can discard this card, then target 1 face-up monster your opponent controls; this turn, that monster cannot be Tributed, or used as material for a Fusion, Synchro, Xyz, or Link Summon. You can only use this effect of \"Gnomaterial\" once per turn.",
                AuraFloodgateKind::MaterialLock,
            ),
            (
                "CONTAIN!",
                CardType::TRAP,
                "(This card is always treated as a \"Rescue-ACE\" card.)\nIf you control a \"Rescue-ACE\" monster: Target 1 Effect Monster your opponent controls; this turn, that Effect Monster cannot attack, also its effects are negated. If you control \"Rescue-ACE Hydrant\" at resolution of this effect, that monster also cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon this turn.",
                AuraFloodgateKind::MaterialLock,
            ),
            (
                "Stare of the Snake Hair",
                CardType::MONSTER | CardType::EFFECT,
                "You can discard this card; add 1 \"Call of the Haunted\" or 1 Spell/Trap that mentions it from your Deck to your hand. If this card is Special Summoned: You can target 1 Attack Position monster your opponent controls; that face-up monster cannot attack, its effects are negated, also it cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon. You can only use each effect of \"Stare of the Snake Hair\" once per turn.",
                AuraFloodgateKind::MaterialLock,
            ),
            (
                "Springans Blast!",
                CardType::TRAP,
                "If you control a \"Springans\" monster: Choose 1 opponent's Main Monster Zone; if a monster is face-up in that zone, during this turn, it cannot attack directly, also its effects are negated. If no monster is in that zone, it cannot be used this turn. If you control a Fusion Monster that lists \"Fallen of Albaz\" as material, you can choose 2 zones instead. You can only activate 1 \"Springans Blast!\" per turn.",
                AuraFloodgateKind::AttackLock,
            ),
        ] {
            let (doc, gist, steps) = compile_with_gist(name, desc, ct);
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 0));
            assert!(
                aura.locks.iter().any(|l| {
                    l.kind == expected_kind
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Negative control {name} must preserve Opponent MonsterZone {expected_kind:?}, got {:?}",
                aura.locks
            );
        }

        // 23.2 Gimmick Puppet Gigantes Doll Effect 1: ExtraDeck gets SummonLock (NOT AttackLock), MonsterZone gets AttackLock
        {
            let ct = CardType::MONSTER | CardType::XYZ | CardType::EFFECT;
            let (mut doc, gist, steps) = compile_with_gist(
                "Gimmick Puppet Gigantes Doll",
                "2 Level 4 \"Gimmick Puppet\" monsters\nYou can detach 2 materials from this card, then target up to 2 monsters your opponent controls; gain control of them until the End Phase, also for the rest of this turn you cannot Special Summon monsters, except \"Gimmick Puppet\" monsters, nor declare an attack, except with Xyz Monsters. You can Tribute this card; all monsters you currently control become Level 8 until the end of this turn. You can only use each effect of \"Gimmick Puppet Gigantes Doll\" once per turn.",
                ct,
            );
            // Also simulate CardIndex NER populating ExtraDeckMonster (`Xyz Monsters`) query on sub-clause 1
            if let Some(Block::NumberedEffect { sentences, .. }) = doc
                .monster_blocks
                .iter_mut()
                .find(|b| matches!(b, Block::NumberedEffect { .. }))
            {
                if let Some(sub) = sentences
                    .first_mut()
                    .and_then(|s| s.resolution.sub_clauses.get_mut(1))
                {
                    sub.queries
                        .push(CardQuery::Category(CardCategoryFilter::XyzMonster));
                }
            }
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::SummonLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::ExtraDeck
                        && l.scope == AuraScope::EntireZone
                        && l.is_self_lock
                }) && !aura0.locks.iter().any(|l| {
                    l.zone == DuelZone::ExtraDeck && l.kind == AuraFloodgateKind::AttackLock
                }),
                "Gimmick Puppet Gigantes Doll Effect 1 must emit ExtraDeck EntireZone SummonLock (NEVER AttackLock), got {:?}",
                aura0.locks
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::AttackLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.is_self_lock
                }),
                "Gimmick Puppet Gigantes Doll Effect 1 must also emit Player MonsterZone AttackLock, got {:?}",
                aura0.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter7_ticket_24_invariants() {
        // 24.1 Madolche Fresh Sistart Effect 2: DestructionReplacement only (SingleCard on EMZ/MZ), ZERO GY->Deck redirects
        let ct = CardType::MONSTER | CardType::EFFECT | CardType::LINK;
        let (doc, gist, steps) = compile_with_gist(
            "Madolche Fresh Sistart",
            "2 \"Madolche\" monsters\nWhile this card points to a \"Madolche\" monster, \"Madolche\" Spells/Traps you control cannot be destroyed by card effects, also neither player can target them with card effects. If this card on the field would be destroyed by battle or card effect, you can shuffle 1 \"Madolche\" monster from your GY into the Deck instead.",
            ct,
        );
        assert!(
            gist.recipes.len() >= 2,
            "Madolche Fresh Sistart must have 2 recipes, got {}",
            gist.recipes.len()
        );
        let r2 = &gist.recipes[1];
        let aura2 = extract_board_aura_state_for_effect(
            Some(&doc),
            Some(&gist),
            &steps,
            Some(ct),
            (r2.step_start, r2.step_count),
            None,
            Some(r2.block_span),
        );
        assert!(
            aura2.shields.iter().any(|s| {
                s.side == BoardSide::Player
                    && s.zone() == Some(DuelZone::MonsterZone)
                    && s.scope == AuraScope::SingleCard
                    && (s.flags_mask
                        & protection_bit(AuraProtectionKind::DestructionReplacement))
                        != 0
            }),
            "Madolche Fresh Sistart Effect 2 must emit SingleCard DestructionReplacement shield, got {:?}",
            aura2.shields
        );
        assert!(
            aura2.redirects.is_empty(),
            "Madolche Fresh Sistart Effect 2 must emit ZERO GY-redirect auras, got {:?}",
            aura2.redirects
        );
    }

    #[test]
    fn epic_5ao_iter7_ticket_25_invariants() {
        // 25.1 Link-summoned anaphoric MMZ anchor: Raidraptor - Wise Strix & Dragunity Knight - Romulus
        // must anchor MaterialLock on MMZ (`on_emz == false`), while Bujinki Ahashima keeps `on_emz == true`.
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Raidraptor - Wise Strix",
                "2 DARK Winged Beast monsters\nIf this card is Link Summoned: You can Special Summon 1 Level 4 DARK Winged Beast monster from your Deck in Defense Position, but negate its effects, also it cannot be used as Link Material. If your \"Raidraptor\" Xyz Monster's effect is activated: Set 1 \"Rank-Up-Magic\" Spell directly from your Deck, and if it is a Quick-Play Spell, it can be activated this turn. You can only use each effect of \"Raidraptor - Wise Strix\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && !l.on_emz
                }),
                "Raidraptor - Wise Strix Effect 1 must anchor MaterialLock on MMZ (on_emz == false), got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Dragunity Knight - Romulus",
                "2 Dragon and/or Winged Beast monsters, except Tokens\nIf this card is Link Summoned: You can add 1 \"Dragunity\" Spell/Trap or 1 \"Dragon Ravine\" from your Deck to your hand. If a Dragon monster(s) is Special Summoned from the Extra Deck to a zone this card points to (except during the Damage Step): You can Special Summon 1 Dragon or Winged Beast monster from your hand in Defense Position, but for the rest of this turn, its effects (if any) are negated and it cannot be used as Link Material. You can only use each effect of \"Dragunity Knight - Romulus\" once per turn.",
                ct,
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && !l.on_emz
                }),
                "Dragunity Knight - Romulus Effect 2 must anchor MaterialLock on MMZ (on_emz == false), got {:?}",
                aura1.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Bujinki Ahashima",
                "2 monsters with the same Level\nCannot be used as Link Material. You can only use each of the following effects of \"Bujinki Ahashima\" once per turn.\n● If this card is Link Summoned: You can Special Summon 2 monsters with the same Level, 1 from your hand and 1 from your GY, but negate their effects, and immediately after this effect resolves, Xyz Summon 1 Xyz Monster using those 2 monsters only.\n● If an Xyz Monster this card points to activates an effect by detaching material(s) (except during the Damage Step): You can target 1 Spell/Trap your opponent controls; destroy it.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.on_emz
                }),
                "Bujinki Ahashima Tab 0 must preserve EMZ anchor (on_emz == true), got {:?}",
                aura0.locks
            );
        }

        // 25.2 Mystic Mine coordinated lock: BOTH ActivationLock + AttackLock on BOTH sides with EntireZone scope
        {
            let ct = CardType::SPELL | CardType::FIELD;
            let (doc, gist, steps) = compile_with_gist(
                "Mystic Mine",
                "If your opponent controls more monsters than you do, your opponent cannot activate monster effects or declare an attack. If you control more monsters than your opponent does, you cannot activate monster effects or declare an attack. Once per turn, during the End Phase, if both players control the same number of monsters: Destroy this card.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            for side in [BoardSide::Player, BoardSide::Opponent] {
                for expected_kind in [
                    AuraFloodgateKind::ActivationLock,
                    AuraFloodgateKind::AttackLock,
                ] {
                    assert!(
                        aura0.locks.iter().any(|l| {
                            l.kind == expected_kind
                                && l.side == side
                                && l.zone == DuelZone::MonsterZone
                                && l.scope == AuraScope::EntireZone
                        }),
                        "Mystic Mine Tab 0 must emit EntireZone {expected_kind:?} on {side:?} MonsterZone, got {:?}",
                        aura0.locks
                    );
                }
            }
        }

        // 25.3 Crackdown Tab 1 emits BOTH SingleCard ActivationLock & AttackLock on Player MMZ;
        // Crystron Halqifibrax Tab 0 emits temporary SingleCard ActivationLock on Player MMZ (on_emz == false)
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Crackdown",
                "Activate by targeting 1 face-up monster your opponent controls; take control of that monster. While you control that monster, it cannot attack or activate effects. When that monster leaves the field, destroy this card.",
                ct,
            );
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            for expected_kind in [
                AuraFloodgateKind::ActivationLock,
                AuraFloodgateKind::AttackLock,
            ] {
                assert!(
                    aura1.locks.iter().any(|l| {
                        l.kind == expected_kind
                            && l.side == BoardSide::Player
                            && l.zone == DuelZone::MonsterZone
                            && l.scope == AuraScope::SingleCard
                            && !l.on_emz
                    }),
                    "Crackdown Tab 1 must emit SingleCard {expected_kind:?} on Player MMZ, got {:?}",
                    aura1.locks
                );
            }
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Crystron Halqifibrax",
                "2 monsters, including a Tuner\nIf this card is Link Summoned: You can Special Summon 1 Level 3 or lower Tuner from your hand or Deck in Defense Position, but it cannot activate its effects this turn. During your opponent's Main Phase or Battle Phase (Quick Effect): You can banish this card you control; Special Summon 1 Tuner Synchro Monster from your Extra Deck. (This is treated as a Synchro Summon.) You can only use each effect of \"Crystron Halqifibrax\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::ActivationLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.is_self_lock
                        && !l.on_emz
                        && l.duration_expiry == Some(DurationExpirySpec::EndOfCurrentTurn)
                }),
                "Crystron Halqifibrax Tab 0 must emit temporary SingleCard ActivationLock on Player MMZ (on_emz == false), got {:?}",
                aura0.locks
            );
        }
    }

    #[test]
    fn epic_5ao_iter7_ticket_27_invariants() {
        // 27.1 Overburst Dragon Effect 1 anchors MaterialLock on MMZ (on_emz == false),
        // while Platinum Gadget Tab 0 preserves EMZ anchor (on_emz == true).
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Overburst Dragon",
                "2 \"Rokket\" monsters\nYou can target 1 other Link Monster you control; Special Summon 1 \"Rokket\" monster from your hand to your zone that target points to, but the monster Summoned by this effect cannot be used as Link Material, also destroy it during the End Phase. You can only use this effect of \"Overburst Dragon\" once per turn. When this card is destroyed by battle and sent to the GY: You can target 1 \"Rokket\" monster in your GY; add it to your hand.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && !l.on_emz
                }),
                "Overburst Dragon Effect 1 must anchor MaterialLock on MMZ (on_emz == false), got {:?}",
                aura0.locks
            );
        }
        {
            let ct = CardType::MONSTER | CardType::LINK | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Platinum Gadget",
                "2 Machine monsters\nCannot be used as Link Material the turn it is Link Summoned. During your Main Phase: You can Special Summon 1 Level 4 or lower Machine monster from your hand to your zone this card points to. If this card is destroyed by battle or card effect: You can Special Summon 1 Level 4 \"Gadget\" monster from your Deck. You can only use each effect of \"Platinum Gadget\" once per turn.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                        && l.on_emz
                }),
                "Platinum Gadget Tab 0 must keep EMZ anchor (on_emz == true), got {:?}",
                aura0.locks
            );
        }

        // 27.2 Eldlich the Mad Golden Lord Effect 3 emits BOTH ActivationLock and AttackLock on Player MMZ (SingleCard)
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Eldlich the Mad Golden Lord",
                "1 \"Eldlich\" monster + 1 Level 5 or higher Zombie monster\nThis card's name becomes \"Eldlich the Golden Lord\" while on the field. Cannot be destroyed by battle or card effects. You can Tribute 1 Zombie monster, then target 1 face-up monster your opponent controls; take control of it, but it cannot attack or activate its effects this turn. You can only use this effect of \"Eldlich the Mad Golden Lord\" once per turn.",
                ct,
            );
            let eff3 = gist.recipes.last().expect("Eldlich Effect 3");
            let aura3 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (eff3.step_start, eff3.step_count),
                None,
                Some(eff3.block_span),
            );
            for expected_kind in [
                AuraFloodgateKind::ActivationLock,
                AuraFloodgateKind::AttackLock,
            ] {
                assert!(
                    aura3.locks.iter().any(|l| {
                        l.kind == expected_kind
                            && l.side == BoardSide::Player
                            && l.zone == DuelZone::MonsterZone
                            && l.scope == AuraScope::SingleCard
                            && l.is_self_lock
                            && !l.on_emz
                    }),
                    "Eldlich Effect 3 must emit Player SingleCard {expected_kind:?}, got {:?}",
                    aura3.locks
                );
            }
            assert!(
                !aura3.locks.iter().any(|l| l.side == BoardSide::Opponent),
                "Eldlich Effect 3 must NOT emit Opponent locks, got {:?}",
                aura3.locks
            );
        }

        // 27.3 Continuous Equip negate zone & side: Grief Tablet Eff 1, Living Fossil Eff 2, Axe of Fools Eff 1
        // must narrow Negate step to MonsterZone with Monster item_class, MonsterEffect scope, and SelfControl.
        for (name, desc) in [
            (
                "Grief Tablet",
                "(This card is always treated as a \"Wedju\" card.)\nThe equipped monster cannot attack or be Tributed, also its effects are negated. Once per turn, if you control the equipped monster: You can add 1 \"Wedju\" card from your Deck to your hand, except \"Grief Tablet\". If this card is sent to the GY because the equipped monster is destroyed: You can inflict 500 damage to your opponent. You can only activate 1 \"Grief Tablet\" per turn.",
            ),
            (
                "Living Fossil",
                "Activate this card by targeting 1 Level 4 or lower monster in your GY; Special Summon it and equip it with this card, but banish it when it leaves the field (even if this card leaves the field). When this card leaves the field, banish the equipped monster. The equipped monster loses 1000 ATK/DEF, also its effects are negated. You can only activate 1 \"Living Fossil\" per turn.",
            ),
            (
                "Axe of Fools",
                "The equipped monster gains 1000 ATK, also its effects are negated. Once per turn, during your Standby Phase: Inflict 500 damage to the controller of the equipped monster.",
            ),
        ] {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (_doc, _gist, steps) = compile_with_gist(name, desc, ct);
            let neg_step = steps
                .iter()
                .find(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} must emit an ActionKind::Negate step"));
            assert_eq!(
                neg_step.from_zones,
                vec![DuelZone::MonsterZone],
                "{name} continuous equip Negate step must narrow from_zones to [MonsterZone], got {:?}",
                neg_step.from_zones
            );
            assert_eq!(
                neg_step.item_class,
                AffectedItemClass::Monster,
                "{name} continuous equip Negate step must have item_class == Monster"
            );
            assert_eq!(
                neg_step.negate_scope,
                NegateScope::MonsterEffect,
                "{name} continuous equip Negate step must have negate_scope == MonsterEffect"
            );
            assert_eq!(
                neg_step.from_controller,
                TargetController::SelfControl,
                "{name} continuous equip Negate step must resolve on SelfControl, got {:?}",
                neg_step.from_controller
            );
        }
    }

    #[test]
    fn epic_5ao_iter8_ticket_29_invariants() {
        // 29.1 Eater of Millions: dedicated passive tab for TributeImmune + MaterialLock (SingleCard, Player MZ), zero leak onto other tabs
        {
            let ct = CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON;
            let (doc, gist, steps) = compile_with_gist(
                "Eater of Millions",
                "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by banishing 5 or more cards from your hand, field, and/or Extra Deck, face-down. Gains 100 ATK/DEF for each face-down banished card. Cannot be Tributed, nor used as material for a Fusion, Synchro, or Xyz Summon. Once per turn, at the start of the Damage Step, if this card battles an opponent's monster: You can banish that opponent's monster, face-down.",
                ct,
            );
            let mut found_prot_tab = None;
            for (idx, r) in gist.recipes.iter().enumerate() {
                let aura = extract_board_aura_state_for_effect(
                    Some(&doc),
                    Some(&gist),
                    &steps,
                    Some(ct),
                    (r.step_start, r.step_count),
                    None,
                    Some(r.block_span),
                );
                let has_trib = aura.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                });
                let has_mat = aura.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                });
                if has_trib && has_mat {
                    assert!(
                        found_prot_tab.is_none(),
                        "Eater of Millions Tribute+Material immunity leaked into multiple tabs"
                    );
                    found_prot_tab = Some(idx);
                } else {
                    assert!(
                        !has_trib && !has_mat,
                        "Eater of Millions tab {idx} leaked partial Tribute/Material immunity: shields={:?}, locks={:?}",
                        aura.shields,
                        aura.locks
                    );
                }
            }
            assert!(
                found_prot_tab.is_some(),
                "Eater of Millions must expose a dedicated passive tab for TributeImmune + MaterialLock; recipes={:?}",
                gist.recipes.iter().map(|r| &r.summary).collect::<Vec<_>>()
            );
        }

        // 29.2 Fallin' Cheatah: Sentence 1 has its own passive tab (Player SingleCard TributeImmune + MaterialLock);
        // Sentence 2 routes BOTH TributeImmune AND MaterialLock onto Opponent MZ (zero Player TributeImmune).
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Fallin' Cheatah",
                "Cannot be Tributed, nor used as material for a Fusion, Synchro, Xyz, or Link Summon, while face-up on the field. If a monster(s) is Special Summoned to your opponent's field, while this card is in your Monster Zone: Target 1 of them; give control of this card to that monster's controller, also that monster cannot be Tributed nor used as material for a Fusion, Synchro, Xyz or Link Summon while this monster is face-up on the field.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 2,
                "Fallin' Cheatah must have separate tabs for Sentence 1 (passive) and Sentence 2 (trigger), got {} recipes",
                gist.recipes.len()
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Fallin' Cheatah Tab 0 must emit Player SingleCard TributeImmune, got {:?}",
                aura0.shields
            );
            assert!(
                aura0.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Player
                        && l.zone == DuelZone::MonsterZone
                        && l.scope == AuraScope::SingleCard
                }),
                "Fallin' Cheatah Tab 0 must emit Player SingleCard MaterialLock, got {:?}",
                aura0.locks
            );

            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Fallin' Cheatah Tab 1 must emit Opponent MonsterZone TributeImmune, got {:?}",
                aura1.shields
            );
            assert!(
                !aura1.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && (s.flags_mask & protection_bit(AuraProtectionKind::TributeImmune)) != 0
                }),
                "Fallin' Cheatah Tab 1 must NOT misroute TributeImmune to Player MZ, got {:?}",
                aura1.shields
            );
            assert!(
                aura1.locks.iter().any(|l| {
                    l.kind == AuraFloodgateKind::MaterialLock
                        && l.side == BoardSide::Opponent
                        && l.zone == DuelZone::MonsterZone
                }),
                "Fallin' Cheatah Tab 1 must emit Opponent MonsterZone MaterialLock, got {:?}",
                aura1.locks
            );
        }

        // 29.3 Dark Contract with the Eternal Darkness: Eff 1 emits TargetImmune + TributeImmune + MaterialLock
        // on BOTH Monster Zones (MultiCardGroup, is_self_lock == false), with zero leak on Eff 2.
        {
            let ct = CardType::TRAP | CardType::CONTINUOUS;
            let (doc, gist, steps) = compile_with_gist(
                "Dark Contract with the Eternal Darkness",
                "While you have 2 \"D/D\" cards in your Pendulum Zones, your opponent cannot target monsters on the field with Spell/Trap effects, Tribute them for a Tribute Summon, nor use them as Materials for a Fusion, Synchro, or Xyz Summon. Once per turn, during your Standby Phase: Take 1000 damage.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 2,
                "Dark Contract with the Eternal Darkness must have 2 recipes"
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            let expected_shields = protection_bit(AuraProtectionKind::TargetImmune)
                | protection_bit(AuraProtectionKind::TributeImmune);
            for side in [BoardSide::Player, BoardSide::Opponent] {
                assert!(
                    aura0.shields.iter().any(|s| {
                        s.side == side
                            && s.zone() == Some(DuelZone::MonsterZone)
                            && s.scope == AuraScope::MultiCardGroup
                            && (s.flags_mask & expected_shields) == expected_shields
                    }),
                    "Dark Contract with the Eternal Darkness Eff 1 must emit TargetImmune+TributeImmune on {side:?} MZ, got {:?}",
                    aura0.shields
                );
                assert!(
                    aura0.locks.iter().any(|l| {
                        l.kind == AuraFloodgateKind::MaterialLock
                            && l.side == side
                            && l.zone == DuelZone::MonsterZone
                            && l.scope == AuraScope::MultiCardGroup
                            && !l.is_self_lock
                    }),
                    "Dark Contract with the Eternal Darkness Eff 1 must emit MultiCardGroup non-self MaterialLock on {side:?} MZ, got {:?}",
                    aura0.locks
                );
            }
            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.shields.is_empty() && aura1.locks.is_empty(),
                "Dark Contract with the Eternal Darkness Eff 2 must have zero aura leak, got shields={:?}, locks={:?}",
                aura1.shields,
                aura1.locks
            );
        }

        // 29.4 Lunalight Cat Dancer: Eff 1 keeps Player SingleCard BattleIndestructible;
        // Eff 2 routes BattleIndestructible to Opponent MZ (zero Player BattleIndestructible); Eff 3 has zero leak.
        {
            let ct = CardType::MONSTER | CardType::FUSION | CardType::EFFECT;
            let (doc, gist, steps) = compile_with_gist(
                "Lunalight Cat Dancer",
                "2 \"Lunalight\" monsters\nCannot be destroyed by battle. Once per turn, during your Main Phase 1: You can Tribute 1 other \"Lunalight\" monster; for the rest of this turn, the first time each monster your opponent controls would be destroyed by battle, it is not destroyed, also this card can attack all monsters your opponent controls, twice each, this turn. If this card declares an attack: Inflict 100 damage to your opponent.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 3,
                "Lunalight Cat Dancer must have 3 recipes, got {}",
                gist.recipes.len()
            );
            let r0 = &gist.recipes[0];
            let aura0 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r0.step_start, r0.step_count),
                None,
                Some(r0.block_span),
            );
            assert!(
                aura0.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && s.scope == AuraScope::SingleCard
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "Lunalight Cat Dancer Eff 1 must emit Player SingleCard BattleIndestructible, got {:?}",
                aura0.shields
            );

            let r1 = &gist.recipes[1];
            let aura1 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r1.step_start, r1.step_count),
                None,
                Some(r1.block_span),
            );
            assert!(
                aura1.shields.iter().any(|s| {
                    s.side == BoardSide::Opponent
                        && s.zone() == Some(DuelZone::MonsterZone)
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "Lunalight Cat Dancer Eff 2 must emit Opponent MZ BattleIndestructible, got {:?}",
                aura1.shields
            );
            assert!(
                !aura1.shields.iter().any(|s| {
                    s.side == BoardSide::Player
                        && (s.flags_mask & protection_bit(AuraProtectionKind::BattleIndestructible))
                            != 0
                }),
                "Lunalight Cat Dancer Eff 2 must NOT emit Player BattleIndestructible, got {:?}",
                aura1.shields
            );

            let r2 = &gist.recipes[2];
            let aura2 = extract_board_aura_state_for_effect(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(ct),
                (r2.step_start, r2.step_count),
                None,
                Some(r2.block_span),
            );
            assert!(
                aura2.shields.is_empty(),
                "Lunalight Cat Dancer Eff 3 must have zero leaked shields, got {:?}",
                aura2.shields
            );
        }
    }

    #[test]
    fn epic_5ao_iter8_ticket_28_invariants() {
        // 28.1 Orichalcos Sword of Sealing Eff 1: possessive continuous equip negate narrows
        // from_zones to [MonsterZone], item_class == Monster, negate_scope == MonsterEffect, SelfControl.
        {
            let ct = CardType::SPELL | CardType::EQUIP;
            let (doc, gist, steps) = compile_with_gist(
                "Orichalcos Sword of Sealing",
                "The equipped monster's effects are negated. If you have a card in your Field Zone: You can target 1 Effect Monster you control; that Effect Monster gains this effect until the end of your opponent's turn. You can only use the previous effect of \"Orichalcos Sword of Sealing\" once per turn.\n● Once per turn (Quick Effect): You can send 1 card from your hand to the GY, then target 1 face-up card on the field; destroy that target.",
                ct,
            );
            let r0 = &gist.recipes[0];
            let eff0_steps = &steps[r0.step_start..r0.step_start + r0.step_count];
            let neg_step = eff0_steps
                .iter()
                .find(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| {
                    panic!(
                        "Orichalcos Sword of Sealing Eff 1 must emit ActionKind::Negate, got {eff0_steps:?}"
                    )
                });
            assert_eq!(
                neg_step.from_zones,
                vec![DuelZone::MonsterZone],
                "Orichalcos Sword of Sealing Eff 1 Negate must narrow from_zones to [MonsterZone], got {:?}",
                neg_step.from_zones
            );
            assert_eq!(neg_step.item_class, AffectedItemClass::Monster);
            assert_eq!(neg_step.negate_scope, NegateScope::MonsterEffect);
            assert_eq!(
                neg_step.from_controller,
                TargetController::SelfControl,
                "Orichalcos Sword of Sealing Eff 1 Negate must resolve on SelfControl, got {:?}",
                neg_step.from_controller
            );
            // Also ensure parser set is_continuous_equip_subject_rule on Eff 1
            let Block::NumberedEffect { sentences, .. } = &doc.monster_blocks[0] else {
                panic!("Expected NumberedEffect for Orichalcos Sword of Sealing Eff 1");
            };
            assert!(
                sentences[0].resolution.sub_clauses[0].is_continuous_equip_subject_rule,
                "Orichalcos Sword of Sealing Eff 1 must set is_continuous_equip_subject_rule"
            );
        }

        // 28.2 Detonating Kuriboh Eff 2: granted equip-spell bullet narrows Negate to
        // [MonsterZone] while preserving OpponentControl (equipped to opponent's monster).
        {
            let ct = CardType::MONSTER | CardType::EFFECT;
            let (_doc, gist, steps) = compile_with_gist(
                "Detonating Kuriboh",
                "If a \"Kuriboh\" Monster Card is on the field: You can Special Summon this card from your hand. When your opponent activates a monster effect on the field (Quick Effect): You can equip this card you control to that opponent's monster as an Equip Spell with the following effect.\n● The equipped monster's effects are negated.\nYou can only use each effect of \"Detonating Kuriboh\" once per turn.",
                ct,
            );
            assert!(
                gist.recipes.len() >= 2,
                "Detonating Kuriboh must have at least 2 recipes, got {}",
                gist.recipes.len()
            );
            let r1 = &gist.recipes[1];
            let eff1_steps = &steps[r1.step_start..r1.step_start + r1.step_count];
            let neg_step = eff1_steps
                .iter()
                .find(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| {
                    panic!(
                        "Detonating Kuriboh Eff 2 must emit ActionKind::Negate, got {eff1_steps:?}"
                    )
                });
            assert_eq!(
                neg_step.from_zones,
                vec![DuelZone::MonsterZone],
                "Detonating Kuriboh Eff 2 Negate must narrow from_zones to [MonsterZone], got {:?}",
                neg_step.from_zones
            );
            assert_eq!(neg_step.item_class, AffectedItemClass::Monster);
            assert_eq!(neg_step.negate_scope, NegateScope::MonsterEffect);
            assert_eq!(
                neg_step.from_controller,
                TargetController::OpponentControl,
                "Detonating Kuriboh Eff 2 Negate must preserve OpponentControl, got {:?}",
                neg_step.from_controller
            );
        }
    }

    #[test]
    fn epic_5ao_iter10_ticket32_five_rainbow_symmetric_bullets_invariants() {
        let ct = CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT;
        let (doc, gist, steps) = compile_with_gist(
            "Performapal Five-Rainbow Magician",
            "[ Pendulum Effect ]\nYou cannot Pendulum Summon, except from the Extra Deck. This effect cannot be negated. Each player applies 1 of these effects based on the number of Set cards in their Spell & Trap Zones.\n● 0: All monsters they control cannot attack or activate their effects.\n● 4 or more: The ATK of all monsters they control become double their original ATK.\n----------------------------------------\n[ Monster Effect ]\nIf either player Sets a Spell/Trap on your field while this card is in your GY (except during the Damage Step): You can place this card in your Pendulum Zone.",
            ct,
        );

        let modal_block_span = doc
            .pendulum_blocks
            .iter()
            .find_map(|b| match b {
                Block::NumberedEffect { span, bullets, .. } if bullets.len() == 2 => Some(*span),
                _ => None,
            })
            .expect("Performapal Five-Rainbow Magician P2 modal block with 2 bullets");

        // Option 1 ("● 0: All monsters they control cannot attack or activate their effects."):
        // Must emit BOTH AttackLock AND ActivationLock on BOTH Player and Opponent Monster Zones.
        let opt1_aura = extract_board_aura_state_for_effect_with_bullet(
            Some(&doc),
            Some(&gist),
            &steps,
            Some(ct),
            (0, 0),
            None,
            Some(modal_block_span),
            Some(0),
        );
        for expected_side in [BoardSide::Player, BoardSide::Opponent] {
            for expected_kind in [
                AuraFloodgateKind::AttackLock,
                AuraFloodgateKind::ActivationLock,
            ] {
                assert!(
                    opt1_aura.locks.iter().any(|l| {
                        l.kind == expected_kind
                            && l.side == expected_side
                            && l.zone == DuelZone::MonsterZone
                            && !l.is_self_lock
                    }),
                    "Five-Rainbow Magician P2 Option 1 must emit {expected_kind:?} on {expected_side:?} MonsterZone, got {:?}",
                    opt1_aura.locks
                );
            }
        }

        // Option 2 ("● 4 or more: The ATK of all monsters they control become double their original ATK."):
        // Must emit ChangeStat with CountSpec::All on Both Monster Zones (AllOnField).
        let stat_step = steps
            .iter()
            .find(|s| s.action == ActionKind::ChangeStat)
            .expect("Five-Rainbow Magician P2 Option 2 ChangeStat step");
        assert_eq!(
            stat_step.count,
            crate::visualizer::CountSpec::All,
            "Five-Rainbow Magician P2 Option 2 must have CountSpec::All, got {stat_step:?}"
        );
        assert_eq!(stat_step.from_zones, vec![DuelZone::MonsterZone]);
        assert!(
            stat_step.from_controller.is_either_or_both(),
            "Five-Rainbow Magician P2 Option 2 from_controller must be Both/AllOnField, got {:?}",
            stat_step.from_controller
        );
        assert!(
            stat_step.affected_controller.is_either_or_both(),
            "Five-Rainbow Magician P2 Option 2 affected_controller must be Both/AllOnField, got {:?}",
            stat_step.affected_controller
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn modal_branch_labels_prefer_resolution_payoff_over_target_and_cost_steps() {
        let index = crate::db::CardIndex::cached_corpus_index();
        let branch_labels = |id: u32| -> Vec<String> {
            let card = index
                .get_card(id)
                .unwrap_or_else(|| panic!("corpus card {id} present"));
            let doc = crate::compile_card(card, Some(index));
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let group = extract_modal_branch_group(Some(&doc), &steps)
                .unwrap_or_else(|| panic!("{} ({id}) must emit ModalBranchGroup", card.name));
            group.branches.into_iter().map(|b| b.label).collect()
        };

        // Daigusto Emeral (`581014`): Spin vs. Reborn (never duplicate Target)
        assert_eq!(branch_labels(581014), vec!["Spin", "Reborn"]);

        // Tackle Crusader (`12467005`): Flip Face-Down vs. Bounce (never duplicate Target)
        assert_eq!(branch_labels(12467005), vec!["Flip Face-Down", "Bounce"]);

        // Six Strike - Thunder Blast (`23212990`): Pop vs. Bounce (never duplicate Target)
        assert_eq!(branch_labels(23212990), vec!["Pop", "Bounce"]);

        // Cyber Valley (`3657444`): bullet 1 Draw, never duplicate Target on bullets 2 & 3
        let cv_labels = branch_labels(3657444);
        assert_eq!(cv_labels.len(), 3, "Cyber Valley labels: {cv_labels:?}");
        assert_eq!(cv_labels[0], "Draw", "Cyber Valley labels: {cv_labels:?}");
        assert!(
            cv_labels.iter().all(|l| l != "Target"),
            "Cyber Valley must never emit Target tab labels, got {cv_labels:?}"
        );

        // Preserve Number 60: Dugares the Timeless (`66011101`) & Triple Tactics Talent (`25311006`)
        assert_eq!(
            branch_labels(66011101),
            vec!["Draw 2", "Reborn", "Double ATK"]
        );
        assert_eq!(
            branch_labels(25311006),
            vec!["Draw 2", "Take Control", "Look"]
        );

        // Additional unseen Modern PSCT modal cards with leading Target steps must never emit "Target"
        for id in [10000030u32, 12079734, 22339232, 26931058] {
            let labels = branch_labels(id);
            assert!(
                labels.len() >= 2 && labels.iter().all(|l| l != "Target"),
                "Card {id} modal branches must not collapse to Target, got {labels:?}"
            );
        }
    }
}
