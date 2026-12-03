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
            Self::NonTargetingRemoval => "Non-Target Removal",
            Self::TargetingRemoval => "Target Removal",
            Self::FaceDownBanish => "Face-Down Banish",
            Self::BoardWipe => "Board Wipe",
            Self::TributeRemoval => "Tribute Removal",
            Self::ControlTake => "Control Take",
            Self::EquipAsRemoval => "Equip Removal",
            Self::DeckSearch => "Search",
            Self::DrawPower => "Draw",
            Self::Mill => "Mill",
            Self::FoolishDump => "Deck Dump",
            Self::ExtraDeckDump => "ED Dump",
            Self::DirectSpellTrapSet => "Direct S/T Set",
            Self::GraveBanishRecovery => "GY/Banish Recovery",
            Self::Excavate => "Excavate",
            Self::EquipFromDeckOrGy => "Deck/GY Equip",
            Self::CounterEngine => "Counter Engine",
            Self::LpGain => "LP Gain",
            Self::OmniNegate => "Omni-Negate",
            Self::MonsterNegate => "Monster Negate",
            Self::SpellTrapNegate => "S/T Negate",
            Self::HandTrap => "Hand Trap",
            Self::HandRip => "Hand Rip",
            Self::BookOfMoonFlip => "Flip Face-Down",
            Self::PositionChange => "Position Change",
            Self::StatReduction => "Stat Reduction",
            Self::BurnDamage => "Burn",
            Self::AttackNegateOrRedirect => "Attack Stop / Redirect",
            Self::Unaffected => "Unaffected",
            Self::TargetImmune => "Untargetable",
            Self::DestructionProtection => "Destruction Immunity",
            Self::DestructionReplacement => "Destruction Replacement",
            Self::BattleProtection => "Battle Immunity",
            Self::DamagePrevention => "Damage Prevention",
            Self::InherentSummon => "Inherent Summon",
            Self::DeckRecruit => "Recruit",
            Self::GraveBanishReborn => "GY/Banish Reborn",
            Self::QuickExtraSummon => "Quick ED Summon",
            Self::TokenSummon => "Token Summon",
            Self::ExtraNormalSummon => "Extra Normal Summon",
            Self::LevelRankModulation => "Lv/Rk/Scale Mod",
            Self::MaterialExtension => "Material Mod",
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
    OncePerChain,
    OnceWhileFaceUp,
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
            Self::OncePerDuel => "1/Duel",
            Self::OncePerChain => "1/Chain",
            Self::OnceWhileFaceUp => "Once Face-Up",
            Self::SoftOpt => "Soft OPT",
            Self::Targets => "Targets",
            Self::NonTargeting => "Non-Targeting",
            Self::MissTimingOptionalWhen => "Can Miss Timing",
            Self::CostAction { reason } => match reason {
                MoveReason::Discard => "Discard Cost",
                MoveReason::Send => "Send Cost",
                MoveReason::Tribute => "Tribute Cost",
                MoveReason::Banish => "Banish Cost",
                MoveReason::Detach => "Detach Cost",
                MoveReason::Return => "Return Cost",
                MoveReason::Destroy => "Destroy Cost",
                _ => "Cost",
            },
            Self::EffectAction { reason } => match reason {
                MoveReason::Discard => "Effect Discard",
                MoveReason::Send => "Effect Send",
                MoveReason::Tribute => "Effect Tribute",
                MoveReason::Banish => "Effect Banish",
                _ => "Effect Move",
            },
            Self::AlwaysTreatedAs { .. } => "Name Alias (Max 3)",
            Self::ConditionalAlias { .. } => "Field/GY Alias",
            Self::DamageStepLegal => "Damage Step Legal",
            Self::PayLpCost => "LP Cost",
            Self::RevealForCost => "Reveal Cost",
            Self::IgnoresSummoningConditions => "Ignores Summon Cond.",
        }
    }

    #[inline]
    pub const fn css_slug(&self) -> &'static str {
        match self {
            Self::HoptUse => "hopt-use",
            Self::HoptActivate => "hopt-activate",
            Self::OncePerDuel => "once-per-duel",
            Self::OncePerChain => "once-per-chain",
            Self::OnceWhileFaceUp => "once-while-face-up",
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
            Self::OncePerChain => {
                "\"Once per Chain\" — Can only be activated once within any single Chain, but can be used again in a new Chain."
            }
            Self::OnceWhileFaceUp => {
                "\"Once while face-up on the field\" — Can only be used once while this copy remains face-up; resets if flipped face-down or leaves and returns to the field."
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
                "Can be activated during the Damage Step (explicit Damage Step text, Counter Trap, activation negation, or Spell Speed 2 direct ATK/DEF modification)."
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
    Restriction = 8,
}

impl RecipeWindow {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inherent => "Inherent",
            Self::QuickEffect => "Quick",
            Self::OnSummon => "On Summon",
            Self::GyOrBanishTrigger => "GY/Banish",
            Self::Trigger => "Trigger",
            Self::Ignition => "Ignition",
            Self::Continuous => "Continuous",
            Self::Activate => "Activate",
            Self::Restriction => "Restriction",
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
            Self::Restriction => "restriction",
        }
    }
}

/// Self-activation / origin location context for an `EffectRecipe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum RecipeLocation {
    #[default]
    FieldOrDefault = 0,
    Hand = 1,
    Gy = 2,
    Banished = 3,
    HandOrGy = 4,
    HandOrField = 5,
    FieldOrGy = 6,
    GyOrBanished = 7,
    ExtraDeckOrGy = 8,
}

impl RecipeLocation {
    #[inline]
    pub const fn label(self) -> Option<&'static str> {
        match self {
            Self::FieldOrDefault => None,
            Self::Hand => Some("Hand"),
            Self::Gy => Some("GY"),
            Self::Banished => Some("Banished"),
            Self::HandOrGy => Some("Hand/GY"),
            Self::HandOrField => Some("Hand/Field"),
            Self::FieldOrGy => Some("Field/GY"),
            Self::GyOrBanished => Some("GY/Banish"),
            Self::ExtraDeckOrGy => Some("ED/GY"),
        }
    }

    #[inline]
    pub const fn css_slug(self) -> &'static str {
        match self {
            Self::FieldOrDefault => "field",
            Self::Hand => "hand",
            Self::Gy => "gy",
            Self::Banished => "banished",
            Self::HandOrGy => "hand-gy",
            Self::HandOrField => "hand-field",
            Self::FieldOrGy => "field-gy",
            Self::GyOrBanished => "gy-banish",
            Self::ExtraDeckOrGy => "extra-gy",
        }
    }
}

/// Interactive 1-line recipe summarizing a card's `Block::InherentSummon` or `Block::NumberedEffect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectRecipe {
    pub effect_index: Option<u8>,
    pub is_pendulum: bool,
    pub is_trap_gy_quick: bool,
    pub window: RecipeWindow,
    pub location: RecipeLocation,
    pub block_span: Span,
    pub step_start: usize,
    pub step_count: usize,
    pub summary: String,
}

impl EffectRecipe {
    /// Primary activation-window / speed badge `(label, css_slug)`, or `None` when
    /// `window == RecipeWindow::GyOrBanishTrigger` is already represented more specifically
    /// by `self.location_badge()` (unless `is_trap_gy_quick` is true, in which case `"Quick"` is emitted).
    #[inline]
    pub const fn primary_window_badge(&self) -> Option<(&'static str, &'static str)> {
        match self.window {
            RecipeWindow::GyOrBanishTrigger => {
                if self.is_trap_gy_quick {
                    Some(("Quick", "quick"))
                } else if matches!(self.location, RecipeLocation::FieldOrDefault) {
                    Some(("GY/Banish", "gy-trigger"))
                } else if matches!(self.location, RecipeLocation::HandOrGy) {
                    Some(("Trigger", "trigger"))
                } else {
                    None
                }
            }
            other => Some((other.label(), other.css_slug())),
        }
    }

