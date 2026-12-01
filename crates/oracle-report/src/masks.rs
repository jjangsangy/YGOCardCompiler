use crate::watermarks::DiagnosticPass;
use ygo_psct_core::gist::{CardGist, RulingCallout, TacticalRoleTag};
use ygo_psct_core::query::{
    category_filter_from_suffix, contains_ignore_ascii_case, CardCategoryFilter, CardQuery,
};
use ygo_psct_core::types::{
    AffectedItemClass, Block, CardData, CardDocument, CardType, ClausePolarity, EngineCategory,
    EntitySpan, NegateScope, ResolutionSubClause, SummonMechanic,
};
use ygo_psct_core::visualizer::{ActionKind, DuelZone, MoveReason, SubActionDetail, VisualStep};

/// Extracted compiler category bitmasks across active resolutions, the full AST document, and Pass 4 `CardGist`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CardOracleMasks {
    pub active_res: EngineCategory,
    pub full_doc: EngineCategory,
    pub gist_cat: EngineCategory,
}

pub const RELATED_CATEGORY_BITS: EngineCategory = EngineCategory::from_bits_retain(
    EngineCategory::NON_EFFECT_RELATED.bits()
        | EngineCategory::TOKEN_RELATED.bits()
        | EngineCategory::FUSION_RELATED.bits()
        | EngineCategory::RITUAL_RELATED.bits()
        | EngineCategory::SYNCHRO_RELATED.bits()
        | EngineCategory::XYZ_RELATED.bits()
        | EngineCategory::LINK_RELATED.bits()
        | EngineCategory::COUNTER_RELATED.bits(),
);

const EXTRA_DECK_MATERIAL_TYPE_TABLE: &[(CardType, EngineCategory)] = &[
    (CardType::FUSION, EngineCategory::FUSION_RELATED),
    (CardType::SYNCHRO, EngineCategory::SYNCHRO_RELATED),
    (CardType::XYZ, EngineCategory::XYZ_RELATED),
    (CardType::LINK, EngineCategory::LINK_RELATED),
];

const QUERY_CATEGORY_TABLE: &[(CardCategoryFilter, EngineCategory)] = &[
    (
        CardCategoryFilter::NormalMonster,
        EngineCategory::NON_EFFECT_RELATED,
    ),
    (
        CardCategoryFilter::FusionMonster,
        EngineCategory::FUSION_RELATED,
    ),
    (
        CardCategoryFilter::RitualMonster,
        EngineCategory::RITUAL_RELATED,
    ),
    (
        CardCategoryFilter::RitualSpell,
        EngineCategory::RITUAL_RELATED,
    ),
    (
        CardCategoryFilter::SynchroMonster,
        EngineCategory::SYNCHRO_RELATED,
    ),
    (CardCategoryFilter::Tuner, EngineCategory::SYNCHRO_RELATED),
    (CardCategoryFilter::XyzMonster, EngineCategory::XYZ_RELATED),
    (
        CardCategoryFilter::LinkMonster,
        EngineCategory::LINK_RELATED,
    ),
];

const SUB_DETAIL_CATEGORY_TABLE: &[(SubActionDetail, EngineCategory)] = &[
    (
        SubActionDetail::ShuffleIntoDeck,
        EngineCategory::SEND_TO_DECK,
    ),
    (
        SubActionDetail::PlaceOnTopOrBottomOfDeck,
        EngineCategory::SEND_TO_DECK,
    ),
    (
        SubActionDetail::ByShufflingMaterials,
        EngineCategory::SEND_TO_DECK,
    ),
    (
        SubActionDetail::AddToExtraDeckFaceUp,
        EngineCategory::SEND_TO_DECK,
    ),
    (
        SubActionDetail::TemporaryBanishUntilEndPhase,
        EngineCategory::BANISH,
    ),
    (
        SubActionDetail::ByBanishingMaterials,
        EngineCategory::BANISH,
    ),
    (
        SubActionDetail::ReturnBanishedToGy,
        EngineCategory::SEND_TO_GY,
    ),
    (SubActionDetail::StatGain, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatLose, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatSetZero, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatBecome, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatDouble, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatHalve, EngineCategory::CHANGE_ATK_DEF),
    (SubActionDetail::StatSwitch, EngineCategory::CHANGE_ATK_DEF),
    (
        SubActionDetail::IncreaseLevel,
        EngineCategory::CHANGE_LEVEL_RANK,
    ),
    (
        SubActionDetail::DecreaseLevel,
        EngineCategory::CHANGE_LEVEL_RANK,
    ),
    (SubActionDetail::FlipFaceDown, EngineCategory::POSITION),
    (SubActionDetail::FlipFaceUp, EngineCategory::POSITION),
    (SubActionDetail::ToAttackPosition, EngineCategory::POSITION),
    (SubActionDetail::ToDefensePosition, EngineCategory::POSITION),
    (
        SubActionDetail::SwitchBattlePosition,
        EngineCategory::POSITION,
    ),
    (SubActionDetail::TakeControl, EngineCategory::CONTROL),
    (SubActionDetail::SwitchControl, EngineCategory::CONTROL),
    (SubActionDetail::GiveControl, EngineCategory::CONTROL),
    (
        SubActionDetail::PlaceCounter,
        EngineCategory::COUNTER_RELATED,
    ),
    (
        SubActionDetail::RemoveCounter,
        EngineCategory::COUNTER_RELATED,
    ),
    (
        SubActionDetail::DistributeCounters,
        EngineCategory::COUNTER_RELATED,
    ),
    (SubActionDetail::DirectAttack, EngineCategory::DIRECT_ATTACK),
    (SubActionDetail::MultiAttack, EngineCategory::MULTI_ATTACK),
    (SubActionDetail::PiercingDamage, EngineCategory::PIERCING),
    (
        SubActionDetail::TreatAsTuner,
        EngineCategory::SYNCHRO_RELATED,
    ),
    (
        SubActionDetail::TreatAsNonTuner,
        EngineCategory::SYNCHRO_RELATED,
    ),
    (SubActionDetail::MoveMonsterZone, EngineCategory::MOVE_ZONES),
    (
        SubActionDetail::PlaceInSpellTrapZone,
        EngineCategory::MOVE_ZONES,
    ),
    (
        SubActionDetail::PlaceInPendulumZone,
        EngineCategory::MOVE_ZONES,
    ),
    (
        SubActionDetail::PlaceInFieldZone,
        EngineCategory::MOVE_ZONES,
    ),
    (SubActionDetail::CoinToss, EngineCategory::GAMBLE),
    (SubActionDetail::DiceRoll, EngineCategory::GAMBLE),
];

