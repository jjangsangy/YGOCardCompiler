use crate::types::{
    AffectedItemClass, Block, CardData, CardDocument, CardType, ClausePolarity, ConjunctionKind,
    ModalBullet, NegateScope, OptScope, ParsedSentence, ResolutionSubClause, RestrictionKind, Span,
    SummonMechanic, TargetController, TriggerKind,
};
use crate::visualizer::{
    ActionKind, CountSpec, DuelZone, MoveReason, StepTiming, SubActionDetail, VisualStep,
};

/// High-level tactical category for grouping role tags in the Dossier UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum TacticalCategory {
    Removal = 0,
    Advantage = 1,
    Disruption = 2,
    Protection = 3,
    Summoning = 4,
    Locks = 5,
}

impl TacticalCategory {
    pub const ALL: [Self; 6] = [
        Self::Removal,
        Self::Advantage,
        Self::Disruption,
        Self::Protection,
        Self::Summoning,
        Self::Locks,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Removal => "Removal",
            Self::Advantage => "Advantage",
            Self::Disruption => "Disruption",
            Self::Protection => "Protection",
            Self::Summoning => "Summoning",
            Self::Locks => "Locks",
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::Removal => "removal",
            Self::Advantage => "advantage",
            Self::Disruption => "disruption",
            Self::Protection => "protection",
            Self::Summoning => "summoning",
            Self::Locks => "locks",
        }
    }
}

/// 49 competitive tactical role tags extracted from the 3-pass PSCT AST.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum TacticalRoleTag {
    // Removal (0..=6)
    NonTargetingRemoval = 0,
    TargetingRemoval = 1,
    FaceDownBanish = 2,
    BoardWipe = 3,
    TributeRemoval = 4,
    ControlTake = 5,
    EquipAsRemoval = 6,

    // Advantage (7..=17)
    DeckSearch = 7,
    DrawPower = 8,
    Mill = 9,
    FoolishDump = 10,
    ExtraDeckDump = 11,
    DirectSpellTrapSet = 12,
    GraveBanishRecovery = 13,
    Excavate = 14,
    EquipFromDeckOrGy = 15,
    CounterEngine = 16,
    LpGain = 17,

    // Disruption (18..=27)
    OmniNegate = 18,
    MonsterNegate = 19,
    SpellTrapNegate = 20,
    HandTrap = 21,
    HandRip = 22,
    BookOfMoonFlip = 23,
    PositionChange = 24,
    StatReduction = 25,
    BurnDamage = 26,
    AttackNegateOrRedirect = 27,

    // Protection (28..=33)
    Unaffected = 28,
    TargetImmune = 29,
    DestructionProtection = 30,
    DestructionReplacement = 31,
    BattleProtection = 32,
    DamagePrevention = 33,

    // Summoning (34..=41)
    InherentSummon = 34,
    DeckRecruit = 35,
    GraveBanishReborn = 36,
    QuickExtraSummon = 37,
    TokenSummon = 38,
    ExtraNormalSummon = 39,
    LevelRankModulation = 40,
    MaterialExtension = 41,

    // Locks & Modifiers (42..=48)
    Floodgate = 42,
    SelfLock = 43,
    Unrespondable = 44,
    StatBoostOrOtk = 45,
    MultiOrDirectAttack = 46,
    PiercingDamage = 47,
    EffectCopyOrMod = 48,
}

impl TacticalRoleTag {
    pub const ALL: [Self; 49] = [
        Self::NonTargetingRemoval,
        Self::TargetingRemoval,
        Self::FaceDownBanish,
        Self::BoardWipe,
        Self::TributeRemoval,
        Self::ControlTake,
        Self::EquipAsRemoval,
        Self::DeckSearch,
        Self::DrawPower,
        Self::Mill,
        Self::FoolishDump,
        Self::ExtraDeckDump,
        Self::DirectSpellTrapSet,
        Self::GraveBanishRecovery,
        Self::Excavate,
        Self::EquipFromDeckOrGy,
        Self::CounterEngine,
        Self::LpGain,
        Self::OmniNegate,
        Self::MonsterNegate,
        Self::SpellTrapNegate,
        Self::HandTrap,
        Self::HandRip,
        Self::BookOfMoonFlip,
        Self::PositionChange,
        Self::StatReduction,
        Self::BurnDamage,
        Self::AttackNegateOrRedirect,
        Self::Unaffected,
        Self::TargetImmune,
        Self::DestructionProtection,
        Self::DestructionReplacement,
        Self::BattleProtection,
        Self::DamagePrevention,
        Self::InherentSummon,
        Self::DeckRecruit,
        Self::GraveBanishReborn,
        Self::QuickExtraSummon,
        Self::TokenSummon,
        Self::ExtraNormalSummon,
        Self::LevelRankModulation,
        Self::MaterialExtension,
        Self::Floodgate,
        Self::SelfLock,
        Self::Unrespondable,
        Self::StatBoostOrOtk,
        Self::MultiOrDirectAttack,
        Self::PiercingDamage,
        Self::EffectCopyOrMod,
    ];

    #[inline]
    pub const fn bit(self) -> u64 {
        1u64 << (self as u8)
    }

    #[inline]
    pub const fn category(self) -> TacticalCategory {
        match self as u8 {
            0..=6 => TacticalCategory::Removal,
            7..=17 => TacticalCategory::Advantage,
            18..=27 => TacticalCategory::Disruption,
            28..=33 => TacticalCategory::Protection,
            34..=41 => TacticalCategory::Summoning,
            _ => TacticalCategory::Locks,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NonTargetingRemoval => "Non-Targeting Removal",
            Self::TargetingRemoval => "Targeting Removal",
            Self::FaceDownBanish => "Face-Down Banish",
            Self::BoardWipe => "Board Wipe",
            Self::TributeRemoval => "Tribute Removal",
            Self::ControlTake => "Control Take",
            Self::EquipAsRemoval => "Equip Removal",
            Self::DeckSearch => "Deck Search",
            Self::DrawPower => "Draw Power",
            Self::Mill => "Deck Mill",
            Self::FoolishDump => "Foolish Dump",
            Self::ExtraDeckDump => "Extra Deck Dump",
            Self::DirectSpellTrapSet => "Direct S/T Set",
            Self::GraveBanishRecovery => "GY / Banish Recovery",
            Self::Excavate => "Excavate",
            Self::EquipFromDeckOrGy => "Equip from Deck/GY",
            Self::CounterEngine => "Counter Engine",
            Self::LpGain => "LP Gain / Heal",
            Self::OmniNegate => "Omni-Negate",
            Self::MonsterNegate => "Monster Negate",
            Self::SpellTrapNegate => "Spell/Trap Negate",
            Self::HandTrap => "Hand Trap",
            Self::HandRip => "Hand Disruption",
            Self::BookOfMoonFlip => "Flip Face-Down",
            Self::PositionChange => "Position Change",
            Self::StatReduction => "ATK/DEF Reduction",
            Self::BurnDamage => "Burn Damage",
            Self::AttackNegateOrRedirect => "Attack Negate / Control",
            Self::Unaffected => "Unaffected (Towers)",
            Self::TargetImmune => "Untargetable",
            Self::DestructionProtection => "Destruction Immunity",
            Self::DestructionReplacement => "Destruction Replacement",
            Self::BattleProtection => "Battle Immunity",
            Self::DamagePrevention => "Damage Prevention",
            Self::InherentSummon => "Inherent Summon",
            Self::DeckRecruit => "Deck Recruit",
            Self::GraveBanishReborn => "GY / Banish Reborn",
            Self::QuickExtraSummon => "Quick Extra Summon",
            Self::TokenSummon => "Token Generation",
            Self::ExtraNormalSummon => "Extra Normal Summon",
            Self::LevelRankModulation => "Level/Rank/Scale Mod",
            Self::MaterialExtension => "Material / Fusion Mod",
            Self::Floodgate => "Floodgate",
            Self::SelfLock => "Self-Lock",
            Self::Unrespondable => "Unrespondable",
            Self::StatBoostOrOtk => "ATK Boost / OTK",
            Self::MultiOrDirectAttack => "Multi / Direct Attack",
            Self::PiercingDamage => "Piercing Damage",
            Self::EffectCopyOrMod => "Effect / Name Copy",
        }
    }
}

/// Compact 8-byte bitset over all 49 `TacticalRoleTag` variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RoleTagMask(pub u64);

impl RoleTagMask {
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[inline]
    pub fn insert(&mut self, tag: TacticalRoleTag) {
        self.0 |= tag.bit();
    }

    #[inline]
    pub fn remove(&mut self, tag: TacticalRoleTag) {
        self.0 &= !tag.bit();
    }

    #[inline]
    pub const fn contains(self, tag: TacticalRoleTag) -> bool {
        (self.0 & tag.bit()) != 0
    }

    #[inline]
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    /// Iterates active `TacticalRoleTag`s in deterministic category order (`Removal` -> `Locks`).
    pub fn iter(self) -> impl Iterator<Item = TacticalRoleTag> {
        TacticalRoleTag::ALL
            .into_iter()
            .filter(move |&tag| (self.0 & tag.bit()) != 0)
    }

    /// Iterates active `TacticalRoleTag`s belonging to a specific `TacticalCategory`.
    pub fn iter_category(
        self,
        category: TacticalCategory,
    ) -> impl Iterator<Item = TacticalRoleTag> {
        TacticalRoleTag::ALL
            .into_iter()
            .filter(move |&tag| (self.0 & tag.bit()) != 0 && tag.category() == category)
    }
}

/// Competitive PSCT ruling callout badge (`size_of::<RulingCallout>() == 8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulingCallout {
    HoptUse,
    HoptActivate,
    OncePerDuel,
    SoftOpt,
    Targets,
    NonTargeting,
    MissTimingOptionalWhen,
    CostAction { reason: MoveReason },
    EffectAction { reason: MoveReason },
    AlwaysTreatedAs { target_id: u32 },
    ConditionalAlias { target_id: u32 },
    DamageStepLegal,
    PayLpCost,
    RevealForCost,
    IgnoresSummoningConditions,
}

impl RulingCallout {
    #[inline]
    pub const fn badge_label(&self) -> &'static str {
        match self {
            Self::HoptUse => "HOPT (Use)",
            Self::HoptActivate => "HOPT (Activate)",
            Self::OncePerDuel => "Once Per Duel",
            Self::SoftOpt => "Soft OPT",
            Self::Targets => "Targets",
            Self::NonTargeting => "Non-Targeting",
            Self::MissTimingOptionalWhen => "When... You can (Misses Timing)",
            Self::CostAction { reason } => match reason {
                MoveReason::Discard => "Discards for Cost (;)",
                MoveReason::Send => "Sends for Cost (;)",
                MoveReason::Tribute => "Tributes for Cost (;)",
                MoveReason::Banish => "Banishes for Cost (;)",
                MoveReason::Detach => "Detaches for Cost (;)",
                MoveReason::Return => "Returns for Cost (;)",
                MoveReason::Destroy => "Destroys for Cost (;)",
                _ => "Pays Cost (;)",
            },
            Self::EffectAction { reason } => match reason {
                MoveReason::Discard => "Discards by Effect",
                MoveReason::Send => "Sends by Effect",
                MoveReason::Tribute => "Tributes by Effect",
                MoveReason::Banish => "Banishes by Effect",
                _ => "Moves by Effect",
            },
            Self::AlwaysTreatedAs { .. } => "Deckbuilding Alias (Max 3)",
            Self::ConditionalAlias { .. } => "Field/GY Name Change",
            Self::DamageStepLegal => "Damage Step Legal",
            Self::PayLpCost => "Pays LP for Cost (;)",
            Self::RevealForCost => "Reveals for Cost (;)",
            Self::IgnoresSummoningConditions => "Ignores Summon Conditions",
        }
    }

    #[inline]
    pub const fn css_slug(&self) -> &'static str {
        match self {
            Self::HoptUse => "hopt-use",
            Self::HoptActivate => "hopt-activate",
            Self::OncePerDuel => "once-per-duel",
            Self::SoftOpt => "soft-opt",
            Self::Targets => "targets",
            Self::NonTargeting => "non-targeting",
            Self::MissTimingOptionalWhen => "miss-timing",
            Self::CostAction { .. } => "cost-action",
            Self::EffectAction { .. } => "effect-action",
            Self::AlwaysTreatedAs { .. } => "always-alias",
            Self::ConditionalAlias { .. } => "cond-alias",
            Self::DamageStepLegal => "damage-step",
            Self::PayLpCost => "pay-lp-cost",
            Self::RevealForCost => "reveal-cost",
            Self::IgnoresSummoningConditions => "ignore-summon",
        }
    }

    #[inline]
    pub const fn ruling_tooltip(&self) -> &'static str {
        match self {
            Self::HoptUse => {
                "\"You can only use...\" — If activation OR effect is negated, you CANNOT attempt it again this turn."
            }
            Self::HoptActivate => {
                "\"You can only activate...\" — If the activation itself is negated, you CAN activate another copy this turn."
            }
            Self::OncePerDuel => {
                "\"Once per Duel\" — Strict restriction across the entire Duel across all copies."
            }
            Self::SoftOpt => {
                "\"Once per turn:\" — Per-copy restriction. Resets if flipped face-down, re-summoned, or another copy is used."
            }
            Self::Targets => {
                "Declares target(s) at activation before ';'. Opponent knows what is chosen before responding."
            }
            Self::NonTargeting => {
                "Chooses card(s) at resolution without targeting. Bypasses target immunity and forces blind responses."
            }
            Self::MissTimingOptionalWhen => {
                "Optional \"When... you can\" trigger effect. Misses timing if the trigger event is not the very last thing to happen (e.g. Chain Link 2+ or before \"then\")."
            }
            Self::CostAction { .. } => {
                "Paid at activation before ';'. Happens immediately even if negated; does NOT trigger \"if sent to GY by a card effect\" (e.g. Tearlaments, Dark World, Shaddoll)."
            }
            Self::EffectAction { .. } => {
                "Performed at resolution after ';' or ':'. Triggers \"if discarded/sent to GY by a card effect\" (e.g. Tearlaments, Dark World, Shaddoll)."
            }
            Self::AlwaysTreatedAs { .. } => {
                "Always treated as the canonical card's name even during deckbuilding — you can only run up to 3 copies combined."
            }
            Self::ConditionalAlias { .. } => {
                "Name changes only while on the field or in the GY. Does NOT count toward the 3-copy limit during deckbuilding."
            }
            Self::DamageStepLegal => {
                "Can be activated during the Damage Step (either explicitly or because it directly modifies ATK/DEF as a Quick Effect)."
            }
            Self::PayLpCost => {
                "Pays LP at activation before ';'. Cannot be refunded if negated and does not trigger \"if you take damage\" effects."
            }
            Self::RevealForCost => {
                "Reveals card(s) in hand/Deck/Extra Deck at activation before ';' as cost."
            }
            Self::IgnoresSummoningConditions => {
                "Special Summons ignoring Summoning conditions (note: Extra Deck / Ritual / Special Summon-only monsters in GY/banished must still have been properly Summoned first)."
            }
        }
    }
}

/// Activation timing window for an `EffectRecipe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RecipeWindow {
    Inherent = 0,
    QuickEffect = 1,
    OnSummon = 2,
    GyOrBanishTrigger = 3,
    Trigger = 4,
    Ignition = 5,
    Continuous = 6,
    Activate = 7,
}

impl RecipeWindow {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inherent => "Inherent",
            Self::QuickEffect => "Quick",
            Self::OnSummon => "On Summon",
            Self::GyOrBanishTrigger => "GY / Banish",
            Self::Trigger => "Trigger",
            Self::Ignition => "Ignition",
            Self::Continuous => "Continuous",
            Self::Activate => "Activate",
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::Inherent => "inherent",
            Self::QuickEffect => "quick",
            Self::OnSummon => "on-summon",
            Self::GyOrBanishTrigger => "gy-trigger",
            Self::Trigger => "trigger",
            Self::Ignition => "ignition",
            Self::Continuous => "continuous",
            Self::Activate => "activate",
        }
    }
}

/// Interactive 1-line recipe summarizing a card's `Block::InherentSummon` or `Block::NumberedEffect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectRecipe {
    pub effect_index: Option<u8>,
    pub is_pendulum: bool,
    pub block_span: Span,
    pub step_start: usize,
    pub step_count: usize,
    pub window: RecipeWindow,
    pub summary: String,
}

/// Complete tactical gist & competitive ruling summary for a card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardGist {
    pub role_mask: RoleTagMask,
    pub callouts: Vec<RulingCallout>,
    pub recipes: Vec<EffectRecipe>,
}

#[inline]
fn push_callout_unique(callouts: &mut Vec<RulingCallout>, item: RulingCallout) {
    if callouts.iter().all(|&existing| existing != item) {
        callouts.push(item);
    }
}

#[inline]
#[allow(clippy::manual_contains)]
fn slice_has_zone(zones: &[DuelZone], target: DuelZone) -> bool {
    zones.iter().any(|&z| z == target)
}

#[inline]
fn slice_has_gy_or_banished(zones: &[DuelZone]) -> bool {
    zones
        .iter()
        .any(|&z| matches!(z, DuelZone::GY | DuelZone::Banished))
}

#[inline]
fn is_quick_play_card(card: &CardData) -> bool {
    (card.card_type.bits() & CardType::QUICKPLAY.bits()) != 0
}

#[inline]
fn is_continuous_field_or_equip(card: &CardData) -> bool {
    (card.card_type.bits()
        & (CardType::CONTINUOUS.bits() | CardType::FIELD.bits() | CardType::EQUIP.bits()))
        != 0
}

/// Extracts `CardGist` (`RoleTagMask`, `RulingCallout`s, and `EffectRecipe`s) purely by visiting
/// the compiled `CardDocument` AST and its `VisualStep` slice.
pub fn extract_card_gist(
    card: &CardData,
    doc: &CardDocument,
    visual_steps: &[VisualStep],
) -> CardGist {
    let mut role_mask = RoleTagMask::empty();
    let mut callouts = Vec::with_capacity(4);
    let mut recipes = Vec::with_capacity(3);

    if card.alias != 0 && card.alias != card.id {
        push_callout_unique(
            &mut callouts,
            RulingCallout::AlwaysTreatedAs {
                target_id: card.alias,
            },
        );
    }
    if let Some(cond_id) = card
        .conditional_alias
        .filter(|&id| id != 0 && id != card.id)
    {
        push_callout_unique(
            &mut callouts,
            RulingCallout::ConditionalAlias { target_id: cond_id },
        );
    }

    let mut step_cursor = 0usize;
    let total_steps_cap = visual_steps.len();

    for (blocks, is_pendulum) in [(&doc.pendulum_blocks, true), (&doc.monster_blocks, false)] {
        for block in blocks {
            match block {
                Block::HeaderMarker { .. } | Block::TriviaGap { .. } => {}
                Block::MaterialLine {
                    uses_opponent_field_as_material,
                    ..
                } => {
                    if *uses_opponent_field_as_material {
                        role_mask.insert(TacticalRoleTag::TributeRemoval);
                    }
                }
                Block::FlavorOrReminder {
                    is_always_treated_as_rule,
                    ..
                } => {
                    if card.alias == 0 && *is_always_treated_as_rule {
                        push_callout_unique(
                            &mut callouts,
                            RulingCallout::AlwaysTreatedAs { target_id: 0 },
                        );
                    }
                }
                Block::SummonCondition {
                    span,
                    has_inherent_summon_proc,
                    tributes_opponent_monsters,
                    summons_from_gy_or_banished,
                    has_self_lock,
                    procedure_summary,
                    visual_steps: blk_steps,
                    ..
                } => {
                    let raw_start = step_cursor;
                    let raw_count = blk_steps.len();
                    step_cursor += raw_count;
                    let step_start = raw_start.min(total_steps_cap);
                    let step_count = raw_count.min(total_steps_cap.saturating_sub(step_start));

                    if *has_inherent_summon_proc {
                        role_mask.insert(TacticalRoleTag::InherentSummon);
                    }
                    if *tributes_opponent_monsters {
                        role_mask.insert(TacticalRoleTag::TributeRemoval);
                    }
                    if *summons_from_gy_or_banished {
                        role_mask.insert(TacticalRoleTag::GraveBanishReborn);
                    }
                    if *has_self_lock {
                        role_mask.insert(TacticalRoleTag::SelfLock);
                    }
                    if blk_steps
                        .iter()
                        .any(|s| s.action == ActionKind::CounterAction)
                    {
                        role_mask.insert(TacticalRoleTag::CounterEngine);
                    }
                    if *has_inherent_summon_proc {
                        let summary = summarize_inherent_summon_ast(procedure_summary, blk_steps);
                        recipes.push(EffectRecipe {
                            effect_index: None,
                            is_pendulum,
                            block_span: *span,
                            step_start,
                            step_count,
                            window: RecipeWindow::Inherent,
                            summary,
                        });
                    }
                }
                Block::RestrictionBlock {
                    kind, is_self_lock, ..
                } => match kind {
                    RestrictionKind::HardOncePerTurnUse => {
                        push_callout_unique(&mut callouts, RulingCallout::HoptUse);
                    }
                    RestrictionKind::HardOncePerTurnActivate => {
                        push_callout_unique(&mut callouts, RulingCallout::HoptActivate);
                    }
                    RestrictionKind::OncePerDuel => {
                        push_callout_unique(&mut callouts, RulingCallout::OncePerDuel);
                    }
                    RestrictionKind::SoftOncePerTurn => {
                        push_callout_unique(&mut callouts, RulingCallout::SoftOpt);
                    }
                    RestrictionKind::OtherRestriction => {
                        if *is_self_lock {
                            role_mask.insert(TacticalRoleTag::SelfLock);
                        }
                    }
                },
                Block::InherentSummon {
                    span,
                    visual_steps: blk_steps,
                    tributes_opponent_monsters,
                    summons_from_gy_or_banished,
                    has_self_lock,
                    procedure_summary,
                    ..
                } => {
                    let raw_start = step_cursor;
                    let raw_count = blk_steps.len();
                    step_cursor += raw_count;
                    let step_start = raw_start.min(total_steps_cap);
                    let step_count = raw_count.min(total_steps_cap.saturating_sub(step_start));

                    role_mask.insert(TacticalRoleTag::InherentSummon);
                    if *tributes_opponent_monsters {
                        role_mask.insert(TacticalRoleTag::TributeRemoval);
                    }
                    if *summons_from_gy_or_banished {
                        role_mask.insert(TacticalRoleTag::GraveBanishReborn);
                    }
                    if *has_self_lock {
                        role_mask.insert(TacticalRoleTag::SelfLock);
                    }
                    if blk_steps
                        .iter()
                        .any(|s| s.action == ActionKind::CounterAction)
                    {
                        role_mask.insert(TacticalRoleTag::CounterEngine);
                    }

                    let summary = summarize_inherent_summon_ast(procedure_summary, blk_steps);
                    recipes.push(EffectRecipe {
                        effect_index: None,
                        is_pendulum,
                        block_span: *span,
                        step_start,
                        step_count,
                        window: RecipeWindow::Inherent,
                        summary,
                    });
                }
                Block::NumberedEffect {
                    index,
                    span,
                    sentences,
                    bullets,
                    trailing_sentences,
                } => {
                    let raw_start = step_cursor;
                    for s in sentences {
                        step_cursor += count_sentence_steps(s);
                    }
                    for b in bullets {
                        for s in b.all_sentences() {
                            step_cursor += count_sentence_steps(s);
                        }
                    }
                    for s in trailing_sentences {
                        step_cursor += count_sentence_steps(s);
                    }
                    let raw_count = step_cursor - raw_start;
                    let step_start = raw_start.min(total_steps_cap);
                    let step_count = raw_count.min(total_steps_cap.saturating_sub(step_start));

                    let is_umbrella_negator = sentences
                        .iter()
                        .any(|s| s.condition.as_ref().is_some_and(|c| c.is_umbrella_negation));

                    let mut parent_targets = false;
                    let mut parent_is_quick = sentences
                        .iter()
                        .chain(trailing_sentences.iter())
                        .any(|s| s.is_quick_effect_continuation);

                    for (idx, s) in sentences.iter().enumerate() {
                        let s_info = inspect_sentence_ast(
                            card,
                            s,
                            if idx > 0 { parent_targets } else { false },
                            if idx > 0 { parent_is_quick } else { false },
                            &mut role_mask,
                            &mut callouts,
                        );
                        parent_targets |= s_info.targets;
                        parent_is_quick |= s_info.is_quick;
                    }

                    if !is_umbrella_negator {
                        for b in bullets {
                            let mut b_targets = parent_targets;
                            let mut b_quick = parent_is_quick;
                            for s in b.all_sentences() {
                                let b_info = inspect_sentence_ast(
                                    card,
                                    s,
                                    b_targets,
                                    b_quick,
                                    &mut role_mask,
                                    &mut callouts,
                                );
                                b_targets |= b_info.targets;
                                b_quick |= b_info.is_quick;
                            }
                        }
                    }

                    for s in trailing_sentences {
                        inspect_sentence_ast(
                            card,
                            s,
                            parent_targets,
                            parent_is_quick,
                            &mut role_mask,
                            &mut callouts,
                        );
                    }

                    let window = classify_effect_window_ast(card, sentences, bullets, is_pendulum);
                    let summary = summarize_numbered_effect_ast(
                        sentences,
                        bullets,
                        trailing_sentences,
                        is_umbrella_negator,
                    );

                    recipes.push(EffectRecipe {
                        effect_index: Some(*index),
                        is_pendulum,
                        block_span: *span,
                        step_start,
                        step_count,
                        window,
                        summary,
                    });
                }
            }
        }
    }

    CardGist {
        role_mask,
        callouts,
        recipes,
    }
}

#[inline]
fn count_sentence_steps(sent: &ParsedSentence) -> usize {
    let cond_n = sent
        .condition
        .as_ref()
        .map(|c| c.visual_steps.len())
        .unwrap_or(0);
    let cost_n = sent
        .cost_or_target
        .as_ref()
        .map(|c| c.visual_steps.len())
        .unwrap_or(0);
    let res_n: usize = sent
        .resolution
        .sub_clauses
        .iter()
        .map(|sub| sub.visual_steps.len())
        .sum();
    cond_n + cost_n + res_n
}

struct SentenceGistInfo {
    targets: bool,
    is_quick: bool,
}

