use crate::gist::{CardGist, RecipeLocation, TacticalRoleTag};
use crate::query::{CardCategoryFilter, CardQuery};
use crate::types::{
    duel_zone_mask_bit, for_each_zone_in_mask, AffectedItemClass, AnnotatedSpan, Block,
    CardDocument, CardType, ClauseActor, ClausePolarity, EntitySpan, LinkMarkers, NegateScope,
    ParsedSentence, ResolutionSubClause, TargetController,
};
use crate::visualizer::{
    ActionKind, DuelZone, DurationExpirySpec, MoveReason, SubActionDetail, VisualStep,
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
    DestructionReplacement,
    DamagePrevention,
}

impl AuraProtectionKind {
    #[inline]
    pub const fn bit(self) -> u8 {
        match self {
            Self::Unaffected => 1 << 0,
            Self::TargetImmune => 1 << 1,
            Self::DestructionImmune => 1 << 2,
            Self::BattleIndestructible => 1 << 3,
            Self::DestructionReplacement => 1 << 4,
            Self::DamagePrevention => 1 << 5,
            Self::AttackTargetImmune => 1 << 6,
        }
    }

    /// Priority for picking the primary immunity style when multiple immunities coexist on one zone.
    #[inline]
    pub const fn priority(self) -> u8 {
        match self {
            Self::Unaffected => 7,
            Self::DestructionReplacement => 6,
            Self::TargetImmune => 5,
            Self::DestructionImmune => 4,
            Self::BattleIndestructible => 3,
            Self::AttackTargetImmune => 2,
            Self::DamagePrevention => 1,
        }
    }
}

#[inline]
pub const fn protection_bit(kind: AuraProtectionKind) -> u8 {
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

/// Table-wide chain or rule modifier aura (Unrespondable, Extra Normal Summon, Fast-Track Trap/Spell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuraRuleModifierKind {
    Unrespondable,
    ExtraNormalSummon,
    TrapFromHand,
    SpellFromHand,
    TrapSetTurn,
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
    pub flags_mask: u8,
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
}

/// Structured branch plan for interactive modal/RNG effects.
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