    /// Optional self-activation / origin zone badge `(label, css_slug)` (e.g. `("GY", "gy")`,
    /// `("Hand", "hand")`, `("Banished", "banished")`, `("Field / GY", "field-gy")`).
    #[inline]
    pub const fn location_badge(&self) -> Option<(&'static str, &'static str)> {
        match self.location.label() {
            Some(lbl) => Some((lbl, self.location.css_slug())),
            None => None,
        }
    }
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
                    self_lock_zones_mask,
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
                        let location = classify_inherent_location_ast(card, is_pendulum, blk_steps);
                        recipes.push(EffectRecipe {
                            effect_index: None,
                            is_pendulum,
                            is_trap_gy_quick: false,
                            window: RecipeWindow::Inherent,
                            location,
                            block_span: *span,
                            step_start,
                            step_count,
                            summary,
                        });
                    } else if *has_self_lock {
                        let summary = summarize_restriction_block_ast(
                            blk_steps,
                            crate::types::SelfLockKind::SummonLock,
                            crate::types::SelfLockKind::None,
                            *self_lock_zones_mask,
                            false,
                            false,
                        );
                        recipes.push(EffectRecipe {
                            effect_index: None,
                            is_pendulum,
                            is_trap_gy_quick: false,
                            window: RecipeWindow::Restriction,
                            location: RecipeLocation::FieldOrDefault,
                            block_span: *span,
                            step_start,
                            step_count,
                            summary,
                        });
                    }
                }
                Block::RestrictionBlock {
                    span,
                    kind,
                    is_self_lock,
                    self_lock_zones_mask,
                    is_attack_restriction,
                    is_material_restriction,
                    self_lock_kind,
                    secondary_self_lock_kind,
                    visual_steps: blk_steps,
                    ..
                } => {
                    let raw_start = step_cursor;
                    let raw_count = blk_steps.len();
                    step_cursor += raw_count;
                    let step_start = raw_start.min(total_steps_cap);
                    let step_count = raw_count.min(total_steps_cap.saturating_sub(step_start));
                    match kind {
                        RestrictionKind::HardOncePerTurnUse => {
                            push_callout_unique(&mut callouts, RulingCallout::HoptUse);
                        }
                        RestrictionKind::HardOncePerTurnActivate => {
                            push_callout_unique(&mut callouts, RulingCallout::HoptActivate);
                        }
                        RestrictionKind::OncePerDuel => {
                            push_callout_unique(&mut callouts, RulingCallout::OncePerDuel);
                        }
                        RestrictionKind::OncePerChain => {
                            push_callout_unique(&mut callouts, RulingCallout::OncePerChain);
                        }
                        RestrictionKind::SoftOncePerTurn => {
                            push_callout_unique(&mut callouts, RulingCallout::SoftOpt);
                        }
                        RestrictionKind::OtherRestriction => {}
                    }
                    if *is_self_lock {
                        role_mask.insert(TacticalRoleTag::SelfLock);
                    }
                    if *is_self_lock || step_count > 0 {
                        let summary = summarize_restriction_block_ast(
                            blk_steps,
                            *self_lock_kind,
                            *secondary_self_lock_kind,
                            *self_lock_zones_mask,
                            *is_attack_restriction,
                            *is_material_restriction,
                        );
                        recipes.push(EffectRecipe {
                            effect_index: None,
                            is_pendulum,
                            is_trap_gy_quick: false,
                            window: RecipeWindow::Restriction,
                            location: RecipeLocation::FieldOrDefault,
                            block_span: *span,
                            step_start,
                            step_count,
                            summary,
                        });
                    }
                }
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
                    let location = classify_inherent_location_ast(card, is_pendulum, blk_steps);
                    recipes.push(EffectRecipe {
                        effect_index: None,
                        is_pendulum,
                        is_trap_gy_quick: false,
                        window: RecipeWindow::Inherent,
                        location,
                        block_span: *span,
                        step_start,
                        step_count,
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
                    let block_has_quick_continuation = sentences
                        .iter()
                        .chain(trailing_sentences.iter())
                        .any(|s| s.is_quick_effect_continuation);
                    let mut parent_is_quick = block_has_quick_continuation;
                    let mut parent_excludes_dmg_step = false;

                    for (idx, s) in sentences.iter().enumerate() {
                        let s_info = inspect_sentence_ast(
                            card,
                            s,
                            if idx > 0 { parent_targets } else { false },
                            if idx > 0 {
                                parent_is_quick
                            } else {
                                block_has_quick_continuation
                            },
                            if idx > 0 {
                                parent_excludes_dmg_step
                            } else {
                                false
                            },
                            &mut role_mask,
                            &mut callouts,
                        );
                        parent_targets |= s_info.targets;
                        parent_is_quick |= s_info.is_quick;
                        parent_excludes_dmg_step |= s_info.excludes_dmg_step;
                    }

                    if !is_umbrella_negator {
                        for b in bullets {
                            let mut b_targets = parent_targets;
                            let mut b_quick = parent_is_quick;
                            let mut b_excludes_dmg = parent_excludes_dmg_step;
                            for s in b.all_sentences() {
                                let b_info = inspect_sentence_ast(
                                    card,
                                    s,
                                    b_targets,
                                    b_quick,
                                    b_excludes_dmg,
                                    &mut role_mask,
                                    &mut callouts,
                                );
                                b_targets |= b_info.targets;
                                b_quick |= b_info.is_quick;
                                b_excludes_dmg |= b_info.excludes_dmg_step;
                            }
                        }
                    }

                    for s in trailing_sentences {
                        inspect_sentence_ast(
                            card,
                            s,
                            parent_targets,
                            parent_is_quick,
                            parent_excludes_dmg_step,
                            &mut role_mask,
                            &mut callouts,
                        );
                    }

                    let window = classify_effect_window_ast(card, sentences, bullets, is_pendulum);
                    let location = classify_numbered_effect_location_ast(
                        card,
                        sentences,
                        bullets,
                        is_pendulum,
                        window,
                    );
                    let primary_for_trap = sentences
                        .iter()
                        .find(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
                        .or_else(|| sentences.first());
                    let is_trap_gy_quick = card.card_type.is_trap()
                        && !is_pendulum
                        && window == RecipeWindow::GyOrBanishTrigger
                        && !matches!(location, RecipeLocation::FieldOrDefault)
                        && primary_for_trap.is_some_and(|s| {
                            (s.condition.is_none() && s.cost_or_target.is_some())
                                || s.condition
                                    .as_ref()
                                    .is_some_and(|c| c.is_trap_gy_fast_condition)
                        });
                    let summary = summarize_numbered_effect_ast(
                        sentences,
                        bullets,
                        trailing_sentences,
                        is_umbrella_negator,
                        is_pendulum,
                    );

                    recipes.push(EffectRecipe {
                        effect_index: Some(*index),
                        is_pendulum,
                        is_trap_gy_quick,
                        window,
                        location,
                        block_span: *span,
                        step_start,
                        step_count,
                        summary,
                    });
                }
            }
        }
    }

    // Order-independent sync: if any later effect on the card sets `Excavate` after an earlier
    // resolution `Send(Deck -> GY)` step ran (e.g. `Marincess Blue Tang`, `GMX 55th Experiment Report`),
    // ensure `TacticalRoleTag::Mill` is present alongside `FoolishDump`.
    if role_mask.contains(TacticalRoleTag::Excavate)
        && !role_mask.contains(TacticalRoleTag::Mill)
        && visual_steps.iter().any(|st| {
            st.timing == StepTiming::Resolution
                && st.action == ActionKind::Move
                && st.move_reason == Some(MoveReason::Send)
                && st.to_zone == Some(DuelZone::GY)
                && slice_has_zone(&st.from_zones, DuelZone::Deck)
        })
    {
        role_mask.insert(TacticalRoleTag::Mill);
    }

    CardGist {
        role_mask,
        callouts,
        recipes,
    }
}

#[doc(hidden)]
#[inline]
pub fn count_sentence_steps(sent: &ParsedSentence) -> usize {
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
    excludes_dmg_step: bool,
}