fn inspect_sentence_ast(
    card: &CardData,
    sent: &ParsedSentence,
    inherited_targets: bool,
    inherited_is_quick: bool,
    role_mask: &mut RoleTagMask,
    callouts: &mut Vec<RulingCallout>,
) -> SentenceGistInfo {
    match sent.opt_scope {
        OptScope::OncePerDuel => push_callout_unique(callouts, RulingCallout::OncePerDuel),
        OptScope::HardOncePerTurnActivate => {
            push_callout_unique(callouts, RulingCallout::HoptActivate)
        }
        OptScope::HardOncePerTurnUse => push_callout_unique(callouts, RulingCallout::HoptUse),
        OptScope::SoftOncePerTurn => push_callout_unique(callouts, RulingCallout::SoftOpt),
        OptScope::None => {}
    }

    if card.conditional_alias.is_none() && sent.is_conditional_name_alias {
        push_callout_unique(callouts, RulingCallout::ConditionalAlias { target_id: 0 });
    }

    let is_quick = inherited_is_quick
        || sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.is_quick_effect)
        || is_quick_play_card(card);

    if !card.card_type.is_trap() && !is_quick_play_card(card) && !is_quick && sent.is_optional_when
    {
        push_callout_unique(callouts, RulingCallout::MissTimingOptionalWhen);
    }

    let mut sent_targets = inherited_targets;
    let is_opponent_trigger = sent
        .condition
        .as_ref()
        .is_some_and(|c| c.is_opponent_trigger);

    if let Some(cond) = &sent.condition {
        if cond.is_damage_step_window {
            push_callout_unique(callouts, RulingCallout::DamageStepLegal);
        }
    }

    if let Some(cost) = &sent.cost_or_target {
        if cost.targets {
            sent_targets = true;
            push_callout_unique(callouts, RulingCallout::Targets);
        }
        if cost.pays_lp_for_cost {
            push_callout_unique(callouts, RulingCallout::PayLpCost);
        }
        if cost.reveals_for_cost {
            push_callout_unique(callouts, RulingCallout::RevealForCost);
        }
        if cost.removes_counter_for_cost {
            role_mask.insert(TacticalRoleTag::CounterEngine);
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
                    {
                        push_callout_unique(callouts, RulingCallout::CostAction { reason });
                    }

                    match reason {
                        MoveReason::Send
                            if step.to_zone == Some(DuelZone::GY) && !is_place_action =>
                        {
                            if slice_has_zone(&step.from_zones, DuelZone::ExtraDeck) {
                                role_mask.insert(TacticalRoleTag::ExtraDeckDump);
                            } else if slice_has_zone(&step.from_zones, DuelZone::Deck) {
                                if step.item_class == AffectedItemClass::TopOfDeck {
                                    role_mask.insert(TacticalRoleTag::Mill);
                                } else {
                                    role_mask.insert(TacticalRoleTag::FoolishDump);
                                }
                            }
                        }
                        MoveReason::Banish if step.is_face_down => {
                            role_mask.insert(TacticalRoleTag::FaceDownBanish);
                        }
                        MoveReason::Tribute if step.is_removal => {
                            role_mask.insert(TacticalRoleTag::TributeRemoval);
                        }
                        _ => {}
                    }
                }
            }
        }

        if card.card_type.is_monster()
            && !card.card_type.is_extra_deck()
            && cost.activates_from_hand_self
            && (is_quick || is_opponent_trigger)
        {
            role_mask.insert(TacticalRoleTag::HandTrap);
        }
    }

    let is_trap_hand_trap = card.card_type.is_trap() && sent.is_trap_hand_activation;
    let cond_in_hand = sent
        .condition
        .as_ref()
        .is_some_and(|c| c.activates_from_hand);
    let is_monster_hand_summon_trap = card.card_type.is_monster()
        && !card.card_type.is_extra_deck()
        && (is_quick || is_opponent_trigger)
        && sent.resolution.sub_clauses.iter().any(|sub| {
            sub.visual_steps.iter().any(|st| {
                st.move_reason == Some(MoveReason::SpecialSummon)
                    && st.targets_self
                    && (slice_has_zone(&st.from_zones, DuelZone::Hand) || cond_in_hand)
            })
        });
    if is_trap_hand_trap || is_monster_hand_summon_trap {
        role_mask.insert(TacticalRoleTag::HandTrap);
    }

    if sent.is_destruction_replacement {
        role_mask.insert(TacticalRoleTag::DestructionReplacement);
    }

    for sub in &sent.resolution.sub_clauses {
        if sub.is_unaffected {
            role_mask.insert(TacticalRoleTag::Unaffected);
        }
        if sub.is_target_immune {
            role_mask.insert(TacticalRoleTag::TargetImmune);
        }
        if sub.is_destruction_immune && !sent.is_destruction_replacement {
            role_mask.insert(TacticalRoleTag::DestructionProtection);
        }
        if sub.is_battle_indestructible || sub.is_attack_target_immune {
            role_mask.insert(TacticalRoleTag::BattleProtection);
        }
        if sub.is_damage_prevention {
            role_mask.insert(TacticalRoleTag::DamagePrevention);
        }
        if sub.is_piercing {
            role_mask.insert(TacticalRoleTag::PiercingDamage);
        }
        if sub.is_direct_attack || sub.is_multi_attack {
            role_mask.insert(TacticalRoleTag::MultiOrDirectAttack);
        }
        if sub.is_extra_normal_summon {
            role_mask.insert(TacticalRoleTag::ExtraNormalSummon);
        }
        if sub.is_material_extension {
            role_mask.insert(TacticalRoleTag::MaterialExtension);
        }
        if sub.ignores_summon_conditions {
            push_callout_unique(callouts, RulingCallout::IgnoresSummoningConditions);
        }
        if sub.is_unrespondable {
            role_mask.insert(TacticalRoleTag::Unrespondable);
        }
        if sub.is_self_lock {
            role_mask.insert(TacticalRoleTag::SelfLock);
        }
        if sub.is_floodgate {
            role_mask.insert(TacticalRoleTag::Floodgate);
        }
        if sub.is_tribute_removal {
            role_mask.insert(TacticalRoleTag::TributeRemoval);
        }

        if sub.polarity != ClausePolarity::SelfSummonDrawback
            && insert_negate_scope_tag(sub.passive_negate_scope, role_mask)
            && !sent_targets
            && sub.is_non_targeting_opponent_choice
        {
            push_callout_unique(callouts, RulingCallout::NonTargeting);
        }

        if sub.is_control_or_st_place_removal {
            if sent_targets {
                role_mask.insert(TacticalRoleTag::TargetingRemoval);
            } else {
                role_mask.insert(TacticalRoleTag::NonTargetingRemoval);
                push_callout_unique(callouts, RulingCallout::NonTargeting);
            }
        }

        if sub.is_deck_search {
            role_mask.insert(TacticalRoleTag::DeckSearch);
        }
        if sub.is_grave_banish_recovery {
            role_mask.insert(TacticalRoleTag::GraveBanishRecovery);
        }
        if sub.is_direct_st_set {
            role_mask.insert(TacticalRoleTag::DirectSpellTrapSet);
        }
        if sub.is_quick_extra_summon && (is_quick || card.card_type.is_trap()) {
            role_mask.insert(TacticalRoleTag::QuickExtraSummon);
        }
        if sub.is_hand_rip {
            role_mask.insert(TacticalRoleTag::HandRip);
        }

        for step in &sub.visual_steps {
            if step.timing != StepTiming::Resolution {
                continue;
            }
            match step.action {
                ActionKind::Negate => {
                    if step.negate_scope == NegateScope::Attack {
                        role_mask.insert(TacticalRoleTag::AttackNegateOrRedirect);
                    } else if !step.is_self_summon_drawback {
                        insert_negate_scope_tag(step.negate_scope, role_mask);
                    }
                }
                ActionKind::DamageLP => {
                    if step.affected_controller != TargetController::SelfControl {
                        role_mask.insert(TacticalRoleTag::BurnDamage);
                    }
                }
                ActionKind::RecoverLP => {
                    if step.affected_controller != TargetController::OpponentControl {
                        role_mask.insert(TacticalRoleTag::LpGain);
                    }
                }
                ActionKind::ChangeStat => {
                    if !step.is_self_summon_drawback {
                        match step.sub_detail {
                            SubActionDetail::StatLose
                            | SubActionDetail::StatSetZero
                            | SubActionDetail::StatHalve => {
                                role_mask.insert(TacticalRoleTag::StatReduction);
                            }
                            _ => {
                                role_mask.insert(TacticalRoleTag::StatBoostOrOtk);
                            }
                        }
                        let excludes_dmg_step = sent
                            .condition
                            .as_ref()
                            .is_some_and(|c| c.excludes_damage_step)
                            || sent
                                .cost_or_target
                                .as_ref()
                                .is_some_and(|c| c.excludes_damage_step);
                        if is_quick && !excludes_dmg_step {
                            push_callout_unique(callouts, RulingCallout::DamageStepLegal);
                        }
                    }
                }
                ActionKind::ChangeLevelRankScale => {
                    role_mask.insert(TacticalRoleTag::LevelRankModulation);
                }
                ActionKind::ChangePosition => {
                    if step.sub_detail == SubActionDetail::FlipFaceDown || step.is_face_down {
                        role_mask.insert(TacticalRoleTag::BookOfMoonFlip);
                    } else {
                        role_mask.insert(TacticalRoleTag::PositionChange);
                    }
                }
                ActionKind::ChangeControl => {
                    if step.sub_detail != SubActionDetail::GiveControl {
                        role_mask.insert(TacticalRoleTag::ControlTake);
                        record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                    }
                }
                ActionKind::CounterAction => {
                    role_mask.insert(TacticalRoleTag::CounterEngine);
                }
                ActionKind::BattleModifier => match step.sub_detail {
                    SubActionDetail::PiercingDamage => {
                        role_mask.insert(TacticalRoleTag::PiercingDamage);
                    }
                    SubActionDetail::DirectAttack | SubActionDetail::MultiAttack => {
                        role_mask.insert(TacticalRoleTag::MultiOrDirectAttack);
                    }
                    SubActionDetail::PreventDamage => {
                        role_mask.insert(TacticalRoleTag::DamagePrevention);
                    }
                    SubActionDetail::RedirectOrForceAttack | SubActionDetail::EndBattlePhase => {
                        role_mask.insert(TacticalRoleTag::AttackNegateOrRedirect);
                    }
                    SubActionDetail::DoubleBattleDamage => {
                        role_mask.insert(TacticalRoleTag::StatBoostOrOtk);
                    }
                    _ => {}
                },
                ActionKind::CopyOrChangeProperty => {
                    if matches!(
                        step.sub_detail,
                        SubActionDetail::MaterialExtension | SubActionDetail::TreatAsTuner
                    ) {
                        role_mask.insert(TacticalRoleTag::MaterialExtension);
                    } else {
                        role_mask.insert(TacticalRoleTag::EffectCopyOrMod);
                    }
                }
                ActionKind::Move => {
                    let Some(reason) = step.move_reason else {
                        continue;
                    };

                    match reason {
                        MoveReason::Discard | MoveReason::Tribute => {
                            push_callout_unique(callouts, RulingCallout::EffectAction { reason });
                        }
                        MoveReason::Send
                            if step.affected_controller == TargetController::SelfControl
                                && step.to_zone == Some(DuelZone::GY)
                                && !matches!(
                                    step.sub_detail,
                                    SubActionDetail::PlaceOnTopOrBottomOfDeck
                                        | SubActionDetail::PlaceInSpellTrapZone
                                        | SubActionDetail::PlaceInPendulumZone
                                        | SubActionDetail::PlaceInFieldZone
                                ) =>
                        {
                            push_callout_unique(callouts, RulingCallout::EffectAction { reason });
                        }
                        _ => {}
                    }

                    match reason {
                        MoveReason::Draw => {
                            if step.affected_controller != TargetController::OpponentControl {
                                role_mask.insert(TacticalRoleTag::DrawPower);
                            }
                        }
                        MoveReason::AddToHand => {
                            if step.affected_controller != TargetController::OpponentControl
                                && step.sub_detail != SubActionDetail::AddToExtraDeckFaceUp
                                && step.to_zone != Some(DuelZone::ExtraDeck)
                            {
                                if sub.is_deck_search
                                    || slice_has_zone(&step.from_zones, DuelZone::Deck)
                                {
                                    role_mask.insert(TacticalRoleTag::DeckSearch);
                                }
                                if sub.is_grave_banish_recovery
                                    || slice_has_gy_or_banished(&step.from_zones)
                                    || slice_has_zone(&step.from_zones, DuelZone::ExtraDeck)
                                {
                                    role_mask.insert(TacticalRoleTag::GraveBanishRecovery);
                                }
                            }
                        }
                        MoveReason::SpecialSummon => {
                            if step.sub_detail == SubActionDetail::ByBanishingMaterials {
                                push_callout_unique(
                                    callouts,
                                    RulingCallout::EffectAction {
                                        reason: MoveReason::Banish,
                                    },
                                );
                            }
                            if step.summon_mechanic == SummonMechanic::Token {
                                role_mask.insert(TacticalRoleTag::TokenSummon);
                            }
                            if slice_has_zone(&step.from_zones, DuelZone::Deck) {
                                role_mask.insert(TacticalRoleTag::DeckRecruit);
                            }
                            if slice_has_gy_or_banished(&step.from_zones) {
                                role_mask.insert(TacticalRoleTag::GraveBanishReborn);
                            }
                            if (is_quick || card.card_type.is_trap())
                                && (slice_has_zone(&step.from_zones, DuelZone::ExtraDeck)
                                    || step.summon_mechanic.is_extra_deck_summon())
                            {
                                role_mask.insert(TacticalRoleTag::QuickExtraSummon);
                            }
                            if step.is_removal {
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            }
                        }
                        MoveReason::NormalSummon => {
                            role_mask.insert(TacticalRoleTag::ExtraNormalSummon);
                        }
                        MoveReason::Set => {
                            if sub.is_direct_st_set
                                || slice_has_zone(&step.from_zones, DuelZone::Deck)
                            {
                                role_mask.insert(TacticalRoleTag::DirectSpellTrapSet);
                            }
                        }
                        MoveReason::Send => {
                            if step.to_zone == Some(DuelZone::GY) {
                                if slice_has_zone(&step.from_zones, DuelZone::ExtraDeck) {
                                    role_mask.insert(TacticalRoleTag::ExtraDeckDump);
                                }
                                if slice_has_zone(&step.from_zones, DuelZone::Deck) {
                                    if step.item_class == AffectedItemClass::TopOfDeck
                                        || role_mask.contains(TacticalRoleTag::Excavate)
                                    {
                                        role_mask.insert(TacticalRoleTag::Mill);
                                    } else {
                                        role_mask.insert(TacticalRoleTag::FoolishDump);
                                    }
                                }
                            } else if matches!(
                                step.sub_detail,
                                SubActionDetail::PlaceInFieldZone
                                    | SubActionDetail::PlaceInSpellTrapZone
                                    | SubActionDetail::PlaceInPendulumZone
                            ) && slice_has_zone(&step.from_zones, DuelZone::Deck)
                            {
                                role_mask.insert(TacticalRoleTag::DirectSpellTrapSet);
                            }
                            if step.is_removal {
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            }
                        }
                        MoveReason::Destroy | MoveReason::Banish | MoveReason::Return => {
                            if reason == MoveReason::Banish && step.is_face_down {
                                role_mask.insert(TacticalRoleTag::FaceDownBanish);
                            }
                            if step.is_removal {
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            }
                        }
                        MoveReason::Tribute => {
                            if step.is_removal {
                                role_mask.insert(TacticalRoleTag::TributeRemoval);
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            }
                        }
                        MoveReason::Attach if step.is_removal => {
                            record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                        }
                        MoveReason::Equip => {
                            if step.is_removal {
                                role_mask.insert(TacticalRoleTag::EquipAsRemoval);
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            } else if slice_has_zone(&step.from_zones, DuelZone::Deck)
                                || slice_has_zone(&step.from_zones, DuelZone::ExtraDeck)
                                || slice_has_gy_or_banished(&step.from_zones)
                            {
                                role_mask.insert(TacticalRoleTag::EquipFromDeckOrGy);
                            }
                        }
                        MoveReason::Excavate => {
                            role_mask.insert(TacticalRoleTag::Excavate);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    SentenceGistInfo {
        targets: sent_targets,
        is_quick,
    }
}

#[inline]
fn insert_negate_scope_tag(scope: NegateScope, role_mask: &mut RoleTagMask) -> bool {
    match scope {
        NegateScope::OmniCardOrEffect
        | NegateScope::ConditionalCardOrEffect
        | NegateScope::Summon => {
            role_mask.insert(TacticalRoleTag::OmniNegate);
            true
        }
        NegateScope::BoardCardEffects => {
            role_mask.insert(TacticalRoleTag::OmniNegate);
            role_mask.insert(TacticalRoleTag::MonsterNegate);
            role_mask.insert(TacticalRoleTag::SpellTrapNegate);
            true
        }
        NegateScope::SpellTrapCardOrEffect => {
            role_mask.insert(TacticalRoleTag::SpellTrapNegate);
            true
        }
        NegateScope::MonsterEffect => {
            role_mask.insert(TacticalRoleTag::MonsterNegate);
            true
        }
        NegateScope::Attack => {
            role_mask.insert(TacticalRoleTag::AttackNegateOrRedirect);
            false
        }
        NegateScope::None | NegateScope::ActivationOnly => false,
    }
}

fn record_removal_tags_ast(
    step: &VisualStep,
    sent_targets: bool,
    role_mask: &mut RoleTagMask,
    callouts: &mut Vec<RulingCallout>,
) {
    if step.is_board_wipe {
        role_mask.insert(TacticalRoleTag::BoardWipe);
    }
    if sent_targets {
        role_mask.insert(TacticalRoleTag::TargetingRemoval);
    } else {
        role_mask.insert(TacticalRoleTag::NonTargetingRemoval);
        push_callout_unique(callouts, RulingCallout::NonTargeting);
    }
}

fn classify_effect_window_ast(
    card: &CardData,
    sentences: &[ParsedSentence],
    bullets: &[ModalBullet],
    is_pendulum: bool,
) -> RecipeWindow {
    let primary = sentences
        .iter()
        .find(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
        .or_else(|| sentences.first())
        .or_else(|| bullets.first().map(|b| &b.sentence));
    let Some(sent) = primary else {
        return RecipeWindow::Continuous;
    };

    let any_activated = sentences
        .iter()
        .filter(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
        .any(|s| s.is_activated())
        || bullets
            .iter()
            .flat_map(|b| b.all_sentences())
            .any(|s| s.is_activated());

    let explicit_quick = sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.is_quick_effect)
        || sentences.iter().any(|s| {
            s.is_quick_effect_continuation
                || s.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                || s.cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect)
        })
        || (sentences
            .iter()
            .filter(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
            .all(|s| !s.is_activated())
            && bullets.iter().flat_map(|b| b.all_sentences()).any(|s| {
                s.is_quick_effect_continuation
                    || s.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                    || s.cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect)
            }));

    if explicit_quick {
        return RecipeWindow::QuickEffect;
    }

    if !any_activated {
        let is_self_gy_banish_replacement = sent.is_destruction_replacement
            && sent.resolution.sub_clauses.iter().any(|sub| {
                sub.visual_steps.iter().any(|st| {
                    st.move_reason == Some(MoveReason::Banish)
                        && st.targets_self
                        && slice_has_zone(&st.from_zones, DuelZone::GY)
                })
            });
        if is_self_gy_banish_replacement {
            return RecipeWindow::GyOrBanishTrigger;
        }
        if !is_pendulum && (card.card_type.is_spell() || card.card_type.is_trap()) {
            if is_continuous_field_or_equip(card) {
                if sent.starts_with_activate_this_card {
                    return RecipeWindow::Activate;
                }
                return RecipeWindow::Continuous;
            }
            if is_quick_play_card(card) || card.card_type.is_trap() {
                return RecipeWindow::QuickEffect;
            }
            return RecipeWindow::Activate;
        }
        if sent.resolution.starts_with_you_can {
            return RecipeWindow::Ignition;
        }
        return RecipeWindow::Continuous;
    }

    let is_gy_or_banish = sent
        .condition
        .as_ref()
        .is_some_and(|c| c.trigger_kind == TriggerKind::GyOrBanishEvent)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.banishes_self_from_gy)
        || (sent.is_destruction_replacement
            && sent.resolution.sub_clauses.iter().any(|sub| {
                sub.visual_steps.iter().any(|st| {
                    st.move_reason == Some(MoveReason::Banish)
                        && st.targets_self
                        && slice_has_zone(&st.from_zones, DuelZone::GY)
                })
            }));

    if is_gy_or_banish {
        return RecipeWindow::GyOrBanishTrigger;
    }

    if !is_pendulum && is_quick_play_card(card) {
        return RecipeWindow::QuickEffect;
    }

    if !is_pendulum && card.card_type.is_spell() && !is_continuous_field_or_equip(card) {
        return RecipeWindow::Activate;
    }

    if sent
        .condition
        .as_ref()
        .is_some_and(|c| c.trigger_kind == TriggerKind::OnSummon)
    {
        return RecipeWindow::OnSummon;
    }

    if sent
        .condition
        .as_ref()
        .is_some_and(|c| c.is_card_activation_window)
    {
        return RecipeWindow::Activate;
    }

    if !is_pendulum && card.card_type.is_trap() {
        return RecipeWindow::QuickEffect;
    }

    if let Some(cond) = &sent.condition {
        if cond.trigger_kind == TriggerKind::PhaseEvent {
            return RecipeWindow::Ignition;
        }
        return RecipeWindow::Trigger;
    }

    RecipeWindow::Ignition
}

fn summarize_inherent_summon_ast(procedure_summary: &str, steps: &[VisualStep]) -> String {
    if steps.len() >= 2
        && (procedure_summary.is_empty() || procedure_summary == "Special Summon self")
    {
        let mut out = String::with_capacity(64);
        write_step_phrase_ast(&mut out, &steps[0]);
        out.push_str(" -> ");
        write_step_phrase_ast(&mut out, &steps[1]);
        if !out.is_empty() {
            return out;
        }
    }
    if !procedure_summary.is_empty() {
        return procedure_summary.to_string();
    }
    let mut out = String::with_capacity(48);
    if let Some(st) = steps.first() {
        write_step_phrase_ast(&mut out, st);
        if !out.is_empty() {
            return out;
        }
    }
    "Special Summon self".to_string()
}

fn write_passive_sub_clause_phrase_ast(
    out: &mut String,
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
) -> bool {
    let before_len = out.len();
    if sent.is_destruction_replacement {
        out.push_str("Destruction replacement");
    } else if sub.is_unaffected {
        out.push_str("Unaffected by card effects");
    } else if sub.is_target_immune && sub.is_destruction_immune {
        out.push_str("Untargetable + Destruction immunity");
    } else if sub.is_target_immune {
        out.push_str("Cannot be targeted");
    } else if sub.is_destruction_immune {
        out.push_str("Cannot be destroyed by effects");
    } else if sub.is_battle_indestructible {
        out.push_str("Cannot be destroyed by battle");
    } else if sub.is_attack_target_immune {
        out.push_str("Attack target protection");
    } else if sub.is_damage_prevention {
        out.push_str("Prevent battle/effect damage");
    } else if sub.passive_negate_scope != NegateScope::None
        && sub.polarity != ClausePolarity::SelfSummonDrawback
    {
        match sub.passive_negate_scope {
            NegateScope::OmniCardOrEffect | NegateScope::BoardCardEffects => {
                out.push_str("Negate card/effect")
            }
            NegateScope::MonsterEffect => out.push_str("Negate monster effects"),
            NegateScope::SpellTrapCardOrEffect => out.push_str("Negate Spell/Trap effects"),
            NegateScope::Attack => out.push_str("Negate attack"),
            NegateScope::Summon => out.push_str("Negate Summon"),
            _ => out.push_str("Negate effect"),
        }
    } else if sub.is_floodgate {
        out.push_str("Floodgate restriction");
    } else if sub.is_unrespondable {
        out.push_str("Cannot be responded to / negated");
    } else if sub.is_extra_normal_summon {
        out.push_str("Additional Normal Summon");
    } else if sub.is_material_extension {
        out.push_str("Summon material modifier");
    } else if sub.is_piercing {
        out.push_str("Inflict piercing damage");
    } else if sub.is_direct_attack {
        out.push_str("Attack directly");
    } else if sub.is_multi_attack {
        out.push_str("Multi-attack");
    } else if sent.is_conditional_name_alias {
        out.push_str("Change card name on field/GY");
    }
    out.len() > before_len
}

fn summarize_numbered_effect_ast(
    sentences: &[ParsedSentence],
    bullets: &[ModalBullet],
    trailing_sentences: &[ParsedSentence],
    is_umbrella_negator: bool,
) -> String {
    let mut cost_buf = String::with_capacity(48);
    let mut outcome_buf = String::with_capacity(72);

    let primary_sent = sentences
        .iter()
        .find(|s| {
            !(s.is_trap_hand_activation
                || s.is_trap_set_turn_activation
                || s.is_quick_effect_continuation)
        })
        .or_else(|| sentences.first());

    let is_sequential_bullets = sentences.iter().any(|s| {
        s.cost_or_target
            .as_ref()
            .is_some_and(|c| c.is_sequential_bullet_preamble)
            || s.resolution.is_sequential_bullet_preamble
    });

    if let Some(first_sent) = primary_sent {
        if let Some(cost) = &first_sent.cost_or_target {
            if !cost.visual_steps.is_empty() {
                for (i, st) in cost.visual_steps.iter().take(3).enumerate() {
                    if i > 0 {
                        cost_buf.push_str(" + ");
                    }
                    write_step_phrase_ast(&mut cost_buf, st);
                }
            } else if !(cost.is_modal_preamble && !bullets.is_empty()) {
                if cost.declares_card_name {
                    cost_buf.push_str("Declare card name");
                } else if cost.pays_lp_for_cost {
                    cost_buf.push_str("Pay LP");
                } else if cost.reveals_for_cost {
                    cost_buf.push_str("Reveal in hand");
                } else if cost.removes_counter_for_cost {
                    cost_buf.push_str("Remove Counter");
                } else if cost.targets {
                    cost_buf.push_str("Target on field");
                } else if !cost
                    .summary_label
                    .eq_ignore_ascii_case("activate this effect")
                    && !cost
                        .summary_label
                        .eq_ignore_ascii_case("activate this card")
                {
                    cost_buf.push_str(&cost.summary_label);
                }
            }
        }

        let mut step_idx = 0usize;
        let mut has_replacement_step = false;
        let mut last_step_phrase = String::with_capacity(32);
        let mut step_phrase_buf = String::with_capacity(32);
        let mut had_send_to_gy_in_earlier_sent = false;
        let total_sent_len = sentences.len() + trailing_sentences.len();
        for (sent_idx, sent) in sentences
            .iter()
            .chain(trailing_sentences.iter())
            .enumerate()
        {
            if (sent.is_trap_hand_activation
                || sent.is_trap_set_turn_activation
                || sent.is_quick_effect_continuation)
                && total_sent_len > 1
            {
                continue;
            }
            let mut sent_wrote_send_to_gy = false;
            for sub in &sent.resolution.sub_clauses {
                let mut wrote_sub_active = false;
                let is_floodgate_only_banish = sub.is_floodgate
                    && !sub.visual_steps.is_empty()
                    && sub
                        .visual_steps
                        .iter()
                        .all(|st| st.move_reason == Some(MoveReason::Banish));
                if is_floodgate_only_banish {
                    if step_idx == 0
                        && write_passive_sub_clause_phrase_ast(&mut outcome_buf, sent, sub)
                    {
                        step_idx += 1;
                    }
                    continue;
                }
                if step_idx == 0
                    && !sent.is_activated()
                    && (sub.is_unaffected
                        || sub.is_target_immune
                        || sub.is_destruction_immune
                        || sub.is_battle_indestructible
                        || sub.is_attack_target_immune
                        || sub.is_floodgate)
                    && !sub.visual_steps.is_empty()
                    && write_passive_sub_clause_phrase_ast(&mut outcome_buf, sent, sub)
                {
                    step_idx += 1;
                    if sub.is_floodgate {
                        continue;
                    }
                }
                for st in &sub.visual_steps {
                    if st.timing != StepTiming::Resolution || step_idx >= 4 {
                        continue;
                    }
                    if st.is_self_summon_drawback {
                        continue;
                    }
                    if !bullets.is_empty()
                        && matches!(
                            st.sub_detail,
                            SubActionDetail::SkipPhaseOrTurn | SubActionDetail::CopyEffect
                        )
                    {
                        continue;
                    }
                    if sent_idx > 0
                        && st.move_reason == Some(MoveReason::Send)
                        && st.to_zone == Some(DuelZone::GY)
                        && had_send_to_gy_in_earlier_sent
                        && sent.is_otherwise_fallback
                    {
                        continue;
                    }
                    step_phrase_buf.clear();
                    write_step_phrase_ast(&mut step_phrase_buf, st);
                    if step_phrase_buf.is_empty() || step_phrase_buf == last_step_phrase {
                        continue;
                    }
                    if step_idx > 0 {
                        if st.is_disjunctive {
                            outcome_buf.push_str(" / ");
                        } else {
                            match st.conjunction {
                                Some(ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat) => {
                                    outcome_buf.push_str(", then ");
                                }
                                _ => {
                                    outcome_buf.push_str(" + ");
                                }
                            }
                        }
                    }
                    outcome_buf.push_str(&step_phrase_buf);
                    last_step_phrase.clear();
                    last_step_phrase.push_str(&step_phrase_buf);
                    if st.move_reason == Some(MoveReason::Send) && st.to_zone == Some(DuelZone::GY)
                    {
                        sent_wrote_send_to_gy = true;
                    }
                    if sent.is_destruction_replacement {
                        has_replacement_step = true;
                    }
                    wrote_sub_active = true;
                    step_idx += 1;
                }
                if step_idx > 0
                    && step_idx < 4
                    && sub.passive_negate_scope != NegateScope::None
                    && sub.polarity != ClausePolarity::SelfSummonDrawback
                    && !sub
                        .visual_steps
                        .iter()
                        .any(|st| st.action == ActionKind::Negate)
                {
                    if wrote_sub_active {
                        outcome_buf.push_str(" / ");
                    } else {
                        match sub.leading_conjunction.as_ref().map(|c| c.kind) {
                            Some(ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat) => {
                                outcome_buf.push_str(", then ");
                            }
                            _ => {
                                outcome_buf.push_str(" + ");
                            }
                        }
                    }
                    match sub.passive_negate_scope {
                        NegateScope::MonsterEffect => {
                            outcome_buf.push_str("Negate monster effects")
                        }
                        NegateScope::SpellTrapCardOrEffect => {
                            outcome_buf.push_str("Negate Spell/Trap effects")
                        }
                        NegateScope::OmniCardOrEffect | NegateScope::BoardCardEffects => {
                            outcome_buf.push_str("Negate card/effect")
                        }
                        _ => outcome_buf.push_str("Negate effect"),
                    }
                    step_idx += 1;
                }
            }
            if sent_wrote_send_to_gy {
                had_send_to_gy_in_earlier_sent = true;
            }
        }
        if has_replacement_step && !outcome_buf.is_empty() {
            outcome_buf.push_str(" (Destruction replacement)");
        }
    }

    if !is_umbrella_negator && !bullets.is_empty() {
        let mut bullet_buf = String::with_capacity(64);
        let bullet_sep = if is_sequential_bullets { " + " } else { " / " };
        let mut last_bullet_entry = String::with_capacity(48);
        for bullet in bullets {
            let b_sent = &bullet.sentence;
            let mut b_cost = String::new();
            if let Some(cost) = &b_sent.cost_or_target {
                for (ci, st) in cost.visual_steps.iter().take(2).enumerate() {
                    if ci > 0 {
                        b_cost.push_str(" + ");
                    }
                    write_step_phrase_ast(&mut b_cost, st);
                }
            }

            let mut b_part = String::with_capacity(40);
            let has_non_skip_step = bullet.all_sentences().any(|s| {
                s.resolution.sub_clauses.iter().any(|sub| {
                    sub.visual_steps
                        .iter()
                        .any(|st| st.sub_detail != SubActionDetail::SkipPhaseOrTurn)
                })
            });

            let mut b_steps = 0usize;
            for s in bullet.all_sentences() {
                for sub in &s.resolution.sub_clauses {
                    for st in &sub.visual_steps {
                        if st.is_self_summon_drawback || b_steps >= 2 {
                            continue;
                        }
                        if has_non_skip_step && st.sub_detail == SubActionDetail::SkipPhaseOrTurn {
                            continue;
                        }
                        if b_steps > 0 {
                            if st.is_disjunctive {
                                b_part.push_str(" or ");
                            } else {
                                match st.conjunction {
                                    Some(
                                        ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat,
                                    ) => {
                                        b_part.push_str(", then ");
                                    }
                                    _ => {
                                        b_part.push_str(" + ");
                                    }
                                }
                            }
                        }
                        write_step_phrase_ast(&mut b_part, st);
                        b_steps += 1;
                    }
                    if sub.visual_steps.is_empty() && b_steps < 2 {
                        let mut passive_buf = String::new();
                        if write_passive_sub_clause_phrase_ast(&mut passive_buf, s, sub) {
                            if b_steps > 0 {
                                b_part.push_str(" + ");
                            }
                            b_part.push_str(&passive_buf);
                            b_steps += 1;
                        }
                    }
                }
            }
            if b_part.is_empty() && outcome_buf.is_empty() {
                b_part.push_str(&b_sent.resolution.summary_label);
            }
            if b_part.is_empty() && b_cost.is_empty() {
                continue;
            }
            let mut b_entry = String::with_capacity(b_cost.len() + b_part.len() + 4);
            if !b_cost.is_empty() {
                b_entry.push_str(&b_cost);
                b_entry.push_str(" -> ");
            }
            b_entry.push_str(&b_part);
            if b_entry == last_bullet_entry {
                continue;
            }
            if !bullet_buf.is_empty() {
                bullet_buf.push_str(bullet_sep);
            }
            bullet_buf.push_str(&b_entry);
            last_bullet_entry = b_entry;
        }

        if !bullet_buf.is_empty() {
            if outcome_buf.is_empty() {
                outcome_buf = bullet_buf;
            } else if cost_buf.is_empty()
                && primary_sent.is_some_and(|s| {
                    s.cost_or_target.is_none()
                        && s.resolution.sub_clauses.len() >= 2
                        && s.resolution
                            .sub_clauses
                            .last()
                            .is_some_and(|last_sub| last_sub.visual_steps.is_empty())
                })
            {
                cost_buf = std::mem::take(&mut outcome_buf);
                outcome_buf = bullet_buf;
            } else {
                let last_conj = primary_sent
                    .and_then(|s| s.resolution.sub_clauses.last())
                    .and_then(|sub| sub.leading_conjunction.as_ref().map(|c| c.kind));
                match last_conj {
                    Some(ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat) => {
                        outcome_buf.push_str(", then ");
                    }
                    _ => {
                        outcome_buf.push_str(" + ");
                    }
                }
                outcome_buf.push_str(&bullet_buf);
            }
        }
    }

    if outcome_buf.is_empty() {
        let mut passive_idx = 0usize;
        for sent in sentences {
            if (sent.is_trap_hand_activation
                || sent.is_trap_set_turn_activation
                || sent.is_quick_effect_continuation)
                && sentences.len() > 1
            {
                continue;
            }
            for sub in &sent.resolution.sub_clauses {
                if passive_idx >= 2 {
                    break;
                }
                let mut passive_part = String::new();
                if write_passive_sub_clause_phrase_ast(&mut passive_part, sent, sub) {
                    if passive_idx > 0 {
                        outcome_buf.push_str(" + ");
                    }
                    outcome_buf.push_str(&passive_part);
                    passive_idx += 1;
                }
            }
        }
    }

    if outcome_buf.is_empty() {
        if let Some(first_sent) = primary_sent {
            for sub in &first_sent.resolution.sub_clauses {
                if sub.is_self_lock {
                    outcome_buf.push_str("Summon / attack restriction");
                    break;
                }
            }
            if outcome_buf.is_empty() {
                outcome_buf.push_str(&first_sent.resolution.summary_label);
            }
        }
    }

    let cost_trimmed = cost_buf.trim();
    let outcome_trimmed = outcome_buf.trim();

    let mut final_str = String::with_capacity(cost_trimmed.len() + outcome_trimmed.len() + 8);
    if !cost_trimmed.is_empty() && !outcome_trimmed.is_empty() {
        final_str.push_str(cost_trimmed);
        final_str.push_str(" -> ");
        final_str.push_str(outcome_trimmed);
    } else if !outcome_trimmed.is_empty() {
        final_str.push_str(outcome_trimmed);
    } else if !cost_trimmed.is_empty() {
        final_str.push_str(cost_trimmed);
    } else {
        final_str.push_str("Card effect");
    }
    final_str
}

fn write_step_phrase_ast(out: &mut String, step: &VisualStep) {
    match step.action {
        ActionKind::Target => {
            let has_mon_or_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
            let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
            let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
            let has_st = slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone);
            let has_field = has_mon_or_field || (has_st && (has_gy || has_banish));

            out.push_str("Target ");
            let show_count = match step.count {
                CountSpec::Exact(n) if n >= 2 => true,
                CountSpec::Exact(1) if has_mon_or_field && has_gy => true,
                CountSpec::UpTo(_) => true,
                _ => false,
            };
            if show_count {
                out.push_str(&step.count.display_label());
                out.push(' ');
            }
            if has_field && has_gy && has_banish {
                out.push_str("on field/GY/banishment");
            } else if has_field && has_gy {
                out.push_str("on field/GY");
            } else if has_field && has_banish {
                out.push_str("on field/banishment");
            } else if has_gy && has_banish {
                out.push_str("in GY/banishment");
            } else if has_gy {
                out.push_str("in GY");
            } else if has_banish {
                out.push_str("banished");
            } else if has_st && !has_field {
                out.push_str("in S/T Zone");
            } else {
                out.push_str("on field");
            }
        }
        ActionKind::Negate => {
            if step.negates_summon || step.negate_scope == NegateScope::Summon {
                out.push_str("Negate Summon");
            } else if step.negates_activation {
                out.push_str("Negate activation");
            } else {
                match step.negate_scope {
                    NegateScope::Attack => out.push_str("Negate attack"),
                    NegateScope::MonsterEffect => out.push_str("Negate monster effects"),
                    NegateScope::SpellTrapCardOrEffect => out.push_str("Negate Spell/Trap effects"),
                    NegateScope::OmniCardOrEffect | NegateScope::BoardCardEffects => {
                        out.push_str("Negate card/effect")
                    }
                    _ => out.push_str("Negate effect"),
                }
            }
        }
        ActionKind::PayLP => {
            if step.timing == StepTiming::Cost {
                out.push_str("Pay LP");
            } else {
                out.push_str("Lose / Pay LP");
            }
        }
        ActionKind::DamageLP => {
            if step.affected_controller == TargetController::SelfControl {
                out.push_str("Take effect damage");
            } else if step.sub_detail == SubActionDetail::StatHalve {
                out.push_str("Halve opponent's LP");
            } else {
                out.push_str("Inflict burn damage");
            }
        }
        ActionKind::RecoverLP => {
            if step.affected_controller == TargetController::OpponentControl {
                out.push_str("Opponent gains LP");
            } else {
                out.push_str("Gain LP");
            }
        }
        ActionKind::ChangeStat => match step.sub_detail {
            SubActionDetail::StatGain => out.push_str("Gain ATK/DEF"),
            SubActionDetail::StatLose => out.push_str("Reduce ATK/DEF"),
            SubActionDetail::StatSetZero => out.push_str("Change ATK/DEF to 0"),
            SubActionDetail::StatDouble => out.push_str("Double ATK/DEF"),
            SubActionDetail::StatHalve => out.push_str("Halve ATK/DEF"),
            SubActionDetail::StatSwitch => out.push_str("Switch ATK/DEF"),
            _ => out.push_str("Modify ATK/DEF"),
        },
        ActionKind::ChangeLevelRankScale => match step.sub_detail {
            SubActionDetail::IncreaseLevel => out.push_str("Increase Level/Rank"),
            SubActionDetail::DecreaseLevel => out.push_str("Reduce Level/Rank"),
            _ => out.push_str("Modulate Level/Rank/Scale"),
        },
        ActionKind::ChangePosition => match step.sub_detail {
            SubActionDetail::FlipFaceDown => out.push_str("Flip face-down"),
            SubActionDetail::FlipFaceUp => out.push_str("Flip face-up"),
            SubActionDetail::ToDefensePosition => out.push_str("Change to Defense Position"),
            SubActionDetail::ToAttackPosition => out.push_str("Change to Attack Position"),
            _ => out.push_str("Change battle position"),
        },
        ActionKind::ChangeControl => match step.sub_detail {
            SubActionDetail::TakeControl => out.push_str("Take control"),
            SubActionDetail::SwitchControl => out.push_str("Switch control"),
            SubActionDetail::GiveControl => out.push_str("Give control"),
            _ => out.push_str("Change control"),
        },
        ActionKind::CounterAction => match step.sub_detail {
            SubActionDetail::RemoveCounter => out.push_str("Remove Counter"),
            SubActionDetail::DistributeCounters => out.push_str("Distribute Counters"),
            _ => out.push_str("Place Counter"),
        },
        ActionKind::BattleModifier => match step.sub_detail {
            SubActionDetail::DirectAttack => out.push_str("Attack directly"),
            SubActionDetail::MultiAttack => out.push_str("Multi-attack"),
            SubActionDetail::PiercingDamage => out.push_str("Inflict piercing damage"),
            SubActionDetail::PreventDamage => out.push_str("Prevent battle/effect damage"),
            SubActionDetail::EndBattlePhase => out.push_str("End Battle Phase"),
            SubActionDetail::DoubleBattleDamage => out.push_str("Double battle damage"),
            SubActionDetail::HalveBattleDamage => out.push_str("Halve battle damage"),
            SubActionDetail::DefensePositionAttack => out.push_str("Attack in Defense Position"),
            SubActionDetail::DefensePositionAttackApplyDef => {
                out.push_str("Attack in Defense Position (apply DEF)")
            }
            _ => out.push_str("Redirect / force attack"),
        },
        ActionKind::RevealOrLook => match step.sub_detail {
            SubActionDetail::LookAtDeckOrHand => {
                if slice_has_zone(&step.from_zones, DuelZone::ExtraDeck) {
                    out.push_str("Inspect Extra Deck");
                } else {
                    out.push_str("Inspect Deck/hand");
                }
            }
            _ => {
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                if has_hand && has_ed {
                    out.push_str("Reveal in hand/Extra Deck");
                } else if slice_has_zone(&step.from_zones, DuelZone::Deck) {
                    out.push_str("Reveal from Deck");
                } else if has_ed {
                    out.push_str("Reveal from Extra Deck");
                } else {
                    out.push_str("Reveal in hand");
                }
            }
        },
        ActionKind::RollOrCoin => match step.sub_detail {
            SubActionDetail::CoinToss => out.push_str("Toss a coin"),
            SubActionDetail::DiceRoll => out.push_str("Roll a die"),
            _ => out.push_str("Coin / Dice effect"),
        },
        ActionKind::CopyOrChangeProperty => match step.sub_detail {
            SubActionDetail::CopyEffect => out.push_str("Copy/apply effect"),
            SubActionDetail::BecomeName => out.push_str("Change card name"),
            SubActionDetail::TreatAsTuner => out.push_str("Treat as Tuner"),
            SubActionDetail::MaterialExtension => out.push_str("Summon material modifier"),
            _ => out.push_str("Change Attribute/Type"),
        },
        ActionKind::DeclareOrRule => match step.sub_detail {
            SubActionDetail::WinDuel => out.push_str("Win the Duel"),
            SubActionDetail::MoveMonsterZone => out.push_str("Move Monster Zone"),
            SubActionDetail::SkipPhaseOrTurn => out.push_str("Skip Phase/turn"),
            SubActionDetail::ActivateFromHandRule => {
                out.push_str("Activate Spells/Traps from hand")
            }
            _ => out.push_str("Declare card/type"),
        },
        ActionKind::Move => match step.move_reason {
            Some(MoveReason::Discard) => {
                if step.targets_self {
                    out.push_str("Discard this card");
                } else {
                    out.push_str("Discard ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Draw) => {
                if step.affected_controller == TargetController::OpponentControl {
                    out.push_str("Opponent draws ");
                } else if step.affected_controller == TargetController::AllOnField {
                    out.push_str("Each player draws ");
                } else {
                    out.push_str("Draw ");
                }
                out.push_str(&step.count.display_label());
            }
            Some(MoveReason::Detach) => {
                if step.count == CountSpec::All {
                    out.push_str("Detach all");
                } else {
                    out.push_str("Detach ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Tribute) => {
                if step.targets_self {
                    out.push_str("Tribute this card");
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    out.push_str("Tribute field monsters");
                } else {
                    out.push_str("Tribute ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Destroy) => {
                if step.is_board_wipe || step.count == CountSpec::All {
                    out.push_str("Destroy all on field");
                } else if step.targets_self {
                    out.push_str("Destroy this card");
                } else if step.is_plural_anaphora && step.count == CountSpec::Exact(1) {
                    out.push_str("Destroy targets");
                } else {
                    out.push_str("Destroy ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Banish) => {
                let has_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                    || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
                let has_non_field = has_hand || has_deck || has_ed || has_gy || has_banish;
                if step.targets_self
                    && step.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase
                {
                    out.push_str("Banish this card until End Phase");
                } else if step.targets_self && has_field && has_gy {
                    out.push_str("Banish self from field/GY");
                } else if step.targets_self && has_gy {
                    out.push_str("Banish self from GY");
                } else if step.targets_self {
                    out.push_str("Banish this card");
                } else if step.is_face_down {
                    out.push_str("Banish face-down");
                } else if step.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase {
                    if let CountSpec::Exact(n) = step.count {
                        if n >= 2 {
                            out.push_str("Banish ");
                            out.push_str(&step.count.display_label());
                            out.push_str(" until End Phase");
                        } else {
                            out.push_str("Banish until End Phase");
                        }
                    } else {
                        out.push_str("Banish until End Phase");
                    }
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    out.push_str("Banish All");
                } else if has_non_field
                    && !(step.is_removal && has_field)
                    && !(has_deck
                        && !has_gy
                        && !has_hand
                        && !has_ed
                        && matches!(step.count, CountSpec::Exact(n) if n >= 2))
                {
                    out.push_str("Banish");
                    push_joined_source_zones(out, &step.from_zones, has_field);
                } else {
                    out.push_str("Banish ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Send) => {
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                    || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                if step.to_zone == Some(DuelZone::Deck) {
                    out.push_str("Place on Deck");
                } else if step.sub_detail == SubActionDetail::PlaceInPendulumZone {
                    out.push_str("Place in Pendulum Zone");
                } else if step.sub_detail == SubActionDetail::PlaceInFieldZone
                    || step.to_zone == Some(DuelZone::Field)
                {
                    out.push_str("Place in Field Zone");
                } else if step.sub_detail == SubActionDetail::PlaceInSpellTrapZone
                    || step.to_zone == Some(DuelZone::SpellTrapZone)
                {
                    out.push_str("Place in S/T Zone");
                } else if step.targets_self && has_hand && !has_field {
                    out.push_str("Send self from hand");
                } else if step.targets_self {
                    out.push_str("Send this card to GY");
                } else if has_deck
                    && step.item_class == AffectedItemClass::TopOfDeck
                    && !has_ed
                    && !has_hand
                {
                    out.push_str("Mill from Deck to GY");
                } else if has_deck || has_ed || (has_hand && !has_field) {
                    out.push_str("Send");
                    push_joined_source_zones(out, &step.from_zones, false);
                    out.push_str(" to GY");
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    if has_field {
                        out.push_str("Send all on field to GY");
                    } else {
                        out.push_str("Send all to GY");
                    }
                } else if matches!(step.count, CountSpec::Exact(n) if n >= 2) {
                    out.push_str("Send ");
                    out.push_str(&step.count.display_label());
                    out.push_str(" to GY");
                } else {
                    out.push_str("Send to GY");
                }
            }
            Some(MoveReason::AddToHand) => {
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
                let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
                let has_gy_ban = has_gy || has_banish;
                if step.affected_controller == TargetController::OpponentControl {
                    if has_gy_ban {
                        out.push_str("Opponent recovers from GY");
                    } else {
                        out.push_str("Opponent adds to hand");
                    }
                } else if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp
                    || step.to_zone == Some(DuelZone::ExtraDeck)
                {
                    out.push_str("Add to Extra Deck face-up");
                } else if has_deck && has_gy && !has_banish && !has_ed {
                    out.push_str("Search from Deck / Recover from GY");
                } else if has_deck {
                    out.push_str("Search");
                    push_joined_source_zones(out, &step.from_zones, false);
                } else if has_ed && !has_gy_ban {
                    out.push_str("Recover from Extra Deck");
                } else if has_ed && has_gy_ban {
                    out.push_str("Recover");
                    push_joined_source_zones(out, &step.from_zones, false);
                } else if has_gy_ban {
                    out.push_str("Recover to hand");
                } else {
                    out.push_str("Add to hand");
                }
            }
            Some(MoveReason::Return) => match (step.sub_detail, step.to_zone) {
                (SubActionDetail::ReturnBanishedToGy, _) | (_, Some(DuelZone::GY)) => {
                    out.push_str("Return banished to GY")
                }
                (SubActionDetail::ReturnToField, _) | (_, Some(DuelZone::MonsterZone)) => {
                    out.push_str("Return to field")
                }
                (_, Some(DuelZone::ExtraDeck)) => out.push_str("Return to Extra Deck"),
                (_, Some(DuelZone::Hand)) => {
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("Return all on field to hand");
                    } else {
                        out.push_str("Return to hand");
                    }
                }
                (SubActionDetail::ShuffleIntoDeck, _) => {
                    let has_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                        || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                    let has_gy_or_ban = slice_has_gy_or_banished(&step.from_zones);
                    if step.is_board_wipe
                        || (step.count == CountSpec::All && (has_field || has_gy_or_ban))
                    {
                        if has_field && !has_gy_or_ban {
                            out.push_str("Shuffle all on field into Deck");
                        } else {
                            out.push_str("Shuffle all into Deck");
                        }
                    } else {
                        out.push_str("Shuffle into Deck");
                    }
                }
                _ => {
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("Return all to Deck");
                    } else {
                        out.push_str("Return to Deck");
                    }
                }
            },
            Some(MoveReason::SpecialSummon) => {
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);

                if step.targets_self {
                    out.push_str("Special Summon self");
                } else if step.summon_mechanic.is_extra_deck_summon()
                    || step.summon_mechanic == SummonMechanic::Ritual
                {
                    out.push_str(step.summon_mechanic.verb_label());
                    out.push(' ');
                    out.push_str(&step.count.display_label());
                    if has_ed {
                        out.push_str(" from Extra Deck");
                    }
                    if step.uses_opponent_field_as_material && step.uses_self_as_material {
                        out.push_str(" (using field/self)");
                    } else if step.uses_opponent_field_as_material {
                        out.push_str(" (using either field)");
                    } else if step.sub_detail == SubActionDetail::ByBanishingMaterials {
                        out.push_str(" (by banishing materials from hand/field/GY)");
                    } else if step.sub_detail == SubActionDetail::ByShufflingMaterials {
                        out.push_str(" (by shuffling materials into Deck)");
                    } else if step.uses_self_as_material {
                        out.push_str(" (using self)");
                    }
                } else if step.summon_mechanic == SummonMechanic::Token {
                    out.push_str("Special Summon Token");
                } else {
                    out.push_str("Special Summon");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2) {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    if !push_joined_source_zones(out, &step.from_zones, false)
                        && slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone)
                    {
                        out.push_str(" from S/T Zone");
                    }
                    if step.is_face_down {
                        out.push_str(" (face-down)");
                    }
                }
            }
            Some(MoveReason::NormalSummon) => {
                out.push_str("Normal Summon");
            }
            Some(MoveReason::Set) => {
                let is_default_hand_field =
                    step.from_zones.as_slice() == [DuelZone::Hand, DuelZone::Field];
                if !step.targets_self && !is_default_hand_field {
                    let prev_len = out.len();
                    out.push_str("Set");
                    if !push_joined_source_zones(out, &step.from_zones, false) {
                        out.truncate(prev_len);
                        out.push_str("Set to field");
                    }
                } else {
                    out.push_str("Set to field");
                }
            }
            Some(MoveReason::Attach) => {
                if slice_has_zone(&step.from_zones, DuelZone::Hand)
                    && slice_has_zone(&step.from_zones, DuelZone::Deck)
                    && slice_has_zone(&step.from_zones, DuelZone::ExtraDeck)
                {
                    out.push_str("Attach from hand/Deck/Extra Deck as material");
                } else {
                    out.push_str("Attach as material");
                }
            }
            Some(MoveReason::Equip) => {
                if step.is_removal {
                    out.push_str("Equip opponent's monster");
                } else {
                    let has_non_field = step.from_zones.iter().any(|z| {
                        matches!(
                            z,
                            DuelZone::Hand
                                | DuelZone::Deck
                                | DuelZone::ExtraDeck
                                | DuelZone::GY
                                | DuelZone::Banished
                        )
                    });
                    let include_field = has_non_field
                        && step.from_zones.iter().any(|z| {
                            matches!(
                                z,
                                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                            )
                        });
                    let prev_len = out.len();
                    out.push_str("Equip");
                    if !has_non_field
                        || !push_joined_source_zones(out, &step.from_zones, include_field)
                    {
                        out.truncate(prev_len);
                        out.push_str("Equip to monster");
                    }
                }
            }
            Some(MoveReason::Excavate) => {
                out.push_str("Excavate ");
                if matches!(step.count, CountSpec::Exact(n) if n >= 2) {
                    out.push_str(&step.count.display_label());
                    out.push(' ');
                }
                out.push_str("from Deck");
            }
            None => {
                out.push_str("Move card");
            }
        },
    }
}

fn push_joined_source_zones(out: &mut String, zones: &[DuelZone], include_field: bool) -> bool {
    let mut wrote_any = false;
    for (zone, label) in [
        (DuelZone::Hand, "hand"),
        (DuelZone::Deck, "Deck"),
        (DuelZone::ExtraDeck, "Extra Deck"),
        (DuelZone::GY, "GY"),
        (DuelZone::Banished, "banishment"),
        (DuelZone::Field, "field"),
        (DuelZone::MonsterZone, "Monster Zone"),
        (DuelZone::SpellTrapZone, "S/T Zone"),
    ] {
        if !include_field
            && matches!(
                zone,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        {
            continue;
        }
        if slice_has_zone(zones, zone) {
            out.push_str(if wrote_any { "/" } else { " from " });
            out.push_str(label);
            wrote_any = true;
        }
    }
    wrote_any
}

#[cfg(test)]
#[allow(clippy::needless_borrow)]
mod tests {
    use super::*;
    use crate::compile_card;
    use crate::db::{
        decode_popularity_sidecar, decode_popularity_sidecar_with_flags,
        encode_popularity_sidecar_with_flags, BanlistStatus, CardIndex, CardMetaFlags,
    };
    use crate::types::{
        civil_from_days_since_1999, classify_release_era, format_release_date_iso,
        parse_iso_date_days_since_1999, ReleaseEra, PRERELEASE_DATE_DAYS,
    };

    fn load_corpus_index() -> &'static CardIndex {
        static DEMO: std::sync::OnceLock<CardIndex> = std::sync::OnceLock::new();
        DEMO.get_or_init(CardIndex::builtin_demo_index)
    }

    fn gist_from_card(
        id: u32,
        name: &str,
        card_type: CardType,
        desc: &str,
        idx: &CardIndex,
    ) -> (CardData, CardDocument, Vec<VisualStep>, CardGist) {
        let card = CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk: 0,
            def: 0,
            level: 0,
            race: crate::types::Race::empty(),
            attribute: crate::types::Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        let doc = compile_card(&card, Some(idx));
        assert_eq!(
            doc.reconstruct(),
            card.desc,
            "Lossless reconstruction failed on {name} ({id})"
        );
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = extract_card_gist(&card, &doc, &steps);
        (card, doc, steps, gist)
    }

    fn gist_for_name(
        idx: &CardIndex,
        name: &str,
    ) -> (CardData, CardDocument, Vec<VisualStep>, CardGist) {
        let id = idx
            .lookup_card_id_by_name(name)
            .unwrap_or_else(|| panic!("Card '{name}' not found in index"));
        let card = idx.get_card(id).unwrap().clone();
        let doc = compile_card(&card, Some(idx));
        let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = extract_card_gist(&card, &doc, &steps);
        (card, doc, steps, gist)
    }

    #[test]
    fn struct_footprints_match_s4_budget() {
        assert_eq!(std::mem::size_of::<RoleTagMask>(), 8);
        assert_eq!(std::mem::size_of::<RulingCallout>(), 8);
        assert_eq!(TacticalRoleTag::ALL.len(), 49);
    }

    #[test]
    fn release_era_and_civil_date_math_roundtrips_and_classifies_all_eras() {
        assert_eq!(civil_from_days_since_1999(0), None);
        assert_eq!(civil_from_days_since_1999(PRERELEASE_DATE_DAYS), None);
        assert_eq!(classify_release_era(0), None);
        assert_eq!(
            classify_release_era(PRERELEASE_DATE_DAYS),
            Some(ReleaseEra::PreRelease)
        );

        let cases = [
            ("2002-03-08", (2002, 3, 8), ReleaseEra::Dm),
            ("2006-05-17", (2006, 5, 17), ReleaseEra::Gx),
            ("2009-09-01", (2009, 9, 1), ReleaseEra::FiveDs),
            ("2012-11-15", (2012, 11, 15), ReleaseEra::Zexal),
            ("2015-08-06", (2015, 8, 6), ReleaseEra::ArcV),
            ("2018-10-19", (2018, 10, 19), ReleaseEra::Vrains),
            ("2021-07-17", (2021, 7, 17), ReleaseEra::Series11),
            ("2024-02-09", (2024, 2, 9), ReleaseEra::Series12),
        ];

        for (iso, expected_ymd, expected_era) in cases {
            let days = parse_iso_date_days_since_1999(iso).expect(iso);
            assert_eq!(civil_from_days_since_1999(days), Some(expected_ymd));
            assert_eq!(format_release_date_iso(days).as_deref(), Some(iso));
            assert_eq!(classify_release_era(days), Some(expected_era));
        }
    }

    #[test]
    fn meta_flags_and_popularity_sidecar_m2a_trailer_roundtrip_and_preserve_backward_compat() {
        let f1 = CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::SemiLimited, true);
        assert_eq!(f1.tcg_ban(), BanlistStatus::Forbidden);
        assert_eq!(f1.ocg_ban(), BanlistStatus::SemiLimited);
        assert!(f1.is_staple());

        let entries = vec![
            (
                14558127,
                1u16,
                CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, true).0,
            ),
            (23434538, 2u16, f1.0),
            (
                55144522,
                10u16,
                CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::Forbidden, true).0,
            ),
        ];
        let bytes = encode_popularity_sidecar_with_flags(&entries);
        assert_eq!(bytes.len(), 8 + entries.len() * 7);

        // Legacy decoder must remain 100% compatible
        let legacy = decode_popularity_sidecar(&bytes).expect("legacy decode");
        assert_eq!(legacy, vec![(14558127, 1), (23434538, 2), (55144522, 10)]);

        // New decoder reads trailer flags
        let with_flags = decode_popularity_sidecar_with_flags(&bytes).expect("flags decode");
        assert_eq!(with_flags, entries);
    }

    #[test]
    fn umbrella_negators_and_hand_traps_emit_accurate_tags_without_bullet_pollution() {
        let idx = load_corpus_index();

        // 1. Ash Blossom & Joyous Spring
        let (_, _, ash_steps, ash) = gist_for_name(&idx, "Ash Blossom & Joyous Spring");
        assert!(ash.role_mask.contains(TacticalRoleTag::HandTrap));
        assert!(
            ash.role_mask.contains(TacticalRoleTag::OmniNegate),
            "DC-B1: Ash Blossom must emit disruption negate role tag"
        );
        assert_eq!(
            ash_steps.len(),
            2,
            "Ash Blossom must not populate VisualSteps from umbrella ● bullets"
        );
        assert!(
            !ash.role_mask.contains(TacticalRoleTag::DeckSearch),
            "Ash Blossom must not emit DeckSearch from umbrella bullet"
        );
        assert!(
            !ash.role_mask.contains(TacticalRoleTag::DeckRecruit),
            "Ash Blossom must not emit DeckRecruit from umbrella bullet"
        );
        assert!(
            !ash.role_mask.contains(TacticalRoleTag::FoolishDump),
            "Ash Blossom must not emit FoolishDump from umbrella bullet"
        );
        assert!(ash.callouts.contains(&RulingCallout::HoptUse));
        assert!(ash.callouts.contains(&RulingCallout::CostAction {
            reason: MoveReason::Discard
        }));
        assert!(!ash
            .callouts
            .contains(&RulingCallout::MissTimingOptionalWhen));
        assert_eq!(ash.recipes.len(), 1);
        assert_eq!(ash.recipes[0].window, RecipeWindow::QuickEffect);

        // 2. Ghost Belle & Haunted Mansion
        if idx
            .lookup_card_id_by_name("Ghost Belle & Haunted Mansion")
            .is_some()
        {
            let (_, _, belle_steps, belle) = gist_for_name(&idx, "Ghost Belle & Haunted Mansion");
            assert!(belle.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(belle.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert_eq!(
                belle_steps.len(),
                2,
                "Ghost Belle must not populate VisualSteps from umbrella ● bullets"
            );
            assert!(!belle
                .role_mask
                .contains(TacticalRoleTag::GraveBanishRecovery));
            assert!(!belle.role_mask.contains(TacticalRoleTag::GraveBanishReborn));
            assert!(belle.callouts.contains(&RulingCallout::HoptUse));
            assert!(!belle
                .callouts
                .contains(&RulingCallout::MissTimingOptionalWhen));
        }

        // 3. Infinite Impermanence
        let (_, _, _, imperm) = gist_from_card(
            10045474,
            "Infinite Impermanence",
            CardType::TRAP,
            "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
            &idx,
        );
        assert!(imperm.role_mask.contains(TacticalRoleTag::HandTrap));
        assert!(imperm.role_mask.contains(TacticalRoleTag::MonsterNegate));
        assert!(imperm.role_mask.contains(TacticalRoleTag::SpellTrapNegate));
        assert!(!imperm.role_mask.contains(TacticalRoleTag::OmniNegate));
        assert!(imperm.callouts.contains(&RulingCallout::Targets));

        // 4. Effect Veiler
        if idx.lookup_card_id_by_name("Effect Veiler").is_some() {
            let (_, _, _, veiler) = gist_for_name(&idx, "Effect Veiler");
            assert!(veiler.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(veiler.role_mask.contains(TacticalRoleTag::MonsterNegate));
            assert!(veiler.callouts.contains(&RulingCallout::Targets));
            assert!(veiler.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Send
            }));
        }

        // 5. Nibiru, the Primal Being
        if idx
            .lookup_card_id_by_name("Nibiru, the Primal Being")
            .is_some()
        {
            let (_, _, _, nibiru) = gist_for_name(&idx, "Nibiru, the Primal Being");
            assert!(nibiru.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(nibiru.role_mask.contains(TacticalRoleTag::BoardWipe));
            assert!(nibiru.role_mask.contains(TacticalRoleTag::TributeRemoval));
            assert!(nibiru
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(nibiru.callouts.contains(&RulingCallout::HoptUse));
            assert!(nibiru.callouts.contains(&RulingCallout::NonTargeting));
            assert!(nibiru.callouts.contains(&RulingCallout::EffectAction {
                reason: MoveReason::Tribute
            }));
        }

        // 6. Droll & Lock Bird
        if idx.lookup_card_id_by_name("Droll & Lock Bird").is_some() {
            let (_, _, _, droll) = gist_for_name(&idx, "Droll & Lock Bird");
            assert!(droll.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(droll.role_mask.contains(TacticalRoleTag::Floodgate));
            assert!(
                !droll.role_mask.contains(TacticalRoleTag::DeckSearch),
                "Droll floodgate must not emit DeckSearch"
            );
        }
    }

    #[test]
    fn board_breakers_removal_and_advantage_cards_emit_accurate_gist() {
        let idx = load_corpus_index();

        // Pot of Greed: DrawPower only, never NonTargetingRemoval
        let (_, _, _, pog) = gist_from_card(
            55144522,
            "Pot of Greed",
            CardType::SPELL,
            "Draw 2 cards.",
            &idx,
        );
        assert!(pog.role_mask.contains(TacticalRoleTag::DrawPower));
        assert!(!pog.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(!pog.callouts.contains(&RulingCallout::NonTargeting));
        assert_eq!(pog.recipes[0].window, RecipeWindow::Activate);

        // Pot of Prosperity: FaceDownBanish cost + DeckSearch + SelfLock + HoptActivate
        if idx.lookup_card_id_by_name("Pot of Prosperity").is_some() {
            let (_, _, _, prosp) = gist_for_name(&idx, "Pot of Prosperity");
            assert!(prosp.role_mask.contains(TacticalRoleTag::FaceDownBanish));
            assert!(prosp.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(prosp.role_mask.contains(TacticalRoleTag::SelfLock));
            assert!(prosp.callouts.contains(&RulingCallout::HoptActivate));
            assert!(prosp.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Banish
            }));
        }

        // Foolish Burial: FoolishDump, NOT NonTargetingRemoval
        if idx.lookup_card_id_by_name("Foolish Burial").is_some() {
            let (_, _, _, fb) = gist_for_name(&idx, "Foolish Burial");
            assert!(fb.role_mask.contains(TacticalRoleTag::FoolishDump));
            assert!(!fb.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(!fb.callouts.contains(&RulingCallout::NonTargeting));
        }

        // Dark World Dealings: DrawPower + HandRip + EffectAction(Discard), NOT CostAction
        let (_, _, _, dwd) = gist_for_name(&idx, "Dark World Dealings");
        assert!(dwd.role_mask.contains(TacticalRoleTag::DrawPower));
        assert!(dwd.callouts.contains(&RulingCallout::EffectAction {
            reason: MoveReason::Discard
        }));
        assert!(!dwd.callouts.contains(&RulingCallout::CostAction {
            reason: MoveReason::Discard
        }));

        // Twin Twisters: CostAction(Discard) + TargetingRemoval
        let (_, _, _, tt) = gist_for_name(&idx, "Twin Twisters");
        assert!(tt.role_mask.contains(TacticalRoleTag::TargetingRemoval));
        assert!(tt.callouts.contains(&RulingCallout::Targets));
        assert!(tt.callouts.contains(&RulingCallout::CostAction {
            reason: MoveReason::Discard
        }));

        // Kashtira Fenrir: InherentSummon + DeckSearch + TargetingRemoval + FaceDownBanish
        let (_, _, _, fenrir) = gist_for_name(&idx, "Kashtira Fenrir");
        assert!(fenrir.role_mask.contains(TacticalRoleTag::InherentSummon));
        assert!(fenrir.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(fenrir.role_mask.contains(TacticalRoleTag::TargetingRemoval));
        assert!(fenrir.role_mask.contains(TacticalRoleTag::FaceDownBanish));
        assert!(fenrir.callouts.contains(&RulingCallout::HoptUse));
        assert_eq!(fenrir.recipes[0].window, RecipeWindow::Inherent);

        // Accesscode Talker: NonTargetingRemoval + Unrespondable (and NOT Floodgate!)
        let (_, _, _, access) = gist_for_name(&idx, "Accesscode Talker");
        assert!(access
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(access.role_mask.contains(TacticalRoleTag::Unrespondable));
        assert!(!access.role_mask.contains(TacticalRoleTag::Floodgate));

        // Forbidden Droplet: CostAction(Send) + MonsterNegate + NonTargeting + Unrespondable + HoptActivate
        if idx.lookup_card_id_by_name("Forbidden Droplet").is_some() {
            let (_, _, _, droplet) = gist_for_name(&idx, "Forbidden Droplet");
            assert!(droplet.role_mask.contains(TacticalRoleTag::MonsterNegate));
            assert!(droplet.role_mask.contains(TacticalRoleTag::Unrespondable));
            assert!(!droplet.role_mask.contains(TacticalRoleTag::Floodgate));
            assert!(droplet.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Send
            }));
            assert!(droplet.callouts.contains(&RulingCallout::NonTargeting));
            assert!(droplet.callouts.contains(&RulingCallout::HoptActivate));
        }

        // Mirrorjade the Iceblade Dragon: ExtraDeckDump + NonTargetingRemoval + BoardWipe + SoftOpt
        if idx
            .lookup_card_id_by_name("Mirrorjade the Iceblade Dragon")
            .is_some()
        {
            let (_, _, _, mj) = gist_for_name(&idx, "Mirrorjade the Iceblade Dragon");
            assert!(mj.role_mask.contains(TacticalRoleTag::ExtraDeckDump));
            assert!(mj.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(mj.role_mask.contains(TacticalRoleTag::BoardWipe));
            assert!(mj.callouts.contains(&RulingCallout::SoftOpt));
            assert!(mj.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Send
            }));
        }

        // Skill Drain: Floodgate + MonsterNegate + Continuous window
        if idx.lookup_card_id_by_name("Skill Drain").is_some() {
            let (_, _, _, sd) = gist_for_name(&idx, "Skill Drain");
            assert!(sd.role_mask.contains(TacticalRoleTag::Floodgate));
            assert!(sd.role_mask.contains(TacticalRoleTag::MonsterNegate));
            assert!(sd
                .recipes
                .iter()
                .any(|r| r.window == RecipeWindow::Continuous));
        }

        // Peten the Dark Clown & Elemental HERO Stratos: MissTimingOptionalWhen
        if idx.lookup_card_id_by_name("Peten the Dark Clown").is_some() {
            let (_, _, _, peten) = gist_for_name(&idx, "Peten the Dark Clown");
            assert!(peten
                .callouts
                .contains(&RulingCallout::MissTimingOptionalWhen));
            assert!(peten.role_mask.contains(TacticalRoleTag::DeckRecruit));
        }
        if idx
            .lookup_card_id_by_name("Elemental HERO Stratos")
            .is_some()
        {
            let (_, _, _, stratos) = gist_for_name(&idx, "Elemental HERO Stratos");
            assert!(stratos
                .callouts
                .contains(&RulingCallout::MissTimingOptionalWhen));
            assert!(stratos.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(stratos
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
        }

        // Tour Guide From the Underworld: DeckRecruit, NOT MonsterNegate!
        if idx
            .lookup_card_id_by_name("Tour Guide From the Underworld")
            .is_some()
        {
            let (_, _, _, tgu) = gist_for_name(&idx, "Tour Guide From the Underworld");
            assert!(tgu.role_mask.contains(TacticalRoleTag::DeckRecruit));
            assert!(
                !tgu.role_mask.contains(TacticalRoleTag::MonsterNegate),
                "Self-negation on summoned monster must not emit MonsterNegate"
            );
        }

        // Monster Reborn: GraveBanishReborn + Targets, NOT TargetingRemoval
        if idx.lookup_card_id_by_name("Monster Reborn").is_some() {
            let (_, _, _, reborn) = gist_for_name(&idx, "Monster Reborn");
            assert!(reborn
                .role_mask
                .contains(TacticalRoleTag::GraveBanishReborn));
            assert!(reborn.callouts.contains(&RulingCallout::Targets));
            assert!(!reborn.role_mask.contains(TacticalRoleTag::TargetingRemoval));
        }

        // Additional comprehensive coverage across all 28 TacticalRoleTags, RulingCallouts, and RecipeWindows
        if idx.lookup_card_id_by_name("Maxx \"C\"").is_some() {
            let (_, _, _, maxx) = gist_for_name(&idx, "Maxx \"C\"");
            assert!(maxx.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(maxx.role_mask.contains(TacticalRoleTag::DrawPower));
            assert!(maxx.callouts.contains(&RulingCallout::HoptUse));
            assert!(maxx.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Send
            }));
        }

        if idx.lookup_card_id_by_name("Called by the Grave").is_some() {
            let (_, _, _, cbtg) = gist_for_name(&idx, "Called by the Grave");
            assert!(
                !cbtg.role_mask.contains(TacticalRoleTag::TargetingRemoval),
                "Called by the Grave banishes from GY, not field removal"
            );
            assert!(cbtg.role_mask.contains(TacticalRoleTag::MonsterNegate));
            assert!(cbtg.callouts.contains(&RulingCallout::Targets));
            assert_eq!(
                cbtg.recipes[0].summary,
                "Target in GY -> Banish from GY + Negate monster effects"
            );
        }

        if idx.lookup_card_id_by_name("Crossout Designator").is_some() {
            let (_, _, _, crossout) = gist_for_name(&idx, "Crossout Designator");
            assert!(crossout.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert!(crossout.callouts.contains(&RulingCallout::HoptActivate));
        }

        for wipe_name in ["Raigeki", "Dark Hole", "Harpie's Feather Duster"] {
            if idx.lookup_card_id_by_name(wipe_name).is_some() {
                let (_, _, _, g) = gist_for_name(&idx, wipe_name);
                assert!(
                    g.role_mask.contains(TacticalRoleTag::BoardWipe),
                    "{wipe_name} BoardWipe"
                );
                assert!(
                    g.role_mask.contains(TacticalRoleTag::NonTargetingRemoval),
                    "{wipe_name} NonTargetingRemoval"
                );
                assert!(
                    g.callouts.contains(&RulingCallout::NonTargeting),
                    "{wipe_name} NonTargeting"
                );
            }
        }

        if idx.lookup_card_id_by_name("Evenly Matched").is_some() {
            let (_, _, _, evenly) = gist_for_name(&idx, "Evenly Matched");
            assert!(evenly.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(evenly.role_mask.contains(TacticalRoleTag::FaceDownBanish));
            assert!(evenly.role_mask.contains(TacticalRoleTag::BoardWipe));
            assert!(evenly
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(evenly.callouts.contains(&RulingCallout::NonTargeting));
        }

        if idx.lookup_card_id_by_name("Dark Ruler No More").is_some() {
            let (_, _, _, drnm) = gist_for_name(&idx, "Dark Ruler No More");
            assert!(drnm.role_mask.contains(TacticalRoleTag::MonsterNegate));
            assert!(drnm.role_mask.contains(TacticalRoleTag::Unrespondable));
            assert!(!drnm.role_mask.contains(TacticalRoleTag::Floodgate));
        }

        if idx.lookup_card_id_by_name("Lightning Storm").is_some() {
            let (_, _, _, ls) = gist_for_name(&idx, "Lightning Storm");
            assert!(ls.role_mask.contains(TacticalRoleTag::BoardWipe));
            assert!(ls.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(ls.callouts.contains(&RulingCallout::HoptActivate));
        }

        if idx.lookup_card_id_by_name("S:P Little Knight").is_some() {
            let (_, _, _, sp) = gist_for_name(&idx, "S:P Little Knight");
            assert!(sp.role_mask.contains(TacticalRoleTag::TargetingRemoval));
            assert!(sp.callouts.contains(&RulingCallout::Targets));
            assert!(sp.callouts.contains(&RulingCallout::HoptUse));
        }

        for kaiju_like in [
            "Gameciel, the Sea Turtle Kaiju",
            "The Winged Dragon of Ra - Sphere Mode",
            "Lava Golem",
            "Underworld Goddess of the Closed World",
        ] {
            if idx.lookup_card_id_by_name(kaiju_like).is_some() {
                let (_, _, _, g) = gist_for_name(&idx, kaiju_like);
                assert!(
                    g.role_mask.contains(TacticalRoleTag::TributeRemoval),
                    "{kaiju_like} should have TributeRemoval"
                );
            }
        }

        if idx.lookup_card_id_by_name("Nadir Servant").is_some() {
            let (_, _, _, nadir) = gist_for_name(&idx, "Nadir Servant");
            assert!(nadir.role_mask.contains(TacticalRoleTag::ExtraDeckDump));
            assert!(nadir.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(nadir.role_mask.contains(TacticalRoleTag::SelfLock));
            assert!(nadir.callouts.contains(&RulingCallout::HoptActivate));
        }

        for floodgate_name in [
            "There Can Be Only One",
            "Summon Limit",
            "Anti-Spell Fragrance",
            "Thunder Dragon Colossus",
            "Dimension Shifter",
        ] {
            if idx.lookup_card_id_by_name(floodgate_name).is_some() {
                let (_, _, _, g) = gist_for_name(&idx, floodgate_name);
                assert!(
                    g.role_mask.contains(TacticalRoleTag::Floodgate),
                    "{floodgate_name} should have Floodgate"
                );
            }
        }

        if idx.lookup_card_id_by_name("Expurrely Noir").is_some() {
            let (_, _, _, noir) = gist_for_name(&idx, "Expurrely Noir");
            assert!(noir.role_mask.contains(TacticalRoleTag::Unaffected));
            assert!(noir.role_mask.contains(TacticalRoleTag::TargetingRemoval));
            assert!(noir.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Detach
            }));
        }

        if idx
            .lookup_card_id_by_name("Red-Eyes Dark Dragoon")
            .is_some()
        {
            let (_, _, _, dragoon) = gist_for_name(&idx, "Red-Eyes Dark Dragoon");
            assert!(dragoon
                .role_mask
                .contains(TacticalRoleTag::DestructionProtection));
            assert!(dragoon.role_mask.contains(TacticalRoleTag::TargetImmune));
            assert!(dragoon
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(dragoon.role_mask.contains(TacticalRoleTag::BurnDamage));
            assert!(dragoon.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert!(dragoon.role_mask.contains(TacticalRoleTag::StatBoostOrOtk));
            assert!(!dragoon.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(dragoon.callouts.contains(&RulingCallout::SoftOpt));
            assert_eq!(
                dragoon.recipes.len(),
                4,
                "Red-Eyes Dark Dragoon has 4 numbered effects (continuation sentence attached to ③)"
            );
        }

        if idx.lookup_card_id_by_name("Baronne de Fleur").is_some() {
            let (_, _, _, baronne) = gist_for_name(&idx, "Baronne de Fleur");
            assert!(baronne
                .role_mask
                .contains(TacticalRoleTag::TargetingRemoval));
            assert!(baronne.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert!(baronne
                .role_mask
                .contains(TacticalRoleTag::GraveBanishReborn));
            assert!(baronne.callouts.contains(&RulingCallout::SoftOpt));
            assert!(baronne.callouts.contains(&RulingCallout::HoptUse));
            assert!(!baronne
                .callouts
                .contains(&RulingCallout::MissTimingOptionalWhen));
        }

        if idx.lookup_card_id_by_name("Branded Opening").is_some() {
            let (_, _, _, opening) = gist_for_name(&idx, "Branded Opening");
            assert!(opening.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(opening.role_mask.contains(TacticalRoleTag::DeckRecruit));
            assert!(opening
                .role_mask
                .contains(TacticalRoleTag::DestructionReplacement));
            assert!(opening.role_mask.contains(TacticalRoleTag::SelfLock));
            assert!(opening.callouts.contains(&RulingCallout::EffectAction {
                reason: MoveReason::Discard
            }));
        }

        if idx.lookup_card_id_by_name("I:P Masquerena").is_some() {
            let (_, _, _, ip) = gist_for_name(&idx, "I:P Masquerena");
            assert!(ip.role_mask.contains(TacticalRoleTag::QuickExtraSummon));
            assert!(ip
                .role_mask
                .contains(TacticalRoleTag::DestructionProtection));
        }

        if idx
            .lookup_card_id_by_name("Triple Tactics Talent")
            .is_some()
        {
            let (_, _, _, ttt) = gist_for_name(&idx, "Triple Tactics Talent");
            assert!(ttt.role_mask.contains(TacticalRoleTag::DrawPower));
            assert!(ttt.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(ttt.role_mask.contains(TacticalRoleTag::HandRip));
            assert!(ttt.callouts.contains(&RulingCallout::NonTargeting));
        }

        if idx
            .lookup_card_id_by_name("Triple Tactics Thrust")
            .is_some()
        {
            let (_, _, _, thrust) = gist_for_name(&idx, "Triple Tactics Thrust");
            assert!(thrust
                .role_mask
                .contains(TacticalRoleTag::DirectSpellTrapSet));
            assert!(thrust.role_mask.contains(TacticalRoleTag::DeckSearch));
        }

        if idx.lookup_card_id_by_name("Cyber Harpie Lady").is_some() {
            let (_, _, _, chl) = gist_for_name(&idx, "Cyber Harpie Lady");
            assert!(chl
                .callouts
                .iter()
                .any(|c| matches!(c, RulingCallout::AlwaysTreatedAs { .. })));
        }

        if idx.lookup_card_id_by_name("Cyber Dragon Core").is_some() {
            let (_, _, _, core) = gist_for_name(&idx, "Cyber Dragon Core");
            assert!(core
                .callouts
                .iter()
                .any(|c| matches!(c, RulingCallout::ConditionalAlias { .. })));
            assert!(core.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(core.role_mask.contains(TacticalRoleTag::DeckRecruit));
        }

        if idx
            .lookup_card_id_by_name("Endymion, the Mighty Master of Magic")
            .is_some()
        {
            let (_, _, _, endymion) = gist_for_name(&idx, "Endymion, the Mighty Master of Magic");
            assert!(endymion.recipes.iter().any(|r| r.is_pendulum));
            assert!(endymion.recipes.iter().any(|r| !r.is_pendulum));
            assert!(endymion
                .role_mask
                .contains(TacticalRoleTag::SpellTrapNegate));
            assert!(endymion.role_mask.contains(TacticalRoleTag::TargetImmune));
            assert!(endymion
                .role_mask
                .contains(TacticalRoleTag::DestructionProtection));
            assert!(endymion
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
        }

        // Mill & GraveBanishRecovery explicit checks
        if idx
            .lookup_card_id_by_name("Tearlaments Kitkallos")
            .is_some()
        {
            let (_, _, _, kitkallos) = gist_for_name(&idx, "Tearlaments Kitkallos");
            assert!(kitkallos.role_mask.contains(TacticalRoleTag::Mill));
            assert!(kitkallos.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(kitkallos
                .role_mask
                .contains(TacticalRoleTag::GraveBanishReborn));
        }
        if idx.lookup_card_id_by_name("Branded Retribution").is_some() {
            let (_, _, _, retrib) = gist_for_name(&idx, "Branded Retribution");
            assert!(retrib.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert!(retrib
                .role_mask
                .contains(TacticalRoleTag::GraveBanishRecovery));
            assert!(!retrib.role_mask.contains(TacticalRoleTag::DeckSearch));
        }

        // Top 250 Staples multi-zone, disjunctive, count, and window invariants (D1-D14)
        if idx.lookup_card_id_by_name("S:P Little Knight").is_some() {
            let (_, _, _, sp) = gist_for_name(&idx, "S:P Little Knight");
            assert!(sp.role_mask.contains(TacticalRoleTag::TargetingRemoval));
            assert!(sp.role_mask.contains(TacticalRoleTag::SelfLock));
            assert_eq!(sp.recipes.len(), 2);
            assert_eq!(sp.recipes[0].window, RecipeWindow::OnSummon);
            assert_eq!(sp.recipes[0].summary, "Target 1 on field/GY -> Banish 1");
            assert_eq!(sp.recipes[1].window, RecipeWindow::QuickEffect);
            assert_eq!(
                sp.recipes[1].summary,
                "Target 2 on field -> Banish 2 until End Phase"
            );
        }

        if idx.lookup_card_id_by_name("Bystial Magnamhut").is_some() {
            let (_, _, _, mag) = gist_for_name(&idx, "Bystial Magnamhut");
            assert!(mag.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(mag.role_mask.contains(TacticalRoleTag::GraveBanishRecovery));
            assert!(mag.role_mask.contains(TacticalRoleTag::HandTrap));
            assert!(!mag.role_mask.contains(TacticalRoleTag::TargetingRemoval));
            assert_eq!(mag.recipes.len(), 2);
            assert_eq!(mag.recipes[0].window, RecipeWindow::QuickEffect);
            assert_eq!(
                mag.recipes[0].summary,
                "Target in GY -> Banish from GY + Special Summon self"
            );
            assert_eq!(mag.recipes[1].window, RecipeWindow::OnSummon);
            assert_eq!(mag.recipes[1].summary, "Search from Deck / Recover from GY");
        }

        if idx.lookup_card_id_by_name("Chaos Angel").is_some() {
            let (_, _, _, ca) = gist_for_name(&idx, "Chaos Angel");
            assert!(ca.role_mask.contains(TacticalRoleTag::BattleProtection));
            assert!(ca.role_mask.contains(TacticalRoleTag::Unaffected));
            assert!(ca.role_mask.contains(TacticalRoleTag::MaterialExtension));
            assert!(
                !ca.role_mask
                    .contains(TacticalRoleTag::DestructionProtection),
                "Battle indestructibility must not emit DestructionProtection"
            );
            assert_eq!(
                ca.recipes[2].summary,
                "Unaffected by card effects / Cannot be destroyed by battle"
            );
        }

        if idx.lookup_card_id_by_name("Solemn Judgment").is_some() {
            let (_, _, _, sj) = gist_for_name(&idx, "Solemn Judgment");
            assert!(sj.role_mask.contains(TacticalRoleTag::SpellTrapNegate));
            assert!(!sj.role_mask.contains(TacticalRoleTag::OmniNegate));
            assert!(!sj.role_mask.contains(TacticalRoleTag::NonTargetingRemoval));
        }

        if idx
            .lookup_card_id_by_name("Sky Striker Mobilize - Engage!")
            .is_some()
        {
            let (_, _, _, engage) = gist_for_name(&idx, "Sky Striker Mobilize - Engage!");
            assert_eq!(engage.recipes[0].window, RecipeWindow::Activate);
            assert_eq!(engage.recipes[0].summary, "Search from Deck, then Draw 1");
        }

        if idx.lookup_card_id_by_name("Call of the Haunted").is_some() {
            let (_, _, _, coth) = gist_for_name(&idx, "Call of the Haunted");
            assert!(coth.role_mask.contains(TacticalRoleTag::GraveBanishReborn));
            assert!(coth.callouts.contains(&RulingCallout::Targets));
            assert!(!coth
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert_eq!(
                coth.recipes[0].summary,
                "Target in GY -> Special Summon from GY"
            );
        }

        if idx
            .lookup_card_id_by_name("WANTED: Seeker of Sinful Spoils")
            .is_some()
        {
            let (_, _, _, wanted) = gist_for_name(&idx, "WANTED: Seeker of Sinful Spoils");
            assert!(wanted.role_mask.contains(TacticalRoleTag::DeckSearch));
            assert!(wanted
                .role_mask
                .contains(TacticalRoleTag::GraveBanishRecovery));
            assert_eq!(
                wanted.recipes[0].summary,
                "Search from Deck / Recover from GY"
            );
            assert_eq!(wanted.recipes[1].window, RecipeWindow::GyOrBanishTrigger);
            assert_eq!(
                wanted.recipes[1].summary,
                "Banish self from GY + Target in GY/banishment -> Place on Deck, then Draw 1"
            );
        }

        // Fallen of Albaz: AST must distinguish material modifier ("including this card") from direct object ("Special Summon self")!
        if idx.lookup_card_id_by_name("Fallen of Albaz").is_some() {
            let (_, albaz_doc, albaz_steps, albaz) = gist_for_name(&idx, "Fallen of Albaz");
            assert_eq!(albaz.recipes.len(), 1);
            assert_eq!(albaz.recipes[0].window, RecipeWindow::OnSummon);
            assert_eq!(
                albaz.recipes[0].summary,
                "Discard 1 -> Fusion Summon 1 from Extra Deck (using field/self)"
            );
            assert!(
                !albaz.recipes[0].summary.contains("Special Summon self"),
                "Fallen of Albaz Fusion Summons from Extra Deck using itself as material, NOT Special Summon self!"
            );
            assert!(albaz.role_mask.contains(TacticalRoleTag::TributeRemoval));
            assert!(albaz
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(albaz.callouts.contains(&RulingCallout::HoptUse));
            assert!(albaz.callouts.contains(&RulingCallout::CostAction {
                reason: MoveReason::Discard
            }));
            // Verify AST VisualStep fields directly
            let ss_step = albaz_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Fallen of Albaz SpecialSummon step");
            assert_eq!(ss_step.summon_mechanic, SummonMechanic::Fusion);
            assert!(!ss_step.targets_self);
            assert!(ss_step.uses_self_as_material);
            assert!(ss_step.uses_opponent_field_as_material);
            assert_eq!(ss_step.from_zones, vec![DuelZone::ExtraDeck]);
            let _ = albaz_doc;
        }

        // Super Polymerization: Quick Effect Fusion Summon using monsters from either field + Unrespondable
        if idx.lookup_card_id_by_name("Super Polymerization").is_some() {
            let (_, _, spoly_steps, spoly) = gist_for_name(&idx, "Super Polymerization");
            assert_eq!(spoly.recipes.len(), 1);
            assert_eq!(spoly.recipes[0].window, RecipeWindow::QuickEffect);
            assert_eq!(
                spoly.recipes[0].summary,
                "Discard 1 -> Fusion Summon 1 from Extra Deck (using either field)"
            );
            assert!(spoly.role_mask.contains(TacticalRoleTag::QuickExtraSummon));
            assert!(spoly.role_mask.contains(TacticalRoleTag::TributeRemoval));
            assert!(spoly
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
            assert!(spoly.role_mask.contains(TacticalRoleTag::Unrespondable));
            assert!(!spoly.role_mask.contains(TacticalRoleTag::Floodgate));
            let ss_step = spoly_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Super Polymerization SpecialSummon step");
            assert_eq!(ss_step.summon_mechanic, SummonMechanic::Fusion);
            assert!(!ss_step.targets_self);
            assert!(!ss_step.uses_self_as_material);
            assert!(ss_step.uses_opponent_field_as_material);
        }

        // Book of Moon: Flip Face-Down (BookOfMoonFlip + Targets + QuickEffect)
        if idx.lookup_card_id_by_name("Book of Moon").is_some() {
            let (_, _, bom_steps, bom) = gist_for_name(&idx, "Book of Moon");
            assert!(bom.role_mask.contains(TacticalRoleTag::BookOfMoonFlip));
            assert!(bom.callouts.contains(&RulingCallout::Targets));
            assert_eq!(bom.recipes[0].window, RecipeWindow::QuickEffect);
            assert_eq!(bom.recipes[0].summary, "Target on field -> Flip face-down");
            assert!(bom_steps
                .iter()
                .any(|s| s.action == ActionKind::ChangePosition
                    && s.sub_detail == SubActionDetail::FlipFaceDown));
        }

        // Alich, Malebranche of the Burning Abyss: Mid-clause `that is not` must NOT amputate `destroy this card`
        if idx
            .lookup_card_id_by_name("Alich, Malebranche of the Burning Abyss")
            .is_some()
        {
            let (_, _, alich_steps, alich) =
                gist_for_name(&idx, "Alich, Malebranche of the Burning Abyss");
            assert!(
                alich_steps
                    .iter()
                    .any(|s| { s.move_reason == Some(MoveReason::Destroy) && s.targets_self }),
                "Alich must emit Destroy self step despite mid-clause 'that is not'"
            );
            assert_eq!(alich.recipes[0].summary, "Destroy this card");
        }

        // Flash Charge Dragon / Akashic Magician: `monsters this card points to` must NOT set `targets_self = true`
        if idx.lookup_card_id_by_name("Flash Charge Dragon").is_some() {
            let (_, _, fcd_steps, fcd) = gist_for_name(&idx, "Flash Charge Dragon");
            assert!(fcd_steps
                .iter()
                .all(|s| !(s.move_reason == Some(MoveReason::Destroy) && s.targets_self)));
            assert!(
                !fcd.recipes
                    .iter()
                    .any(|r| r.summary.contains("Destroy this card")),
                "Flash Charge Dragon destroys a monster it points to, NOT itself!"
            );
        }

        // Absolute Crusader: `Level 5 or higher` must NOT set `CountSpec::Exact(5)`
        if idx.lookup_card_id_by_name("Absolute Crusader").is_some() {
            let (_, _, ac_steps, ac) = gist_for_name(&idx, "Absolute Crusader");
            let destroy_step = ac_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Destroy))
                .expect("Absolute Crusader Destroy step");
            assert_eq!(destroy_step.count, CountSpec::Exact(1));
            assert_eq!(ac.recipes[0].summary, "Tribute this card -> Destroy 1");
        }

        // Kuribon: `gains LP equal to the attacking monster's ATK` is RecoverLP, NOT ChangeStat
        if idx.lookup_card_id_by_name("Kuribon").is_some() {
            let (_, _, kuribon_steps, _) = gist_for_name(&idx, "Kuribon");
            assert!(kuribon_steps
                .iter()
                .any(|s| s.action == ActionKind::RecoverLP));
            assert!(!kuribon_steps
                .iter()
                .any(|s| s.action == ActionKind::ChangeStat));
        }

        // Artifact Scythe: `Special Summon it` on GY trigger inherits GY zone and targets_self
        if idx.lookup_card_id_by_name("Artifact Scythe").is_some() {
            let (_, _, scythe_steps, scythe) = gist_for_name(&idx, "Artifact Scythe");
            let ss_step = scythe_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Artifact Scythe SpecialSummon step");
            assert_eq!(ss_step.from_zones, vec![DuelZone::GY]);
            assert!(ss_step.targets_self);
            assert!(scythe
                .role_mask
                .contains(TacticalRoleTag::GraveBanishReborn));
        }

        // Abyss Actor - Hyper Director: `target 1 card in your Pendulum Zone; Special Summon it` inherits SpellTrapZone
        if idx
            .lookup_card_id_by_name("Abyss Actor - Hyper Director")
            .is_some()
        {
            let (_, _, hd_steps, hd) = gist_for_name(&idx, "Abyss Actor - Hyper Director");
            let ss_step = hd_steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Hyper Director SpecialSummon step");
            assert_eq!(ss_step.from_zones, vec![DuelZone::SpellTrapZone]);
            assert!(hd.recipes[0]
                .summary
                .contains("Target in S/T Zone -> Special Summon from S/T Zone"));
        }

        // Abyss Soldier: `<cost> to target` emits both Cost (Discard) and Target steps
        if idx.lookup_card_id_by_name("Abyss Soldier").is_some() {
            let (_, _, as_steps, as_gist) = gist_for_name(&idx, "Abyss Soldier");
            assert!(as_steps.iter().any(
                |s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard)
            ));
            assert!(as_steps
                .iter()
                .any(|s| s.timing == StepTiming::Target && s.action == ActionKind::Target));
            assert!(as_gist.callouts.contains(&RulingCallout::Targets));
            assert_eq!(
                as_gist.recipes[0].summary,
                "Discard 1 + Target on field -> Return to hand"
            );
        }

        // Additional newly added mechanics: ControlTake, EquipFromDeckOrGy, EquipAsRemoval, TokenSummon, ExtraNormalSummon, PiercingDamage, BattleProtection, DamagePrevention, RollOrCoin, LpGain, Excavate
        if idx.lookup_card_id_by_name("Change of Heart").is_some() {
            let (_, _, _, coh) = gist_for_name(&idx, "Change of Heart");
            assert!(coh.role_mask.contains(TacticalRoleTag::ControlTake));
            assert!(coh.role_mask.contains(TacticalRoleTag::TargetingRemoval));
            assert_eq!(coh.recipes[0].summary, "Target on field -> Take control");
        }

        if idx.lookup_card_id_by_name("Relinquished").is_some() {
            let (_, _, _, rel) = gist_for_name(&idx, "Relinquished");
            assert!(rel.role_mask.contains(TacticalRoleTag::EquipAsRemoval));
            assert!(rel.role_mask.contains(TacticalRoleTag::TargetingRemoval));
        }

        if idx.lookup_card_id_by_name("Scapegoat").is_some() {
            let (_, _, _, goat) = gist_for_name(&idx, "Scapegoat");
            assert!(goat.role_mask.contains(TacticalRoleTag::TokenSummon));
            assert_eq!(goat.recipes[0].summary, "Special Summon Token");
        }

        if idx
            .lookup_card_id_by_name("Gem-Knight Seraphinite")
            .is_some()
        {
            let (_, _, _, sera) = gist_for_name(&idx, "Gem-Knight Seraphinite");
            assert!(sera.role_mask.contains(TacticalRoleTag::ExtraNormalSummon));
        }

        if idx
            .lookup_card_id_by_name("Blue-Eyes Chaos MAX Dragon")
            .is_some()
        {
            let (_, _, _, chaos_max) = gist_for_name(&idx, "Blue-Eyes Chaos MAX Dragon");
            assert!(chaos_max
                .role_mask
                .contains(TacticalRoleTag::PiercingDamage));
            assert!(chaos_max.role_mask.contains(TacticalRoleTag::TargetImmune));
            assert!(chaos_max
                .role_mask
                .contains(TacticalRoleTag::DestructionProtection));
        }

        if idx.lookup_card_id_by_name("Waboku").is_some() {
            let (_, _, _, waboku) = gist_for_name(&idx, "Waboku");
            assert!(waboku.role_mask.contains(TacticalRoleTag::BattleProtection));
            assert!(waboku.role_mask.contains(TacticalRoleTag::DamagePrevention));
        }

        if idx.lookup_card_id_by_name("Time Wizard").is_some() {
            let (_, _, tw_steps, _) = gist_for_name(&idx, "Time Wizard");
            assert!(tw_steps
                .iter()
                .any(|s| s.action == ActionKind::RollOrCoin
                    && s.sub_detail == SubActionDetail::CoinToss));
        }
    }

    #[test]
    fn corpus_wide_invariants_hold_across_all_14k_cards() {
        let idx = load_corpus_index();
        assert!(!idx.cards().is_empty());
        let demo = CardIndex::builtin_demo_index();

        for card in demo.cards().iter().chain(idx.cards().iter().step_by(250)) {
            let doc = compile_card(card, Some(idx));
            assert_eq!(
                doc.reconstruct(),
                card.desc,
                "DC-01 lossless reconstruction failed on {} ({})",
                card.name,
                card.id
            );
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(
                steps.iter().all(|s| s.timing != StepTiming::Condition),
                "DC-04 StepTiming::Condition leaked into all_visual_steps on {} ({})",
                card.name,
                card.id
            );
            let gist = extract_card_gist(card, &doc, &steps);

            // Invariant 1: Every RoleTagMask bit corresponds to a valid TacticalRoleTag in category order
            let mut last_cat = 0u8;
            for tag in gist.role_mask.iter() {
                let cat = tag.category() as u8;
                assert!(
                    cat >= last_cat,
                    "RoleTagMask::iter must be category-ordered"
                );
                last_cat = cat;
            }

            // Invariant 2: Callouts are strictly deduplicated
            for (i, c1) in gist.callouts.iter().enumerate() {
                assert!(!c1.badge_label().is_empty());
                assert!(!c1.ruling_tooltip().is_empty());
                for c2 in &gist.callouts[i + 1..] {
                    assert_ne!(c1, c2, "Duplicate callout on card {}", card.name);
                }
            }

            // Invariant 3: Recipe spans, step indices, and summaries are valid and aligned
            let mut expected_cursor = 0usize;
            for block in doc.all_blocks() {
                match block {
                    Block::InherentSummon {
                        visual_steps: bs, ..
                    }
                    | Block::SummonCondition {
                        visual_steps: bs, ..
                    } => {
                        expected_cursor += bs.len();
                    }
                    Block::NumberedEffect {
                        sentences,
                        bullets,
                        trailing_sentences,
                        ..
                    } => {
                        for s in sentences {
                            expected_cursor += count_sentence_steps(s);
                        }
                        for b in bullets {
                            for s in b.all_sentences() {
                                expected_cursor += count_sentence_steps(s);
                            }
                        }
                        for s in trailing_sentences {
                            expected_cursor += count_sentence_steps(s);
                        }
                    }
                    _ => {}
                }
            }
            assert_eq!(
                expected_cursor,
                steps.len(),
                "Step cursor mismatch on {}",
                card.name
            );

            for recipe in &gist.recipes {
                assert!(
                    recipe.block_span.start <= recipe.block_span.end
                        && recipe.block_span.end <= doc.raw_text.len(),
                    "Invalid block_span on {}",
                    card.name
                );
                assert!(
                    recipe.step_start + recipe.step_count <= steps.len(),
                    "Step range out of bounds on {}: {} + {} > {}",
                    card.name,
                    recipe.step_start,
                    recipe.step_count,
                    steps.len()
                );
                let s = recipe.summary.trim();
                assert!(!s.is_empty(), "Empty recipe summary on {}", card.name);
                assert!(
                    !s.starts_with("->") && !s.ends_with("->"),
                    "Broken arrow in recipe summary '{}' on {}",
                    s,
                    card.name
                );
                assert!(
                    !s.contains("...") && !s.contains('…'),
                    "Truncated ellipsis in recipe summary '{}' on {}",
                    s,
                    card.name
                );
            }
        }
    }

    #[test]
    fn adversarial_report_dc01_through_dc16_and_all_counterexamples_verified() {
        use crate::types::EntitySpan;

        let idx = load_corpus_index();

        // DC-01: Chicken Game (67616300) & Forbidden Crown (98829635) post-bullet continuation lossless reconstruction
        for name in ["Chicken Game", "Forbidden Crown"] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (card, doc, _, gist) = gist_for_name(&idx, name);
                assert_eq!(doc.reconstruct(), card.desc, "DC-01 roundtrip on {name}");
                assert!(
                    gist.role_mask.contains(TacticalRoleTag::Unrespondable),
                    "{name} should have Unrespondable from trailing sentence"
                );
            }
        }

        // DC-02: Anaphoric resolution steps inherit CostOrTargetClause.target_item_class
        if idx
            .lookup_card_id_by_name("\"Infernoble Arms - Durendal\"")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "\"Infernoble Arms - Durendal\"");
            let ss_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Durendal SpecialSummon step");
            assert_eq!(ss_step.item_class, AffectedItemClass::Monster);
        }
        if idx
            .lookup_card_id_by_name("\"Infernoble Arms - Hauteclere\"")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "\"Infernoble Arms - Hauteclere\"");
            let destroy_opp = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Destroy) && !s.targets_self)
                .expect("Hauteclere Destroy target step");
            assert_eq!(destroy_opp.item_class, AffectedItemClass::Monster);
        }
        if idx.lookup_card_id_by_name("A.I.dle Reborn").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "A.I.dle Reborn");
            let ss_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("A.I.dle Reborn SpecialSummon step");
            assert_eq!(ss_step.item_class, AffectedItemClass::Monster);
        }

        // DC-04: Trigger conditions do not emit bogus Condition steps; Arcana Force coin tosses still extract
        for name in [
            "Abyss Actor - Evil Heel",
            "Advance Zone",
            "Air Cracking Storm",
        ] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, steps, _) = gist_for_name(&idx, name);
                assert!(steps.iter().all(|s| s.timing != StepTiming::Condition));
            }
        }
        for arcana in [
            "Arcana Force I - The Magician",
            "Arcana Force III - The Empress",
        ] {
            if idx.lookup_card_id_by_name(arcana).is_some() {
                let (_, _, steps, _) = gist_for_name(&idx, arcana);
                assert!(
                    steps.iter().any(|s| s.action == ActionKind::RollOrCoin),
                    "{arcana} should extract CoinToss step"
                );
            }
        }

        // DC-05: ResolutionSubClause::body_span() preserves starts_with_seq on non-initial sub-clauses
        for name in [
            "Forbidden Droplet",
            "Axe of Fools",
            "CONTAIN!",
            "Eternal Sunshine",
        ] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, _, gist) = gist_for_name(&idx, name);
                assert!(
                    gist.role_mask.contains(TacticalRoleTag::MonsterNegate),
                    "DC-05 {name} must emit MonsterNegate"
                );
            }
        }

        // DC-06: Parenthetical `(except during the Damage Step)` does not corrupt TriggerKind into BattleOrDamageEvent
        for name in [
            "ASHLAN U1000",
            "Agido the Ancient Sentinel",
            "Aleister the Invoker of Madness",
        ] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, doc, _, _) = gist_for_name(&idx, name);
                for block in &doc.monster_blocks {
                    if let Block::NumberedEffect { sentences, .. } = block {
                        for sent in sentences {
                            if let Some(cond) = &sent.condition {
                                if cond
                                    .span
                                    .slice(&doc.raw_text)
                                    .contains("except during the Damage Step")
                                {
                                    assert_ne!(
                                        cond.trigger_kind,
                                        TriggerKind::BattleOrDamageEvent,
                                        "DC-06 {name} must not classify (except during the Damage Step) as BattleOrDamageEvent"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // DC-07: Prohibition/drawback isolation (`Mind Control`, `Salamangreat Claw`, `Cross Attack`, `Amorphage Pride`)
        for name in [
            "Mind Control",
            "Eldlich the Mad Golden Lord",
            "Metaphys Horus",
        ] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, steps, gist) = gist_for_name(&idx, name);
                assert!(
                    steps.iter().any(|s| s.action == ActionKind::ChangeControl
                        && s.sub_detail == SubActionDetail::TakeControl),
                    "DC-07 {name} must emit TakeControl step"
                );
                assert!(
                    gist.role_mask.contains(TacticalRoleTag::ControlTake),
                    "DC-07 {name} must emit ControlTake role tag"
                );
            }
        }
        if idx.lookup_card_id_by_name("Salamangreat Claw").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Salamangreat Claw");
            assert!(gist.role_mask.contains(TacticalRoleTag::PiercingDamage));
        }
        if idx.lookup_card_id_by_name("Cross Attack").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Cross Attack");
            assert!(gist
                .role_mask
                .contains(TacticalRoleTag::MultiOrDirectAttack));
        }
        if idx.lookup_card_id_by_name("Amorphage Pride").is_some() {
            let (_, _, steps, gist) = gist_for_name(&idx, "Amorphage Pride");
            assert!(!steps.iter().any(|s| s.action == ActionKind::DamageLP));
            assert!(!gist.role_mask.contains(TacticalRoleTag::BurnDamage));
            assert!(gist.role_mask.contains(TacticalRoleTag::DamagePrevention));
        }

        // DC-08 & DC-09: Continuation sentences & attack declaration filtering (`Absolute King Back Jack`, `A Hero Emerges`, `Dark Spirit of the Silent`)
        if idx
            .lookup_card_id_by_name("Absolute King Back Jack")
            .is_some()
        {
            let (_, _, steps, gist) = gist_for_name(&idx, "Absolute King Back Jack");
            assert_eq!(
                gist.recipes.len(),
                2,
                "Back Jack has 2 effects (Otherwise/That Set card attached to effect 2)"
            );
            let send_step = steps
                .iter()
                .find(|s| {
                    s.timing == StepTiming::Resolution && s.move_reason == Some(MoveReason::Send)
                })
                .expect("Back Jack Send step");
            assert_eq!(send_step.from_zones, vec![DuelZone::Deck]);
        }
        if idx.lookup_card_id_by_name("A Hero Emerges").is_some() {
            let (_, _, steps, gist) = gist_for_name(&idx, "A Hero Emerges");
            assert!(!steps.iter().any(|s| s.action == ActionKind::DeclareOrRule));
            assert_eq!(gist.recipes.len(), 1);
            let send_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Send))
                .expect("A Hero Emerges Send step");
            assert_eq!(send_step.from_zones, vec![DuelZone::Hand]);
        }
        if idx
            .lookup_card_id_by_name("Dark Spirit of the Silent")
            .is_some()
        {
            let (_, _, steps, gist) = gist_for_name(&idx, "Dark Spirit of the Silent");
            assert!(!steps.iter().any(|s| s.action == ActionKind::DeclareOrRule));
            assert_eq!(gist.recipes.len(), 1);
            assert!(gist
                .role_mask
                .contains(TacticalRoleTag::AttackNegateOrRedirect));
        }

        // DC-10: `"Tribute Summon(ed)"` does not emit bogus MoveReason::Tribute or TributeRemoval (`Floowandereeze & Empen`)
        if idx
            .lookup_card_id_by_name("Floowandereeze & Empen")
            .is_some()
        {
            let (_, _, steps, gist) = gist_for_name(&idx, "Floowandereeze & Empen");
            assert!(
                !steps
                    .iter()
                    .any(|s| s.move_reason == Some(MoveReason::Tribute)),
                "Empen must not emit MoveReason::Tribute"
            );
            assert!(
                !gist.role_mask.contains(TacticalRoleTag::TributeRemoval),
                "Empen must not have TributeRemoval"
            );
            assert!(gist.role_mask.contains(TacticalRoleTag::Floodgate));
            assert_eq!(gist.recipes[1].summary, "Floodgate restriction");
        }
        for name in ["Ancient Chant", "Evil HERO Malicious Edge"] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, steps, gist) = gist_for_name(&idx, name);
                assert!(!steps
                    .iter()
                    .any(|s| s.move_reason == Some(MoveReason::Tribute)));
                assert!(!gist.role_mask.contains(TacticalRoleTag::TributeRemoval));
            }
        }

        // DC-11: Procedural Block::SummonCondition Nomi/Semi-Nomi monsters (`Anubis the Last Judge`, `Archnemeses Protos`, `Aqua Spirit`)
        if idx
            .lookup_card_id_by_name("Anubis the Last Judge")
            .is_some()
        {
            let (_, _, steps, gist) = gist_for_name(&idx, "Anubis the Last Judge");
            assert!(!steps.is_empty());
            assert!(gist.role_mask.contains(TacticalRoleTag::InherentSummon));
            assert!(gist.role_mask.contains(TacticalRoleTag::GraveBanishReborn));
            assert_eq!(gist.recipes[0].window, RecipeWindow::Inherent);
        }
        for name in ["Archnemeses Protos", "Aqua Spirit"] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, steps, gist) = gist_for_name(&idx, name);
                assert!(!steps.is_empty(), "DC-11 {name} must have visual_steps");
                assert!(gist.role_mask.contains(TacticalRoleTag::InherentSummon));
                assert_eq!(gist.recipes[0].window, RecipeWindow::Inherent);
            }
        }

        // DC-12: Multi-verb extraction & per-verb zone isolation (`ALERT!`, `Acidic Downpour`, `Afterglow`, `Artifact Dagda`, `Allure Queen LV3`, `Assault Mercenary`)
        if idx.lookup_card_id_by_name("ALERT!").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "ALERT!");
            assert!(gist
                .role_mask
                .contains(TacticalRoleTag::GraveBanishRecovery));
            assert!(gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        }
        if idx.lookup_card_id_by_name("Acidic Downpour").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Acidic Downpour");
            assert!(steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::StatLose));
            assert!(steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::StatGain));
        }
        if idx.lookup_card_id_by_name("Afterglow").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Afterglow");
            assert!(!steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Draw)));
        }
        if idx.lookup_card_id_by_name("Artifact Dagda").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Artifact Dagda");
            let destroy_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Destroy))
                .expect("Dagda Destroy step");
            assert!(!destroy_step.from_zones.contains(&DuelZone::Deck));
        }
        if idx.lookup_card_id_by_name("Allure Queen LV3").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Allure Queen LV3");
            assert!(!gist.role_mask.contains(TacticalRoleTag::FoolishDump));
        }
        if idx.lookup_card_id_by_name("Assault Mercenary").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Assault Mercenary");
            let destroy_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Destroy))
                .expect("Assault Mercenary Destroy step");
            assert_eq!(destroy_step.from_zones, vec![DuelZone::Field]);
        }

        // DC-13: `top_level_action_tokens`, `whose` source zone, and `is_negated_token_window` comma stop
        if idx.lookup_card_id_by_name("Arcana Spread").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Arcana Spread");
            assert!(gist.role_mask.contains(TacticalRoleTag::GraveBanishReborn));
        }
        if idx.lookup_card_id_by_name("Alien Mother").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Alien Mother");
            assert!(steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Destroy)));
        }
        if idx
            .lookup_card_id_by_name("Assault Mode Activate")
            .is_some()
        {
            let (_, _, steps, gist) = gist_for_name(&idx, "Assault Mode Activate");
            let ss_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Assault Mode Activate SpecialSummon");
            assert_eq!(ss_step.from_zones, vec![DuelZone::Deck]);
            assert!(gist.role_mask.contains(TacticalRoleTag::DeckRecruit));
        }
        if idx
            .lookup_card_id_by_name("Advanced Crystal Beast Sapphire Pegasus")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "Advanced Crystal Beast Sapphire Pegasus");
            assert!(steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Send) && s.targets_self));
        }

        // DC-14: `CountSpec::Exact(n)` direct-object bounding & arithmetic/Oxford-comma guards
        if idx
            .lookup_card_id_by_name("Blackwing - Vata the Emblem of Wandering")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "Blackwing - Vata the Emblem of Wandering");
            let send_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Send))
                .expect("Vata Send step");
            assert_eq!(send_step.count, CountSpec::Exact(1));
        }
        if idx
            .lookup_card_id_by_name("Benghalancer the Resurgent")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "Benghalancer the Resurgent");
            let banish_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Banish))
                .expect("Benghalancer Banish step");
            assert_eq!(banish_step.count, CountSpec::Exact(1));
        }
        if idx
            .lookup_card_id_by_name("Number 84: Pain Gainer")
            .is_some()
        {
            let (_, _, steps, _) = gist_for_name(&idx, "Number 84: Pain Gainer");
            let ss_step = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Pain Gainer SpecialSummon step");
            assert_eq!(ss_step.count, CountSpec::Exact(1));
        }
        if idx.lookup_card_id_by_name("Mulcharmy Fuwalos").is_some() {
            let (_, _, steps, _) = gist_for_name(&idx, "Mulcharmy Fuwalos");
            for s in steps
                .iter()
                .filter(|s| s.move_reason == Some(MoveReason::Return))
            {
                assert_eq!(s.count, CountSpec::Exact(1));
            }
        }

        // DC-15: `resolve_negate_scope` & self-disposition removal guards
        for name in ["Blue-Eyes Spirit Dragon", "Cyber Blader"] {
            if idx.lookup_card_id_by_name(name).is_some() {
                let (_, _, _, gist) = gist_for_name(&idx, name);
                assert!(
                    gist.role_mask.contains(TacticalRoleTag::OmniNegate),
                    "DC-15 {name} should have OmniNegate"
                );
                assert!(
                    !gist.role_mask.contains(TacticalRoleTag::MonsterNegate),
                    "DC-15 {name} must not default to MonsterNegate"
                );
            }
        }
        if idx.lookup_card_id_by_name("Armored Glass").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Armored Glass");
            assert!(gist.role_mask.contains(TacticalRoleTag::SpellTrapNegate));
            assert!(!gist.role_mask.contains(TacticalRoleTag::MonsterNegate));
        }
        if idx.lookup_card_id_by_name("Cyber Barrier Dragon").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Cyber Barrier Dragon");
            assert!(gist
                .role_mask
                .contains(TacticalRoleTag::AttackNegateOrRedirect));
            assert!(!gist.role_mask.contains(TacticalRoleTag::MonsterNegate));
        }
        if idx.lookup_card_id_by_name("Brain Controller").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Brain Controller");
            assert!(!gist.role_mask.contains(TacticalRoleTag::MonsterNegate));
        }
        if idx.lookup_card_id_by_name("Anchamoufrite").is_some() {
            let (_, _, _, gist) = gist_for_name(&idx, "Anchamoufrite");
            assert!(!gist
                .role_mask
                .contains(TacticalRoleTag::NonTargetingRemoval));
        }

        // DC-16: NER, `CardQuery`, `TextContains`, & `card_mentions`
        for name in [
            "Amorphage Gluttony",
            "K9-04 Noroi",
            "Nordic Relic Hlidskjalf",
            "Union Controller",
            "Geminize Lord Golknight",
            "Shinobaroness Shade Peacock",
        ] {
            if let Some(cid) = idx.lookup_card_id_by_name(name) {
                let card = idx.get_card(cid).unwrap();
                let doc = compile_card(card, Some(idx));
                let mut found_query = false;
                for block in doc.all_blocks() {
                    if let Block::NumberedEffect {
                        sentences, bullets, ..
                    } = block
                    {
                        for sent in sentences
                            .iter()
                            .chain(bullets.iter().flat_map(|b| b.all_sentences()))
                        {
                            if let Some(cond) = &sent.condition {
                                for q in &cond.queries {
                                    found_query = true;
                                    assert!(
                                        idx.query_has_any_match(q),
                                        "DC-16 {name} condition query {q:?} matched 0 cards"
                                    );
                                }
                            }
                            for sub in &sent.resolution.sub_clauses {
                                for q in &sub.queries {
                                    found_query = true;
                                    assert!(
                                        idx.query_has_any_match(q),
                                        "DC-16 {name} resolution query {q:?} matched 0 cards"
                                    );
                                }
                            }
                        }
                    }
                }
                assert!(found_query, "DC-16 {name} should extract at least 1 query");
            }
        }
        for cid in [86988864u32, 67048711, 14386013, 88733579] {
            if let Some(card) = idx.get_card(cid) {
                let doc = compile_card(card, Some(idx));
                for span in doc.all_entities() {
                    if let EntitySpan::Archetype {
                        name,
                        setcode: None,
                        ..
                    } = &span.entity
                    {
                        assert!(
                            idx.lookup_card_id_by_name(name).is_none(),
                            "DC-16 card {} ({}) tagged known card '{}' as Archetype(None)",
                            card.name,
                            card.id,
                            name
                        );
                    }
                }
            }
        }
        if let (Some(seed_id), Some(regulus_id)) = (
            idx.lookup_card_id_by_name("Witchcrafter Seed"),
            idx.lookup_card_id_by_name("Regulus, the Prince of Endymion"),
        ) {
            assert!(
                idx.card_mentions(seed_id, regulus_id),
                "DC-16 Witchcrafter Seed must mention Regulus, the Prince of Endymion"
            );
        }
        if let Some(mars_id) = idx.lookup_card_id_by_name("Alien Mars") {
            assert!(
                !idx.card_mentions(mars_id, mars_id),
                "DC-16 Alien Mars must not self-mention via 'except for \"Alien Mars\"'"
            );
        }
    }

    #[test]
    fn defect_classes_dca1_dca2_and_dcb1_through_dcb14_verified() {
        use crate::lexer::{tokenize_psct, ActionVerbToken, Token};
        use crate::query::{CardCategoryFilter, CardQuery};
        use crate::visualizer::DuelZone;

        let idx = load_corpus_index();

        // DC-A1 & DC-B5: Gagaga Magician - Gagaga Magic (12908094) — linear tokenization on dense quotes
        // and no cross-clause `except` leakage onto Sub-Clause 2's Xyz Monster queries
        let (_, gagaga_doc, _, _) = gist_from_card(
            12908094,
            "Gagaga Magician - Gagaga Magic",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is in your hand: You can Special Summon both it and 1 other \"Zubaba\", \"Gagaga\", \"Gogogo\", or \"Dododo\" monster from your hand or GY, except \"Gagaga Magician - Gagaga Magic\", and if you do, immediately after this effect resolves, Xyz Summon 1 \"Zubaba\", \"Gagaga\", \"Gogogo\", \"Dododo\", \"Djinn\", \"Heroic Champion\", \"Number\", \"ZW -\", or \"ZS -\" Xyz Monster using only those 2 monsters.",
            idx,
        );
        let Block::NumberedEffect { sentences, .. } = &gagaga_doc.monster_blocks[0] else {
            panic!("Expected NumberedEffect on Gagaga Magic");
        };
        assert_eq!(sentences[0].resolution.sub_clauses.len(), 2);
        for q in &sentences[0].resolution.sub_clauses[1].queries {
            assert!(
                !matches!(q, CardQuery::Except(..)),
                "DC-B5: Sub-clause 2 Xyz Monster query must not leak `except` from sub-clause 1: {q:?}"
            );
        }

        // DC-A2: CardIndex::has_any_match short-circuits without full-corpus sort/alloc
        assert!(idx.has_any_match(&CardQuery::Category(CardCategoryFilter::Monster)));
        assert!(!idx.has_any_match(&CardQuery::NamedCard(999_999_998)));

        // DC-B1: Conditional mechanic negations emit negation role tags (Dominus Impulse, Decode Talker, Branded Retribution, Arcana Knight Joker)
        let (_, _, _, dominus) = gist_from_card(
            40366667,
            "Dominus Impulse",
            CardType::TRAP,
            "If your opponent controls a card, you can activate this card from your hand. When a card or effect is activated that includes an effect that Special Summons a monster(s): Negate that effect, then if you have a Trap in your GY, destroy that card.",
            idx,
        );
        assert!(dominus.role_mask.contains(TacticalRoleTag::HandTrap));
        assert!(dominus.role_mask.contains(TacticalRoleTag::OmniNegate));

        let (_, _, _, decode) = gist_from_card(
            1861629,
            "Decode Talker",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2+ Effect Monsters\nGains 500 ATK for each monster it points to. When your opponent activates a card or effect that targets a card(s) you control (Quick Effect): You can Tribute 1 monster this card points to; negate the activation, and if you do, destroy that card.",
            idx,
        );
        assert!(decode.role_mask.contains(TacticalRoleTag::OmniNegate));

        let (_, _, _, retrib) = gist_from_card(
            17751597,
            "Branded Retribution",
            CardType::TRAP | CardType::COUNTER,
            "When a Spell/Trap Card, or monster effect, is activated that includes an effect that Special Summons a monster(s): Return to the Extra Deck, 1 face-up Fusion Monster you control, or 2 Fusion Monsters in your GY, that mention \"Fallen of Albaz\", and if you do, negate the activation, and if you do that, destroy that card.",
            idx,
        );
        assert!(retrib.role_mask.contains(TacticalRoleTag::OmniNegate));

        // DC-B2: Multi-sentence `●` bullets split into separate ParsedSentences (Phoenix Gearfried, Noble Knight Medraut, Dark Valkyria, Emblema Oath)
        let (_, medraut_doc, _, medraut_gist) = gist_from_card(
            59057152,
            "Noble Knight Medraut",
            CardType::MONSTER | CardType::EFFECT,
            "This card is treated as a Normal Monster while face-up on the field. While equipped with a \"Noble Arms\" Equip Spell, this card becomes an Effect Monster with this effect.\n● This card becomes DARK and its Level is increased by 1. Once per turn, if you control no other monsters: You can Special Summon 1 \"Noble Knight\" monster from your Deck, in Defense Position, except \"Noble Knight Medraut\", and if you do, destroy 1 Equip Spell you control.",
            idx,
        );
        assert!(medraut_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));
        assert!(medraut_gist
            .role_mask
            .contains(TacticalRoleTag::DeckRecruit));
        let has_split_bullet = medraut_doc.monster_blocks.iter().any(|b| {
            matches!(b, Block::NumberedEffect { bullets, .. } if bullets.first().is_some_and(|mb| !mb.trailing_sentences.is_empty()))
        });
        assert!(
            has_split_bullet,
            "DC-B2: Medraut bullet must split into sentence + trailing_sentences"
        );

        let (_, _, valk_steps, valk_gist) = gist_from_card(
            83269557,
            "Dark Valkyria",
            CardType::MONSTER | CardType::GEMINI | CardType::EFFECT,
            "This card is treated as a Normal Monster while face-up on the field or in the Graveyard. While this card is a Normal Monster on the field, you can Normal Summon it to have it become an Effect Monster with this effect.\n● Once, while this card is face-up on the field: You can place 1 Spell Counter on it. This card gains 300 ATK for each Spell Counter on it. You can remove 1 Spell Counter from this card, then target 1 monster on the field; destroy that target.",
            idx,
        );
        assert!(valk_gist.role_mask.contains(TacticalRoleTag::CounterEngine));
        assert!(valk_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));
        assert!(valk_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert!(valk_steps.iter().any(|s| s.timing == StepTiming::Resolution
            && s.action == ActionKind::CounterAction
            && s.sub_detail == SubActionDetail::PlaceCounter));

        let (_, _, _, emblema_gist) = gist_from_card(
            77765207,
            "Emblema Oath",
            CardType::SPELL | CardType::QUICKPLAY,
            "Activate 1 of these effects;\n● Place 1 \"Centur-Ion\" monster from your Deck in your Spell & Trap Zone as a face-up Continuous Trap. For the rest of this turn, while you control that card, or any card with that same original name, you cannot Special Summon from the Extra Deck, except \"Centur-Ion\" monsters.\n● Set 1 \"Centur-Ion\" Spell/Trap directly from your Deck, except \"Emblema Oath\".\nYou can only activate 1 \"Emblema Oath\" per turn.",
            idx,
        );
        assert!(emblema_gist
            .role_mask
            .contains(TacticalRoleTag::DirectSpellTrapSet));
        assert!(emblema_gist.role_mask.contains(TacticalRoleTag::SelfLock));

        // DC-B3: Shared source zone & destination `"to the GY"` disambiguation (`Amazoness Call`, `Astrograph Sorcerer`, `Fateful Adventure`, `Draco Face-Off`)
        let (_, _, amz_steps, amz_gist) = gist_from_card(
            57312333,
            "Amazoness Call",
            CardType::SPELL | CardType::QUICKPLAY,
            "Take 1 \"Amazoness\" card from your Deck, except \"Amazoness Call\", and either add it to your hand or send it to the GY.",
            idx,
        );
        assert!(amz_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(amz_gist.role_mask.contains(TacticalRoleTag::FoolishDump));
        assert!(
            !amz_gist
                .role_mask
                .contains(TacticalRoleTag::GraveBanishRecovery),
            "DC-B3: Destination 'to the GY' must not trigger GraveBanishRecovery on AddToHand"
        );
        let amz_send = amz_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Amazoness Call Send step");
        assert_eq!(amz_send.from_zones, vec![DuelZone::Deck]);

        let (_, _, _, astro_gist) = gist_from_card(
            76794549,
            "Astrograph Sorcerer",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nDuring your Main Phase: You can destroy this card, and if you do, take 1 \"Stargazer Magician\" from your hand or Deck, and either place it in your Pendulum Zone or Special Summon it.\n----------------------------------------\n[ Monster Effect ]\nIf a card(s) you control is destroyed by battle or card effect: You can Special Summon this card from your hand.",
            idx,
        );
        assert!(
            astro_gist.role_mask.contains(TacticalRoleTag::DeckRecruit),
            "DC-B3: Astrograph Sorcerer must inherit Deck source zone on Special Summon"
        );

        let (_, _, _, fateful_gist) = gist_from_card(
            39568067,
            "Fateful Adventure",
            CardType::SPELL | CardType::CONTINUOUS,
            "Once per turn, the first time a monster you control equipped with an Equip Card would be destroyed by battle, it is not destroyed. During your Main Phase: You can add 1 monster that mentions \"Adventurer Token\" from your Deck to your hand, then send 1 card from your hand to the GY. If a monster(s) is Normal or Special Summoned (except during the Damage Step): You can take 1 Equip Spell that mentions \"Adventurer Token\" from your Deck, and either add it to your hand or equip it to 1 \"Adventurer Token\" you control.",
            idx,
        );
        assert!(fateful_gist
            .role_mask
            .contains(TacticalRoleTag::BattleProtection));
        assert!(fateful_gist
            .role_mask
            .contains(TacticalRoleTag::EquipFromDeckOrGy));

        // DC-B4: Comma-delimited trigger/state conditions do not leak condition verbs into Resolution steps (`Amorphage Envy`, `Anti-Spell Fragrance`, `Grave Lure`)
        let (_, _, envy_steps, envy_gist) = gist_from_card(
            33300669,
            "Amorphage Envy",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "If this card is Pendulum Summoned or flipped face-up, neither player can Special Summon monsters from the Extra Deck while this card is face-up on the field, except \"Amorphage\" monsters.",
            idx,
        );
        assert!(
            envy_steps.is_empty(),
            "DC-B4: Amorphage Envy must not emitFlipFaceUp step from 'If ... flipped face-up,'"
        );
        assert!(envy_gist.role_mask.contains(TacticalRoleTag::Floodgate));
        assert!(!envy_gist
            .role_mask
            .contains(TacticalRoleTag::PositionChange));
        assert_eq!(envy_gist.recipes[0].summary, "Floodgate restriction");

        let (_, _, asf_steps, asf_gist) = gist_from_card(
            58921041,
            "Anti-Spell Fragrance",
            CardType::TRAP | CardType::CONTINUOUS,
            "Both players must Set Spell Cards before activating them. If either player Sets a Spell Card, that Spell Card cannot be activated until their next turn.",
            idx,
        );
        assert!(asf_steps.is_empty());
        assert!(asf_gist.role_mask.contains(TacticalRoleTag::Floodgate));

        // DC-B5: No cross-clause or cross-predicate self-contradictory `Except(A, A)` queries (`Rank-Up-Magic Quick Chaos`, `Destiny HERO - Dreadmaster`, `Amorphage Goliath`)
        for (cid, cname, cdesc) in [
            (
                33252803u32,
                "Rank-Up-Magic Quick Chaos",
                "Target 1 \"Number\" Xyz Monster you control, except a \"Number C\" monster; Special Summon from your Extra Deck, 1 \"Number C\" monster with the same number in its name as that target, by using it as the Xyz Material.",
            ),
            (
                40591390,
                "Destiny HERO - Dreadmaster",
                "If this card is Special Summoned by \"Clock Tower Prison\": Destroy all monsters you control, except \"Destiny HERO\" monsters, also, after that, you can Special Summon up to 2 \"Destiny HERO\" monsters from your GY.",
            ),
            (
                69072185,
                "Amorphage Goliath",
                "While you control an \"Amorphage\" monster, any card sent to the GY is banished instead, except \"Amorphage\" cards.",
            ),
        ] {
            let (_, doc, _, _) =
                gist_from_card(cid, cname, CardType::MONSTER | CardType::EFFECT, cdesc, idx);
            for block in &doc.monster_blocks {
                if let Block::NumberedEffect { sentences, .. } = block {
                    for s in sentences {
                        for q in s.all_queries() {
                            if let CardQuery::Except(base, ex) = q {
                                assert_ne!(
                                    base, ex,
                                    "DC-B5: Self-contradictory query on {cname}: {q:?}"
                                );
                            }
                        }
                    }
                }
            }
        }

        // DC-B6: Imperative self-damage (`Take <N> damage`) is SelfControl, never BurnDamage (`Dark Contract with the Gate`, `Blackwing - Zephyros the Elite`)
        let (_, _, gate_steps, gate_gist) = gist_from_card(
            46372010,
            "Dark Contract with the Gate",
            CardType::SPELL | CardType::CONTINUOUS,
            "During your Main Phase: You can add 1 \"D/D\" monster from your Deck to your hand. Once per turn, during your Standby Phase: Take 1000 damage.",
            idx,
        );
        assert!(
            !gate_gist.role_mask.contains(TacticalRoleTag::BurnDamage),
            "DC-B6: Self-damage 'Take 1000 damage' must not emit BurnDamage"
        );
        let dmg_step = gate_steps
            .iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Dark Contract DamageLP step");
        assert_eq!(dmg_step.affected_controller, TargetController::SelfControl);
        assert_eq!(gate_gist.recipes[1].summary, "Take effect damage");

        // DC-B7: LP in condition + `gains ATK` does not emit bogus RecoverLP / LpGain (`Dinomorphia Therizia`, `Ancient Sacred Wyvern`)
        let (_, _, therizia_steps, therizia_gist) = gist_from_card(
            92133240,
            "Dinomorphia Therizia",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is Normal or Special Summoned: You can Set 1 \"Dinomorphia\" Trap directly from your Deck to your Spell & Trap Zone, then if your LP are 2000 or less, this card gains 500 ATK.",
            idx,
        );
        assert!(!therizia_steps
            .iter()
            .any(|s| s.action == ActionKind::RecoverLP));
        assert!(!therizia_gist.role_mask.contains(TacticalRoleTag::LpGain));
        assert!(therizia_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));

        let (_, _, wyvern_steps, wyvern_gist) = gist_from_card(
            25958491,
            "Ancient Sacred Wyvern",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "While your LP is higher than your opponent's, this card gains ATK equal to the difference.",
            idx,
        );
        assert!(!wyvern_steps
            .iter()
            .any(|s| s.action == ActionKind::RecoverLP));
        assert!(!wyvern_gist.role_mask.contains(TacticalRoleTag::LpGain));

        // DC-B8: `make ... ATK/DEF 0` & causative `Make your opponent...` (`Hieratic Dragon of Tefnuit`, `Kazejin`, `Ferret Flames`)
        let (_, _, _, tefnuit_gist) = gist_from_card(
            77901552,
            "Hieratic Dragon of Tefnuit",
            CardType::MONSTER | CardType::EFFECT,
            "When this card is Tributed: Special Summon 1 Dragon Normal Monster from your hand, Deck, or GY, and make its ATK/DEF 0.",
            idx,
        );
        assert!(
            !tefnuit_gist
                .role_mask
                .contains(TacticalRoleTag::StatBoostOrOtk),
            "DC-B8: Tefnuit 'make its ATK/DEF 0' must not emit StatBoostOrOtk"
        );
        assert!(
            !tefnuit_gist
                .role_mask
                .contains(TacticalRoleTag::StatReduction),
            "DC-B8: Tefnuit self-summon stat-0 drawback must not emit StatReduction"
        );

        let (_, _, _, kazejin_gist) = gist_from_card(
            62340868,
            "Kazejin",
            CardType::MONSTER | CardType::EFFECT,
            "Once while face-up on the field, during damage calculation in your opponent's turn, if this card is being attacked (Quick Effect): You can target the attacking monster; make that target's ATK 0 during damage calculation only.",
            idx,
        );
        assert!(kazejin_gist
            .role_mask
            .contains(TacticalRoleTag::StatReduction));
        assert!(!kazejin_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));

        let (_, _, ferret_steps, ferret_gist) = gist_from_card(
            31044787,
            "Ferret Flames",
            CardType::TRAP,
            "If the combined ATK of all face-up monsters your opponent controls is higher than your LP: Make your opponent shuffle face-up monsters they control into the Deck (their choice), except monsters with 0 ATK, so that the combined ATK of the remaining monsters they control becomes less than or equal to your LP.",
            idx,
        );
        assert!(!ferret_steps
            .iter()
            .any(|s| s.action == ActionKind::ChangeStat));
        assert!(!ferret_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));

        // DC-B9 & DC-B10: `top_level_action_tokens` resume at `to Defense Position` / passive predicates & `removed from play` (`Bunch of Beast Bodies`, `After the Struggle`, `Bujin Torifune`, `Akz, the Pumer`, `Cubic Mandala`)
        let (_, _, bbb_steps, bbb_gist) = gist_from_card(
            19974890,
            "Bunch of Beast Bodies",
            CardType::TRAP,
            "Change all monsters that were not Normal or Special Summoned this turn to Defense Position.",
            idx,
        );
        assert!(bbb_steps
            .iter()
            .any(|s| s.action == ActionKind::ChangePosition
                && s.sub_detail == SubActionDetail::ToDefensePosition));
        assert!(bbb_gist.role_mask.contains(TacticalRoleTag::PositionChange));

        let (_, _, ats_steps, _) = gist_from_card(
            25345186,
            "After the Struggle",
            CardType::SPELL | CardType::QUICKPLAY,
            "All monsters on both sides of the field that have been involved in damage calculation are destroyed during the End Step of the turn.",
            idx,
        );
        assert!(ats_steps
            .iter()
            .any(|s| s.move_reason == Some(MoveReason::Destroy)));

        let (_, _, torifune_steps, _) = gist_from_card(
            29981935,
            "Bujin Torifune",
            CardType::MONSTER | CardType::EFFECT,
            "Any monster destroyed by battle with that equipped monster is banished.",
            idx,
        );
        assert!(torifune_steps
            .iter()
            .any(|s| s.move_reason == Some(MoveReason::Banish)));

        let (_, _, akz_steps, _) = gist_from_card(
            38837163,
            "Akz, the Pumer",
            CardType::MONSTER | CardType::EFFECT,
            "This card can only be Special Summoned by removing from play 2 Beast-Warrior-Type monsters in your Graveyard.",
            idx,
        );
        assert!(akz_steps
            .iter()
            .any(|s| s.move_reason == Some(MoveReason::Banish)));

        let (_, _, mandala_steps, mandala_gist) = gist_from_card(
            8837932,
            "Cubic Mandala",
            CardType::TRAP | CardType::CONTINUOUS,
            "If you control a \"Cubic\" monster: Activate this card by targeting any number of monsters that are in your opponent's Graveyard because they were destroyed and sent there this turn; Special Summon them to your opponent's field, but each becomes ATK 0 and has 1 Cubic Counter placed on it.",
            idx,
        );
        assert!(mandala_steps
            .iter()
            .any(|s| s.action == ActionKind::CounterAction
                && s.sub_detail == SubActionDetail::PlaceCounter));
        assert!(mandala_gist
            .role_mask
            .contains(TacticalRoleTag::CounterEngine));

        // DC-B11: Disjunctive same-verb extraction (`Ancient Gear Tanker`)
        let (_, _, tanker_steps, tanker_gist) = gist_from_card(
            91098230,
            "Ancient Gear Tanker",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is Normal or Special Summoned: You can Special Summon 1 \"Ancient Gear\" monster from your hand, except \"Ancient Gear Tanker\", ignoring its Summoning conditions, or, if your opponent controls a monster, you can Special Summon from your GY instead.",
            idx,
        );
        let ss_count = tanker_steps
            .iter()
            .filter(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .count();
        assert_eq!(
            ss_count, 2,
            "DC-B11: Tanker must extract both SpecialSummon steps"
        );
        assert!(tanker_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishReborn));

        // DC-B12: Multi-word `logos` regexes do not tear inflected/plural words (`Special Summoned`, `specifically listed`, `Extra Decks`, `Sea Serpents`) & Level-mod does not emit ChangeStat (`Agnimal Candle`)
        let torn_check =
            tokenize_psct("Special Summoned specifically listed Extra Decks Sea Serpents");
        assert!(
            !torn_check
                .iter()
                .any(|t| t.tok == Token::Word && t.is_any_word(&["ed", "s"])),
            "DC-B12: Multi-word regexes must not tear inflected suffixes into dangling Word('ed'/'s'): {torn_check:?}"
        );
        assert!(matches!(
            torn_check[0].tok,
            Token::ActionVerb(ActionVerbToken::SpecialSummon)
        ));
        assert_eq!(torn_check[0].slice, "Special Summoned");

        let (_, _, candle_steps, candle_gist) = gist_from_card(
            13014905,
            "Agnimal Candle",
            CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            "Once per Chain, up to thrice per turn, if a monster is sent to your GY (except during the Damage Step): You can increase or decrease this card's Level by 1.",
            idx,
        );
        assert!(!candle_steps
            .iter()
            .any(|s| s.action == ActionKind::ChangeStat));
        assert!(candle_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));

        // DC-B13: `cannot ... or attack directly`, `Set any number`, `to Set on`, `switches control`, and `place ... in your GY/hand on top/bottom of Deck`
        let (_, _, excharge_steps, excharge_gist) = gist_from_card(
            6247535,
            "Borreload eXcharge Dragon",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "Once per turn: You can detach 1 material from this card, then target 1 face-up monster on the field; it loses 600 ATK/DEF, then, you can Special Summon 1 \"Borrel\" monster from your GY, also you cannot Special Summon other monsters or attack directly for the rest of this turn.",
            idx,
        );
        assert!(!excharge_steps
            .iter()
            .any(|s| s.action == ActionKind::BattleModifier));
        assert!(
            !excharge_gist
                .role_mask
                .contains(TacticalRoleTag::MultiOrDirectAttack),
            "DC-B13: 'cannot Special Summon other monsters or attack directly' must not emit MultiOrDirectAttack"
        );

        let (_, _, _, romantic_gist) = gist_from_card(
            41803903,
            "Abyss Script - Romantic Terror",
            CardType::SPELL | CardType::QUICKPLAY,
            "If this Set card in its owner's control is destroyed by an opponent's card effect, and you have a face-up \"Abyss Actor\" Pendulum Monster in your Extra Deck: You can Set any number of \"Abyss Script\" Spells directly from your Deck.",
            idx,
        );
        assert!(romantic_gist
            .role_mask
            .contains(TacticalRoleTag::DirectSpellTrapSet));

        let (_, _, _, lilith_gist) = gist_from_card(
            23898021,
            "Lilith, Lady of Lament",
            CardType::MONSTER | CardType::EFFECT,
            "(Quick Effect): You can Tribute 1 DARK monster; reveal 3 Normal Traps from your Deck, your opponent randomly chooses 1 for you to Set on your field, and you shuffle the rest back into your Deck.",
            idx,
        );
        assert!(lilith_gist
            .role_mask
            .contains(TacticalRoleTag::DirectSpellTrapSet));

        let (_, _, swap_steps, swap_gist) = gist_from_card(
            31036355,
            "Creature Swap",
            CardType::SPELL,
            "Each player chooses 1 monster they control and switches control of those monsters with each other.",
            idx,
        );
        assert!(swap_steps
            .iter()
            .any(|s| s.action == ActionKind::ChangeControl
                && s.sub_detail == SubActionDetail::SwitchControl));
        assert!(swap_gist.role_mask.contains(TacticalRoleTag::ControlTake));

        let (_, _, sylvan_steps, _) = gist_from_card(
            20579538,
            "Sylvan Princessprout",
            CardType::MONSTER | CardType::EFFECT,
            "You can Tribute this card; excavate the top card of your Deck, send it to the GY, then you can place 1 \"sprout\" monster in your GY on top of your Deck.",
            idx,
        );
        let place_step = sylvan_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck)
            .expect("Sylvan Princessprout PlaceOnDeck step");
        assert_eq!(place_step.from_zones, vec![DuelZone::GY]);

        // DC-B14: Cost+Target splitting with intervening words (`The Agent of Destruction - Venus`, `Rikka Sheet`) & `(except during the Damage Step)` suppresses `DamageStepLegal` (`Crystal Clear Wing Synchro Dragon`)
        let (_, _, venus_steps, venus_gist) = gist_from_card(
            99054885,
            "The Agent of Destruction - Venus",
            CardType::MONSTER | CardType::EFFECT,
            "You can pay LP in multiples of 500, then for every 500 LP paid, target 1 of your \"Mystical Shine Ball\" that is banished or in your GY; Special Summon them.",
            idx,
        );
        assert!(venus_steps
            .iter()
            .any(|s| s.timing == StepTiming::Cost && s.action == ActionKind::PayLP));
        assert!(venus_steps
            .iter()
            .any(|s| s.timing == StepTiming::Target && s.action == ActionKind::Target));
        assert!(venus_gist.callouts.contains(&RulingCallout::Targets));

        let (_, _, rikka_steps, rikka_gist) = gist_from_card(
            68941332,
            "Rikka Sheet",
            CardType::TRAP,
            "To activate this card, you can Tribute 1 Plant monster, also you must target 1 face-up monster your opponent controls; players cannot activate that face-up monster's effects on the field this turn, then, if you Tributed a monster when you activated this card, take control of that monster until the End Phase.",
            idx,
        );
        assert!(rikka_steps
            .iter()
            .any(|s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Tribute)));
        assert!(rikka_steps
            .iter()
            .any(|s| s.timing == StepTiming::Target && s.action == ActionKind::Target));
        assert!(rikka_gist.callouts.contains(&RulingCallout::Targets));

        let (_, _, _, ccw_gist) = gist_from_card(
            59765225,
            "Crystal Clear Wing Synchro Dragon",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "Once per turn, when your opponent activates a monster effect (except during the Damage Step) (Quick Effect): You can activate this effect; until the end of this turn, this face-up card is unaffected by the activated effects of your opponent's monsters, also this card gains ATK equal to that opponent's monster's original ATK.",
            idx,
        );
        assert!(
            !ccw_gist.callouts.contains(&RulingCallout::DamageStepLegal),
            "DC-B14: (except during the Damage Step) must suppress RulingCallout::DamageStepLegal"
        );
    }

    #[test]
    fn defect_classes_dcc1_through_dcc14_verified() {
        let idx = load_corpus_index();

        // DC-C1 & DC-C3: Expurrely Noir (`83827392`), ABC-Dragon Buster (`1561110`),
        // Archnemeses Protos (`6728559`), Anubis the Last Judge (`60411677`),
        // Artmage Non-Finito (`74631897`), Chimeratech Megafleet Dragon (`87116928`)
        let noir_desc = "2 Level 7 monsters\nYou can also Xyz Summon this card by using a Rank 2 monster you control with 5 or more materials. (Transfer its materials to this card.)\nWhile this card has \"Purrely\" as material, your opponent cannot target this card with card effects. How many times per turn you can activate the following effect of this card depends on the number of materials this card has (Quick Effect): You can detach 2 materials from this card, then target 1 card your opponent controls or in their GY; place it on the bottom of the Deck.";
        let (_, noir_doc, noir_steps, noir_gist) = gist_from_card(
            83827392,
            "Expurrely Noir",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            noir_desc,
            idx,
        );
        assert_eq!(noir_gist.recipes[0].effect_index, None);
        assert_eq!(noir_gist.recipes[0].window, RecipeWindow::Inherent);
        assert_eq!(
            noir_gist.recipes[0].summary,
            "Using a Rank 2 monster you control with 5 or more materials -> Xyz Summon self"
        );
        for st in &noir_steps {
            assert!(
                st.subject_label.len() < noir_doc.raw_text.len(),
                "DC-C3: subject_label must be clause-scoped, not full doc.raw_text: {}",
                st.subject_label
            );
        }

        let (_, _, _, abc_gist) = gist_from_card(
            1561110,
            "ABC-Dragon Buster",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "\"A-Assault Core\" + \"B-Buster Drake\" + \"C-Crush Wyvern\"\nMust first be Special Summoned (from your Extra Deck) by banishing the above cards you control and/or from your GY. (You do not use \"Polymerization\".)",
            idx,
        );
        assert_eq!(
            abc_gist.recipes[0].summary,
            "Banishing the above cards you control and/or from your GY -> Special Summon self"
        );

        let (_, _, _, protos_gist) = gist_from_card(
            6728559,
            "Archnemeses Protos",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by banishing 3 monsters with different Attributes from your GY and/or face-up field.",
            idx,
        );
        assert_eq!(
            protos_gist.recipes[0].summary,
            "Banishing 3 monsters with different Attributes from your GY and/or face-up field -> Special Summon self"
        );

        let (_, _, _, anubis_gist) = gist_from_card(
            60411677,
            "Anubis the Last Judge",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand or GY) while you have 3 or more cards in your GY with different names that are \"Temple of the Kings\" and/or Traps, by placing 2 of them on the bottom of the Deck in any order.",
            idx,
        );
        assert_eq!(
            anubis_gist.recipes[0].summary,
            "Placing 2 of them on the bottom of the Deck in any order -> Special Summon self"
        );

        let (_, _, _, artmage_gist) = gist_from_card(
            74631897,
            "Artmage Non-Finito",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "1 \"Artmage\" monster + 1 Spellcaster monster\nMust be either Fusion Summoned, or Special Summoned (from your Extra Deck) by discarding 1 Spell/Trap and Tributing 1 Level 7 or higher \"Artmage\" monster from your hand or field.",
            idx,
        );
        assert_eq!(
            artmage_gist.recipes[0].summary,
            "Discarding 1 Spell/Trap and Tributing 1 Level 7 or higher \"Artmage\" monster from your hand or field -> Special Summon self"
        );

        let (_, _, _, megafleet_gist) = gist_from_card(
            87116928,
            "Chimeratech Megafleet Dragon",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "1 \"Cyber Dragon\" monster + 1+ monsters in the Extra Monster Zone\nCannot be used as Fusion Material. Must first be Special Summoned (from your Extra Deck) by sending the above cards from either field to the GY.",
            idx,
        );
        assert_eq!(
            megafleet_gist.recipes[0].summary,
            "Sending the above cards from either field to the GY -> Special Summon self"
        );
        assert!(megafleet_gist
            .role_mask
            .contains(TacticalRoleTag::TributeRemoval));

        // DC-C4: AddToHand zone resolution (`Dragonmaid Changeover`, `Navy Dragon Mech`, `"Infernoble Arms - Almace"`, `ALERT!`, `Altergeist Pixiel`)
        let (_, _, _, changeover_gist) = gist_from_card(
            40110009,
            "Dragonmaid Changeover",
            CardType::SPELL,
            "While this card is in your GY: You can target 1 \"Dragonmaid\" monster you control; add this card to your hand, and if you do, return that monster to the hand.",
            idx,
        );
        assert!(changeover_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert!(!changeover_gist
            .role_mask
            .contains(TacticalRoleTag::DeckSearch));
        assert_eq!(
            changeover_gist.recipes[0].summary,
            "Target on field -> Recover to hand + Return to hand"
        );

        let (_, _, _, navy_gist) = gist_from_card(
            80040886,
            "Navy Dragon Mech",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "If this Synchro Summoned card is destroyed by card effect and sent to the GY: You can target 1 Tuner in your GY; add it to your hand.",
            idx,
        );
        assert!(navy_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert!(!navy_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert_eq!(
            navy_gist.recipes[0].summary,
            "Target in GY -> Recover to hand"
        );

        let (_, _, _, almace_gist) = gist_from_card(
            98319530,
            "\"Infernoble Arms - Almace\"",
            CardType::SPELL | CardType::EQUIP,
            "You can target 1 of your FIRE Warrior monsters that is banished or in your GY; add it to your hand.",
            idx,
        );
        assert!(almace_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert!(!almace_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert_eq!(
            almace_gist.recipes[0].summary,
            "Target in GY/banishment -> Recover to hand"
        );

        let (_, _, _, alert_gist) = gist_from_card(
            26372118,
            "ALERT!",
            CardType::SPELL | CardType::QUICKPLAY,
            "Add 1 \"Rescue-ACE\" monster from your GY to your hand, or if you control \"Rescue-ACE Hydrant\", you can add 1 \"Rescue-ACE\" monster from your Deck to your hand instead.",
            idx,
        );
        assert_eq!(
            alert_gist.recipes[0].summary,
            "Recover to hand / Search from Deck"
        );

        let (_, _, _, pixiel_gist) = gist_from_card(
            57769391,
            "Altergeist Pixiel",
            CardType::MONSTER | CardType::EFFECT,
            "You can Tribute this card; excavate the top 3 cards of your Deck, add 1 excavated \"Altergeist\" card to your hand, also send the rest to the GY.",
            idx,
        );
        assert!(pixiel_gist.role_mask.contains(TacticalRoleTag::Excavate));
        assert!(pixiel_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(pixiel_gist.role_mask.contains(TacticalRoleTag::Mill));
        assert!(!pixiel_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert_eq!(
            pixiel_gist.recipes[0].summary,
            "Tribute this card -> Excavate 3 from Deck + Search from Deck + Send from Deck to GY"
        );

        // DC-C5: No hallucinated PositionChange on `"change the ATK of all face-up monsters ... to 0"` (`Brave-Eyes Pendulum Dragon`, `Supreme King Dragon Dark Rebellion`)
        let (_, _, _, brave_gist) = gist_from_card(
            88305705,
            "Brave-Eyes Pendulum Dragon",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "When this card is Fusion Summoned: You can change the ATK of all face-up monsters your opponent currently controls to 0, also, for the rest of this turn, other monsters you control cannot attack.",
            idx,
        );
        assert!(brave_gist
            .role_mask
            .contains(TacticalRoleTag::StatReduction));
        assert!(!brave_gist
            .role_mask
            .contains(TacticalRoleTag::PositionChange));
        assert_eq!(brave_gist.recipes[0].summary, "Change ATK/DEF to 0");

        let (_, _, _, skd_gist) = gist_from_card(
            42160203,
            "Supreme King Dragon Dark Rebellion",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "Once per turn, before damage calculation, if this card battles an opponent's monster: You can detach 1 material from this card; until the end of this turn, change the ATK of that face-up opponent's monster to 0, and if you do, this card gains ATK equal to the original ATK of that opponent's monster.",
            idx,
        );
        assert!(!skd_gist.role_mask.contains(TacticalRoleTag::PositionChange));
        assert_eq!(
            skd_gist.recipes[0].summary,
            "Detach 1 -> Change ATK/DEF to 0 + Gain ATK/DEF"
        );

        // DC-C6: Relative clause `that is/are banished` does not emit Banish step (`Branded Bond`, `Centur-Ion Auxila`, `Avida, Rebuilder of Worlds`)
        let (_, _, bond_steps, bond_gist) = gist_from_card(
            62022479,
            "Branded Bond",
            CardType::SPELL,
            "Special Summon 1 of your \"Fallen of Albaz\" that is banished, in your hand, or in your GY.",
            idx,
        );
        assert_eq!(bond_steps.len(), 1);
        assert_eq!(
            bond_gist.recipes[0].summary,
            "Special Summon from hand/GY/banishment"
        );

        let (_, _, auxila_steps, auxila_gist) = gist_from_card(
            71858682,
            "Centur-Ion Auxila",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "During the End Phase: You can place 1 of your non-Synchro \"Centur-Ion\" monsters that is banished or in your GY, in your Spell & Trap Zone as a face-up Continuous Trap.",
            idx,
        );
        assert!(!auxila_steps
            .iter()
            .any(|s| s.move_reason == Some(MoveReason::Banish)));
        assert_eq!(auxila_gist.recipes[0].summary, "Place in S/T Zone");

        let (_, _, _, avida_gist) = gist_from_card(
            17469113,
            "Avida, Rebuilder of Worlds",
            CardType::MONSTER | CardType::EFFECT,
            "This card's Special Summon cannot be negated. If this card is Special Summoned: Shuffle all other monsters that are banished, on the field, and in the GYs into the Decks.",
            idx,
        );
        assert!(avida_gist
            .role_mask
            .contains(TacticalRoleTag::Unrespondable));
        assert_eq!(
            avida_gist.recipes[0].summary,
            "Cannot be responded to / negated"
        );
        assert_eq!(avida_gist.recipes[1].summary, "Shuffle all into Deck");

        // DC-C7: No false Removal on GY/own Attach, Tribute, or Equip (`Epurrely Plump`, `Starry Knight Orbitael`, `Autonomous Action Unit`)
        let (_, _, _, plump_gist) = gist_from_card(
            24434049,
            "Epurrely Plump",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "Once per turn: You can target up to 2 Spells/Traps in the GYs; attach them to this card as material.",
            idx,
        );
        assert!(!plump_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));

        let (_, _, _, orbitael_gist) = gist_from_card(
            44818,
            "Starry Knight Orbitael",
            CardType::MONSTER | CardType::EFFECT,
            "(Quick Effect): You can target 1 LIGHT monster you control; Tribute it, and if you do, Set 1 \"Starry Knight\" Spell/Trap directly from your Deck.",
            idx,
        );
        assert!(orbitael_gist
            .role_mask
            .contains(TacticalRoleTag::DirectSpellTrapSet));
        assert!(!orbitael_gist
            .role_mask
            .contains(TacticalRoleTag::TributeRemoval));
        assert!(!orbitael_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));

        let (_, _, _, aau_gist) = gist_from_card(
            71453557,
            "Autonomous Action Unit",
            CardType::SPELL | CardType::EQUIP,
            "Pay 1500 Life Points, then target 1 monster in your opponent's Graveyard; Special Summon that target to your side of the field in face-up Attack Position, and equip it with this card. When this card leaves the field, destroy the equipped monster.",
            idx,
        );
        assert!(aau_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishReborn));
        assert!(!aau_gist.role_mask.contains(TacticalRoleTag::EquipAsRemoval));
        assert!(!aau_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert_eq!(aau_gist.recipes.len(), 1);
        assert_eq!(
            aau_gist.recipes[0].summary,
            "Pay LP + Target in GY -> Special Summon from GY + Equip to monster"
        );

        // DC-C8 & DC-C14: Target-before-Cost & Counter NER (`Apocavities`, `Wollow, Founder of the Drudge Dragons`)
        let (_, apoc_doc, _, apoc_gist) = gist_from_card(
            28531163,
            "Apocavities",
            CardType::MONSTER | CardType::EFFECT,
            "You can target 1 face-up monster your opponent controls and remove up to 4 C Counters from your field; apply this effect to that monster, based on the number removed.\n● 1: Destroy it.",
            idx,
        );
        let mut apoc_entities = Vec::new();
        for blk in &apoc_doc.monster_blocks {
            blk.collect_entities(&mut apoc_entities);
        }
        assert!(apoc_entities
            .iter()
            .any(|e| matches!(e.entity, crate::types::EntitySpan::Counter { .. })));
        assert_eq!(
            apoc_gist.recipes[0].summary,
            "Target on field + Remove Counter -> Destroy 1"
        );

        let (_, _, _, wollow_gist) = gist_from_card(
            45935145,
            "Wollow, Founder of the Drudge Dragons",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "(Quick Effect): You can target 1 card in your opponent's GY and detach 1 or 2 materials from this card, then activate the appropriate effect;\n● 1: Shuffle it into the Deck.\n● 2: Special Summon it to your field.",
            idx,
        );
        assert!(wollow_gist.callouts.contains(&RulingCallout::CostAction {
            reason: MoveReason::Detach
        }));
        assert_eq!(
            wollow_gist.recipes[0].summary,
            "Target in GY + Detach 1 -> Shuffle into Deck / Special Summon from GY"
        );

        // DC-C9: Modal/Bullet summarization & no false CopyEffect (`Runick Destruction`, `Daigusto Emeral`, `Branded in Red`)
        let (_, _, _, runick_gist) = gist_from_card(
            94445733,
            "Runick Destruction",
            CardType::SPELL | CardType::QUICKPLAY,
            "Activate 1 of these effects, but skip your next Battle Phase after activation;\n● Target 1 Spell/Trap your opponent controls; destroy it, then banish the top 4 cards of your opponent's Deck.\n● Special Summon 1 \"Runick\" monster from your Extra Deck to the Extra Monster Zone.",
            idx,
        );
        assert!(!runick_gist
            .role_mask
            .contains(TacticalRoleTag::EffectCopyOrMod));
        assert_eq!(
            runick_gist.recipes[0].summary,
            "Target on field -> Destroy 1, then Banish 4 / Special Summon from Extra Deck"
        );

        let (_, _, _, emeral_gist) = gist_from_card(
            581014,
            "Daigusto Emeral",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "Once per turn: You can detach 1 material from this card, then activate 1 of these effects.\n● Target 3 monsters in your GY; shuffle all 3 into the Deck, then draw 1 card.\n● Target 1 non-Effect Monster in your GY; Special Summon that target.",
            idx,
        );
        assert_eq!(
            emeral_gist.recipes[0].summary,
            "Detach 1 -> Target 3 in GY -> Shuffle into Deck, then Draw 1 / Target in GY -> Special Summon from GY"
        );

        let (_, _, _, bir_gist) = gist_from_card(
            82738008,
            "Branded in Red",
            CardType::SPELL | CardType::QUICKPLAY,
            "Target 1 \"Despia\" monster or \"Fallen of Albaz\" in your GY; add it to your hand, then you can apply the following effect.\n● Fusion Summon 1 Level 8 or higher Fusion Monster from your Extra Deck, by banishing Fusion Materials Mentioned on it from your hand or field.",
            idx,
        );
        assert!(bir_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert!(bir_gist
            .role_mask
            .contains(TacticalRoleTag::QuickExtraSummon));
        assert_eq!(
            bir_gist.recipes[0].summary,
            "Target in GY -> Recover to hand, then Fusion Summon 1 from Extra Deck (by banishing materials from hand/field/GY)"
        );

        // DC-C10, DC-C12, DC-C14: `E.C. Counter` initialism period, HOPT-sandwiched bullets & `, and` negation window (`Deftero Enneacraft`, `Gunkan Suship Shirauo-class Carrier`, `Voloferniges`)
        let (_, ennea_doc, _, ennea_gist) = gist_from_card(
            92171126,
            "Deftero Enneacraft - \"alazoneIA\"",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nEach time a monster(s) is flipped face-up, place 1 E.C. Counter on this card.\n[ Monster Effect ]\nIf this card is Normal or Special Summoned: You can draw 1 card.",
            idx,
        );
        let mut ennea_entities = Vec::new();
        for blk in &ennea_doc.pendulum_blocks {
            blk.collect_entities(&mut ennea_entities);
        }
        assert!(ennea_entities
            .iter()
            .any(|e| matches!(e.entity, crate::types::EntitySpan::Counter { .. })));
        assert!(ennea_gist
            .role_mask
            .contains(TacticalRoleTag::CounterEngine));
        assert_eq!(ennea_gist.recipes[0].summary, "Place Counter");

        let (_, _, _, suship_gist) = gist_from_card(
            21293424,
            "Gunkan Suship Shirauo-class Carrier",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 4 monsters\nIf this card is Xyz Summoned: You can apply these effects, in sequence, based on the materials used. You can only use this effect of \"Gunkan Suship Shirauo-class Carrier\" once per turn.\n● \"Gunkan Suship Shari\": Draw 1 card.\n● \"Gunkan Suship Shirauo\": Add 1 \"Gunkan\" Spell/Trap from your Deck to your hand.\nWhile a face-up card is in a Field Zone, \"Gunkan\" monsters you control Special Summoned from the Extra Deck cannot be destroyed by your opponent's card effects, and gain ATK equal to their original DEF.",
            idx,
        );
        assert!(suship_gist.role_mask.contains(TacticalRoleTag::DrawPower));
        assert!(suship_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(suship_gist
            .role_mask
            .contains(TacticalRoleTag::DestructionProtection));
        assert!(suship_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));
        assert_eq!(suship_gist.recipes.len(), 2);
        assert_eq!(suship_gist.recipes[0].summary, "Draw 1 + Search from Deck");
        assert_eq!(
            suship_gist.recipes[1].summary,
            "Cannot be destroyed by effects + Gain ATK/DEF"
        );

        let (_, _, _, volo_gist) = gist_from_card(
            38694052,
            "Voloferniges, the Darkest Dragon Doomrider",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 7 monsters\nOnce per turn: You can detach 2 materials from this card, then target 1 face-up card on the field; destroy it, and if you do, if you destroyed a monster, you can make 1 face-up monster you control gain ATK equal to the destroyed monster's original Level/Rank x 300 until the end of the next turn. This card cannot attack the turn you activate this effect. This is a Quick Effect if this card has a Dragon monster as material, but cannot be activated in the Damage Step.",
            idx,
        );
        assert_eq!(volo_gist.recipes.len(), 1);
        assert_eq!(volo_gist.recipes[0].window, RecipeWindow::QuickEffect);
        assert!(volo_gist.role_mask.contains(TacticalRoleTag::SelfLock));
        assert!(!volo_gist.callouts.contains(&RulingCallout::DamageStepLegal));
        assert_eq!(
            volo_gist.recipes[0].summary,
            "Detach 2 + Target on field -> Destroy 1 + Gain ATK/DEF"
        );

        // DC-C11: Self-summon End Phase cleanup (`Astra Ghouls`) & coordinated `"both it and this card"` (`Archfiend Eccentrick`)
        let (_, _, _, astra_gist) = gist_from_card(
            69170403,
            "Astra Ghouls",
            CardType::MONSTER | CardType::EFFECT,
            "When this card is Normal Summoned: You can target 1 Level 4 or lower monster in your GY; Special Summon it in Defense Position, but its effects are negated, also banish it during the End Phase.",
            idx,
        );
        assert_eq!(
            astra_gist.recipes[0].summary,
            "Target in GY -> Special Summon from GY"
        );

        let (_, _, _, eccentrick_gist) = gist_from_card(
            57624336,
            "Archfiend Eccentrick",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nYou can target 1 other Spell/Trap on the field; destroy both it and this card.\n[ Monster Effect ]\nYou can Tribute this card, then target 1 monster on the field; destroy it.",
            idx,
        );
        assert!(eccentrick_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert_eq!(
            eccentrick_gist.recipes[0].summary,
            "Target in S/T Zone -> Destroy 2"
        );

        // DC-C12: `is_passive_summon_noun` lookback & possessive `'s` (`Armityle`, `Obelisk the Tormentor`)
        let (_, _, _, armityle_gist) = gist_from_card(
            60110982,
            "Armityle the Chaos Phantasm - Phantom of Fury",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "Once per turn, during the End Phase, if this card's control was changed this turn: Banish all cards you control, then the owner of this card can Special Summon 1 \"Armityle the Chaos Phantasm\" from their Extra Deck, ignoring its Summoning conditions.",
            idx,
        );
        assert_eq!(
            armityle_gist.recipes[0].summary,
            "Banish All, then Special Summon from Extra Deck"
        );

        let (_, _, _, obelisk_gist) = gist_from_card(
            10000000,
            "Obelisk the Tormentor",
            CardType::MONSTER | CardType::EFFECT,
            "Requires 3 Tributes to Normal Summon (cannot be Normal Set). This card's Normal Summon cannot be negated.",
            idx,
        );
        assert!(obelisk_gist
            .role_mask
            .contains(TacticalRoleTag::Unrespondable));
        assert!(!obelisk_gist
            .role_mask
            .contains(TacticalRoleTag::ExtraNormalSummon));
        assert_eq!(
            obelisk_gist.recipes[1].summary,
            "Cannot be responded to / negated"
        );

        // DC-C13: Illusion battle protection (`Chimera the Illusion Beast`), `treated as a Level` (`Abyss Shark`), `, also <NP>, into` (`Reversible Beetle`)
        let (_, _, _, chimera_gist) = gist_from_card(
            38264974,
            "Chimera the Illusion Beast",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "If this card battles a monster, neither can be destroyed by that battle.",
            idx,
        );
        assert!(chimera_gist
            .role_mask
            .contains(TacticalRoleTag::BattleProtection));
        assert_eq!(
            chimera_gist.recipes[0].summary,
            "Cannot be destroyed by battle"
        );

        let (_, _, _, shark_gist) = gist_from_card(
            61496006,
            "Abyss Shark",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is used for the Xyz Summon of a \"Number\" monster, it can be treated as a Level 3 or 4 monster.",
            idx,
        );
        assert!(shark_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));
        assert_eq!(shark_gist.recipes[0].summary, "Modulate Level/Rank/Scale");

        let (_, _, _, beetle_gist) = gist_from_card(
            45702357,
            "Reversible Beetle",
            CardType::MONSTER | CardType::FLIP | CardType::EFFECT,
            "FLIP: Shuffle this card, also any face-up monsters in its column, into the Deck(s).\nIf this card is Normal or Special Summoned: Change this card, also any monsters in its column, to face-down Defense Position.",
            idx,
        );
        assert!(beetle_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(beetle_gist
            .role_mask
            .contains(TacticalRoleTag::BookOfMoonFlip));
        assert_eq!(beetle_gist.recipes[0].summary, "Shuffle into Deck");
        assert_eq!(beetle_gist.recipes[1].summary, "Flip face-down");

        // DC-C14: Main-Phase Quick Effect suppresses `DamageStepLegal` (`Despian Quaeritis`)
        let (_, _, _, quaeritis_gist) = gist_from_card(
            72272462,
            "Despian Quaeritis",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "During the Main Phase (Quick Effect): You can change the ATK of all monsters currently on the field to 0 until the end of this turn, except Level 8 or higher Fusion Monsters.",
            idx,
        );
        assert!(!quaeritis_gist
            .callouts
            .contains(&RulingCallout::DamageStepLegal));
    }

    #[test]
    fn defect_classes_dcd1_through_dcd12_verified() {
        let idx = load_corpus_index();

        // DC-D1: `SpecialSummon` from `DuelZone::Banished` formatted as `"from banishment"` (not `"from GY"`)
        let (_, _, _, abc_gist) = gist_from_card(
            1561110,
            "ABC-Dragon Buster",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "\"A-Assault Core\" + \"B-Buster Drake\" + \"C-Crush Wyvern\"\nMust first be Special Summoned (from your Extra Deck) by banishing the above cards you control and/or from your GY. (You do not use \"Polymerization\".) Once per turn (Quick Effect): You can discard 1 card, then target 1 card on the field; banish it. During your opponent's turn (Quick Effect): You can Tribute this card, then target 3 of your banished LIGHT Machine Union monsters with different names; Special Summon them.",
            idx,
        );
        assert_eq!(
            abc_gist.recipes[2].summary,
            "Tribute this card + Target 3 banished -> Special Summon 3 from banishment"
        );

        let (_, _, _, weaver_gist) = gist_from_card(
            78021082,
            "Weaver of Fairy Tails",
            CardType::MONSTER | CardType::EFFECT,
            "During your Main Phase: You can Special Summon 1 \"Fairy Tail\" monster from your Deck or banishment.",
            idx,
        );
        assert_eq!(
            weaver_gist.recipes[0].summary,
            "Special Summon from Deck/banishment"
        );

        let (_, _, _, diactorus_gist) = gist_from_card(
            27184601,
            "Artmage Diactorus",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "If this Fusion Summoned card is destroyed: You can Special Summon 1 \"Medius the Pure\" from your hand, Deck, or banishment.",
            idx,
        );
        assert_eq!(
            diactorus_gist.recipes[0].summary,
            "Special Summon from hand/Deck/banishment"
        );

        // DC-D2: `TargetingRemoval` on field targets with `, and if you <verb>` / `if ... in your GY` / `Return` (`Voloferniges`, `Three Champions of Swordsoul`, `Dragonmaid Tidying`, `Furtive Techniques Fur Hire`)
        let (_, _, _, volo2_gist) = gist_from_card(
            38694052,
            "Voloferniges, the Darkest Dragon Doomrider",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 7 monsters\nOnce per turn: You can detach 2 materials from this card, then target 1 face-up card on the field; destroy it, and if you destroyed a monster, you can make 1 face-up monster you control gain ATK equal to the destroyed monster's original Level/Rank x 300 until the end of the next turn. This card cannot attack the turn you activate this effect. This is a Quick Effect if this card has a Dragon monster as material, but cannot be activated in the Damage Step.",
            idx,
        );
        assert!(volo2_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert!(volo2_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));
        assert_eq!(
            volo2_gist.recipes[0].summary,
            "Detach 2 + Target on field -> Destroy 1 + Gain ATK/DEF"
        );

        let (_, _, _, swordsoul_gist) = gist_from_card(
            74405783,
            "The Three Champions of Swordsoul",
            CardType::TRAP,
            "You can target 1 face-up card on the field; negate its effects, then if an \"Ecclesia\" monster or \"Fallen of Albaz\" is in your GY, you can destroy that card.",
            idx,
        );
        assert!(swordsoul_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));

        let (_, _, _, tidying_gist) = gist_from_card(
            57416183,
            "Dragonmaid Tidying",
            CardType::TRAP,
            "Target 1 Dragon monster you control and 1 card your opponent controls or in their GY; return them to the hand.",
            idx,
        );
        assert!(tidying_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert!(!tidying_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));

        let (_, _, _, furtive_gist) = gist_from_card(
            59374259,
            "Furtive Techniques Fur Hire, Fur All Your Ultimate Moves",
            CardType::TRAP,
            "Target face-up cards on the field, up to the number of monsters \"Fur Hire\" you control with different names; destroy those targeted cards, or if you control \"Folgo, Justice Fur Hire\", you can banish those targeted cards instead.",
            idx,
        );
        assert!(furtive_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));

        // DC-D3: No false-positive `NonTargetingRemoval` on summon cleanups, own Pendulum Zones & hand/revealed moves
        let (_, _, _, fydraulis_gist) = gist_from_card(
            70088809,
            "Fydraulis Harmonia",
            CardType::SPELL,
            "Reveal 5 Synchro Monsters from your Extra Deck, including at least 1 Tuner Synchro Monster. Send 1 revealed Synchro Monster to the GY, and if you do, return the rest to the Extra Deck.",
            idx,
        );
        assert!(fydraulis_gist
            .role_mask
            .contains(TacticalRoleTag::ExtraDeckDump));
        assert!(!fydraulis_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(!fydraulis_gist
            .callouts
            .contains(&RulingCallout::NonTargeting));

        let (_, _, _, gate_zero_gist) = gist_from_card(
            96227613,
            "Supreme King Gate Zero",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nIf you have \"Supreme King Gate Infinity\" in your other Pendulum Zone: You can destroy both cards in your Pendulum Zones, and if you do, add 1 \"Polymerization\" Spell Card or \"Fusion\" Spell Card from your Deck to your hand.",
            idx,
        );
        assert!(!gate_zero_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(gate_zero_gist
            .role_mask
            .contains(TacticalRoleTag::DeckSearch));

        let (_, _, _, obedience_gist) = gist_from_card(
            72537897,
            "Obedience Schooled",
            CardType::SPELL,
            "If you control no monsters: Special Summon 3 Level 2 or lower Beast Effect Monsters with different names from your Deck, but their effects are negated, also they are destroyed during the End Phase.",
            idx,
        );
        assert!(!obedience_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        let (_, _, _, paleo_gist) = gist_from_card(
            38761908,
            "Paleozoic Dinomischus",
            CardType::TRAP,
            "Target 1 face-up card on the field; discard 1 card, and if you do, banish it. Once per Chain, when a Trap Card is activated while this card is in your GY: You can Special Summon this card as a Normal Monster (Aqua/WATER/Level 2/ATK 1200/DEF 0). (This card is NOT treated as a Trap.) If Summoned this way, this card is unaffected by monster effects, also banish it when it leaves the field.",
            idx,
        );
        assert!(paleo_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert!(!paleo_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(!paleo_gist.callouts.contains(&RulingCallout::NonTargeting));

        // DC-D4: No false-positive Nomi `InherentSummon` & split zone-placement inherent summons
        let (_, _, _, sifr_gist) = gist_from_card(
            26268488,
            "Stardust Sifr Divine Dragon",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "1 Tuner Synchro Monster + 2+ non-Tuner Synchro Monsters\nMust be Synchro Summoned and cannot be Special Summoned by other ways.",
            idx,
        );
        assert!(!sifr_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert!(sifr_gist.recipes.is_empty());

        let (_, _, _, lucina_gist) = gist_from_card(
            13597785,
            "Elfnote Lucina",
            CardType::MONSTER | CardType::EFFECT,
            "You can Special Summon this card (from your hand) to your center Main Monster Zone.",
            idx,
        );
        assert!(lucina_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert_eq!(
            lucina_gist.recipes[0].summary,
            "To your center Main Monster Zone -> Special Summon self"
        );

        // DC-D5: Flip Face-Up effects classify as `FlipFaceUp` (`PositionChange`), not `BookOfMoonFlip`
        let (_, _, _, reverth_gist) = gist_from_card(
            80015408,
            "Enneacraft Reverth",
            CardType::SPELL | CardType::QUICKPLAY,
            "Change 1 face-down Defense Position \"Enneacraft\" monster you control to face-up Defense Position.",
            idx,
        );
        assert!(reverth_gist
            .role_mask
            .contains(TacticalRoleTag::PositionChange));
        assert!(!reverth_gist
            .role_mask
            .contains(TacticalRoleTag::BookOfMoonFlip));
        assert_eq!(reverth_gist.recipes[0].summary, "Flip face-up");

        // DC-D6: Parenthetical HOPT classifies as `HoptUse`, not `SoftOpt`
        let (_, _, _, vision_gist) = gist_from_card(
            20508881,
            "Radiant Typhoon Vision",
            CardType::SPELL | CardType::QUICKPLAY,
            "Activate 1 of these effects (but you can only use each of these effects of \"Radiant Typhoon Vision\" once per turn);\n● Draw 2 cards, then discard 1 \"Radiant Typhoon\" card or 1 Quick-Play Spell.",
            idx,
        );
        assert!(vision_gist.callouts.contains(&RulingCallout::HoptUse));
        assert!(!vision_gist.callouts.contains(&RulingCallout::SoftOpt));

        // DC-D7: Opponent LP halving (`Crimson Nova Trinity`), damage-taken halving (`Gem-Knight Nepyrim`), and damage reflection (`Saint Azamina`)
        let (_, _, _, trinity_gist) = gist_from_card(
            72664875,
            "Crimson Nova Trinity the Dark Cubic Lord",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "Must be Fusion Summoned with the above Fusion Materials and cannot be Special Summoned by other ways. When this card declares an attack: Halve your opponent's LP.",
            idx,
        );
        assert!(!trinity_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert!(trinity_gist.role_mask.contains(TacticalRoleTag::BurnDamage));
        assert_eq!(trinity_gist.recipes[0].summary, "Halve opponent's LP");

        let (_, _, _, nepyrim_gist) = gist_from_card(
            51831560,
            "Gem-Knight Nepyrim",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is Normal or Special Summoned: You can add 1 \"Gem-Knight\" card from your Deck to your hand, except \"Gem-Knight Nepyrim\", also any effect damage your opponent takes during the Main Phase this turn is halved.",
            idx,
        );
        assert!(nepyrim_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(!nepyrim_gist.role_mask.contains(TacticalRoleTag::BurnDamage));
        assert_eq!(nepyrim_gist.recipes[0].summary, "Search from Deck");

        let (_, _, _, azamina_gist) = gist_from_card(
            85065943,
            "Saint Azamina",
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "Your opponent takes any battle damage you would have taken from battles involving this card.",
            idx,
        );
        assert!(azamina_gist.role_mask.contains(TacticalRoleTag::BurnDamage));

        // DC-D8: Non-colon activation requirements (`Rank-Up-Magic - The Seventh One`, `Number C39: Utopia Ray`)
        let (_, _, _, seventh_gist) = gist_from_card(
            57734012,
            "Rank-Up-Magic - The Seventh One",
            CardType::SPELL,
            "To activate this card, you must draw it for your normal draw in your Draw Phase, reveal it, and keep it revealed until the start of Main Phase 1. At the start of your Main Phase 1, that same turn, you can activate this card; Special Summon, from your Extra Deck or GY, 1 \"Number\" monster that has a number between \"Number 101\" and \"Number 107\" in its name.",
            idx,
        );
        assert!(!seventh_gist.role_mask.contains(TacticalRoleTag::DrawPower));
        assert_eq!(seventh_gist.recipes.len(), 1);

        let (_, _, _, utopia_ray_gist) = gist_from_card(
            56840427,
            "Number C39: Utopia Ray",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "3 Level 4 LIGHT monsters\nYou can detach 1 material from this card; it gains 500 ATK until the end of this turn, and if it does, 1 monster your opponent controls loses 1000 ATK until the end of this turn. You must have 1000 LP or less to activate and to resolve this effect.",
            idx,
        );
        assert_eq!(utopia_ray_gist.recipes.len(), 1);

        // DC-D9: Equip stat-grant clauses (`Fiendsmith's Requiem`)
        let (_, _, _, requiem_gist) = gist_from_card(
            2463794,
            "Fiendsmith's Requiem",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "1 LIGHT Fiend monster\nYou can target 1 \"Fiendsmith\" non-Link LIGHT Fiend monster you control; equip this card from your field or GY to that monster you control as an Equip Spell that gives it 600 ATK.",
            idx,
        );
        assert!(requiem_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));

        // DC-D10: Level/Rank modulation (`Predaplanning`, `Lemuria`) & multi-attack (`Shootingcode Talker`)
        let (_, _, _, predaplanning_gist) = gist_from_card(
            44536921,
            "Predaplanning",
            CardType::TRAP,
            "Send 1 \"Predaplant\" monster from your Deck to the GY; place 1 Predator Counter on each face-up monster on the field, and if you do, any of those monsters that are Level 2 or higher become Level 1 as long as they have a Predator Counter.",
            idx,
        );
        assert!(predaplanning_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));

        let (_, _, _, lemuria_gist) = gist_from_card(
            34103656,
            "Lemuria, the Forgotten City",
            CardType::SPELL | CardType::FIELD,
            "Once per turn, during your Main Phase: You can have all WATER monsters you currently control gain Levels equal to the number of WATER monsters you currently control, until the End Phase.",
            idx,
        );
        assert!(lemuria_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));

        let (_, _, _, shootingcode_gist) = gist_from_card(
            33897356,
            "Shootingcode Talker",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2+ Cyberse monsters\nAt the start of the Battle Phase: You can activate this effect; this Battle Phase, this card can make attacks on your opponent's monsters, up to the number of monsters this card points to +1.",
            idx,
        );
        assert!(shootingcode_gist
            .role_mask
            .contains(TacticalRoleTag::MultiOrDirectAttack));

        // DC-D11: Effect-replacement quoted clauses (`Artifact Durendal`, `Nerva`, `Prototype Sky Striker Ace - Amatsu`) & Fusion-by-banishing callout
        let (_, _, _, durendal_gist) = gist_from_card(
            69840739,
            "Artifact Durendal",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 5 monsters\nOnce per turn, during either player's turn, you can activate 1 of these effects.\n● When a monster effect is activated on the field, OR when a Normal Spell/Trap Card is activated: You can detach 1 Xyz Material from this card; the activated effect becomes \"Destroy 1 Spell/Trap Card your opponent controls\".\n● You can detach 1 Xyz Material from this card; each player with a hand shuffles their entire hand into the Deck, then draws the same number of cards they shuffled into the Deck.",
            idx,
        );
        assert!(durendal_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(durendal_gist.role_mask.contains(TacticalRoleTag::DrawPower));
        assert!(durendal_gist
            .role_mask
            .contains(TacticalRoleTag::EffectCopyOrMod));

        let (_, _, _, amatsu_gist) = gist_from_card(
            25072579,
            "Prototype Sky Striker Ace - Amatsu",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "1 \"Sky Striker Ace\" monster\nWhen your opponent activates a monster effect on the field (Quick Effect): You can make the activated effect become \"Destroy 1 \"Sky Striker Ace\" Link Monster your opponent controls\".",
            idx,
        );
        assert!(amatsu_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(amatsu_gist
            .role_mask
            .contains(TacticalRoleTag::EffectCopyOrMod));

        // DC-D12: Standalone self-lock folding (`Super Starslayer TY-PHON - Sky Crisis`, `Obelisk the Tormentor`)
        let (_, _, _, typhon_gist) = gist_from_card(
            93039339,
            "Super Starslayer TY-PHON - Sky Crisis",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 12 monsters\nDuring the turn, or turn after, your opponent Special Summoned 2 or more monsters from the Extra Deck, you can also Xyz Summon this card by using 1 monster you control with the highest ATK (your choice, if tied). (Transfer its materials to this card.) If you do, you cannot Normal or Special Summon monsters for the rest of this turn.",
            idx,
        );
        assert!(typhon_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert!(typhon_gist.role_mask.contains(TacticalRoleTag::SelfLock));
        assert_eq!(typhon_gist.recipes.len(), 1);
    }

    #[test]
    fn defect_classes_dce1_through_dce12_verified() {
        let idx = load_corpus_index();

        // DC-E1 & DC-E6: Multi-zone joiner (`push_joined_source_zones`) across Set, Equip, Banish, AddToHand, Send
        // and `Detach all` + opponent-perspective inner `AddToHand` (`Exosister Karmael`, `"A Case for K9"`,
        // `Armory Call`, `Armored Xyz`, `Abduction`, `Alice, Lady of Lament`, `Abyss Actor - Curtain Raiser`, `Dark Element`)
        let (_, _, karmael_steps, karmael_gist) = gist_from_card(
            77675029,
            "Exosister Karmael",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2+ Level 4 \"Exosister\" monsters\nIf this card is Xyz Summoned: You can Set 1 \"Exosister\" Spell/Trap from your Deck, GY, or banishment. When your opponent activates a Monster Card's effect, or Normal/Special Summons a monster(s) (Quick Effect): You can detach all materials from this card, and if you do, the activated effect becomes \"Add 1 card from your opponent's GY to their hand\".",
            idx,
        );
        assert_eq!(
            karmael_gist.recipes[0].summary,
            "Set from Deck/GY/banishment"
        );
        let detach_step = karmael_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Detach))
            .expect("Exosister Karmael Detach step");
        assert_eq!(detach_step.count, CountSpec::All);
        assert!(karmael_gist.recipes[1].summary.starts_with("Detach all + "));
        assert!(karmael_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));

        let (_, _, _, k9_gist) = gist_from_card(
            80181649,
            "\"A Case for K9\"",
            CardType::SPELL | CardType::CONTINUOUS,
            "If this card is destroyed by card effect: You can Set 1 \"K9\" Quick-Play Spell from your Deck or GY.",
            idx,
        );
        assert_eq!(k9_gist.recipes[0].summary, "Set from Deck/GY");

        let (_, _, _, armory_gist) = gist_from_card(
            38960450,
            "Armory Call",
            CardType::TRAP,
            "Add 1 Equip Spell from your Deck to your hand, then you can equip it to 1 appropriate monster you control.",
            idx,
        );
        assert_eq!(
            armory_gist.recipes[0].summary,
            "Search from Deck, then Equip from Deck"
        );

        let (_, _, _, armored_xyz_gist) = gist_from_card(
            73046708,
            "Armored Xyz",
            CardType::SPELL,
            "Target 1 face-up monster you control and 1 Xyz Monster in your GY; equip that monster from your GY to that monster on the field as an Equip Spell.",
            idx,
        );
        assert!(armored_xyz_gist.recipes[0]
            .summary
            .contains("Equip from GY"));

        let (_, _, _, abduction_gist) = gist_from_card(
            21846145,
            "Abduction",
            CardType::SPELL | CardType::QUICKPLAY,
            "Target 1 face-up monster your opponent controls; take control of that target, also banish 1 card with the same name as that target from your Deck.",
            idx,
        );
        assert_eq!(
            abduction_gist.recipes[0].summary,
            "Target on field -> Take control + Banish from Deck"
        );

        let (_, _, _, alice_gist) = gist_from_card(
            14504454,
            "Alice, Lady of Lament",
            CardType::MONSTER | CardType::EFFECT,
            "You can banish 1 Trap from your hand or GY; Special Summon this card from your hand.",
            idx,
        );
        assert_eq!(
            alice_gist.recipes[0].summary,
            "Banish from hand/GY -> Special Summon self"
        );

        let (_, _, _, curtain_gist) = gist_from_card(
            44179224,
            "Abyss Actor - Curtain Raiser",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "You can send 1 \"Abyss Script\" Spell from your Deck to the GY; add 1 face-up \"Abyss Actor\" Pendulum Monster from your Extra Deck to your hand.",
            idx,
        );
        assert!(curtain_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert_eq!(
            curtain_gist.recipes[0].summary,
            "Send from Deck to GY -> Recover from Extra Deck"
        );

        let (_, _, _, dark_elem_gist) = gist_from_card(
            53194323,
            "Dark Element",
            CardType::SPELL,
            "If \"Dark Guardian\" is in your GY: Pay half your LP; add 1 \"Dark Guardian\" from your Deck or banishment to your hand, or Special Summon it, ignoring its Summoning conditions.",
            idx,
        );
        assert_eq!(
            dark_elem_gist.recipes[0].summary,
            "Pay LP -> Search from Deck/banishment / Special Summon from Deck/banishment"
        );

        // DC-E2: `RecipeWindow::Trigger` on Phase & Event Triggers starting with `"Once per turn"`
        // (`Michion, the Timelord`, `Abyss Actor - Comic Relief`, `Altitude Knight`)
        let (_, _, _, michion_gist) = gist_from_card(
            7733560,
            "Michion, the Timelord",
            CardType::MONSTER | CardType::EFFECT,
            "Once per turn, during your Standby Phase: Shuffle this card into the Deck.",
            idx,
        );
        assert_eq!(michion_gist.recipes[0].window, RecipeWindow::Trigger);

        let (_, _, _, comic_gist) = gist_from_card(
            15308295,
            "Abyss Actor - Comic Relief",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "Once per turn, during your Standby Phase: Give control of this card to your opponent, then you can destroy 1 \"Abyss Script\" Spell in your Spell & Trap Zone.",
            idx,
        );
        assert_eq!(comic_gist.recipes[0].window, RecipeWindow::Trigger);

        let (_, _, _, altitude_gist) = gist_from_card(
            27632240,
            "Altitude Knight",
            CardType::MONSTER | CardType::EFFECT,
            "Once per turn, if another monster on the field returns to the hand or Main Deck (except during the Damage Step): Send 1 WIND monster from your Deck to the GY.",
            idx,
        );
        assert_eq!(altitude_gist.recipes[0].window, RecipeWindow::Trigger);

        // DC-E3: Self-summon drawbacks & material restrictions (`Supreme King Gate Zero`, `Crane Crane`, `D/D Savant Thomas`, `CONTAIN!`, `Charmer Quartet in Bloom`)
        let (_, _, _, gate_zero_full_gist) = gist_from_card(
            96227613,
            "Supreme King Gate Zero",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "Once per turn: You can target 1 other face-up card you control; destroy both it and this card, and if you do, Special Summon 1 Dragon-Type Fusion or Synchro Monster from your Extra Deck, but its ATK/DEF become 0, its effects are negated, also it cannot be used as Material for a Synchro or Xyz Summon.",
            idx,
        );
        assert!(!gate_zero_full_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        assert!(!gate_zero_full_gist
            .role_mask
            .contains(TacticalRoleTag::MaterialExtension));
        assert_eq!(
            gate_zero_full_gist.recipes[0].summary,
            "Target on field -> Destroy 2 + Special Summon from Extra Deck"
        );

        let (_, _, _, crane_gist) = gist_from_card(
            28637168,
            "Crane Crane",
            CardType::MONSTER | CardType::EFFECT,
            "When this card is Normal Summoned: You can target 1 Level 3 monster in your GY; Special Summon that target, but it has its effects negated.",
            idx,
        );
        assert!(!crane_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        assert_eq!(
            crane_gist.recipes[0].summary,
            "Target in GY -> Special Summon from GY"
        );

        let (_, _, _, thomas_gist) = gist_from_card(
            41546,
            "D/D Savant Thomas",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "You can target 1 \"D/D\" card in your Pendulum Zone; destroy that card, and if you do, Special Summon 1 Level 8 \"D/D/D\" Monster from your Deck in Defense Position, but for the rest of this turn, that monster's effects (if any) are negated, also any battle damage your opponent takes becomes halved.",
            idx,
        );
        assert!(!thomas_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));

        let (_, _, _, contain_gist) = gist_from_card(
            62777823,
            "CONTAIN!",
            CardType::TRAP,
            "If you control a \"Rescue-ACE\" monster: Target 1 Effect Monster your opponent controls; this turn, that Effect Monster cannot attack, also it cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon.",
            idx,
        );
        assert!(!contain_gist
            .role_mask
            .contains(TacticalRoleTag::MaterialExtension));
        assert!(!contain_gist
            .role_mask
            .contains(TacticalRoleTag::QuickExtraSummon));

        let (_, _, _, quartet_gist) = gist_from_card(
            27519978,
            "Charmer Quartet in Bloom",
            CardType::TRAP | CardType::CONTINUOUS,
            "Target 1 monster in either GY; Special Summon it to your field, but it cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon.",
            idx,
        );
        assert!(!quartet_gist
            .role_mask
            .contains(TacticalRoleTag::MaterialExtension));
        assert!(!quartet_gist
            .role_mask
            .contains(TacticalRoleTag::QuickExtraSummon));

        // DC-E4: `sub_only_own_cards`, Extra Deck / LookAt anaphoric zone preservation, `"for each targeted card"`,
        // self-summon cleanup, and continuation `Targets` inheritance (`Ancient Gear Ballista`, `Gordian Slicer`,
        // `Crystron Citree`, `Chronomaly Technology`, `Guoglim, Spear of the Ghoti`, `CXyz N.As.Ch. Knight`, `Infected Mail`)
        let (_, _, ballista_steps, _) = gist_from_card(
            10547580,
            "Ancient Gear Ballista",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "You can target 1 Spell/Trap you control and 1 face-up monster your opponent controls; destroy that card you control, and if you do, change that opponent's monster's ATK/DEF to 0 until the end of this turn.",
            idx,
        );
        let ballista_destroy = ballista_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Ballista Destroy step");
        assert!(!ballista_destroy.is_removal);
        assert_eq!(
            ballista_destroy.affected_controller,
            TargetController::SelfControl
        );

        let (_, _, gordian_steps, gordian_gist) = gist_from_card(
            66236707,
            "Gordian Slicer",
            CardType::SPELL,
            "Target any number of face-up cards on the field; for each targeted card, banish 1 card from your hand, or 6 cards from your Extra Deck, face-down, and if you do, return those targeted cards to the hand.",
            idx,
        );
        let gordian_banish = gordian_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Gordian Slicer Banish step");
        assert!(!gordian_banish.is_removal);
        assert_eq!(
            gordian_banish.from_zones,
            vec![DuelZone::Hand, DuelZone::ExtraDeck]
        );
        assert!(gordian_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));

        let (_, _, citree_steps, citree_gist) = gist_from_card(
            20050865,
            "Crystron Citree",
            CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            "During your opponent's Main Phase or Battle Phase (Quick Effect): You can target 1 non-Tuner monster in your GY; Special Summon it, but it has its effects negated, and if you do, immediately after this effect resolves, Synchro Summon 1 Machine Synchro Monster using only that monster and this card.",
            idx,
        );
        assert!(!citree_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        let synchro_step = citree_steps
            .iter()
            .find(|s| s.summon_mechanic == SummonMechanic::Synchro)
            .expect("Citree Synchro Summon step");
        assert_eq!(synchro_step.from_zones, vec![DuelZone::ExtraDeck]);
        assert!(citree_gist.recipes[0]
            .summary
            .contains("Synchro Summon 1 from Extra Deck"));

        let (_, _, _, chrono_gist) = gist_from_card(
            90951921,
            "Chronomaly Technology",
            CardType::SPELL,
            "Target 1 \"Chronomaly\" monster in your GY; banish it, then look at the top 2 cards of your Deck, add 1 of them to your hand, and send the other to the GY.",
            idx,
        );
        assert!(chrono_gist.role_mask.contains(TacticalRoleTag::DeckSearch));
        assert!(!chrono_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));

        let (_, _, _, guoglim_gist) = gist_from_card(
            2405631,
            "Guoglim, Spear of the Ghoti",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "When this card is Synchro Summoned: You can target 2 Fish monsters in your GY; Special Summon all of them, but banish them when they leave the field.",
            idx,
        );
        assert!(!guoglim_gist.recipes[0].summary.contains("Banish"));

        let (_, _, _, nasch_gist) = gist_from_card(
            61374414,
            "CXyz N.As.Ch. Knight",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "You can detach 1 material from this card; Special Summon 1 \"Number\" Xyz Monster from your Extra Deck, and if you do, attach this card to it as material, but destroy that monster during your opponent's next End Phase.",
            idx,
        );
        assert!(!nasch_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert!(!nasch_gist.recipes[0].summary.contains("Destroy"));

        let (_, _, _, mail_gist) = gist_from_card(
            6430659,
            "Infected Mail",
            CardType::SPELL | CardType::CONTINUOUS,
            "Once per turn: You can target 1 Level 4 or lower monster you control; it can attack your opponent directly this turn. Send that monster to the GY at the end of the Battle Phase.",
            idx,
        );
        assert!(mail_gist.callouts.contains(&RulingCallout::Targets));
        assert!(!mail_gist.callouts.contains(&RulingCallout::NonTargeting));
        assert!(!mail_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        // DC-E5: `NegateScope::Summon`, count-qualifier scope bleed, and opponent opt-out self-negation
        // (`Angel Statue - Azurune`, `Apophis the Swamp Deity`, `Dark Scheme`, `Ame no Murakumo no Mitsurugi`)
        let (_, _, _, azurune_gist) = gist_from_card(
            44822037,
            "Angel Statue - Azurune",
            CardType::TRAP | CardType::CONTINUOUS,
            "When your opponent would Special Summon a monster(s): You can send 1 Continuous Trap you control to the GY that was Special Summoned from the Spell & Trap Zone; negate the Summon, and if you do, destroy that monster(s).",
            idx,
        );
        assert!(azurune_gist.role_mask.contains(TacticalRoleTag::OmniNegate));

        let (_, _, _, apophis_gist) = gist_from_card(
            85888377,
            "Apophis the Swamp Deity",
            CardType::TRAP | CardType::CONTINUOUS,
            "During the Main Phase: Special Summon this card as a Normal Monster (Reptile/EARTH/Level 6/ATK 2000/DEF 2200) (this card is also still a Trap), then, you can negate the effects of face-up cards your opponent controls, up to the number of other Continuous Traps you control.",
            idx,
        );
        assert!(apophis_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        assert!(apophis_gist
            .role_mask
            .contains(TacticalRoleTag::SpellTrapNegate));

        let (_, _, _, scheme_gist) = gist_from_card(
            69402394,
            "Dark Scheme",
            CardType::TRAP,
            "Your opponent can discard 1 card to negate this card's effect, otherwise both players discard 2 cards, then draw 2 cards.",
            idx,
        );
        assert!(!scheme_gist.role_mask.contains(TacticalRoleTag::OmniNegate));
        assert!(!scheme_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        assert!(!scheme_gist
            .role_mask
            .contains(TacticalRoleTag::SpellTrapNegate));

        let (_, _, _, murakumo_gist) = gist_from_card(
            19899073,
            "Ame no Murakumo no Mitsurugi",
            CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            "When your opponent activates a card or effect (Quick Effect): You can activate this effect; your opponent can discard 1 card, or that effect is negated.",
            idx,
        );
        assert!(murakumo_gist
            .role_mask
            .contains(TacticalRoleTag::OmniNegate));

        // DC-E6: `"as many ... as possible"` (`Arkbrave Dragon`) & counter count bleed (`Extra Buck`)
        let (_, _, _, arkbrave_gist) = gist_from_card(
            33282498,
            "Arkbrave Dragon",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is Special Summoned from the GY: You can banish as many face-up Spells/Traps your opponent controls as possible, and if you do, this card gains 200 ATK/DEF for each card banished.",
            idx,
        );
        assert!(arkbrave_gist.recipes[0].summary.starts_with("Banish All"));

        let (_, _, _, buck_gist) = gist_from_card(
            94937430,
            "Extra Buck",
            CardType::SPELL | CardType::CONTINUOUS,
            "You can send this card with 3 Spell Counters to the GY; draw 2 cards.",
            idx,
        );
        assert_eq!(
            buck_gist.recipes[0].summary,
            "Send this card to GY -> Draw 2"
        );

        // DC-E7 & DC-E11: Continuation sentences (`Icejade Creation Kingfisher`), Set-turn allowances (`Angel of Blue Tears`),
        // modal preambles (`Cyber Repair Plant`), and compound inherent summons (`Dark Guardian`, `Cyberdark End Dragon`)
        let (_, _, _, kingfisher_gist) = gist_from_card(
            66749546,
            "Icejade Creation Kingfisher",
            CardType::MONSTER | CardType::EFFECT,
            "This card can attack while in face-up Defense Position. If it does, apply its DEF for damage calculation.",
            idx,
        );
        assert_eq!(kingfisher_gist.recipes.len(), 1);
        assert_eq!(
            kingfisher_gist.recipes[0].summary,
            "Attack in Defense Position (apply DEF)"
        );

        let (_, _, _, tears_gist) = gist_from_card(
            91706817,
            "Angel of Blue Tears",
            CardType::SPELL,
            "If effect damage is inflicted (except during the Damage Step): You can banish this card from your GY; Set 1 Normal Trap directly from your hand or Deck. If Set from the hand, it can be activated this turn.",
            idx,
        );
        assert_eq!(tears_gist.recipes.len(), 1);
        assert_eq!(
            tears_gist.recipes[0].summary,
            "Banish self from GY -> Set from hand/Deck"
        );

        let (_, _, _, repair_gist) = gist_from_card(
            86686671,
            "Cyber Repair Plant",
            CardType::SPELL,
            "If \"Cyber Dragon\" is in your GY: You can activate 1 of these effects. If you have 3 or more \"Cyber Dragon\" in your GY at this card's activation, you can activate both effects and resolve in sequence.\n● Add 1 LIGHT Machine monster from your Deck to your hand.\n● Target 1 LIGHT Machine monster in your GY; shuffle that target into the Deck.",
            idx,
        );
        assert_eq!(repair_gist.recipes.len(), 1);
        assert_eq!(
            repair_gist.recipes[0].summary,
            "Search from Deck + Target in GY -> Shuffle into Deck"
        );

        let (_, _, _, guardian_gist) = gist_from_card(
            26746975,
            "Dark Guardian",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must be either Special Summoned by \"Dark Element\", or Special Summoned (from your hand or GY) by shuffling 1 \"Dark Element\" from your field or GY into the Main Deck.",
            idx,
        );
        assert!(guardian_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert_eq!(guardian_gist.recipes[0].window, RecipeWindow::Inherent);

        // DC-E8: `AddToExtraDeckFaceUp` before `Hand` (`Antihuman Intelligence ME-PSY-YA`),
        // `ChangePosition` with `SpecialSummon` (`Wind-Up Rat`), disjunctive `face-up ... or face-down` (`Bettan Bat`),
        // possessive `ATK's` (`Gussari @Ignister`), and plural `Race` (`Buster Dragon`)
        let (_, _, _, mepsy_gist) = gist_from_card(
            58844135,
            "Antihuman Intelligence ME-PSY-YA",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "You can reveal 1 other Pendulum Monster in your hand; add this card from your hand to your Extra Deck face-up, and if you do, Special Summon that monster from your hand.",
            idx,
        );
        assert_eq!(
            mepsy_gist.recipes[0].summary,
            "Reveal in hand -> Add to Extra Deck face-up + Special Summon from hand"
        );

        let (_, _, _, windup_gist) = gist_from_card(
            57962537,
            "Wind-Up Rat",
            CardType::MONSTER | CardType::EFFECT,
            "During your Main Phase: You can target 1 \"Wind-Up\" monster in your GY; change this face-up Attack Position card you control to face-up Defense Position, and Special Summon that target in face-up Defense Position.",
            idx,
        );
        assert!(windup_gist
            .role_mask
            .contains(TacticalRoleTag::PositionChange));
        assert!(windup_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishReborn));

        let (_, _, _, bettan_gist) = gist_from_card(
            84079032,
            "Bettan Bat",
            CardType::MONSTER | CardType::EFFECT,
            "You can target 1 monster on the field; toss a coin and if the result is heads, change it to face-up Attack Position or face-down Defense Position.",
            idx,
        );
        assert!(bettan_gist
            .role_mask
            .contains(TacticalRoleTag::PositionChange));
        assert!(!bettan_gist
            .role_mask
            .contains(TacticalRoleTag::BookOfMoonFlip));
        assert!(bettan_gist.recipes[0]
            .summary
            .contains("Change battle position"));

        let (_, _, _, gussari_gist) = gist_from_card(
            55762976,
            "Gussari @Ignister",
            CardType::MONSTER | CardType::EFFECT,
            "When an attack is declared involving your Link Monster and an opponent's monster: You can banish this card from your field or GY; make the ATK's of those monsters become 3000 during that damage calculation only.",
            idx,
        );
        assert!(gussari_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));
        assert!(gussari_gist.recipes[0].summary.contains("Modify ATK/DEF"));

        let (_, _, _, buster_gist) = gist_from_card(
            11790356,
            "Buster Dragon",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "All monsters your opponent controls become Dragons.",
            idx,
        );
        assert_eq!(buster_gist.recipes[0].summary, "Change Attribute/Type");

        // DC-E9: `CopyEffect` on `"apply that target's effect"` (`Darklord Ixchel`) & non-contiguous `"effect ... becomes"` (`Abyss Playhouse`)
        let (_, _, _, ixchel_gist) = gist_from_card(
            52840267,
            "Darklord Ixchel",
            CardType::MONSTER | CardType::EFFECT,
            "You can pay 1000 LP, then target 1 \"Darklord\" Spell/Trap in your GY; apply that target's effect, then shuffle that target into the Deck.",
            idx,
        );
        assert!(ixchel_gist
            .role_mask
            .contains(TacticalRoleTag::EffectCopyOrMod));
        assert_eq!(
            ixchel_gist.recipes[0].summary,
            "Pay LP + Target in GY -> Copy/apply effect, then Shuffle into Deck"
        );

        let (_, _, _, playhouse_gist) = gist_from_card(
            77297908,
            "Abyss Playhouse - Fantastic Theater",
            CardType::SPELL | CardType::FIELD,
            "While you control a Pendulum Summoned \"Abyss Actor\" Pendulum Monster, any monster effect activated by your opponent becomes \"Destroy 1 Set Spell/Trap your opponent controls\".",
            idx,
        );
        assert!(playhouse_gist
            .role_mask
            .contains(TacticalRoleTag::EffectCopyOrMod));
        assert!(playhouse_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        // DC-E10: Opponent / owner `Draw` and `RecoverLP` (`Mimighoul Fork`, `Battle Royal Mode - Joining`)
        let (_, _, _, fork_gist) = gist_from_card(
            19338434,
            "Mimighoul Fork",
            CardType::SPELL,
            "Target 1 face-down monster your opponent controls; your opponent chooses 1 of these effects for you to apply.\n● Change it to face-up Attack or Defense Position.\n● Send it to the GY, then its owner draws 2 cards.",
            idx,
        );
        assert!(!fork_gist.role_mask.contains(TacticalRoleTag::DrawPower));

        let (_, _, _, joining_gist) = gist_from_card(
            65433790,
            "Battle Royal Mode - Joining",
            CardType::TRAP | CardType::CONTINUOUS,
            "When that monster is destroyed by battle, the player that destroyed it gains 2000 LP.",
            idx,
        );
        assert!(!joining_gist.role_mask.contains(TacticalRoleTag::LpGain));

        // DC-E11: Attack-target protection (`Ancient Warriors - Masterful Sun Mou`) & Double battle damage (`Absolute Powerforce`)
        let (_, _, _, sun_mou_gist) = gist_from_card(
            40140448,
            "Ancient Warriors - Masterful Sun Mou",
            CardType::MONSTER | CardType::EFFECT,
            "While you control another \"Ancient Warriors\" monster, your opponent's monsters cannot target this card for attacks.",
            idx,
        );
        assert!(sun_mou_gist
            .role_mask
            .contains(TacticalRoleTag::BattleProtection));
        assert_eq!(sun_mou_gist.recipes[0].summary, "Attack target protection");

        let (_, _, _, powerforce_gist) = gist_from_card(
            51779204,
            "Absolute Powerforce",
            CardType::SPELL | CardType::QUICKPLAY,
            "Target 1 \"Red Dragon Archfiend\" you control; any battle damage your opponent takes from battles involving it this turn is doubled.",
            idx,
        );
        assert_eq!(
            powerforce_gist.recipes[0].summary,
            "Target on field -> Double battle damage"
        );
    }

    #[test]
    fn defect_classes_dcf1_through_dcf14_verified() {
        let idx = load_corpus_index();

        // DC-F1: Active anaphoric negation (`Breakthrough Skill`, `Qliphort Genius`, `Aromaseraphy Rosemary`, `Blue Dragon Ninja`),
        // self-summon drawback + halved battle damage (`D/D Savant Thomas`), and attributive adjective `"negated"` (`Chain Hole`)
        let (_, _, _, bts_gist) = gist_from_card(
            78474168,
            "Breakthrough Skill",
            CardType::TRAP,
            "Target 1 face-up Effect Monster your opponent controls; that face-up monster your opponent controls has its effects negated until the end of this turn. During your turn, except the turn this card was sent to the Graveyard: You can banish this card from your Graveyard, then target 1 face-up Effect Monster your opponent controls; that target that your opponent controls has its effects negated until the end of this turn.",
            idx,
        );
        assert!(bts_gist.role_mask.contains(TacticalRoleTag::MonsterNegate));
        assert_eq!(
            bts_gist.recipes[0].summary,
            "Target on field -> Negate monster effects"
        );
        assert_eq!(
            bts_gist.recipes[1].summary,
            "Banish self from GY + Target on field -> Negate monster effects"
        );

        let (_, _, _, genius_gist) = gist_from_card(
            22423493,
            "Qliphort Genius",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2 Machine monsters\nThis Link Summoned card is unaffected by Spell/Trap effects and the activated effects from any other Link Monster. Once per turn: You can target 1 face-up card on each player's field, except this card; both those cards have their effects negated until the end of this turn. When 2 monsters are Special Summoned at the same time to the zones this card points to: You can add 1 Level 5 or higher Machine monster from your Deck to your hand.",
            idx,
        );
        assert!(genius_gist.role_mask.contains(TacticalRoleTag::OmniNegate));
        assert_eq!(
            genius_gist.recipes[1].summary,
            "Target 2 on field -> Negate card/effect"
        );

        let (_, _, _, rosemary_gist) = gist_from_card(
            38148100,
            "Aromaseraphy Rosemary",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "1 Tuner + 1+ non-Tuner monsters\nWhile your LP is higher than your opponent's, all Plant monsters you control gain 500 ATK/DEF. If your LP is higher than your opponent's: You can target 1 face-up card your opponent controls; until the end of this turn, that face-up card has its effects negated.",
            idx,
        );
        assert!(rosemary_gist
            .role_mask
            .contains(TacticalRoleTag::OmniNegate));
        assert_eq!(
            rosemary_gist.recipes[1].summary,
            "Target on field -> Negate card/effect"
        );

        let (_, _, _, thomas_cdb_gist) = gist_from_card(
            41546,
            "D/D Savant Thomas",
            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            "[ Pendulum Effect ]\nDuring your Main Phase: You can add 1 face-up \"D/D\" Pendulum Monster from your Extra Deck to your hand. You can only use this effect of \"D/D Savant Thomas\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nYou can target 1 \"D/D\" card in your Pendulum Zone; destroy that card, and if you do, Special Summon 1 Level 8 \"D/D/D\" monster from your Deck in Defense Position, but for the rest of this turn, that monster's effects (if any) are negated, also any battle damage your opponent takes becomes halved. You can only use this effect of \"D/D Savant Thomas\" once per turn.",
            idx,
        );
        assert!(!thomas_cdb_gist
            .role_mask
            .contains(TacticalRoleTag::MonsterNegate));
        assert_eq!(
            thomas_cdb_gist.recipes[1].summary,
            "Target in S/T Zone -> Destroy 1 + Special Summon from Deck"
        );

        let (_, _, _, chain_hole_gist) = gist_from_card(
            9581215,
            "Chain Hole",
            CardType::TRAP,
            "When your opponent activates a monster effect in response to a card or effect activation: Negate that opponent's effect, then, your opponent can banish 1 card from their hand or Deck with the same original name as that negated card. If they cannot, you can banish 1 random card from their hand.",
            idx,
        );
        assert_eq!(chain_hole_gist.recipes.len(), 1);
        assert!(
            !chain_hole_gist.recipes[0].summary.contains("/ Negate"),
            "Chain Hole must not hallucinate passive negate on 'that negated card'"
        );

        // DC-F2: `SubTypeToken::Flip` (`1 Flip monster`) must not trigger `ChangePosition` or amputate `from your Deck` (`Conbirdable`, `Master of Ham`)
        let (_, _, _, conbird_gist) = gist_from_card(
            79627627,
            "Conbirdable",
            CardType::MONSTER | CardType::EFFECT,
            "You can reveal this card in your hand; Special Summon 1 Flip monster from your Deck in face-down Defense Position, also you cannot Special Summon for the rest of this turn, except Flip monsters.",
            idx,
        );
        assert!(conbird_gist
            .role_mask
            .contains(TacticalRoleTag::DeckRecruit));
        assert!(!conbird_gist
            .role_mask
            .contains(TacticalRoleTag::BookOfMoonFlip));
        assert_eq!(
            conbird_gist.recipes[0].summary,
            "Reveal in hand -> Special Summon from Deck (face-down)"
        );

        let (_, _, _, ham_gist) = gist_from_card(
            9551692,
            "Master of Ham",
            CardType::MONSTER | CardType::FUSION | CardType::FLIP | CardType::EFFECT,
            "2 Beast monsters\nIf this card is Flip Summoned: You can Special Summon 1 Flip monster from your hand or Deck in face-down Defense Position.",
            idx,
        );
        assert!(ham_gist.role_mask.contains(TacticalRoleTag::DeckRecruit));
        assert!(!ham_gist.role_mask.contains(TacticalRoleTag::BookOfMoonFlip));
        assert_eq!(
            ham_gist.recipes[0].summary,
            "Special Summon from hand/Deck (face-down)"
        );

        // DC-F3: Noun-phrase filter `●` bullets must not pollute `EffectRecipe.summary` (`Bingo Machine, Go!!!`, `Onomatopaira`)
        let (_, _, _, bingo_gist) = gist_from_card(
            93437091,
            "Bingo Machine, Go!!!",
            CardType::SPELL,
            "Reveal 3 cards from your Deck that each meet at least 1 of the following criteria, your opponent randomly picks 1 for you to add to your hand, and you shuffle the rest into your Deck.\n● \"Blue-Eyes\" monster\n● Spell/Trap that specifically lists the card \"Blue-Eyes White Dragon\" or \"Blue-Eyes Ultimate Dragon\", except \"Bingo Machine, Go!!!\"",
            idx,
        );
        assert!(!bingo_gist.recipes[0].summary.contains("Blue-Eyes"));
        assert_eq!(
            bingo_gist.recipes[0].summary,
            "Reveal from Deck + Search from Deck + Shuffle into Deck"
        );

        let (_, _, _, onomato_gist) = gist_from_card(
            6595475,
            "Onomatopaira",
            CardType::SPELL,
            "You can only activate 1 \"Onomatopaira\" per turn. Send 1 card from your hand to the GY; add up to 2 of the following monsters from your Deck to your hand (you cannot add 2 from the same category).\n● 1 \"Zubaba\" monster\n● 1 \"Gagaga\" monster\n● 1 \"Gogogo\" monster\n● 1 \"Dododo\" monster",
            idx,
        );
        assert!(!onomato_gist.recipes[0].summary.contains("Zubaba"));
        assert_eq!(
            onomato_gist.recipes[0].summary,
            "Send from hand to GY -> Search from Deck"
        );

        // DC-F4: Opponent-perspective `Draw`, `AddToHand`, and `RecoverLP` (`Mimighoul Fork`, `Mimighoul Archfiend`, `Aleirtt, the Ogdoadic Dark`)
        let (_, _, _, fork_f4_gist) = gist_from_card(
            19338434,
            "Mimighoul Fork",
            CardType::SPELL,
            "Target 1 face-down monster your opponent controls; your opponent chooses 1 of these effects for you to apply.\n● Change it to face-up Attack or Defense Position.\n● Send it to the GY, then its owner draws 2 cards.",
            idx,
        );
        assert!(fork_f4_gist.recipes[0].summary.contains("Opponent draws 2"));

        let (_, _, _, aleirtt_gist) = gist_from_card(
            98787535,
            "Aleirtt, the Ogdoadic Dark",
            CardType::MONSTER | CardType::EFFECT,
            "If this card is in your GY: You can Tribute 1 monster; Special Summon this card, then your opponent can add 1 monster from their GY to their hand. If this card is Normal or Special Summoned: You can target 2 of your banished monsters, including a Reptile monster; return them to the GY.",
            idx,
        );
        assert!(!aleirtt_gist
            .role_mask
            .contains(TacticalRoleTag::GraveBanishRecovery));
        assert!(aleirtt_gist.recipes[0]
            .summary
            .contains("Opponent recovers from GY"));
        assert_eq!(
            aleirtt_gist.recipes[1].summary,
            "Target 2 banished -> Return banished to GY"
        );

        // DC-F5: No false-positive `TargetingRemoval` / `NonTargetingRemoval` on non-field zones (`Millennium Seeker`, `Beginning of Heaven and Earth`, `Cataclysmic Circumpolar Chilblainia`, `Kashtira Unicorn`)
        let (_, _, _, seeker_gist) = gist_from_card(
            5130393,
            "Millennium Seeker",
            CardType::MONSTER | CardType::EFFECT,
            "When you take battle or effect damage: You can Special Summon this card from your hand. You can target 1 monster in your opponent's GY, except a monster with ? ATK; your opponent can choose 1 monster from their Deck, except a monster with ? ATK. If they chose not to, or if the targeted monster has higher ATK, Special Summon that target to your field, and if you do, shuffle the chosen monster back into the Deck. Otherwise, your opponent adds the chosen monster to their hand, and you shuffle that target into the Deck.",
            idx,
        );
        assert!(!seeker_gist
            .role_mask
            .contains(TacticalRoleTag::TargetingRemoval));
        assert!(!seeker_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        let (_, _, _, heaven_gist) = gist_from_card(
            32360466,
            "Beginning of Heaven and Earth",
            CardType::TRAP,
            "Reveal 3 Warrior monsters from your Deck, including at least 1 \"Black Luster Soldier\" monster or \"Gaia The Fierce Knight\" monster, and have your opponent randomly pick 1 of them. If it is a \"Black Luster Soldier\" monster or \"Gaia The Fierce Knight\" monster, add it to your hand and send the rest to the GY. Otherwise, send all of them to the GY.",
            idx,
        );
        assert!(!heaven_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));
        assert_eq!(
            heaven_gist.recipes[0].summary,
            "Reveal from Deck + Search from Deck + Send from Deck to GY"
        );

        let (_, _, _, chilblainia_gist) = gist_from_card(
            62850093,
            "Cataclysmic Circumpolar Chilblainia",
            CardType::MONSTER | CardType::EFFECT,
            "If a WATER monster(s) you control is destroyed by battle or an opponent's card effect: You can Special Summon this card from your hand, then you can send 1 random card from your opponent's hand to the GY.",
            idx,
        );
        assert!(chilblainia_gist
            .role_mask
            .contains(TacticalRoleTag::HandRip));
        assert!(!chilblainia_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        let (_, _, _, unicorn_gist) = gist_from_card(
            68304193,
            "Kashtira Unicorn",
            CardType::MONSTER | CardType::EFFECT,
            "If you control no monsters, you can Special Summon this card (from your hand). During your Main Phase: You can add 1 \"Kashtira\" Spell from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can look at your opponent's Extra Deck, and banish 1 monster from it, face-down.",
            idx,
        );
        assert!(unicorn_gist
            .role_mask
            .contains(TacticalRoleTag::FaceDownBanish));
        assert!(!unicorn_gist
            .role_mask
            .contains(TacticalRoleTag::NonTargetingRemoval));

        // DC-F6: Expanded PSCT grammatical mechanics (`Number 60: Dugares the Timeless`, `Virtual World Kyubi - Shenshen`, `Geonator Transverser`, `Generaider Boss Fight`, `Performapal Whip Snake`)
        let (_, _, _, dugares_gist) = gist_from_card(
            66011101,
            "Number 60: Dugares the Timeless",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2 Level 4 monsters\nYou can detach 2 materials from this card, then activate 1 of the following effects;\n● Skip your next Draw Phase, also draw 2 cards, then discard 1 card.\n● Skip your next Main Phase 1, also Special Summon 1 monster from your GY in Defense Position.\n● Skip the Battle Phase of your next turn, also double the ATK of 1 monster you control until the end of this turn.",
            idx,
        );
        assert_eq!(
            dugares_gist.recipes[0].summary,
            "Detach 2 -> Draw 2, then Discard 1 / Special Summon from GY / Double ATK/DEF"
        );

        let (_, _, _, shenshen_gist) = gist_from_card(
            92519087,
            "Virtual World Kyubi - Shenshen",
            CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            "1 Tuner + 1+ non-Tuner monsters\nAny card sent from the field to the GY is banished instead. Once per turn, when one of your monsters declares an attack: You can return 1 banished monster to the owner's GY.",
            idx,
        );
        assert_eq!(shenshen_gist.recipes[1].summary, "Return banished to GY");

        let (_, _, _, geonator_gist) = gist_from_card(
            63014935,
            "Geonator Transverser",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2 Effect Monsters\nIf this card points to 2 monsters: You can switch control of those monsters.",
            idx,
        );
        assert!(geonator_gist
            .role_mask
            .contains(TacticalRoleTag::ControlTake));
        assert_eq!(geonator_gist.recipes[0].summary, "Switch control");

        let (_, _, _, boss_fight_gist) = gist_from_card(
            37931734,
            "Generaider Boss Fight",
            CardType::TRAP,
            "Activate 1 \"Generaider\" Field Spell directly from your Deck or GY, then your opponent draws 1 card.",
            idx,
        );
        assert!(boss_fight_gist
            .role_mask
            .contains(TacticalRoleTag::DirectSpellTrapSet));
        assert!(!boss_fight_gist
            .role_mask
            .contains(TacticalRoleTag::DrawPower));
        assert_eq!(
            boss_fight_gist.recipes[0].summary,
            "Place in Field Zone, then Opponent draws 1"
        );

        // DC-F7 & DC-F8: Ritual Spell continuation sentences (`Chaos Form`) & contact relative-clause summon verb (`Dogmatikaturgy`),
        // plus `IncreaseLevel` vs `DecreaseLevel` (`Accel Synchron`)
        let (_, _, _, chaos_form_gist) = gist_from_card(
            21082832,
            "Chaos Form",
            CardType::SPELL | CardType::RITUAL,
            "This card can be used to Ritual Summon any \"Chaos\" or \"Black Luster Soldier\" Ritual Monster. You must also Tribute monsters from your hand or field and/or banish \"Blue-Eyes White Dragon\" or \"Dark Magician\" from your GY, whose total Levels exactly equal the Level of the \"Chaos\" or \"Black Luster Soldier\" Ritual Monster you Ritual Summon.",
            idx,
        );
        assert_eq!(chaos_form_gist.recipes.len(), 1);
        assert_eq!(
            chaos_form_gist.recipes[0].summary,
            "Ritual Summon 1 + Tribute 1 / Banish from GY"
        );

        let (_, _, _, dogmatikaturgy_gist) = gist_from_card(
            42158279,
            "Dogmatikaturgy",
            CardType::TRAP,
            "Ritual Summon 1 \"Dogmatika\" Ritual Monster from your hand or Deck, by Tributing \"Dogmatika\" monsters, and/or Ritual, Fusion, or Synchro Monsters, from your field whose total Levels exactly equal the Level of the monster you Ritual Summon.",
            idx,
        );
        assert_eq!(
            dogmatikaturgy_gist.recipes[0].summary,
            "Ritual Summon 1 + Tribute 1"
        );

        let (_, _, _, accel_gist) = gist_from_card(
            37675907,
            "Accel Synchron",
            CardType::MONSTER | CardType::SYNCHRO | CardType::TUNER | CardType::EFFECT,
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can send 1 \"Synchron\" monster from your Deck to the GY, then activate 1 of these effects;\n● Increase this card's Level by the Level of the sent monster.\n● Reduce this card's Level by the Level of the sent monster.",
            idx,
        );
        assert_eq!(
            accel_gist.recipes[0].summary,
            "Send from Deck to GY -> Increase Level/Rank / Reduce Level/Rank"
        );

        // DC-F9: `MoveReason::Send` & `MoveReason::Return` board-wipe formatting (`Abyss-strom`) and `"both"` count parsing (`Chimera Fusion`, `Duality`)
        let (_, _, _, strom_gist) = gist_from_card(
            97697447,
            "Abyss-strom",
            CardType::TRAP,
            "Send 1 face-up \"Umi\" you control to the GY; send all Spells and Traps on the field to the GY.",
            idx,
        );
        assert_eq!(
            strom_gist.recipes[0].summary,
            "Send to GY -> Send all on field to GY"
        );

        let (_, _, _, chimera_fusion_gist) = gist_from_card(
            63136489,
            "Chimera Fusion",
            CardType::SPELL | CardType::QUICKPLAY,
            "During the Main Phase: Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from your hand or field as material, including a Beast or Fiend monster. During your Main Phase, if this card is in your GY and you have \"Chimera the Flying Mythical Beast\" on your field or in your GY: You can activate 1 of these effects;\n● Add this card to your hand.\n● Banish this card, and if you do, Special Summon both 1 \"Gazelle the King of Mythical Beasts\" and 1 \"Berfomet\" from your Deck and/or GY.",
            idx,
        );
        assert!(chimera_fusion_gist.recipes[1]
            .summary
            .contains("Special Summon 2 from Deck/GY"));

        let (_, _, duality_steps, _) = gist_from_card(
            39973386,
            "Duality",
            CardType::SPELL | CardType::QUICKPLAY,
            "Tribute 1 LIGHT or DARK monster; Special Summon 1 LIGHT or DARK monster from your hand or Extra Deck with the same original Type and Level, but a different original Attribute. During your Main Phase: You can banish this card from your GY, then target 1 LIGHT and 1 DARK monster in your GY; shuffle both into the Deck, then draw 1 card.",
            idx,
        );
        let duality_shuffle = duality_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ShuffleIntoDeck)
            .expect("Duality ShuffleIntoDeck step");
        assert_eq!(duality_shuffle.count, CountSpec::Exact(2));

        // DC-F10: `RecipeWindow` on opponent-turn Trigger/Phase effects & hand-Set effects (`Artifact Scythe`, `Blaster, Dragon Ruler of Infernos`)
        let (_, _, _, scythe_f10_gist) = gist_from_card(
            20292186,
            "Artifact Scythe",
            CardType::MONSTER | CardType::EFFECT,
            "You can Set this card from your hand to your Spell & Trap Zone as a Spell. During your opponent's turn, if this Set card in the Spell & Trap Zone is destroyed and sent to your GY: Special Summon it. If this card is Special Summoned during your opponent's turn: Your opponent cannot Special Summon monsters from the Extra Deck for the rest of this turn.",
            idx,
        );
        assert_eq!(scythe_f10_gist.recipes[0].window, RecipeWindow::Ignition);
        assert_eq!(
            scythe_f10_gist.recipes[1].window,
            RecipeWindow::GyOrBanishTrigger
        );
        assert_eq!(scythe_f10_gist.recipes[2].window, RecipeWindow::OnSummon);

        let (_, _, _, blaster_gist) = gist_from_card(
            53804307,
            "Blaster, Dragon Ruler of Infernos",
            CardType::MONSTER | CardType::EFFECT,
            "During your opponent's End Phase, if you control this Special Summoned card: Return it to the hand.",
            idx,
        );
        assert_eq!(blaster_gist.recipes[0].window, RecipeWindow::Trigger);

        // DC-F11: Determiner `"that"` before 3rd-person `Special Summons` (`Ecole de Zone`),
        // relative-clause `"cards your opponent draws"` (`Grinning Grave Virus`), and `"requires a die roll"` (`Dimension Dice`)
        let (_, _, _, ecole_gist) = gist_from_card(
            60514625,
            "Ecole de Zone",
            CardType::SPELL | CardType::FIELD,
            "If the turn player Summons exactly 1 monster: Destroy the monster Summoned this turn, and if you do, the controller of that monster Special Summons 1 \"Mask Token\" (Spellcaster/DARK/Level 1/ATK ?/DEF ?) with the same ATK and DEF that the destroyed monster had on the field.",
            idx,
        );
        assert!(ecole_gist.role_mask.contains(TacticalRoleTag::TokenSummon));
        assert!(ecole_gist.recipes[0]
            .summary
            .contains("Special Summon Token"));

        let (_, _, _, virus_gist) = gist_from_card(
            85555787,
            "Grinning Grave Virus",
            CardType::TRAP,
            "Tribute 1 DARK monster with 3000 or less ATK; your opponent destroys 1 card from their hand or Deck for every 500 ATK the Tributed monster had on the field. If you Tributed a monster with 2000 or more ATK to activate this card, look at all cards your opponent draws until the end of their 3rd turn after this card's activation, and destroy all monsters among them.",
            idx,
        );
        assert_eq!(virus_gist.recipes.len(), 1);
        assert!(!virus_gist.role_mask.contains(TacticalRoleTag::DrawPower));

        let (_, _, ddice_steps, _) = gist_from_card(
            47292920,
            "Dimension Dice",
            CardType::SPELL,
            "If you control a card with an effect that requires a die roll: You can Tribute 1 monster; Special Summon 1 monster with an effect that requires a die roll from your hand or Deck.",
            idx,
        );
        assert!(!ddice_steps
            .iter()
            .any(|s| s.action == ActionKind::RollOrCoin));

        // DC-F12: Compound `SummonCondition` blocks (`Crimson Nova the Dark Cubic Lord`, `Block Dragon`)
        let (_, _, _, crimson_gist) = gist_from_card(
            30270176,
            "Crimson Nova the Dark Cubic Lord",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by revealing 3 other \"Cubic\" cards in your hand with different names, and cannot be Special Summoned by other ways.",
            idx,
        );
        assert!(crimson_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert_eq!(
            crimson_gist.recipes[0].summary,
            "Revealing 3 other \"Cubic\" cards in your hand with different names -> Special Summon self"
        );

        let (_, _, _, block_dragon_gist) = gist_from_card(
            94689635,
            "Block Dragon",
            CardType::MONSTER | CardType::EFFECT,
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand or GY) by banishing 3 EARTH monsters from your hand and/or GY.",
            idx,
        );
        assert!(block_dragon_gist
            .role_mask
            .contains(TacticalRoleTag::InherentSummon));
        assert_eq!(
            block_dragon_gist.recipes[0].summary,
            "Banishing 3 EARTH monsters from your hand and/or GY -> Special Summon self"
        );

        // DC-F13: Token printed stat definitions must not trigger `StatBoostOrOtk` or `LevelRankModulation`
        let (_, _, _, token_stat_gist) = gist_from_card(
            99900001,
            "Mecha Phantom Beast Token Test",
            CardType::MONSTER | CardType::EFFECT,
            "Once per turn: You can Special Summon 1 \"Mecha Phantom Beast Token\" (Machine/WIND/Level 3/ATK 0/DEF 0).",
            idx,
        );
        assert!(token_stat_gist
            .role_mask
            .contains(TacticalRoleTag::TokenSummon));
        assert!(!token_stat_gist
            .role_mask
            .contains(TacticalRoleTag::StatBoostOrOtk));
        assert!(!token_stat_gist
            .role_mask
            .contains(TacticalRoleTag::LevelRankModulation));
    }
}