/// Concise action verb describing a `VisualStep` purely from its structured IR fields.
pub fn visual_step_action_verb(step: &VisualStep) -> &'static str {
    match step.sub_detail {
        SubActionDetail::MoveMonsterZone => return "Move Monster Zone",
        SubActionDetail::PlaceInFieldZone => return "Place in Field Zone",
        SubActionDetail::PlaceInPendulumZone => return "Place in Pendulum Zone",
        SubActionDetail::AddToExtraDeckFaceUp => return "Add Face-Up to Extra Deck",
        SubActionDetail::TemporaryBanishUntilEndPhase => return "Temp. Banish",
        SubActionDetail::TemporaryBanishReturn => return "Temp. Banish Return",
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
                SubActionDetail::KeepDeckOrder => {
                    if step.item_class == AffectedItemClass::TopOfDeck {
                        "Return to Top of Deck"
                    } else {
                        "Keep Deck Order"
                    }
                }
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
                SubActionDetail::ShuffleDeck => "Shuffle Deck",
                SubActionDetail::WinDuel => {
                    if step.affected_controller == TargetController::OpponentControl {
                        "Opponent Wins the Duel"
                    } else {
                        "Win the Duel"
                    }
                }
                SubActionDetail::SkipPhaseOrTurn => "Skip Phase / Turn",
                SubActionDetail::CannotConductPhase => "Cannot Conduct Phase",
                SubActionDetail::AdvanceToPhase => "Jump to Phase",
                _ => "Declare / Rule Effect",
            },
            a => a.as_str(),
        },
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
    let from_ctrl = sub.location_semantics.explicit_from_controller;
    let to_ctrl = sub.location_semantics.explicit_to_controller;

    if sub.location_semantics.actor == ClauseActor::Both {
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
    if let Some(existing) = shields
        .iter_mut()
        .find(|s| s.side == side && s.target == target && s.scope == scope && s.on_emz == on_emz)
    {
        existing.flags_mask |= bit;
        if kind.priority() > existing.primary_kind.priority() {
            existing.primary_kind = kind;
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

/// Infers candidate protection zones for a card-protection `ResolutionSubClause` strictly from
/// structured IR fields, preventing `AffectedItemClass::AnyCard` on non-Pendulum monsters,
/// auxiliary `ChangeStat` steps, or `Equip` steps from leaking `DuelZone::SpellTrapZone`.
fn infer_protection_zones(
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
    fallback_block_zones: &[DuelZone],
    card_type: Option<CardType>,
    is_self_or_equip_prot: bool,
    sub_effective_equip_ctx: bool,
    inherited_self_card_prot: bool,
) -> Vec<DuelZone> {
    // Non-equip Spell/Trap self-protections (`"this card cannot be destroyed..."` on Field Spells
    // like `The Most Distant, Deepest Depths` / `The Seal of Orichalcos` or Continuous Spells/Traps
    // like `F.A. Winners`) protect the card in its own Field or Spell/Trap Zone, never MonsterZone.
    let is_non_equip_st_self_card = !sub_effective_equip_ctx
        && !sub.is_continuous_equip_subject_rule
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
                    st.targets_self || is_self_or_equip_prot,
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
                        is_self_or_equip_prot,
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
    // Plural/field-wide "card(s)" protections on a monster (`Lord of the Heavenly Prison`:
    // "Set cards on the field cannot be destroyed by card effects") protect Monsters, S/Ts, and Field Spells.
    if !is_self_or_equip_prot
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

fn detect_gy_redirect_dest(
    sub: &ResolutionSubClause,
    sent_in_activated_context: bool,
) -> Option<(AuraRedirectDest, &'static [BoardSide])> {
    for st in &sub.visual_steps {
        if st.action != ActionKind::Move {
            continue;
        }
        let dest = if (sub.is_floodgate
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
    if sub.is_banish_prohibition {
        return AuraFloodgateKind::BanishLock;
    }
    if sub.is_attack_lock && !sub.is_activation_prohibition {
        return AuraFloodgateKind::AttackLock;
    }
    if sub.is_activation_prohibition {
        return AuraFloodgateKind::ActivationLock;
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
    } else if zones.contains(&DuelZone::ExtraDeck) {
        AuraFloodgateKind::SummonLock
    } else if zones.contains(&DuelZone::SpellTrapZone) && !zones.contains(&DuelZone::MonsterZone) {
        AuraFloodgateKind::ActivationLock
    } else {
        AuraFloodgateKind::GenericFloodgate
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

fn is_spell_from_hand_sentence(sent: &ParsedSentence, card_type: Option<CardType>) -> bool {
    if sent.is_spell_hand_activation {
        return true;
    }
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
    let mut saw_spell_query = false;
    let mut saw_trap_query = false;
    let mut inspect_query = |q: &CardQuery| {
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
    if saw_spell_query && !saw_trap_query {
        return true;
    }
    !saw_trap_query
        && card_type.is_some_and(|ct| ct.is_spell())
        && sent.resolution.sub_clauses.iter().any(|sc| {
            sc.visual_steps
                .iter()
                .any(|st| st.sub_detail == SubActionDetail::ActivateFromHandRule && st.targets_self)
        })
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
    let mut state = BoardAuraState::default();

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
        s.to_zone == Some(DuelZone::MonsterZone)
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
        let mut prev_sent_established_equip_subject = false;
        let mut card_equips_self = card_type.is_some_and(|ct| ct.contains(CardType::EQUIP));
        let mut card_equips_other = false;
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
                    summons_from_gy_or_banished,
                    has_self_lock,
                    self_lock_zones_mask,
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
                        upsert_lock(
                            &mut state.locks,
                            AuraFloodgateKind::SummonLock,
                            BoardSide::Player,
                            DuelZone::MonsterZone,
                            true,
                            0,
                            AuraScope::EntireZone,
                        );
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::ExtraDeck)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::Hand)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                        }
                    }
                }
                Block::InherentSummon {
                    summons_from_gy_or_banished,
                    has_self_lock,
                    self_lock_zones_mask,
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
                        upsert_lock(
                            &mut state.locks,
                            AuraFloodgateKind::SummonLock,
                            BoardSide::Player,
                            DuelZone::MonsterZone,
                            true,
                            0,
                            AuraScope::EntireZone,
                        );
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::ExtraDeck)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::ExtraDeck);
                        }
                        if (*self_lock_zones_mask & duel_zone_mask_bit(DuelZone::Hand)) != 0 {
                            push_unique_zone(&mut state.aura_scope_zones, DuelZone::Hand);
                        }
                    }
                }
                Block::RestrictionBlock {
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
                    step_cursor += blk_steps.len();
                    if *is_self_lock {
                        let mut lock_zones = Vec::with_capacity(2);
                        push_unique_zones_from_mask(*self_lock_zones_mask, true, &mut lock_zones);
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
                            crate::types::SelfLockKind::SummonLock => AuraFloodgateKind::SummonLock,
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
                    let preamble_activates_modal_bullets = !block_grants_continuous_bullets
                        && sentences.iter().any(|s| {
                            s.is_activated()
                                && (s.resolution.is_modal_preamble
                                    || s.cost_or_target
                                        .as_ref()
                                        .is_some_and(|c| c.is_modal_preamble))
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

                    for (sent, is_bullet_sent) in all_block_sentences {
                        if is_bullet_sent
                            && (block_grants_material_bullets
                                || block_grants_material_check_bullets)
                        {
                            let is_self_only_mat_bullet =
                                sent.resolution.sub_clauses.iter().all(|sc| {
                                    sc.visual_steps.iter().all(|st| st.targets_self)
                                        || sc.location_semantics.explicit_from_controller
                                            == TargetController::SelfCard
                                        || (!sc.location_semantics.is_plural_field_group
                                            && sc.location_semantics.explicit_from_controller
                                                == TargetController::Any
                                            && !sc.is_floodgate
                                            && !sc.is_self_lock)
                                });
                            if is_self_only_mat_bullet {
                                continue;
                            }
                        }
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
                        if !is_bullet_sent
                            && !bullets.is_empty()
                            && sent_equips_any
                            && block_grants_continuous_bullets
                        {
                            block_grants_equip_bullets = true;
                        }
                        collect_sentence_origins(sent, card_type, &mut card_wide_origins);
                        if is_active_block {
                            collect_sentence_origins(sent, card_type, &mut active_effect_origins);
                        }

                        let emit_visual_aura = !sent_in_activated_context
                            || blk_steps == 0
                            || active_range.1 == 0
                            || is_active_block;
                        let emit_tab_scoped_rule =
                            active_range.1 == 0 || is_active_block || blk_steps == 0;

                        if sent.is_trap_hand_activation {
                            if emit_tab_scoped_rule {
                                let hand_rule = if is_spell_from_hand_sentence(sent, card_type) {
                                    AuraRuleModifierKind::SpellFromHand
                                } else {
                                    AuraRuleModifierKind::TrapFromHand
                                };
                                push_unique_rule(&mut state.rule_modifiers, hand_rule);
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
                                push_unique_rule(
                                    &mut state.rule_modifiers,
                                    AuraRuleModifierKind::TrapSetTurn,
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
                            let is_field_group_rep = sent.resolution.sub_clauses.iter().any(|sc| {
                                sc.is_field_group_destruction_replacement
                                    || sc.location_semantics.is_plural_field_group
                            });
                            let is_self_or_equip_rep = !is_field_group_rep
                                && (effective_equip_ctx
                                    || sent
                                        .condition
                                        .as_ref()
                                        .is_some_and(|c| c.self_on_field || c.self_destroyed)
                                    || sent.resolution.sub_clauses.iter().any(|sc| {
                                        sc.location_semantics.explicit_from_controller
                                            == TargetController::SelfCard
                                            || sc.visual_steps.iter().any(|st| st.targets_self)
                                    }));
                            let rep_scope = if is_field_group_rep {
                                AuraScope::MultiCardGroup
                            } else {
                                AuraScope::SingleCard
                            };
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
                                        is_self_or_equip_rep,
                                        &mut rep_zones,
                                    );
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
                                for z in rep_zones {
                                    let on_emz = self_aura_anchors_to_emz
                                        && rep_scope == AuraScope::SingleCard
                                        && is_self_or_equip_rep
                                        && !effective_equip_ctx
                                        && z == DuelZone::MonsterZone;
                                    upsert_shield_anchored(
                                        &mut state.shields,
                                        AuraProtectionKind::DestructionReplacement,
                                        BoardSide::Player,
                                        AuraShieldTarget::Zone(z),
                                        rep_scope,
                                        on_emz,
                                    );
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
                        let mut prior_sub_self_card_prot = false;
                        let mut prior_sub_linked_subject = false;
                        let mut prior_sub_plural_group = false;
                        let sent_has_protection_sub = sent.resolution.sub_clauses.iter().any(|s| {
                            s.is_unaffected
                                || s.is_target_immune
                                || (s.is_destruction_immune && !sent.is_destruction_replacement)
                                || s.is_battle_indestructible
                                || s.is_attack_target_immune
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
                            let is_but_sub = sub_v.starts_with_seq(&[",", "but"])
                                || sub_v.starts_with_seq(&["but"]);
                            let parsed_sub_aura_expiry: Option<DurationExpirySpec> =
                                if sub.location_semantics.has_temporary_duration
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
                                    let has_mat_prot = sub.is_unaffected
                                        || sub.is_target_immune
                                        || (sub.is_destruction_immune
                                            && !sent.is_destruction_replacement)
                                        || sub.is_battle_indestructible
                                        || sub.is_attack_target_immune;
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
                                            });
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
                            if sub.is_unrespondable || sub.polarity == ClausePolarity::Unrespondable
                            {
                                let unrespondable_in_activated =
                                    sent_in_activated_context || block_saw_activated_sentence;
                                if !unrespondable_in_activated
                                    || blk_steps == 0
                                    || active_range.1 == 0
                                    || is_active_block
                                {
                                    push_unique_rule(
                                        &mut state.rule_modifiers,
                                        AuraRuleModifierKind::Unrespondable,
                                    );
                                }
                                if sub.is_negation_immune
                                    && (!sent_in_activated_context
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
                                push_unique_rule(
                                    &mut state.rule_modifiers,
                                    AuraRuleModifierKind::ExtraNormalSummon,
                                );
                            }
                            for st in &sub.visual_steps {
                                if st.sub_detail == SubActionDetail::ActivateFromHandRule {
                                    let hand_rule = if is_spell_from_hand_sentence(sent, card_type)
                                    {
                                        AuraRuleModifierKind::SpellFromHand
                                    } else {
                                        AuraRuleModifierKind::TrapFromHand
                                    };
                                    push_unique_rule(&mut state.rule_modifiers, hand_rule);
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
                            if let Some((dest, sides)) =
                                detect_gy_redirect_dest(sub, sent_in_activated_context)
                            {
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
                                    let is_optional_tuner_proc = st.sub_detail
                                        == SubActionDetail::TreatAsTuner
                                        && (sent.resolution.starts_with_you_can
                                            || sub.is_optional_you_can_treat
                                            || sub.location_semantics.actor == ClauseActor::You);
                                    let is_passive_prop_aura = st.action
                                        == ActionKind::CopyOrChangeProperty
                                        && matches!(
                                            st.sub_detail,
                                            SubActionDetail::BecomeName
                                                | SubActionDetail::TreatAsTuner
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
                            }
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
                            }
                            let has_card_protection = sub.is_unaffected
                                || sub.is_target_immune
                                || (sub.is_destruction_immune && !sent.is_destruction_replacement)
                                || sub.is_battle_indestructible
                                || sub.is_attack_target_immune
                                || sub.is_each_monster_count_prot;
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
                                let is_pure_battle_indestructible = sub.is_battle_indestructible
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
                                        && sub.location_semantics.while_presence_zones_mask != 0));
                                let is_temp_single_cond_prot =
                                    sub.location_semantics.has_temporary_duration
                                        && !sub.is_attack_target_immune
                                        && !is_continuous_other_monster_battle_prot
                                        && !sub.location_semantics.is_plural_field_group
                                        && sub.location_semantics.while_presence_zones_mask == 0;
                                let is_event_if_self_prot = sub_has_event_if_prefix
                                    && !sub.is_unaffected
                                    && !is_continuous_other_monster_battle_prot
                                    && sub.location_semantics.explicit_from_controller
                                        != TargetController::SelfControl
                                    && !sub.is_mutual_or_count_battle_prot
                                    && !sub.location_semantics.is_plural_field_group
                                    && sub.location_semantics.while_presence_zones_mask == 0;
                                let is_activated_until_end_target_snapshot = sub.is_target_immune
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
                                let is_activated_battle_only_plural_prot = sent_in_activated_context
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
                                    && !sub.location_semantics.has_until_end_snapshot_duration;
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
                                        || (sub.location_semantics.while_presence_zones_mask != 0
                                            && (is_bullet_sent
                                                || (card_type.is_some_and(|ct| ct.is_monster())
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
                                                || (!sub.location_semantics.is_anaphoric_object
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
                                let is_single_summoned_anaphoric_prot = !sent_in_activated_context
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
                                        if (sub.location_semantics.explicit_prohibition_zones_mask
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
                                let sides = resolve_protection_sides(sent, sub, prev_sub_ctrl);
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
                                let fallback_zones: &[DuelZone] = if is_bullet_sent
                                    && sent.cost_or_target.is_none()
                                    && !preamble_target_zones.is_empty()
                                {
                                    &preamble_target_zones
                                } else {
                                    &block_protection_zones
                                };
                                let raw_zones = infer_protection_zones(
                                    sent,
                                    sub,
                                    fallback_zones,
                                    card_type,
                                    is_self_or_equip_prot,
                                    sub_effective_equip_ctx,
                                    inherited_self_card_prot,
                                );
                                let monster_only_protection =
                                    matches!(scope, AuraScope::LinkedSlots(_))
                                        || ((sub.is_battle_indestructible
                                            || sub.is_attack_target_immune)
                                            && !sub.is_unaffected
                                            && !sub.is_target_immune
                                            && !(sub.is_destruction_immune
                                                && !sent.is_destruction_replacement));
                                let zones = normalize_protection_zones(
                                    raw_zones,
                                    card_type,
                                    monster_only_protection,
                                );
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
                                        };
                                    for &side in sides {
                                        for &z in &zones {
                                            let target = AuraShieldTarget::Zone(z);
                                            let on_emz = self_aura_anchors_to_emz
                                                && scope == AuraScope::SingleCard
                                                && is_self_or_equip_prot
                                                && !sub_effective_equip_ctx
                                                && !sub.is_continuous_equip_subject_rule
                                                && side == BoardSide::Player
                                                && z == DuelZone::MonsterZone;
                                            emit_prot_flags(
                                                &mut state.shields,
                                                side,
                                                target,
                                                scope,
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
                                let total_slot_count: u8 = if cost_zone_lock {
                                    sent.cost_or_target
                                        .as_ref()
                                        .map(|c| c.selected_zone_count)
                                        .unwrap_or(0)
                                        .max(1)
                                } else if prior_empty_selection_count > 0 {
                                    prior_empty_selection_count
                                } else {
                                    sub.selected_zone_count.max(1)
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
                                            }
                                            if !sent_in_activated_context {
                                                push_unique_zone(&mut state.aura_scope_zones, z);
                                            }
                                        }
                                    }
                                }
                                continue;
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
                            let mut emitted_lock_for_sub = false;
                            if sub.is_self_lock
                                && sub.location_semantics.explicit_from_controller
                                    != TargetController::OpponentControl
                            {
                                let zones = infer_self_lock_zones(sub);
                                let kind = classify_floodgate_kind(sub, &zones);
                                let scope = resolve_self_lock_scope(sub);
                                if emit_visual_aura && !sub.is_zone_select_eligibility_rule {
                                    for &z in &zones {
                                        let on_emz = (self_aura_anchors_to_emz
                                            || (active_summons_any_to_emz
                                                && sub.location_semantics.is_anaphoric_object))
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
                                let sides = resolve_floodgate_sides(sent, sub, None);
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
                            if !emitted_lock_for_sub
                                && emit_visual_aura
                                && !has_card_protection
                                && !sub.is_attack_target_immune
                                && !sub.is_self_lock
                                && (sub.is_field_wide_attack_lock
                                    || (!sent_in_activated_context && sub.is_attack_lock))
                            {
                                let sides = resolve_floodgate_sides(sent, sub, None);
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

        // Only fall back to card-wide `gist.role_mask` when no structured `CardDocument` was
        // provided or when inspecting the whole card (`active_range.1 == 0`) so activated-effect
        // modifiers (e.g. Borrelend Eff ③ Unrespondable, Eldlich Eff ② Shield) do not leak onto
        // unrelated effect tabs.
        let allow_card_wide_gist_fallback = doc.is_none() || active_range.1 == 0;
        if allow_card_wide_gist_fallback {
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

    state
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
                            let short_action = visual_step_action_verb(first_step);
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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

        let cases: [(&str, &str, CardType, u8); 4] = [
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
            assert!(
                aura.shields.iter().all(|s| s.side != BoardSide::Opponent),
                "{name} must emit ZERO Opponent shields, got {:?}",
                aura.shields
            );
            let combined_player_mz_mask = aura
                .shields
                .iter()
                .filter(|s| s.side == BoardSide::Player && s.zone() == Some(DuelZone::MonsterZone))
                .fold(0u8, |acc, s| acc | s.flags_mask);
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
            let mut ranges = vec![(0usize, 0usize)];
            if !steps.is_empty() {
                ranges.push((0, 1));
            }
            for range in ranges {
                let aura =
                    extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
                assert!(
                    aura.shields.iter().all(|s| {
                        s.zone() != Some(DuelZone::SpellTrapZone)
                            && s.zone() != Some(DuelZone::Field)
                    }),
                    "{name} (range={range:?}) must emit ZERO SpellTrapZone/Field protection shields, got {:?}",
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
                        "{name} (range={range:?}) must emit a MonsterZone or PlayerLp shield on {side:?}, got {:?}",
                        aura.shields
                    );
                }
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

        for range in [(0usize, 0usize), (1, 1), (2, 1)] {
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
            assert!(
                aura.shields.iter().any(|s| {
                    s.scope == AuraScope::SingleCard
                        && s.on_emz
                        && s.zone() == Some(DuelZone::MonsterZone)
                }),
                "Expurrely Noir active EMZ Xyz Summon must anchor SingleCard shield to EMZ, got {:?}",
                aura.shields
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
                (0, 1),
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), (0, 1));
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
            let range = if steps.is_empty() { (0, 0) } else { (0, 1) };
            let aura = extract_board_aura_state(Some(&doc), Some(&gist), &steps, Some(ct), range);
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
            let aura = extract_board_aura_state(
                Some(&doc),
                Some(&gist),
                &steps,
                Some(field_ct),
                (0, steps.len()),
            );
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
}