const ROLE_TAG_CATEGORY_TABLE: &[(TacticalRoleTag, EngineCategory)] = &[
    (
        TacticalRoleTag::TargetingRemoval,
        EngineCategory::from_bits_retain(
            EngineCategory::ANY_DESTROY.bits()
                | EngineCategory::BANISH.bits()
                | EngineCategory::SEND_TO_GY.bits()
                | EngineCategory::SEND_TO_HAND.bits()
                | EngineCategory::SEND_TO_DECK.bits(),
        ),
    ),
    (
        TacticalRoleTag::NonTargetingRemoval,
        EngineCategory::from_bits_retain(
            EngineCategory::ANY_DESTROY.bits()
                | EngineCategory::BANISH.bits()
                | EngineCategory::SEND_TO_GY.bits()
                | EngineCategory::SEND_TO_HAND.bits()
                | EngineCategory::SEND_TO_DECK.bits(),
        ),
    ),
    (
        TacticalRoleTag::BoardWipe,
        EngineCategory::from_bits_retain(
            EngineCategory::ANY_DESTROY.bits()
                | EngineCategory::BANISH.bits()
                | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (TacticalRoleTag::FaceDownBanish, EngineCategory::BANISH),
    (TacticalRoleTag::ControlTake, EngineCategory::CONTROL),
    (TacticalRoleTag::EquipAsRemoval, EngineCategory::MOVE_ZONES),
    (
        TacticalRoleTag::EquipFromDeckOrGy,
        EngineCategory::MOVE_ZONES,
    ),
    (TacticalRoleTag::DeckSearch, EngineCategory::ANY_TO_HAND),
    (
        TacticalRoleTag::DrawPower,
        EngineCategory::from_bits_retain(
            EngineCategory::DRAW.bits() | EngineCategory::SEND_TO_HAND.bits(),
        ),
    ),
    (
        TacticalRoleTag::Mill,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (
        TacticalRoleTag::FoolishDump,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (
        TacticalRoleTag::ExtraDeckDump,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (
        TacticalRoleTag::GraveBanishRecovery,
        EngineCategory::SEND_TO_HAND,
    ),
    (
        TacticalRoleTag::Excavate,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::ANY_TO_HAND.bits(),
        ),
    ),
    (
        TacticalRoleTag::CounterEngine,
        EngineCategory::COUNTER_RELATED,
    ),
    (TacticalRoleTag::LpGain, EngineCategory::RECOVER_LP),
    (TacticalRoleTag::OmniNegate, EngineCategory::ANY_NEGATE),
    (TacticalRoleTag::MonsterNegate, EngineCategory::ANY_NEGATE),
    (TacticalRoleTag::SpellTrapNegate, EngineCategory::ANY_NEGATE),
    (
        TacticalRoleTag::HandRip,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_HAND.bits() | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (TacticalRoleTag::BookOfMoonFlip, EngineCategory::POSITION),
    (TacticalRoleTag::PositionChange, EngineCategory::POSITION),
    (
        TacticalRoleTag::StatReduction,
        EngineCategory::CHANGE_ATK_DEF,
    ),
    (
        TacticalRoleTag::StatBoostOrOtk,
        EngineCategory::CHANGE_ATK_DEF,
    ),
    (TacticalRoleTag::BurnDamage, EngineCategory::DAMAGE_LP),
    (
        TacticalRoleTag::InherentSummon,
        EngineCategory::SPECIAL_SUMMON,
    ),
    (TacticalRoleTag::DeckRecruit, EngineCategory::SPECIAL_SUMMON),
    (
        TacticalRoleTag::GraveBanishReborn,
        EngineCategory::SPECIAL_SUMMON,
    ),
    (
        TacticalRoleTag::QuickExtraSummon,
        EngineCategory::from_bits_retain(
            EngineCategory::SPECIAL_SUMMON.bits()
                | EngineCategory::FUSION_RELATED.bits()
                | EngineCategory::SYNCHRO_RELATED.bits()
                | EngineCategory::XYZ_RELATED.bits()
                | EngineCategory::LINK_RELATED.bits(),
        ),
    ),
    (
        TacticalRoleTag::TokenSummon,
        EngineCategory::from_bits_retain(
            EngineCategory::TOKEN_RELATED.bits() | EngineCategory::SPECIAL_SUMMON.bits(),
        ),
    ),
    (
        TacticalRoleTag::LevelRankModulation,
        EngineCategory::CHANGE_LEVEL_RANK,
    ),
    (
        TacticalRoleTag::MaterialExtension,
        EngineCategory::from_bits_retain(
            EngineCategory::FUSION_RELATED.bits()
                | EngineCategory::RITUAL_RELATED.bits()
                | EngineCategory::SYNCHRO_RELATED.bits()
                | EngineCategory::XYZ_RELATED.bits()
                | EngineCategory::LINK_RELATED.bits(),
        ),
    ),
    (
        TacticalRoleTag::MultiOrDirectAttack,
        EngineCategory::from_bits_retain(
            EngineCategory::DIRECT_ATTACK.bits() | EngineCategory::MULTI_ATTACK.bits(),
        ),
    ),
    (TacticalRoleTag::PiercingDamage, EngineCategory::PIERCING),
];

const CALLOUT_REASON_CATEGORY_TABLE: &[(MoveReason, EngineCategory)] = &[
    (MoveReason::Destroy, EngineCategory::ANY_DESTROY),
    (
        MoveReason::Discard,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_HAND.bits() | EngineCategory::SEND_TO_GY.bits(),
        ),
    ),
    (MoveReason::Send, EngineCategory::SEND_TO_GY),
    (MoveReason::Banish, EngineCategory::BANISH),
    (
        MoveReason::Return,
        EngineCategory::from_bits_retain(
            EngineCategory::SEND_TO_HAND.bits() | EngineCategory::SEND_TO_DECK.bits(),
        ),
    ),
    (MoveReason::AddToHand, EngineCategory::SEND_TO_HAND),
    (MoveReason::Draw, EngineCategory::DRAW),
    (MoveReason::SpecialSummon, EngineCategory::SPECIAL_SUMMON),
    (MoveReason::Attach, EngineCategory::XYZ_RELATED),
    (MoveReason::Detach, EngineCategory::XYZ_RELATED),
    (
        MoveReason::Excavate,
        EngineCategory::from_bits_retain(
            EngineCategory::DESTROY_DECK.bits() | EngineCategory::SEARCH.bits(),
        ),
    ),
];

pub fn query_implies_categories(q: &CardQuery) -> EngineCategory {
    match q {
        CardQuery::Category(cat) => QUERY_CATEGORY_TABLE
            .iter()
            .find_map(|&(k, mask)| (k == *cat).then_some(mask))
            .unwrap_or_else(EngineCategory::empty),
        CardQuery::And(list) | CardQuery::Or(list) => {
            list.iter().fold(EngineCategory::empty(), |acc, item| {
                acc | query_implies_categories(item)
            })
        }
        CardQuery::Except(base, excluded) => {
            let ex_mask = if matches!(
                **excluded,
                CardQuery::Category(CardCategoryFilter::EffectMonster)
            ) {
                EngineCategory::NON_EFFECT_RELATED
            } else {
                query_implies_categories(excluded)
            };
            query_implies_categories(base) | ex_mask
        }
        CardQuery::TextContains(s) if contains_ignore_ascii_case(s, "normal monster") => {
            EngineCategory::NON_EFFECT_RELATED
        }
        _ => EngineCategory::empty(),
    }
}

fn destroy_step_categories(step: &VisualStep) -> EngineCategory {
    let mut mask = EngineCategory::empty();
    if step.from_zones.contains(&DuelZone::Deck) {
        mask |= EngineCategory::DESTROY_DECK;
    }
    if step.from_zones.contains(&DuelZone::Hand) || step.item_class == AffectedItemClass::HandCard {
        mask |= EngineCategory::DESTROY_HAND;
    }
    match step.item_class {
        AffectedItemClass::Monster
        | AffectedItemClass::MainDeckMonster
        | AffectedItemClass::ExtraDeckMonster
        | AffectedItemClass::Token => mask | EngineCategory::DESTROY_MONSTER,
        AffectedItemClass::SpellTrap => mask | EngineCategory::DESTROY_ST,
        AffectedItemClass::AnyCard => {
            let has_st = step.from_zones.contains(&DuelZone::SpellTrapZone);
            let has_mz = step.from_zones.contains(&DuelZone::MonsterZone);
            match (has_mz, has_st) {
                (false, true) => mask | EngineCategory::DESTROY_ST,
                (true, false) => mask | EngineCategory::DESTROY_MONSTER,
                _ => mask | EngineCategory::ANY_DESTROY,
            }
        }
        AffectedItemClass::Unspecified
        | AffectedItemClass::HandCard
        | AffectedItemClass::TopOfDeck => {
            let has_st = step.from_zones.contains(&DuelZone::SpellTrapZone);
            let has_mz = step.from_zones.contains(&DuelZone::MonsterZone);
            match (has_mz, has_st) {
                (false, true) => mask | EngineCategory::DESTROY_ST,
                (true, false) => mask | EngineCategory::DESTROY_MONSTER,
                (true, true) => mask | EngineCategory::ANY_DESTROY,
                (false, false) => mask,
            }
        }
    }
}

fn move_step_categories(step: &VisualStep, reason: MoveReason) -> EngineCategory {
    match reason {
        MoveReason::Destroy => destroy_step_categories(step),
        MoveReason::Discard => EngineCategory::DESTROY_HAND | EngineCategory::SEND_TO_GY,
        MoveReason::Send => {
            let mut m = EngineCategory::SEND_TO_GY;
            if step.from_zones.contains(&DuelZone::Deck)
                || step.from_zones.contains(&DuelZone::ExtraDeck)
                || step.item_class == AffectedItemClass::TopOfDeck
            {
                m |= EngineCategory::DESTROY_DECK;
            }
            if step.from_zones.contains(&DuelZone::Hand)
                || step.item_class == AffectedItemClass::HandCard
            {
                m |= EngineCategory::DESTROY_HAND;
            }
            m
        }
        MoveReason::Excavate => EngineCategory::DESTROY_DECK | EngineCategory::ANY_TO_HAND,
        MoveReason::AddToHand => {
            let has_deck = step.from_zones.contains(&DuelZone::Deck);
            let has_non_deck = step.from_zones.iter().any(|&z| z != DuelZone::Deck);
            match (has_deck, has_non_deck) {
                (true, true) => EngineCategory::ANY_TO_HAND,
                (true, false) => EngineCategory::SEARCH,
                (false, true) => EngineCategory::SEND_TO_HAND,
                (false, false) => EngineCategory::empty(),
            }
        }
        MoveReason::Return => match step.to_zone {
            Some(DuelZone::Hand) => EngineCategory::SEND_TO_HAND,
            Some(DuelZone::Deck | DuelZone::ExtraDeck) => EngineCategory::SEND_TO_DECK,
            Some(DuelZone::GY) => EngineCategory::SEND_TO_GY,
            _ => EngineCategory::empty(),
        },
        MoveReason::Banish => EngineCategory::BANISH,
        MoveReason::Draw => EngineCategory::DRAW | EngineCategory::SEND_TO_HAND,
        MoveReason::SpecialSummon => EngineCategory::SPECIAL_SUMMON,
        MoveReason::Attach | MoveReason::Detach => EngineCategory::XYZ_RELATED,
        MoveReason::Equip => EngineCategory::MOVE_ZONES,
        MoveReason::Set | MoveReason::Tribute | MoveReason::NormalSummon => EngineCategory::empty(),
    }
}

pub fn negate_scope_categories(scope: NegateScope) -> EngineCategory {
    match scope {
        NegateScope::ActivationOnly | NegateScope::Summon => EngineCategory::NEGATE_ACTIVATION,
        NegateScope::MonsterEffect | NegateScope::BoardCardEffects => EngineCategory::NEGATE_EFFECT,
        NegateScope::OmniCardOrEffect
        | NegateScope::ConditionalCardOrEffect
        | NegateScope::SpellTrapCardOrEffect => EngineCategory::ANY_NEGATE,
        NegateScope::None | NegateScope::Attack => EngineCategory::empty(),
    }
}

pub fn step_implies_categories(step: &VisualStep) -> EngineCategory {
    let mut mask = match step.action {
        ActionKind::Move => step
            .move_reason
            .map_or_else(EngineCategory::empty, |r| move_step_categories(step, r)),
        ActionKind::ChangeStat if step.sub_detail != SubActionDetail::None => {
            EngineCategory::CHANGE_ATK_DEF
        }
        ActionKind::ChangeLevelRankScale => EngineCategory::CHANGE_LEVEL_RANK,
        ActionKind::ChangePosition if step.sub_detail != SubActionDetail::None => {
            EngineCategory::POSITION
        }
        ActionKind::Negate => {
            if step.negate_scope == NegateScope::Attack {
                EngineCategory::empty()
            } else if step.negates_summon || step.negates_activation {
                if matches!(
                    step.negate_scope,
                    NegateScope::OmniCardOrEffect
                        | NegateScope::ConditionalCardOrEffect
                        | NegateScope::SpellTrapCardOrEffect
                ) {
                    EngineCategory::ANY_NEGATE
                } else {
                    EngineCategory::NEGATE_ACTIVATION
                }
            } else {
                negate_scope_categories(step.negate_scope)
            }
        }
        ActionKind::DamageLP => EngineCategory::DAMAGE_LP,
        ActionKind::RecoverLP => EngineCategory::RECOVER_LP,
        ActionKind::CounterAction if step.sub_detail != SubActionDetail::None => {
            EngineCategory::COUNTER_RELATED
        }
        ActionKind::RollOrCoin if step.sub_detail != SubActionDetail::None => {
            EngineCategory::GAMBLE
        }
        ActionKind::ChangeControl if step.sub_detail != SubActionDetail::None => {
            EngineCategory::CONTROL
        }
        ActionKind::BattleModifier => match step.sub_detail {
            SubActionDetail::PiercingDamage => EngineCategory::PIERCING,
            SubActionDetail::DirectAttack => EngineCategory::DIRECT_ATTACK,
            SubActionDetail::MultiAttack => EngineCategory::MULTI_ATTACK,
            SubActionDetail::DoubleBattleDamage => EngineCategory::DAMAGE_LP,
            _ => EngineCategory::empty(),
        },
        _ => EngineCategory::empty(),
    };

    if let Some(&(_, sub_mask)) = SUB_DETAIL_CATEGORY_TABLE
        .iter()
        .find(|&&(detail, _)| detail == step.sub_detail)
    {
        mask |= sub_mask;
    }

    let is_sp_summon = step.move_reason == Some(MoveReason::SpecialSummon);
    let sp_bit = if is_sp_summon {
        EngineCategory::SPECIAL_SUMMON
    } else {
        EngineCategory::empty()
    };
    mask |= match step.summon_mechanic {
        SummonMechanic::Token => EngineCategory::TOKEN_RELATED | sp_bit,
        SummonMechanic::Fusion => {
            let mut m = EngineCategory::FUSION_RELATED | sp_bit;
            if is_sp_summon && step.from_zones.contains(&DuelZone::Deck) {
                m |= EngineCategory::DESTROY_DECK | EngineCategory::SEND_TO_GY;
            }
            if is_sp_summon && step.from_zones.contains(&DuelZone::Hand) {
                m |= EngineCategory::DESTROY_HAND | EngineCategory::SEND_TO_GY;
            }
            m
        }
        SummonMechanic::Ritual => EngineCategory::RITUAL_RELATED | sp_bit,
        SummonMechanic::Synchro => EngineCategory::SYNCHRO_RELATED | sp_bit,
        SummonMechanic::Xyz => EngineCategory::XYZ_RELATED | sp_bit,
        SummonMechanic::Link => EngineCategory::LINK_RELATED | sp_bit,
        SummonMechanic::Pendulum | SummonMechanic::Standard => EngineCategory::empty(),
    };

    if step.item_class == AffectedItemClass::Token {
        mask |= EngineCategory::TOKEN_RELATED;
    }
    if let Some(ref q) = step.query {
        mask |= query_implies_categories(q);
    }

    mask
}

pub fn gist_implies_categories(gist: &CardGist) -> EngineCategory {
    let mut mask = EngineCategory::empty();
    for tag in gist.role_mask.iter() {
        if let Some(&(_, tag_mask)) = ROLE_TAG_CATEGORY_TABLE.iter().find(|&&(t, _)| t == tag) {
            mask |= tag_mask;
        }
    }
    for callout in &gist.callouts {
        if let RulingCallout::CostAction { reason } | RulingCallout::EffectAction { reason } =
            callout
        {
            if let Some(&(_, r_mask)) = CALLOUT_REASON_CATEGORY_TABLE
                .iter()
                .find(|&&(r, _)| r == *reason)
            {
                mask |= r_mask;
            }
        }
    }
    mask
}

fn sub_clause_implies_categories(sub: &ResolutionSubClause) -> EngineCategory {
    let mut mask = sub
        .visual_steps
        .iter()
        .fold(EngineCategory::empty(), |acc, st| {
            acc | step_implies_categories(st)
        });
    for q in &sub.queries {
        mask |= query_implies_categories(q);
    }
    mask |= negate_scope_categories(sub.passive_negate_scope);

    let flag_table: &[(bool, EngineCategory)] = &[
        (
            sub.is_hand_rip,
            EngineCategory::DESTROY_HAND | EngineCategory::SEND_TO_GY,
        ),
        (sub.is_deck_search, EngineCategory::SEARCH),
        (sub.is_grave_banish_recovery, EngineCategory::SEND_TO_HAND),
        (sub.is_piercing, EngineCategory::PIERCING),
        (sub.is_direct_attack, EngineCategory::DIRECT_ATTACK),
        (sub.is_multi_attack, EngineCategory::MULTI_ATTACK),
        (
            sub.performs_extra_deck_summon,
            EngineCategory::SPECIAL_SUMMON,
        ),
    ];
    for &(cond, bit_mask) in flag_table {
        if cond {
            mask |= bit_mask;
        }
    }
    mask
}

fn accumulate_sentence_masks(
    sent: &ygo_psct_core::types::ParsedSentence,
    active_res: &mut EngineCategory,
    full_doc: &mut EngineCategory,
) {
    if let Some(ref cond) = sent.condition {
        if cond.is_umbrella_negation || cond.is_conditional_mechanic_negation {
            *active_res |= EngineCategory::NEGATE_EFFECT;
            *full_doc |= EngineCategory::NEGATE_EFFECT;
        }
        *full_doc |= match cond.trigger_summon_mechanic {
            SummonMechanic::Fusion => EngineCategory::FUSION_RELATED,
            SummonMechanic::Ritual => EngineCategory::RITUAL_RELATED,
            SummonMechanic::Synchro => EngineCategory::SYNCHRO_RELATED,
            SummonMechanic::Xyz => EngineCategory::XYZ_RELATED,
            SummonMechanic::Link => EngineCategory::LINK_RELATED,
            SummonMechanic::Pendulum | SummonMechanic::Standard | SummonMechanic::Token => {
                EngineCategory::empty()
            }
        };
        for q in &cond.queries {
            *full_doc |= query_implies_categories(q);
        }
        for st in &cond.visual_steps {
            *full_doc |= step_implies_categories(st) & RELATED_CATEGORY_BITS;
        }
    }
    if let Some(ref cost) = sent.cost_or_target {
        if cost.banishes_self_from_gy {
            *full_doc |= EngineCategory::BANISH;
        }
        if cost.removes_counter_for_cost {
            *full_doc |= EngineCategory::COUNTER_RELATED;
        }
        for q in &cost.queries {
            *full_doc |= query_implies_categories(q);
        }
        for st in &cost.visual_steps {
            *full_doc |= step_implies_categories(st);
        }
    }
    for sub in &sent.resolution.sub_clauses {
        match sub.polarity {
            ClausePolarity::ActiveAction => {
                let sub_mask = sub_clause_implies_categories(sub);
                *active_res |= sub_mask;
                *full_doc |= sub_mask;
            }
            ClausePolarity::SelfSummonDrawback => {
                for st in &sub.visual_steps {
                    if !st.is_self_summon_drawback && st.action != ActionKind::Negate {
                        *active_res |= step_implies_categories(st);
                    }
                }
                *full_doc |= sub_clause_implies_categories(sub);
            }
            ClausePolarity::Prohibition => {
                *full_doc |= sub_clause_implies_categories(sub) & RELATED_CATEGORY_BITS;
            }
            ClausePolarity::Protection | ClausePolarity::Unrespondable => {}
        }
    }
}

fn accumulate_block_masks(
    card: &CardData,
    block: &Block,
    active_res: &mut EngineCategory,
    full_doc: &mut EngineCategory,
) {
    match block {
        Block::MaterialLine {
            query: Some(ref q),
            leaves,
            ..
        } if !leaves.is_empty() => {
            *full_doc |= query_implies_categories(q);
            for &(ct, mask) in EXTRA_DECK_MATERIAL_TYPE_TABLE {
                if card.card_type.contains(ct) {
                    *full_doc |= mask;
                }
            }
        }
        Block::SummonCondition {
            has_inherent_summon_proc,
            visual_steps,
            ..
        } => {
            if *has_inherent_summon_proc {
                *active_res |= EngineCategory::SPECIAL_SUMMON;
            }
            for st in visual_steps {
                let m = step_implies_categories(st);
                *full_doc |= m;
                if *has_inherent_summon_proc {
                    *active_res |= m;
                }
            }
        }
        Block::InherentSummon { visual_steps, .. } => {
            *active_res |= EngineCategory::SPECIAL_SUMMON;
            for st in visual_steps {
                let m = step_implies_categories(st);
                *active_res |= m;
                *full_doc |= m;
            }
        }
        Block::NumberedEffect { .. } => {
            for sent in block.all_sentences() {
                accumulate_sentence_masks(sent, active_res, full_doc);
            }
        }
        _ => {}
    }
}

fn accumulate_entity_masks(
    ann: &ygo_psct_core::types::AnnotatedSpan,
    active_res: &mut EngineCategory,
    full_doc: &mut EngineCategory,
) {
    match ann.entity {
        EntitySpan::Token { .. } => {
            *active_res |= EngineCategory::TOKEN_RELATED;
            *full_doc |= EngineCategory::TOKEN_RELATED;
        }
        EntitySpan::Counter { .. } => {
            *active_res |= EngineCategory::COUNTER_RELATED;
            *full_doc |= EngineCategory::COUNTER_RELATED;
        }
        EntitySpan::Requirement { ref query, .. } => {
            let q_mask = query_implies_categories(query);
            *active_res |= q_mask & EngineCategory::NON_EFFECT_RELATED;
            *full_doc |= q_mask;
        }
        EntitySpan::Archetype {
            ref category_suffix,
            ..
        } => {
            if let Some(cat) = category_filter_from_suffix(category_suffix) {
                *full_doc |= query_implies_categories(&CardQuery::Category(cat));
            }
        }
        _ => {}
    }
}

/// Extracts `CardOracleMasks` (`active_res`, `full_doc`, `gist_cat`) for a compiled card.
pub fn extract_card_oracle_masks(
    card: &CardData,
    doc: &CardDocument,
    gist: &CardGist,
) -> CardOracleMasks {
    let mut active_res = EngineCategory::empty();
    let mut full_doc = EngineCategory::empty();

    for block in doc.all_blocks() {
        accumulate_block_masks(card, block, &mut active_res, &mut full_doc);
    }
    for ann in doc.all_entities() {
        accumulate_entity_masks(ann, &mut active_res, &mut full_doc);
    }

    let gist_cat = gist_implies_categories(gist);
    full_doc |= active_res;
    CardOracleMasks {
        active_res,
        full_doc,
        gist_cat,
    }
}

fn has_any(s: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| contains_ignore_ascii_case(s, p))
}

fn has_all(s: &str, patterns: &[&str]) -> bool {
    patterns.iter().all(|p| contains_ignore_ascii_case(s, p))
}

fn collect_active_resolution_slices(doc: &CardDocument) -> Vec<&str> {
    let mut active_slices: Vec<&str> = Vec::with_capacity(8);
    for block in doc.all_blocks() {
        match block {
            Block::InherentSummon { span, .. }
            | Block::SummonCondition {
                span,
                has_inherent_summon_proc: true,
                ..
            } => active_slices.push(span.slice(&doc.raw_text)),
            Block::NumberedEffect { .. } => {
                for sent in block.all_sentences() {
                    for sub in &sent.resolution.sub_clauses {
                        if sub.polarity != ClausePolarity::SelfSummonDrawback {
                            active_slices.push(sub.body_span().slice(&doc.raw_text));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    active_slices
}

const NON_DECK_ADD_SOURCES: &[&str] = &[
    "from your gy",
    "in your gy",
    "from the gy",
    "deck or gy",
    "gy or banished",
    "from your graveyard",
    "in your graveyard",
    "that is banished",
    "banished ",
    "from your extra deck",
    "attached to this card",
];

const DECK_ONLY_ADD_SOURCES: &[&str] = &[
    "from your deck",
    "from your main deck",
    "from their deck",
    "of your deck",
    "of their deck",
];

const DESTROY_PRONOUNS: &[&str] = &[
    "destroy it",
    "destroy them",
    "destroy all",
    "destroy that",
    "destroy those",
    "destroy both",
];

fn find_ascii_word_start_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    (0..=hb.len() - nb.len()).find(|&i| {
        (i == 0 || !hb[i - 1].is_ascii_alphabetic()) && hb[i..i + nb.len()].eq_ignore_ascii_case(nb)
    })
}

fn is_removal_or_move_slice_feasible(s: &str, bit: EngineCategory) -> Option<bool> {
    let res = match bit {
        EngineCategory::DESTROY_MONSTER => {
            has_all(s, &["destroy "])
                && !has_any(
                    s,
                    &["destroyed", "instead", "cannot destroy", "can't destroy"],
                )
                && (has_any(s, &["monster", "card"]) || has_any(s, DESTROY_PRONOUNS))
        }
        EngineCategory::DESTROY_ST => {
            has_all(s, &["destroy "])
                && !has_any(
                    s,
                    &["destroyed", "instead", "cannot destroy", "can't destroy"],
                )
                && (has_any(s, &["spell", "trap", "card"]) || has_any(s, DESTROY_PRONOUNS))
        }
        EngineCategory::DESTROY_DECK => {
            (has_all(s, &["send ", "to the gy"])
                && has_any(
                    s,
                    &[
                        "from your deck",
                        "of your deck",
                        "from their deck",
                        "of their deck",
                        "from your extra deck",
                        "opponent's extra deck",
                        "their extra deck",
                    ],
                ))
                || has_any(s, &["excavate "])
                || (has_all(s, &["fusion summon"]) && has_any(s, &["from your deck", "your deck"]))
        }
        EngineCategory::DESTROY_HAND => {
            !has_any(s, &["cannot discard", "can't discard"])
                && (has_any(s, &["discard "])
                    || (has_all(s, &["from their hand"]) && has_any(s, &["send ", "destroy "])))
        }
        EngineCategory::SEND_TO_GY => {
            has_all(s, &["send ", "to the gy"]) && !has_any(s, &["cannot send", "can't send"])
        }
        EngineCategory::SEND_TO_HAND => {
            let add_tail = find_ascii_word_start_ci(s, "add ").map_or(s, |i| &s[i..]);
            !has_any(s, &["cannot add", "can't add", "cannot return"])
                && has_any(s, &["to your hand", "to the hand", "owner's hand"])
                && (has_all(s, &["return "])
                    || (has_all(s, &["add "])
                        && (!has_any(add_tail, DECK_ONLY_ADD_SOURCES)
                            || has_any(add_tail, NON_DECK_ADD_SOURCES))))
        }
        EngineCategory::SEND_TO_DECK => {
            has_any(s, &["shuffle ", "return ", "place "])
                && !has_any(s, &["cannot return", "cannot shuffle"])
                && has_any(
                    s,
                    &[
                        "into the deck",
                        "to the deck",
                        "to the extra deck",
                        "top of the deck",
                        "bottom of the deck",
                        "top of your deck",
                        "bottom of your deck",
                    ],
                )
        }
        EngineCategory::BANISH => {
            has_all(s, &["banish "])
                && !has_any(
                    s,
                    &[
                        "banished",
                        "by banishing",
                        "instead",
                        "cannot banish",
                        "can't banish",
                        "can banish",
                    ],
                )
        }
        EngineCategory::DRAW => {
            has_any(s, &["draw ", "draws "]) && !has_any(s, &["cannot draw", "can't draw"])
        }
        EngineCategory::SEARCH => {
            (has_all(s, &["add ", "from your deck", "to your hand"])
                && !has_any(s, &["cannot add", "can't add"]))
                || has_any(s, &["excavate "])
        }
        _ => return None,
    };
    Some(res)
}

fn is_active_slice_feasible_for_bit(s: &str, bit: EngineCategory) -> bool {
    if let Some(m) = is_removal_or_move_slice_feasible(s, bit) {
        return m;
    }
    match bit {
        EngineCategory::CHANGE_ATK_DEF => {
            has_any(s, &["atk", "def"])
                && has_any(
                    s,
                    &[
                        "gain ", "gains ", "lose ", "loses ", "become ", "becomes ", "double ",
                        "halve ",
                    ],
                )
        }
        EngineCategory::CHANGE_LEVEL_RANK => {
            has_any(s, &["level", "rank"])
                && has_any(
                    s,
                    &[
                        "increase ",
                        "increases ",
                        "reduce ",
                        "reduces ",
                        "become ",
                        "becomes ",
                        "make ",
                        "makes ",
                        "treat ",
                        "treated ",
                        " as a level ",
                        " is level ",
                    ],
                )
        }
        EngineCategory::POSITION => {
            has_all(s, &["position"])
                && !has_any(s, &["cannot change", "can't change"])
                && has_any(s, &["change ", "changed to ", "flip ", "switch "])
        }
        EngineCategory::PIERCING => has_all(s, &["piercing battle damage"]),
        EngineCategory::DIRECT_ATTACK => {
            !has_any(s, &["cannot attack directly", "can't attack directly"])
                && has_any(
                    s,
                    &[
                        "attack directly",
                        "attacks directly",
                        "attack your opponent directly",
                    ],
                )
        }
        EngineCategory::MULTI_ATTACK => has_any(
            s,
            &[
                "second attack",
                "attacks on monsters",
                "attack all monsters",
                "additional attack",
                "number of attacks",
            ],
        ),
        EngineCategory::NEGATE_ACTIVATION => {
            !has_any(s, &["cannot be negated", "are not negated"])
                && has_any(
                    s,
                    &[
                        "negate the activation",
                        "negate that activation",
                        "negate the summon",
                    ],
                )
        }
        EngineCategory::NEGATE_EFFECT => {
            has_any(s, &["negate ", "negated"])
                && !has_any(
                    s,
                    &[
                        "cannot be negated",
                        "are not negated",
                        "not negated",
                        "negate this effect",
                    ],
                )
                && has_any(s, &["effect", "effects"])
        }
        EngineCategory::DAMAGE_LP => {
            has_all(s, &["damage"])
                && !has_any(
                    s,
                    &[
                        "no damage",
                        "no battle damage",
                        "no effect damage",
                        "0 battle damage",
                        "0 effect damage",
                    ],
                )
                && has_any(s, &["inflict ", "inflicts ", "takes damage", "take damage"])
        }
        EngineCategory::RECOVER_LP => has_any(s, &["gain ", "gains "]) && has_all(s, &[" lp"]),
        EngineCategory::SPECIAL_SUMMON => {
            !has_any(
                s,
                &[
                    "summoned",
                    "special summons",
                    "if you fusion summon",
                    "when you ritual summon",
                    "cannot special summon",
                    "can't special summon",
                    "cannot normal or special summon",
                    "cannot be summoned",
                    "cannot be used as material",
                    "cannot fusion summon",
                    "cannot synchro summon",
                    "cannot xyz summon",
                    "cannot link summon",
                    "cannot ritual summon",
                    "neither player can special summon",
                    "can only special summon",
                ],
            ) && has_any(
                s,
                &[
                    "special summon",
                    "fusion summon",
                    "synchro summon",
                    "xyz summon",
                    "link summon",
                    "ritual summon",
                ],
            )
        }
        EngineCategory::GAMBLE => has_any(s, &["toss a coin", "roll a six-sided die"]),
        EngineCategory::CONTROL => {
            !has_any(s, &["cannot switch", "cannot take control"])
                && has_any(
                    s,
                    &[
                        "take control",
                        "switch control",
                        "give control",
                        "shift control",
                    ],
                )
        }
        EngineCategory::MOVE_ZONES => {
            has_all(s, &["move ", "monster zone"])
                || (has_all(s, &["place "])
                    && has_any(s, &["spell & trap zone", "pendulum zone", "field zone"]))
        }
        _ => false,
    }
}

fn is_desc_feasible_for_related_bit(desc: &str, bit: EngineCategory) -> Option<bool> {
    let res = match bit {
        EngineCategory::NON_EFFECT_RELATED => has_any(desc, &["normal monster", "non-effect"]),
        EngineCategory::TOKEN_RELATED => has_all(desc, &["token"]),
        EngineCategory::FUSION_RELATED => has_all(desc, &["fusion"]),
        EngineCategory::RITUAL_RELATED => has_all(desc, &["ritual"]),
        EngineCategory::SYNCHRO_RELATED => has_all(desc, &["synchro"]),
        EngineCategory::XYZ_RELATED => has_all(desc, &["xyz"]),
        EngineCategory::LINK_RELATED => has_any(
            desc,
            &[
                "link summon",
                "link monster",
                "link-",
                "link rating",
                "link material",
                "link marker",
                "co-linked",
                "linked",
                "or link)",
                "and link)",
            ],
        ),
        EngineCategory::COUNTER_RELATED => {
            has_all(desc, &[" counter"]) && !has_all(desc, &["counter trap"])
        }
        _ => return None,
    };
    Some(res)
}

/// Checks whether a missing CDB `EngineCategory` bit is lexically corroborated by active PSCT text.
pub fn is_category_lexically_feasible(
    card: &CardData,
    doc: &CardDocument,
    bit: EngineCategory,
) -> bool {
    if let Some(desc_match) = is_desc_feasible_for_related_bit(&card.desc, bit) {
        return desc_match;
    }
    if bit == EngineCategory::SEND_TO_HAND {
        return doc.all_blocks().any(|block| match block {
            Block::InherentSummon { span, .. }
            | Block::SummonCondition {
                span,
                has_inherent_summon_proc: true,
                ..
            } => is_active_slice_feasible_for_bit(span.slice(&doc.raw_text), bit),
            Block::NumberedEffect { .. } => block.all_sentences().any(|sent| {
                let res_slice = sent.resolution.span.slice(&doc.raw_text);
                let res_is_deck_only = has_any(res_slice, DECK_ONLY_ADD_SOURCES)
                    && !has_any(res_slice, NON_DECK_ADD_SOURCES);
                sent.resolution.sub_clauses.iter().any(|sub| {
                    if sub.polarity == ClausePolarity::SelfSummonDrawback {
                        return false;
                    }
                    let s = sub.body_span().slice(&doc.raw_text);
                    if !is_active_slice_feasible_for_bit(s, bit) {
                        return false;
                    }
                    if !has_all(s, &["return "])
                        && !has_any(s, NON_DECK_ADD_SOURCES)
                        && res_is_deck_only
                    {
                        return false;
                    }
                    true
                })
            }),
            _ => false,
        });
    }
    if collect_active_resolution_slices(doc)
        .into_iter()
        .any(|s| is_active_slice_feasible_for_bit(s, bit))
    {
        return true;
    }
    if bit == EngineCategory::CHANGE_LEVEL_RANK {
        return doc.all_sentences().any(|sent| {
            sent.resolution.sub_clauses.len() > 1
                && sent
                    .resolution
                    .sub_clauses
                    .iter()
                    .all(|sub| sub.polarity != ClausePolarity::SelfSummonDrawback)
                && is_active_slice_feasible_for_bit(sent.resolution.span.slice(&doc.raw_text), bit)
        });
    }
    false
}

/// Attributes an Actionable False Negative to the responsible compiler pass (`Pass 1..4`).
pub fn attribute_diagnostic_pass(
    doc: &CardDocument,
    bit: EngineCategory,
    _masks: CardOracleMasks,
) -> DiagnosticPass {
    let has_substantive_block = doc.all_blocks().any(|b| {
        matches!(
            b,
            Block::MaterialLine { .. }
                | Block::SummonCondition { .. }
                | Block::InherentSummon { .. }
                | Block::NumberedEffect { .. }
                | Block::RestrictionBlock { .. }
        )
    });
    if !has_substantive_block {
        return DiagnosticPass::Pass1Splitter;
    }
    if bit.intersects(RELATED_CATEGORY_BITS) {
        return DiagnosticPass::Pass3aNerQuery;
    }
    let has_effect_block = doc.all_blocks().any(|b| {
        matches!(
            b,
            Block::NumberedEffect { .. }
                | Block::InherentSummon { .. }
                | Block::SummonCondition {
                    has_inherent_summon_proc: true,
                    ..
                }
        )
    });
    if !has_effect_block {
        return DiagnosticPass::Pass1Splitter;
    }
    let has_active_matching_sub = doc.all_blocks().any(|block| match block {
        Block::InherentSummon { span, .. }
        | Block::SummonCondition {
            span,
            has_inherent_summon_proc: true,
            ..
        } => is_active_slice_feasible_for_bit(span.slice(&doc.raw_text), bit),
        Block::NumberedEffect { .. } => block.all_sentences().any(|sent| {
            sent.resolution.sub_clauses.iter().any(|sub| {
                sub.polarity == ClausePolarity::ActiveAction
                    && is_active_slice_feasible_for_bit(sub.body_span().slice(&doc.raw_text), bit)
            })
        }),
        _ => false,
    });
    if has_active_matching_sub {
        DiagnosticPass::Pass3bVisualizer
    } else {
        DiagnosticPass::Pass2Parser
    }
}