fn inspect_sentence_ast(
    card: &CardData,
    sent: &ParsedSentence,
    inherited_targets: bool,
    inherited_is_quick: bool,
    inherited_excludes_dmg_step: bool,
    role_mask: &mut RoleTagMask,
    callouts: &mut Vec<RulingCallout>,
) -> SentenceGistInfo {
    match sent.opt_scope {
        OptScope::OncePerDuel => push_callout_unique(callouts, RulingCallout::OncePerDuel),
        OptScope::OncePerChain => push_callout_unique(callouts, RulingCallout::OncePerChain),
        OptScope::OnceWhileFaceUp => push_callout_unique(callouts, RulingCallout::OnceWhileFaceUp),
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

    let is_gy_or_banish_sent = sent
        .condition
        .as_ref()
        .is_some_and(|c| c.self_in_gy || c.self_in_banished || c.is_gy_or_banished_self)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.banishes_self_from_gy);
    let is_fast_qp_sent = is_quick_play_card(card) && !is_gy_or_banish_sent;
    let is_fast_trap_sent = card.card_type.is_trap()
        && !(card.card_type.contains(CardType::CONTINUOUS) && !sent.is_activated())
        && !sent.condition.as_ref().is_some_and(|c| {
            (c.self_in_gy || c.self_in_banished || c.is_gy_or_banished_self)
                && !c.is_trap_gy_fast_condition
        });

    let is_quick = inherited_is_quick
        || sent.is_quick_effect_inline
        || sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.is_quick_effect)
        || is_fast_qp_sent;

    let sent_excludes_dmg_step = inherited_excludes_dmg_step
        || sent
            .condition
            .as_ref()
            .is_some_and(|c| c.excludes_damage_step)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.excludes_damage_step);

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
    if card.card_type.contains(CardType::COUNTER)
        && !is_gy_or_banish_sent
        && !sent_excludes_dmg_step
        && (sent.is_activated() || !sent.resolution.sub_clauses.is_empty())
    {
        push_callout_unique(callouts, RulingCallout::DamageStepLegal);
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
            if step.sub_detail == SubActionDetail::TemporaryBanishReturn {
                continue;
            }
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
        if sub.is_unrespondable || sub.is_negation_immune {
            role_mask.insert(TacticalRoleTag::Unrespondable);
        }
        if sub.is_self_lock {
            role_mask.insert(TacticalRoleTag::SelfLock);
        }
        if sub.is_floodgate || sub.location_semantics.has_restricted_sent_from_source {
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
        if sub.performs_extra_deck_summon && (is_quick || is_fast_trap_sent) {
            role_mask.insert(TacticalRoleTag::QuickExtraSummon);
        }
        if sub.is_hand_rip {
            role_mask.insert(TacticalRoleTag::HandRip);
        }
        let sub_excludes_dmg_step = sent_excludes_dmg_step || sub.excludes_damage_step;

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
                        if step.negates_activation
                            && (is_quick || is_fast_trap_sent)
                            && !sub_excludes_dmg_step
                            && sub.polarity == ClausePolarity::ActiveAction
                        {
                            push_callout_unique(callouts, RulingCallout::DamageStepLegal);
                        }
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
                        if (is_quick || is_fast_trap_sent) && !sub_excludes_dmg_step {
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
                        SubActionDetail::MaterialExtension
                            | SubActionDetail::TreatAsTuner
                            | SubActionDetail::TreatAsNonTuner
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
                            if (is_quick || is_fast_trap_sent)
                                && step.summon_mechanic.is_extra_deck_summon()
                            {
                                role_mask.insert(TacticalRoleTag::QuickExtraSummon);
                            }
                            if step.is_removal {
                                record_removal_tags_ast(step, sent_targets, role_mask, callouts);
                            }
                        }
                        MoveReason::NormalSummon => {
                            if sub.is_extra_normal_summon {
                                role_mask.insert(TacticalRoleTag::ExtraNormalSummon);
                            }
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
        excludes_dmg_step: sent_excludes_dmg_step,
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

    let block_grants_bullets_to_other = sentences.iter().any(|s| {
        s.grants_material_effect_bullets
            || s.grants_xmaterial_effect_bullets
            || s.grants_material_check_bullets
            || s.grants_field_monster_effect_bullets
            || s.grants_continuous_effect_bullets
    });
    let any_activated = sentences
        .iter()
        .filter(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
        .any(|s| s.is_activated())
        || (!block_grants_bullets_to_other
            && bullets
                .iter()
                .flat_map(|b| b.all_sentences())
                .any(|s| s.is_activated()));
    let explicit_quick = sent.is_quick_effect_inline
        || sent.condition.as_ref().is_some_and(|c| c.is_quick_effect)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.is_quick_effect)
        || sentences.iter().any(|s| {
            s.is_quick_effect_continuation
                || s.is_quick_effect_inline
                || s.condition.as_ref().is_some_and(|c| c.is_quick_effect)
                || s.cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect)
        })
        || (!block_grants_bullets_to_other
            && sentences
                .iter()
                .filter(|s| !(s.is_trap_hand_activation || s.is_trap_set_turn_activation))
                .all(|s| !s.is_activated())
            && bullets.iter().flat_map(|b| b.all_sentences()).any(|s| {
                s.is_quick_effect_continuation
                    || s.is_quick_effect_inline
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
        let grants_material_passive = sentences
            .iter()
            .any(|s| s.grants_xmaterial_effect_bullets || s.grants_material_effect_bullets);
        if grants_material_passive {
            return RecipeWindow::Continuous;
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
            let is_self_summon_procedure = sent.resolution.sub_clauses.iter().any(|sc| {
                !sc.is_extra_normal_summon
                    && sc.visual_steps.iter().any(|st| {
                        st.move_reason == Some(MoveReason::NormalSummon) && st.targets_self
                    })
            });
            if is_self_summon_procedure {
                return RecipeWindow::Continuous;
            }
            return RecipeWindow::Ignition;
        }
        return RecipeWindow::Continuous;
    }

    let cost_from_gy_or_banished = sent.cost_or_target.as_ref().is_some_and(|c| {
        let has_disjunctive_non_gy_self_origin = c.visual_steps.iter().any(|st| {
            st.targets_self
                && st.is_disjunctive
                && (slice_has_zone(&st.from_zones, DuelZone::Hand)
                    || slice_has_zone(&st.from_zones, DuelZone::Field)
                    || slice_has_zone(&st.from_zones, DuelZone::MonsterZone)
                    || slice_has_zone(&st.from_zones, DuelZone::SpellTrapZone))
        });
        !has_disjunctive_non_gy_self_origin
            && (c.banishes_self_from_gy
                || c.visual_steps.iter().any(|st| {
                    st.targets_self
                        && (slice_has_zone(&st.from_zones, DuelZone::GY)
                            || slice_has_zone(&st.from_zones, DuelZone::Banished))
                        && !slice_has_zone(&st.from_zones, DuelZone::Hand)
                        && !slice_has_zone(&st.from_zones, DuelZone::Field)
                        && !slice_has_zone(&st.from_zones, DuelZone::MonsterZone)
                        && !slice_has_zone(&st.from_zones, DuelZone::SpellTrapZone)
                }))
    });
    let res_revives_self_from_gy_or_banished = sent.resolution.sub_clauses.iter().any(|sub| {
        sub.visual_steps.iter().any(|st| {
            st.targets_self
                && !st.is_self_summon_drawback
                && st.move_reason == Some(MoveReason::SpecialSummon)
                && (slice_has_zone(&st.from_zones, DuelZone::GY)
                    || slice_has_zone(&st.from_zones, DuelZone::Banished))
                && !slice_has_zone(&st.from_zones, DuelZone::Hand)
                && !slice_has_zone(&st.from_zones, DuelZone::Field)
                && !slice_has_zone(&st.from_zones, DuelZone::MonsterZone)
                && !slice_has_zone(&st.from_zones, DuelZone::SpellTrapZone)
        })
    });
    let is_non_pendulum_card = !card.card_type.contains(CardType::PENDULUM) && !is_pendulum;
    let is_gy_or_banish = sent.condition.as_ref().is_some_and(|c| {
        c.trigger_kind != TriggerKind::OnSummon
            && (c.is_gy_or_banished_self
                || c.self_in_gy
                || c.self_in_banished
                || (is_non_pendulum_card
                    && (c.self_tributed_end_phase_delayed || c.self_destroyed_while_equipped)))
    }) || cost_from_gy_or_banished
        || res_revives_self_from_gy_or_banished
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
        if cond.is_ignition_condition {
            return RecipeWindow::Ignition;
        }
        return RecipeWindow::Trigger;
    }

    RecipeWindow::Ignition
}

#[inline]
fn combine_recipe_location(
    in_hand: bool,
    in_gy: bool,
    in_banished: bool,
    in_field_cost: bool,
) -> RecipeLocation {
    match (in_hand, in_gy, in_banished, in_field_cost) {
        (true, true, _, _) => RecipeLocation::HandOrGy,
        (true, false, _, true) => RecipeLocation::HandOrField,
        (false, true, true, _) => RecipeLocation::GyOrBanished,
        (false, true, false, true) => RecipeLocation::FieldOrGy,
        (false, true, false, false) => RecipeLocation::Gy,
        (false, false, true, _) => RecipeLocation::Banished,
        (true, false, _, false) => RecipeLocation::Hand,
        _ => RecipeLocation::FieldOrDefault,
    }
}

fn classify_inherent_location_ast(
    card: &CardData,
    is_pendulum: bool,
    blk_steps: &[VisualStep],
) -> RecipeLocation {
    if is_pendulum {
        return RecipeLocation::FieldOrDefault;
    }
    let is_extra_deck_monster = card.card_type.is_extra_deck();
    let mut in_hand = false;
    let mut in_gy = false;
    let mut in_banished = false;
    let mut in_extra = false;
    for st in blk_steps {
        if st.targets_self && st.move_reason == Some(MoveReason::SpecialSummon) {
            if !is_extra_deck_monster && slice_has_zone(&st.from_zones, DuelZone::Hand) {
                in_hand = true;
            }
            if slice_has_zone(&st.from_zones, DuelZone::GY) {
                in_gy = true;
            }
            if slice_has_zone(&st.from_zones, DuelZone::Banished) {
                in_banished = true;
            }
            if slice_has_zone(&st.from_zones, DuelZone::ExtraDeck) {
                in_extra = true;
            }
        }
    }
    if in_extra && in_gy && !in_hand {
        return RecipeLocation::ExtraDeckOrGy;
    }
    combine_recipe_location(in_hand, in_gy, in_banished, false)
}

fn classify_numbered_effect_location_ast(
    card: &CardData,
    sentences: &[ParsedSentence],
    bullets: &[ModalBullet],
    is_pendulum: bool,
    window: RecipeWindow,
) -> RecipeLocation {
    if is_pendulum || window == RecipeWindow::OnSummon {
        return RecipeLocation::FieldOrDefault;
    }
    let is_extra_deck_monster = card.card_type.is_extra_deck();
    let is_spell_or_trap_card = card.card_type.is_spell() || card.card_type.is_trap();
    let mut in_hand = false;
    let mut in_gy = false;
    let mut in_banished = false;
    let mut in_field_cost = false;

    let mut inspect_sent = |sent: &ParsedSentence| {
        if sent.is_trap_hand_activation || sent.is_trap_set_turn_activation {
            return;
        }
        let cond_self_on_field_only = sent.condition.as_ref().is_some_and(|c| {
            c.self_on_field
                && !c.self_in_hand
                && !c.self_in_gy
                && !c.self_in_banished
                && !c.is_gy_or_banished_self
                && !(!card.card_type.contains(CardType::PENDULUM)
                    && !is_pendulum
                    && (c.self_tributed_end_phase_delayed || c.self_destroyed_while_equipped))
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

        let mut cond_has_explicit_self_loc = false;
        if let Some(cond) = &sent.condition {
            if cond.self_in_hand && !is_extra_deck_monster {
                in_hand = true;
                cond_has_explicit_self_loc = true;
            }
            if cond.self_in_gy
                || (!card.card_type.contains(CardType::PENDULUM)
                    && !is_pendulum
                    && (cond.self_tributed_end_phase_delayed || cond.self_destroyed_while_equipped))
            {
                in_gy = true;
                cond_has_explicit_self_loc = true;
            }
            if cond.self_in_banished {
                in_banished = true;
                cond_has_explicit_self_loc = true;
            }
        }
        let mut cost_self_dest_mask: u16 = 0;
        if let Some(cost) = &sent.cost_or_target {
            if cost.activates_from_hand_self && !is_extra_deck_monster {
                in_hand = true;
            }
            if cost.banishes_self_from_gy {
                in_gy = true;
            }
            for st in &cost.visual_steps {
                if !st.targets_self {
                    continue;
                }
                if let Some(dst) = st.to_zone {
                    cost_self_dest_mask |= crate::types::duel_zone_mask_bit(dst);
                }
                if st.move_reason == Some(MoveReason::Discard)
                    || (!is_extra_deck_monster && slice_has_zone(&st.from_zones, DuelZone::Hand))
                {
                    in_hand = true;
                }
                if slice_has_zone(&st.from_zones, DuelZone::GY) {
                    in_gy = true;
                }
                if slice_has_zone(&st.from_zones, DuelZone::Banished) {
                    in_banished = true;
                }
                if (!cond_has_explicit_self_loc || (st.is_disjunctive && st.from_zones.len() > 1))
                    && (slice_has_zone(&st.from_zones, DuelZone::Field)
                        || slice_has_zone(&st.from_zones, DuelZone::MonsterZone)
                        || slice_has_zone(&st.from_zones, DuelZone::SpellTrapZone))
                {
                    in_field_cost = true;
                }
            }
        }
        for sub in &sent.resolution.sub_clauses {
            for st in &sub.visual_steps {
                if !st.targets_self || st.is_self_summon_drawback {
                    continue;
                }
                let is_self_origin_move = st.move_reason == Some(MoveReason::SpecialSummon)
                    || (sent.is_destruction_replacement
                        && st.move_reason == Some(MoveReason::Banish));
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
                let allow_hand_from_resolution = !is_extra_deck_monster
                    && !(is_spell_or_trap_card
                        && st.move_reason == Some(MoveReason::SpecialSummon))
                    && (cost_self_dest_mask & crate::types::duel_zone_mask_bit(DuelZone::Hand))
                        == 0;
                if allow_hand_from_resolution && slice_has_zone(&st.from_zones, DuelZone::Hand) {
                    in_hand = true;
                }
                if (cost_self_dest_mask & crate::types::duel_zone_mask_bit(DuelZone::GY)) == 0
                    && slice_has_zone(&st.from_zones, DuelZone::GY)
                {
                    in_gy = true;
                }
                if (cost_self_dest_mask & crate::types::duel_zone_mask_bit(DuelZone::Banished)) == 0
                    && slice_has_zone(&st.from_zones, DuelZone::Banished)
                {
                    in_banished = true;
                }
            }
        }
    };

    for s in sentences {
        inspect_sent(s);
    }
    if sentences.is_empty() {
        for b in bullets {
            inspect_sent(&b.sentence);
        }
    }

    combine_recipe_location(in_hand, in_gy, in_banished, in_field_cost)
}

fn summarize_inherent_summon_ast(procedure_summary: &str, steps: &[VisualStep]) -> String {
    if steps.len() >= 2 {
        let last_idx = steps.len() - 1;
        let mut cost_out = String::with_capacity(48);
        let mut phrase_buf = String::with_capacity(32);
        let mut last_phrase = String::with_capacity(32);
        for st in steps[..last_idx].iter().take(2) {
            phrase_buf.clear();
            write_step_phrase_ast(&mut phrase_buf, st);
            if phrase_buf.is_empty() || phrase_buf == last_phrase {
                continue;
            }
            if !cost_out.is_empty() {
                cost_out.push_str(" + ");
            }
            cost_out.push_str(&phrase_buf);
            last_phrase.clear();
            last_phrase.push_str(&phrase_buf);
        }
        let mut summon_out = String::with_capacity(24);
        write_step_phrase_ast(&mut summon_out, &steps[last_idx]);
        if !cost_out.is_empty() && !summon_out.is_empty() {
            cost_out.push_str(" -> ");
            cost_out.push_str(&summon_out);
            return cost_out;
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
    "SS self".to_string()
}

fn summarize_restriction_block_ast(
    steps: &[VisualStep],
    primary: crate::types::SelfLockKind,
    secondary: crate::types::SelfLockKind,
    zones_mask: u16,
    is_attack_restriction: bool,
    is_material_restriction: bool,
) -> String {
    if let Some(st) = steps.first() {
        let mut out = String::with_capacity(48);
        write_step_phrase_ast(&mut out, st);
        if !out.is_empty() {
            return out;
        }
    }
    let extra_deck_bit = crate::types::duel_zone_mask_bit(DuelZone::ExtraDeck);
    let label_for = |kind: crate::types::SelfLockKind| -> &'static str {
        match kind {
            crate::types::SelfLockKind::AttackOrBattlePhaseLock => "Attack/BP lock",
            crate::types::SelfLockKind::MaterialLock => "Material lock",
            crate::types::SelfLockKind::ActivationLock => "Activation lock",
            crate::types::SelfLockKind::SummonLock => {
                if (zones_mask & extra_deck_bit) != 0 {
                    "ED Summon lock"
                } else {
                    "Summon lock"
                }
            }
            crate::types::SelfLockKind::DrawLock => "Draw lock",
            crate::types::SelfLockKind::SetLock => "Set lock",
            crate::types::SelfLockKind::GenericLock => "Self-lock",
            crate::types::SelfLockKind::None => {
                if is_attack_restriction {
                    "Attack/BP lock"
                } else if is_material_restriction {
                    "Material lock"
                } else if (zones_mask & extra_deck_bit) != 0 {
                    "ED Summon lock"
                } else {
                    "Summon lock"
                }
            }
        }
    };
    let first = label_for(primary);
    if secondary != crate::types::SelfLockKind::None && secondary != primary {
        format!("{first} + {}", label_for(secondary))
    } else {
        first.to_string()
    }
}

fn write_passive_sub_clause_phrase_ast(
    out: &mut String,
    sent: &ParsedSentence,
    sub: &ResolutionSubClause,
) -> bool {
    let before_len = out.len();
    let has_banish_immune = sub.is_banish_immune && !sub.is_floodgate;
    let has_protection = sub.is_target_immune
        || sub.is_destruction_immune
        || sub.is_battle_indestructible
        || sub.is_attack_target_immune
        || has_banish_immune
        || sub.is_unreleasable;
    if sent.is_destruction_replacement {
        out.push_str("Destruction replacement");
    } else if sub.is_unaffected {
        out.push_str("Unaffected");
    } else if has_protection {
        let mut parts: [&'static str; 6] = [""; 6];
        let mut len = 0usize;
        if sub.is_target_immune {
            parts[len] = "targeted";
            len += 1;
        }
        if sub.is_destruction_immune && sub.is_battle_indestructible {
            parts[len] = "destroyed by battle/effects";
            len += 1;
        } else if sub.is_destruction_immune {
            parts[len] = if sub.is_target_immune {
                "destroyed"
            } else {
                "destroyed by effects"
            };
            len += 1;
        } else if sub.is_battle_indestructible {
            parts[len] = "destroyed by battle";
            len += 1;
        }
        if sub.is_attack_target_immune {
            parts[len] = "attacked";
            len += 1;
        }
        if has_banish_immune {
            parts[len] = "banished";
            len += 1;
        }
        if sub.is_unreleasable {
            parts[len] = "Tributed";
            len += 1;
        }
        out.push_str("Can't be ");
        match len {
            1 => out.push_str(parts[0]),
            2 => {
                out.push_str(parts[0]);
                out.push_str(" or ");
                out.push_str(parts[1]);
            }
            _ => {
                for (i, part) in parts[..len].iter().enumerate() {
                    if i > 0 {
                        if i + 1 == len {
                            out.push_str(", or ");
                        } else {
                            out.push_str(", ");
                        }
                    }
                    out.push_str(part);
                }
            }
        }
    } else if sub.is_damage_prevention {
        out.push_str("Prevent damage");
    } else if sub.passive_negate_scope != NegateScope::None
        && sub.polarity != ClausePolarity::SelfSummonDrawback
    {
        match sub.passive_negate_scope {
            NegateScope::BoardCardEffects => out.push_str("Negate effects"),
            NegateScope::OmniCardOrEffect => out.push_str("Negate effect"),
            NegateScope::MonsterEffect => out.push_str("Negate monster effects"),
            NegateScope::SpellTrapCardOrEffect => out.push_str("Negate S/T effects"),
            NegateScope::Attack => out.push_str("Negate attack"),
            NegateScope::Summon => out.push_str("Negate Summon"),
            _ => out.push_str("Negate effect"),
        }
    } else if sub.is_gy_replacement_redirect
        || sub.is_floodgate
        || (!sent.is_activated()
            && sub.location_semantics.has_restricted_sent_from_source
            && sub.visual_steps.iter().any(|st| {
                st.action == ActionKind::Move
                    && ((st.move_reason == Some(MoveReason::Banish)
                        && st.to_zone == Some(DuelZone::Banished))
                        || (st.to_zone == Some(DuelZone::Deck)
                            && (st.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                                || st.move_reason == Some(MoveReason::Return))
                            && st.from_zones.contains(&DuelZone::GY)))
            }))
    {
        let to_banish = sub.visual_steps.iter().any(|st| {
            st.action == ActionKind::Move
                && st.move_reason == Some(MoveReason::Banish)
                && st.to_zone == Some(DuelZone::Banished)
        }) || (sub.is_gy_replacement_redirect
            && (sub.location_semantics.explicit_dest_zones_mask
                & crate::types::duel_zone_mask_bit(DuelZone::Banished))
                != 0);
        let to_deck = sub.visual_steps.iter().any(|st| {
            st.action == ActionKind::Move
                && st.to_zone == Some(DuelZone::Deck)
                && (st.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                    || st.move_reason == Some(MoveReason::Return))
                && (sub.is_gy_replacement_redirect || st.from_zones.contains(&DuelZone::GY))
        }) || (sub.is_gy_replacement_redirect
            && (sub.location_semantics.explicit_dest_zones_mask
                & crate::types::duel_zone_mask_bit(DuelZone::Deck))
                != 0);
        if to_banish {
            out.push_str("GY → Banish");
        } else if to_deck {
            out.push_str("GY → Deck");
        } else {
            out.push_str("Floodgate");
        }
    } else if sub.is_unrespondable && sub.is_negation_immune {
        out.push_str("No response / negate");
    } else if sub.is_unrespondable {
        out.push_str("Unrespondable");
    } else if sub.is_negation_immune {
        out.push_str("Can't be negated");
    } else if sub.is_extra_normal_summon {
        out.push_str("+1 Normal Summon");
    } else if sub.is_hand_reveal_aura {
        out.push_str("Keep hand revealed");
    } else if sub.is_material_extension {
        out.push_str("Material rule");
    } else if sub.is_piercing {
        out.push_str("Piercing damage");
    } else if sub.is_direct_attack {
        out.push_str("Attack directly");
    } else if sub.is_multi_attack {
        out.push_str("Multi-attack");
    } else if sent.is_conditional_name_alias {
        out.push_str("Name alias (field/GY)");
    }
    out.len() > before_len
}

fn summarize_numbered_effect_ast(
    sentences: &[ParsedSentence],
    bullets: &[ModalBullet],
    trailing_sentences: &[ParsedSentence],
    is_umbrella_negator: bool,
    in_pendulum_block: bool,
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

    let mut cost_target_ctx: Option<(&[DuelZone], TargetController)> = None;
    if let Some(first_sent) = primary_sent {
        if let Some(cost) = &first_sent.cost_or_target {
            if !cost.visual_steps.is_empty() {
                let mut phrase_buf = String::with_capacity(32);
                let mut last_phrase = String::with_capacity(32);
                for st in cost
                    .visual_steps
                    .iter()
                    .filter(|st| st.sub_detail != SubActionDetail::TemporaryBanishReturn)
                    .take(3)
                {
                    if st.action == ActionKind::Target && st.is_subclause_sibling {
                        continue;
                    }
                    if st.action == ActionKind::Target && cost_target_ctx.is_none() {
                        cost_target_ctx = Some((&st.from_zones, st.from_controller));
                    }
                    phrase_buf.clear();
                    write_step_phrase_ast(&mut phrase_buf, st);
                    if phrase_buf.is_empty() || phrase_buf == last_phrase {
                        continue;
                    }
                    if !cost_buf.is_empty() {
                        cost_buf.push_str(" + ");
                    }
                    cost_buf.push_str(&phrase_buf);
                    last_phrase.clear();
                    last_phrase.push_str(&phrase_buf);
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
                let is_floodgate_only_redirect = (sub.is_floodgate
                    || sub.is_gy_replacement_redirect
                    || (!sent.is_activated()
                        && sub.location_semantics.has_restricted_sent_from_source))
                    && !sub.visual_steps.is_empty()
                    && sub.visual_steps.iter().all(|st| {
                        st.move_reason == Some(MoveReason::Banish)
                            || ((sub.is_gy_replacement_redirect
                                || (!sent.is_activated()
                                    && sub.location_semantics.has_restricted_sent_from_source
                                    && st.from_zones.contains(&DuelZone::GY)))
                                && st.to_zone == Some(DuelZone::Deck))
                    });
                if is_floodgate_only_redirect {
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
                    if st.is_self_summon_drawback
                        || matches!(
                            st.sub_detail,
                            SubActionDetail::CompanionMaterialMove
                                | SubActionDetail::TemporaryBanishReturn
                        )
                    {
                        continue;
                    }
                    if !bullets.is_empty()
                        && matches!(
                            st.sub_detail,
                            SubActionDetail::SkipPhaseOrTurn
                                | SubActionDetail::CannotConductPhase
                                | SubActionDetail::AdvanceToPhase
                                | SubActionDetail::CopyEffect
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
                    write_step_phrase_ast_with_context(
                        &mut step_phrase_buf,
                        st,
                        cost_target_ctx,
                        in_pendulum_block,
                    );
                    if step_phrase_buf.is_empty() || step_phrase_buf == last_step_phrase {
                        continue;
                    }
                    if step_idx > 0 {
                        if wrote_sub_active && st.is_disjunctive {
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
                            outcome_buf.push_str("Negate S/T effects")
                        }
                        NegateScope::BoardCardEffects => outcome_buf.push_str("Negate effects"),
                        NegateScope::OmniCardOrEffect => outcome_buf.push_str("Negate effect"),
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
            outcome_buf.push_str(" (replace destroy)");
        }
    }

    if !is_umbrella_negator && !bullets.is_empty() {
        let mut bullet_buf = String::with_capacity(64);
        let bullet_sep = if is_sequential_bullets { " + " } else { " / " };
        let mut last_bullet_entry = String::with_capacity(48);
        for bullet in bullets {
            let b_sent = &bullet.sentence;
            let mut b_cost = String::new();
            let mut b_cost_target_ctx: Option<(&[DuelZone], TargetController)> = cost_target_ctx;
            if let Some(cost) = &b_sent.cost_or_target {
                let mut phrase_buf = String::with_capacity(32);
                let mut last_phrase = String::with_capacity(32);
                for st in cost
                    .visual_steps
                    .iter()
                    .filter(|st| st.sub_detail != SubActionDetail::TemporaryBanishReturn)
                    .take(2)
                {
                    if st.action == ActionKind::Target && st.is_subclause_sibling {
                        continue;
                    }
                    if st.action == ActionKind::Target {
                        b_cost_target_ctx = Some((&st.from_zones, st.from_controller));
                    }
                    phrase_buf.clear();
                    write_step_phrase_ast(&mut phrase_buf, st);
                    if phrase_buf.is_empty() || phrase_buf == last_phrase {
                        continue;
                    }
                    if !b_cost.is_empty() {
                        b_cost.push_str(" + ");
                    }
                    b_cost.push_str(&phrase_buf);
                    last_phrase.clear();
                    last_phrase.push_str(&phrase_buf);
                }
            }

            let mut b_part = String::with_capacity(40);
            let has_non_skip_step = bullet.all_sentences().any(|s| {
                s.resolution.sub_clauses.iter().any(|sub| {
                    sub.visual_steps.iter().any(|st| {
                        !matches!(
                            st.sub_detail,
                            SubActionDetail::SkipPhaseOrTurn
                                | SubActionDetail::CannotConductPhase
                                | SubActionDetail::AdvanceToPhase
                        )
                    })
                })
            });

            let mut b_steps = 0usize;
            for s in bullet.all_sentences() {
                for sub in &s.resolution.sub_clauses {
                    let mut wrote_sub_in_bullet = false;
                    for st in &sub.visual_steps {
                        if st.is_self_summon_drawback
                            || matches!(
                                st.sub_detail,
                                SubActionDetail::CompanionMaterialMove
                                    | SubActionDetail::TemporaryBanishReturn
                            )
                            || b_steps >= 2
                        {
                            continue;
                        }
                        if has_non_skip_step
                            && matches!(
                                st.sub_detail,
                                SubActionDetail::SkipPhaseOrTurn
                                    | SubActionDetail::CannotConductPhase
                                    | SubActionDetail::AdvanceToPhase
                            )
                        {
                            continue;
                        }
                        if b_steps > 0 {
                            if wrote_sub_in_bullet && st.is_disjunctive {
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
                        write_step_phrase_ast_with_context(
                            &mut b_part,
                            st,
                            b_cost_target_ctx,
                            in_pendulum_block,
                        );
                        wrote_sub_in_bullet = true;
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
                    outcome_buf.push_str("Summon/attack lock");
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

#[inline]
fn controller_zone_prefix(ctrl: TargetController) -> &'static str {
    match ctrl {
        TargetController::OpponentControl => "opp. ",
        TargetController::Either => "either ",
        _ => "",
    }
}

#[inline]
fn push_inline_count(out: &mut String, count: CountSpec) {
    match count {
        CountSpec::All => out.push_str("all"),
        _ => out.push_str(&count.display_label()),
    }
}

#[inline]
const fn stat_axis_label(axis: crate::visualizer::StatAxis) -> &'static str {
    match axis {
        crate::visualizer::StatAxis::Atk => "ATK",
        crate::visualizer::StatAxis::Def => "DEF",
        crate::visualizer::StatAxis::AtkDef | crate::visualizer::StatAxis::Unknown => "ATK/DEF",
    }
}

fn write_step_phrase_ast(out: &mut String, step: &VisualStep) {
    write_step_phrase_ast_with_context(out, step, None, false);
}

fn write_step_phrase_ast_with_context(
    out: &mut String,
    step: &VisualStep,
    prior_target: Option<(&[DuelZone], TargetController)>,
    in_pendulum_block: bool,
) {
    match step.action {
        ActionKind::Target => {
            let has_mon_or_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
            let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
            let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
            let has_st = slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone);
            let has_field = has_mon_or_field || (has_st && (has_gy || has_banish));
            let ctrl_prefix = controller_zone_prefix(step.from_controller);

            out.push_str("Target ");
            let show_count = match step.count {
                CountSpec::Exact(n) if n >= 2 => true,
                CountSpec::Exact(1) if has_mon_or_field && has_gy => true,
                CountSpec::UpTo(_) => true,
                _ => false,
            };
            if show_count {
                push_inline_count(out, step.count);
                out.push(' ');
            }
            out.push_str(ctrl_prefix);
            if has_field && has_gy && has_banish {
                out.push_str("field/GY/banished");
            } else if has_field && has_gy {
                out.push_str("field/GY");
            } else if has_field && has_banish {
                out.push_str("field/banished");
            } else if has_gy && has_banish {
                out.push_str("GY/banished");
            } else if has_gy {
                out.push_str("GY");
            } else if has_banish {
                out.push_str("banished");
            } else if has_st && !has_field {
                out.push_str("S/T");
            } else {
                out.push_str("field");
            }
        }
        ActionKind::Negate => {
            if step.negates_summon && step.negates_activation {
                out.push_str("Negate Summon/activation");
            } else if step.negates_summon || step.negate_scope == NegateScope::Summon {
                out.push_str("Negate Summon");
            } else if step.negates_activation {
                out.push_str("Negate activation");
            } else {
                match step.negate_scope {
                    NegateScope::Attack => out.push_str("Negate attack"),
                    NegateScope::MonsterEffect => out.push_str("Negate monster effects"),
                    NegateScope::SpellTrapCardOrEffect => out.push_str("Negate S/T effects"),
                    NegateScope::BoardCardEffects => out.push_str("Negate effects"),
                    _ => out.push_str("Negate effect"),
                }
            }
        }
        ActionKind::PayLP => {
            use std::fmt::Write as _;
            let is_cost = step.timing == StepTiming::Cost;
            let prefix = if step.affected_controller == TargetController::OpponentControl {
                if is_cost {
                    "Opp. pays"
                } else {
                    "Opp. loses"
                }
            } else if step.affected_controller.is_either_or_both() {
                if is_cost {
                    "Both pay"
                } else {
                    "Both lose"
                }
            } else if is_cost {
                "Pay"
            } else {
                "Lose"
            };
            match step.lp_amount {
                crate::visualizer::LpAmountSpec::HalfLp => {
                    let _ = write!(out, "{prefix} half LP");
                }
                crate::visualizer::LpAmountSpec::Exact(n) => {
                    let _ = write!(out, "{prefix} {n} LP");
                }
                crate::visualizer::LpAmountSpec::PerItem(n) => {
                    let _ = write!(out, "{prefix} {n}× LP");
                }
                _ => {
                    let _ = write!(out, "{prefix} LP");
                }
            }
        }
        ActionKind::DamageLP => {
            use std::fmt::Write as _;
            if step.sub_detail == SubActionDetail::ReflectDamage {
                out.push_str("Reflect damage");
            } else if step.sub_detail == SubActionDetail::StatHalve
                || step.lp_amount == crate::visualizer::LpAmountSpec::HalfLp
            {
                if step.affected_controller.is_either_or_both() {
                    out.push_str("Halve both LP");
                } else if step.affected_controller == TargetController::SelfControl {
                    out.push_str("Halve your LP");
                } else {
                    out.push_str("Halve opp. LP");
                }
            } else if step.affected_controller.is_either_or_both() {
                match step.lp_amount {
                    crate::visualizer::LpAmountSpec::Exact(n) => {
                        let _ = write!(out, "Both take {n} dmg");
                    }
                    crate::visualizer::LpAmountSpec::PerItem(n) => {
                        let _ = write!(out, "Both take {n}× dmg");
                    }
                    _ => out.push_str("Both take damage"),
                }
            } else if step.affected_controller == TargetController::SelfControl {
                match step.lp_amount {
                    crate::visualizer::LpAmountSpec::Exact(n) => {
                        let _ = write!(out, "Take {n} dmg");
                    }
                    crate::visualizer::LpAmountSpec::PerItem(n) => {
                        let _ = write!(out, "Take {n}× dmg");
                    }
                    _ => out.push_str("Take damage"),
                }
            } else {
                match step.lp_amount {
                    crate::visualizer::LpAmountSpec::Exact(n) => {
                        let _ = write!(out, "Burn {n}");
                    }
                    crate::visualizer::LpAmountSpec::PerItem(n) => {
                        let _ = write!(out, "Burn {n}×");
                    }
                    _ => out.push_str("Burn"),
                }
            }
        }
        ActionKind::RecoverLP => {
            use std::fmt::Write as _;
            let prefix = if step.affected_controller == TargetController::OpponentControl {
                "Opp. gains "
            } else if step.affected_controller.is_either_or_both() {
                "Both gain "
            } else {
                "Gain "
            };
            match step.lp_amount {
                crate::visualizer::LpAmountSpec::Exact(n) => {
                    let _ = write!(out, "{prefix}{n} LP");
                }
                crate::visualizer::LpAmountSpec::PerItem(n) => {
                    let _ = write!(out, "{prefix}{n}× LP");
                }
                _ => {
                    let _ = write!(out, "{prefix}LP");
                }
            }
        }
        ActionKind::ChangeStat => {
            let axis = stat_axis_label(step.stat_axis);
            match step.sub_detail {
                SubActionDetail::StatGain => {
                    out.push_str("Gain ");
                    out.push_str(axis);
                }
                SubActionDetail::StatLose => {
                    out.push_str("Lose ");
                    out.push_str(axis);
                }
                SubActionDetail::StatSetZero => {
                    out.push_str(axis);
                    out.push_str(" to 0");
                }
                SubActionDetail::StatDouble => {
                    out.push_str("Double ");
                    out.push_str(axis);
                }
                SubActionDetail::StatHalve => {
                    out.push_str("Halve ");
                    out.push_str(axis);
                }
                SubActionDetail::StatSwitch => out.push_str("Switch ATK/DEF"),
                SubActionDetail::StatBecome => {
                    out.push_str("Set ");
                    out.push_str(axis);
                }
                _ => {
                    out.push_str("Change ");
                    out.push_str(axis);
                }
            }
        }
        ActionKind::ChangeLevelRankScale => {
            let is_scale = match step.level_rank_scale_target {
                crate::visualizer::LevelRankScaleTarget::PendulumScale => true,
                crate::visualizer::LevelRankScaleTarget::Level
                | crate::visualizer::LevelRankScaleTarget::Rank => false,
                crate::visualizer::LevelRankScaleTarget::Unknown => {
                    slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone)
                        || step.item_class == AffectedItemClass::SpellTrap
                        || (step.summon_mechanic == SummonMechanic::Pendulum
                            && step.item_class != AffectedItemClass::Monster)
                        || (in_pendulum_block && step.item_class != AffectedItemClass::Monster)
                        || (step.is_anaphoric
                            && prior_target
                                .is_some_and(|(z, _)| slice_has_zone(z, DuelZone::SpellTrapZone)))
                }
            };
            if is_scale {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => out.push_str("Raise Scale"),
                    SubActionDetail::DecreaseLevel => out.push_str("Lower Scale"),
                    _ => out.push_str("Change Scale"),
                }
            } else {
                match step.sub_detail {
                    SubActionDetail::IncreaseLevel => out.push_str("Raise Level/Rank"),
                    SubActionDetail::DecreaseLevel => out.push_str("Lower Level/Rank"),
                    _ => out.push_str("Change Level/Rank"),
                }
            }
        }
        ActionKind::ChangePosition => match step.sub_detail {
            SubActionDetail::FlipFaceDown => out.push_str("Flip face-down"),
            SubActionDetail::FlipFaceUp => out.push_str("Flip face-up"),
            SubActionDetail::ToDefensePosition => out.push_str("Change to DEF"),
            SubActionDetail::ToAttackPosition => out.push_str("Change to ATK"),
            _ => out.push_str("Change position"),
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
            SubActionDetail::PiercingDamage => out.push_str("Piercing damage"),
            SubActionDetail::PreventDamage => out.push_str("Prevent damage"),
            SubActionDetail::EndBattlePhase => out.push_str("End Battle Phase"),
            SubActionDetail::DoubleBattleDamage => out.push_str("Double battle damage"),
            SubActionDetail::HalveBattleDamage => out.push_str("Halve damage"),
            SubActionDetail::DefensePositionAttack => out.push_str("Attack in DEF"),
            SubActionDetail::DefensePositionAttackApplyDef => {
                out.push_str("Attack in DEF (use DEF)")
            }
            _ => out.push_str("Redirect/force attack"),
        },
        ActionKind::RevealOrLook => match step.sub_detail {
            SubActionDetail::LookAtDeckOrHand => {
                let ctrl_prefix = controller_zone_prefix(step.from_controller);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_st = slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone);
                let has_field_or_mz = slice_has_zone(&step.from_zones, DuelZone::Field)
                    || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                out.push_str("Look at ");
                out.push_str(ctrl_prefix);
                if has_ed {
                    out.push_str("Extra Deck");
                } else if has_hand && !has_deck {
                    out.push_str("hand");
                } else if has_deck && !has_hand {
                    out.push_str("Deck");
                } else if !has_hand && !has_deck && has_st && !has_field_or_mz {
                    out.push_str("S/T");
                } else if !has_hand && !has_deck && has_field_or_mz {
                    out.push_str("field");
                } else {
                    out.push_str("hand/Deck");
                }
            }
            SubActionDetail::KeepDeckOrder => {
                let ctrl_prefix = controller_zone_prefix(step.from_controller);
                if step.item_class == AffectedItemClass::TopOfDeck {
                    out.push_str("Return to top of ");
                    out.push_str(ctrl_prefix);
                    out.push_str("Deck");
                } else {
                    out.push_str("Keep ");
                    out.push_str(ctrl_prefix);
                    out.push_str("Deck order");
                }
            }
            _ => {
                let ctrl_prefix = controller_zone_prefix(step.from_controller);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_st = slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone);
                let has_field_or_mz = slice_has_zone(&step.from_zones, DuelZone::Field)
                    || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                out.push_str("Reveal ");
                out.push_str(ctrl_prefix);
                if has_hand && has_ed {
                    out.push_str("hand/ED");
                } else if has_deck {
                    out.push_str("Deck");
                } else if has_ed {
                    out.push_str("Extra Deck");
                } else if !has_hand && has_st && !has_field_or_mz {
                    out.push_str("S/T");
                } else if !has_hand && has_field_or_mz {
                    out.push_str("field");
                } else {
                    out.push_str("hand");
                }
            }
        },
        ActionKind::RollOrCoin => match step.sub_detail {
            SubActionDetail::CoinToss => out.push_str("Coin toss"),
            SubActionDetail::DiceRoll => out.push_str("Dice roll"),
            _ => out.push_str("Coin/Die"),
        },
        ActionKind::CopyOrChangeProperty => match step.sub_detail {
            SubActionDetail::CopyEffect => out.push_str("Copy effect"),
            SubActionDetail::BecomeName => out.push_str("Change name"),
            SubActionDetail::TreatAsTuner => out.push_str("Treat as Tuner"),
            SubActionDetail::TreatAsNonTuner => out.push_str("Treat as Non-Tuner"),
            SubActionDetail::MaterialExtension => out.push_str("Material rule"),
            _ => out.push_str("Change Type/Attr"),
        },
        ActionKind::DeclareOrRule => match step.sub_detail {
            SubActionDetail::WinDuel => {
                if step.affected_controller == TargetController::OpponentControl {
                    out.push_str("Opp. wins Duel");
                } else {
                    out.push_str("Win Duel");
                }
            }
            SubActionDetail::MoveMonsterZone => out.push_str("Move Zone"),
            SubActionDetail::SkipPhaseOrTurn => {
                let prefix = if step.affected_controller == TargetController::OpponentControl {
                    "Skip opp. "
                } else if step.affected_controller.is_either_or_both() {
                    "Both skip "
                } else {
                    "Skip "
                };
                out.push_str(prefix);
                if step.phase_timing.skips_whole_turn {
                    out.push_str("turn");
                } else if step.phase_timing.target_phase_is_any_main {
                    out.push_str("MP");
                } else if let Some(p) = step.phase_timing.target_phase {
                    out.push_str(p.short_label());
                } else {
                    out.push_str("phase");
                }
            }
            SubActionDetail::CannotConductPhase => {
                if let Some(p) = step.phase_timing.target_phase {
                    let prefix = if step.affected_controller == TargetController::OpponentControl {
                        "Opp. no "
                    } else if step.affected_controller.is_either_or_both() {
                        "Both no "
                    } else {
                        "No "
                    };
                    out.push_str(prefix);
                    out.push_str(p.short_label());
                } else if step.affected_controller == TargetController::OpponentControl {
                    out.push_str("Opp. phase lock");
                } else {
                    out.push_str("Phase lock");
                }
            }
            SubActionDetail::AdvanceToPhase => {
                if let Some(p) = step.phase_timing.target_phase {
                    out.push_str("Jump to ");
                    out.push_str(p.short_label());
                } else {
                    out.push_str("Jump to phase");
                }
            }
            SubActionDetail::ActivateFromHandRule => out.push_str("Activate from hand"),
            SubActionDetail::ShuffleDeck => out.push_str("Shuffle Deck"),
            _ => match step.declaration_kind {
                crate::visualizer::DeclarationKind::CardName => out.push_str("Declare name"),
                crate::visualizer::DeclarationKind::MonsterType => out.push_str("Declare Type"),
                crate::visualizer::DeclarationKind::Attribute => out.push_str("Declare Attr"),
                crate::visualizer::DeclarationKind::LevelOrNumber => out.push_str("Declare Lv/Num"),
                crate::visualizer::DeclarationKind::CardCategory => {
                    out.push_str("Declare card type")
                }
                crate::visualizer::DeclarationKind::Unspecified => out.push_str("Declare"),
            },
        },
        ActionKind::Move => match step.move_reason {
            Some(MoveReason::Discard) => {
                if step.targets_self {
                    out.push_str("Discard self");
                } else if step.from_controller == TargetController::OpponentControl {
                    out.push_str("Opp. discards ");
                    push_inline_count(out, step.count);
                } else if step.from_controller.is_either_or_both()
                    && step.timing == StepTiming::Resolution
                {
                    out.push_str("Both discard ");
                    push_inline_count(out, step.count);
                } else {
                    out.push_str("Discard ");
                    push_inline_count(out, step.count);
                }
            }
            Some(MoveReason::Draw) => {
                if step.to_controller == TargetController::OpponentControl
                    || step.affected_controller == TargetController::OpponentControl
                {
                    out.push_str("Opp. draws ");
                } else if step.to_controller.is_either_or_both()
                    || step.affected_controller.is_either_or_both()
                {
                    out.push_str("Both draw ");
                } else {
                    out.push_str("Draw ");
                }
                push_inline_count(out, step.count);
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
                    out.push_str("Tribute self");
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str("Tribute opp. monsters");
                    } else {
                        out.push_str("Tribute field");
                    }
                } else if step.from_controller == TargetController::OpponentControl {
                    out.push_str("Tribute ");
                    push_inline_count(out, step.count);
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(n) if n >= 2)
                        || matches!(step.count, CountSpec::Variable)
                    {
                        out.push_str(" opp. monsters");
                    } else {
                        out.push_str(" opp. monster");
                    }
                } else if step.from_controller == TargetController::Either {
                    out.push_str("Tribute ");
                    out.push_str(&step.count.display_label());
                    out.push_str(" either field");
                } else {
                    out.push_str("Tribute ");
                    out.push_str(&step.count.display_label());
                }
            }
            Some(MoveReason::Destroy) => {
                if step.is_board_wipe || step.count == CountSpec::All {
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str("Pop all opp.");
                    } else {
                        out.push_str("Pop all");
                    }
                } else if step.targets_self {
                    out.push_str("Pop self");
                } else if step.is_plural_anaphora && step.count == CountSpec::Exact(1) {
                    out.push_str("Pop targets");
                } else {
                    out.push_str("Pop ");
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
                let temp_banish_until_phrase = match step.phase_timing.duration_expiry {
                    Some(crate::visualizer::DurationExpirySpec::DamageStep) => "until DS",
                    Some(crate::visualizer::DurationExpirySpec::SingleBattle) => "for battle",
                    Some(crate::visualizer::DurationExpirySpec::Phase(spec)) => match spec.phase {
                        crate::visualizer::DuelPhase::Standby => "until SP",
                        crate::visualizer::DuelPhase::Battle => "until BP",
                        crate::visualizer::DuelPhase::Draw => "until DP",
                        crate::visualizer::DuelPhase::Main1
                        | crate::visualizer::DuelPhase::Main2 => "until MP",
                        crate::visualizer::DuelPhase::End => "until EP",
                    },
                    _ => "until EP",
                };
                if step.targets_self
                    && step.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase
                {
                    out.push_str("Banish self ");
                    out.push_str(temp_banish_until_phrase);
                } else if step.targets_self && has_field && has_gy {
                    out.push_str("Banish self (field/GY)");
                } else if step.targets_self && has_gy {
                    out.push_str("Banish self from GY");
                } else if step.targets_self {
                    out.push_str("Banish self");
                } else if step.is_face_down {
                    let prior_matches = prior_target.is_some_and(|(z, c)| {
                        c == step.from_controller
                            && !step.from_zones.is_empty()
                            && step.from_zones.iter().all(|fz| slice_has_zone(z, *fz))
                    });
                    out.push_str("Banish ");
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("all ");
                    } else if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        push_inline_count(out, step.count);
                        out.push(' ');
                    }
                    if !prior_matches {
                        let ctrl = controller_zone_prefix(step.from_controller);
                        if push_compact_zone_list(
                            out,
                            &step.from_zones,
                            has_non_field || !ctrl.is_empty(),
                            step.from_controller,
                        ) {
                            out.push(' ');
                        } else if !ctrl.is_empty() {
                            out.push_str(ctrl);
                        }
                    }
                    out.push_str("FD");
                } else if step.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase {
                    let prior_matches = prior_target.is_some_and(|(z, c)| {
                        c == step.from_controller
                            && !step.from_zones.is_empty()
                            && step.from_zones.iter().all(|fz| slice_has_zone(z, *fz))
                    });
                    out.push_str("Banish ");
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("all ");
                    } else if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        push_inline_count(out, step.count);
                        out.push(' ');
                    }
                    if !prior_matches && has_non_field {
                        if has_ed && !has_deck && !has_hand && !has_gy && !has_field {
                            let ctrl = controller_zone_prefix(step.from_controller);
                            if !ctrl.is_empty() {
                                out.push_str(ctrl);
                            }
                            out.push_str("ED ");
                        } else {
                            let before = out.len();
                            push_compact_zone_list(
                                out,
                                &step.from_zones,
                                has_field,
                                step.from_controller,
                            );
                            if out.len() > before {
                                out.push(' ');
                            }
                        }
                    }
                    out.push_str(temp_banish_until_phrase);
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str("Banish all opp.");
                    } else {
                        out.push_str("Banish all");
                    }
                } else if has_non_field
                    && !(has_deck
                        && !has_gy
                        && !has_hand
                        && !has_ed
                        && matches!(step.count, CountSpec::Exact(n) if n >= 2))
                {
                    let prior_matches = prior_target.is_some_and(|(z, c)| {
                        c == step.from_controller
                            && !step.from_zones.is_empty()
                            && step.from_zones.iter().all(|fz| slice_has_zone(z, *fz))
                    });
                    if step.is_removal && has_field {
                        if prior_matches {
                            out.push_str("Banish ");
                            push_inline_count(out, step.count);
                        } else {
                            out.push_str("Banish");
                            if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                                || matches!(step.count, CountSpec::UpTo(_))
                            {
                                out.push(' ');
                                push_inline_count(out, step.count);
                            }
                            push_joined_source_zones(
                                out,
                                &step.from_zones,
                                has_field,
                                step.from_controller,
                            );
                        }
                    } else {
                        out.push_str("Banish");
                        if !prior_matches {
                            push_joined_source_zones(
                                out,
                                &step.from_zones,
                                has_field,
                                step.from_controller,
                            );
                        }
                    }
                } else {
                    out.push_str("Banish ");
                    push_inline_count(out, step.count);
                }
            }
            Some(MoveReason::Send) => {
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_field = slice_has_zone(&step.from_zones, DuelZone::Field)
                    || slice_has_zone(&step.from_zones, DuelZone::MonsterZone);
                let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
                let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
                if step.to_zone == Some(DuelZone::Deck) {
                    if step.to_controller == TargetController::OpponentControl
                        && step.from_controller != TargetController::OpponentControl
                    {
                        out.push_str("Place on opp. Deck");
                    } else {
                        out.push_str("Place on Deck");
                    }
                } else if step.sub_detail == SubActionDetail::PlaceInPendulumZone {
                    out.push_str("Place in Pend. Zone");
                } else if step.sub_detail == SubActionDetail::PlaceInFieldZone
                    || step.to_zone == Some(DuelZone::Field)
                {
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str("Place in opp. Field Zone");
                    } else if step.to_controller == TargetController::Either {
                        out.push_str("Place in either Field Zone");
                    } else {
                        out.push_str("Place in Field Zone");
                    }
                } else if step.sub_detail == SubActionDetail::PlaceInSpellTrapZone
                    || step.to_zone == Some(DuelZone::SpellTrapZone)
                {
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str("Place in opp. S/T");
                    } else {
                        out.push_str("Place in S/T");
                    }
                } else if step.targets_self && has_hand && !has_field {
                    out.push_str("Send self from hand");
                } else if step.targets_self {
                    out.push_str("Send self to GY");
                } else if has_deck
                    && step.item_class == AffectedItemClass::TopOfDeck
                    && !has_ed
                    && !has_hand
                    && !has_field
                {
                    out.push_str("Mill");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str(" opp.");
                    }
                } else if has_deck && !has_ed && !has_hand && !has_field && !has_gy && !has_banish {
                    out.push_str("Dump");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str(" opp.");
                    }
                } else if has_ed && !has_deck && !has_hand && !has_field && !has_gy && !has_banish {
                    out.push_str("Dump ");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        push_inline_count(out, step.count);
                        out.push(' ');
                    }
                    out.push_str(controller_zone_prefix(step.from_controller));
                    out.push_str("ED");
                } else if (has_deck || has_ed) && !has_field {
                    out.push_str("Dump ");
                    push_compact_zone_list(out, &step.from_zones, false, step.from_controller);
                } else if has_hand && has_field {
                    out.push_str("Send ");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 1)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push_str(&step.count.display_label());
                        out.push(' ');
                    }
                    out.push_str(controller_zone_prefix(step.from_controller));
                    out.push_str("hand/field to GY");
                } else if has_hand && !has_field {
                    out.push_str("Send");
                    push_joined_source_zones(out, &step.from_zones, false, step.from_controller);
                    out.push_str(" to GY");
                } else if step.is_board_wipe || step.count == CountSpec::All {
                    if step.from_controller == TargetController::OpponentControl {
                        out.push_str("Send all opp. to GY");
                    } else {
                        out.push_str("Send all to GY");
                    }
                } else {
                    let send_opp = step.from_controller == TargetController::OpponentControl
                        && !prior_target
                            .is_some_and(|(_, c)| c == TargetController::OpponentControl);
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2) {
                        out.push_str("Send ");
                        out.push_str(&step.count.display_label());
                        if send_opp {
                            out.push_str(" opp. to GY");
                        } else {
                            out.push_str(" to GY");
                        }
                    } else if send_opp {
                        out.push_str("Send opp. to GY");
                    } else {
                        out.push_str("Send to GY");
                    }
                }
            }
            Some(MoveReason::AddToHand) => {
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);
                let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
                let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
                let has_gy_ban = has_gy || has_banish;
                let prior_has_gy_ban = prior_target.is_some_and(|(z, _)| {
                    slice_has_zone(z, DuelZone::GY) || slice_has_zone(z, DuelZone::Banished)
                });
                if step.affected_controller == TargetController::OpponentControl {
                    if has_gy_ban {
                        out.push_str("Opp. recovers GY");
                    } else {
                        out.push_str("Opp. adds to hand");
                    }
                } else if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp
                    || step.to_zone == Some(DuelZone::ExtraDeck)
                {
                    out.push_str("Add to ED face-up");
                } else if has_deck && has_gy && !has_banish && !has_ed {
                    out.push_str("Search / Recover GY");
                } else if has_deck && !has_gy_ban && !has_ed {
                    out.push_str("Search");
                } else if has_deck {
                    out.push_str("Search / Recover");
                } else if has_ed && !has_gy_ban {
                    out.push_str("Recover ED");
                } else if has_ed && has_gy_ban {
                    out.push_str("Recover ");
                    push_compact_zone_list(out, &step.from_zones, false, step.from_controller);
                } else if has_gy_ban {
                    if prior_has_gy_ban {
                        out.push_str("Recover");
                    } else if has_gy && has_banish {
                        out.push_str("Recover GY/banished");
                    } else if has_banish {
                        out.push_str("Recover banished");
                    } else {
                        out.push_str("Recover GY");
                    }
                } else {
                    out.push_str("Add to hand");
                }
            }
            Some(MoveReason::Return) => match (step.sub_detail, step.to_zone) {
                (SubActionDetail::ReturnBanishedToGy, _) | (_, Some(DuelZone::GY)) => {
                    let prior_has_banish =
                        prior_target.is_some_and(|(z, _)| slice_has_zone(z, DuelZone::Banished));
                    if prior_has_banish {
                        out.push_str("Return to GY");
                    } else {
                        out.push_str("Return banished to GY");
                    }
                }
                (SubActionDetail::ReturnToField, _) | (_, Some(DuelZone::MonsterZone)) => {
                    out.push_str("Return to field")
                }
                (_, Some(DuelZone::ExtraDeck)) => out.push_str("Return to ED"),
                (_, Some(DuelZone::Hand)) => {
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("Bounce all");
                    } else {
                        out.push_str("Bounce");
                    }
                }
                _ => {
                    if step.is_board_wipe || step.count == CountSpec::All {
                        out.push_str("Spin all");
                    } else {
                        out.push_str("Spin");
                    }
                }
            },
            Some(MoveReason::SpecialSummon) => {
                let has_deck = slice_has_zone(&step.from_zones, DuelZone::Deck);
                let has_gy = slice_has_zone(&step.from_zones, DuelZone::GY);
                let has_hand = slice_has_zone(&step.from_zones, DuelZone::Hand);
                let has_banish = slice_has_zone(&step.from_zones, DuelZone::Banished);
                let has_ed = slice_has_zone(&step.from_zones, DuelZone::ExtraDeck);

                if step.targets_self {
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str("SS to opp. field");
                    } else {
                        out.push_str("SS self");
                    }
                } else if step.summon_mechanic.is_extra_deck_summon()
                    || step.summon_mechanic == SummonMechanic::Ritual
                {
                    out.push_str(step.summon_mechanic.verb_label());
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    if step.uses_opponent_field_as_material && step.uses_self_as_material {
                        out.push_str(" (field/self)");
                    } else if step.uses_opponent_field_as_material {
                        out.push_str(" (either field)");
                    } else if step.sub_detail == SubActionDetail::ByBanishingMaterials {
                        out.push_str(" (banish mats)");
                    } else if step.sub_detail == SubActionDetail::ByShufflingMaterials {
                        out.push_str(" (spin mats)");
                    } else if step.uses_self_as_material {
                        out.push_str(" (using self)");
                    }
                } else if step.summon_mechanic == SummonMechanic::Token {
                    out.push_str("Summon ");
                    match step.count {
                        CountSpec::Exact(n) if n >= 2 => {
                            out.push_str(&step.count.display_label());
                            out.push_str(" Tokens");
                        }
                        CountSpec::UpTo(_) => {
                            out.push_str(&step.count.display_label());
                            out.push_str(" Tokens");
                        }
                        _ => out.push_str("Token"),
                    }
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str(" to opp. field");
                    } else if step.to_controller.is_either_or_both() {
                        out.push_str(" to both fields");
                    }
                } else if has_deck && !has_gy && !has_hand && !has_banish && !has_ed {
                    out.push_str("Recruit");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str(" to opp. field");
                    }
                    if step.is_face_down {
                        out.push_str(" (FD)");
                    }
                } else if has_gy && !has_deck && !has_hand && !has_banish && !has_ed {
                    out.push_str("Reborn");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    let prior_matches_gy = prior_target.is_some_and(|(z, c)| {
                        slice_has_zone(z, DuelZone::GY) && c == step.from_controller
                    });
                    if !prior_matches_gy {
                        match step.from_controller {
                            TargetController::OpponentControl => out.push_str(" (opp. GY)"),
                            TargetController::Either => out.push_str(" (either GY)"),
                            _ => {}
                        }
                    }
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str(" to opp. field");
                    }
                    if step.is_face_down {
                        out.push_str(" (FD)");
                    }
                } else {
                    out.push_str("SS");
                    if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                        || matches!(step.count, CountSpec::UpTo(_))
                    {
                        out.push(' ');
                        out.push_str(&step.count.display_label());
                    }
                    let prev_len = out.len();
                    out.push(' ');
                    if !push_compact_zone_list(out, &step.from_zones, false, step.from_controller) {
                        out.truncate(prev_len);
                        if slice_has_zone(&step.from_zones, DuelZone::SpellTrapZone) {
                            out.push_str(" from ");
                            out.push_str(controller_zone_prefix(step.from_controller));
                            out.push_str("S/T");
                        }
                    }
                    if step.to_controller == TargetController::OpponentControl {
                        out.push_str(" to opp. field");
                    }
                    if step.is_face_down {
                        out.push_str(" (FD)");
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
                    if !push_joined_source_zones(out, &step.from_zones, false, step.from_controller)
                    {
                        out.truncate(prev_len);
                        out.push_str("Set");
                    }
                } else {
                    out.push_str("Set");
                }
            }
            Some(MoveReason::Attach) => {
                if slice_has_zone(&step.from_zones, DuelZone::Hand)
                    && slice_has_zone(&step.from_zones, DuelZone::Deck)
                    && slice_has_zone(&step.from_zones, DuelZone::ExtraDeck)
                {
                    out.push_str("Attach from hand/Deck/ED");
                } else if step.from_controller == TargetController::OpponentControl {
                    if step.from_zones.as_slice() == [DuelZone::Deck] {
                        out.push_str("Attach from opp. Deck");
                    } else if step.from_zones.as_slice() == [DuelZone::GY] {
                        out.push_str("Attach from opp. GY");
                    } else if step.from_zones.as_slice() == [DuelZone::ExtraDeck] {
                        out.push_str("Attach from opp. ED");
                    } else {
                        out.push_str("Attach");
                    }
                } else {
                    out.push_str("Attach");
                }
            }
            Some(MoveReason::Equip) => {
                if step.is_removal {
                    out.push_str("Equip opp. monster");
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
                    out.push_str("Equip");
                    if has_non_field {
                        let _ = push_joined_source_zones(
                            out,
                            &step.from_zones,
                            include_field,
                            step.from_controller,
                        );
                    }
                }
            }
            Some(MoveReason::Excavate) => {
                out.push_str("Excavate");
                if matches!(step.count, CountSpec::Exact(n) if n >= 2)
                    || matches!(step.count, CountSpec::UpTo(_))
                {
                    out.push(' ');
                    out.push_str(&step.count.display_label());
                }
            }
            None => {
                out.push_str("Move card");
            }
        },
    }
}

fn push_compact_zone_list(
    out: &mut String,
    zones: &[DuelZone],
    include_field: bool,
    from_controller: TargetController,
) -> bool {
    let mut wrote_any = false;
    let ctrl_prefix = controller_zone_prefix(from_controller);
    for (zone, label) in [
        (DuelZone::Hand, "hand"),
        (DuelZone::Deck, "Deck"),
        (DuelZone::ExtraDeck, "ED"),
        (DuelZone::GY, "GY"),
        (DuelZone::Banished, "banished"),
        (DuelZone::Field, "field"),
        (DuelZone::MonsterZone, "Monster Zone"),
        (DuelZone::SpellTrapZone, "S/T"),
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
            if wrote_any {
                out.push('/');
            } else {
                out.push_str(ctrl_prefix);
            }
            out.push_str(label);
            wrote_any = true;
        }
    }
    wrote_any
}

fn push_joined_source_zones(
    out: &mut String,
    zones: &[DuelZone],
    include_field: bool,
    from_controller: TargetController,
) -> bool {
    let start = out.len();
    out.push_str(" from ");
    if push_compact_zone_list(out, zones, include_field, from_controller) {
        true
    } else {
        out.truncate(start);
        false
    }
}
